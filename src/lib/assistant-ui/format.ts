// Value formatting shared by the generated answer components. Amounts go
// through format.ts, so the discreet mode masks them like everywhere else.
import { money, money0 } from "../format";
import { discreet } from "../discreet.svelte";

export type Unit = "eur" | "pct" | "nombre";
export type CellUnit = Unit | "texte";

const num = new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 2 });

/** A value written by the model: euros (not cents), percentages (3.5 = 3,5 %), or a plain number. */
export function formatValue(value: unknown, unit: CellUnit | undefined): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return value == null ? "" : String(value);
  if (unit === "eur") return Math.abs(value) >= 1000 ? money0(Math.round(value * 100)) : money(Math.round(value * 100));
  if (unit === "pct") return `${num.format(value)} %`;
  return num.format(value);
}

/** Short axis label (k€, M€) for charts; masked in discreet mode. */
export function axisLabel(value: number, unit: Unit): string {
  if (unit === "pct") return `${num.format(value)} %`;
  if (unit === "eur") {
    if (discreet.on) return "•••• €";
    const a = Math.abs(value);
    if (a >= 1e6) return `${num.format(value / 1e6)} M€`;
    if (a >= 1e3) return `${num.format(value / 1e3)} k€`;
    return `${num.format(value)} €`;
  }
  return num.format(value);
}
