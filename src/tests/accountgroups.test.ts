// Patrimoine > Comptes (Net worth > Accounts): each category has a distinct header (total,
// share, number of accounts) that collapses, and the collapsed state is kept across sessions.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
vi.mock("../lib/Chart.svelte", async () => await import("./ChartStub.svelte"));

import Dashboard from "../lib/Dashboard.svelte";

function acc(id: number, name: string, kind: string, value: number) {
  return {
    account: { id, name, kind, institution: "BoursoBank", archived: false, link_id: null },
    value_cents: value, last_date: null, change_30d: null, invested_cents: null, invested_on: null,
    gain: null, weight: 1, full_value_cents: value, owners: [],
  };
}

const data = {
  as_of: "2026-12-04", total_cents: 0, changes: [], by_category: [], by_kind: [], by_person: [], history: [], gain: null,
  accounts: [
    acc(1, "Compte courant perso", "compte_courant", 300000),
    acc(2, "Compte travaux", "compte_courant", 100000),
    acc(3, "Livret A", "livret_a", 400000),
  ],
};

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
  localStorage.clear();
});

describe("grouped account list", () => {
  it("shows one header per category with total, share and number of accounts", () => {
    app = mount(Dashboard, { target: document.body, props: { data: data as any, part: "comptes", onOpen: () => {} } });
    flushSync();
    const heads = [...document.querySelectorAll("tr.group")].map((r) => r.textContent!.replace(/\s+/g, " "));
    expect(heads).toHaveLength(2);
    expect(heads[0]).toContain("Liquidités");
    expect(heads[0]).toContain("2 comptes");
    expect(heads[0]).toContain("50");
    expect(heads[1]).toContain("1 compte");
  });

  it("collapses a category and remembers it", () => {
    app = mount(Dashboard, { target: document.body, props: { data: data as any, part: "comptes", onOpen: () => {} } });
    flushSync();
    expect(document.body.textContent).toContain("Compte travaux");
    const btn = document.querySelector<HTMLButtonElement>("tr.group .chevron")!;
    expect(btn.getAttribute("aria-expanded")).toBe("true");
    btn.click();
    flushSync();
    expect(document.body.textContent).not.toContain("Compte travaux");
    expect(document.body.textContent).toContain("Livret A");
    expect(JSON.parse(localStorage.getItem("thunes.accounts.collapsed")!)).toEqual({ liquidites: true });
    unmount(app);
    app = mount(Dashboard, { target: document.body, props: { data: data as any, part: "comptes", onOpen: () => {} } });
    flushSync();
    expect(document.body.textContent).not.toContain("Compte travaux");
  });
});
