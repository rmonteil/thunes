// UI rules checked across the whole codebase: they prevent reintroducing
// defects already fixed (audits v5 and v6).
import { describe, expect, it } from "vitest";

const SOURCES = import.meta.glob("../lib/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const files = Object.keys(SOURCES).map((p) => p.split("/").pop()!);
const read = (f: string) => SOURCES[`../lib/${f}`];

describe("UI conventions", () => {
  it("every input dialog closes via the backdrop action (no click on the background that discards the input)", () => {
    // The palette and the "+" menu contain no input that could be lost.
    const allowed = new Set(["CommandPalette.svelte", "AddMenu.svelte"]);
    const bad = files.filter((f) => !allowed.has(f) && /e\.target === e\.currentTarget/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("tabs and value pickers go through Tabs and Seg (single style, roles and arrow keys)", () => {
    const own = new Set(["Tabs.svelte", "Seg.svelte"]);
    // No local stylesheet for .tab, .tabs, .seg, .periods, .modes, .filters button.
    const local = /^\s*\.(tabs?|seg|periods|modes)\b[^{]*\{|^\s*\.filters button/m;
    const badCss = files.filter((f) => !own.has(f) && local.test(read(f).split("<style")[1] ?? ""));
    expect(badCss).toEqual([]);
    // No hand-written role="tab" outside the component.
    const badRole = files.filter((f) => !own.has(f) && /role="tab"/.test(read(f)));
    expect(badRole).toEqual([]);
  });

  it("a draft's title shows no amount: it is read in « À faire » and in toasts, also in discreet mode", () => {
    const bad = files.filter((f) => /title: \(\) =>[^\n]*€/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("no native date input: DateField shows dd/mm/yyyy whatever the system language", () => {
    const bad = files.filter((f) => /type="date"/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("no type=\"number\" input: numbers are typed the French way (comma, spaces) and go through parseAmount or parseDecimal", () => {
    const bad = files.filter((f) => /type="number"/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("no <datalist>: suggestions go through Autocomplete (keyboard, free input)", () => {
    const bad = files.filter((f) => /<datalist/.test(read(f)));
    expect(bad).toEqual([]);
  });

  it("no parseFloat in screens: \"3.300,50\" or \"4,5 %\" would be misread", () => {
    const bad = files.filter((f) => f.endsWith(".svelte") && /parseFloat\(/.test(read(f)));
    expect(bad).toEqual([]);
  });
});
