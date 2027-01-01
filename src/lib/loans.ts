// Mortgage loan entry: draft (field text) <-> loan, and checks.
import type { Deferral, InsuranceBase, Loan, LoanKind, ParsedTable, ScheduleRow } from "./api";
import { amountField, parseEuros } from "./format";

export const LOAN_KIND_LABELS: Record<LoanKind, string> = {
  amortissable: "Prêt bancaire",
  ptz: "Prêt à taux zéro (PTZ)",
  employeur: "Prêt employeur / Action Logement",
  in_fine: "Prêt in fine",
  autre: "Autre prêt",
};

export const DEFERRAL_LABELS: Record<Deferral, string> = {
  aucun: "Aucun",
  partiel: "Partiel",
  total: "Total",
};

export type InsuranceMode = "aucune" | "taux" | "montant";

export interface BorrowerDraft {
  person_id: number | null;
  quota: string;
}

export interface LoanDraft {
  key: number;
  label: string;
  kind: LoanKind;
  amount: string;
  rate: string;
  /** Years, or "300 mois" (300 months). */
  duration: string;
  /** 1st installment (YYYY-MM-DD); empty = one month after purchase. */
  firstDue: string;
  insuranceMode: InsuranceMode;
  insuranceRate: string;
  insuranceMonthly: string;
  insuranceBase: InsuranceBase;
  borrowers: BorrowerDraft[];
  deferral: Deferral;
  deferralMonths: string;
  steps: { months: string; payment: string }[];
  fees: string;
  guarantee: string;
  prepayments: { date: string; amount: string; keep: boolean; penalty: string }[];
  bankSchedule: ScheduleRow[];
  /** "More details" panel open. */
  open: boolean;
}

let nextKey = 1;
/** Loans restored from a draft: new keys, so as never to duplicate one. */
export function rekey(loans: LoanDraft[]): LoanDraft[] {
  return loans.map((l) => ({ ...l, key: nextKey++ }));
}
const field = (c: number | null | undefined) => (c ? amountField(c) : "");
const num = (s: string) => {
  const v = parseFloat(s.replace(/[\s  %]/g, "").replace(",", "."));
  return Number.isFinite(v) ? v : null;
};
const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

export function addMonths(isoDate: string, k: number): string {
  const [y, m, d] = isoDate.split("-").map(Number);
  const target = new Date(y, m - 1 + k, 1);
  const last = new Date(target.getFullYear(), target.getMonth() + 1, 0).getDate();
  target.setDate(Math.min(d, last));
  return iso(target);
}

export function emptyDraft(borrowers: BorrowerDraft[] = []): LoanDraft {
  return {
    key: nextKey++,
    label: "",
    kind: "amortissable",
    amount: "",
    rate: "",
    duration: "20",
    firstDue: "",
    insuranceMode: "aucune",
    insuranceRate: "",
    insuranceMonthly: "",
    insuranceBase: "initial",
    borrowers,
    deferral: "aucun",
    deferralMonths: "",
    steps: [],
    fees: "",
    guarantee: "",
    prepayments: [],
    bankSchedule: [],
    open: false,
  };
}

export function draftFromLoan(l: Loan): LoanDraft {
  const ins = l.insurance;
  const years = l.months / 12;
  return {
    key: nextKey++,
    label: l.label ?? "",
    kind: l.kind ?? "amortissable",
    amount: field(l.amount_cents),
    rate: String(l.rate_pct).replace(".", ","),
    duration: Number.isInteger(years) ? String(years) : `${l.months} mois`,
    firstDue: addMonths(l.start_date, 1),
    insuranceMode: !ins ? "aucune" : ins.monthly_cents !== null && ins.base === "initial" ? "montant" : "taux",
    insuranceRate: ins?.rate_pct ? String(ins.rate_pct).replace(".", ",") : "",
    insuranceMonthly: field(ins?.monthly_cents),
    insuranceBase: ins?.base ?? "initial",
    borrowers: (ins?.borrowers ?? []).map((b) => ({ person_id: b.person_id, quota: String(b.quota_pct).replace(".", ",") })),
    deferral: l.deferral ?? "aucun",
    deferralMonths: l.deferral_months ? String(l.deferral_months) : "",
    steps: (l.steps ?? []).map((s) => ({ months: String(s.months), payment: field(s.payment_cents) })),
    fees: field(l.fees_cents),
    guarantee: field(l.guarantee_cents),
    prepayments: (l.prepayments ?? []).map((p) => ({ date: p.date, amount: field(p.amount_cents), keep: p.keep_payment, penalty: field(p.penalty_cents) })),
    bankSchedule: l.bank_schedule ?? [],
    open: !!(l.deferral !== "aucun" || l.steps?.length || l.fees_cents || l.guarantee_cents || l.prepayments?.length),
  };
}

