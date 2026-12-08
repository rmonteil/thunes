// Background imports: reading files (PDFs, scans run through OCR,
// bulk statements, invoices, trade confirmations…) no longer depends on the screen
// that started it. It continues when changing page, shows on the "À faire" (to-do) badge
// (and in its "À reprendre" section) and its result is stored in the vault ("to review"
// queue or draft) as soon as it finishes. Returning to the screen, one finds
// its progress or what was read, right where it was left.
import { untrack } from "svelte";
import { errorMessage } from "./api";
import { refreshWork, resumeWork } from "./drafts.svelte";

export interface ImportJob {
  /** Same key as the draft or queue it fills: "payslips", "import-batch", "securities:12"… */
  kind: string;
  /** What is being read, in plain words: "Bulletins de paie". */
  label: string;
  done: number;
  total: number;
  /** File currently being read. */
  current: string;
  phase: "lecture" | "prêt";
  /** One-sentence result, once finished: "12 bulletins à vérifier". */
  note: string;
  /** Unreadable files: "name : reason". */
  errors: string[];
  /** Result for the screen waiting for it (which is also stored in the vault). */
  result: unknown;
}

export const imports = $state<{ jobs: ImportJob[] }>({ jobs: [] });

interface Host {
  match: (kind: string) => boolean;
  /** Immediately writes what the screen holds pending (typing in progress), before the result is stored. */
  flush?: () => Promise<void>;
  /** The result arrived while the screen is open. */
  ready: (job: ImportJob) => void;
}
const hosts = new Set<Host>();

/** Read or result of a kind of import (the most recent). */
export function importJob(kind: string): ImportJob | undefined {
  return imports.jobs.find((j) => j.kind === kind);
}
export function reading(kind: string): boolean {
  return importJob(kind)?.phase === "lecture";
}

/**
 * The screen showing a kind of import subscribes while it is open (to be
 * called at component initialization). A result that arrived while it was
 * away is handed over immediately.
 */
export function hostImport(match: string | ((kind: string) => boolean), h: Omit<Host, "match">) {
  const host: Host = { match: typeof match === "string" ? (k) => k === match : match, ...h };
  $effect(() => {
    hosts.add(host);
    untrack(() => {
      for (const j of imports.jobs.filter((j) => j.phase === "prêt" && host.match(j.kind))) deliver(host, j);
    });
    return () => {
      hosts.delete(host);
    };
  });
}

function deliver(host: Host, job: ImportJob) {
  imports.jobs = imports.jobs.filter((j) => j !== job);
  host.ready(job);
}

/** Called back when an import saves data (refreshes the app's figures). */
let changed: () => void = () => {};
export function onImportSaved(fn: () => void) {
  changed = fn;
}
export function importSaved() {
  changed();
}

export interface RunOptions<T, R> {
  kind: string;
  label: string;
  /** What there is to read: files, usually. */
  items: T[];
  name?: (item: T) => string;
  /** Parallel reads (a scan takes a few seconds to go through OCR). */
  concurrency?: number;
  read: (item: T) => Promise<R[]>;
  /**
   * Stores the result in the vault (queue to review, draft) and says in one
   * sentence what there is to do. Runs whether the screen is open or not.
   */
  finish: (found: R[], errors: string[]) => Promise<{ note: string; result?: unknown }>;
}

/**
 * Starts a read that survives page changes. Only one at a time per
 * kind: screens disable their import button meanwhile.
 */
export async function runImport<T, R>(o: RunOptions<T, R>): Promise<void> {
  if (reading(o.kind)) return;
  const name = o.name ?? ((x: T) => (x instanceof File ? x.name : ""));
  imports.jobs = imports.jobs.filter((j) => j.kind !== o.kind);
  imports.jobs.push({ kind: o.kind, label: o.label, done: 0, total: o.items.length, current: "", phase: "lecture", note: "", errors: [], result: undefined });
  // The reactive object (proxy): that's the one we advance.
  const job = imports.jobs[imports.jobs.length - 1];
  const found: R[][] = o.items.map(() => []);
  const errors: string[] = [];
  let next = 0;
  async function worker() {
    while (next < o.items.length) {
      const i = next++;
      const item = o.items[i];
      job.current = name(item);
      try {
        found[i] = await o.read(item);
      } catch (e) {
        errors.push(`${name(item)} : ${errorMessage(e)}`);
      }
      job.done++;
    }
  }
  await Promise.all(Array.from({ length: Math.max(1, Math.min(o.concurrency ?? 1, o.items.length)) }, worker));
  errors.sort();
  let note = "";
  let result: unknown;
  try {
    for (const h of [...hosts].filter((h) => h.match(o.kind))) await h.flush?.();
    ({ note, result } = await o.finish(found.flat(), errors));
  } catch (e) {
    errors.push(errorMessage(e));
  }
  job.current = "";
  job.phase = "prêt";
  job.note = note;
  job.errors = errors;
  job.result = result;
  refreshWork();
  // The screen is (still or again) open: it takes over.
  // Otherwise the result stays in "À faire › À reprendre" until someone goes to see it.
  const now = [...hosts].filter((h) => h.match(o.kind));
  if (now.length) {
    imports.jobs = imports.jobs.filter((j) => j !== job);
    for (const h of now) h.ready(job);
  }
}

/** Go and see the result (or progress): where the import was started. */
export function openImportJob(kind: string) {
  resumeWork(kind);
}

/** Forgets a result one doesn't want to see (it stays in "À reprendre" if there is something to review). */
export function dismissImport(kind: string) {
  imports.jobs = imports.jobs.filter((j) => j.kind !== kind || j.phase === "lecture");
}
