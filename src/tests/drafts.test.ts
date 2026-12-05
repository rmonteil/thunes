// Travail en cours : brouillons gardés dans le coffre, repris à la réouverture,
// et liste unique « À reprendre ».
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
/** Le coffre : brouillons par sorte. */
const vault = new Map<string, { kind: string; title: string; summary: string; updated_at: string; data: unknown }>();
let analyzed: unknown[] = [];
/** Lecture des relevés en masse, relâchée par le test. */
let gate: Promise<void> | null = null;

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    switch (cmd) {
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
        return [...vault.values()].map(({ kind, title, summary, updated_at }) => ({ kind, title, summary, updated_at }));
      case "import_batch_read": {
        if (gate) await gate;
        const name = args.fileName as string;
        return [{
          file_name: name, file_hash: `h-${name}`, index: 0, count: 1, account_id: 7, suggested: true, previous_import: null,
          parsed: { format: "PDF", institution: "BoursoBank", account_hint: "123", account_kind: "compte_courant", operations: [{ date: "2026-10-02", label: "CB", amount_cents: -1000 }], balances: [] },
        }];
      }
      case "import_batch_analyze":
        analyzed = args.items as unknown[];
        return (args.items as unknown[]).map(() => ({
          period: ["2026-10-01", "2026-10-31"], checks: [{ level: "ok", title: "Soldes justes", detail: "" }],
          operations: [{ date: "2026-10-02", label: "CB", amount_cents: -1000, duplicate: false, duplicate_of: null, fingerprint: "f" }],
          new_operations: 1, duplicate_operations: 0, valuations: [], needs_closing_balance: false,
        }));
      case "preview_category_rule":
        return { matched: 0, changed: 0, manual: 0, other_rule: 0, total_cents: 0, first: null, last: null, samples: [] };
      default:
        return null;
    }
  }),
}));

import RuleEditor from "../lib/RuleEditor.svelte";
import ImportBatch from "../lib/ImportBatch.svelte";
import TodoButton from "../lib/TodoButton.svelte";
import TodoPanel from "../lib/TodoPanel.svelte";
import { work } from "../lib/drafts.svelte";
import { nav } from "../lib/nav.svelte";
import { imports } from "../lib/imports.svelte";

const settle = async () => {
  for (let i = 0; i < 5; i++) {
    await vi.advanceTimersByTimeAsync(300);
    await tick();
  }
  flushSync();
};