/** Duration in months: "25", "25 ans", "300 mois". */
export function parseDuration(s: string): number | null {
  const t = s.trim().toLowerCase();
  const v = num(t.replace(/(ans?|mois)$/, ""));
  if (v === null || v <= 0) return null;
  return Math.round(t.endsWith("mois") || v > 50 ? v : v * 12);
}

const cents = (s: string) => (s.trim() ? parseEuros(s) : 0);

/** Loan ready to save, or error message. */
export function loanFromDraft(d: LoanDraft, purchaseDate: string, n = 1): Loan | string {
  const who = d.label.trim() ? `« ${d.label.trim()} »` : n > 1 ? `n° ${n}` : "";
  const err = (m: string) => `Crédit ${who ? who + " " : ""}: ${m}`;
  const amount = parseEuros(d.amount);
  if (amount === null || amount <= 0) return err("montant emprunté invalide.");
  const rate = d.rate.trim() ? num(d.rate) : d.kind === "ptz" ? 0 : null;
  if (rate === null || rate < 0) return err("taux invalide (0 pour un PTZ).");
  const months = parseDuration(d.duration);
  if (months === null) return err("durée invalide.");
  const firstDue = d.firstDue || addMonths(purchaseDate, 1);
  let insurance: Loan["insurance"] = null;
  if (d.insuranceMode !== "aucune") {
    const borrowers = [];
    for (const b of d.borrowers) {
      const q = num(b.quota);
      if (q === null || q < 0 || q > 100) return err("une quotité d'assurance est comprise entre 0 et 100 % par personne.");
      borrowers.push({ person_id: b.person_id, quota_pct: q });
    }
    if (d.insuranceMode === "taux") {
      const r = num(d.insuranceRate);
      if (r === null || r < 0) return err("taux d'assurance invalide.");
      insurance = { rate_pct: r, base: d.insuranceBase, monthly_cents: null, borrowers };
    } else {
      const m = parseEuros(d.insuranceMonthly);
      if (m === null || m < 0) return err("montant mensuel d'assurance invalide.");
      insurance = { rate_pct: 0, base: "initial", monthly_cents: m, borrowers };
    }
  }
  const deferralMonths = d.deferral === "aucun" ? 0 : Math.round(num(d.deferralMonths) ?? -1);
  if (deferralMonths < 0) return err("durée du différé invalide.");
  const steps = [];
  for (const s of d.steps) {
    const m = num(s.months);
    const p = parseEuros(s.payment);
    if (!m || m <= 0 || p === null) return err("palier incomplet (durée en mois et mensualité).");
    steps.push({ months: Math.round(m), payment_cents: p });
  }
  const prepayments = [];
  for (const p of d.prepayments) {
    const a = parseEuros(p.amount);
    const pen = cents(p.penalty);
    if (!p.date || a === null || a <= 0 || pen === null) return err("remboursement anticipé incomplet (date et montant).");
    prepayments.push({ date: p.date, amount_cents: a, keep_payment: p.keep, penalty_cents: pen });
  }
  const fees = cents(d.fees);
  const guarantee = cents(d.guarantee);
  if (fees === null || guarantee === null) return err("frais invalides.");
  return {
    label: d.label.trim(),
    kind: d.kind,
    amount_cents: amount,
    rate_pct: rate,
    months,
    start_date: addMonths(firstDue, -1),
    deferral: deferralMonths ? d.deferral : "aucun",
    deferral_months: deferralMonths,
    steps,
    insurance,
    fees_cents: fees,
    guarantee_cents: guarantee,
    prepayments,
    bank_schedule: d.bankSchedule,
  };
}

