// Rapport du moteur (échéances et données à compléter), partagé par la boîte
// « À faire » (pastille, tiroir, carte de l'Accueil), et la façon de suivre
// chaque passerelle.
import { api, errorMessage, type DataGap, type GapArea, type GapFix, type GapsReport, type GapWeight } from "./api";
import { go, nav, openAccount, openBudgetEditor, openCrypto, openFreelance, openImport, openLifeClause, openNewPerson, openRetirement, openOperations, openPayslipForm, openPayslipQueue, openPayslipDetails, openPerson, openTaxNotice, openTodo, type CryptoTab, type Tab, type View } from "./nav.svelte";

export const AREAS: Record<GapArea, string> = {
  securite: "Sécurité",
  echeances: "À faire bientôt",
  comptes: "Comptes et placements",
  historique: "Historique",
  famille: "Famille et profil",
  budget: "Budget et revenus",
  impots: "Impôts",
  transmission: "Famille et transmission",
  immobilier: "Immobilier",
  crypto: "Crypto",
  retraite: "Retraite",
};
export const AREA_ORDER = Object.keys(AREAS) as GapArea[];

export const WEIGHTS: Record<GapWeight, string> = {
  essentiel: "Essentiel",
  utile: "Utile",
  bonus: "Pour affiner",
};

export const gaps = $state<{
  report: GapsReport | null;
  error: string;
  note: string;
  quietVersion: number;
  /** Mois notés sans relevé à l'instant depuis « À faire » : « Annuler » les remet. */
  undoQuiet: { account: number; months: string[] } | null;
}>({
  report: null,
  error: "",
  note: "",
  quietVersion: 0,
  undoQuiet: null,
});

/** Des mois « sans relevé » ont changé : « À faire » se recharge, Opérations aussi. */
export function gapsChanged() {
  gaps.quietVersion++;
  loadGaps();
}

/** « À faire » › relevés manquants d'un compte : aucun mouvement ces mois-là. */
export async function quietHoles(g: DataGap) {
  const id = g.account_id ?? Number(g.id.split(":")[1]);
  try {
    const months = await api.setMonthsWithoutStatement(id, null, true);
    gaps.note = months.length
      ? `✓ ${months.length} mois noté${months.length > 1 ? "s" : ""} sans relevé : plus de rappel. Plus tard, tu pourras les remettre depuis Budget › Opérations.`
      : "";
    gaps.undoQuiet = months.length ? { account: id, months } : null;
    gapsChanged();
  } catch (e) {
    gaps.error = errorMessage(e);
  }
}

/** « Annuler » juste après : les mois sont de nouveau signalés. */
export async function undoQuietHoles() {
  const u = gaps.undoQuiet;
  if (!u) return;
  try {
    await api.setMonthsWithoutStatement(u.account, u.months, false);
    gaps.undoQuiet = null;
    gaps.note = "";
    gapsChanged();
  } catch (e) {
    gaps.error = errorMessage(e);
  }
}

/** Travaux commencés : la rubrique « À reprendre » les montre depuis la liste du
 * coffre ; le moteur les garde pour les rappels, l'écran ne les répète pas. */
const IN_PENDING_WORK = new Set(["drafts", "slipqueue", "invoicequeue"]);

export async function loadGaps() {
  try {
    const r = await api.dataGaps();
    r.gaps = r.gaps.filter((g) => !IN_PENDING_WORK.has(g.id));
    gaps.report = r;
    gaps.error = "";
  } catch (e) {
    gaps.error = errorMessage(e);
  }
}

export async function dismissGap(g: DataGap, dismissed = true) {
  try {
    await api.dismissDataGap(g.id, dismissed);
    await loadGaps();
  } catch (e) {
    gaps.error = errorMessage(e);
  }
}

/** Actions que seul l'écran principal sait faire (formulaires d'ajout). */
export interface FixHandlers {
  addAccount: () => void;
  addProperty: () => void;
}

/** Suit la passerelle d'un manque ; ferme le panneau détaillé si on change d'écran. */
export async function runFix(f: GapFix, h: FixHandlers) {
  gaps.note = "";
  if (f.kind === "backup") {
    try {
      const path = await api.exportBackup();
      gaps.note = `✓ Sauvegarde enregistrée : ${path}`;
      await loadGaps();
    } catch (e) {
      gaps.error = errorMessage(e);
    }
    return;
  }
  nav.gapsOpen = false;
  switch (f.kind) {
    case "account":
      if (f.id !== null) {
        go("patrimoine", "comptes");
        openAccount(f.id, f.field);
      }
      break;
    case "person":
      if (f.id !== null) openPerson(f.id);
      break;
    case "life_clause":
      if (f.id !== null) openLifeClause(f.id);
      break;
    case "budget_editor":
      openBudgetEditor();
      break;
    case "import":
      openImport();
      break;
    case "crypto":
      openCrypto((f.tab ?? "positions") as CryptoTab);
      break;
    case "add_account":
      h.addAccount();
      break;
    case "add_property":
      h.addProperty();
      break;
    default:
      if (f.field === "uncategorized") openOperations({ uncategorized: true });
      else if (f.field === "payslip") openPayslipForm();
      else if (f.field === "payslip_queue") openPayslipQueue();
      else if (f.field === "payslip_details") openPayslipDetails();
      else if (f.field === "pending") openTodo("reprendre");
      else if (f.field === "tax_notice") openTaxNotice();
      else if (f.field === "invoice" || f.field === "invoice_queue" || f.field === "invoices_unpaid") openFreelance(f.field);
      else if (f.field === "new_person") openNewPerson();
      else if (f.field === "retirement_import") openRetirement("import");
      else if (f.view) go(f.view as View, (f.tab ?? undefined) as Tab | undefined);
  }
}
