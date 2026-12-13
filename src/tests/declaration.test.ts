// Mon impôt › Ma déclaration (My tax › My tax return): groups, one-sentence instruction, checked
// boxes saved, total that doesn't drop when checking, "ordre de la déclaration" (form order) mode.
import { mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
const item = (over: Record<string, unknown>) => ({
  help: "per", group: "gagner", form: "2042", title: "", action: "", detail: "Précision longue", cases: [], gain_cents: null, gain_kind: null,
  fine_cents: null, link: null, done: false, uncertain: false, ops: [], ...over,
});
const guide = {
  year: 2026, filing_year: 2027, partial_year: true, total_gain_cents: 120000, tax_known: true,
  nothing_to_declare: ["PEA : rien tant que tu ne retires pas"],
  corrections: [
    { op: { id: 42, date: "2026-07-14", label: "PRLV SEPA AUTOROUTES DU SUD LA", amount_cents: 3120, by_user: false }, detected: "syndicat", chosen: null },
  ],
  items: [
    item({ id: "micro:2:5UE", help: "micro", group: "oublier", form: "2042 C PRO", title: "Chiffre d'affaires de « Studio »", action: "Reporte 8 490 € en case 5UE (Léa).", cases: [{ code: "5UE", who: "Léa", amount_cents: 849000 }], link: "freelance" }),
    item({ id: "crypto_3916bis", help: "crypto_3916bis", group: "oublier", form: "3916-bis", title: "Comptes crypto à l'étranger", action: "Déclare tes 2 comptes.", cases: [{ code: "8UU", who: "", amount_cents: null }], fine_cents: 150000 }),
    item({ id: "per", title: "Versements sur ton PER", action: "Reporte tes versements en case 6NS.", cases: [{ code: "6NS", who: "", amount_cents: 300000 }], gain_cents: 90000, gain_kind: "deduction", link: "plan" }),
    item({ id: "emploi_domicile", help: "emploi_domicile", form: "2042 RICI", title: "Emploi à domicile", action: "Reporte le total en 7DB.", cases: [{ code: "7DB", who: "", amount_cents: null }], gain_cents: 30000, gain_kind: "credit" }),
    item({ id: "salaires:1", help: "salaires", group: "verifier", title: "Tes salaires", action: "Vérifie la case 1AJ.", cases: [{ code: "1AJ", who: "", amount_cents: 4000000 }] }),
    item({ id: "syndicat", help: "syndicat", form: "2042 RICI", title: "Cotisations syndicales", action: "Reporte 180 € en case 7AC.", cases: [{ code: "7AC", who: "", amount_cents: 18000 }], gain_cents: 11880, gain_kind: "credit",
      ops: [{ id: 7, date: "2026-03-05", label: "PRLV SEPA CFDT COTISATION", amount_cents: 18000, by_user: false }] }),
    item({ id: "frais_reels:1", help: "frais_reels", group: "regarder", title: "Tu fais plus de 17 km pour aller travailler ?", action: "Seulement si oui." }),
  ],
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    if (cmd === "declaration_guide") return JSON.parse(JSON.stringify(guide));
    return null;
  }),
}));

import DeclarationGuide from "../lib/DeclarationGuide.svelte";

const flush = async () => {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
};

