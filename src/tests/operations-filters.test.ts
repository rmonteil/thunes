// Opérations (transactions): clear the search, reset all filters at once,
// and mark a month as "sans relevé" (no statement) from the alert (then undo it).
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let quiet: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "operations_overview":
        return {
          operations: [], total: 0, income_cents: 0, expense_cents: 0, savings_cents: 0, months: [], categories: [],
          coverage: [{ account_id: 4, first: "2021-01-05", last: "2021-05-20", count: 9, from_bank: 0, from_import: 9,
            gaps: ["2021-03", "2021-04"].filter((m) => !quiet.includes(m)), quiet }],
          tag_stats: [], all_tags: [], refunds_cents: 0, unknown_income_cents: 0, unknown_income_count: 0,
        };
      case "set_months_without_statement": {
        const months = args.months as string[];
        quiet = args.quiet ? [...quiet, ...months] : quiet.filter((m) => !months.includes(m));
        return months;
      }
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

const settle = async () => {
  for (let i = 0; i < 6; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
};

describe("Operations: filters and months without statement", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  beforeEach(async () => {
    calls.length = 0;
    quiet = [];
    target = document.body.appendChild(document.createElement("div"));
    const accounts = [{ id: 4, name: "LDD", kind: "ldds", archived: false }] as never;
    app = mount(Operations, { target, props: { accounts, onChanged: () => {} } });
    await settle();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const button = (text: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim().startsWith(text));
  const search = () => target.querySelector<HTMLInputElement>("input[aria-label='Rechercher']")!;

  it("clears the search and resets all filters", async () => {
    expect(button("↺ Réinitialiser les filtres")).toBeUndefined();
    search().value = "loyer";
    search().dispatchEvent(new Event("input", { bubbles: true }));
    const direction = target.querySelector<HTMLSelectElement>("select[aria-label='Sens']")!;
    direction.value = "debits";
    direction.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    // The cross only clears the text.
    target.querySelector<HTMLButtonElement>("button[aria-label='Effacer la recherche']")!.click();
    flushSync();
    expect(search().value).toBe("");
    expect(direction.value).toBe("debits");
    // Reset clears everything.
    button("↺ Réinitialiser les filtres")!.click();
    flushSync();
    expect(direction.value).toBe("tout");
    expect(button("↺ Réinitialiser les filtres")).toBeUndefined();
  });

  it("marks a month without statement from the alert, then undoes it", async () => {
    expect(target.textContent).toContain("Il manque sans doute des relevés");
    button("Aucun mouvement ce mois-là ?")!.click();
    flushSync();
    button("mars 2021")!.click();
    await settle();
    expect(calls.find((c) => c.cmd === "set_months_without_statement")?.args).toEqual({ accountId: 4, months: ["2021-03"], quiet: true });
    expect(target.textContent).toContain("mars 2021 noté sans relevé pour « LDD »");
    // The marked month can be restored.
    expect(button("mars 2021 ↺")).toBeDefined();
    button("Annuler")!.click();
    await settle();
    expect(quiet).toEqual([]);
  });
});
