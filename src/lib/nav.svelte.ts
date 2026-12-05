// Navigation partagée : n'importe quel écran (ou la palette Ctrl+K) peut ouvrir
// une page, un onglet, ou les opérations déjà filtrées.

export type View = "accueil" | "patrimoine" | "budget" | "objectifs" | "famille" | "reglages" | "import";
export type PatrimoineTab = "vue" | "comptes" | "immobilier" | "crypto";
export type BudgetTab = "flux" | "salaire" | "passifs" | "operations" | "commun";
export type ObjectifsTab = "plan" | "projections" | "retraite" | "plafonds";
export type FamilleTab = "foyer" | "assurances" | "donations" | "succession" | "dossier";
export type SettingsTab = "sources" | "categories" | "hypotheses" | "securite" | "rappels" | "apparence";
/** Sous-page d'un écran (l'onglet de Budget, de Réglages…). */
export type Tab = PatrimoineTab | BudgetTab | ObjectifsTab | FamilleTab | SettingsTab;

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
  patrimoineTab: PatrimoineTab;
  budgetTab: BudgetTab;
  objectifsTab: ObjectifsTab;
  familleTab: FamilleTab;
  settingsTab: SettingsTab;
  /** Change à chaque nouvelle demande, pour que la liste s'y réinitialise. */
  opsPreset: OpsPreset | null;
  opsPresetKey: number;
  /** Fichiers déposés hors d'une zone, à analyser dans l'import. */
  dropFiles: File[] | null;
  /** Compte à ouvrir dans le panneau latéral. */
  openAccountId: number | null;
  /** Champ à mettre en avant dans la fiche ouverte (« invested », « fee », « opened », « value »). */
  focusField: string | null;
  /** Donation à saisir dans Famille › Donations, pour ce bien (0 = sans bien). */
  giftAccountId: number | null;
  /** Clause bénéficiaire à ouvrir dans Famille › Assurances vie. */
  lifeClauseFor: number | null;
  /** Ouvrir le panneau « Mon budget » en arrivant sur Budget. */
  budgetEditor: boolean;
  /** Fiche personne à ouvrir dans Famille › Mon foyer. */
  editPersonFor: number | null;
  /** Onglet de la page Crypto. */
  cryptoTab: CryptoTab;
  /** Opération crypto à mettre en avant dans l'historique. */
  cryptoTx: number | null;
  /** Panneau « Ce qu'il manque » ouvert. */
  gapsOpen: boolean;
  /** Formulaire à ouvrir en arrivant sur la page (bulletin, avis d'impôt, nouvelle personne). */
  intent: Intent | null;
  /** Budget › Revenus : salaire ou indépendant (null = au choix de la page). */
  incomeTab: "salaire" | "independant" | null;
  /** Travail à reprendre (« À reprendre ») : l'écran concerné rouvre son brouillon. */
  resume: string | null;
  /** Partie du dossier pour mes proches à montrer en arrivant (« documents », « wishes:will »…). */
  dossierPart: string | null;
}>({
  view: "accueil",
  patrimoineTab: "vue",
  budgetTab: "flux",
  objectifsTab: "plan",
  familleTab: "foyer",
  settingsTab: "sources",
  opsPreset: null,
  opsPresetKey: 0,
  dropFiles: null,
  openAccountId: null,
  focusField: null,
  giftAccountId: null,
  lifeClauseFor: null,
  budgetEditor: false,
  editPersonFor: null,
  cryptoTab: "positions",
  cryptoTx: null,
  gapsOpen: false,
  intent: null,
  incomeTab: null,
  resume: null,
  dossierPart: null,
});

export type Intent = "payslip" | "payslip_queue" | "tax_notice" | "new_person" | "new_project" | "retirement_import" | "invoice" | "invoice_queue" | "invoices_unpaid";

/** Budget › Salaire et impôts, formulaire d'un nouveau bulletin ouvert. */
export function openPayslipForm() {
  nav.intent = "payslip";
  nav.incomeTab = "salaire";
  go("budget", "salaire");
}

/** Budget › Salaire et impôts, reprise des bulletins importés à vérifier. */
export function openPayslipQueue() {
  nav.intent = "payslip_queue";
  nav.incomeTab = "salaire";
  go("budget", "salaire");
}

/** Budget › Salaire et impôts, saisie de l'avis d'impôt ouverte. */
export function openTaxNotice() {
  nav.intent = "tax_notice";
  nav.incomeTab = "salaire";
  go("budget", "salaire");
}

/** Budget › Revenus › Indépendant (factures). Avec une intention : nouvelle
 * facture, reprise des factures importées, ou factures non encaissées. */
export function openFreelance(intent: "invoice" | "invoice_queue" | "invoices_unpaid" | null = null) {
  nav.incomeTab = "independant";
  nav.intent = intent;
  go("budget", "salaire");
}

/** Objectifs › Mon plan d'épargne, saisie d'un nouveau projet (voyage, voiture, apport…) ouverte. */
export function openProjectForm() {
  nav.intent = "new_project";
  go("objectifs", "plan");
}

