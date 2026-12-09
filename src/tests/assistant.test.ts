// AI assistant (optional): nothing shows until it is turned on (set up from
// Préférences); then a top bar button, Ctrl+J and the palette open the chat panel.
import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
vi.mock("../lib/Chart.svelte", async () => ({ default: (await import("./ChartStub.svelte")).default }));

import { go, history, nav } from "../lib/nav.svelte";
import { pageInfo, pagePath } from "../lib/pages";
import { invoke } from "@tauri-apps/api/core";
import { assistant, openAssistant, resetAssistant } from "../lib/assistant-state.svelte";
import Sidebar from "../lib/Sidebar.svelte";
import CommandPalette from "../lib/CommandPalette.svelte";
import AssistantPanel from "../lib/AssistantPanel.svelte";

beforeEach(() => {
  history.stack.length = 0;
  nav.view = "accueil";
  resetAssistant();
});

const CLAUDE = { enabled: true, engine: "claude_code" as const, url: "", model: "" };

function paletteText(q: string): string {
  const target = document.createElement("div");
  const c = mount(CommandPalette, { target, props: { accounts: [], onClose: () => {}, onAction: () => {} } });
  const input = target.querySelector("input")!;
  input.value = q;
  input.dispatchEvent(new Event("input"));
  flushSync();
  const text = target.textContent ?? "";
  unmount(c);
  return text;
}

function sidebarText(): string {
  const target = document.createElement("div");
  const c = mount(Sidebar, { target, props: { household: null, onSearch: () => {}, onSync: () => {}, onLock: () => {} } });
  flushSync();
  const text = target.textContent ?? "";
  unmount(c);
  return text;
}

describe("assistant", () => {
  it("has its own page, with a title and a question", () => {
    go("assistant");
    expect(nav.view).toBe("assistant");
    expect(pageInfo("assistant", null).title).toBe("Assistant IA");
    expect(pagePath("assistant")).toBe("Assistant IA");
  });

  it("shows nothing until it is turned on", () => {
    expect(sidebarText()).not.toContain("demander");
    expect(paletteText("combien j'ai dépensé")).not.toContain("assistant");
    openAssistant("Combien ?");
    expect(assistant.open).toBe(false);
    assistant.settings = { enabled: false, engine: "claude_code", url: "", model: "" };
    expect(paletteText("combien j'ai dépensé")).not.toContain("assistant");
  });

  it("once on, the search also asks the assistant", () => {
    assistant.settings = CLAUDE;
    expect(sidebarText()).toContain("Rechercher ou demander");
    // No page matches: the question comes first.
    const target = document.createElement("div");
    const onClose = vi.fn();
    const c = mount(CommandPalette, { target, props: { accounts: [], onClose, onAction: () => {} } });
    const input = target.querySelector("input")!;
    input.value = "combien j'ai dépensé en restaurants";
    input.dispatchEvent(new Event("input"));
    flushSync();
    const first = target.querySelector("li[role=option] button")!;
    expect(first.textContent).toContain("Demander à l'assistant : « combien j'ai dépensé en restaurants »");
    // Nothing is sent before Entrée.
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === "assistant_ask")).toBe(false);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    expect(onClose).toHaveBeenCalled();
    expect(assistant.open).toBe(true);
    expect(vi.mocked(invoke).mock.calls.some(([cmd, args]) => cmd === "assistant_ask" && (args as { question: string }).question === "combien j'ai dépensé en restaurants")).toBe(true);
    unmount(c);
  });

  it("the panel offers the engine's models, the privacy notice and draws visual answers", () => {
    assistant.settings = CLAUDE;
    assistant.chat.push({
      question: "Mon patrimoine ?",
      answer: { text: "Il vaut 12 345 €.", ui: 'root = Answer([Metrics([Metric("Patrimoine net", 12345, "eur")])])', sources: [], unverified: [], no_data: false, seconds: 3 },
      error: null,
    });
    const target = document.createElement("div");
    const c = mount(AssistantPanel, { target, props: { onClose: () => {} } });
    flushSync();
    const options = [...target.querySelectorAll("option")].map((o) => o.value);
    expect(options).toEqual(["", "sonnet", "opus", "haiku"]);
    expect(target.textContent).toContain("partent chez Anthropic");
    expect(target.querySelector(".metric")?.textContent).toContain("Patrimoine net");
    unmount(c);
  });

  it("forgets the conversation on lock", () => {
    assistant.chat.push({ question: "Combien ?", answer: null, error: null });
    resetAssistant();
    expect(assistant.chat.length).toBe(0);
    expect(assistant.settings).toBeNull();
  });
});