describe("brouillons", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    vi.useFakeTimers();
    calls.length = 0;
    vault.clear();
    work.list = [];
    work.toast = "";
    gate = null;
    imports.jobs = [];
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    target.remove();
    vi.useRealTimers();
  });

  const type = (label: string, value: string) => {
    const el = target.querySelector<HTMLInputElement>(`input[aria-label='${label}']`) ?? target.querySelector<HTMLInputElement>("input")!;
    el.value = value;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };

  it("garde une règle en cours, la reprend à la réouverture et l'efface une fois enregistrée", async () => {
    const props = { accounts: [], initial: {}, onClose: () => {}, onSaved: () => {} };
    app = mount(RuleEditor, { target, props });
    await settle();
    expect(calls.some((c) => c.cmd === "save_draft")).toBe(false); // rien saisi : pas de brouillon
    expect(target.textContent).toContain("Enregistrement automatique");
    type("Texte à chercher", "NETFLIX");
    await settle();
    const d = vault.get("rule:new")!;
    expect(d.title).toContain("NETFLIX");
    expect(target.textContent).toContain("Brouillon enregistré");
    expect(target.textContent).toContain("Tu peux fermer");

    // Fermeture : on dit où le retrouver.
    unmount(app);
    app = undefined;
    expect(work.toast).toContain("À faire");

    // Réouverture : la saisie revient.
    app = mount(RuleEditor, { target, props });
    await settle();
    const input = target.querySelector<HTMLInputElement>("input[aria-label='Texte à chercher']") ?? target.querySelector<HTMLInputElement>("input")!;
    expect(input.value).toBe("NETFLIX");
    expect(target.textContent).toContain("Repris là où tu t'étais arrêté");

    // « Repartir de zéro » demande confirmation puis vide le formulaire.
    const discard = () => target.querySelector<HTMLButtonElement>("button.discard")!;
    discard().click();
    flushSync();
    expect(discard().textContent).toContain("Confirmer");
    discard().click();
    await settle();
    expect(vault.has("rule:new")).toBe(false);
    expect((target.querySelector<HTMLInputElement>("input[aria-label='Texte à chercher']") ?? target.querySelector<HTMLInputElement>("input")!).value).toBe("");
  });

  it("rouvre un import en masse tel qu'il a été laissé, sans relire les fichiers", async () => {
    const section = (i: number) => ({
      file_name: `releve-${i}.pdf`, file_hash: `h${i}`, index: 0, count: 1, account_id: 7, suggested: true, previous_import: null,
      parsed: { format: "PDF", institution: "BoursoBank", account_hint: "123", account_kind: "compte_courant", operations: [{ date: "2026-10-02", label: "CB", amount_cents: -1000 }], balances: [] },
    });
    vault.set("import-batch", {
      kind: "import-batch", title: "Import de 2 relevés", summary: "", updated_at: "2026-12-04T22:00:00Z",
      data: { items: [{ section: section(1), accountId: 7, chosen: true, include: true }, { section: section(2), accountId: 7, chosen: false, include: false }], failures: [], newAccounts: {}, acceptErrors: false },
    });
    app = mount(ImportBatch, { target, props: { files: [], accounts: [{ id: 7, name: "Courant", institution: "BoursoBank", kind: "compte_courant", currency: "EUR", archived: false, created_at: "", link_id: null }], onClose: () => {}, onDone: () => {} } });
    await settle();
    expect(calls.some((c) => c.cmd === "import_batch_read")).toBe(false);
    expect(analyzed).toHaveLength(2);
    const boxes = [...target.querySelectorAll<HTMLInputElement>("input[type='checkbox']")];
    // la case décochée par l'utilisateur le reste
    expect(boxes.map((b) => b.checked)).toEqual([true, false]);
    expect(target.textContent).toContain("Repris là où tu t'étais arrêté");
  });

  it("continue de lire les relevés quand on quitte la page et les range dans le brouillon", async () => {
    let release!: () => void;
    gate = new Promise<void>((r) => (release = r));
    const accounts = [{ id: 7, name: "Courant", institution: "BoursoBank", kind: "compte_courant" as const, currency: "EUR", archived: false, created_at: "", link_id: null }];
    const files = ["a.pdf", "b.pdf"].map((n) => {
      const f = new File([new Uint8Array([37])], n);
      Object.defineProperty(f, "arrayBuffer", { value: async () => new Uint8Array([37]).buffer });
      return f;
    });
    app = mount(ImportBatch, { target, props: { files, accounts, onClose: () => {}, onDone: () => {} } });
    await settle();
    expect(target.textContent).toContain("Lecture 0/2");
    // Changement de page pendant la lecture.
    unmount(app);
    app = undefined;
    target.innerHTML = "";
    release();
    await settle();
    const saved = vault.get("import-batch")!.data as { items: { fresh?: boolean }[] };
    expect(saved.items).toHaveLength(2);
    expect(saved.items.every((it) => it.fresh)).toBe(true);
    expect(imports.jobs[0]).toMatchObject({ kind: "import-batch", phase: "prêt", note: "2 relevés lus, à vérifier" });
    // Retour : l'écran repart du brouillon, sans relire les fichiers, et contrôle les relevés.
    calls.length = 0;
    app = mount(ImportBatch, { target, props: { files: [], accounts, onClose: () => {}, onDone: () => {} } });
    await settle();
    expect(calls.some((c) => c.cmd === "import_batch_read")).toBe(false);
    expect(analyzed).toHaveLength(2);
    expect(imports.jobs).toHaveLength(0);
    expect([...target.querySelectorAll<HTMLInputElement>("input[type='checkbox']")].map((b) => b.checked)).toEqual([true, true]);
  });

  it("liste le travail à reprendre en haut de page, et l'ouvre ou l'abandonne", async () => {
    vault.set("rule:new", { kind: "rule:new", title: "Nouvelle règle « NETFLIX »", summary: "vers Loisirs", updated_at: "2026-12-05T01:00:00Z", data: {} });
    vault.set("donation", { kind: "donation", title: "Nouvelle donation", summary: "Moi → Léa", updated_at: "2026-12-05T01:00:00Z", data: {} });
    app = mount(TodoButton, { target });
    await settle();
    const pill = target.querySelector<HTMLButtonElement>("button.pill")!;
    expect(pill.textContent).toContain("2");
    expect(pill.textContent).toContain("À faire");
    pill.click();
    flushSync();
    expect(nav.gapsOpen).toBe(true);
    const drawer = document.createElement("div");
    document.body.appendChild(drawer);
    const panel = mount(TodoPanel, { target: drawer, props: { handlers: { addAccount: () => {}, addProperty: () => {} } } });
    await settle();
    expect(drawer.textContent).toContain("Nouvelle règle « NETFLIX »");
    expect(drawer.textContent).toContain("coffre chiffré");

    const row = (title: string) => [...drawer.querySelectorAll("li")].find((li) => li.textContent?.includes(title))!;
    // Abandonner : confirmation, puis retiré
    const drop = row("Nouvelle donation").querySelectorAll("button")[1] as HTMLButtonElement;
    drop.click();
    flushSync();
    drop.click();
    await settle();
    expect(vault.has("donation")).toBe(false);
    expect(target.querySelector("button.pill")!.textContent).toContain("1");
    expect(drawer.textContent).not.toContain("Nouvelle donation");

    // Reprendre : on va dans Réglages › Catégories, l'éditeur rouvre la règle
    (row("Nouvelle règle").querySelector("button.primary") as HTMLButtonElement).click();
    flushSync();
    expect(nav.view).toBe("reglages");
    expect(nav.settingsTab).toBe("categories");
    expect(nav.resume).toBe("rule:new");
    expect(nav.gapsOpen).toBe(false);
    unmount(panel);
  });
});
