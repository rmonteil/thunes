// Budget › Bilan du mois (monthly recap): the page displays what the engine computes, leads to
// the month's transactions and removes the read recap from "À faire" (to-do).
import { flushSync, mount, tick, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: any }[] = [];
const RECAP = {
  month: "2026-11",
  label: "novembre 2026",
  from: "2026-11-01",
  to: "2026-11-30",
  complete: true,
  worth: { start_cents: 2_000_000, end_cents: 2_060_000, delta_cents: 60_000, pct: 0.03, savings_cents: 45_000, market_cents: 15_000, by_category: [{ category: "liquidites", start_cents: 2_000_000, end_cents: 2_060_000, delta_cents: 60_000 }] },
  flows: {
    current: { month: "2026-11", income_cents: 300_000, expense_cents: 240_000, placed_cents: 0, left_cents: 60_000, rate: 0.2 },
    previous: { month: "2026-10", income_cents: 300_000, expense_cents: 135_000, placed_cents: 0, left_cents: 165_000, rate: 0.55 },
    average: { month: "moyenne", income_cents: 300_000, expense_cents: 135_000, placed_cents: 0, left_cents: 165_000, rate: 0.55 },
    average_months: 3,
  },
  expenses: [{ key: "depense:alimentation", amount_cents: 70_000, previous_cents: 40_000, average_cents: 40_000, planned_cents: null, unusual: true }],
  incomes: [{ key: "revenu:salaire", amount_cents: 300_000, previous_cents: 300_000, average_cents: null, planned_cents: null, unusual: false }],
  unusual_ops: [{ id: 9, account_id: 1, date: "2026-11-20", label: "MAGASIN ELECTROMENAGER", category_key: "depense:shopping", amount_cents: 60_000, usual_cents: null }],
  budget: null,
  highlights: ["Ton patrimoine net a gagné 600 € (+3 %).", "Poste en hausse : courses, 700 € au lieu de 400 € d'habitude."],
  has_history: true,
  first_month: "2026-08",
  current_month: "2026-12",
};
const GAP = { id: "recap:2026-11", area: "echeances", weight: "utile", title: "Ton bilan de novembre est prêt", why: "", fix: null, account_id: null, due: "2026-12-10", dismissable: true };

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: any) => {
    calls.push({ cmd, args });
    if (cmd === "monthly_recap") return RECAP;
    if (cmd === "data_gaps") return { score: 50, checks: 1, gaps: [], dismissed: [] };
    return null;
  }),
}));

import Recap from "../lib/Recap.svelte";
import { gaps } from "../lib/gaps.svelte";
import { history, nav, openRecap } from "../lib/nav.svelte";

async function settle() {
  for (let i = 0; i < 5; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}

beforeEach(() => {
  calls.length = 0;
  history.stack.length = 0;
  nav.view = "budget";
  nav.budgetTab = "flux";
});

describe("monthly recap", () => {
  it("openRecap leads to Budget › Bilan du mois for the requested month", () => {
    openRecap("2026-10");
    expect([nav.view, nav.budgetTab, nav.recapMonth]).toEqual(["budget", "bilan", "2026-10"]);
    nav.recapMonth = null;
  });

  it("shows the essentials, rising categories and unusual expenses, and dismisses the read recap", async () => {
    gaps.report = { score: 50, checks: 1, gaps: [GAP as any], dismissed: [] } as any;
    const target = document.createElement("div");
    document.body.appendChild(target);
    const c = mount(Recap, { target, props: { scope: { persons: [], categories: [] } as any } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Bilan de novembre 2026");
    expect(text).toContain("Poste en hausse : courses");
    expect(text).toContain("en hausse");
    expect(text).toContain("MAGASIN ELECTROMENAGER");
    expect(text).toContain("nouvelle dépense");
    expect(calls.some((x) => x.cmd === "dismiss_data_gap" && x.args.id === "recap:2026-11")).toBe(true);
    // Clicking a category opens its transactions for the month.
    const btn = [...target.querySelectorAll("button")].find((b) => b.textContent === "Courses")!;
    btn.click();
    expect([nav.budgetTab, nav.opsPreset?.category, nav.opsPreset?.from, nav.opsPreset?.to]).toEqual(["operations", "depense:alimentation", "2026-11-01", "2026-11-30"]);
    unmount(c);
  });
});
