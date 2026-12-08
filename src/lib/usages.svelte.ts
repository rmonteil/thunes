// "Ce qui te concerne" (what applies to you): asked at first launch (and once for
// already-filled vaults), editable in Réglages › Préférences. The menu, the
// "+ Ajouter" button, the savings plan and the projections hide what is not used.
// Stored in the encrypted vault (`usages` command), not in the browser.
import { api, type Account, type AccountKind, type Person } from "./api";

export type Usage = "placements" | "immobilier" | "location" | "crypto" | "salarie" | "independant" | "retraite" | "couple" | "enfants";

export interface UsageInfo {
  id: Usage;
  label: string;
  hint: string;
}

/** Current accounts, savings accounts (livrets), budget and projects are for everyone: they are not checkable. */
export const USAGE_LIST: UsageInfo[] = [
  { id: "placements", label: "Des placements", hint: "PEA, compte-titres, assurance vie, PER, épargne salariale" },
  { id: "immobilier", label: "De l'immobilier", hint: "Ta résidence, une maison de famille, un crédit immobilier" },
  { id: "location", label: "Des biens en location", hint: "Un appartement loué, des parts de SCPI : loyers et rentabilité" },
  { id: "crypto", label: "Des cryptos", hint: "Bitcoin, Ethereum… sur Coinbase, Binance ou un portefeuille" },
  { id: "salarie", label: "Je suis salarié(e)", hint: "Bulletins de paie, intéressement, abondement de l'employeur" },
  { id: "independant", label: "Je suis indépendant(e)", hint: "Micro-entreprise : factures, URSSAF, seuils" },
  { id: "retraite", label: "Je suis retraité(e)", hint: "Ta pension, et ce que ton patrimoine te verse en plus" },
  { id: "couple", label: "Je vis en couple", hint: "Compte commun, part de chacun, situation du couple" },
  { id: "enfants", label: "J'ai des enfants ou petits-enfants", hint: "Leurs livrets, les donations, ce qu'ils recevraient" },
];

/** `list` is null as long as the question has never been asked: everything is shown. */
export const usages = $state<{ list: Usage[] | null; loaded: boolean }>({ list: null, loaded: false });

export async function loadUsages(): Promise<void> {
  try {
    usages.list = ((await api.usages()) ?? null) as Usage[] | null;
  } catch {
    usages.list = null;
  }
  usages.loaded = true;
}

export async function saveUsages(list: Usage[]): Promise<void> {
  usages.list = [...list];
  await api.setUsages(list);
}

/** True if the usage is checked, or if the question has never been asked. */
export function uses(u: Usage): boolean {
  return usages.list === null || usages.list.includes(u);
}

const INVESTMENT_KINDS: AccountKind[] = ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale"];

/** What the data already tells: used to pre-check the question for a filled vault. */
export function detectUsages(accounts: Account[], persons: Person[], incomeKinds: string[] = []): Usage[] {
  const live = accounts.filter((a) => !a.archived);
  const has = (...k: AccountKind[]) => live.some((a) => k.includes(a.kind));
  const out: Usage[] = [];
  if (has(...INVESTMENT_KINDS)) out.push("placements");
  if (has("immobilier", "credit")) out.push("immobilier");
  if (has("scpi") || incomeKinds.includes("loyers")) out.push("location");
  if (has("crypto")) out.push("crypto");
  if (incomeKinds.includes("salaire") || has("epargne_salariale")) out.push("salarie");
  if (incomeKinds.includes("independant")) out.push("independant");
  if (incomeKinds.includes("pension")) out.push("retraite");
  const others = persons.filter((p) => !p.archived);
  if (others.some((p) => p.relation === "conjoint")) out.push("couple");
  if (others.some((p) => p.relation === "enfant" || p.relation === "petit_enfant")) out.push("enfants");
  return out;
}
