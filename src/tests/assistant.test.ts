// AI assistant (optional): nothing shows until it is turned on (set up from
// Préférences); then a top bar button, Ctrl+J and the palette open the chat panel.
import { flushSync, mount, unmount } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
vi.mock("../lib/Chart.svelte", async () => ({ default: (await import("./ChartStub.svelte")).default }));

import { go, history, nav } from "../lib/nav.svelte";
import { pageInfo, pagePath } from "../lib/pages";
import { invoke } from "@tauri-apps/api/core";
import { assistant, askAssistant, deleteConversation, newConversation, openAssistant, openConversation, resetAssistant } from "../lib/assistant-state.svelte";
import AssistantHistory from "../lib/AssistantHistory.svelte";
const RAW = import.meta.glob(["../routes/+page.svelte", "../lib/AssistantPanel.svelte"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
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
    expect(sidebarText()).toContain("Chercher, demander");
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

  it("slides over the page instead of shifting it", () => {
    const page = RAW["../routes/+page.svelte"];
    expect(page).not.toContain("with-assistant");
    const panel = RAW["../lib/AssistantPanel.svelte"];
    expect(panel).toMatch(/\.assistant-panel \{\s*position: fixed;/);
    // Closed by a click beside it, at every width, like the sheets.
    expect(panel).toContain("use:sidePanel={onClose}");
    // The question being typed never holds the panel open.
    expect(panel).toContain("data-keep-draft");
  });
});

describe("assistant history", () => {
  const ANSWER = { text: "Ton taux d'épargne est de 18 %.", ui: null, sources: [], unverified: [], no_data: false, seconds: 2 };
  const saved = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "assistant_save_conversation").map(([, a]) => (a as { conversation: { id: string; turns: unknown[] } }).conversation);

  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === "assistant_ask") return ANSWER;
      if (cmd === "assistant_conversations")
        return [{ id: "old", title: "Mes restaurants", created_at: "2026-12-01T10:00:00Z", updated_at: "2026-12-01T10:00:00Z", questions: 2, snippet: "" }];
      if (cmd === "assistant_conversation")
        return { id: "old", title: "", created_at: "", updated_at: "", turns: [{ question: "Combien en restaurants ?", answer: ANSWER, error: null, stopped: false, asked_at: "2026-11-02T10:00:00Z" }, { question: "Et en décembre ?", answer: null, error: null, stopped: false }] };
      return null;
    });
    assistant.settings = CLAUDE;
  });

  it("keeps each question in the vault, in the same conversation", async () => {
    await askAssistant("Quel est mon taux d'épargne ?");
    const id = assistant.conversationId;
    expect(id).toBeTruthy();
    await askAssistant("Et l'an dernier ?");
    const all = saved();
    expect(all.length).toBeGreaterThanOrEqual(2);
    expect(new Set(all.map((c) => c.id))).toEqual(new Set([id]));
    expect(all.at(-1)!.turns).toHaveLength(2);
    // Each question keeps its date (the figures date from then).
    expect((all.at(-1)!.turns[0] as { asked_at: string }).asked_at).toMatch(/^\d{4}-\d{2}-\d{2}T/);
    // A new conversation gets its own id; the previous one stays saved.
    newConversation();
    expect(assistant.chat).toHaveLength(0);
    await askAssistant("Mon patrimoine ?");
    expect(assistant.conversationId).not.toBe(id);
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === "assistant_delete_conversation")).toBe(false);
  });

  it("reopens a conversation; a question left without answer reads as stopped", async () => {
    await openConversation("old");
    expect(assistant.open).toBe(true);
    expect(assistant.conversationId).toBe("old");
    expect(assistant.chat).toHaveLength(2);
    expect(assistant.chat[1].stopped).toBe(true);
    // Old answers are dated: their figures may have changed since.
    const target = document.createElement("div");
    const c = mount(AssistantPanel, { target, props: { onClose: () => {} } });
    flushSync();
    expect(target.textContent).toContain("Repose la question pour les avoir à jour");
    unmount(c);
    // Reopening asks nothing of the AI.
    expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === "assistant_ask")).toBe(false);
    await deleteConversation("old");
    expect(assistant.conversationId).toBeNull();
    expect(assistant.chat).toHaveLength(0);
  });

  it("lists, searches and is found from the palette", async () => {
    const target = document.createElement("div");
    const c = mount(AssistantHistory, { target, props: {} });
    await new Promise((r) => setTimeout(r, 0));
    flushSync();
    expect(target.textContent).toContain("Mes restaurants");
    expect(target.textContent).toContain("2 questions");
    expect(target.textContent).toContain("chiffrées dans ton coffre");
    const input = target.querySelector("input[type=search]") as HTMLInputElement;
    input.value = "restau";
    input.dispatchEvent(new Event("input"));
    flushSync();
    await new Promise((r) => setTimeout(r, 200));
    expect(vi.mocked(invoke).mock.calls.some(([cmd, a]) => cmd === "assistant_conversations" && (a as { query: string }).query === "restau")).toBe(true);
    unmount(c);
    expect(paletteText("restaurants")).toContain("Mes restaurants");
  });

  it("history is hidden while the assistant is off", () => {
    assistant.conversations = [{ id: "x", title: "Secret", created_at: "", updated_at: "", questions: 1, snippet: "" }];
    assistant.settings = { ...CLAUDE, enabled: false };
    expect(paletteText("secret")).not.toContain("Secret");
  });
});
