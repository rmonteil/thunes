// Ventilation d'une opération : la première part prend le reste, la somme
// doit tomber juste, et les parts partent signées comme l'opération.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    return null;
  }),
}));

import SplitEditor from "../lib/SplitEditor.svelte";
import { keyLabel } from "../lib/financeLabels";
import type { OperationRow } from "../lib/api";

const op: OperationRow = {
  id: 7, account_id: 1, date: "2026-11-03", value_date: null, label: "CB CARREFOUR", counterparty: null,
  amount_cents: -12000, source: "banque", category: null, note: "", category_key: "depense:alimentation", manual: false,
};

describe("ventiler une opération", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  let saved = "";
  beforeEach(() => {
    calls.length = 0;
    saved = "";
    target = document.body.appendChild(document.createElement("div"));
    app = mount(SplitEditor, { target, props: { op, onClose: () => {}, onSaved: (m: string) => (saved = m) } });
    flushSync();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const input = (label: string) => target.querySelector<HTMLInputElement>(`input[aria-label='${label}']`)!;
  const type = (label: string, value: string) => {
    const el = input(label);
    el.value = value;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const select = (label: string, value: string) => {
    const el = target.querySelector<HTMLSelectElement>(`select[aria-label='${label}']`)!;
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  const button = (text: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === text)!;

  it("calcule la première part et enregistre des parts signées", async () => {
    // La catégorie actuelle est reprise sur la première part.
    expect(target.querySelector<HTMLSelectElement>("select[aria-label='Catégorie de la part 1']")!.value).toBe("depense:alimentation");
    expect(button("Enregistrer").disabled).toBe(true);
    type("Montant de la part 2", "25");
    expect(input("Montant de la part 1 (le reste)").value).toBe("95,00");
    expect(target.textContent).toContain("Choisis une catégorie pour chaque part.");
    select("Catégorie de la part 2", "depense:shopping");
    type("Note de la part 2", "lampe");
    expect(button("Enregistrer").disabled).toBe(false);
    button("Enregistrer").click();
    await tick();
    await tick();
    const call = calls.find((c) => c.cmd === "set_operation_splits")!;
    expect(call.args).toEqual({
      id: 7,
      parts: [
        { amount_cents: -9500, category: "depense:alimentation", note: "" },
        { amount_cents: -2500, category: "depense:shopping", note: "lampe" },
      ],
    });
    expect(saved).toContain("ventilée en 2 parts");
  });

  it("signale le reste et répartit à parts égales", () => {
    // Dès qu'on touche la première part, elle n'est plus calculée.
    input("Montant de la part 1 (le reste)").dispatchEvent(new Event("focus"));
    flushSync();
    type("Montant de la part 1", "50");
    expect(target.textContent?.replace(/[  ]/g, " ")).toContain("Il reste 70,00 € à répartir.");
    button("+ Ajouter une part").click();
    flushSync();
    button("Parts égales").click();
    flushSync();
    expect([1, 2, 3].map((i) => input(`Montant de la part ${i}`).value)).toEqual(["40,00", "40,00", "40,00"]);
  });

  it("nomme une opération ventilée", () => {
    expect(keyLabel("ventilee")).toBe("Ventilée");
  });
});
