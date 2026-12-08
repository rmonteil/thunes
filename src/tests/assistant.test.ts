// Assistant IA local (facultatif) : page à part, absente du menu tant qu'il
// n'est pas activé, joignable par la palette et les Préférences.
import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));

import { go, history, nav } from "../lib/nav.svelte";
import { pageInfo, pagePath } from "../lib/pages";
import { assistant, resetAssistant } from "../lib/assistant-state.svelte";
import Sidebar from "../lib/Sidebar.svelte";

beforeEach(() => {
  history.stack.length = 0;
  nav.view = "accueil";
  resetAssistant();
});

function sidebarText(): string {
  const target = document.createElement("div");
  const c = mount(Sidebar, { target, props: { household: null, onSearch: () => {}, onSync: () => {}, onLock: () => {} } });
  flushSync();
  const text = target.textContent ?? "";
  unmount(c);
  return text;
}

describe("assistant", () => {
  it("a sa page, avec un titre et une question", () => {
    go("assistant");
    expect(nav.view).toBe("assistant");
    expect(pageInfo("assistant", null).title).toBe("Assistant");
    expect(pagePath("assistant")).toBe("Assistant");
  });

  it("n'apparaît dans le menu qu'une fois activé", () => {
    expect(sidebarText()).not.toContain("Assistant");
    assistant.settings = { enabled: true, engine: "ollama", url: "http://127.0.0.1:11434", model: "qwen3.5:9b" };
    expect(sidebarText()).toContain("Assistant");
  });

  it("oublie la conversation au verrouillage", () => {
    assistant.chat.push({ question: "Combien ?", answer: null, error: null });
    resetAssistant();
    expect(assistant.chat.length).toBe(0);
    expect(assistant.settings).toBeNull();
  });
});
