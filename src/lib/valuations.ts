import type { Valuation } from "./api";

/** Source des lignes dont la valeur est estimée par Thunes (versement sans valeur connue). */
export const ESTIMATED_SOURCE = "versement";

export const isEstimated = (v: Pick<Valuation, "source">) => v.source === ESTIMATED_SOURCE;

/** Lignes triées du plus ancien au plus récent (l'API les donne dans l'autre sens). */
const chrono = (vals: Valuation[]) => [...vals].sort((a, b) => a.date.localeCompare(b.date));

/** Total versé connu à une date (dernière ligne renseignée jusqu'à elle), ou null. */
export function investedAt(vals: Valuation[], date: string, excludeId?: number): number | null {
  let out: number | null = null;
  for (const v of chrono(vals)) {
    if (v.date > date) break;
    if (v.id !== excludeId && v.invested_cents !== null) out = v.invested_cents;
  }
  return out;
}

/** Lignes voisines (avant / après `date`) qui ont un total versé. */
export function investedNeighbours(vals: Valuation[], date: string, excludeId?: number) {
  const rows = chrono(vals).filter((v) => v.id !== excludeId && v.invested_cents !== null);
  const pick = (v: Valuation | undefined) => (v ? { date: v.date, invested: v.invested_cents! } : null);
  return {
    before: pick(rows.filter((v) => v.date < date).at(-1)),
    after: pick(rows.find((v) => v.date > date)),
  };
}

/** Première baisse du total versé, signe d'un versement du jour saisi à la place du cumul. */
export function firstDrop(vals: Valuation[]): { before: Valuation; at: Valuation } | null {
  const rows = chrono(vals).filter((v) => v.invested_cents !== null);
  for (let i = 1; i < rows.length; i++) if (rows[i].invested_cents! < rows[i - 1].invested_cents!) return { before: rows[i - 1], at: rows[i] };
  return null;
}

/** Ce que donnerait l'addition des versements, pour les lignes qui changent. */
export function cumulatePreview(vals: Valuation[]): { v: Valuation; from: number; to: number }[] {
  let sum = 0;
  const out: { v: Valuation; from: number; to: number }[] = [];
  for (const v of chrono(vals)) {
    if (v.invested_cents === null) continue;
    sum += v.invested_cents;
    if (sum !== v.invested_cents) out.push({ v, from: v.invested_cents, to: sum });
  }
  return out;
}
