// « Ce qui te concerne » : demandé au premier lancement (et une fois aux coffres
// déjà remplis), modifiable dans Réglages › Préférences. Le menu, le bouton
// « + Ajouter », le plan d'épargne et les projections masquent ce qui ne sert pas.
// Rangé dans le coffre chiffré (commande `usages`), pas dans le navigateur.
import { api, type Account, type AccountKind, type Person } from "./api";

export type Usage = "placements" | "immobilier" | "location" | "crypto" | "salarie" | "independant" | "retraite" | "couple" | "enfants";

export interface UsageInfo {
  id: Usage;
  label: string;
  hint: string;
}

/** Comptes courants, livrets, budget et projets servent à tout le monde : ils ne se cochent pas. */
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

/** `list` vaut null tant que la question n'a jamais été posée : tout est montré. */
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

/** Vrai si l'usage est coché, ou si la question n'a jamais été posée. */
export function uses(u: Usage): boolean {
  return usages.list === null || usages.list.includes(u);
}

const PLACEMENTS: AccountKind[] = ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale"];

/** Ce que les données disent déjà : sert à pré-cocher la question pour un coffre rempli. */
export function detectUsages(accounts: Account[], persons: Person[], incomeKinds: string[] = []): Usage[] {
  const live = accounts.filter((a) => !a.archived);
  const has = (...k: AccountKind[]) => live.some((a) => k.includes(a.kind));
  const out: Usage[] = [];
  if (has(...PLACEMENTS)) out.push("placements");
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
