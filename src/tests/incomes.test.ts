// Planned income filled from the operations (« Reprendre d'après mes opérations »):
// person by person, payslip-tracked salaries untouched, bonuses entered per year.
import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import BudgetLines from "$lib/BudgetLines.svelte";
import type { FinanceProfile } from "$lib/api";

const profile = () =>
  ({
    incomes: [
      { id: "r", person_id: 1, label: "", kind: "salaire", amount_cents: 3_300_00, frequency: "mensuel", from_payslips: true, from_invoices: false },
      { id: "l", person_id: 2, label: "", kind: "salaire", amount_cents: 2_000_00, frequency: "mensuel", from_payslips: false, from_invoices: false },
    ],
    expenses: [],
    accounts: {},
    category_rules: [],
  }) as unknown as FinanceProfile;

const persons = [{ id: 1, name: "Robin" }, { id: 2, name: "Léa" }];
const measured = [
  { person_id: 1, key: "revenu:salaire", monthly_cents: 3_280_00 },
  { person_id: 2, key: "revenu:salaire", monthly_cents: 2_512_00 },
  { person_id: 2, key: "revenu:prime", monthly_cents: 100_00 },
  { person_id: null, key: "revenu:loyers", monthly_cents: 85_00 },
];

function setup(selected: number[] = []) {
  const target = document.body.appendChild(document.createElement("div"));
  const p = profile();
  const app = mount(BudgetLines, { target, props: { profile: p, persons, measuredIncome: measured, selected, onDone: () => {} } });
  const fill = () => [...target.querySelectorAll("button")].find((b) => b.textContent?.includes("Reprendre d'après mes opérations"));
  return { target, p, fill, done: () => { unmount(app); target.remove(); } };
}

describe("planned income from the operations", () => {
  it("fills each person's income, leaves payslip-tracked salaries alone", () => {
    const { p, fill, done } = setup();
    fill()!.click();
    flushSync();
    const of = (person: number | null, kind: string) => p.incomes.find((l) => l.person_id === person && l.kind === kind);
    expect(of(1, "salaire")!.amount_cents).toBe(3_300_00);
    expect(of(2, "salaire")!.amount_cents).toBe(2_510_00);
    // A bonus is entered per year.
    expect(of(2, "prime")).toMatchObject({ amount_cents: 1_200_00, frequency: "annuel" });
    // Rounded to 10 €.
    expect(of(null, "loyers")!.amount_cents).toBe(90_00);
    done();
  });

  it("with a person filter, household lines are not filled and others' lines are flagged", () => {
    const { target, p, fill, done } = setup([1]);
    fill()!.click();
    flushSync();
    expect(p.incomes.some((l) => l.person_id === null)).toBe(false);
    expect(target.textContent).toContain("Revenu de Léa : il ne compte pas dans les chiffres de ton filtre.");
    done();
  });
});
