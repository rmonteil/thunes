// « Mon impôt »: reading the tax notice from its PDF (2D-Doc checked) fills
// the form for review; nothing is saved before « Enregistrer ».
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
let reading: unknown;
let profile: unknown = null;

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "tax_notice":
        return { year: null, taxable_cents: null, rfr_cents: null, parts: null, withholding_rate: 0.075, per_room_cents: null, lives_alone: null };
      case "tax_notice_read":
        return reading;
      case "set_tax_notice":
        return null;
      case "finance_profile":
        return profile;
      default:
        return null;
    }
  }),
}));

import TaxCard from "../lib/TaxCard.svelte";
import { nav } from "../lib/nav.svelte";

const tax = {
  taxable_cents: 6000000, parts: 3, couple: true, single_parent: false, tax_cents: 300000, marginal_rate: 0.11, effective_rate: 0.11,
  average_rate: 0.05, qf_capped: false, decote_cents: 0, from_notice: false, per_room_cents: null, withholding_rate: null, computed_parts: 3,
  reductions_cents: 0, credits_cents: 0, net_tax_cents: 300000,
  income_year: 2025, rules_status: "official" as const, rules_note: null, qf_half_part_cap_cents: 180700,
};

async function settle() {
  for (let i = 0; i < 6; i++) {
    await tick();
    await new Promise((r) => setTimeout(r, 0));
  }
  flushSync();
}

describe("TaxCard: reading the notice", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | null = null;
  beforeEach(() => {
    calls.length = 0;
    target = document.body.appendChild(document.createElement("div"));
    reading = {
      notice: { year: 2023, taxable_cents: 7967900, rfr_cents: 8499600, parts: 3, withholding_rate: null, per_room_cents: 3257900, lives_alone: null, reductions_cents: 5200, credits_cents: 51700 },
      evidence: { year: "Code 2D-Doc de l'avis", rfr: "Code 2D-Doc de l'avis", parts: "Code 2D-Doc de l'avis", taxable: "Revenu imposable....  79679" },
      certified: ["year", "rfr", "parts"],
      code: { seal: "valid", document: "avis d'impôt sur les revenus", signed_on: "2024-07-10", key: "FR04 FPE7" },
      tax_cents: 652700, marginal_rate: 0.3, declarants: ["DUPONT MARIE", "DUPONT PAUL"], ocr: false, notes: [],
    };
  });
  afterEach(() => {
    if (app) unmount(app);
    target.remove();
  });

  it("offers to read the PDF, and fills the form with what is certified", async () => {
    app = mount(TaxCard, { target, props: { tax } });
    await settle();
    expect(target.textContent).toContain("Lire mon avis (PDF ou photo)");
    // A notice dropped elsewhere (bulk import) arrives through nav.
    nav.taxNoticeFile = new File([new Uint8Array([37, 80, 68, 70])], "avis.pdf");
    await settle();
    expect(calls.some((c) => c.cmd === "tax_notice_read")).toBe(true);
    const text = target.textContent ?? "";
    expect(text).toContain("Avis authentique");
    expect(text).toContain("10 juil. 2024");
    expect(text).toContain("DUPONT MARIE et DUPONT PAUL");
    expect(text).toContain("certifié");
    const inputs = [...target.querySelectorAll("input.input")] as HTMLInputElement[];
    const values = inputs.map((i) => i.value.replace(/\s/g, ""));
    expect(values).toContain("2023");
    expect(values).toContain("79679");
    expect(values).toContain("32579");
    // The withholding rate already entered is kept (not on the notice).
    expect(values).toContain("7,5");
    // Nothing saved before the user confirms.
    expect(calls.some((c) => c.cmd === "set_tax_notice")).toBe(false);
    (target.querySelector("form button.primary") as HTMLButtonElement).click();
    await settle();
    const saved = calls.find((c) => c.cmd === "set_tax_notice")?.args as { notice: Record<string, unknown> };
    expect(saved.notice.rfr_cents).toBe(8499600);
    expect(saved.notice.per_room_cents).toBe(3257900);
    expect(saved.notice.withholding_rate).toBe(0.075);
  });

  it("warns when the code's signature does not match", async () => {
    reading = { ...(reading as object), certified: [], code: { seal: "invalid", document: "avis d'impôt sur les revenus", signed_on: null, key: "FR06 FPE3" },
      notes: ["La signature du code 2D-Doc ne correspond pas à son contenu : ce document a peut-être été modifié."] };
    app = mount(TaxCard, { target, props: { tax } });
    await settle();
    nav.taxNoticeFile = new File([new Uint8Array([1])], "avis.pdf");
    await settle();
    const text = target.textContent ?? "";
    expect(text).toContain("Code 2D-Doc non vérifié");
    expect(text).toContain("a peut-être été modifié");
    expect(text).not.toContain("certifié ");
  });

  it("says next to the tax what the figure leaves out", async () => {
    app = mount(TaxCard, { target, props: { tax: { ...tax, parts_note: "Veuf ou veuve avec enfants : réduction non calculée." } } });
    await settle();
    // Outside the folded « Comment c'est calculé ».
    const visible = () => [...target.querySelectorAll("p.field-warn")].map((p) => p.textContent ?? "").join(" ");
    expect(visible()).toContain("Veuf ou veuve avec enfants");
    expect(visible()).not.toContain("outre-mer");
    unmount(app);
    profile = { territory: "antilles_reunion" };
    app = mount(TaxCard, { target, props: { tax } });
    await settle();
    expect(visible()).toContain("Tu habites outre-mer");
    profile = null;
  });

  it("asks where extra parts come from, and saves the reason", async () => {
    app = mount(TaxCard, { target, props: { tax: { ...tax, parts: 2, computed_parts: 2.5, high_income_cents: 450000, high_income_note: "contribution sur les hauts revenus." } } });
    await settle();
    expect(target.textContent?.replace(/\s+/g, " ")).toContain("de contribution sur les hauts revenus");
    nav.taxNoticeFile = new File([new Uint8Array([1])], "avis.pdf");
    await settle();
    expect(target.textContent).toContain("3 parts sur l'avis, Thunes en compte 2,5");
    const select = target.querySelector("form select") as HTMLSelectElement;
    select.value = "raised_alone";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
    expect(target.textContent).not.toContain("parts sur l'avis, Thunes en compte");
    (target.querySelector("form button.primary") as HTMLButtonElement).click();
    await settle();
    const saved = calls.find((c) => c.cmd === "set_tax_notice")?.args as { notice: Record<string, unknown> };
    expect(saved.notice.extra_part).toBe("raised_alone");
  });
});
