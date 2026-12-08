// Navigation partagée : n'importe quel écran (ou la palette Ctrl+K) peut ouvrir
// une page, un onglet, ou les opérations déjà filtrées.

export type View = "accueil" | "patrimoine" | "budget" | "revenus" | "objectifs" | "famille" | "reglages" | "import" | "assistant";
export type PatrimoineTab = "vue" | "comptes" | "immobilier" | "crypto";
export type BudgetTab = "flux" | "bilan" | "operations" | "permanentes" | "commun";
/** Revenus et impôt (v0.45) : l'impôt, le salaire, les factures et ce que rapporte le patrimoine. */
export type RevenusTab = "impot" | "salaire" | "factures" | "patrimoine";
export type ObjectifsTab = "plan" | "projections" | "retraite";
export type FamilleTab = "foyer" | "transmission" | "dossier";
/** Onglets de Famille › Transmission. */
export type TransmissionTab = "succession" | "donations" | "assurances";
export type SettingsTab = "sources" | "categories" | "securite" | "preferences";
/** Sous-page d'un écran (l'onglet de Budget, de Réglages…). */
export type Tab = PatrimoineTab | BudgetTab | RevenusTab | ObjectifsTab | FamilleTab | SettingsTab;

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
  revenusTab: RevenusTab;
  objectifsTab: ObjectifsTab;
  familleTab: FamilleTab;
  /** Onglet de Famille › Transmission. */
  transmissionTab: TransmissionTab;
  settingsTab: SettingsTab;
  /** Ancre à montrer en arrivant (carte « plafonds » de Mes comptes, « rappels » des Préférences…). */
  anchor: string | null;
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
  /** Ouvrir le budget prévu en modification en arrivant sur Budget. */
  budgetEditor: boolean;
  /** Fiche personne à ouvrir dans Famille › Mon foyer. */
  editPersonFor: number | null;
  /** Onglet de la page Crypto. */
  cryptoTab: CryptoTab;
  /** Opération crypto à mettre en avant dans l'historique. */
  cryptoTx: number | null;
  /** Tiroir « À faire » ouvert (Bientôt, À reprendre, À compléter). */
  gapsOpen: boolean;
  /** Rubrique du tiroir « À faire » à amener à l'écran. */
  todoSection: TodoSection | null;
  /** Formulaire à ouvrir en arrivant sur la page (bulletin, avis d'impôt, nouvelle personne). */
  intent: Intent | null;
  /** Travail à reprendre (« À reprendre ») : l'écran concerné rouvre son brouillon. */
  resume: string | null;
  /** Partie du dossier pour mes proches à montrer en arrivant (« documents », « wishes:will »…). */
  dossierPart: string | null;
  /** Fenêtre « Bilan patrimonial en PDF » ouverte. */
  bilanOpen: boolean;
  /** Mois du bilan à montrer en arrivant sur Budget › Bilan du mois (« 2026-11 »). */
  recapMonth: string | null;
}>({
  view: "accueil",
  patrimoineTab: "vue",
  budgetTab: "flux",
  revenusTab: "impot",
  objectifsTab: "plan",
  familleTab: "foyer",
  transmissionTab: "succession",
  settingsTab: "sources",
  anchor: null,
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
  todoSection: null,
  intent: null,
  resume: null,
  dossierPart: null,
  bilanOpen: false,
  recapMonth: null,
});

export type Intent = "payslip" | "payslip_queue" | "payslip_details" | "tax_notice" | "new_person" | "new_project" | "new_provision" | "retirement_import" | "invoice" | "invoice_queue" | "invoices_unpaid" | "new_current_account";

/** Revenus et impôt › Salaire, formulaire d'un nouveau bulletin ouvert. */
export function openPayslipForm() {
  nav.intent = "payslip";
  go("revenus", "salaire");
}

/** Revenus et impôt › Salaire, reprise des bulletins importés à vérifier. */
export function openPayslipQueue() {
  nav.intent = "payslip_queue";
  go("revenus", "salaire");
}

/** Revenus et impôt › Salaire, bulletins importés dont il manque un détail facultatif, un par un. */
export function openPayslipDetails() {
  nav.intent = "payslip_details";
  go("revenus", "salaire");
}

/** Revenus et impôt › Mon impôt, saisie de l'avis d'impôt ouverte. */
export function openTaxNotice() {
  nav.intent = "tax_notice";
  go("revenus", "impot");
}

/** Revenus et impôt › Mon impôt (tranche, avis, plafond PER). */
export function openTax() {
  go("revenus", "impot");
}

/** Revenus et impôt › Factures. Avec une intention : nouvelle facture, reprise
 * des factures importées, ou factures non encaissées. */
export function openFreelance(intent: "invoice" | "invoice_queue" | "invoices_unpaid" | null = null) {
  nav.intent = intent;
  go("revenus", "factures");
}

/** Objectifs › Mon plan d'épargne, saisie d'un nouveau projet (voyage, voiture, apport…) ouverte. */
export function openProjectForm() {
  nav.intent = "new_project";
  go("objectifs", "plan");
}

/** Patrimoine › Mes comptes, saisie d'un compte courant ouverte (fenêtre globale de la page). */
export function openNewCurrentAccount() {
  nav.intent = "new_current_account";
  go("patrimoine", "comptes");
}

