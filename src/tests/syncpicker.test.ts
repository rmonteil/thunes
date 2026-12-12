// « Synchroniser » dialog: every connection and account checked by default,
// the user unchecks what to leave out, then confirms.
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SyncChoice } from "../lib/api";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    if (cmd === "sync_targets")
      return [
        {
          link_id: 1, label: "BoursoBank", provider: "enable_banking", last_sync_at: null,
          accounts: [
            { uid: "a", name: "Compte courant", card: false, followed: true, account_id: 10 },
            { uid: "b", name: "Livret A", card: false, followed: true, account_id: 11 },
          ],
        },
        { link_id: 2, label: "Coinbase", provider: "coinbase", last_sync_at: null, accounts: [] },
      ];
    return null;
  }),
}));

import SyncPicker from "../lib/SyncPicker.svelte";

async function settle() {
  for (let i = 0; i < 5; i++) await tick();
  await new Promise((r) => setTimeout(r, 0));
  flushSync();
}

describe("sync picker", () => {
  let target: HTMLElement;
  let app: ReturnType<typeof mount>;
  let confirmed: SyncChoice[] | null;
  beforeEach(async () => {
    confirmed = null;
    target = document.body.appendChild(document.createElement("div"));
    app = mount(SyncPicker, { target, props: { onConfirm: (c: SyncChoice[]) => (confirmed = c), onClose: () => {}, onManage: () => {} } });
    await settle();
  });
  afterEach(() => {
    unmount(app);
    target.remove();
  });
  const boxes = () => [...target.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
  const confirm = () => [...target.querySelectorAll<HTMLButtonElement>("footer button")].at(-1)!;

  it("checks everything by default", () => {
    expect(boxes()).toHaveLength(4);
    expect(boxes().every((b) => b.checked)).toBe(true);
    confirm().click();
    expect(confirmed).toEqual([{ link_id: 1, skip: [] }, { link_id: 2, skip: [] }]);
  });

  it("leaves out an unchecked account and an unchecked connection", async () => {
    boxes()[2].click(); // Livret A
    await settle();
    boxes()[3].click(); // Coinbase
    await settle();
    confirm().click();
    expect(confirmed).toEqual([{ link_id: 1, skip: ["b"] }]);
  });

  it("unchecks a bank when all its accounts are unchecked", async () => {
    boxes()[1].click();
    await settle();
    boxes()[2].click();
    await settle();
    expect(boxes()[0].checked).toBe(false);
    confirm().click();
    expect(confirmed).toEqual([{ link_id: 2, skip: [] }]);
  });
});