describe("my tax return", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    calls.length = 0;
    localStorage.clear();
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    target.remove();
  });

  it("summarizes, groups and says what to do in one sentence", async () => {
    app = mount(DeclarationGuide, { target, props: { scope: { persons: [], categories: [] } } });
    await flush();
    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("Ma déclaration 2027");
    expect(text).toContain("6 cases à remplir au printemps 2027");
    expect(text).toContain("1 500 € d'amende évitée");
    // The sentence repeats the « 5UE (Léa) : 8 490 € » chip: shown with « Détails » only (audit v19).
    expect(text).not.toContain("Reporte 8 490 € en case 5UE (Léa).");
    expect(text).toContain("5UE (Léa) : 8 490 €");
    expect(text).toContain("Annexe indépendants");
    expect(text).not.toContain("2042 C PRO");
    expect(text).toContain("Case 8UU à cocher");
    expect(text).toContain("pour toi, même sans impôt");
    expect(text).toContain("À regarder si ça te concerne");
    // "À vérifier" (to check) is collapsed by default, the detail only appears on click.
    expect(text).not.toContain("Vérifie la case 1AJ.");
    expect(text).not.toContain("Précision longue");
    // No checkbox for a mere question.
    expect(target.querySelectorAll('[data-group="regarder"] input[type="checkbox"]').length).toBe(0);
  });

  it("saves a checked box without lowering the total", async () => {
    app = mount(DeclarationGuide, { target, props: { scope: { persons: [], categories: [] } } });
    await flush();
    const box = target.querySelector<HTMLInputElement>('#decl-per input[type="checkbox"]')!;
    box.click();
    await flush();
    expect(calls.find((c) => c.cmd === "declaration_check")?.args).toEqual({ id: "per", done: true });
    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("1 200 €");
    expect(text).toContain("900 € déjà sécurisés");
    expect(text).toContain("1 sur 6 faite");
  });

  it("follows the online tax return order, sections to tick first", async () => {
    app = mount(DeclarationGuide, { target, props: { scope: { persons: [], categories: [] } } });
    await flush();
    const seg = [...target.querySelectorAll("button, [role=radio]")].find((b) => b.textContent?.includes("Dans l'ordre de la déclaration")) as HTMLElement;
    seg.click();
    await flush();
    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("coche d'abord ces rubriques");
    expect(text).toContain("Revenus des indépendants (2042 C PRO)");
    const titles = [...target.querySelectorAll("li .title")].map((t) => t.textContent);
    expect(titles.indexOf("Tes salaires")).toBeLessThan(titles.indexOf("Versements sur ton PER"));
    expect(titles.indexOf("Comptes crypto à l'étranger")).toBeGreaterThan(titles.indexOf("Emploi à domicile"));
  });

  it("removes a transaction from a line, moves it or undoes the correction", async () => {
    app = mount(DeclarationGuide, { target, props: { scope: { persons: [], categories: [] } } });
    await flush();
    const row = target.querySelector<HTMLElement>("#decl-syndicat")!;
    const show = [...row.querySelectorAll("button")].find((b) => b.textContent?.includes("Voir l'opération"))!;
    show.click();
    await flush();
    expect(row.textContent).toContain("PRLV SEPA CFDT COTISATION");
    // The "Cotisations syndicales" (union dues) line does not offer itself, nor alimony received (a credit).
    const options = [...row.querySelectorAll("option")].map((o) => o.value);
    expect(options).toContain("dons");
    expect(options).not.toContain("syndicat");
    expect(options).not.toContain("pension_recue");
    [...row.querySelectorAll("button")].find((b) => b.textContent === "Retirer de cette ligne")!.click();
    await flush();
    expect(calls.find((c) => c.cmd === "declaration_set_op")?.args).toEqual({ id: 7, bucket: "aucune" });
    // The guide is reloaded after the correction.
    expect(calls.filter((c) => c.cmd === "declaration_guide").length).toBe(2);

    // At the bottom: the corrected transaction, with "Annuler" (undo).
    const box = target.querySelector<HTMLElement>(".corrections")!;
    [...box.querySelectorAll("button")].find((b) => b.textContent === "Afficher")!.click();
    await flush();
    expect(box.textContent).toContain("Retirée de « Cotisations syndicales »");
    [...box.querySelectorAll("button")].find((b) => b.textContent === "Annuler")!.click();
    await flush();
    expect(calls.filter((c) => c.cmd === "declaration_set_op").at(-1)?.args).toEqual({ id: 42, bucket: null });
  });
});
