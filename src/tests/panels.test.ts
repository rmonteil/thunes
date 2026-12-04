// Non-régression : le panneau « Mon budget » se fermait tout seul pendant la saisie.
// Chaque enregistrement (500 ms après la frappe) rechargeait les données de l'écran
// principal, qui recréait tout l'écran Budget (`{#key}`) : le panneau se refermait.
// Une synchro bancaire en arrière-plan avait le même effet.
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

describe("panneau Mon budget", () => {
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

  it("reste ouvert et garde la saisie quand on tape puis que les données se rechargent", async () => {
    const onRefresh = vi.fn();
    app = mount(BudgetHarness, { target, props: { onRefresh } });
    await settle();

    const open = [...target.querySelectorAll("button")].find((b) => /budget/i.test(b.textContent ?? ""))!;
    open.click();
    flushSync();
    expect(target.querySelector('aside[aria-label="Mon budget"]')).not.toBeNull();

    // Saisie dans un champ du panneau.
    const label = target.querySelector<HTMLInputElement>('aside input[placeholder="Libellé (facultatif)"]')!;
    label.value = "Salaire net";
    label.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();

    // L'enregistrement automatique part, puis l'écran principal recharge les données.
    const before = calls.filter((c) => c === "operations_overview").length;
    await settle();
    expect(calls).toContain("save_finance_profile");
    expect(onRefresh).toHaveBeenCalled();
    // Les chiffres ont bien été rechargés…
    expect(calls.filter((c) => c === "operations_overview").length).toBeGreaterThan(before);
    // … sans fermer le panneau ni perdre la saisie.
    expect(target.querySelector('aside[aria-label="Mon budget"]')).not.toBeNull();
    expect(target.querySelector<HTMLInputElement>('aside input[placeholder="Libellé (facultatif)"]')!.value).toBe("Salaire net");

    // Une synchro en arrière-plan (nouvelle version des données) ne le ferme pas non plus.
    (app as unknown as { bump: () => void }).bump();
    await settle();
    expect(target.querySelector('aside[aria-label="Mon budget"]')).not.toBeNull();
  });
});

describe("écran principal", () => {
  it("ne recrée pas les écrans à chaque rechargement des données ou changement de thème", () => {
    // `{#key …}` détruit et recrée tout ce qu'il contient : panneaux fermés, saisie perdue.
    expect(page).not.toMatch(/\{#key\s+(dataVersion|dataKey|themeKey)/);
  });
});
