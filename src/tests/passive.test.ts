// Revenus et impôt › Revenus du patrimoine (Income and tax › Investment income): key figures,
// livrets (savings accounts) by fortnight, rents, dividends, tips and links to the other screens.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const split = (i: number, r: number, d: number) => ({ interest_cents: i, rents_cents: r, dividends_cents: d, total_cents: i + r + d });
let report: Record<string, unknown>;
const base = () => ({
  as_of: "2026-12-05",
  monthly_cents: 52_000,
  last_12m: split(24_000, 540_000, 60_000),
  next_12m: split(30_000, 540_000, 60_000),
  months: [{ month: "2026-11", ...split(2_000, 45_000, 0) }, { month: "2026-12", ...split(400, 45_000, 8_500) }],
  years: [
    { year: 2025, ...split(21_500, 540_000, 40_000), estimated: false, done_cents: 601_500, interest_from_bank: true, partial: false },
    { year: 2026, ...split(25_000, 540_000, 60_000), estimated: true, done_cents: 600_000, interest_from_bank: false, partial: false },
  ],
  projection: [{ year: 2027, ...split(30_000, 540_000, 60_000), estimated: true, done_cents: 0, interest_from_bank: false, partial: false }],
  livrets: [
    { account_id: 1, name: "Livret A Bourso", institution: "BoursoBank", kind: "livret_a", balance_cents: 1_500_000, rate: 0.017, rate_source: "reglemente",
      earned_ytd_cents: 23_000, this_year_cents: 25_000, next_12m_cents: 25_500, last_year_paid_cents: 21_500, last_year_estimated_cents: 21_400,
      tax_rate: 0, known_since: "2020-01-01", below_inflation: true },
    { account_id: 2, name: "Livret Plus", institution: "Banque", kind: "autre_livret", balance_cents: 300_000, rate: 0.01, rate_source: "suppose",
      earned_ytd_cents: 2_700, this_year_cents: 3_000, next_12m_cents: 3_000, last_year_paid_cents: null, last_year_estimated_cents: 2_900,
      tax_rate: 0.314, known_since: "2022-01-01", below_inflation: true },
  ],
  rents: { source: "operations", last_12m_cents: 540_000, monthly_cents: 45_000, rental_properties: 1,
    lines: [{ label: "VIR M DUPONT", last_12m_cents: 540_000, count: 12, last_date: "2026-12-05" }] },
  dividends: { source: "operations", last_12m_cents: 60_000, last_12m_gross_cents: 70_000, last_12m_tax_cents: 10_000,
    lines: [{ label: "TotalEnergies", last_12m_cents: 60_000, count: 4, last_date: "2026-10-01" }] },
  expenses_monthly_cents: 250_000,
  coverage: 0.21,
  fire_possible_monthly_cents: 140_000,
  fire_target_cents: 75_000_000,
  fire_progress: 0.56,
  next_quinzaine: "2026-12-16",
  deposit_by: "2026-12-15",
  inflation: 0.02,
  tips: [{ title: "Verse sur tes livrets au plus tard le 15 décembre", detail: "Les intérêts se comptent par quinzaine.", view: null, tab: null },
    { title: "Il manque 1 980 € par mois pour couvrir tes dépenses", detail: "…", view: "objectifs", tab: "plan" }],
  empty: false,
  upcoming: [
    { date: "2026-12-05", kind: "rent", label: "VIR M DUPONT", amount_cents: 45_000, monthly: true, account_id: null },
    { date: "2026-12-31", kind: "interest", label: "Livret A Bourso", amount_cents: 25_000, monthly: false, account_id: 1 },
    { date: "2027-01-02", kind: "dividend", label: "TotalEnergies", amount_cents: 15_000, monthly: false, account_id: null },
  ],
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === "passive_income" ? JSON.parse(JSON.stringify(report)) : null)),
}));

vi.mock("../lib/Chart.svelte", async () => await import("./ChartStub.svelte"));

import PassiveIncome from "../lib/PassiveIncome.svelte";
import { nav } from "../lib/nav.svelte";

const settle = async () => {
  for (let i = 0; i < 4; i++) {
    await vi.advanceTimersByTimeAsync(50);
    await tick();
  }
  flushSync();
};

describe("passive income", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    report = base();
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    target.remove();
    vi.useRealTimers();
  });

  it("shows what you earn, the share of expenses covered and what the plan makes possible", async () => {
    app = mount(PassiveIncome, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toMatch(/520\s€/);
    expect(text).toMatch(/21\s%/);
    expect(text).toMatch(/1\s400\s€/);
    expect(text).toContain("Livret A Bourso");
    expect(text).toContain("relevé");
    expect(text).toContain("imposé à 31,4 %");
    expect(text).toContain("VIR M DUPONT");
    expect(text).toContain("TotalEnergies");
    expect(text).toContain("au plus tard le 15 décembre");
  });

  it("an assumed rate leads to the savings account sheet, a tip to its screen", async () => {
    app = mount(PassiveIncome, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const rate = [...target.querySelectorAll("button")].find((b) => b.textContent?.includes("indiquer le taux"))!;
    rate.click();
    expect(nav.openAccountId).toBe(2);
    expect(nav.focusField).toBe("interest_rate");
    const tip = [...target.querySelectorAll("button")].find((b) => b.textContent === "Y aller")!;
    tip.click();
    expect([nav.view, nav.goalsTab]).toEqual(["objectifs", "plan"]);
  });

  it("lists what is coming in, month by month, and a livret leads to its sheet", async () => {
    app = mount(PassiveIncome, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const cal = target.querySelector(".calendar")!;
    const months = [...cal.querySelectorAll(".cal-month")].map((m) => m.textContent);
    expect(months).toEqual(["décembre 2026", "janvier 2027"]);
    expect(cal.textContent).toContain("puis chaque mois");
    expect(cal.textContent).toMatch(/≈\s250\s€/);
    const livret = [...cal.querySelectorAll("button")].find((b) => b.textContent === "Livret A Bourso")!;
    livret.click();
    expect(nav.openAccountId).toBe(1);
  });

  it("with nothing to track, offers to add an account or a property", async () => {
    report = { ...base(), empty: true, livrets: [] };
    app = mount(PassiveIncome, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    expect(target.textContent).toContain("Pas encore de revenus passifs suivis");
    expect(target.textContent).toContain("Ajouter un bien");
  });
});
