// Navigation partagée : n'importe quel écran (ou la palette Ctrl+K) peut ouvrir
// une page, un onglet, ou les opérations déjà filtrées.

export type View = "patrimoine" | "budget" | "objectifs" | "transmission" | "reglages";
export type BudgetTab = "flux" | "salaire" | "operations" | "commun";
export type SettingsTab = "sources" | "personnes" | "categories" | "hypotheses" | "securite" | "apparence";

/** Filtre posé sur la liste des opérations en y arrivant depuis un autre écran. */
export interface OpsPreset {
  category?: string;
  from?: string | null;
  to?: string | null;
  text?: string;
  accountIds?: number[];
  uncategorized?: boolean;
}

export const nav = $state<{
  view: View;
  budgetTab: BudgetTab;
  settingsTab: SettingsTab;
  /** Change à chaque nouvelle demande, pour que la liste s'y réinitialise. */
  opsPreset: OpsPreset | null;
  opsPresetKey: number;
  /** Panneau d'import ouvert. */
  importOpen: boolean;
  /** Fichiers déposés hors d'une zone, à analyser dans l'import. */
  dropFiles: File[] | null;
  /** Compte à ouvrir dans le panneau latéral. */
  openAccountId: number | null;
  /** Champ à mettre en avant dans la fiche ouverte (« invested », « fee », « opened », « value »). */
  focusField: string | null;
  /** Donation à saisir dans Transmission, pour ce bien (0 = sans bien). */
  giftAccountId: number | null;
  /** Clause bénéficiaire à ouvrir dans Transmission. */
  lifeClauseFor: number | null;
  /** Ouvrir le panneau « Mon budget » en arrivant sur Budget. */
  budgetEditor: boolean;
  /** Fiche personne à ouvrir dans Réglages › Personnes. */
  editPersonFor: number | null;
  /** Panneau « Mes cryptos » ouvert, et son onglet. */
  cryptoOpen: boolean;
  cryptoTab: CryptoTab;
  /** Opération crypto à mettre en avant dans l'historique. */
  cryptoTx: number | null;
  /** Panneau « Ce qu'il manque » ouvert. */
  gapsOpen: boolean;
}>({
  view: "patrimoine",
  budgetTab: "flux",
  settingsTab: "sources",
  opsPreset: null,
  opsPresetKey: 0,
  importOpen: false,
  dropFiles: null,
  openAccountId: null,
  focusField: null,
  giftAccountId: null,
  lifeClauseFor: null,
  budgetEditor: false,
  editPersonFor: null,
  cryptoOpen: false,
  cryptoTab: "positions",
  cryptoTx: null,
  gapsOpen: false,
});

/** Ouvre le panneau « Ce qu'il manque » (toutes les données à compléter). */
export function openGaps() {
  nav.gapsOpen = true;
}

export type CryptoTab = "positions" | "historique" | "impots";

/** Ouvre le portefeuille crypto (toutes plateformes) sur un onglet. */
export function openCrypto(tab: CryptoTab = "positions", txId: number | null = null) {
  nav.cryptoTab = tab;
  nav.cryptoTx = txId;
  nav.cryptoOpen = true;
}

/** Budget › Flux, panneau « Mon budget » ouvert. */
export function openBudgetEditor() {
  go("budget", "flux");
  nav.budgetEditor = true;
}

/** Ouvre la fiche d'une personne, dans Réglages › Personnes. */
export function openPerson(id: number) {
  nav.editPersonFor = id;
  nav.view = "reglages";
  nav.settingsTab = "personnes";
}

/** Ouvre l'éditeur de clause bénéficiaire d'un contrat, dans Transmission. */
export function openLifeClause(accountId: number) {
  nav.lifeClauseFor = accountId;
  nav.view = "transmission";
}

/** Ouvre la fiche d'un compte, éventuellement avec le curseur dans un champ. */
export function openAccount(id: number, field: string | null = null) {
  nav.focusField = field;
  nav.openAccountId = id;
}

export function go(view: View, tab?: BudgetTab | SettingsTab) {
  nav.view = view;
  if (view === "budget" && tab) nav.budgetTab = tab as BudgetTab;
  if (view === "reglages" && tab) nav.settingsTab = tab as SettingsTab;
}

/** Ouvre la liste des opérations avec un filtre. */
export function openOperations(preset: OpsPreset = {}) {
  nav.opsPreset = preset;
  nav.opsPresetKey++;
  nav.view = "budget";
  nav.budgetTab = "operations";
}

/** Ouvre Transmission sur la saisie d'une donation, pour un bien donné. */
export function openGift(accountId: number | null) {
  nav.giftAccountId = accountId ?? 0;
  nav.view = "transmission";
}

export function openImport() {
  nav.importOpen = true;
}

/** Ouvre l'import avec des fichiers déposés hors d'une zone. */
export function importFiles(files: File[]) {
  nav.importOpen = true;
  if (files.length) nav.dropFiles = files;
}

export const pad = (n: number) => String(n).padStart(2, "0");
export const isoDate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
/** Premier et dernier jour d'un mois « 2026-11 ». */
export function monthRange(m: string): { from: string; to: string } {
  const [y, mo] = m.split("-").map(Number);
  return { from: `${m}-01`, to: isoDate(new Date(y, mo, 0)) };
}

/** Suit la passerelle d'une alerte : un écran, ou la fiche d'un compte avec le bon champ. */
export async function runInsightAction(a: {
  view: string | null;
  tab: string | null;
  account_id: number | null;
  account_name: string | null;
  field: string | null;
}) {
  if (a.account_id !== null) return openAccount(a.account_id, a.field);
  if (a.account_name) {
    const { api } = await import("./api");
    const acc = (await api.listAccounts()).find((x) => x.name === a.account_name);
    if (acc) return openAccount(acc.id, a.field);
  }
  if (a.view) go(a.view as View, (a.tab ?? undefined) as BudgetTab | SettingsTab | undefined);
}
