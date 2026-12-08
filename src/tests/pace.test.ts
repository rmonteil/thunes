// Budget › Vue d'ensemble: spending of the current month next to last month's
// and to the planned budget ("Dépenses du mois").
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let pace: Record<string, unknown> | null;
let expenses: Record<string, unknown>[];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    switch (cmd) {
      case "finance_profile":
        return { incomes: [], expenses, accounts: {}, category_rules: [] };
      case "operations_overview":
        return {
          operations: [], total: 12, income_cents: 300_000, expense_cents: 150_000, savings_cents: 0, first: "2026-12-01", last: "2026-12-08",
          months: [{ month: "2026-12", income_cents: 300_000, expense_cents: 150_000, savings_cents: 0, by_category: {} }],
          avg_income_cents: 300_000, avg_expense_cents: 150_000, categories: [], top_counterparties: [], largest_expenses: [],
          coverage: [], unknown_share: 0, subcategories: [],
        };
      case "finance_indicators":
        return { budget: { auto_loan_monthly_cents: 0, loan_principal_monthly_cents: 0 }, forecast: { available: false }, savings: { source: "operations", rate: null } };
      case "spending_pace":
        return pace;
      default:
        return null;
    }
  }),
}));
vi.mock("../lib/Chart.svelte", async () => await import("./ChartStub.svelte"));

import CashFlow from "../lib/CashFlow.svelte";
import { nav } from "../lib/nav.svelte";

const settle = async () => {
  for (let i = 0; i < 4; i++) {
    await vi.advanceTimersByTimeAsync(50);
    await tick();
  }
  flushSync();
};

const base = () => ({
  month: "2026-12", days_in_month: 31, today_day: 8,
  current: [0, 2_000, 2_000, 40_000, 41_000, 45_000, 47_000, 50_000],
  previous_month: "2026-11", previous: Array.from({ length: 30 }, (_, i) => (i + 1) * 3_000),
  spent_cents: 50_000, previous_same_day_cents: 24_000, previous_total_cents: 90_000, previous_empty: false,
  budgeted: [0, 2_000, 2_000, 40_000, 41_000, 45_000, 47_000, 50_000], budgeted_spent_cents: 50_000,
});

describe("spending pace of the month", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    pace = base();
    expenses = [{ id: "c", kind: "alimentation", label: "Courses", amount_cents: 62_000, frequency: "mensuel", person_id: null }];
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    target.remove();
    vi.useRealTimers();
  });

  it("shows what is spent, what is left in the budget and the gap with last month", async () => {
    app = mount(CashFlow, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const card = target.querySelector(".pace")!;
    expect(card.textContent).toContain("Dépenses du mois");
    expect(card.textContent).toMatch(/Dépensé au 8 décembre\s*500\s€/);
    expect(card.textContent).toMatch(/Reste à dépenser ce mois-ci\s*120\s€/);
    expect(card.textContent).toMatch(/260\s€ de plus cette fois/);
    [...card.querySelectorAll("button")].find((b) => b.textContent === "Voir les opérations")!.click();
    expect(nav.view).toBe("budget");
  });

  it("a budget of a few items is compared with the spending on those items", async () => {
    // 500 € spent, of which 300 € on the budgeted groceries: 320 € left, not 120 €.
    pace = { ...base(), budgeted: [0, 0, 0, 10_000, 10_000, 20_000, 25_000, 30_000], budgeted_spent_cents: 30_000 };
    app = mount(CashFlow, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const card = target.querySelector(".pace")!;
    expect(card.textContent).toMatch(/Reste à dépenser ce mois-ci\s*320\s€/);
    expect(card.textContent).toMatch(/sur les postes budgétés : 300\s€ dépensés sur 620\s€ prévus/);
  });

  it("without a budget nor a last month, only what is spent", async () => {
    expenses = [];
    pace = { ...base(), previous_empty: true, previous: [], budgeted: [], budgeted_spent_cents: 0 };
    app = mount(CashFlow, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const card = target.querySelector(".pace")!;
    expect(card.textContent).not.toContain("Reste à dépenser");
    expect(card.textContent).not.toContain("Mois dernier");
  });
});
