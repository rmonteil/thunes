// Generated answers (OpenUI Lang): the prompt stored in the Rust core is the
// one generated from the component library, and answers render with
// Thunes' components (amounts masked in discreet mode, links open pages).
import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
vi.mock("../lib/Chart.svelte", async () => ({ default: (await import("./ChartStub.svelte")).default }));

import AnswerUi from "../lib/assistant-ui/AnswerUi.svelte";
import { PAGES, uiPrompt } from "../lib/assistant-ui/library";
import { setDiscreet } from "../lib/discreet.svelte";

const PROMPT_FILE = "crates/thunes-core/src/assistant/ui_prompt.md";
const STORED = Object.values(
  import.meta.glob("../../crates/thunes-core/src/assistant/ui_prompt.md", { query: "?raw", import: "default", eager: true }),
)[0] as string;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const env = ((globalThis as any).process?.env ?? {}) as Record<string, string | undefined>;

function render(code: string, actions = { ask: vi.fn(), open: vi.fn() }) {
  const target = document.createElement("div");
  document.body.appendChild(target);
  const c = mount(AnswerUi, { target, props: { code, actions } });
  flushSync();
  return { target, actions, done: () => (unmount(c), target.remove()) };
}

describe("assistant generated answers", () => {
  it("the Rust core has the prompt generated from the library", async () => {
    const generated = uiPrompt() + "\n";
    if (env.UPDATE_UI_PROMPT) {
      // @ts-expect-error: Node module, without @types/node in this project
      const fs = await import("node:fs");
      fs.writeFileSync(PROMPT_FILE, generated);
      return;
    }
    expect(STORED.replace(/\r\n/g, "\n"), "run UPDATE_UI_PROMPT=1 pnpm vitest run src/tests/assistant-ui.test.ts").toBe(generated);
  });

  it("knows every page of the site map", () => {
    expect(PAGES["budget/operations"]).toBe("Budget › Opérations");
    expect(PAGES["accueil"]).toBe("Accueil");
  });

  it("renders key figures, a table and buttons", () => {
    const code = [
      'root = Answer([m, t, l, f])',
      'm = Metrics([Metric("Patrimoine net", 123456.7, "eur"), Metric("Taux d\'épargne", 18.5, "pct")])',
      't = Table(["Mois", "Dépenses"], [["Octobre", 1200], ["Novembre", 1350.5]], ["texte", "eur"])',
      'l = PageLink("Voir mes opérations", "budget/operations")',
      'f = FollowUps(["Et le mois d\'avant ?"])',
    ].join("\n");
    const r = render(code);
    const text = r.target.textContent ?? "";
    expect(text).toContain("Patrimoine net");
    expect(text).toMatch(/123\s457\s€/);
    expect(text).toContain("18,5 %");
    expect(text).toMatch(/1\s351\s€/);
    expect(text).toMatch(/Octobre\s*1\s200\s€/);
    const buttons = [...r.target.querySelectorAll("button")];
    buttons.find((b) => b.textContent?.includes("Voir mes opérations"))!.click();
    expect(r.actions.open).toHaveBeenCalledWith("budget/operations");
    buttons.find((b) => b.textContent?.includes("mois d'avant"))!.click();
    expect(r.actions.ask).toHaveBeenCalledWith("Et le mois d'avant ?");
    r.done();
  });

  it("renders every chart (bars, line, ring)", () => {
    const code = [
      "root = Answer([b, l, p])",
      'b = BarChart("Dépenses par mois", ["juil.", "août"], [Series("Dépenses", [2800, 3100])], "eur")',
      'l = LineChart("Patrimoine", ["2025", "2026"], [Series("Net", [300000, 368000])], "eur")',
      'p = PieChart("Répartition", ["Livrets", "PEA"], [40, 60], "pct")',
    ].join("\n");
    const r = render(code);
    const captions = [...r.target.querySelectorAll("figcaption")].map((f) => f.textContent);
    expect(captions).toEqual(["Dépenses par mois", "Patrimoine", "Répartition"]);
    r.done();
  });

  it("masks amounts in discreet mode", async () => {
    await setDiscreet(true);
    const r = render('root = Answer([Metrics([Metric("Patrimoine net", 123456, "eur")])])');
    expect(r.target.textContent).not.toMatch(/123/);
    expect(r.target.textContent).toContain("••••");
    await setDiscreet(false);
    r.done();
  });

  it("ignores unreadable code without breaking the answer", () => {
    const r = render("ceci n'est pas de l'OpenUI");
    expect(r.target.querySelector(".answer-ui.hidden")).not.toBeNull();
    r.done();
  });
});