/** Warnings (never blocking). */
export function loanWarnings(d: LoanDraft, ctx: { price: number; purchaseDate: string }): Record<string, string> {
  const w: Record<string, string> = {};
  const r = num(d.rate);
  if (d.kind === "ptz" && r) w.rate = "Un PTZ est à 0 % : vérifie le taux.";
  else if (r !== null && d.rate.trim() && d.kind !== "ptz" && (r < 0.1 || r > 10))
    w.rate = r > 10 ? `${r} % ? Tu voulais sans doute écrire ${(r / 10).toLocaleString("fr-FR")} %.` : "Taux très bas : vérifie la saisie (3,2 pour 3,2 %).";
  const m = parseDuration(d.duration);
  if (m !== null && (m < 12 || m > 360)) w.duration = "Durée inhabituelle : les crédits immobiliers durent de 1 à 25 ans, rarement 30.";
  const a = parseEuros(d.amount) ?? 0;
  if (ctx.price > 0 && a > ctx.price * 1.25) w.amount = "Emprunt bien supérieur au prix : vérifie le montant (le capital emprunté, pas le coût total).";
  if (d.firstDue && ctx.purchaseDate && Math.abs(Date.parse(d.firstDue) - Date.parse(ctx.purchaseDate)) > 400 * 86_400_000)
    w.firstDue = "Plus d'un an d'écart avec la date d'achat : rachat de crédit, renégociation ou différé ? Sinon vérifie la date.";
  if (d.insuranceMode === "taux") {
    const ir = num(d.insuranceRate);
    if (ir !== null && d.insuranceRate.trim() && (ir > 1 || ir < 0.03))
      w.insurance = ir > 1 ? "Plus de 1 % par an : c'est peut-être le TAEG ou un montant. Taux usuels : 0,05 % à 0,6 %." : "Taux très bas : vérifie (0,30 pour 0,30 %).";
  }
  if (d.insuranceMode !== "aucune" && d.borrowers.length) {
    const total = d.borrowers.reduce((s, b) => s + (num(b.quota) ?? 0), 0);
    if (total < 100) w.quota = `Quotités : ${total} % au total. Une partie du prêt ne serait pas remboursée en cas de décès (la banque exige au moins 100 %).`;
  }
  // A step below the month's interest: the engine charges the interest anyway.
  const interest = r !== null ? Math.round((a * r) / 1200) : 0;
  const low = d.steps.map((s) => parseEuros(s.payment)).find((p) => p !== null && p < interest);
  if (interest > 0 && low !== undefined)
    w.steps = `Ce palier ne couvre pas les intérêts du début (${(interest / 100).toLocaleString("fr-FR", { maximumFractionDigits: 0 })} € par mois) : Thunes compte au moins les intérêts.`;
  const dm = num(d.deferralMonths);
  if (d.deferral !== "aucun" && dm !== null && m !== null && dm >= m) w.deferral = "Le différé doit être plus court que la durée totale.";
  for (const p of d.prepayments) {
    if (p.date && d.firstDue && p.date < d.firstDue) w.prepay = "Un remboursement anticipé est daté avant la 1re échéance.";
    const pen = parseEuros(p.penalty) ?? 0;
    const max = maxPenalty(d, p.amount);
    if (pen > 0 && d.kind === "ptz") w.prepay = "Un PTZ se rembourse sans indemnités : vérifie le montant des indemnités.";
    else if (pen > 0 && max !== null && pen > max + 100)
      w.prepay = `Indemnités au-dessus du maximum légal (6 mois d'intérêts, soit ${(max / 100).toLocaleString("fr-FR", { maximumFractionDigits: 0 })} € ici, et au plus 3 % du capital restant dû) : vérifie la saisie.`;
  }
  return w;
}

/** Legal cap on early repayment penalties: 6 months of interest
 *  on the repaid sum (the cap of 3 % of the outstanding balance is higher in
 *  almost all cases). In cents, null if it cannot be computed. */
