// Exceptional expenses: suggestions answered in one click (Budget › Vue
// d'ensemble, Compte commun). The engine is in Rust (thunes_core::exceptional).
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    return null;
  }),
}));

import ExceptionalBox from "../lib/ExceptionalBox.svelte";
import type { ExceptionalSuggestion } from "../lib/api";

const settle = async () => {
  for (let i = 0; i < 5; i++) {
    await new Promise((r) => setTimeout(r, 0));
    await tick();
  }
  flushSync();
};

const item = (id: number, label: string, amount: number, usual: number | null): ExceptionalSuggestion => ({
  id, account_id: 1, date: "2026-11-17", label, category_key: "depense:shopping", amount_cents: amount,
  usual_month_cents: 200_000, usual_cents: usual,
});

describe("exceptional expenses", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount> | undefined;
  beforeEach(() => {
    calls.length = 0;
    target = document.body.appendChild(document.createElement("div"));
  });
  afterEach(() => {
    if (app) unmount(app);
    app = undefined;
    target.remove();
  });

  it("explains each suggestion and marks or dismisses it in one click", async () => {
    const onChanged = vi.fn();
    app = mount(ExceptionalBox, {
      target,
      props: { items: [item(7, "CARTE DARTY LAVE-LINGE", 64_900, null), item(8, "GARAGE DU CENTRE", 90_000, 12_000)], onChanged },
    });
    flushSync();
    const text = target.textContent ?? "";
    expect(text).toContain("2 dépenses sortent de l'ordinaire");
    expect(text).toContain("jamais payé à ce bénéficiaire");
    expect(text).toContain("32 % d'un mois habituel");
    expect(text).toContain("d'habitude chez ce bénéficiaire");

    const buttons = [...target.querySelectorAll("button")];
    buttons.find((b) => b.textContent === "Exceptionnelle")!.click();
    await settle();
    expect(calls).toContainEqual({ cmd: "set_operations_exceptional", args: { ids: [7], exceptional: true } });
    expect(onChanged).toHaveBeenCalled();
    expect(target.textContent).toContain("Une dépense sort de l'ordinaire");

    [...target.querySelectorAll("button")].find((b) => b.textContent === "Non, normale")!.click();
    await settle();
    expect(calls).toContainEqual({ cmd: "set_operations_exceptional", args: { ids: [8], exceptional: false } });
    expect(target.querySelector("section")).toBeNull();
  });

  it("shows nothing without suggestions", () => {
    app = mount(ExceptionalBox, { target, props: { items: [], onChanged: () => {} } });
    flushSync();
    expect(target.querySelector("section")).toBeNull();
  });
});
