// Screen sizes (audit audit-ux-ecrans): guards so new code keeps the app
// readable from a 360 px phone to a 2560 px screen.
import { describe, expect, it } from "vitest";
import page from "../routes/+page.svelte?raw";
import sidebar from "../lib/Sidebar.svelte?raw";

const files = import.meta.glob("../lib/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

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
});
