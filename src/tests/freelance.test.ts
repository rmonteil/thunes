// Revenus et impôt › Factures (Income and tax › Invoices) screen: key figures, alerts, payment
// matched in the transactions, import of a PDF invoice reviewed before saving.
import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
let stored: { file: string; draft: unknown }[] = [];
const activity = {
  id: 7, person_id: 1, name: "Studio", regime: "micro_bnc", artisan: false, liberatoire: false, vat_liable: false, quarterly: false,
  started_on: "2025-02-01", ended_on: null as string | null, siret: "", acre: false, rate_override: null, expense_rate: null, archived: false,
};
const invoice = (id: number, paid: string | null) => ({
  id, activity_id: 7, number: `2026-00${id}`, client: "ACME", issued_on: "2026-10-01", due_on: null, amount_ht_cents: 100000, vat_cents: 0,
  paid_on: paid, note: "", source: "saisie",
});
const split = { revenue_cents: 100000, social_cents: 25600, cfp_cents: 200, liberatoire_cents: 0, expenses_cents: 0, net_cents: 74200 };
const overview = {
  report: {
    activities: [{
      activity_id: 7, person_id: 1, year: 2026, revenue_ytd_cents: 3000000, revenue_projected_cents: 3600000, ca_cap_cents: 8360000,
      vat_threshold_cents: 3750000, vat_threshold_major_cents: 4125000, unpaid_cents: 100000, unpaid_count: 1, overdue_count: 1, urssaf_rate: 0.258,
      madelin_ceiling_cents: null,
      declarations: [
        { activity_id: 7, label: "octobre 2026", from: "2026-10-01", to: "2026-10-31", deadline: "2026-11-30", revenue_cents: 100000, due_cents: 25800, running: false },
        { activity_id: 7, label: "novembre 2026", from: "2026-11-01", to: "2026-11-30", deadline: "2026-12-31", revenue_cents: 0, due_cents: 0, running: true },
      ],
    }],
    months: [{ month: "2026-10", invoiced_cents: 200000, ...split }],
    years: [{ year: 2026, invoices: 2, taxable_cents: 66000, professional_cents: 66000, months: 1, ...split }],
    persons: [{ person_id: 1, net_monthly_cents: 250000, months: 12, taxable_cents: 2376000, professional_cents: 2376000, liberatoire_cents: 0, basis: "2025" }],
    alerts: [{ level: "attention", activity_id: 7, title: "Studio : 1 facture en retard de paiement", text: "1 000 € à relancer." }],
    invoices: 2,
  },
  activities: [activity],
  invoices: [invoice(2, null), invoice(1, "2026-10-20")],
  clients: ["ACME"],
  matches: [{ invoice_id: 2, operation_id: 50, account_id: 3, date: "2026-11-02", label: "VIR ACME", amount_cents: 100000 }],
  links: [{ person_id: 1, linked: true, manual_monthly_cents: 0 }],
  persons: [1],
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "freelance_overview":
        return overview;
      case "invoice_queue":
        return stored;
      case "set_invoice_queue":
        stored = (args as { queue: typeof stored }).queue;
        return null;
      case "enqueue_invoices": {
        const items = (args as { items: typeof stored }).items;
        stored = [...stored, ...items];
        return { queue: stored, added: items.length, already_queued: 0, already_saved: [], saved: [] };
      }
      case "invoice_read":
        return {
          invoice: { ...invoice(0, null), number: "2026-014", client: "Boulangerie Dupont", amount_ht_cents: 95000, source: "pdf" },
          evidence: { amount_ht_cents: "Total HT 950,00" }, notes: [], ocr: false, found: 4, vat_exempt_mention: true,
        };
      case "invoice_checks":
        return [];
      case "save_invoice":
        return 3;
      default:
        return null;
    }
  }),
}));
vi.mock("../lib/Chart.svelte", async () => await import("./ChartStub.svelte"));

import Freelance from "../lib/Freelance.svelte";