/** Objectifs › Mon plan d'épargne, saisie d'une dépense qui revient (taxe foncière, assurance…) ouverte. */
export function openProvisionForm() {
  nav.intent = "new_provision";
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

export type TodoSection = "bientot" | "reprendre" | "completer";

/** Ouvre le tiroir « À faire », éventuellement sur une rubrique. */
export function openTodo(section: TodoSection | null = null) {
  nav.todoSection = section;
  nav.gapsOpen = true;
}

/** Ouvre « À faire » sur les données à compléter (ancien « Ce qu'il manque »). */
export function openGaps() {
  openTodo("completer");
}

export type CryptoTab = "positions" | "historique" | "impots";

/** Ouvre le portefeuille crypto (toutes plateformes) sur un onglet. */
export function openCrypto(tab: CryptoTab = "positions", txId: number | null = null) {
  nav.cryptoTab = tab;
  nav.cryptoTx = txId;
  go("patrimoine", "crypto");
}

/** Objectifs › Mon plan d'épargne, hypothèses de l'indépendance financière dépliées. */
export function openHypotheses() {
  nav.anchor = "hypotheses";
  go("objectifs", "plan");
}

/** Budget › Vue d'ensemble, budget prévu en modification dans « Dépenses par poste ». */
export function openBudgetEditor() {
  go("budget", "flux");
  nav.budgetEditor = true;
}

/** Ouvre la fiche d'une personne, dans Famille › Mon foyer. */
export function openPerson(id: number) {
  nav.editPersonFor = id;
  go("famille", "foyer");
}

/** Ouvre l'éditeur de clause bénéficiaire d'un contrat, dans Famille › Transmission › Assurances vie. */
export function openLifeClause(accountId: number) {
  nav.lifeClauseFor = accountId;
  openTransmission("assurances");
}

/** Famille › Transmission, sur un onglet. */
export function openTransmission(tab: TransmissionTab = "succession") {
  nav.transmissionTab = tab;
  go("famille", "transmission");
}

/** Famille › Dossier pour mes proches, éventuellement sur une partie (« documents », « contacts »…). */
export function openDossier(part: string | null = null) {
  nav.dossierPart = part;
  nav.openAccountId = null;
  go("famille", "dossier");
}

/** Fenêtre d'export du bilan patrimonial en PDF (pour un banquier, un notaire, un conseiller). */
export function openBilan() {
  nav.bilanOpen = true;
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
    case "revenus": return nav.revenusTab;
    case "objectifs": return nav.objectifsTab;
    case "famille": return nav.familleTab;
    case "reglages": return nav.settingsTab;
    default: return null;
  }
}

export function here(): Place {
  return { view: nav.view, tab: tabOf(nav.view) };
}

/** Anciennes adresses (passerelles du moteur, alertes, liens écrits avant la v0.45). */
export function legacy(view: string, tab?: string | null): [View, Tab | undefined] {
  const t = tab ?? undefined;
  if (view === "transmission" || (view === "famille" && (t === "donations" || t === "assurances" || t === "succession"))) {
    nav.transmissionTab = t === "assurances" || t === "succession" ? t : view === "transmission" ? "donations" : (t as TransmissionTab);
    return ["famille", "transmission"];
  }
  if (view === "reglages" && t === "personnes") return ["famille", "foyer"];
  // Les hypothèses de calcul vivent sur le plan d'épargne depuis la v0.56.
  if (view === "reglages" && t === "hypotheses") {
    nav.anchor = "hypotheses";
    return ["objectifs", "plan"];
  }
  if (view === "reglages" && (t === "rappels" || t === "apparence")) {
    nav.anchor = t;
    return ["reglages", "preferences"];
  }
  if (view === "budget" && t === "salaire") return ["revenus", "salaire"];
  if (view === "budget" && (t === "independant" || t === "factures")) return ["revenus", "factures"];
  if (view === "budget" && (t === "passifs" || t === "revenus")) return ["revenus", "patrimoine"];
  if (view === "budget" && t === "impot") return ["revenus", "impot"];
  if (view === "objectifs" && t === "plafonds") {
    nav.anchor = "plafonds";
    return ["patrimoine", "comptes"];
  }
  return [view as View, t as Tab | undefined];
}

function place(view: View, tab?: Tab) {
  nav.view = view;
  if (!tab) return;
  if (view === "patrimoine") nav.patrimoineTab = tab as PatrimoineTab;
  else if (view === "budget") nav.budgetTab = tab as BudgetTab;
  else if (view === "revenus") nav.revenusTab = tab as RevenusTab;
  else if (view === "objectifs") nav.objectifsTab = tab as ObjectifsTab;
  else if (view === "famille") nav.familleTab = tab as FamilleTab;
  else if (view === "reglages") nav.settingsTab = tab as SettingsTab;
}

/** Va sur une page (et une sous-page) ; la page quittée rejoint l'historique. */
export function go(view: View | "transmission", tab?: Tab | "personnes" | "salaire" | "passifs" | "plafonds" | "assurances" | "donations" | "succession" | "hypotheses" | "rappels" | "apparence" | null) {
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

/**
 * Règles de classement : elles vivent dans Budget › Opérations (panneau
 * « Règles de classement »), sans toucher aux filtres en cours.
 */
export function openRules() {
  nav.anchor = "regles";
  go("budget", "operations");
}

/** Ouvre Transmission sur la saisie d'une donation, pour un bien donné. */
export function openGift(accountId: number | null) {
  nav.giftAccountId = accountId ?? 0;
  openTransmission("donations");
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
/** Budget › Bilan du mois, sur un mois donné (par défaut le dernier mois terminé). */
export function openRecap(month: string | null = null) {
  nav.recapMonth = month;
  go("budget", "bilan");
}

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
