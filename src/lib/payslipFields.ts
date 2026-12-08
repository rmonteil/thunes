// Payslip fields to highlight in the form: those still
// missing. Same rule as the Rust core (Payslip::missing_required for the
// required ones, Payslip::missing_details for the optional ones), recomputed
// here on every keystroke so the highlight disappears as soon as the field is filled.
import type { Payslip, PayslipEra } from "./api";

export type PayslipField = keyof Payslip;

/** Missing required fields, in form order. */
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

/** Optional details the payslip of that era should carry (mutuelle/health insurance, employer cost). */
export function missingDetails(p: Payslip, era: PayslipEra | null): PayslipField[] {
  if (!era) return [];
  const out: PayslipField[] = [];
  if (era.health_mandatory && p.health_cents === null) out.push("health_cents");
  if (era.clarified && p.employer_cost_cents === null) out.push("employer_cost_cents");
  return out;
}
