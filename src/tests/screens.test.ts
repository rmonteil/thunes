// Screen sizes (audit audit-ux-ecrans): guards so new code keeps the app
// readable from a 360 px phone to a 2560 px screen.
import { describe, expect, it } from "vitest";
import page from "../routes/+page.svelte?raw";
import sidebar from "../lib/Sidebar.svelte?raw";
// @ts-expect-error no @types/node in this project (Vitest runs on Node)
import { readFileSync } from "node:fs";
// Vitest empties imported CSS files: read the global style sheet from disk.
const appCss: string = readFileSync("src/app.css", "utf8");
import { cardsPhone } from "../lib/cardsPhone";

const files = import.meta.glob("../lib/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** Rules of a <style> block, with the media query they sit in (null: base rule). */
function rules(css: string): { media: string | null; selector: string; props: Set<string>; at: number }[] {
  const out: { media: string | null; selector: string; props: Set<string>; at: number }[] = [];
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const walk = (text: string, media: string | null, base: number) => {
    let i = 0;
    for (;;) {
      const open = text.indexOf("{", i);
      if (open < 0) return;
      const sel = text.slice(i, open).trim();
      let depth = 1, end = open + 1;
      while (depth && end < text.length) { if (text[end] === "{") depth++; else if (text[end] === "}") depth--; end++; }
      const body = text.slice(open + 1, end - 1);
      if (sel.startsWith("@media")) walk(body, sel, base + open);
      else if (!sel.startsWith("@")) {
        const props = new Set(body.split(";").filter((d) => d.includes(":")).map((d) => d.split(":")[0].trim()));
        for (const one of sel.split(",")) out.push({ media, selector: one.trim(), props, at: base + open });
      }
      i = end;
    }
  };
  walk(clean, null, 0);
  return out;
}

describe("every screen size", () => {
  it("lets wide content scroll inside its block instead of widening the page", () => {
    expect(page).toContain("grid-template-columns: 236px minmax(0, 1fr)");
  });

  it("turns the menu into a drawer on narrow windows", () => {
    expect(page).toContain('class="btn ghost menu-btn"');
    expect(sidebar).toMatch(/@media \(max-width: 1100px\)[\s\S]*\.side\.open/);
  });

  it("never asks a grid column wider than a phone", () => {
    const bad = Object.entries(files).flatMap(([f, src]) =>
      [...src.matchAll(/repeat\(auto-fi(?:t|ll), minmax\((\d+)px/g)].filter((m) => Number(m[1]) > 160).map((m) => `${f}: ${m[0]}`),
    );
    expect(bad, "use minmax(min(NNNpx, 100%), 1fr)").toEqual([]);
  });

  it("keeps side sheets within the screen", () => {
    for (const f of ["../lib/AccountPanel.svelte", "../lib/PropertyPanel.svelte"]) expect(files[f]).toMatch(/width: min\(\d+px, 100vw\)/);
  });

  it("never lets a base rule written after a screen-size rule cancel it", () => {
    // The phone margins of the app were written before the desktop rule of the
    // same selector, which silently won: 32 px lost on each side of a phone.
    const all = { ...files, "../routes/+page.svelte": page };
    const bad: string[] = [];
    for (const [f, src] of Object.entries(all)) {
      const style = src.match(/<style>([\s\S]*?)<\/style>/)?.[1];
      if (!style) continue;
      const list = rules(style);
      for (const r of list.filter((x) => x.media?.includes("max-width"))) {
        for (const b of list.filter((x) => x.media === null && x.selector === r.selector && x.at > r.at)) {
          const both = [...r.props].filter((p) => b.props.has(p));
          if (both.length) bad.push(`${f}: ${r.selector} (${both.join(", ")})`);
        }
      }
    }
    expect(bad, "write the @media rule after the base rule").toEqual([]);
  });

  it("keeps the top bar (menu, À faire, +) on screen while scrolling, under the sheets", () => {
    expect(page).toMatch(/<div class="bar">[\s\S]*menu-btn[\s\S]*top-actions/);
    expect(page).toMatch(/\.bar \{\s*position: sticky; top: 0; z-index: 8;/);
  });

  it("wraps headers and button rows on a phone instead of squeezing the text", () => {
    expect(appCss).toMatch(/@media \(max-width: 640px\)[\s\S]*:is\(\.card-head, \.head, \.toolbar, \.actions/);
    expect(files["../lib/GapItem.svelte"]).toMatch(/@media \(max-width: 640px\)[\s\S]*\.acts \{ grid-column: 2;/);
  });

  it("labels each figure of a wide table shown as cards on a phone", () => {
    const table = document.createElement("table");
    table.innerHTML = "<thead><tr><th>Année</th><th colspan=2>Brut <button>?</button></th></tr></thead><tbody><tr><td>2026</td><td>1</td><td>2</td></tr></tbody>";
    const action = cardsPhone(table);
    expect(table.classList.contains("cards-phone")).toBe(true);
    expect([...table.tBodies[0].rows[0].cells].map((c) => c.dataset.label)).toEqual(["Année", "Brut", "Brut"]);
    action.destroy();
  });
});

describe("windows", () => {
  it("styles the backdrop wherever a window uses one", () => {
    // Styles are scoped per component: a window without its own `.backdrop`
    // rule renders as plain page content (Synchroniser in 0.105.0).
    const bad = Object.entries(files)
      .filter(([, src]) => src.includes('class="backdrop"') && !/\.backdrop\s*\{[^}]*position:\s*fixed/.test(src))
      .map(([f]) => f);
    expect(bad).toEqual([]);
  });

  it("keeps Synchroniser and Réglages visible in the menu: only the pages scroll", () => {
    expect(sidebar).toMatch(/\.sections \{[^}]*overflow-y: auto/);
  });
});
