// Opérations : les règles de classement se gèrent sur la page (panneau unique),
// une ligne crée une règle pré-remplie, une ligne classée par une règle l'ouvre.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
const alim = { type: "depense", kind: "alimentation" };
let rules: Record<string, unknown>[] = [];
const op = (id: number, label: string, amount: number, key: string, rule_index: number | null) => ({
  id, account_id: 1, date: "2026-11-0" + id, value_date: null, label, counterparty: null, amount_cents: amount,
  source: "banque", category: null, custom: null, note: "", splits: [], tags: [], native: null,
  category_key: key, manual: false, parts: [], split_by_rule: false, rule_index, refund: false,
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "operations_overview":
        return {
          operations: [op(1, "CB CARREFOUR CITY 12/11", -4210, "depense:alimentation", 0), op(2, "PRLV NETFLIX 4512", -1349, "inconnu", null)],
          total: 2, income_cents: 0, expense_cents: 5559, savings_cents: 0, months: [], categories: [], coverage: [],
          tag_stats: [], all_tags: [], refunds_cents: 0, unknown_income_cents: 0, unknown_income_count: 0,
        };
      case "finance_profile":
        return { category_rules: rules };
      case "finance_indicators":
        return { forecast: { available: false, events: [] }, spending: { top_unknown: [{ label: "PRLV NETFLIX 4512", count: 3, total_cents: -4047 }] } };
      case "delete_category_rule":
        rules = rules.filter((_, i) => i !== args.index);
        return null;
      case "preview_category_rule":
        return { matched: 0, changed: 0, manual: 0, other_rule: 0, total_cents: 0, first: null, last: null, samples: [] };
      case "misread_imports":
        return [];
      case "operations_review":
        return { items: [], suggestions: [] };
      case "data_gaps":
        return { score: 100, checks: 0, gaps: [], dismissed: [] };
      default:
        return null;
    }
  }),
}));

import Operations from "../lib/Operations.svelte";
import { nav, openRules } from "../lib/nav.svelte";

const settle = async () => {
  for (let i = 0; i < 6; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
};

describe("Opérations : règles de classement", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  beforeEach(async () => {
    calls.length = 0;
    rules = [{ pattern: "CB CARREFOUR", kind: "commence_par", category: alim }];
    target = document.body.appendChild(document.createElement("div"));
    const accounts = [{ id: 1, name: "Compte courant", kind: "compte_courant", archived: false }] as never;
    app = mount(Operations, { target, props: { accounts, onChanged: () => {} } });
    await settle();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const buttons = (text: string) => [...target.querySelectorAll("button")].filter((b) => b.textContent?.trim().startsWith(text));

  it("montre le nombre de règles et ouvre la liste sur la page", async () => {
    const toggle = buttons("Règles de classement")[0];
    expect(toggle.textContent).toContain("(1)");
    toggle.click();
    await settle();
    const panel = target.querySelector("#regles")!;
    expect(panel.textContent).toContain("commence par « CB CARREFOUR »");
    expect(panel.textContent).toContain("Libellés fréquents à classer");
    // Supprimer : deux clics.
    panel.querySelector<HTMLButtonElement>("button[aria-label^='Supprimer la règle']")!.click();
    flushSync();
    [...panel.querySelectorAll("button")].find((b) => b.textContent === "Supprimer ?")!.click();
    await settle();
    expect(calls.some((c) => c.cmd === "delete_category_rule" && c.args.index === 0)).toBe(true);
    expect(target.querySelector("#regles")!.textContent).toContain("Aucune règle");
  });

  it("crée une règle à partir d'une ligne, et ouvre celle qui classe une ligne", async () => {
    // Ligne non classée par une règle : « + règle » pré-remplit le libellé.
    buttons("+ règle")[0].click();
    await settle();
    expect(document.body.textContent).toContain("Nouvelle règle");
    const inputs = [...document.querySelectorAll<HTMLInputElement>("input")].map((i) => i.value);
    expect(inputs).toContain("PRLV NETFLIX");
    document.querySelector<HTMLButtonElement>("button[aria-label='Fermer']")?.click();
    await settle();
    // Ligne classée par la règle 0 : le bouton « règle » l'ouvre en modification.
    const ruleBtn = buttons("règle").find((b) => b.textContent?.trim() === "règle")!;
    expect(ruleBtn.title).toContain("CB CARREFOUR");
    ruleBtn.click();
    await settle();
    expect(document.body.textContent).toContain("Supprimer");
    expect([...document.querySelectorAll<HTMLInputElement>("input")].map((i) => i.value)).toContain("CB CARREFOUR");
  });

  it("s'ouvre sur les règles depuis Réglages", async () => {
    expect(target.querySelector("#regles")).toBeNull();
    openRules();
    await settle();
    expect(nav.view).toBe("budget");
    expect(target.querySelector("#regles")).not.toBeNull();
  });
});