export function maxPenalty(d: LoanDraft, amount: string): number | null {
  const a = parseEuros(amount);
  const r = num(d.rate);
  if (!a || r === null) return null;
  if (d.kind === "ptz" || d.kind === "employeur") return 0;
  return Math.round((a * r) / 100 / 2);
}

/** Readable duration: "300" → "25 ans (300 mois)". */
export function durationLabel(s: string): string {
  const m = parseDuration(s);
  if (m === null) return "";
  const y = Math.floor(m / 12);
  const r = m % 12;
  const years = y ? `${y} an${y > 1 ? "s" : ""}${r ? ` et ${r} mois` : ""}` : `${r} mois`;
  return `${years} (${m} mois)`;
}

/** What importing the schedule will change in the entry, to show it beforehand. */
export function tableChanges(d: LoanDraft, t: ParsedTable, borrowers: BorrowerDraft[]): { label: string; before: string; after: string }[] {
  const after = applyTable(d, t, borrowers);
  const out: { label: string; before: string; after: string }[] = [];
  const eur = (v: string) => (v.trim() ? `${v.trim()} €` : "non saisi");
  const pct = (v: string) => (v.trim() ? `${v.trim()} %` : "non saisi");
  const dur = (v: string) => durationLabel(v) || "non saisie";
  const ins = (x: LoanDraft) =>
    x.insuranceMode === "aucune" ? "aucune" : x.insuranceMode === "montant" ? `${x.insuranceMonthly || "?"} € par mois` : `${x.insuranceRate || "?"} % par assuré`;
  const def = (x: LoanDraft) => (x.deferral === "aucun" ? "aucun" : `${DEFERRAL_LABELS[x.deferral].toLowerCase()}, ${x.deferralMonths || "?"} mois`);
  const same = (a: string, b: string) => (parseEuros(a) ?? a.trim()) === (parseEuros(b) ?? b.trim());
  if (!same(d.amount, after.amount)) out.push({ label: "Montant emprunté", before: eur(d.amount), after: eur(after.amount) });
  if (parseDuration(d.duration) !== parseDuration(after.duration)) out.push({ label: "Durée", before: dur(d.duration), after: dur(after.duration) });
  if (num(d.rate) !== num(after.rate)) out.push({ label: "Taux", before: pct(d.rate), after: pct(after.rate) });
  if ((d.firstDue || "") !== after.firstDue) out.push({ label: "1re échéance", before: d.firstDue || "par défaut", after: after.firstDue });
  if (ins(d) !== ins(after)) out.push({ label: "Assurance", before: ins(d), after: ins(after) });
  if (def(d) !== def(after)) out.push({ label: "Différé", before: def(d), after: def(after) });
  if (d.kind !== after.kind) out.push({ label: "Type", before: LOAN_KIND_LABELS[d.kind], after: LOAN_KIND_LABELS[after.kind] });
  return out;
}

/** Applies to the draft what the bank's schedule reveals. */
export function applyTable(d: LoanDraft, t: ParsedTable, borrowers: BorrowerDraft[], tableHasPrepayments = false): LoanDraft {
  const out: LoanDraft = { ...d, bankSchedule: t.rows, amount: field(t.amount_cents), firstDue: t.first_due };
  out.duration = t.months % 12 === 0 ? String(t.months / 12) : `${t.months} mois`;
  if (t.rate_pct !== null) out.rate = String(t.rate_pct).replace(".", ",");
  if (t.rate_pct === 0 && d.kind === "amortissable") out.kind = "ptz";
  out.deferral = t.deferral;
  out.deferralMonths = t.deferral_months ? String(t.deferral_months) : "";
  if (t.insurance) {
    // the schedule's insurance prevails; we keep the entered coverage shares
    out.insuranceMode = t.insurance.monthly_cents !== null ? "montant" : "taux";
    out.insuranceMonthly = field(t.insurance.monthly_cents);
    out.insuranceRate = t.insurance.rate_pct ? String(t.insurance.rate_pct).replace(".", ",") : "";
    out.insuranceBase = t.insurance.base;
    if (!out.borrowers.length) out.borrowers = borrowers;
  }
  // Schedule issued after an early repayment: it already includes it.
  if (tableHasPrepayments) out.prepayments = d.prepayments.filter((p) => p.date > t.last_due);
  return out;
}
