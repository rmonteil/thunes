// Navigation partagée : n'importe quel écran (ou la palette Ctrl+K) peut ouvrir
// une page, un onglet, ou les opérations déjà filtrées.

export type View = "patrimoine" | "budget" | "objectifs" | "transmission" | "reglages";
export type BudgetTab = "flux" | "operations" | "commun";
export type SettingsTab = "sources" | "personnes" | "categories" | "hypotheses" | "apparence";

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
  /** Compte à ouvrir dans le panneau latéral. */
  openAccountId: number | null;
  /** Donation à saisir dans Transmission, pour ce bien (0 = sans bien). */
  giftAccountId: number | null;
  /** Clause bénéficiaire à ouvrir dans Transmission. */
  lifeClauseFor: number | null;
}>({
  view: "patrimoine",
  budgetTab: "flux",
  settingsTab: "sources",
  opsPreset: null,
  opsPresetKey: 0,
  importOpen: false,
  openAccountId: null,
  giftAccountId: null,
  lifeClauseFor: null,
});

/** Ouvre l'éditeur de clause bénéficiaire d'un contrat, dans Transmission. */
export function openLifeClause(accountId: number) {
  nav.lifeClauseFor = accountId;
  nav.view = "transmission";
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

export const pad = (n: number) => String(n).padStart(2, "0");
export const isoDate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
/** Premier et dernier jour d'un mois « 2026-11 ». */
export function monthRange(m: string): { from: string; to: string } {
  const [y, mo] = m.split("-").map(Number);
  return { from: `${m}-01`, to: isoDate(new Date(y, mo, 0)) };
}
