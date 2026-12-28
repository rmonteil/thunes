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
const CASH_FLOW = {
  from: "2026-11-01",
  to: "2026-11-30",
  income_cents: 300_000,
  expense_cents: 240_000,
  savings_cents: 0,
  nodes: [
    { side: "in", kind: "category", keys: ["revenu:salaire"], amount_cents: 300_000 },
    { side: "out", kind: "category", keys: ["depense:alimentation"], amount_cents: 70_000 },
    { side: "out", kind: "other_expenses", keys: ["depense:shopping", "depense:transport"], amount_cents: 170_000 },
    { side: "out", kind: "left", keys: [], amount_cents: 60_000 },
  ],
  per_hundred: "Sur 100 € gagnés : 57 € en autres dépenses, 23 € en courses, 20 € restés sur tes comptes.",
};
const GAP = { id: "recap:2026-11", area: "echeances", weight: "utile", title: "Ton bilan de novembre est prêt", why: "", fix: null, account_id: null, due: "2026-12-10", dismissable: true };

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: any) => {
    calls.push({ cmd, args });
    if (cmd === "monthly_recap") return RECAP;
    if (cmd === "cash_flow") return CASH_FLOW;
    if (cmd === "list_accounts") return [{ id: 1, name: "Courant" }, { id: 3, name: "Compte joint" }];
    if (cmd === "data_gaps") return { score: 50, checks: 1, gaps: [], dismissed: [] };
    return null;
  }),
}));

// Charts are drawn on a canvas, not in jsdom.
vi.mock("../lib/echarts", () => ({ loadEcharts: () => new Promise(() => {}) }));

import Recap from "../lib/Recap.svelte";
import { people, scope } from "../lib/scope.svelte";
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

  it("shows where the money goes for the month, then for the whole year", async () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const c = mount(Recap, { target, props: { scope: { persons: [], categories: [] } as any } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Où va ton argent");
    expect(text).toContain("Sur 100 € gagnés : 57 € en autres dépenses");
    expect(calls.find((x) => x.cmd === "cash_flow")?.args).toMatchObject({ month: "2026-11", year: false });
    const yearBtn = [...target.querySelectorAll("button, [role=radio]")].find((b) => b.textContent?.trim() === "Année 2026") as HTMLElement;
    yearBtn.click();
    await settle();
    expect(calls.filter((x) => x.cmd === "cash_flow").at(-1)?.args).toMatchObject({ month: "2026-11", year: true });
    unmount(c);
  });

  it("says how the joint account is split and lets the earner of a salary be chosen", async () => {
    people.list = [
      { id: 1, name: "Robin", relation: "moi", in_household: true, archived: false },
      { id: 2, name: "Léa", relation: "conjoint", in_household: true, archived: false },
    ] as any;
    scope.persons = [1];
    Object.assign(RECAP, {
      joint_splits: [{ account_id: 3, month: "2026-11", weight: 0.6, basis: "observed", shares: [{ person_id: 1, paid_cents: 120_000, share: 0.6 }, { person_id: 2, paid_cents: 80_000, share: 0.4 }] }],
      income_sources: [
        { account_id: 3, label: "VIR SALAIRE GLOBEX", category_key: "revenu:salaire", amount_cents: 200_000, person_id: null, how: "unknown" },
        { account_id: 1, label: "VIR SALAIRE ACME", category_key: "revenu:salaire", amount_cents: 300_000, person_id: 1, how: "holder" },
      ],
      maybe_joint: [{ account_id: 1, holder_id: 1, others: [2] }],
    });
    const target = document.createElement("div");
    document.body.append(target);
    const app = mount(Recap, { target, props: { scope: { persons: [1], categories: [] } } });
    await settle();
    const text = target.textContent!.replace(/[\u00a0\u202f]/g, " ");
    expect(text).toContain("Compte joint : dépenses de novembre 2026 comptées à 60 % pour Robin");
    expect(text).toContain("Léa 40 % (800 € versés)");
    expect(text).toContain("est au nom de Robin seulement, mais il reçoit aussi les revenus de Léa");
    expect(text).toContain("Thunes ne sait pas qui gagne « VIR SALAIRE GLOBEX »");
    const select = target.querySelector<HTMLSelectElement>('select[aria-label="Qui gagne « VIR SALAIRE GLOBEX »"]')!;
    select.value = "2";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    expect(calls.find((c) => c.cmd === "set_income_earner")?.args).toEqual({ accountId: 3, label: "VIR SALAIRE GLOBEX", personId: 2 });
    unmount(app);
    scope.persons = [];
    people.list = [];
  });
});
