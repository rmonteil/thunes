// Travail en cours : toute action en plusieurs étapes (import en masse, import
// vérifié, saisie d'un bien et de ses prêts, règle, clause…) est gardée en
// brouillon dans le coffre chiffré au fil de la saisie. Elle se reprend telle
// quelle après une fermeture, depuis l'écran lui-même ou depuis la liste unique
// « À reprendre » (bouton en haut de chaque page).
import { api, errorMessage, type Draft, type PendingWork } from "./api";
import { go, nav, openAccount, openBudgetEditor, openDossier, openFreelance, openLifeClause, openPayslipQueue, openTransmission } from "./nav.svelte";

export const work = $state<{
  list: PendingWork[];
  /** Opérations nouvelles à revoir : un compteur sur « Opérations », pas un travail commencé. */
  reviews: number;
  /** Liste « À reprendre » dépliée. */
  open: boolean;
  /** Message éphémère : « brouillon gardé… ». */
  toast: string;
  toastKey: number;
}>({ list: [], reviews: 0, open: false, toast: "", toastKey: 0 });

let refreshTimer: ReturnType<typeof setTimeout> | undefined;
/** Relit la liste « À reprendre » (regroupe les appels rapprochés). */
export function refreshWork(now = false): Promise<void> {
  clearTimeout(refreshTimer);
  const run = async () => {
    try {
      const all = await api.pendingWork();
      work.list = all.filter((w) => w.kind !== "ops-review");
      work.reviews = all.find((w) => w.kind === "ops-review")?.count ?? 0;
    } catch {
      /* coffre verrouillé */
    }
  };
  if (now) return run();
  return new Promise((resolve) => {
    refreshTimer = setTimeout(() => run().then(resolve), 300);
  });
}

function say(msg: string) {
  work.toast = msg;
  work.toastKey++;
}

/** Où l'on retrouve une sorte de travail. Tout nouveau brouillon s'ajoute ici. */
export function resumeWork(kind: string) {
  work.open = false;
  const [base, id] = kind.split(":");
  switch (base) {
    case "payslips":
      return openPayslipQueue();
    case "invoices":
      return openFreelance("invoice_queue");
    case "import":
    case "import-batch":
    case "import-crypto":
      nav.resume = kind;
      return go("import");
    case "property":
    case "account":
      // Formulaires ouverts par la page principale, quelle que soit la page.
      nav.resume = kind;
      return;
    case "project":
      nav.resume = kind;
      return go("objectifs", "plan");
    case "rule":
      nav.resume = kind;
      return go("reglages", "categories");
    case "donation":
      nav.resume = kind;
      return openTransmission("donations");
    case "retirement-import":
      nav.resume = kind;
      return go("objectifs", "retraite");
    case "clause":
      return openLifeClause(Number(id));
    case "securities":
      // Avis d'opéré lus : dans la fiche du PEA ou du compte-titres.
      go("patrimoine", "comptes");
      return openAccount(Number(id));
    case "documents":
      if (id === "coffre") return openDossier();
      go("patrimoine", "comptes");
      return openAccount(Number(id));
    case "budget":
      return openBudgetEditor();
    case "welcome":
      return go("accueil");
    case "bank-history":
    case "bank-connect":
      nav.resume = kind;
      return go("reglages", "sources");
    case "ops-review":
      nav.resume = kind;
      return go("budget", "operations");
    default:
      return go("accueil");
  }
}

/** Abandonne un travail commencé (rien de ce qui est déjà enregistré n'est touché). */
export async function discardWork(kind: string) {
  if (kind === "payslips") await api.setPayslipQueue([]);
  else if (kind === "invoices") await api.setInvoiceQueue([]);
  else await api.deleteDraft(kind);
  await refreshWork(true);
}

/** Si l'écran attend cette reprise, la consomme. */
export function takeResume(prefix: string): string | null {
  const r = nav.resume;
  if (!r || !(r === prefix || r.startsWith(`${prefix}:`))) return null;
  nav.resume = null;
  return r;
}

export type SaveStatus = "idle" | "saving" | "saved" | "error";

export interface DraftOptions<T> {
  /** Sorte de travail : « import-batch », « property:new », « property:12 »… (fonction : suit l'objet ouvert). */
  kind: string | (() => string);
  /** Ce que c'est, en clair (liste « À reprendre »). */
  title: () => string;
  /** Où l'on en est. */
  summary?: () => string;
  /** État à garder ; relu à chaque modification (doit lire des $state). */
  data: () => T;
  /** Rien à garder : le brouillon est retiré. Par défaut : identique à l'état de départ. */
  empty?: (data: T) => boolean;
  /** Pas de brouillon pour l'instant (lecture des fichiers en cours…). */
  paused?: () => boolean;
  delay?: number;
}

/**
 * Brouillon d'un écran, enregistré automatiquement à chaque modification.
 * À créer pendant l'initialisation du composant ; puis `load()` (reprise) ou
 * `start()`, et `finish()` une fois l'action terminée.
 */
