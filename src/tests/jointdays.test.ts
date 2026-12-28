// « Compte commun »: the transfer day read by the balance forecast. Guessed days
// are placeholders; an entered one is saved without losing the entry in progress.
import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const saved: { transfer_days?: Record<string, number> }[] = [];
const settings = { account_id: 1, persons: [1, 2], mode: "prorata", rounding_cents: 100, cushion_cents: 0, deduct_balance: false };
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: { settings: (typeof saved)[number] }) => {
    if (cmd === "save_joint_settings") saved.push(args.settings);
    if (cmd !== "joint_overview") return null;
    const entered = saved.at(-1)?.transfer_days ?? {};
    return {
      month: "2027-01",
      settings: { ...settings, transfer_days: entered },
      account: { id: 1, name: "Joint", institution: "", kind: "compte_courant", currency: "EUR", archived: false, created_at: "", link_id: null },
      balance: null, plan: null, recommendation: null, exceptional: [], activity: [], reviews: [], plans: [], profile_incomes: {},
      draft: {
        month: "2027-01", budget_cents: 100000, mode: "prorata", deduct_balance: false, cushion_cents: 0, rounding_cents: 100, note: "",
        participants: [1, 2].map((person_id) => ({ person_id, income_cents: 200000, share_bp: null, paid: false })),
      },
      transfer_days: [
        { person_id: 1, day: 28, source: "salaire" },
        entered[2] ? { person_id: 2, day: entered[2], source: "saisi" } : { person_id: 2, day: null, source: null },
      ],
    };
  }),
}));

import JointAccount from "../lib/JointAccount.svelte";

const settle = async () => {
  for (let i = 0; i < 6; i++) {
    await new Promise((r) => setTimeout(r, 0));
    await tick();
  }
};

describe("transfer days of the joint account", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  const onChanged = vi.fn();
  beforeEach(async () => {
    saved.length = 0;
    onChanged.mockClear();
    target = document.body.appendChild(document.createElement("div"));
    const persons = ["Robin", "Léa"].map((name, i) => ({ id: i + 1, name, in_household: true, archived: false })) as never;
    app = mount(JointAccount, { target, props: { persons, onChanged } });
    await settle();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const day = (name: string) => target.querySelector<HTMLInputElement>(`[aria-label="Jour du virement de ${name}"]`)!;
  const enter = async (el: HTMLInputElement, v: string) => {
    el.value = v;
    el.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
  };

  it("shows the guessed day, and asks for an unknown one", () => {
    expect([day("Robin").value, day("Robin").placeholder]).toEqual(["", "28"]);
    expect(day("Léa").placeholder).toBe("?");
    expect(target.textContent).toContain("jour à indiquer");
  });

  it("saves the entered day, keeps the entry in progress and refreshes the forecast", async () => {
    const budget = target.querySelector<HTMLInputElement>(".big-input input")!;
    await enter(budget, "1500");
    await enter(day("Léa"), "2");
    expect(saved.at(-1)?.transfer_days).toEqual({ 2: 2 });
    expect(day("Léa").value).toBe("2");
    expect(target.textContent).not.toContain("jour à indiquer");
    expect(budget.value).toBe("1500");
    expect(onChanged).toHaveBeenCalledOnce();
  });

  it("refuses an impossible day", async () => {
    await enter(day("Léa"), "45");
    expect(saved).toHaveLength(0);
    expect(target.textContent).toContain("entre 1 et 31");
  });
});
