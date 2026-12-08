// Objectifs › Ma retraite (Goals › My retirement): displayed estimate, choice of retirement age,
// career statement import reviewed before saving and resumed after closing.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
const vault = new Map<string, { kind: string; title: string; summary: string; updated_at: string; data: unknown }>();

const claim = (age: number, net: number, extra: Record<string, unknown> = {}) => ({
  age_months: age, date: "2055-03-15", quarters: 172, decote_quarters: 0, surcote_quarters: 0, full_rate: true,
  base_gross_cents: 191100, complementary_gross_cents: 77700, other_gross_cents: 0, gross_cents: 268800, net_cents: net, official: false, ...extra,
});
const estimate = {
  person_id: 1, legal_age_months: 768, required_quarters: 172, quarters_now: 52, quarters_source: "bulletins",
  average_income_cents: 4587400, years_counted: 25, agirc_arrco_points_now: 2362.7, future_income_cents: 4500000,
  future_income_source: "bulletins", stop_age_months: 777, full_rate_age_months: 777,
  claims: [claim(768, 227200, { decote_quarters: 4, full_rate: false, quarters: 168 }), claim(777, 243600), claim(804, 255200, { surcote_quarters: 9 })],
  chosen: claim(777, 243600), replacement_rate: 0.83, calibration: null, confidence: "approximative",
  notes: ["Partir dès le taux plein : l'Agirc-Arrco retient 10 %…"],
  missing: [{ field: "statement", label: "Importe ton relevé de carrière" }], already_retired: false,
};
const record = {
  person_id: 1, status: "salarie", statement_date: null, quarters: null, incomes: [], agirc_arrco_points: null, other: [], official: [],
  career_start_year: null, annual_income_cents: null, civil_servant_monthly_cents: null, stop_age_months: null, claim_age_months: null,
  children: null, current_pension_cents: null, status_confirmed: false, note: "",
};
// Retiree: estimate returned depending on the pension source.
const retired = (source: string, net: number) => ({
  ...estimate, claims: [claim(888, net)], chosen: claim(888, net), missing: source === "inconnue" ? [{ field: "current_pension", label: "Indique le montant de ta pension" }] : [],
  already_retired: true, pension_source: source, confidence: "officielle",
});
// Screen of the current test: null = 36-year-old worker.
let scenario: null | { person: Record<string, unknown>; extra: Record<string, unknown>; estimate: unknown; preview: unknown } = null;

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "retirement_overview":
        if (scenario)
          return {
            persons: [{ person: scenario.person, record: JSON.parse(JSON.stringify(record)), estimate: scenario.estimate, payslip_years: [], ...scenario.extra }],
            rules_as_of: "1er novembre 2026", point_value: 1.4587,
          };
        return {
          persons: [{ person: { id: 1, name: "Robin", relation: "moi", birth_date: "1990-06-15", color: null, in_household: true, archived: false, death_date: null },
            record: JSON.parse(JSON.stringify(record)), estimate: JSON.parse(JSON.stringify(estimate)), payslip_years: [2013, 2014] }],
          rules_as_of: "1er novembre 2026", point_value: 1.4587,
        };
      case "retirement_preview":
        return JSON.parse(JSON.stringify(scenario?.preview ?? estimate));
      case "retirement_read":
        return {
          record: { ...record, statement_date: "2026-03-12", quarters: 48, agirc_arrco_points: 3256.42,
            incomes: [{ year: 2013, income_cents: 1825000, quarters: 4 }], official: [] },
          birth_date: "1990-06-15", evidence: { quarters: "Total des trimestres retenus  48" }, notes: [], ocr: false, found: 3,
        };
      case "save_draft": {
        const d = args.draft as { kind: string; title: string; summary: string; data: unknown };
        vault.set(d.kind, { ...d, updated_at: "2026-12-05T01:10:00Z" });
        return "2026-12-05T01:10:00Z";
      }
      case "get_draft":
        return vault.get(args.kind as string) ?? null;
      case "delete_draft":
        vault.delete(args.kind as string);
        return null;
      case "pending_work":
        return [];
      default:
        return null;
    }
  }),
}));

import Retirement from "../lib/Retirement.svelte";

const settle = async () => {
  for (let i = 0; i < 6; i++) {
    await vi.advanceTimersByTimeAsync(400);
    await tick();
  }
  flushSync();
};

