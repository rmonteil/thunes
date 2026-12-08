import type { Valuation } from "./api";

/** Source of rows whose value is estimated by Thunes (contribution with no known value). */
export const ESTIMATED_SOURCE = "versement";

export const isEstimated = (v: Pick<Valuation, "source">) => v.source === ESTIMATED_SOURCE;

/** Rows sorted from oldest to newest (the API returns them the other way round). */
const chrono = (vals: Valuation[]) => [...vals].sort((a, b) => a.date.localeCompare(b.date));

/** Known total contributed at a date (last filled-in row up to it), or null. */
export function investedAt(vals: Valuation[], date: string, excludeId?: number): number | null {
  let out: number | null = null;
  for (const v of chrono(vals)) {
    if (v.date > date) break;
    if (v.id !== excludeId && v.invested_cents !== null) out = v.invested_cents;
  }
  return out;
}

/** Neighbouring rows (before / after `date`) that have a total contributed. */
export function investedNeighbours(vals: Valuation[], date: string, excludeId?: number) {
  const rows = chrono(vals).filter((v) => v.id !== excludeId && v.invested_cents !== null);
  const pick = (v: Valuation | undefined) => (v ? { date: v.date, invested: v.invested_cents! } : null);
  return {
    before: pick(rows.filter((v) => v.date < date).at(-1)),
    after: pick(rows.find((v) => v.date > date)),
  };
}

/** First drop in the total contributed, a sign that a single day's contribution was entered instead of the running total. */
export function firstDrop(vals: Valuation[]): { before: Valuation; at: Valuation } | null {
  const rows = chrono(vals).filter((v) => v.invested_cents !== null);
  for (let i = 1; i < rows.length; i++) if (rows[i].invested_cents! < rows[i - 1].invested_cents!) return { before: rows[i - 1], at: rows[i] };
  return null;
}

/** What summing up the contributions would give, for the rows that change. */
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
