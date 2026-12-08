// Work in progress: every multi-step action (bulk import, reviewed
// import, entry of a property and its loans, rule, clause…) is kept as a
// draft in the encrypted vault as you type. It can be resumed as-is
// after closing, from the screen itself or from the single list
// "À faire › À reprendre" (pill at the top of every page).
import { api, errorMessage, type Draft, type PendingWork } from "./api";
import { go, nav, openAccount, openBudgetEditor, openDossier, openFreelance, openLifeClause, openPayslipQueue, openTransmission } from "./nav.svelte";

export const work = $state<{
  list: PendingWork[];
  /** New transactions to review: a counter on "Opérations", not work in progress. */
  reviews: number;
  /** Ephemeral message: "brouillon gardé…". */
  toast: string;
  toastKey: number;
}>({ list: [], reviews: 0, toast: "", toastKey: 0 });

let refreshTimer: ReturnType<typeof setTimeout> | undefined;
/** Reloads the "À reprendre" list (coalesces calls made close together). */
export function refreshWork(now = false): Promise<void> {
  clearTimeout(refreshTimer);
  const run = async () => {
    try {
      const all = await api.pendingWork();
      work.list = all.filter((w) => w.kind !== "ops-review");
      work.reviews = all.find((w) => w.kind === "ops-review")?.count ?? 0;
    } catch {
      /* vault locked */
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

/** Where each kind of work is found. Every new draft kind gets added here. */
export function resumeWork(kind: string) {
  nav.gapsOpen = false;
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
      // Forms opened by the main page, whatever the current page.
      nav.resume = kind;
      return;
    case "project":
    case "provision":
      nav.resume = kind;
      return go("objectifs", "plan");
    case "rule":
      nav.resume = kind;
      return go("budget", "operations");
    case "donation":
      nav.resume = kind;
      return openTransmission("donations");
    case "retirement-import":
      nav.resume = kind;
      return go("objectifs", "retraite");
    case "clause":
      return openLifeClause(Number(id));
    case "securities":
      // Trade confirmations (avis d'opéré) read: in the PEA or securities account sheet.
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

/** Abandons work in progress (nothing already saved is touched). */
export async function discardWork(kind: string) {
  if (kind === "payslips") await api.setPayslipQueue([]);
  else if (kind === "invoices") await api.setInvoiceQueue([]);
  else await api.deleteDraft(kind);
  await refreshWork(true);
}

/** If the screen is waiting for this resume, consumes it. */
export function takeResume(prefix: string): string | null {
  const r = nav.resume;
  if (!r || !(r === prefix || r.startsWith(`${prefix}:`))) return null;
  nav.resume = null;
  return r;
}

export type SaveStatus = "idle" | "saving" | "saved" | "error";

export interface DraftOptions<T> {
  /** Kind of work: "import-batch", "property:new", "property:12"… (function: follows the open object). */
  kind: string | (() => string);
  /** What it is, in plain words ("À reprendre" list). */
  title: () => string;
  /** Current progress. */
  summary?: () => string;
  /** State to keep; re-read on every change (must read $state values). */
  data: () => T;
  /** Nothing to keep: the draft is removed. Default: identical to the initial state. */
  empty?: (data: T) => boolean;
  /** No draft for now (files still being read…). */
  paused?: () => boolean;
  delay?: number;
}

/**
 * A screen's draft, saved automatically on every change.
 * Create it during component initialization; then `load()` (resume) or
 * `start()`, and `finish()` once the action is done.
 */
export class DraftKeeper<T> {
  status = $state<SaveStatus>("idle");
  /** Time of the last save (RFC 3339). */
  savedAt = $state<string | null>(null);
  /** Draft resumed on opening (time it was saved). */
  restoredAt = $state<string | null>(null);
  error = $state("");
  /** A draft exists in the vault for this screen. */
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
        // Another object opened (another contract…): its own draft.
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
            // A first write right after resuming (recomputed state) is not a change.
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
    // Screen closed: the last keystroke is written immediately, and we say where to find it.
    $effect(() => () => {
      clearTimeout(this.timer);
      const p = this.pending;
      if (p) p();
      const kept = p ? this.last !== "" : this.exists;
      if (this.active && kept) {
        say(`Brouillon gardé : « ${this.opts.title()} ». Tu le retrouves dans « À faire », en haut de chaque page.`);
      }
    });
  }

  /** Resumes the draft if it exists; autosave starts. */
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

  /** Starts autosave without resuming (initial state = now). */
  start() {
    this.baseline = JSON.stringify(this.opts.data());
    this.curKind = this.kindNow();
    this.active = true;
  }

  /** Immediately writes the last pending change. */
  async flush() {
    clearTimeout(this.timer);
    await this.pending?.();
  }

  /** Action finished (or deliberately cancelled): the draft disappears. */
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
        /* nothing serious: it will be overwritten */
      }
    }
    this.last = "";
    refreshWork();
  }

  /** Start over: removes the draft, the screen resets itself, then `start()`. */
  async discard() {
    await this.finish();
  }
}

/** A file's bytes → compact text for a draft. */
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
