// AI assistant: settings (read once after unlocking), the chat panel and
// the current conversation. The conversation stays in memory only: it
// is never written to disk and disappears on lock. A question leaves only
// through `askAssistant`, called from a click or a key press of the user.
import { scopeValue } from "./scope.svelte";
import { assistantApi, errorMessage, isCloudEngine, type AssistantAnswer, type AssistantEngine, type AssistantSettings } from "./api";

export interface ChatEntry {
  question: string;
  answer: AssistantAnswer | null;
  error: string | null;
  /** Stopped by the user (« Arrêter »). */
  stopped?: boolean;
}

export const assistant = $state<{
  loaded: boolean;
  settings: AssistantSettings | null;
  chat: ChatEntry[];
  /** Chat panel open on the right. */
  open: boolean;
  /** Question in the field, not sent yet (prefilled by an example or the palette). */
  draft: string;
  busy: boolean;
  /** Seconds since the question left. */
  elapsed: number;
  /** An answer arrived while the panel was closed. */
  unread: boolean;
}>({
  loaded: false,
  settings: null,
  chat: [],
  open: false,
  draft: "",
  busy: false,
  elapsed: 0,
  unread: false,
});

/** The assistant is turned on and ready (engine and model chosen). */
export function assistantReady(): boolean {
  const s = assistant.settings;
  return !!s?.enabled && (isCloudEngine(s.engine) || !!s.model);
}

/** Opens the chat panel; `draft` goes in the field without being sent. */
export function openAssistant(draft?: string) {
  if (!assistantReady()) return;
  assistant.open = true;
  assistant.unread = false;
  if (draft !== undefined) assistant.draft = draft;
}

export function toggleAssistant() {
  if (assistant.open) assistant.open = false;
  else openAssistant();
}

/**
 * Sends a question. Only ever called from a user action: the « Demander »
 * button, Entrée in the field, a click on an example or on a follow-up
 * question, Entrée in the palette (test no_automatic_ai_request).
 */
export async function askAssistant(text: string) {
  const q = text.trim();
  if (!q || assistant.busy || !assistantReady()) return;
  assistant.open = true;
  assistant.draft = "";
  const history = assistant.chat
    .filter((c) => c.answer)
    .flatMap((c) => [
      { role: "user" as const, content: c.question },
      { role: "assistant" as const, content: c.answer!.text },
    ]);
  assistant.chat.push({ question: q, answer: null, error: null });
  const i = assistant.chat.length - 1;
  assistant.busy = true;
  assistant.elapsed = 0;
  const timer = setInterval(() => (assistant.elapsed += 1), 1000);
  try {
    // The person filter on screen: the answer is about the same people as the page.
    const answer = await assistantApi.ask(q, history, scopeValue());
    if (assistant.chat[i]) assistant.chat[i].answer = answer;
    if (!assistant.open) assistant.unread = true;
  } catch (e) {
    const msg = errorMessage(e);
    if (assistant.chat[i]) {
      if (msg.includes(STOPPED)) assistant.chat[i].stopped = true;
      else assistant.chat[i].error = msg;
    }
  } finally {
    clearInterval(timer);
    assistant.busy = false;
  }
}

/** Message of the core when the user stopped the question (assistant.rs, STOPPED). */
const STOPPED = "question arrêtée";

/** « Arrêter » button. */
export async function stopAssistant() {
  try {
    await assistantApi.stop();
  } catch {
    // Already finished.
  }
}

export async function loadAssistant() {
  try {
    assistant.settings = await assistantApi.settings();
  } catch {
    assistant.settings = null;
  }
  assistant.loaded = true;
}

export async function saveAssistant(settings: AssistantSettings) {
  await assistantApi.save(settings);
  assistant.settings = settings;
}

/** On lock: forget everything. */
export function resetAssistant() {
  assistant.loaded = false;
  assistant.settings = null;
  assistant.chat = [];
  assistant.open = false;
  assistant.draft = "";
  assistant.unread = false;
}

/**
 * Models offered for Claude and ChatGPT (official documentation, reviewed on
 * 09/12/2026: code.claude.com/docs/en/model-config, learn.chatgpt.com/docs/models).
 * "" = the account's own default. Claude aliases follow the latest model.
 */
export const CLOUD_MODELS: Partial<Record<AssistantEngine, { id: string; label: string }[]>> = {
  claude_code: [
    { id: "", label: "Par défaut (conseillé)" },
    { id: "sonnet", label: "Sonnet : rapide, pour les questions courantes" },
    { id: "opus", label: "Opus : très poussé (celui par défaut des abonnements), un peu plus lent" },
    { id: "haiku", label: "Haiku : le plus rapide, plus simple" },
  ],
  codex: [
    { id: "", label: "Par défaut (conseillé)" },
    { id: "gpt-6.2-sol", label: "GPT-6.2 Sol : pour les questions courantes" },
    { id: "gpt-6.2-astra", label: "GPT-6.2 Astra : le plus poussé, plus lent" },
    { id: "gpt-6-luna", label: "GPT-6 Luna : le plus économe (formules gratuites)" },
  ],
};

/** Example questions, the first ones suited to the page on screen (static: nothing is asked of the AI). */
const PAGE_EXAMPLES: Record<string, string[]> = {
  accueil: ["Qu'est-ce qui a le plus changé dans mes finances ce mois-ci ?"],
  patrimoine: ["Comment a évolué mon patrimoine sur 12 mois ?", "Quels comptes me coûtent le plus en frais ?"],
  budget: ["Quelles dépenses ont le plus augmenté le mois dernier ?", "Combien je dépense en moyenne par mois en courses ?"],
  revenus: ["Combien je peux encore verser sur mon PER, et qu'est-ce que ça me ferait économiser ?", "Mes revenus du patrimoine couvrent quelle part de mes dépenses ?"],
  objectifs: ["À ce rythme, quand j'atteindrai mes projets ?", "Que deviendrait mon patrimoine dans 10 ans ?"],
  famille: ["Combien recevrait chacun de mes héritiers ?"],
};

export function examplesFor(view: string): string[] {
  const first = PAGE_EXAMPLES[view] ?? [];
  return [...first, ...EXAMPLES.filter((e) => !first.includes(e))].slice(0, 5);
}

/** Recommended models (Ollama library, checked on 06/12/2026). */
export const SUGGESTED_MODELS = [
  {
    name: "qwen3.5:9b",
    size: "6,6 Go",
    license: "Apache 2.0",
    who: "Le meilleur choix avec 16 Go de mémoire ou une carte graphique.",
    url: "https://ollama.com/library/qwen3.5",
  },
  {
    name: "qwen3.5:4b",
    size: "4,0 Go",
    license: "Apache 2.0",
    who: "Pour un ordinateur plus modeste (8 Go de mémoire) : plus rapide, un peu moins fiable.",
    url: "https://ollama.com/library/qwen3.5",
  },
  {
    name: "ministral-3:8b",
    size: "6,0 Go",
    license: "Apache 2.0",
    who: "Alternative française (Mistral AI).",
    url: "https://ollama.com/library/ministral-3",
  },
];

export const EXAMPLES = [
  "Combien vaut mon patrimoine, et comment il a évolué cette année ?",
  "Combien j'ai dépensé en restaurants le mois dernier ?",
  "Quel est mon taux d'épargne ?",
  "Combien je peux encore verser sur mon PER, et qu'est-ce que ça me ferait économiser ?",
  "Mes revenus du patrimoine couvrent quelle part de mes dépenses ?",
  "Qu'est-ce qu'il manque dans Thunes pour avoir des chiffres justes ?",
];
