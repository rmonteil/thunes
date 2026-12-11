// Navigation v0.28: history (Back), old addresses, two-level menu
// tailored to the household, breadcrumb and "+" button by life event.
import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));

import { back, go, history, nav, openCrypto, openImport, openOperations, openPerson } from "../lib/nav.svelte";
import { SECTIONS, hiddenCount, pageInfo, visibleSubs, type Household } from "../lib/pages";
import { setShowAll } from "../lib/menu.svelte";
import Sidebar from "../lib/Sidebar.svelte";
import AddMenu from "../lib/AddMenu.svelte";

const NONE: Household = { immobilier: false, crypto: false, joint: false, contrat: false, famille: false };
const ALL: Household = { immobilier: true, crypto: true, joint: true, contrat: true, famille: true };

beforeEach(() => {
  history.stack.length = 0;
  nav.view = "accueil";
  nav.wealthTab = "vue";
  nav.budgetTab = "flux";
  setShowAll(false);
});

describe("navigation history", () => {
  it("Back returns to the pages left, in order", () => {
    go("patrimoine", "comptes");
    go("revenus", "salaire");
    openCrypto("impots");
    expect([nav.view, nav.wealthTab, nav.cryptoTab]).toEqual(["patrimoine", "crypto", "impots"]);
    expect(back()).toBe(true);
    expect([nav.view, nav.incomeTab]).toEqual(["revenus", "salaire"]);
    back();
    expect([nav.view, nav.wealthTab]).toEqual(["patrimoine", "comptes"]);
    back();
    expect(nav.view).toBe("accueil");
    expect(back()).toBe(false);
  });

  it("staying on the same page adds nothing to the history", () => {
    go("budget", "operations");
    openOperations({ uncategorized: true });
    expect(history.stack).toHaveLength(1);
  });

  it("the import is a page: Back returns to where we were", () => {
    go("objectifs", "projections");
    openImport();
    expect(nav.view).toBe("import");
    back();
    expect([nav.view, nav.goalsTab]).toEqual(["objectifs", "projections"]);
  });

  it("old addresses lead to the new pages", () => {
    go("transmission");
    expect([nav.view, nav.familyTab, nav.transmissionTab]).toEqual(["famille", "transmission", "donations"]);
    go("famille", "assurances");
    expect([nav.view, nav.familyTab, nav.transmissionTab]).toEqual(["famille", "transmission", "assurances"]);
    // the succession tab became the overview (v0.97)
    go("famille", "succession");
    expect([nav.view, nav.familyTab, nav.transmissionTab]).toEqual(["famille", "transmission", "ensemble"]);
    go("budget", "salaire");
    expect([nav.view, nav.incomeTab]).toEqual(["revenus", "salaire"]);
    go("budget", "passifs");
    expect([nav.view, nav.incomeTab]).toEqual(["revenus", "patrimoine"]);
    go("objectifs", "plafonds");
    expect([nav.view, nav.wealthTab, nav.anchor]).toEqual(["patrimoine", "comptes", "plafonds"]);
    nav.anchor = null;
    go("reglages", "hypotheses");
    expect([nav.view, nav.goalsTab, nav.anchor]).toEqual(["objectifs", "plan", "hypotheses"]);
    nav.anchor = null;
    go("reglages", "personnes");
    expect([nav.view, nav.familyTab]).toEqual(["famille", "foyer"]);
    openPerson(3);
    expect(nav.editPersonFor).toBe(3);
  });
});

describe("app map", () => {
  it("each sub-page has a title, a question and a breadcrumb", () => {
    for (const s of SECTIONS) {
      for (const p of s.subs) {
        const i = pageInfo(s.view, p.tab);
        expect(i.title).toBe(p.label);
        expect(i.crumbs).toEqual([s.label]);
        expect(i.question.length).toBeGreaterThan(10);
      }
    }
    expect(pageInfo("accueil", null).crumbs).toEqual([]);
  });

  it("hides pages irrelevant to the household, never the essential ones", () => {
    const wealthSection = SECTIONS.find((s) => s.view === "patrimoine")!;
    expect(visibleSubs(wealthSection, NONE, false).map((p) => p.tab)).toEqual(["vue", "comptes"]);
    expect(visibleSubs(wealthSection, { ...NONE, crypto: true }, false).map((p) => p.tab)).toEqual(["vue", "comptes", "crypto"]);
    expect(visibleSubs(wealthSection, NONE, true)).toHaveLength(4);
    // Crypto, real estate, joint account, estate transfer.
    expect(hiddenCount(NONE, false)).toBe(4);
    const familySection = SECTIONS.find((s) => s.view === "famille")!;
    expect(visibleSubs(familySection, { ...NONE, contrat: true }, false).map((p) => p.tab)).toContain("transmission");
    expect(hiddenCount(ALL, false)).toBe(0);
  });

  it("\"Ce qui te concerne\" hides Salaire and Factures when they are not used", () => {
    const incomeSection = SECTIONS.find((s) => s.view === "revenus")!;
    // Question never asked (fields absent): everything is shown.
    expect(visibleSubs(incomeSection, NONE, false).map((p) => p.tab)).toEqual(["impot", "salaire", "factures", "patrimoine"]);
    const retired = { ...NONE, salarie: false, independant: false };
    expect(visibleSubs(incomeSection, retired, false).map((p) => p.tab)).toEqual(["impot", "patrimoine"]);
    expect(visibleSubs(incomeSection, { ...retired, independant: true }, false).map((p) => p.tab)).toEqual(["impot", "factures", "patrimoine"]);
    // The displayed page stays in the menu (reached via Ctrl+K).
    expect(visibleSubs(incomeSection, retired, false, "salaire").map((p) => p.tab)).toContain("salaire");
  });
});

