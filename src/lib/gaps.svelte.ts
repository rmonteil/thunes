// « Ce qu'il manque » : un seul rapport, partagé par la carte de Patrimoine et
// le panneau détaillé, et la façon de suivre chaque passerelle.
import { api, errorMessage, type DataGap, type GapArea, type GapFix, type GapsReport, type GapWeight } from "./api";
import { work } from "./drafts.svelte";
import { go, nav, openAccount, openBudgetEditor, openCrypto, openFreelance, openImport, openLifeClause, openNewPerson, openRetirement, openOperations, openPayslipForm, openPayslipQueue, openPayslipDetails, openPerson, openTaxNotice, type CryptoTab, type Tab, type View } from "./nav.svelte";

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

export const gaps = $state<{ report: GapsReport | null; error: string; note: string }>({ report: null, error: "", note: "" });

/** Travaux commencés : ils ont leur place dans « À reprendre » (en haut de chaque
 * page) ; le moteur les garde pour les rappels, l'écran ne les répète pas. */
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
      else if (f.field === "pending") {
        nav.gapsOpen = false;
        work.open = true;
      }
      else if (f.field === "tax_notice") openTaxNotice();
      else if (f.field === "invoice" || f.field === "invoice_queue" || f.field === "invoices_unpaid") openFreelance(f.field);
      else if (f.field === "new_person") openNewPerson();
      else if (f.field === "retirement_import") openRetirement("import");
      else if (f.view) go(f.view as View, (f.tab ?? undefined) as Tab | undefined);
  }
}
