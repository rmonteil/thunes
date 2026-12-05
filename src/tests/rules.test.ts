// Règles de catégorisation écrites à la main : motif proposé, phrase résumée,
// et éditeur (aperçu en direct puis enregistrement de la règle complète).
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "preview_category_rule")
      return {
        matched: 2, changed: 1, manual: 1, other_rule: 0, total_cents: -2698, first: "2026-10-01", last: "2026-11-01",
        samples: [
          { id: 2, account_id: 1, date: "2026-11-01", label: "PRLV NETFLIX 1234", counterparty: null, amount_cents: -1349, before_key: "inconnu", after_key: "depense:loisirs", manual: false },
          { id: 1, account_id: 1, date: "2026-10-01", label: "PRLV NETFLIX 1233", counterparty: null, amount_cents: -1349, before_key: "depense:autre", after_key: "depense:autre", manual: true },
        ],
      };
    if (cmd === "save_category_rule") return 1;
    return null;
  }),
}));

import RuleEditor from "../lib/RuleEditor.svelte";
import { RULE_CHOICES, RULE_GROUPS, describeRule, patternSuggestions, suggestPattern } from "../lib/financeLabels";

describe("motif proposé et résumé", () => {
  it("prend le début du libellé, sans date ni numéro", () => {
    expect(suggestPattern("CB CARREFOUR CITY 12/11")).toEqual({ pattern: "CB CARREFOUR CITY", kind: "commence_par" });
    expect(suggestPattern("Prlv Netflix.com 4512")).toEqual({ pattern: "PRLV NETFLIX.COM", kind: "commence_par" });
    expect(suggestPattern("12/11 PAIEMENT FREE MOBILE")).toEqual({ pattern: "PAIEMENT FREE MOBILE", kind: "contient" });
  });

  it("propose des motifs tirés des libellés, les non classés d'abord", () => {
    const s = patternSuggestions([
      { label: "CB CARREFOUR 12/11", category_key: "depense:alimentation" },
      { label: "CB CARREFOUR 13/11", category_key: "depense:alimentation" },
      { label: "CB CARREFOUR 14/11", category_key: "depense:alimentation" },
      { label: "PRLV NETFLIX 4512", category_key: "inconnu" },
      { label: "12", category_key: "inconnu" },
    ]);
    expect(s.map((x) => x.label)).toEqual(["PRLV NETFLIX", "CB CARREFOUR"]);
    expect(s[0]).toMatchObject({ kind: "commence_par", hint: "1 non classée" });
    expect(s[1].hint).toBe("3 opérations");
  });

  it("range toutes les catégories en groupes, sans en perdre", () => {
    expect(RULE_GROUPS.flatMap((g) => g.choices).length).toBe(RULE_CHOICES.length);
  });

  it("résume une règle en une phrase", () => {
    const cat = { type: "depense", kind: "loisirs" } as const;
    expect(describeRule({ pattern: "netflix", category: cat })).toBe("Opérations dont le libellé contient « netflix »");
    expect(
      describeRule({ pattern: "CB", kind: "commence_par", sens: "debit", min_cents: 1349, max_cents: 1349, account_id: 3, except: "PRIME", category: cat }, () => "Compte joint").replace(/[\u00a0\u202f]/g, " "),
    ).toBe("Sorties dont le libellé commence par « CB » · sauf « PRIME » · de 13,49 € exactement · sur Compte joint");
  });
});

describe("éditeur de règle", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  let saved: number | null = null;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    saved = null;
    target = document.body.appendChild(document.createElement("div"));
    app = mount(RuleEditor, {
      target,
      props: { accounts: [], initial: { pattern: "PRLV NETFLIX", kind: "commence_par" }, onClose: () => {}, onSaved: (n: number) => (saved = n) },
    });
    flushSync();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
    vi.useRealTimers();
  });

  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await vi.advanceTimersByTimeAsync(300);
      await tick();
    }
    flushSync();
  };
  const select = (label: string, value: string) => {
    const el = target.querySelector<HTMLSelectElement>(`select[aria-label='${label}']`)!;
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  const type = (label: string, value: string) => {
    const el = target.querySelector<HTMLInputElement>(`input[aria-label='${label}']`)!;
    el.value = value;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };

  it("montre l'aperçu puis enregistre la règle avec ses conditions", async () => {
    // Sans catégorie : pas d'aperçu, bouton désactivé.
    await settle();
    expect(calls.some((c) => c.cmd === "preview_category_rule")).toBe(false);
    expect(target.textContent).toContain("Choisis la catégorie");

    select("Catégorie", "depense:loisirs");
    target.querySelector<HTMLButtonElement>("button.link")!.click();
    flushSync();
    target.querySelector<HTMLButtonElement>("button[role='radio'][aria-checked='false']:nth-child(2)")!.click();
    select("Condition sur le montant", "exact");
    type("Montant", "13,49");
    await settle();

    expect(target.textContent).toContain("2 opérations trouvées");
    expect(target.textContent).toContain("Reclasser aussi 1 opération");
    const preview = calls.filter((c) => c.cmd === "preview_category_rule").at(-1)!;
    expect(preview.args.rule).toMatchObject({ pattern: "PRLV NETFLIX", kind: "commence_par", sens: "debit", min_cents: 1349, max_cents: 1349 });

    target.querySelector<HTMLFormElement>("form")!.requestSubmit();
    await settle();
    const save = calls.find((c) => c.cmd === "save_category_rule")!;
    expect(save.args).toMatchObject({
      index: null,
      reclassify: false,
      rule: { pattern: "PRLV NETFLIX", kind: "commence_par", sens: "debit", min_cents: 1349, max_cents: 1349, account_id: null, category: { type: "depense", kind: "loisirs" } },
    });
    expect(saved).toBe(1);
  });

  it("signale un montant illisible", async () => {
    select("Catégorie", "depense:loisirs");
    target.querySelector<HTMLButtonElement>("button.link")!.click();
    flushSync();
    select("Condition sur le montant", "exact");
    type("Montant", "abc");
    await settle();
    expect(target.textContent).toContain("Montant illisible");
    expect(target.querySelector<HTMLButtonElement>("button.primary")!.disabled).toBe(true);
  });
});
