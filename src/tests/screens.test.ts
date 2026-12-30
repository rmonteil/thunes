// Screen sizes (audit audit-ux-ecrans): guards so new code keeps the app
// readable from a 360 px phone to a 2560 px screen.
import { describe, expect, it } from "vitest";
import page from "../routes/+page.svelte?raw";
import sidebar from "../lib/Sidebar.svelte?raw";
import bottomNav from "../lib/BottomNav.svelte?raw";
import subNav from "../lib/SubNav.svelte?raw";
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

  it("has three app layouts: full menu, rail of icons, bottom bar", () => {
    // Audit audit-v18-responsive R1: > 1100 px full menu; 641-1100 px a rail
    // always visible; ≤ 640 px a bottom bar whose « Menu » opens the drawer.
    expect(sidebar).toMatch(/@media \(min-width: 641px\) and \(max-width: 1100px\)[\s\S]*\.sub[\s\S]*display: none/);
    expect(sidebar).toMatch(/@media \(max-width: 640px\)[\s\S]*\.side\.open/);
    expect(page).toContain("grid-template-columns: 84px minmax(0, 1fr)");
    expect(page).toMatch(/<BottomNav \{household\} \{menuOpen\}/);
    expect(bottomNav).toMatch(/@media \(max-width: 640px\)[\s\S]*position: fixed; left: 0; right: 0; bottom: 0;/);
    // The content and the toasts stay above the bottom bar.
    expect(page).toMatch(/@media \(max-width: 640px\)[\s\S]*main \{ padding: 0 8px calc\(88px/);
    expect(appCss).toMatch(/\.toast \{ left: 12px; right: 12px; bottom: calc\(72px/);
  });

  it("shows the pages of the section as tabs wherever the full menu is hidden", () => {
    expect(page).toContain("<SubNav {household} />");
    expect(subNav).toMatch(/\.subnav \{ display: none; \}[\s\S]*@media \(max-width: 1100px\)/);
    // It replaces the breadcrumb there, and « Retour » moves to the top bar.
    expect(page).toMatch(/@media \(max-width: 1100px\)[\s\S]*\.crumbs \{ display: none; \}/);
  });

  it("never lets a grid column grow with its content (min-content blowout)", () => {
    // `1fr` alone keeps a minimum of « auto »: one long word or a wide table and
    // the whole page scrolls sideways (Budget › Vue d'ensemble, 0.105). Use minmax(0, 1fr).
    const all = { ...files, "../routes/+page.svelte": page, "app.css": appCss };
    const bad = Object.entries(all).flatMap(([f, src]) =>
      [...src.matchAll(/grid-template-columns:([^;}"]+)/g)]
        .map((m) => {
          let v = m[1];
          for (let prev = ""; prev !== v; ) { prev = v; v = v.replace(/\b(?:min|max|var|calc|clamp)\([^()]*\)/g, "X"); }
          return v.replace(/minmax\([^()]*\)|fit-content\([^()]*\)/g, "").replace(/repeat\([^,()]+,\s*\)/g, "");
        })
        .filter((v) => /(^|[\s,(])\d*\.?\d+fr/.test(v))
        .map((v) => `${f}: ${v.trim()}`),
    );
    expect(bad, "use minmax(0, Nfr)").toEqual([]);
  });

  it("never gives a block a fixed width wider than a phone", () => {
    const bad = Object.entries(files).flatMap(([f, src]) =>
      [...(src.match(/<style>([\s\S]*?)<\/style>/)?.[1] ?? "").matchAll(/(?:^|[\s;{])width:\s*(\d+)px/g)]
        .filter((m) => Number(m[1]) > 360)
        .map((m) => `${f}: ${m[0].trim()}`),
    );
    expect(bad, "use width: min(NNNpx, 100%)").toEqual([]);
  });

  it("never asks a grid column wider than a phone", () => {
    const bad = Object.entries(files).flatMap(([f, src]) =>
      [...src.matchAll(/repeat\(auto-fi(?:t|ll), minmax\((\d+)px/g)].filter((m) => Number(m[1]) > 160).map((m) => `${f}: ${m[0]}`),
    );
    expect(bad, "use minmax(min(NNNpx, 100%), 1fr)").toEqual([]);
  });

  it("keeps side sheets within the screen", () => {
    for (const f of ["../lib/AccountPanel.svelte", "../lib/PropertyPanel.svelte"]) expect(files[f]).toMatch(/width: min\(\d+px, 100%\)/);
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
    expect(page).toMatch(/<div class="bar">[\s\S]*back-btn[\s\S]*top-actions/);
    expect(page).toMatch(/\.bar \{\s*position: sticky; top: 0; z-index: 8;/);
  });

  it("wraps headers and button rows on a phone instead of squeezing the text", () => {
    expect(appCss).toMatch(/@media \(max-width: 640px\)[\s\S]*:is\(\.card-head, \.head, \.toolbar, \.actions/);
    expect(files["../lib/GapItem.svelte"]).toMatch(/@media \(max-width: 640px\)[\s\S]*\.acts \{ grid-column: 2;/);
  });

  it("sizes to the screen with %, not 100vw/100dvh (wrong in the Android WebView)", () => {
    // 0.106.0 on Robin's phone: the unlock card, sized with 100vw, was cut on the
    // right and the page, min-height 100dvh, scrolled. Fixed windows use % of the
    // screen, pages % of the body.
    const all = { ...files, "../routes/+page.svelte": page, "app.css": appCss };
    const bad = Object.entries(all).flatMap(([f, src]) => [...src.matchAll(/[^\n]*\b100(?:vw|dvh)\b[^\n]*/g)].map((m) => `${f}: ${m[0].trim()}`));
    expect(bad).toEqual([]);
  });

  it("touch screens get large enough targets, even for « ? » and text links", () => {
    expect(appCss).toMatch(/@media \(pointer: coarse\)[\s\S]*\.pill \{ min-height: 36px; \}[\s\S]*\.help, \.bridge, \.link/);
  });

  it("offers shared layout primitives instead of one responsive rule per screen", () => {
    for (const c of [".l-grid", ".kpis", ".l-split", ".l-cluster", ".l-row", ".cq"]) expect(appCss).toContain(`${c} {`);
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

describe("page scroll", () => {
  it("never sets overscroll-behavior on the desktop page: WebKitGTK then ignores the wheel", () => {
    const bad = rules(appCss)
      .filter((r) => [...r.props].some((p) => p.startsWith("overscroll-behavior")) && /^(html|body|:root|\*)/.test(r.selector) && !r.selector.startsWith("html.android"))
      .map((r) => r.selector);
    expect(bad).toEqual([]);
    expect(appCss).toMatch(/html\.android, html\.android body \{ overscroll-behavior: none; \}/);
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