/** Objectifs › Ma retraite ; `import` ouvre aussitôt le choix du relevé de carrière. */
export function openRetirement(what: "import" | null = null) {
  nav.intent = what === "import" ? "retirement_import" : null;
  go("objectifs", "retraite");
}

/** Famille › Mon foyer, fiche d'une nouvelle personne ouverte. */
export function openNewPerson() {
  nav.intent = "new_person";
  go("famille", "foyer");
}

/** Ouvre le panneau « Ce qu'il manque » (toutes les données à compléter). */
export function openGaps() {
  nav.gapsOpen = true;
}

export type CryptoTab = "positions" | "historique" | "impots";

/** Ouvre le portefeuille crypto (toutes plateformes) sur un onglet. */
export function openCrypto(tab: CryptoTab = "positions", txId: number | null = null) {
  nav.cryptoTab = tab;
  nav.cryptoTx = txId;
  go("patrimoine", "crypto");
}

/** Budget › Flux, panneau « Mon budget » ouvert. */
export function openBudgetEditor() {
  go("budget", "flux");
  nav.budgetEditor = true;
}

/** Ouvre la fiche d'une personne, dans Famille › Mon foyer. */
export function openPerson(id: number) {
  nav.editPersonFor = id;
  go("famille", "foyer");
}

/** Ouvre l'éditeur de clause bénéficiaire d'un contrat, dans Famille › Assurances vie. */
export function openLifeClause(accountId: number) {
  nav.lifeClauseFor = accountId;
  go("famille", "assurances");
}

/** Famille › Dossier pour mes proches, éventuellement sur une partie (« documents », « contacts »…). */
export function openDossier(part: string | null = null) {
  nav.dossierPart = part;
  nav.openAccountId = null;
  go("famille", "dossier");
}

/** Ouvre la fiche d'un compte, éventuellement avec le curseur dans un champ. */
export function openAccount(id: number, field: string | null = null) {
  nav.focusField = field;
  nav.openAccountId = id;
}

// ---- Historique de navigation : bouton Retour et Alt+← ----

export interface Place {
  view: View;
  tab: Tab | null;
}

/** Les pages quittées, la plus récente à la fin. */
export const history = $state<{ stack: Place[] }>({ stack: [] });
const HISTORY_MAX = 50;

/** Sous-page affichée pour un écran (null pour l'accueil et l'import). */
export function tabOf(view: View): Tab | null {
  switch (view) {
    case "patrimoine": return nav.patrimoineTab;
    case "budget": return nav.budgetTab;
    case "objectifs": return nav.objectifsTab;
    case "famille": return nav.familleTab;
    case "reglages": return nav.settingsTab;
    default: return null;
  }
}

export function here(): Place {
  return { view: nav.view, tab: tabOf(nav.view) };
}

/** Anciennes adresses (passerelles du moteur, liens écrits avant la v0.29). */
function legacy(view: string, tab?: string | null): [View, Tab | undefined] {
  if (import.meta.env?.DEV && (view === "transmission" || tab === "personnes")) console.warn("adresse héritée", view, tab);
  if (view === "transmission") return ["famille", (tab as Tab) ?? "donations"];
  if (view === "reglages" && tab === "personnes") return ["famille", "foyer"];
  return [view as View, (tab ?? undefined) as Tab | undefined];
}

function place(view: View, tab?: Tab) {
  nav.view = view;
  if (!tab) return;
  if (view === "patrimoine") nav.patrimoineTab = tab as PatrimoineTab;
  else if (view === "budget") nav.budgetTab = tab as BudgetTab;
  else if (view === "objectifs") nav.objectifsTab = tab as ObjectifsTab;
  else if (view === "famille") nav.familleTab = tab as FamilleTab;
  else if (view === "reglages") nav.settingsTab = tab as SettingsTab;
}

/** Va sur une page (et une sous-page) ; la page quittée rejoint l'historique. */
export function go(view: View | "transmission", tab?: Tab | "personnes" | null) {
  const before = here();
  const [v, t] = legacy(view, tab);
  place(v, t);
  const after = here();
  if (after.view !== before.view || after.tab !== before.tab) {
    history.stack.push(before);
    if (history.stack.length > HISTORY_MAX) history.stack.shift();
  }
}

/** Revient à la page précédente. Renvoie false s'il n'y en a pas. */
export function back(): boolean {
  const p = history.stack.pop();
  if (!p) return false;
  place(p.view, p.tab ?? undefined);
  return true;
}

/** Ouvre la liste des opérations avec un filtre. */
export function openOperations(preset: OpsPreset = {}) {
  nav.opsPreset = preset;
  nav.opsPresetKey++;
  go("budget", "operations");
}

/** Ouvre Transmission sur la saisie d'une donation, pour un bien donné. */
export function openGift(accountId: number | null) {
  nav.giftAccountId = accountId ?? 0;
  go("famille", "donations");
}

/** Page d'import des relevés (Ctrl+I) ; Retour ramène où l'on était. */
export function openImport() {
  if (nav.view !== "import") go("import");
}

/** Ouvre l'import avec des fichiers déposés hors d'une zone. */
export function importFiles(files: File[]) {
  openImport();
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
  if (a.view) go(a.view as View, (a.tab ?? undefined) as Tab | undefined);
}