describe("left menu", () => {
  it("shows all useful sub-pages, clickable, and offers to show the others", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const c = mount(Sidebar, { target, props: { household: NONE, onSearch: () => {}, onSync: () => {}, onLock: () => {} } });
    flushSync();
    const subs = [...target.querySelectorAll<HTMLButtonElement>("button.sub")].map((b) => b.textContent?.trim());
    expect(subs).toContain("Mon impôt");
    expect(subs).toContain("Factures");
    expect(subs).toContain("Mon foyer");
    expect(subs).not.toContain("Mes cryptos");
    expect(subs).not.toContain("Compte commun");
    [...target.querySelectorAll<HTMLButtonElement>("button.sub")].find((b) => b.textContent?.trim() === "Projections")!.click();
    flushSync();
    expect([nav.view, nav.goalsTab]).toEqual(["objectifs", "projections"]);
    expect(target.querySelector("button.sub.active")?.textContent?.trim()).toBe("Projections");
    const more = target.querySelector<HTMLButtonElement>("button.more")!;
    expect(more.textContent).toContain("4 pages masquées");
    more.click();
    flushSync();
    expect([...target.querySelectorAll("button.sub")].map((b) => b.textContent?.trim())).toContain("Mes cryptos");
    unmount(c);
    target.remove();
  });
});

describe("\"+\" button", () => {
  it("filters events and opens the right place", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const actions: string[] = [];
    let closed = 0;
    const c = mount(AddMenu, { target, props: { onClose: () => closed++, onAction: (a: string) => actions.push(a) } });
    flushSync();
    expect(target.querySelectorAll("button.event").length).toBeGreaterThanOrEqual(8);
    const input = target.querySelector<HTMLInputElement>("input[type=search]")!;
    input.value = "naissance";
    input.dispatchEvent(new Event("input"));
    flushSync();
    const shown = [...target.querySelectorAll<HTMLButtonElement>("button.event")];
    expect(shown.map((b) => b.querySelector("strong")?.textContent)).toEqual(["Ma famille change"]);
    shown[0].click();
    expect(closed).toBe(1);
    expect([nav.view, nav.familyTab]).toEqual(["famille", "foyer"]);

    input.value = "pea";
    input.dispatchEvent(new Event("input"));
    flushSync();
    [...target.querySelectorAll<HTMLButtonElement>("button.event")].find((b) => b.textContent?.includes("ouvert un compte"))!.click();
    expect(actions).toEqual(["add-account"]);
    expect([nav.view, nav.wealthTab]).toEqual(["patrimoine", "comptes"]);
    unmount(c);
    target.remove();
  });
});

describe("savings projects", () => {
  it("\"Je prépare un projet\" opens the editor in Objectifs › Mon plan d'épargne", () => {
    const target = document.createElement("div");
    let closed = 0;
    const c = mount(AddMenu, { target, props: { onClose: () => closed++, onAction: () => {} } });
    flushSync();
    const input = target.querySelector<HTMLInputElement>("input[type=search]")!;
    input.value = "voyage";
    input.dispatchEvent(new Event("input"));
    flushSync();
    const shown = [...target.querySelectorAll<HTMLButtonElement>("button.event")];
    expect(shown.map((b) => b.querySelector("strong")?.textContent)).toEqual(["Je prépare un projet"]);
    shown[0].click();
    expect(closed).toBe(1);
    expect([nav.view, nav.goalsTab, nav.intent]).toEqual(["objectifs", "plan", "new_project"]);
    nav.intent = null;
    unmount(c);
  });

  it("the palette finds the projects page", () => {
    const plan = SECTIONS.find((s) => s.view === "objectifs")!.subs.find((s) => s.tab === "plan")!;
    expect(plan.keywords).toContain("voyage");
  });
});
