// « À faire » : la seule boîte de choses à faire de l'application. Elle ne
// calcule rien : elle range ce que disent le rapport du moteur (`gaps.report`),
// la liste du travail commencé (`work.list`) et les imports en cours
// (`imports.jobs`), en trois rubriques, dans cet ordre :
//   1. Bientôt : ce qui est daté (rubrique « echeances » du moteur) ;
//   2. À reprendre : le travail commencé (brouillons, files à vérifier, lectures) ;
//   3. À compléter : les données manquantes.
// Les opérations « À revoir » n'y sont pas : c'est l'état d'une liste, avec son
// compteur sur « Opérations » dans le menu. Les conseils restent dans la carte
// Santé (« Conseils ») de l'Accueil.
import type { DataGap, PendingWork } from "./api";
import { gaps } from "./gaps.svelte";
import { work } from "./drafts.svelte";
import { imports, type ImportJob } from "./imports.svelte";

/** Une échéance compte dans la pastille quand elle tombe sous 30 jours. */
export const SOON_DAYS = 30;

export interface ResumeItem {
  kind: string;
  /** Travail enregistré dans le coffre (brouillon ou file à vérifier). */
  work: PendingWork | null;
  /** Lecture en cours ou résultat pas encore vu, s'il y en a une. */
  job: ImportJob | null;
}

/** Jours d'aujourd'hui jusqu'à une date « AAAA-MM-JJ » (négatif si passée). */
export function daysUntil(iso: string, now = new Date()): number {
  const d = new Date(iso + "T00:00:00");
  const t = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.round((d.getTime() - t.getTime()) / 86_400_000);
}

/** « aujourd'hui », « demain », « dans 12 jours », « dans 3 mois ». */
export function inDays(n: number): string {
  if (n < 0) return "passé";
  if (n === 0) return "aujourd'hui";
  if (n === 1) return "demain";
  if (n < 60) return `dans ${n} jours`;
  return `dans ${Math.round(n / 30)} mois`;
}

const RANK = { essentiel: 0, utile: 1, bonus: 2 } as const;

/** Bientôt : les échéances, la plus proche d'abord (sans date : en fin). */
export function soonOf(list: DataGap[]): DataGap[] {
  return list
    .filter((g) => g.area === "echeances")
    .sort((a, b) => (a.due ?? "9999").localeCompare(b.due ?? "9999") || RANK[a.weight] - RANK[b.weight]);
}

/** À compléter : tout le reste du rapport. */
export function missingOf(list: DataGap[]): DataGap[] {
  return list.filter((g) => g.area !== "echeances");
}

/** À reprendre : le travail du coffre, plus les lectures qui n'y sont pas encore. */
export function resumeOf(list: PendingWork[], jobs: ImportJob[]): ResumeItem[] {
  const items: ResumeItem[] = list.map((w) => ({ kind: w.kind, work: w, job: jobs.find((j) => j.kind === w.kind) ?? null }));
  for (const j of jobs) {
    if (!items.some((i) => i.kind === j.kind)) items.unshift({ kind: j.kind, work: null, job: j });
  }
  return items;
}

/**
 * Le nombre de la pastille : échéances sous 30 jours (ou sans date, donc en
 * cours), travail à reprendre, et données essentielles manquantes.
 */
export function countOf(soon: DataGap[], resume: ResumeItem[], missing: DataGap[], now = new Date()): number {
  const urgent = soon.filter((g) => !isNotice(g) && (!g.due || daysUntil(g.due, now) <= SOON_DAYS)).length;
  const essentials = missing.filter((g) => g.weight === "essentiel").length;
  return urgent + resume.filter((r) => r.work || r.job?.phase === "lecture").length + essentials;
}

/** Point d'information daté (bilan du mois) : pas une échéance, jamais en rouge. */
export function isNotice(g: DataGap): boolean {
  return g.id.startsWith("recap:");
}

class Todo {
  soon = $derived(soonOf(gaps.report?.gaps ?? []));
  missing = $derived(missingOf(gaps.report?.gaps ?? []));
  resume = $derived(resumeOf(work.list, imports.jobs));
  count = $derived(countOf(this.soon, this.resume, this.missing));
  /** Une lecture de fichiers tourne (la pastille le montre). */
  reading = $derived(imports.jobs.find((j) => j.phase === "lecture") ?? null);
  /** La prochaine échéance datée (tuile de l'Accueil). Le bilan du mois n'en
   *  est pas une : sa date dit seulement jusqu'à quand le point reste affiché. */
  next = $derived(this.soon.find((g) => g.due && !isNotice(g)) ?? null);
}

export const todo = new Todo();
