// Shared navigation: any screen (or the Ctrl+K palette) can open
// a page, a tab, or the transactions already filtered.

export type View = "accueil" | "patrimoine" | "budget" | "revenus" | "objectifs" | "famille" | "reglages" | "import" | "assistant";
export type WealthTab = "vue" | "comptes" | "immobilier" | "crypto";
export type BudgetTab = "flux" | "bilan" | "operations" | "permanentes" | "commun";
/** Revenus et impôt (Income and tax, v0.45): tax, salary, invoices and what assets yield. */
export type IncomeTab = "impot" | "salaire" | "factures" | "patrimoine";
export type GoalsTab = "plan" | "projections" | "retraite";
export type FamilyTab = "foyer" | "transmission" | "dossier";
/** Tabs of Famille › Transmission (Family › Estate transfer). */
/** "ensemble": the overview (succession, life insurance and gifts together, since v0.97). */
export type TransmissionTab = "ensemble" | "donations" | "assurances";
export type SettingsTab = "sources" | "categories" | "securite" | "preferences";
/** Sub-page of a screen (the tab of Budget, Réglages…). */
export type Tab = WealthTab | BudgetTab | IncomeTab | GoalsTab | FamilyTab | SettingsTab;

/** Filter applied to the transactions list when arriving from another screen. */
export interface OpsPreset {
  category?: string;
  from?: string | null;
  to?: string | null;
  text?: string;
  accountIds?: number[];
  uncategorized?: boolean;
  /** Only the expenses marked exceptional. */
  exceptional?: boolean;
  /** Only money received. */
  credits?: boolean;
}

