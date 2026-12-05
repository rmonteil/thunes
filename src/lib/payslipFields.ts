// Champs d'un bulletin de paie à mettre en avant dans le formulaire : ceux qui
// manquent encore. Même règle que le cœur Rust (Payslip::missing_required pour
// les indispensables, Payslip::missing_details pour les facultatifs), recalculée
// ici à chaque frappe pour que le surlignage disparaisse dès que le champ est rempli.
import type { Payslip, PayslipEra } from "./api";

export type PayslipField = keyof Payslip;

/** Indispensables manquants, dans l'ordre du formulaire. */
export function missingRequired(p: Payslip, era: PayslipEra | null): PayslipField[] {
  const withholding = era?.withholding ?? true;
  const out: PayslipField[] = [];
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(p.month)) out.push("month");
  if (!p.employer.trim()) out.push("employer");
  if (!p.gross_cents || p.gross_cents <= 0) out.push("gross_cents");
  if (withholding && (!p.net_before_tax_cents || p.net_before_tax_cents <= 0)) out.push("net_before_tax_cents");
  if (!p.net_taxable_cents || p.net_taxable_cents <= 0) out.push("net_taxable_cents");
  if (withholding && p.tax_cents === null && p.tax_rate === null) out.push("tax_cents");
  if (!p.net_paid_cents || p.net_paid_cents <= 0) out.push("net_paid_cents");
  return out;
}

/** Détails facultatifs que le bulletin de l'époque devrait porter (mutuelle, coût employeur). */
export function missingDetails(p: Payslip, era: PayslipEra | null): PayslipField[] {
  if (!era) return [];
  const out: PayslipField[] = [];
  if (era.health_mandatory && p.health_cents === null) out.push("health_cents");
  if (era.clarified && p.employer_cost_cents === null) out.push("employer_cost_cents");
  return out;
}