async function settle() {
  for (let i = 0; i < 5; i++) {
    await vi.advanceTimersByTimeAsync(300);
    await tick();
  }
}

describe("self-employed screen", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    stored = [];
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    target.remove();
    vi.useRealTimers();
  });

  it("shows collected revenue, URSSAF amount to declare, alerts and marks a matched payment", async () => {
    app = mount(Freelance, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const text = (target.textContent ?? "").replace(/\s/g, " ");
    expect(text).toContain("À déclarer à l'URSSAF");
    expect(text).toContain("octobre 2026");
    expect(text).toContain("en retard de paiement");
    expect(text).toContain("du plafond micro");
    expect(text).toContain("Paiements retrouvés");
    const mark = [...target.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Marquer payée"))!;
    mark.click();
    await settle();
    const call = calls.find((c) => c.cmd === "set_invoice_paid");
    expect(call?.args).toEqual({ id: 2, paidOn: "2026-11-02" });
  });

  it("keeps a micro-entreprise stopped years ago apart from the new one", async () => {
    const old = { ...activity, id: 8, name: "Cours de dessin", started_on: "2013-09-01", ended_on: "2016-06-30", archived: true, siret: "73282932000074" };
    overview.activities = [activity, old];
    try {
      app = mount(Freelance, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
      await settle();
      const text = (target.textContent ?? "").replace(/\s/g, " ");
      expect(text).toContain("Cours de dessin · sept. 2013 – juin 2016");
      expect(text).toContain("SIRET 732 829 320 00074");
      expect(text).toContain("Studio · depuis févr. 2025");
      // New activity: the form explains a resumption is a new activity, and asks for the ACRE.
      [...target.querySelectorAll("button")].find((b) => b.textContent?.includes("+ Activité"))!.click();
      await settle();
      const form = (document.body.textContent ?? "").replace(/\s/g, " ");
      expect(form).toContain("Tu reprends une activité après un arrêt");
      expect(form).toContain("J'ai obtenu l'ACRE");
    } finally {
      overview.activities = [activity];
    }
  });

  it("imports a PDF invoice and has it reviewed before saving", async () => {
    app = mount(Freelance, { target, props: { scope: { persons: [], categories: [] }, persons: [{ id: 1, name: "Robin" }] } });
    await settle();
    const input = target.querySelector<HTMLInputElement>('input[type="file"]')!;
    const file = new File([new Uint8Array([37, 80, 68, 70])], "facture-014.pdf", { type: "application/pdf" });
    Object.defineProperty(file, "arrayBuffer", { value: async () => new Uint8Array([37, 80, 68, 70]).buffer });
    Object.defineProperty(input, "files", { value: [file] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    expect(calls.some((c) => c.cmd === "invoice_read" && (c.args as { activityId: number }).activityId === 7)).toBe(true);
    // End-of-import summary: the incomplete invoice needs reviewing.
    expect((calls.find((c) => c.cmd === "enqueue_invoices")!.args as { saveComplete: boolean }).saveComplete).toBe(true);
    const summary = target.querySelector('aside[aria-label="Récapitulatif de l\'import"]')!;
    expect(summary.textContent).toMatch(/1\s*à vérifier/);
    [...summary.querySelectorAll("button")].find((b) => b.textContent === "Vérifier maintenant")!.click();
    await settle();
    const drawer = target.querySelector('aside[aria-label="Facture"]')!;
    expect(drawer.textContent).toContain("Vérifier la facture 1 sur 1");
    expect(drawer.textContent).toContain("Total HT 950,00");
    const save = [...drawer.querySelectorAll("button")].find((b) => b.textContent === "Enregistrer")!;
    save.click();
    await settle();
    const saved = calls.find((c) => c.cmd === "save_invoice")?.args as { invoice: { number: string; amount_ht_cents: number } };
    expect(saved.invoice.number).toBe("2026-014");
    expect(saved.invoice.amount_ht_cents).toBe(95000);
    expect(stored).toEqual([]);
  });
});
