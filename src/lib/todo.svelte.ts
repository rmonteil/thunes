// "À faire" (to-do): the app's single to-do box. It computes
// nothing: it sorts what the engine's report (`gaps.report`), the list of
// started work (`work.list`) and the in-progress imports (`imports.jobs`) say,
// into three sections, in this order:
//   1. Bientôt (soon): what has a date (the engine's "echeances" section);
//   2. À reprendre (to resume): started work (drafts, queues to review, file reads);
//   3. À compléter (to complete): missing data.
// Transactions "À revoir" (to review) are not included: that is the state of a list, with its
// counter on "Opérations" in the menu. Advice stays in the Santé (health)
// card ("Conseils") on the home screen.
import type { DataGap, PendingWork } from "./api";
import { gaps } from "./gaps.svelte";
import { work } from "./drafts.svelte";
import { imports, type ImportJob } from "./imports.svelte";

/** A deadline counts in the badge when it falls within 30 days. */
export const SOON_DAYS = 30;

export interface ResumeItem {
  kind: string;
  /** Work saved in the vault (draft or queue to review). */
  work: PendingWork | null;
  /** File read in progress or result not yet seen, if any. */
  job: ImportJob | null;
}

/** Days from today until a "YYYY-MM-DD" date (negative if past). */
export function daysUntil(iso: string, now = new Date()): number {
  const d = new Date(iso + "T00:00:00");
  const t = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.round((d.getTime() - t.getTime()) / 86_400_000);
}

/** "aujourd'hui", "demain", "dans 12 jours", "dans 3 mois" (today, tomorrow, in 12 days, in 3 months). */
export function inDays(n: number): string {
  if (n < 0) return "passé";
  if (n === 0) return "aujourd'hui";
  if (n === 1) return "demain";
  if (n < 60) return `dans ${n} jours`;
  return `dans ${Math.round(n / 30)} mois`;
}

const RANK = { essentiel: 0, utile: 1, bonus: 2 } as const;

/** Bientôt (soon): deadlines, nearest first (undated: at the end). */
export function soonOf(list: DataGap[]): DataGap[] {
  return list
    .filter((g) => g.area === "echeances")
    .sort((a, b) => (a.due ?? "9999").localeCompare(b.due ?? "9999") || RANK[a.weight] - RANK[b.weight]);
}

/** À compléter (to complete): everything else in the report. */
export function missingOf(list: DataGap[]): DataGap[] {
  return list.filter((g) => g.area !== "echeances");
}

/** À reprendre (to resume): the vault's work, plus file reads not yet in it. */
export function resumeOf(list: PendingWork[], jobs: ImportJob[]): ResumeItem[] {
  const items: ResumeItem[] = list.map((w) => ({ kind: w.kind, work: w, job: jobs.find((j) => j.kind === w.kind) ?? null }));
  for (const j of jobs) {
    if (!items.some((i) => i.kind === j.kind)) items.unshift({ kind: j.kind, work: null, job: j });
  }
  return items;
}

/**
 * The badge number: deadlines within 30 days (or undated, hence
 * ongoing), work to resume, and missing essential data.
 */
export function countOf(soon: DataGap[], resume: ResumeItem[], missing: DataGap[], now = new Date()): number {
  const urgent = soon.filter((g) => !isNotice(g) && (!g.due || daysUntil(g.due, now) <= SOON_DAYS)).length;
  const essentials = missing.filter((g) => g.weight === "essentiel").length;
  return urgent + resume.filter((r) => r.work || r.job?.phase === "lecture").length + essentials;
}

/** Dated informational item (monthly recap): not a deadline, never shown in red. */
export function isNotice(g: DataGap): boolean {
  return g.id.startsWith("recap:");
}

class Todo {
  soon = $derived(soonOf(gaps.report?.gaps ?? []));
  missing = $derived(missingOf(gaps.report?.gaps ?? []));
  resume = $derived(resumeOf(work.list, imports.jobs));
  count = $derived(countOf(this.soon, this.resume, this.missing));
  /** A file read is running (the badge shows it). */
  reading = $derived(imports.jobs.find((j) => j.phase === "lecture") ?? null);
  /** The next dated deadline (home screen tile). The monthly recap is not
   *  one: its date only says until when the item stays displayed. */
  next = $derived(this.soon.find((g) => g.due && !isNotice(g)) ?? null);
}

export const todo = new Todo();
