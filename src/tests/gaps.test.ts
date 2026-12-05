// « Ce qu'il manque » : le panneau regroupe les points par rubrique, filtre par
// importance, ignore un point et suit sa passerelle vers la fiche du compte.
import { flushSync, mount, tick, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";

const calls: [string, unknown][] = [];
let dismissed = false;
const gap = (id: string, area: string, weight: string, title: string, fix: unknown = null) => ({ id, area, weight, title, why: "pourquoi", fix, account_id: null, dismissable: id !== "union" });
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push([cmd, args]);
    if (cmd === "dismiss_data_gap") dismissed = true;
    if (cmd === "data_gaps") {
      const home = gap("home", "immobilier", "bonus", "Ta résidence principale");
      return {
        score: dismissed ? 80 : 70,
        checks: 12,
        gaps: [
          gap("birth:me", "famille", "essentiel", "Ta date de naissance", { label: "Compléter ma fiche", kind: "person", id: 1, field: null, view: null, tab: null }),
          gap("fee:7", "comptes", "utile", "Frais de « AV »", { label: "Saisir les frais", kind: "account", id: 7, field: "fee", view: null, tab: null }),
          gap("union", "famille", "essentiel", "Ton statut avec Léa : marié, pacsé, concubin ?", { label: "Préciser le statut", kind: "person", id: 2, field: null, view: null, tab: null }),
          ...(dismissed ? [] : [home]),
        ],
        dismissed: dismissed ? [home] : [],
      };
    }
    return null;
  }),
}));

import DataGapsPanel from "../lib/DataGapsPanel.svelte";
import { nav } from "../lib/nav.svelte";

async function settle() {
  for (let i = 0; i < 4; i++) {
    await Promise.resolve();
    await tick();
  }
}

describe("Ce qu'il manque", () => {
  it("regroupe, filtre, ignore et ouvre le bon champ", async () => {
    const target = document.createElement("div");
    document.body.appendChild(target);
    const c = mount(DataGapsPanel, { target, props: { handlers: { addAccount: () => {}, addProperty: () => {} } } });
    await settle();
    expect(target.textContent).toContain("70 %");
    const headings = [...target.querySelectorAll("h3")].map((h) => h.textContent);
    expect(headings.some((h) => h?.startsWith("Comptes et placements"))).toBe(true);
    expect(headings.some((h) => h?.startsWith("Famille et profil"))).toBe(true);

    // filtre « Essentiel »
    const essential = [...target.querySelectorAll<HTMLButtonElement>(".filters button")].find((b) => b.textContent?.includes("Essentiel"))!;
    essential.click();
    flushSync();
    expect(target.textContent).not.toContain("Frais de « AV »");
    [...target.querySelectorAll<HTMLButtonElement>(".filters button")][0].click();
    flushSync();

    // le statut du couple ne s'ignore pas
    const unionRow = [...target.querySelectorAll("li")].find((li) => li.textContent?.includes("Ton statut avec Léa"))!;
    expect(unionRow.textContent).not.toContain("Ignorer");
    expect(unionRow.textContent).toContain("Préciser le statut");

    // ignorer un point : il passe dans « Points ignorés »
    const homeRow = [...target.querySelectorAll("li")].find((li) => li.textContent?.includes("résidence principale"))!;
    [...homeRow.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Ignorer")!.click();
    await settle();
    expect(calls.some(([cmd, a]) => cmd === "dismiss_data_gap" && (a as { id: string }).id === "home")).toBe(true);
    expect(target.textContent).toContain("Points ignorés (1)");

    // passerelle : la fiche du compte s'ouvre sur le champ des frais
    nav.gapsOpen = true;
    const feeRow = [...target.querySelectorAll("li")].find((li) => li.textContent?.includes("Frais de"))!;
    [...feeRow.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Saisir les frais")!.click();
    await settle();
    expect(nav.openAccountId).toBe(7);
    expect(nav.focusField).toBe("fee");
    expect(nav.gapsOpen).toBe(false);
    unmount(c);
  });
});