export const nav = $state<{
  view: View;
  wealthTab: WealthTab;
  budgetTab: BudgetTab;
  incomeTab: IncomeTab;
  goalsTab: GoalsTab;
  familyTab: FamilyTab;
  /** Tab of Famille › Transmission. */
  transmissionTab: TransmissionTab;
  settingsTab: SettingsTab;
  /** Anchor to show on arrival ("plafonds" card of Mes comptes, "rappels" of Préférences…). */
  anchor: string | null;
  /** Changes on each new request, so the list resets to it. */
  opsPreset: OpsPreset | null;
  opsPresetKey: number;
  /** Files dropped outside a zone, to analyze in the import. */
  dropFiles: File[] | null;
  /** Tax notice dropped or imported elsewhere: read by « Mon impôt ». */
  taxNoticeFile: File | null;
  /** Account to open in the side panel. */
  openAccountId: number | null;
  /** Field to highlight in the open sheet ("invested", "fee", "opened", "value"). */
  focusField: string | null;
  /** Gift to enter in Famille › Donations, for this asset (0 = no asset). */
  giftAccountId: number | null;
  /** Beneficiary clause to open in Famille › Assurances vie (life insurance). */
  lifeClauseFor: number | null;
  /** Open the planned budget in edit mode when arriving on Budget. */
  budgetEditor: boolean;
  /** Person sheet to open in Famille › Mon foyer. */
  editPersonFor: number | null;
  /** Tab of the Crypto page. */
  cryptoTab: CryptoTab;
  /** Crypto transaction to highlight in the history. */
  cryptoTx: number | null;
  /** "À faire" (to-do) drawer open (Bientôt, À reprendre, À compléter). */
  gapsOpen: boolean;
  /** Section of the "À faire" drawer to bring into view. */
  todoSection: TodoSection | null;
  /** Form to open when arriving on the page (payslip, tax notice, new person). */
  intent: Intent | null;
  /** Work to resume ("À reprendre"): the relevant screen reopens its draft. */
  resume: string | null;
  /** Part of the "dossier for my relatives" to show on arrival ("documents", "wishes:will"…). */
  dossierPart: string | null;
  /** "Bilan patrimonial en PDF" (PDF net worth statement) window open. */
  bilanOpen: boolean;
  /** Recap month to show when arriving on Budget › Bilan du mois ("2026-11"). */
  recapMonth: string | null;
}>({
  view: "accueil",
  wealthTab: "vue",
  budgetTab: "flux",
  incomeTab: "impot",
  goalsTab: "plan",
  familyTab: "foyer",
  transmissionTab: "ensemble",
  settingsTab: "sources",
  anchor: null,
  opsPreset: null,
  opsPresetKey: 0,
  dropFiles: null,
  taxNoticeFile: null,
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

/** Revenus et impôt › Salaire, with the new payslip form open. */
export function openPayslipForm() {
  nav.intent = "payslip";
  go("revenus", "salaire");
}

/** Revenus et impôt › Salaire, resuming imported payslips to review. */
export function openPayslipQueue() {
  nav.intent = "payslip_queue";
  go("revenus", "salaire");
}

/** Revenus et impôt › Salaire, imported payslips missing an optional detail, one by one. */
export function openPayslipDetails() {
  nav.intent = "payslip_details";
  go("revenus", "salaire");
}

/** Revenus et impôt › Mon impôt, with the tax notice entry open. */
export function openTaxNotice() {
  nav.intent = "tax_notice";
  go("revenus", "impot");
}

/** Revenus et impôt › Mon impôt, reading a tax notice file (PDF or photo). */
export function openTaxNoticeFile(file: File) {
  nav.taxNoticeFile = file;
  go("revenus", "impot");
}

/** Revenus et impôt › Mon impôt (bracket, notice, PER cap). */
export function openTax() {
  go("revenus", "impot");
}

/** Revenus et impôt › Factures. With an intent: new invoice, resuming
 * imported invoices, or unpaid invoices. */
export function openFreelance(intent: "invoice" | "invoice_queue" | "invoices_unpaid" | null = null) {
  nav.intent = intent;
  go("revenus", "factures");
}

/** Objectifs › Mon plan d'épargne, with the new project entry (trip, car, down payment…) open. */
export function openProjectForm() {
  nav.intent = "new_project";
  go("objectifs", "plan");
}

/** Patrimoine › Mes comptes, with the current account entry open (page-wide dialog). */
export function openNewCurrentAccount() {
  nav.intent = "new_current_account";
  go("patrimoine", "comptes");
}

/** Objectifs › Mon plan d'épargne, with the recurring expense entry (property tax, insurance…) open. */
export function openProvisionForm() {
  nav.intent = "new_provision";
  go("objectifs", "plan");
}

/** Objectifs › Ma retraite; `import` immediately opens the career statement picker. */
export function openRetirement(what: "import" | null = null) {
  nav.intent = what === "import" ? "retirement_import" : null;
  go("objectifs", "retraite");
}

/** Famille › Mon foyer, with a new person sheet open. */
export function openNewPerson() {
  nav.intent = "new_person";
  go("famille", "foyer");
}

export type TodoSection = "bientot" | "reprendre" | "completer";

/** Opens the "À faire" drawer, optionally on a section. */
export function openTodo(section: TodoSection | null = null) {
  nav.todoSection = section;
  nav.gapsOpen = true;
}

/** Opens "À faire" on the data to complete (formerly "Ce qu'il manque"). */
export function openGaps() {
  openTodo("completer");
}

export type CryptoTab = "positions" | "historique" | "impots";

/** Opens the crypto portfolio (all platforms) on a tab. */
export function openCrypto(tab: CryptoTab = "positions", txId: number | null = null) {
  nav.cryptoTab = tab;
  nav.cryptoTx = txId;
  go("patrimoine", "crypto");
}

/** Objectifs › Mon plan d'épargne, with the financial independence assumptions expanded. */
export function openHypotheses() {
  nav.anchor = "hypotheses";
  go("objectifs", "plan");
}

/** Budget › Vue d'ensemble, planned budget in edit mode in "Dépenses par poste". */
export function openBudgetEditor() {
  go("budget", "flux");
  nav.budgetEditor = true;
}

/** Opens a person's sheet, in Famille › Mon foyer. */
export function openPerson(id: number) {
  nav.editPersonFor = id;
  go("famille", "foyer");
}

/** Opens a contract's beneficiary clause editor, in Famille › Transmission › Assurances vie. */
export function openLifeClause(accountId: number) {
  nav.lifeClauseFor = accountId;
  openTransmission("assurances");
}

/** Famille › Transmission, on a tab. */
export function openTransmission(tab: TransmissionTab = "ensemble") {
  nav.transmissionTab = tab;
  go("famille", "transmission");
}

/** Famille › Dossier pour mes proches, optionally on a part ("documents", "contacts"…). */
export function openDossier(part: string | null = null) {
  nav.dossierPart = part;
  nav.openAccountId = null;
  go("famille", "dossier");
}

/** PDF net worth statement export dialog (for a banker, a notary, an advisor). */
export function openBilan() {
  nav.bilanOpen = true;
}

/** Opens an account sheet, optionally with the cursor in a field. */
export function openAccount(id: number, field: string | null = null) {
  nav.focusField = field;
  nav.openAccountId = id;
}

// ---- Navigation history: Back button and Alt+← ----

export interface Place {
  view: View;
  tab: Tab | null;
}

/** Pages left, most recent at the end. */
export const history = $state<{ stack: Place[] }>({ stack: [] });
const HISTORY_MAX = 50;

/** Sub-page displayed for a screen (null for home and import). */
export function tabOf(view: View): Tab | null {
  switch (view) {
    case "patrimoine": return nav.wealthTab;
    case "budget": return nav.budgetTab;
    case "revenus": return nav.incomeTab;
    case "objectifs": return nav.goalsTab;
    case "famille": return nav.familyTab;
    case "reglages": return nav.settingsTab;
    default: return null;
  }
}

export function here(): Place {
  return { view: nav.view, tab: tabOf(nav.view) };
}

/** Old addresses (engine links, alerts, links written before v0.45). */
export function legacy(view: string, tab?: string | null): [View, Tab | undefined] {
  const t = tab ?? undefined;
  if (view === "transmission" || (view === "famille" && (t === "donations" || t === "assurances" || t === "succession"))) {
    nav.transmissionTab = t === "succession" ? "ensemble" : t === "assurances" ? t : view === "transmission" ? "donations" : (t as TransmissionTab);
    return ["famille", "transmission"];
  }
  if (view === "reglages" && t === "personnes") return ["famille", "foyer"];
  // Calculation assumptions have lived on the savings plan since v0.56.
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
  if (view === "patrimoine") nav.wealthTab = tab as WealthTab;
  else if (view === "budget") nav.budgetTab = tab as BudgetTab;
  else if (view === "revenus") nav.incomeTab = tab as IncomeTab;
  else if (view === "objectifs") nav.goalsTab = tab as GoalsTab;
  else if (view === "famille") nav.familyTab = tab as FamilyTab;
  else if (view === "reglages") nav.settingsTab = tab as SettingsTab;
}

/** Goes to a page (and a sub-page); the page left joins the history. */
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

/** Returns to the previous page. Returns false if there is none. */
export function back(): boolean {
  const p = history.stack.pop();
  if (!p) return false;
  place(p.view, p.tab ?? undefined);
  return true;
}

/** Opens the transactions list with a filter. */
export function openOperations(preset: OpsPreset = {}) {
  nav.opsPreset = preset;
  nav.opsPresetKey++;
  go("budget", "operations");
}

/**
 * Categorization rules: they live in Budget › Opérations ("Règles de classement"
 * panel), without touching the current filters.
 */
export function openRules() {
  nav.anchor = "regles";
  go("budget", "operations");
}

/** Opens Transmission on a gift entry, for a given asset. */
export function openGift(accountId: number | null) {
  nav.giftAccountId = accountId ?? 0;
  openTransmission("donations");
}

/** Statement import page (Ctrl+I); Back returns to where we were. */
export function openImport() {
  if (nav.view !== "import") go("import");
}

/** Opens the import with files dropped outside a zone. */
export function importFiles(files: File[]) {
  openImport();
  if (files.length) nav.dropFiles = files;
}

export const pad = (n: number) => String(n).padStart(2, "0");
export const isoDate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
/** First and last day of a month "2026-11". */
/** Budget › Bilan du mois, for a given month (by default the last completed month). */
export function openRecap(month: string | null = null) {
  nav.recapMonth = month;
  go("budget", "bilan");
}

export function monthRange(m: string): { from: string; to: string } {
  const [y, mo] = m.split("-").map(Number);
  return { from: `${m}-01`, to: isoDate(new Date(y, mo, 0)) };
}

/** Follows an alert's link: a screen, or an account sheet with the right field. */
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
