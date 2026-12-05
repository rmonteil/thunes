// Non-régression : le budget prévu (autrefois un panneau « Mon budget », saisi sur
// place depuis la v0.56) se fermait tout seul pendant la saisie. Chaque enregistrement
// (500 ms après la frappe) rechargeait les données de l'écran principal, qui recréait
// tout l'écran Budget (`{#key}`). Une synchro bancaire en arrière-plan avait le même effet.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: string[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    calls.push(cmd);
    switch (cmd) {
      case "finance_profile":
        return {
          incomes: [{ id: "a", kind: "salaire", label: "Salaire", amount_cents: 300000, frequency: "mensuel", person_id: null }],
          expenses: [],
          accounts: {},
          withdrawal_rate: 0.04,
          fire_annual_spending_cents: null,
          fire_include_main_residence: false,
          savings_source: "auto",
          emergency_target_months: 6,
          inflation: 0.02,
          category_rules: [],
        };
      case "operations_overview":
        return {
          operations: [], total: 0, income_cents: 0, expense_cents: 0, savings_cents: 0, first: null, last: null,
          months: [], avg_income_cents: 0, avg_expense_cents: 0, categories: [], top_counterparties: [],
          largest_expenses: [], coverage: [], unknown_share: 0,
        };
      case "finance_indicators":
        return { budget: { auto_loan_monthly_cents: 0 } };
      default:
        return null;
    }
  }),
}));

import BudgetHarness from "./BudgetHarness.svelte";
import page from "../routes/+page.svelte?raw";

async function settle() {
  for (let i = 0; i < 5; i++) {
    await vi.advanceTimersByTimeAsync(600);
    await tick();
  }
}

describe("budget prévu, saisi sur place", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    target.remove();
    vi.useRealTimers();
  });

  const editor = () => target.querySelector("#budget-postes");
  const salary = () => target.querySelector<HTMLInputElement>('#budget-postes input[aria-label="Montant : Salaire net versé"]');

  it("reste ouvert et garde la saisie quand on tape puis que les données se rechargent", async () => {
    const onRefresh = vi.fn();
    app = mount(BudgetHarness, { target, props: { onRefresh } });
    await settle();

    // Plus de panneau latéral : le budget s'ouvre dans la page.
    const open = [...target.querySelectorAll("button")].find((b) => /budget/i.test(b.textContent ?? ""))!;
    open.click();
    flushSync();
    expect(target.querySelector("aside")).toBeNull();
    expect(editor()?.textContent).toContain("Mon budget prévu");

    // Saisie d'un revenu prévu.
    const input = salary()!;
    input.value = "3 500";
    input.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    expect(salary()!.value.replace(/\s/g, " ")).toBe("3 500");

    // L'enregistrement automatique part, puis l'écran principal recharge les données.
    const before = calls.filter((c) => c === "operations_overview").length;
    await settle();
    expect(calls).toContain("save_finance_profile");
    expect(onRefresh).toHaveBeenCalled();
    expect(calls.filter((c) => c === "operations_overview").length).toBeGreaterThan(before);
    // … sans refermer la saisie ni perdre ce qui a été tapé.
    expect(editor()).not.toBeNull();
    expect(salary()!.value.replace(/\s/g, " ")).toBe("3 500");

    // Une synchro en arrière-plan (nouvelle version des données) ne la ferme pas non plus.
    (app as unknown as { bump: () => void }).bump();
    await settle();
    expect(editor()).not.toBeNull();

    // « Terminé » referme.
    [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Terminé")!.click();
    flushSync();
    expect(target.querySelector("#budget-postes input")).toBeNull();
  });

  it("une cible saisie sur un poste sans ligne crée la ligne, par an pour les impôts", async () => {
    app = mount(BudgetHarness, { target, props: {} });
    await settle();
    [...target.querySelectorAll("button")].find((b) => /budget/i.test(b.textContent ?? ""))!.click();
    flushSync();
    const add = target.querySelector<HTMLSelectElement>('#budget-postes select[aria-label="Ajouter un poste"]')!;
    add.value = "impots";
    add.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    const unit = target.querySelector<HTMLSelectElement>('#budget-postes select[aria-label="Unité : Impôts"]')!;
    expect(unit.value).toBe("annuel");
    const amount = target.querySelector<HTMLInputElement>('#budget-postes input[aria-label="Budget prévu : Impôts"]')!;
    amount.value = "1 100";
    amount.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    await settle();
    expect(calls).toContain("save_finance_profile");
    expect(target.querySelector("#budget-postes tfoot")?.textContent).toMatch(/92\s*€/);
  });
});

describe("écran principal", () => {
  it("ne recrée pas les écrans à chaque rechargement des données ou changement de thème", () => {
    // `{#key …}` détruit et recrée tout ce qu'il contient : panneaux fermés, saisie perdue.
    expect(page).not.toMatch(/\{#key\s+(dataVersion|dataKey|themeKey)/);
  });
});
