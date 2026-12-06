// Assistant IA local : réglages (lus une fois après le déverrouillage) et
// conversation en cours. La conversation reste en mémoire seulement : elle
// n'est jamais écrite sur le disque et disparaît au verrouillage.
import { assistantApi, type AssistantAnswer, type AssistantSettings } from "./api";

export interface ChatEntry {
  question: string;
  answer: AssistantAnswer | null;
  error: string | null;
}

export const assistant = $state<{ loaded: boolean; settings: AssistantSettings | null; chat: ChatEntry[] }>({
  loaded: false,
  settings: null,
  chat: [],
});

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

/** Au verrouillage : on oublie tout. */
export function resetAssistant() {
  assistant.loaded = false;
  assistant.settings = null;
  assistant.chat = [];
}

/** Modèles conseillés (bibliothèque Ollama, vérifiée le 06/12/2026). */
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
