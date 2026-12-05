// Navigation v0.28 : historique (Retour), anciennes adresses, menu à deux niveaux
// adapté au foyer, fil d'Ariane et bouton « + » par événement de vie.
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
  nav.patrimoineTab = "vue";
  nav.budgetTab = "flux";
  setShowAll(false);
});

describe("historique de navigation", () => {
  it("Retour ramène aux pages quittées, dans l'ordre", () => {
    go("patrimoine", "comptes");
    go("revenus", "salaire");
    openCrypto("impots");
    expect([nav.view, nav.patrimoineTab, nav.cryptoTab]).toEqual(["patrimoine", "crypto", "impots"]);
    expect(back()).toBe(true);
    expect([nav.view, nav.revenusTab]).toEqual(["revenus", "salaire"]);
    back();
    expect([nav.view, nav.patrimoineTab]).toEqual(["patrimoine", "comptes"]);
    back();
    expect(nav.view).toBe("accueil");
    expect(back()).toBe(false);
  });

  it("rester sur la même page n'ajoute rien à l'historique", () => {
    go("budget", "operations");
    openOperations({ uncategorized: true });
    expect(history.stack).toHaveLength(1);
  });

  it("l'import est une page : Retour revient où l'on était", () => {
    go("objectifs", "projections");
    openImport();
    expect(nav.view).toBe("import");
    back();
    expect([nav.view, nav.objectifsTab]).toEqual(["objectifs", "projections"]);
  });

  it("les anciennes adresses mènent aux nouvelles pages", () => {
    go("transmission");
    expect([nav.view, nav.familleTab, nav.transmissionTab]).toEqual(["famille", "transmission", "donations"]);
    go("famille", "assurances");
    expect([nav.view, nav.familleTab, nav.transmissionTab]).toEqual(["famille", "transmission", "assurances"]);
    go("budget", "salaire");
    expect([nav.view, nav.revenusTab]).toEqual(["revenus", "salaire"]);
    go("budget", "passifs");
    expect([nav.view, nav.revenusTab]).toEqual(["revenus", "patrimoine"]);
    go("objectifs", "plafonds");
    expect([nav.view, nav.patrimoineTab, nav.anchor]).toEqual(["patrimoine", "comptes", "plafonds"]);
    nav.anchor = null;
    go("reglages", "hypotheses");
    expect([nav.view, nav.objectifsTab, nav.anchor]).toEqual(["objectifs", "plan", "hypotheses"]);
    nav.anchor = null;
    go("reglages", "personnes");
    expect([nav.view, nav.familleTab]).toEqual(["famille", "foyer"]);
    openPerson(3);
    expect(nav.editPersonFor).toBe(3);
  });
});

describe("plan de l'application", () => {
  it("chaque sous-page a un titre, une question et un fil d'Ariane", () => {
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

  it("masque les pages sans objet pour le foyer, jamais les essentielles", () => {
    const patrimoine = SECTIONS.find((s) => s.view === "patrimoine")!;
    expect(visibleSubs(patrimoine, NONE, false).map((p) => p.tab)).toEqual(["vue", "comptes"]);
    expect(visibleSubs(patrimoine, { ...NONE, crypto: true }, false).map((p) => p.tab)).toEqual(["vue", "comptes", "crypto"]);
    expect(visibleSubs(patrimoine, NONE, true)).toHaveLength(4);
    // Crypto, immobilier, compte commun, transmission.
    expect(hiddenCount(NONE, false)).toBe(4);
    const famille = SECTIONS.find((s) => s.view === "famille")!;
    expect(visibleSubs(famille, { ...NONE, contrat: true }, false).map((p) => p.tab)).toContain("transmission");
    expect(hiddenCount(ALL, false)).toBe(0);
  });

  it("« Ce qui te concerne » masque Salaire et Factures quand ils ne servent pas", () => {
    const revenus = SECTIONS.find((s) => s.view === "revenus")!;
    // Question jamais posée (champs absents) : tout est montré.
    expect(visibleSubs(revenus, NONE, false).map((p) => p.tab)).toEqual(["impot", "salaire", "factures", "patrimoine"]);
    const retired = { ...NONE, salarie: false, independant: false };
    expect(visibleSubs(revenus, retired, false).map((p) => p.tab)).toEqual(["impot", "patrimoine"]);
    expect(visibleSubs(revenus, { ...retired, independant: true }, false).map((p) => p.tab)).toEqual(["impot", "factures", "patrimoine"]);
    // La page affichée reste dans le menu (arrivée par Ctrl+K).
    expect(visibleSubs(revenus, retired, false, "salaire").map((p) => p.tab)).toContain("salaire");
  });
});

describe("menu de gauche", () => {
  it("montre toutes les sous-pages utiles, cliquables, et propose d'afficher les autres", () => {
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
    expect([nav.view, nav.objectifsTab]).toEqual(["objectifs", "projections"]);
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

describe("bouton « + »", () => {
  it("filtre les événements et ouvre le bon endroit", () => {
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
    expect([nav.view, nav.familleTab]).toEqual(["famille", "foyer"]);

    input.value = "pea";
    input.dispatchEvent(new Event("input"));
    flushSync();
    [...target.querySelectorAll<HTMLButtonElement>("button.event")].find((b) => b.textContent?.includes("ouvert un compte"))!.click();
    expect(actions).toEqual(["add-account"]);
    expect([nav.view, nav.patrimoineTab]).toEqual(["patrimoine", "comptes"]);
    unmount(c);
    target.remove();
  });
});

describe("projets d'épargne", () => {
  it("« Je prépare un projet » ouvre la saisie dans Objectifs › Mon plan d'épargne", () => {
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
    expect([nav.view, nav.objectifsTab, nav.intent]).toEqual(["objectifs", "plan", "new_project"]);
    nav.intent = null;
    unmount(c);
  });

  it("la palette trouve la page des projets", () => {
    const plan = SECTIONS.find((s) => s.view === "objectifs")!.subs.find((s) => s.tab === "plan")!;
    expect(plan.keywords).toContain("voyage");
  });
});
