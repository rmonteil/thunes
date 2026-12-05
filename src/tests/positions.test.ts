// Lignes de bourse : contrôle des codes ISIN et fiche « Lignes du portefeuille ».
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

const calls: { cmd: string; args: unknown }[] = [];
const view = {
  account_id: 1,
  lines: [
    {
      position: { id: 7, account_id: 1, isin: "FR001400U5Q4", quantity: 1000, pru: 5, source: "saisie" },
      security: { isin: "FR001400U5Q4", name: "Amundi PEA Monde (MSCI World) UCITS ETF", symbol: "DCAM.PA", currency: "EUR", kind: "etf", index_code: "msci_world", country: null, sector: null, ter: 0.002, pea: true },
      price: 6, price_date: "2026-12-04", price_source: "marche", value_cents: 600000, cost_cents: 500000, gain_cents: 100000, gain_pct: 0.2,
      weight: 0.98, stale: false, dividends_cents: 0,
    },
  ],
  cash_cents: 12000, total_cents: 612000, cost_cents: 500000, gain_cents: 100000, oldest_price: "2026-12-04", missing_prices: [], txs: 0, dividends_cents: 0,
};
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case "positions_view":
        return view;
      case "quotes_refresh":
        return { added: 0, missing: [], error: null, skipped: true };
      case "security_search":
        return [{ isin: "LU1681043599", name: "Amundi MSCI World UCITS ETF EUR (C)", symbol: "CW8.PA", kind: "etf", pea: true, ter: 0.0038, known: false }];
      case "position_save":
        return view;
      default:
        return null;
    }
  }),
}));

import { isinProblem, isinValid, parseNumber } from "../lib/securities";
import Positions from "../lib/Positions.svelte";

describe("codes ISIN", () => {
  it("vérifie le chiffre de contrôle comme le cœur Rust", () => {
    expect(isinValid("FR0010315770")).toBe(true);
    expect(isinValid("US0378331005")).toBe(true);
    expect(isinValid("IE00B4L5Y983")).toBe(true);
    expect(isinValid("FR0010315771")).toBe(false);
    expect(isinProblem("FR0010315771")).toContain("contrôle");
    expect(isinProblem("FR00103157")).toContain("12 caractères");
    expect(isinProblem("amundi")).toBeNull();
    expect(parseNumber("1 234,5")).toBe(1234.5);
  });
});

describe("lignes du portefeuille", () => {
  let app: ReturnType<typeof mount> | undefined;
  afterEach(() => {
    if (app) unmount(app);
    document.body.innerHTML = "";
    calls.length = 0;
  });

  it("affiche les lignes, puis ajoute un titre trouvé par son nom", async () => {
    vi.useFakeTimers();
    const target = document.body.appendChild(document.createElement("div"));
    const account = { id: 1, name: "PEA", institution: "BoursoBank", kind: "pea", currency: "EUR", archived: false, created_at: "", link_id: null };
    app = mount(Positions, { target, props: { account: account as never, onChanged: () => {} } });
    await vi.advanceTimersByTimeAsync(10);
    await tick();
    expect(target.textContent).toContain("Amundi PEA Monde");
    expect(target.textContent?.replace(/\s/g, " ")).toContain("1 000 × 6,00");
    expect(calls.some((c) => c.cmd === "quotes_refresh")).toBe(true);

    // Le bouton d'ajout est dans le titre de la section « Portefeuille ».
    expect(target.querySelector(".sheet-title")?.textContent).toBe("Portefeuille");
    expect(target.textContent).toContain("Espèces");
    [...target.querySelectorAll<HTMLButtonElement>(".sheet-actions button")].find((b) => b.textContent?.includes("+ Ligne"))!.click();
    flushSync();
    const input = target.querySelector(".search input") as HTMLInputElement;
    input.value = "cw8";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await vi.advanceTimersByTimeAsync(200);
    await tick();
    await tick();
    expect(calls.some((c) => c.cmd === "security_search")).toBe(true);
    (target.querySelector(".hits button") as HTMLButtonElement).click();
    flushSync();
    const qty = target.querySelectorAll<HTMLInputElement>(".add .grid2 input")[0];
    qty.value = "3";
    qty.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    (target.querySelector(".add") as HTMLFormElement).requestSubmit();
    await vi.advanceTimersByTimeAsync(10);
    const save = calls.find((c) => c.cmd === "position_save");
    expect(save?.args).toMatchObject({ accountId: 1, isin: "LU1681043599", quantity: 3, pru: null });
    vi.useRealTimers();
  });
});
