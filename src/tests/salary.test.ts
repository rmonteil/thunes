// Revenus et impôt › Salaire (Income and tax › Salary) screen: key figures, import of a PDF payslip
// reviewed before saving, and link between the budget and the payslips.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
let readMonth = "2026-04";
/** Slow scan read: released by the test. */
let gate: Promise<void> | null = null;
// "To review" queue as the vault keeps it.
let stored: { file: string; draft: { payslip: { month: string } } }[] = [];
const slip = {
  id: 1, person_id: 1, month: "2026-03", employer: "ACME SAS", gross_cents: 450000, net_before_tax_cents: 342000,
  net_taxable_cents: 361000, tax_cents: 27075, tax_rate: 0.075, net_paid_cents: 305925, bonus_cents: 50000,
  health_cents: 3600, provident_cents: 2250, meal_employee_cents: 9000, meal_employer_cents: 11000,
  employer_cost_cents: 630000, note: "", source: "pdf",
};
const year = (y: number, monthly: number, change: number | null) => ({
  year: y, months: 12, complete: true, gross_cents: monthly * 12 * 1.3, net_before_tax_cents: monthly * 12, net_taxable_cents: monthly * 12.4,
  tax_cents: monthly * 0.6, net_paid_cents: monthly * 11.4, bonus_cents: 0, health_cents: 43200, provident_cents: 0, meal_employee_cents: 0,
  meal_employer_cents: 0, employer_cost_cents: 0, interessement_cents: 0, participation_cents: 0, abondement_cents: 0, other_extras_cents: 0,
  placed_cents: 0, monthly_net_cents: monthly, tax_rate: 0.05, net_to_gross: 0.77, change, inflation: 0.02, inflation_estimated: false,
  real_change: change === null ? null : change - 0.02,
});
const overview = {
  report: {
    years: [year(2024, 300000, null), year(2025, 315000, 0.05)],
    months: [{ month: "2026-03", gross_cents: 450000, net_before_tax_cents: 342000, net_paid_cents: 305925, tax_cents: 27075, bonus_cents: 50000 }],
    trend: { from_year: 2024, to_year: 2025, nominal: 0.05, inflation: 0.009, real: 0.0406, first_monthly_cents: 300000, last_monthly_cents: 315000 },
    persons: [{ person_id: 1, employer: "ACME SAS", last_month: "2026-03", months_12m: 12, net_paid_monthly_cents: 300000, net_before_tax_monthly_cents: 315000,
      net_taxable_annual_cents: 3900000, taxable_year: 2025, per_ceiling_cents: 471000, median_ratio: 1.44, last_tax_rate: 0.075 }],
    total_net_paid_cents: 7200000, total_tax_cents: 400000, payslips: 24, median_net_monthly_cents: 218300,
  },
  advice: {
    salary_monthly_cents: 300000, other_income_monthly_cents: 0, expenses_monthly_cents: 200000, essential_monthly_cents: 140000,
    expenses_source: "operations", possible_monthly_cents: 100000, max_monthly_cents: 160000, possible_rate: 0.33, max_rate: 0.53,
    actual_monthly_cents: 80000, actual_source: "operations",
    tax: { taxable_cents: 3510000, parts: 1, couple: false, single_parent: false, tax_cents: 350000, marginal_rate: 0.3, effective_rate: 0.3, average_rate: 0.1,
      qf_capped: false, decote_cents: 0, from_notice: false, per_room_cents: null, withholding_rate: null, computed_parts: 1 },
    steps: [
      { key: "interessement", title: "Placer ton intéressement et ta participation (2 000 € perçus sur 12 mois)", detail: "…", amount_cents: 200000, gain_cents: 60000, done: false, skipped: false, view: null, tab: null, action: null },
      { key: "per", title: "Verser sur un PER : jusqu'à 4 710 € déductibles cette année", detail: "…", amount_cents: 471000, gain_cents: 141300, done: false, skipped: false, view: "objectifs", tab: null, action: "Voir les plafonds" },
    ],
    notes: ["Depuis 2024, ton salaire net a progressé de 5 %."],
  },
  payslips: [slip],
  extras: [],
  employers: ["ACME SAS"],
  links: [{ person_id: 1, linked_line: null, manual_monthly_cents: 280000 }],
  persons: [1],
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "salary_overview":
        return overview;
      case "payslip_read":
        if (gate) await gate;
        if (readMonth !== "2026-04")
          return [{ payslip: { ...slip, id: 0, month: readMonth, net_before_tax_cents: null, tax_cents: null, tax_rate: null, health_cents: null }, evidence: {}, notes: [], person_guessed: true, ocr: false, found: 1 }];
        return [{ payslip: { ...slip, id: 0, month: "2026-04" }, evidence: { net_paid: "NET PAYÉ EN EUROS 3 059,25" }, notes: [], person_guessed: true, ocr: false, found: 1 }];
      case "payslip_checks":
        return [];
      case "payslip_era": {
        const month = (args as { month: string }).month;
        const withholding = month >= "2019-01";
        return {
          month, withholding, health_mandatory: month >= "2016-01", employer_health_taxable: true, clarified: month >= "2018-01",
          net_social: month >= "2023-07", overtime_exempt: withholding,
          net_paid_label: withholding ? "Net payé (versé sur ton compte)" : "Net à payer (versé sur ton compte)",
          facts: withholding ? [] : [{ title: "Pas de prélèvement à la source", text: "Avant janvier 2019, l'impôt se payait à part." }],
        };
      }
      case "save_payslip":
        return 2;
      case "payslip_queue":
        return stored;
      case "set_payslip_queue":
        stored = (args as { queue: typeof stored }).queue;
        return null;
      case "enqueue_payslips": {
        // The vault saves complete payslips directly (here: file "complet").
        const { items, saveComplete } = args as { items: typeof stored; saveComplete?: boolean };
        const complete = saveComplete ? items.filter((i) => i.file.includes("complet")) : [];
        const fresh = items.filter((i) => !complete.includes(i) && !stored.some((q) => q.draft.payslip.month === i.draft.payslip.month));
        stored = [...stored, ...fresh];
        const saved = complete.map((i, n) => ({ id: 10 + n, file: i.file, key: i.draft.payslip.month, party: "ACME SAS", amount_cents: 305925, missing: ["la mutuelle"] }));
        return { queue: stored, added: fresh.length, already_queued: items.length - fresh.length - complete.length, already_saved: [], saved };
      }
      default:
        return null;
    }
  }),
}));

