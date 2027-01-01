import { describe, expect, it } from "vitest";
import { addMonths, applyTable, draftFromLoan, emptyDraft, loanFromDraft, loanWarnings, parseDuration } from "../lib/loans";
import type { Loan, ParsedTable } from "../lib/api";

const base: Loan = {
  label: "Prêt principal",
  kind: "amortissable",
  amount_cents: 220_000_00,
  rate_pct: 3.4,
  months: 300,
  start_date: "2025-03-05",
  deferral: "aucun",
  deferral_months: 0,
  steps: [],
  insurance: { rate_pct: 0.3, base: "initial", monthly_cents: null, borrowers: [{ person_id: 1, quota_pct: 100 }, { person_id: 2, quota_pct: 100 }] },
  fees_cents: 1_000_00,
  guarantee_cents: 2_400_00,
  prepayments: [{ date: "2027-01-10", amount_cents: 10_000_00, keep_payment: true, penalty_cents: 0 }],
  bank_schedule: [],
};

describe("loan entry", () => {
  it("reads back a saved loan identically", () => {
    const d = draftFromLoan(base);
    expect(d.firstDue).toBe("2025-04-05");
    expect(d.insuranceMode).toBe("taux");
    expect(loanFromDraft(d, "2025-03-01")).toEqual(base);
  });

  it("durations in years or months", () => {
    expect(parseDuration("25")).toBe(300);
    expect(parseDuration("25 ans")).toBe(300);
    expect(parseDuration("180 mois")).toBe(180);
    expect(parseDuration("240")).toBe(240);
    expect(parseDuration("0")).toBeNull();
  });

  it("1st installment defaults to one month after purchase, disbursement one month before", () => {
    const d = { ...emptyDraft(), amount: "100 000", rate: "3", duration: "20" };
    const l = loanFromDraft(d, "2025-01-31") as Loan;
    expect(addMonths("2025-01-31", 1)).toBe("2025-02-28");
    expect(l.start_date).toBe("2025-01-28");
    expect(l.amount_cents).toBe(100_000_00);
  });

  it("PTZ without rate = 0 %, readable errors", () => {
    const ptz = loanFromDraft({ ...emptyDraft(), kind: "ptz", amount: "40000", rate: "", duration: "20" }, "2025-01-01") as Loan;
    expect(ptz.rate_pct).toBe(0);
    expect(loanFromDraft({ ...emptyDraft(), amount: "", label: "PTZ" }, "2025-01-01")).toMatch(/PTZ/);
    const bad = { ...emptyDraft(), amount: "1000", rate: "1", insuranceMode: "taux" as const, insuranceRate: "0,3", borrowers: [{ person_id: 1, quota: "150" }] };
    expect(loanFromDraft(bad, "2025-01-01")).toMatch(/quotité/);
  });

  it("warns about a suspicious insurance rate or coverage shares", () => {
    const d = { ...emptyDraft(), amount: "200000", rate: "34", insuranceMode: "taux" as const, insuranceRate: "3", borrowers: [{ person_id: 1, quota: "50" }] };
    const w = loanWarnings(d, { price: 250_000_00, purchaseDate: "2025-01-01" });
    expect(w.rate).toMatch(/3,4/);
    expect(w.insurance).toBeTruthy();
    expect(w.quota).toMatch(/50 %/);
  });

  it("warns when a step does not even cover the interest", () => {
    const d = { ...emptyDraft(), amount: "100000", rate: "3", steps: [{ months: "12", payment: "100" }] };
    expect(loanWarnings(d, { price: 0, purchaseDate: "" }).steps).toMatch(/250/);
    expect(loanWarnings({ ...d, steps: [{ months: "12", payment: "300" }] }, { price: 0, purchaseDate: "" }).steps).toBeUndefined();
  });

  it("the bank's schedule replaces the entered characteristics", () => {
    const t: ParsedTable = {
      rows: [{ date: "2025-04-05", payment_cents: 623_33, principal_cents: 0, interest_cents: 623_33, insurance_cents: 110_00, prepaid_cents: 0, penalty_cents: 0, remaining_cents: 220_000_00 }],
      dates_found: true, columns: [], skipped_lines: 0, anomalies: [],
      amount_cents: 220_000_00, months: 300, first_due: "2025-04-05", last_due: "2050-03-05", rate_pct: 3.4,
      insurance: { rate_pct: 0, base: "initial", monthly_cents: 110_00, borrowers: [] },
      deferral: "partiel", deferral_months: 3, total_interest_cents: 0, total_insurance_cents: 0,
    };
    expect(applyTable(draftFromLoan(base), t, []).prepayments).toHaveLength(1);
    const d = applyTable(draftFromLoan(base), t, [], true);
    expect(d.bankSchedule).toHaveLength(1);
    expect(d.insuranceMode).toBe("montant");
    expect(d.insuranceMonthly).toBe("110");
    expect(d.borrowers).toHaveLength(2);
    expect(d.deferralMonths).toBe("3");
    expect(d.duration).toBe("25");
    // schedule issued after the early repayment: it already includes it
    expect(d.prepayments).toHaveLength(0);
  });
});
