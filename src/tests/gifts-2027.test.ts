// Transmission: the 2027 cash gift shows both readings of the law, and renouncing an
// inheritance is a simulation that can be undone.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

const P = (id: number, name: string, relation: string) =>
  ({ id, name, relation, birth_date: "1980-01-01", color: null, in_household: true, archived: false, death_date: null });
const status = {
  donor_id: 1, donee_id: 3, kinship: "ligne_directe", allowance_cents: 100_000_00, recalled_cents: 0, allowance_left_cents: 100_000_00,
  family_cash_left_cents: 70_000_00, family_cash_ceiling_cents: 70_000_00, flat_rate_left_cents: 150_000_00, family_cash_note: null,
  housing_left_cents: 0, tax_free_left_cents: 170_000_00, duties_estimated_cents: 0, duties_low_cents: 0, duties_paid_cents: 0,
  next_recharge: null, total_given_cents: 0,
};
const calls: [string, unknown][] = [];
const heir = (id: number, represents: [number, number] | null) =>
  ({ person_id: id, full: 1, usufruct: 0, bare: 0, value: 1, represents, represents_share: 0 });
const overview = (renounced: number[]) => {
  const id = renounced.includes(3) ? 4 : 3;
  return {
    setup: { union: null, provision: false, option: null }, options: [], gifts: [], as_of: "2027-01-01", years: 0,
    events: [{
      deceased_id: 1, after_id: null, insurance_cents: 0, cover_cents: 0, insurance_to_estate_cents: 0, insurance_deferred_cents: 0,
      duties_cents: 0, net_cents: 100, gifts_cents: 0, inherited_from_first_cents: 0,
      recipients: [{
        person_id: id, name: id === 3 ? "Léa" : "Lou", kinship: "ligne_directe", gifts_cents: 0, inheritance_cents: 100, full: 1, usufruct: 0, bare: 0,
        matrimonial_cents: 0, insurance_cents: 0, cover_cents: 0, recovered_cents: 0, duties_cents: 0, net_cents: 100, exempt: false,
        keeps_cents: 0, usufruct_base_cents: 0, represents: id === 4 ? 3 : null,
      }],
      succession: {
        deceased_id: 1, heirs: [], duties_cents: 0, civil_recall: [], outside_share_excess_cents: 0, bequests: [], bequests_reduced_cents: 0,
        estate: {
          value_cents: 100, praslicka_cents: 0, heirs: [], complete: true, gross_cents: 100, debts_cents: 0, insurance_repaid_cents: 0,
          main_home_allowance_cents: 0, funeral_cents: 0, matrimonial_cents: 0, lines: [], bequests: [], participation_cents: 0,
          devolution: { heirs: [heir(id, id === 4 ? [3, 1] : null)], complete: true, options: [], option: null, partner_id: null, usufruct_rate: null, step_children: false },
        },
      },
    }],
  };
};
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: { renounced?: number[] }) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case "list_persons":
        return [P(1, "Moi", "moi"), P(3, "Léa", "enfant"), P(4, "Lou", "petit_enfant")];
      case "get_dashboard":
        return { by_person: [] };
      case "transmission_report":
        return { donations: [], allowances: [status] };
      case "simulate_gift":
        return {
          status,
          simulation: { value_cents: 90_000_00, taxable_cents: 20_000_00, duties_cents: 1_200_00, duties_low_cents: 0, flat_rate_cents: 20_000_00, effective_rate: 0.0133 },
        };
      case "transmission_overview":
        return overview(args.renounced ?? []);
      case "list_bequests":
        return [];
      default:
        return null;
    }
  }),
}));

import EstateOverview from "../lib/EstateOverview.svelte";
import People from "../lib/People.svelte";

const settle = async () => {
  for (let i = 0; i < 8; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
};
const text = (e: Element) => (e.textContent ?? "").replace(/[\s\u00a0\u202f]+/g, " ");

describe("transmission rules of 2027", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const button = (label: string) => [...target.querySelectorAll("button")].find((b) => text(b).trim() === label) as HTMLButtonElement;

  it("never shows one amount when the law can be read two ways", async () => {
    target = document.body.appendChild(document.createElement("div"));
    app = mount(People, { target, props: { accounts: [], onChanged: () => {}, mode: "donations" } });
    await settle();
    expect(text(target)).toContain("70 000 € sur 70 000 €");
    expect(text(target)).toContain("seule l'enveloppe « don d'argent » est sûre en 2027");
    button("Simuler un don").click();
    await settle();
    expect(text(target)).toContain("entre 0 € et 1 200 €");
    expect(text(target)).toContain("À confirmer : au-delà de l'enveloppe « don d'argent »");
    expect(text(target)).toContain("la loi taxe à 6 % sans citer l'abattement");
  });

  it("simulates an heir who renounces, then comes back", async () => {
    target = document.body.appendChild(document.createElement("div"));
    app = mount(EstateOverview, { target, props: {} });
    await settle();
    button("Léa").click();
    await settle();
    expect(calls.filter(([c]) => c === "transmission_overview").at(-1)?.[1]).toMatchObject({ renounced: [3] });
    expect(text(target)).toContain("Simulation : Léa renonce à l'héritage");
    expect(text(target)).toContain("Lou (à la place de Léa)");
    button("Revenir à la réalité").click();
    await settle();
    expect(text(target)).not.toContain("renonce à l'héritage.");
  });
});
