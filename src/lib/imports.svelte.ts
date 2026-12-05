// Imports en arrière-plan : la lecture des fichiers (PDF, scans passés à l'OCR,
// relevés en masse, factures, avis d'opéré…) ne dépend plus de l'écran qui l'a
// lancée. Elle continue quand on change de page, se voit sur la pastille « À faire »
// (et dans sa rubrique « À reprendre ») et son résultat est rangé dans le coffre (file « à
// vérifier » ou brouillon) dès qu'elle se termine. En revenant sur l'écran, on
// retrouve sa progression ou ce qui a été lu, là où on l'avait laissé.
import { untrack } from "svelte";
import { errorMessage } from "./api";
import { refreshWork, resumeWork } from "./drafts.svelte";

export interface ImportJob {
  /** Même clé que le brouillon ou la file qu'il remplit : « payslips », « import-batch », « securities:12 »… */
  kind: string;
  /** Ce qui est lu, en clair : « Bulletins de paie ». */
  label: string;
  done: number;
  total: number;
  /** Fichier en cours de lecture. */
  current: string;
  phase: "lecture" | "prêt";
  /** Résultat en une phrase, une fois fini : « 12 bulletins à vérifier ». */
  note: string;
  /** Fichiers illisibles : « nom : raison ». */
  errors: string[];
  /** Résultat pour l'écran qui l'attend (ce qui est aussi rangé dans le coffre). */
  result: unknown;
}

export const imports = $state<{ jobs: ImportJob[] }>({ jobs: [] });

interface Host {
  match: (kind: string) => boolean;
  /** Écrit tout de suite ce que l'écran garde en attente (frappe en cours), avant que le résultat ne soit rangé. */
  flush?: () => Promise<void>;
  /** Le résultat est arrivé alors que l'écran est ouvert. */
  ready: (job: ImportJob) => void;
}
const hosts = new Set<Host>();

/** Lecture ou résultat d'une sorte d'import (le plus récent). */
export function importJob(kind: string): ImportJob | undefined {
  return imports.jobs.find((j) => j.kind === kind);
}
export function reading(kind: string): boolean {
  return importJob(kind)?.phase === "lecture";
}

/**
 * L'écran qui montre une sorte d'import s'abonne pendant qu'il est ouvert (à
 * appeler à l'initialisation du composant). Un résultat déjà arrivé pendant son
 * absence lui est rendu tout de suite.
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

/** Rappelé quand un import enregistre des données (rafraîchit les chiffres de l'application). */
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
  /** Ce qu'il y a à lire : des fichiers, en général. */
  items: T[];
  name?: (item: T) => string;
  /** Lectures en parallèle (un scan prend quelques secondes à passer à l'OCR). */
  concurrency?: number;
  read: (item: T) => Promise<R[]>;
  /**
   * Range le résultat dans le coffre (file à vérifier, brouillon) et dit en une
   * phrase ce qu'il y a à faire. Tourne que l'écran soit ouvert ou non.
   */
  finish: (found: R[], errors: string[]) => Promise<{ note: string; result?: unknown }>;
}

/**
 * Lance une lecture qui survit au changement de page. Une seule à la fois par
 * sorte : les écrans désactivent leur bouton d'import pendant ce temps.
 */
export async function runImport<T, R>(o: RunOptions<T, R>): Promise<void> {
  if (reading(o.kind)) return;
  const name = o.name ?? ((x: T) => (x instanceof File ? x.name : ""));
  imports.jobs = imports.jobs.filter((j) => j.kind !== o.kind);
  imports.jobs.push({ kind: o.kind, label: o.label, done: 0, total: o.items.length, current: "", phase: "lecture", note: "", errors: [], result: undefined });
  // L'objet réactif (proxy) : c'est lui que l'on fait avancer.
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
  // L'écran est (toujours ou de nouveau) ouvert : il reprend la main.
  // Sinon le résultat reste dans « À faire › À reprendre » jusqu'à ce qu'on aille le voir.
  const now = [...hosts].filter((h) => h.match(o.kind));
  if (now.length) {
    imports.jobs = imports.jobs.filter((j) => j !== job);
    for (const h of now) h.ready(job);
  }
}

/** Aller voir le résultat (ou la progression) : là où l'import a été lancé. */
export function openImportJob(kind: string) {
  resumeWork(kind);
}

/** Oublie un résultat que l'on ne veut pas voir (il reste dans « À reprendre » s'il y a quelque chose à vérifier). */
export function dismissImport(kind: string) {
  imports.jobs = imports.jobs.filter((j) => j.kind !== kind || j.phase === "lecture");
}
