// Règles d'interface vérifiées sur tout le code : elles évitent de réintroduire
// des défauts déjà corrigés (audits v5 et v6).
import { describe, expect, it } from "vitest";

const SOURCES = import.meta.glob("../lib/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const files = Object.keys(SOURCES).map((p) => p.split("/").pop()!);
const read = (f: string) => SOURCES[`../lib/${f}`];

describe("conventions de l'interface", () => {
  it("toute fenêtre de saisie se ferme par l'action backdrop (pas de clic sur le fond qui jette la saisie)", () => {
    // La palette et le menu « + » ne contiennent pas de saisie à perdre.
    const allowed = new Set(["CommandPalette.svelte", "AddMenu.svelte"]);
    const bad = files.filter((f) => !allowed.has(f) && /e\.target === e\.currentTarget/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("onglets et choix de valeur passent par Tabs et Seg (un seul style, rôles et flèches)", () => {
    const own = new Set(["Tabs.svelte", "Seg.svelte"]);
    // Aucune feuille de style locale pour .tab, .tabs, .seg, .periods, .modes, .filters button.
    const local = /^\s*\.(tabs?|seg|periods|modes)\b[^{]*\{|^\s*\.filters button/m;
    const badCss = files.filter((f) => !own.has(f) && local.test(read(f).split("<style")[1] ?? ""));
    expect(badCss).toEqual([]);
    // Aucun role="tab" écrit à la main hors du composant.
    const badRole = files.filter((f) => !own.has(f) && /role="tab"/.test(read(f)));
    expect(badRole).toEqual([]);
  });

  it("aucun champ de date natif : DateField affiche jj/mm/aaaa quelle que soit la langue du système", () => {
    const bad = files.filter((f) => /type="date"/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("aucun champ type=\"number\" : les nombres se tapent à la française (virgule, espaces) et passent par parseAmount ou parseDecimal", () => {
    const bad = files.filter((f) => /type="number"/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("pas de <datalist> : les suggestions passent par Autocomplete (clavier, saisie libre)", () => {
    const bad = files.filter((f) => /<datalist/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("aucun parseFloat dans les écrans : « 3.300,50 » ou « 4,5 % » seraient mal lus", () => {
    const bad = files.filter((f) => f.endsWith(".svelte") && /parseFloat\(/.test(read(f)));
    expect(bad).toEqual([]);
  });
});