export class DraftKeeper<T> {
  status = $state<SaveStatus>("idle");
  /** Heure du dernier enregistrement (RFC 3339). */
  savedAt = $state<string | null>(null);
  /** Brouillon repris à l'ouverture (heure de son enregistrement). */
  restoredAt = $state<string | null>(null);
  error = $state("");
  /** Un brouillon existe dans le coffre pour cet écran. */
  exists = $state(false);
  private active = $state(false);
  private baseline = "";
  private last = "";
  private timer: ReturnType<typeof setTimeout> | undefined;
  private pending: (() => Promise<void>) | null = null;
  private opts: DraftOptions<T>;
  private curKind = "";
  private loadedAt = 0;
  private kindNow(): string {
    return typeof this.opts.kind === "function" ? this.opts.kind() : this.opts.kind;
  }

  constructor(opts: DraftOptions<T>) {
    this.opts = opts;
    $effect(() => {
      if (!this.active || opts.paused?.()) return;
      const kind = this.kindNow();
      if (kind !== this.curKind) {
        // Autre objet ouvert (autre contrat…) : son brouillon à lui.
        clearTimeout(this.timer);
        this.pending = null;
        this.curKind = kind;
        this.last = "";
        this.exists = false;
      }
      const data = opts.data();
      const json = JSON.stringify(data);
      const title = opts.title();
      const summary = opts.summary?.() ?? "";
      const empty = opts.empty ? opts.empty(data) : json === this.baseline;
      const sig = empty ? "" : `${title}\n${summary}\n${json}`;
      if (sig === this.last) return;
      clearTimeout(this.timer);
      this.pending = async () => {
        this.pending = null;
        this.last = sig;
        try {
          if (empty) {
            if (this.exists) await api.deleteDraft(kind);
            this.exists = false;
            this.status = "idle";
          } else {
            this.status = "saving";
            // Une première écriture juste après la reprise (état recalculé) n'est pas une modification.
            if (this.restoredAt && Date.now() - this.loadedAt > 1500) this.restoredAt = null;
            this.savedAt = await api.saveDraft({ kind, title, summary, updated_at: "", data: data as unknown });
            this.exists = true;
            this.status = "saved";
            this.error = "";
          }
          refreshWork();
        } catch (e) {
          this.last = "";
          this.status = "error";
          this.error = errorMessage(e);
        }
      };
      this.timer = setTimeout(() => this.pending?.(), opts.delay ?? 500);
    });
    // Écran fermé : la dernière frappe est écrite tout de suite, et on dit où la retrouver.
    $effect(() => () => {
      clearTimeout(this.timer);
      const p = this.pending;
      if (p) p();
      const kept = p ? this.last !== "" : this.exists;
      if (this.active && kept) {
        say(`Brouillon gardé : « ${this.opts.title()} ». Tu le retrouves dans « À reprendre », en haut de chaque page.`);
      }
    });
  }

  /** Reprend le brouillon s'il existe ; l'enregistrement automatique démarre. */
  async load(): Promise<Draft<T> | null> {
    this.baseline = JSON.stringify(this.opts.data());
    const kind = this.kindNow();
    this.curKind = kind;
    this.exists = false;
    this.restoredAt = null;
    this.status = "idle";
    this.last = "";
    let d: Draft<T> | null = null;
    try {
      d = await api.getDraft<T>(kind);
    } catch {
      d = null;
    }
    this.loadedAt = Date.now();
    if (d) {
      this.exists = true;
      this.restoredAt = d.updated_at;
      this.savedAt = d.updated_at;
      this.status = "saved";
    }
    this.active = true;
    return d;
  }

  /** Démarre l'enregistrement automatique sans reprendre (état de départ = maintenant). */
  start() {
    this.baseline = JSON.stringify(this.opts.data());
    this.curKind = this.kindNow();
    this.active = true;
  }

  /** Écrit tout de suite la dernière modification en attente. */
  async flush() {
    clearTimeout(this.timer);
    await this.pending?.();
  }

  /** Action terminée (ou annulée volontairement) : le brouillon disparaît. */
  async finish() {
    clearTimeout(this.timer);
    this.pending = null;
    this.active = false;
    this.restoredAt = null;
    this.status = "idle";
    if (this.exists) {
      this.exists = false;
      try {
        await api.deleteDraft(this.curKind || this.kindNow());
      } catch {
        /* rien de grave : il sera écrasé */
      }
    }
    this.last = "";
    refreshWork();
  }

  /** Repartir de zéro : retire le brouillon, l'écran se réinitialise lui-même, puis `start()`. */
  async discard() {
    await this.finish();
  }
}

/** Octets d'un fichier → texte compact pour un brouillon. */
export function toB64(bytes: ArrayLike<number>): string {
  let s = "";
  const chunk = 0x8000;
  const arr = bytes instanceof Uint8Array ? bytes : Uint8Array.from(bytes as ArrayLike<number>);
  for (let i = 0; i < arr.length; i += chunk) s += String.fromCharCode(...arr.subarray(i, i + chunk));
  return btoa(s);
}
export function fromB64(b64: string): number[] {
  const s = atob(b64);
  const out = new Array<number>(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}