// ECharts needs a real canvas: replaced by an empty block.
vi.mock("../lib/Chart.svelte", async () => await import("./ChartStub.svelte"));

import Salary from "../lib/Salary.svelte";
import TodoPanel from "../lib/TodoPanel.svelte";
import { imports } from "../lib/imports.svelte";
import { nav } from "../lib/nav.svelte";

/** End-of-import summary → review of incomplete payslips. */
async function verifyNow(target: HTMLElement) {
  const summary = target.querySelector('aside[aria-label="Récapitulatif de l\'import"]')!;
  expect(summary).not.toBeNull();
  [...summary.querySelectorAll("button")].find((b) => b.textContent === "Vérifier maintenant")!.click();
  await settle();
  flushSync();
}

async function settle() {
  for (let i = 0; i < 5; i++) {
    await vi.advanceTimersByTimeAsync(300);
    await tick();
  }
}

describe("Salary screen", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    readMonth = "2026-04";
    stored = [];
    gate = null;
    imports.jobs = [];
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    target.remove();
    vi.useRealTimers();
  });

  it("shows the trend, the savings plan and offers to link the budget", async () => {
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Pouvoir d'achat depuis 2024");
    // Tax: a summary leading to Revenus et impôt › Mon impôt (the only page for the tax notice and PER cap)
    expect(text).toContain("Mon impôt");
    expect(text).toMatch(/tranche à 30\s%/);
    expect(text).not.toContain("Saisir mon avis");
    // Only payroll steps remain here; the full plan is in Objectifs
    expect(text).toContain("Placer ton intéressement");
    expect(text).not.toContain("Verser sur un PER");
    expect(text).toContain("Tout ton plan d'épargne");
    expect(text).toContain("Gain estimé");
    // No second savings rate anymore: points to Budget
    expect(text).not.toContain("Épargne possible");
    expect(text).toContain("Budget › Vue d'ensemble");
    const link = [...target.querySelectorAll("button")].find((b) => b.textContent?.includes("Utiliser mes bulletins"))!;
    link.click();
    await settle();
    expect(calls.some((c) => c.cmd === "link_salary_budget")).toBe(true);
  });

  it("imports a PDF payslip: review then save", async () => {
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "bulletin-avril.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    await verifyNow(target);
    const drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    expect(drawer).not.toBeNull();
    expect(drawer.textContent).toContain("Vérifier le bulletin 1 sur 1");
    expect(drawer.textContent).toContain("bulletin-avril.pdf");
    expect(drawer.textContent).toContain("NET PAYÉ EN EUROS");
    // nothing is saved before validation
    expect(calls.some((c) => c.cmd === "save_payslip")).toBe(false);
    [...drawer.querySelectorAll("button")].find((b) => b.textContent === "Enregistrer")!.click();
    await settle();
    const saved = calls.find((c) => c.cmd === "save_payslip")!.args as { payslip: { month: string; net_paid_cents: number } };
    expect(saved.payslip.month).toBe("2026-04");
    expect(saved.payslip.net_paid_cents).toBe(305925);
    expect(target.querySelector('aside[aria-label="Bulletin de paie"]')).toBeNull();
    expect(stored).toEqual([]);
  });

  it("keeps payslips to review: close then resume, even after restart", async () => {
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "bulletin-avril.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    await verifyNow(target);
    expect(stored).toHaveLength(1);
    let drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    [...drawer.querySelectorAll("button")].find((b) => b.textContent === "Finir plus tard")!.click();
    await settle();
    expect(target.querySelector('aside[aria-label="Bulletin de paie"]')).toBeNull();
    expect(stored).toHaveLength(1);
    // "Restart": a new screen finds the queue in the vault
    unmount(app);
    target.innerHTML = "";
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    expect(target.textContent).toContain("1 bulletin importé à vérifier");
    [...target.querySelectorAll("button")].find((b) => b.textContent === "Reprendre la vérification")!.click();
    await settle();
    flushSync();
    drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    expect(drawer.textContent).toContain("bulletin-avril.pdf");
    // Nothing was saved along the way
    expect(calls.filter((c) => c.cmd === "save_payslip")).toHaveLength(0);
  });

  it("continues reading when changing page, shows it in \"À faire\" and finds it again on return", async () => {
    let release!: () => void;
    gate = new Promise<void>((r) => (release = r));
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "scan-avril.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    expect(target.textContent).toContain("Lecture 0 sur 1");
    // Page change: the screen goes away, the read continues.
    unmount(app);
    target.innerHTML = "";
    app = mount(TodoPanel, { target, props: { handlers: { addAccount: () => {}, addProperty: () => {} } } });
    flushSync();
    expect(target.textContent).toContain("Bulletins de paie");
    expect(target.textContent).toContain("Lecture en cours");
    release();
    await settle();
    flushSync();
    // Stored in the vault's review queue, without the screen.
    expect(stored).toHaveLength(1);
    expect(target.textContent).toContain("1 à vérifier");
    unmount(app);
    target.innerHTML = "";
    // Back on the page: the summary, then the read payslip for review.
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    flushSync();
    await verifyNow(target);
    const drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    expect(drawer).not.toBeNull();
    expect(drawer.textContent).toContain("scan-avril.pdf");
    expect(imports.jobs).toHaveLength(0);
    expect(calls.filter((c) => c.cmd === "save_payslip")).toHaveLength(0);
  });

  it("bulk import: complete payslips are saved, only incomplete ones need review", async () => {
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const mk = (name: string) => {
      const f = new File([new Uint8Array([37, 80, 68, 70])], name, { type: "application/pdf" });
      Object.defineProperty(f, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
      return f;
    };
    let n = 0;
    const months = ["2026-01", "2026-02"];
    const read = calls.length;
    // Two files read, two different months: "complet" is saved directly.
    readMonth = "2026-04";
    Object.defineProperty(input, "files", { value: [mk("complet-janvier.pdf"), mk("scan-fevrier.pdf")] });
    const { invoke } = await import("@tauri-apps/api/core");
    const original = (invoke as unknown as { getMockImplementation: () => (c: string, a: unknown) => Promise<unknown> }).getMockImplementation();
    (invoke as unknown as { mockImplementation: (f: (c: string, a: unknown) => Promise<unknown>) => void }).mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "payslip_read") {
        calls.push({ cmd, args });
        return [{ payslip: { ...slip, id: 0, month: months[n++] }, evidence: {}, notes: [], person_guessed: true, ocr: false, found: 5 }];
      }
      return original(cmd, args);
    });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    (invoke as unknown as { mockImplementation: (f: unknown) => void }).mockImplementation(original);
    expect(calls.slice(read).filter((c) => c.cmd === "payslip_read")).toHaveLength(2);
    const enq = calls.find((c) => c.cmd === "enqueue_payslips")!.args as { saveComplete: boolean };
    expect(enq.saveComplete).toBe(true);
    // No review opened automatically: the summary first.
    expect(target.querySelector('aside[aria-label="Bulletin de paie"]')).toBeNull();
    const summary = target.querySelector('aside[aria-label="Récapitulatif de l\'import"]')!;
    const text = summary.textContent ?? "";
    expect(text).toContain("Import terminé");
    expect(text).toMatch(/1\s*enregistré/);
    expect(text).toMatch(/1\s*à vérifier/);
    expect(text).toContain("janvier 2026");
    expect(text).toContain("Ajouter la mutuelle");
    expect(stored).toHaveLength(1);
    await verifyNow(target);
    const drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    expect(drawer.textContent).toContain("scan-fevrier.pdf");
    expect(drawer.textContent).toContain("Vérifier le bulletin 1 sur 1");
  });

  it("2014 payslip: neither withholding tax nor net before tax required", async () => {
    readMonth = "2014-06";
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "bulletin-2014.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    await verifyNow(target);
    const drawer = target.querySelector('aside[aria-label="Bulletin de paie"]')!;
    const text = drawer.textContent ?? "";
    expect(text).toContain("pas de prélèvement à la source");
    expect(text).not.toContain("Impôt prélevé à la source");
    expect(text).not.toContain("Taux du prélèvement");
    expect(text).not.toContain("Net à payer avant impôt");
    expect(text).toContain("Net à payer (versé sur ton compte)");
    expect(text).toContain("Mutuelle (ta part, si tu en avais une)");
  });

  it("review: missing fields are highlighted, listed and the cursor is on the first one", async () => {
    readMonth = "2025-06";
    app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "scan-juin.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    flushSync();
    await verifyNow(target);
    const drawer = target.querySelector<HTMLElement>('aside[aria-label="Bulletin de paie"]')!;
    const missing = [...drawer.querySelectorAll<HTMLElement>(".field.missing")].map((f) => f.dataset.key);
    expect(missing).toEqual(["net_before_tax_cents", "tax_cents"]);
    expect([...drawer.querySelectorAll<HTMLElement>(".field.missing-opt")].map((f) => f.dataset.key)).toEqual(["health_cents"]);
    const chips = drawer.querySelector('[aria-label="Champs à remplir"]')!.textContent ?? "";
    expect(chips).toContain("À remplir");
    expect(chips).toContain("Net à payer avant impôt");
    expect(chips).toContain("Mutuelle (ta part)");
    expect(document.activeElement).toBe(drawer.querySelector('[data-key="net_before_tax_cents"] input'));
    // Filled: the highlight goes away.
    const net = drawer.querySelector<HTMLInputElement>('[data-key="net_before_tax_cents"] input')!;
    net.value = "3 420";
    net.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
    expect(drawer.querySelector('[data-key="net_before_tax_cents"]')!.classList.contains("missing")).toBe(false);
  });

  it("completing an optional detail: only missing fields first, the rest collapsed", async () => {
    const original = { to_complete: (overview as Record<string, unknown>).to_complete, payslips: overview.payslips };
    Object.assign(overview, { to_complete: [{ id: 1, missing: ["la mutuelle"], fields: ["health_cents"] }], payslips: [{ ...slip, health_cents: null }] });
    try {
      app = mount(Salary, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
      await settle();
      nav.intent = "payslip_details";
      await settle();
      flushSync();
      const drawer = target.querySelector<HTMLElement>('aside[aria-label="Bulletin de paie"]')!;
      expect(drawer.textContent).toContain("Compléter le bulletin");
      const focus = drawer.querySelector<HTMLElement>(".form.focus")!;
      expect([...focus.querySelectorAll<HTMLElement>("[data-key]")].map((f) => f.dataset.key)).toEqual(["health_cents"]);
      expect(focus.querySelector(".field.missing-opt")).not.toBeNull();
      // The rest of the payslip is collapsed under "Voir tout le bulletin".
      const rest = [...drawer.querySelectorAll("details")].find((d) => d.textContent?.includes("Voir tout le bulletin"))!;
      expect(rest.open).toBe(false);
      expect(rest.querySelector('[data-key="gross_cents"]')).not.toBeNull();
      expect(document.activeElement).toBe(focus.querySelector("input"));
    } finally {
      Object.assign(overview, original);
    }
  });
});