describe("my retirement", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    vault.clear();
    scenario = null;
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    target.remove();
    vi.useRealTimers();
  });

  it("shows the pension, retirement ages and what is missing", async () => {
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Pension estimée à 64 ans et 9 mois");
    expect(text).toMatch(/2\s436\s€/);
    expect(text).toContain("décote de 4 trimestres");
    expect(text).toContain("surcote de 9 trimestres");
    expect(text).toContain("Importe ton relevé de carrière");
    expect(text).toContain("52 / 172");
    // No "+" in front of the replacement rate.
    expect(text).toMatch(/83\s%/);
    expect(text).not.toMatch(/\+83/);
  });

  it("saves the chosen retirement age", async () => {
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const radios = target.querySelectorAll<HTMLInputElement>("input[type=radio]");
    radios[2].click();
    flushSync();
    await settle();
    const save = calls.find((c) => c.cmd === "save_retirement_record");
    expect((save?.args.record as { claim_age_months: number }).claim_age_months).toBe(804);
  });

  it("reads a statement, keeps it as a draft and saves only after review", async () => {
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const input = target.querySelector<HTMLInputElement>("input[type=file]")!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "releve.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file], configurable: true });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    expect(target.textContent).toContain("Vérifie ce que Thunes a lu");
    expect(target.textContent).toContain("Total des trimestres retenus");
    expect(calls.some((c) => c.cmd === "save_retirement_record")).toBe(false);
    expect(vault.has("retirement-import:1")).toBe(true);

    // Reopening: the review comes back.
    unmount(app);
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    expect(target.textContent).toContain("Vérifie ce que Thunes a lu");

    const accept = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Enregistrer ces valeurs"))!;
    accept.click();
    flushSync();
    await settle();
    const save = calls.find((c) => c.cmd === "save_retirement_record");
    const r = save?.args.record as { quarters: number; agirc_arrco_points: number; incomes: unknown[] };
    expect(r.quarters).toBe(48);
    expect(r.agirc_arrco_points).toBe(3256.42);
    expect(r.incomes).toHaveLength(1);
    expect(vault.has("retirement-import:1")).toBe(false);
  });

  const jean = { id: 1, name: "Jean", relation: "moi", birth_date: "1952-03-01", color: null, in_household: true, archived: false, death_date: null };

  it("asks a retiree whether they already receive their pension, then adds it to the budget", async () => {
    scenario = { person: jean, extra: { ask_retired: true, budget_pension_cents: null }, estimate: { ...estimate, chosen: claim(888, 0) }, preview: retired("inconnue", 0) };
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    expect(target.textContent).toContain("Touches-tu déjà ta retraite ?");
    const yes = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes("Oui, je suis retraité"))!;
    yes.click();
    flushSync();
    await settle();
    const save = calls.find((c) => c.cmd === "save_retirement_record");
    expect(save?.args.record).toMatchObject({ status: "retraite", status_confirmed: true });
    expect(target.textContent).not.toContain("Touches-tu déjà ta retraite ?");
    // No more career statement or retirement age for a retiree.
    expect(target.textContent).not.toContain("Importer mon relevé de carrière");
    expect(target.textContent).not.toContain("Selon l'âge de départ");
    const input = target.querySelector<HTMLInputElement>("input[aria-label^='Pension nette versée']")!;
    input.value = "1 970";
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    const set = calls.find((c) => c.cmd === "set_budget_pension");
    expect(set?.args).toEqual({ personId: 1, monthlyCents: 197000 });
  });

  it("\"Pas encore\" keeps the estimate and no longer asks the question", async () => {
    scenario = { person: { ...jean, birth_date: "1963-01-01" }, extra: { ask_retired: true, budget_pension_cents: null }, estimate, preview: estimate };
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const no = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Pas encore")!;
    no.click();
    flushSync();
    await settle();
    const save = calls.find((c) => c.cmd === "save_retirement_record");
    expect(save?.args.record).toMatchObject({ status: "salarie", status_confirmed: true });
    expect(target.textContent).not.toContain("Touches-tu déjà ta retraite ?");
    expect(target.textContent).toContain("Selon l'âge de départ");
  });

  it("reads a retiree's pension from the budget, without a duplicate field", async () => {
    const r = { ...retired("budget", 197000) };
    scenario = { person: jean, extra: { ask_retired: false, budget_pension_cents: 197000 }, estimate: r, preview: r };
    app = mount(Retirement, { target, props: { scope: { persons: [], accounts: [] } as never } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Ta pension");
    expect(text).toMatch(/1\s970\s€/);
    expect(text).toContain("d'après ton budget");
    expect(target.querySelector("input[aria-label^='Pension nette versée']")).toBeNull();
  });
});
