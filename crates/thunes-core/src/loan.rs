//! Mortgage: full amortization schedule.
//!
//! Each instalment breaks down into principal (which builds wealth: the debt goes
//! down), interest and insurance (costs, like rent). Early in the loan, interest and
//! insurance weigh heavily and little principal is repaid: the outstanding principal
//! therefore follows a curve, not a straight line.
//!
//! Handles: partial or total deferral, payment steps, interest-only (in fine) loans,
//! insurance on the initial or outstanding principal with a coverage quota per
//! borrower, arrangement and guarantee fees, early repayments, and the amortization
//! schedule supplied by the bank (which is then authoritative).

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;

/// Kind of loan: only changes the computation for an in fine loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoanKind {
    /// Standard bank loan, constant monthly payments.
    #[default]
    #[serde(rename = "amortissable")]
    Amortizing,
    /// Zero-interest loan (prêt à taux zéro, often with a deferral).
    Ptz,
    /// Employer / Action Logement loan (reduced rate).
    #[serde(rename = "employeur")]
    Employer,
    /// Interest only each month, principal repaid in one go at the end.
    InFine,
    #[serde(rename = "autre")]
    Other,
}

/// Amortization deferral at the start of the loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Deferral {
    #[default]
    #[serde(rename = "aucun")]
    None,
    /// Interest (and insurance) is paid, not principal.
    #[serde(rename = "partiel")]
    Partial,
    /// Nothing is paid (except insurance): interest is added to the principal owed.
    Total,
}

/// Calculation basis of the borrower insurance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InsuranceBase {
    /// Fixed amount over the whole loan (often the banks' group contracts).
    #[default]
    Initial,
    /// Computed on the outstanding principal: decreases over time (delegated insurance).
    #[serde(rename = "restant")]
    Remaining,
}

/// Insured borrower and their quota (share of the loan covered in case of death).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Borrower {
    pub person_id: Option<i64>,
    /// 50 to 100% per person; 200% in total = each covered at 100%.
    pub quota_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Insurance {
    /// Annual rate per insured, in % (e.g. 0.34). Ignored if `monthly_cents` is given.
    #[serde(default)]
    pub rate_pct: f64,
    #[serde(default)]
    pub base: InsuranceBase,
    /// Total monthly premium (all insured), if known. Applies to insurance on the
    /// initial principal.
    #[serde(default)]
    pub monthly_cents: Option<Cents>,
    /// Empty = a single insured at 100%.
    #[serde(default)]
    pub borrowers: Vec<Borrower>,
}

impl Insurance {
    /// Sum of the quotas (1.0 = 100%).
    pub fn total_quota(&self) -> f64 {
        if self.borrowers.is_empty() {
            1.0
        } else {
            self.borrowers.iter().map(|b| b.quota_pct).sum::<f64>() / 100.0
        }
    }

    fn monthly(&self, initial: Cents, remaining: Cents) -> Cents {
        if remaining <= 0 {
            return 0;
        }
        if let (Some(m), InsuranceBase::Initial) = (self.monthly_cents, self.base) {
            return m;
        }
        let base = match self.base {
            InsuranceBase::Initial => initial,
            InsuranceBase::Remaining => remaining,
        };
        (base as f64 * self.rate_pct / 1200.0 * self.total_quota()).round() as Cents
    }
}

/// Step: monthly payment (excluding insurance) fixed for a number of months.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoanStep {
    pub months: u32,
    pub payment_cents: Cents,
}

/// Early repayment, partial or total.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prepayment {
    pub date: NaiveDate,
    pub amount_cents: Cents,
    /// true: keep the monthly payment and the loan ends earlier (the cheapest
    /// option); false: keep the term and the monthly payment goes down.
    #[serde(default = "yes")]
    pub keep_payment: bool,
    /// Early repayment penalties paid.
    #[serde(default)]
    pub penalty_cents: Cents,
}

fn yes() -> bool {
    true
}

/// One row of the amortization schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub date: NaiveDate,
    /// Monthly payment excluding insurance = principal + interest paid.
    pub payment_cents: Cents,
    /// Principal repaid (negative during total deferral: interest is added).
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    #[serde(default)]
    pub insurance_cents: Cents,
    /// Early repayment made this month.
    #[serde(default)]
    pub prepaid_cents: Cents,
    #[serde(default)]
    pub penalty_cents: Cents,
    /// Outstanding principal after the instalment.
    pub remaining_cents: Cents,
}

/// Loan on a property. Fields added in v0.19 all have a default value: an old loan
/// (amount, rate, term, start) deserializes as is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: LoanKind,
    pub amount_cents: Cents,
    /// Nominal annual rate in %, e.g. 3.45.
    pub rate_pct: f64,
    /// Total term, deferral included.
    pub months: u32,
    /// Disbursement date; the first instalment falls one month later.
    pub start_date: NaiveDate,
    #[serde(default)]
    pub deferral: Deferral,
    #[serde(default)]
    pub deferral_months: u32,
    /// Steps after any deferral; the rest is computed to finish on time.
    #[serde(default)]
    pub steps: Vec<LoanStep>,
    #[serde(default)]
    pub insurance: Option<Insurance>,
    /// Arrangement and brokerage fees.
    #[serde(default)]
    pub fees_cents: Cents,
    /// Guarantee (Crédit Logement…) or mortgage charge.
    #[serde(default)]
    pub guarantee_cents: Cents,
    #[serde(default)]
    pub prepayments: Vec<Prepayment>,
    /// Amortization schedule imported from the bank: it is authoritative until the
    /// first early repayment entered after it.
    #[serde(default)]
    pub bank_schedule: Vec<ScheduleRow>,
}

/// Constant monthly payment of an amortizing loan.
pub fn annuity(balance: Cents, monthly_rate: f64, months: u32) -> Cents {
    if months == 0 {
        return balance.max(0);
    }
    let p = balance as f64;
    let n = months as f64;
    let m = if monthly_rate == 0.0 {
        p / n
    } else {
        p * monthly_rate / (1.0 - (1.0 + monthly_rate).powf(-n))
    };
    m.round() as Cents
}

fn add_months(d: NaiveDate, k: u32) -> NaiveDate {
    d.checked_add_months(Months::new(k)).unwrap_or(d)
}

/// Amounts for one month, all loans combined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct LoanMonth {
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
}

impl LoanMonth {
    /// What leaves the account: principal + interest + insurance.
    pub fn total_cents(&self) -> Cents {
        self.principal_cents + self.interest_cents + self.insurance_cents
    }

    /// Interest and insurance: the money that doesn't come back.
    pub fn cost_cents(&self) -> Cents {
        self.interest_cents + self.insurance_cents
    }

    pub fn scaled(self, w: f64) -> Self {
        let s = |c: Cents| (c as f64 * w).round() as Cents;
        Self {
            principal_cents: s(self.principal_cents),
            interest_cents: s(self.interest_cents),
            insurance_cents: s(self.insurance_cents),
        }
    }

    pub fn add(&mut self, o: Self) {
        self.principal_cents += o.principal_cents;
        self.interest_cents += o.interest_cents;
        self.insurance_cents += o.insurance_cents;
    }
}

impl Loan {
    /// Simple amortizing loan (no insurance or options).
    pub fn simple(amount_cents: Cents, rate_pct: f64, months: u32, start_date: NaiveDate) -> Self {
        Self {
            label: String::new(),
            kind: LoanKind::Amortizing,
            amount_cents,
            rate_pct,
            months,
            start_date,
            deferral: Deferral::None,
            deferral_months: 0,
            steps: vec![],
            insurance: None,
            fees_cents: 0,
            guarantee_cents: 0,
            prepayments: vec![],
            bank_schedule: vec![],
        }
    }

    fn monthly_rate(&self) -> f64 {
        self.rate_pct / 100.0 / 12.0
    }

    fn deferral_len(&self) -> u32 {
        if self.deferral == Deferral::None {
            0
        } else {
            self.deferral_months.min(self.months.saturating_sub(1))
        }
    }

    fn insurance_at(&self, remaining: Cents) -> Cents {
        self.insurance
            .as_ref()
            .map_or(0, |i| i.monthly(self.amount_cents, remaining))
    }

    /// Does the bank's schedule include insurance?
    fn bank_has_insurance(&self) -> bool {
        self.bank_schedule.iter().any(|r| r.insurance_cents != 0)
    }

    /// Full amortization schedule, instalment by instalment.
    pub fn schedule(&self) -> Vec<ScheduleRow> {
        let bank = &self.bank_schedule;
        let n = if bank.is_empty() {
            self.months
        } else {
            bank.len() as u32
        };
        let r = self.monthly_rate();
        let deferral = self.deferral_len();
        let mut prepays: Vec<&Prepayment> = self
            .prepayments
            .iter()
            .filter(|p| p.amount_cents > 0)
            .collect();
        prepays.sort_by_key(|p| p.date);
        let mut next_prepay = 0;
        let bank_insurance = self.bank_has_insurance();

        let mut balance = self.amount_cents;
        let mut payment: Option<Cents> = None;
        let mut phase = usize::MAX;
        let mut diverged = false;
        // Total deferral: interest only earns interest once due for a whole year
        // (art. 1343-2 of the Code civil), so it is computed on this balance,
        // refreshed every twelve months.
        let mut capitalized: Option<Cents> = None;
        let mut previous = self.start_date;
        let mut rows = Vec::with_capacity(n as usize);
        for k in 1..=n {
            if balance <= 0 {
                break;
            }
            let before = balance;
            let mut row = if let (false, Some(b)) = (diverged, bank.get(k as usize - 1)) {
                let mut row = b.clone();
                if !bank_insurance {
                    row.insurance_cents = self.insurance_at(before);
                }
                payment = Some(b.payment_cents);
                balance = b.remaining_cents;
                row
            } else {
                let date = add_months(self.start_date, k);
                let base = if k <= deferral && self.deferral == Deferral::Total {
                    if (k - 1) % 12 == 0 {
                        capitalized = Some(balance);
                    }
                    *capitalized.get_or_insert(balance)
                } else {
                    balance
                };
                let interest = (base as f64 * r).round() as Cents;
                let left = n - k + 1;
                // Current phase: 0 = deferral, 1..=steps, then free amortization.
                let (this_phase, step_payment) = if k <= deferral {
                    (0, None)
                } else {
                    let mut at = deferral;
                    let mut found = (self.steps.len() + 1, None);
                    for (i, s) in self.steps.iter().enumerate() {
                        if k <= at + s.months {
                            found = (i + 1, Some(s.payment_cents));
                            break;
                        }
                        at += s.months;
                    }
                    found
                };
                if this_phase != phase {
                    // After an early repayment on the bank's schedule, the bank's monthly
                    // payment carries on (if it was kept).
                    let inherited =
                        phase == usize::MAX && payment.is_some() && step_payment.is_none();
                    phase = this_phase;
                    if !inherited {
                        payment = None;
                    }
                }
                let (principal, paid_interest) = if k <= deferral {
                    match self.deferral {
                        Deferral::Total => (-interest, 0),
                        _ => (0, interest),
                    }
                } else if self.kind == LoanKind::InFine {
                    (if k == n { balance } else { 0 }, interest)
                } else {
                    let p = step_payment.unwrap_or_else(|| {
                        *payment.get_or_insert_with(|| annuity(balance, r, left))
                    });
                    let principal = if k == n {
                        balance
                    } else {
                        (p - interest).clamp(0, balance)
                    };
                    (principal, interest)
                };
                balance -= principal;
                ScheduleRow {
                    date,
                    payment_cents: principal + paid_interest,
                    principal_cents: principal,
                    interest_cents: interest,
                    insurance_cents: self.insurance_at(before),
                    prepaid_cents: 0,
                    penalty_cents: 0,
                    remaining_cents: balance,
                }
            };
            // The repaid amount stops bearing interest on the day it is repaid,
            // not at the next instalment.
            let due: Vec<&Prepayment> = prepays[next_prepay..]
                .iter()
                .copied()
                .take_while(|p| p.date <= row.date)
                .collect();
            let period = (row.date - previous).num_days().max(1) as f64;
            let mut open = before;
            let mut unearned = 0.0;
            for p in due {
                let amount = p.amount_cents.min(open);
                open -= amount;
                let days = (row.date - p.date).num_days() as f64;
                unearned += amount as f64 * r * (days / period).clamp(0.0, 1.0);
            }
            let unearned = (unearned.round() as Cents).min(row.interest_cents);
            if unearned > 0 {
                row.interest_cents -= unearned;
                if row.principal_cents < 0 {
                    // added to the principal, so added a little less
                    row.principal_cents += unearned;
                    balance -= unearned;
                } else if row.principal_cents > 0 && balance > 0 {
                    // same instalment, more principal in it
                    let more = unearned.min(balance);
                    row.principal_cents += more;
                    row.payment_cents -= unearned - more;
                    balance -= more;
                } else {
                    row.payment_cents -= unearned;
                }
                row.remaining_cents = balance;
            }
            previous = row.date;
            // Total deferral: interest is not paid but added to the principal.
            if row.principal_cents < 0 {
                row.payment_cents = 0;
            }
            while let Some(p) = prepays.get(next_prepay).filter(|p| p.date <= row.date) {
                let amount = p.amount_cents.min(balance);
                balance -= amount;
                capitalized = capitalized.map(|c| (c - amount).max(0));
                row.prepaid_cents += amount;
                row.penalty_cents += p.penalty_cents;
                row.remaining_cents = balance;
                if !p.keep_payment {
                    payment = None;
                }
                diverged = true;
                next_prepay += 1;
            }
            rows.push(row);
        }
        rows
    }

    /// Current row at a date: the last past instalment.
    pub(crate) fn row_at(rows: &[ScheduleRow], date: NaiveDate) -> Option<&ScheduleRow> {
        let idx = rows.partition_point(|r| r.date <= date);
        idx.checked_sub(1).map(|i| &rows[i])
    }

    /// Outstanding principal at a date (0 before disbursement and after the last instalment).
    pub fn remaining_cents(&self, date: NaiveDate) -> Cents {
        if date < self.start_date {
            return 0;
        }
        self.curve().remaining_cents(date)
    }

    /// Schedule computed once, to read the outstanding principal at many dates
    /// (net worth history: one point per month of the loan) without recomputing the
    /// whole schedule for each date.
    pub fn curve(&self) -> RemainingCurve {
        RemainingCurve {
            start: self.start_date,
            amount_cents: self.amount_cents,
            rows: self.schedule(),
        }
    }

    /// Instalment for the month of `date` (the next one if repayment hasn't started
    /// yet, nothing if the loan is over).
    pub fn month_at(&self, date: NaiveDate) -> LoanMonth {
        let rows = self.schedule();
        let idx = rows.partition_point(|r| r.date <= date);
        let row = match idx {
            0 => rows.first(),
            i if i == rows.len() => rows.last().filter(|r| add_months(r.date, 1) > date),
            i => Some(&rows[i - 1]),
        };
        row.map_or_else(LoanMonth::default, |r| LoanMonth {
            principal_cents: r.principal_cents.max(0),
            interest_cents: r.payment_cents - r.principal_cents.max(0),
            insurance_cents: r.insurance_cents,
        })
    }

    /// While repayment is deferred at `date`: when the full instalments start, and
    /// how much they will be. Lenders count this future charge today.
    pub fn after_deferral(&self, date: NaiveDate) -> Option<(NaiveDate, LoanMonth)> {
        let n = self.deferral_len() as usize;
        if n == 0 {
            return None;
        }
        let rows = self.schedule();
        let first = rows.get(n).filter(|r| r.date > date)?;
        let month = self.month_at(first.date);
        (month.total_cents() > self.month_at(date).total_cents()).then_some((first.date, month))
    }

    /// Current monthly payment excluding insurance (compatibility: first amortizing
    /// instalment if the loan hasn't started).
    pub fn payment_cents(&self) -> Cents {
        let rows = self.schedule();
        rows.get(self.deferral_len() as usize)
            .or(rows.last())
            .map_or(0, |r| r.payment_cents)
    }

    /// Date of the last instalment.
    pub fn end_date(&self) -> NaiveDate {
        self.schedule().last().map_or(self.start_date, |r| r.date)
    }

    /// Total interest cost over the whole term.
    pub fn total_interest_cents(&self) -> Cents {
        self.schedule().iter().map(|r| r.interest_cents).sum()
    }

    /// Annual percentage rate (TAEG): interest, insurance and fees included. It is
    /// the rate of the offer, which assumes the contract runs to its term: an
    /// early repayment doesn't change it.
    pub fn taeg(&self) -> Option<f64> {
        let rows = Loan {
            prepayments: vec![],
            ..self.clone()
        }
        .schedule();
        let received = (self.amount_cents - self.fees_cents - self.guarantee_cents) as f64;
        if rows.is_empty() || received <= 0.0 {
            return None;
        }
        let month_index = |d: NaiveDate| {
            ((d.year() - self.start_date.year()) * 12 + d.month() as i32
                - self.start_date.month() as i32)
                .max(0) as f64
        };
        let flows: Vec<(f64, f64)> = rows
            .iter()
            .map(|r| {
                (
                    month_index(r.date),
                    (r.payment_cents + r.insurance_cents + r.prepaid_cents + r.penalty_cents)
                        as f64,
                )
            })
            .collect();
        let npv = |m: f64| {
            received
                - flows
                    .iter()
                    .map(|(t, f)| f / (1.0 + m).powf(*t))
                    .sum::<f64>()
        };
        // Zero costs: zero APR.
        if npv(0.0) >= 0.0 {
            return Some(0.0);
        }
        let (mut lo, mut hi) = (0.0, 0.05);
        if npv(hi) < 0.0 {
            return None;
        }
        for _ in 0..80 {
            let mid = (lo + hi) / 2.0;
            if npv(mid) < 0.0 { lo = mid } else { hi = mid }
        }
        Some(((1.0 + lo).powi(12) - 1.0) * 100.0)
    }
}

/// Blocking checks on a loan (warnings live in the UI).
pub fn validate(l: &Loan) -> crate::error::Result<()> {
    let invalid = |m: &str| {
        Err(crate::error::Error::Invalid(format!(
            "crédit{} : {m}",
            if l.label.is_empty() {
                String::new()
            } else {
                format!(" « {} »", l.label)
            }
        )))
    };
    if l.amount_cents <= 0 || l.months == 0 || l.months > 600 {
        return invalid("montant et durée doivent être renseignés (durée ≤ 50 ans)");
    }
    if !(0.0..30.0).contains(&l.rate_pct) {
        return invalid("taux invalide");
    }
    if l.deferral != Deferral::None && l.deferral_months >= l.months {
        return invalid("le différé doit être plus court que la durée du prêt");
    }
    if l.steps.iter().any(|s| s.months == 0 || s.payment_cents < 0) {
        return invalid("palier invalide");
    }
    if [l.fees_cents, l.guarantee_cents].iter().any(|c| *c < 0)
        || l.prepayments
            .iter()
            .any(|p| p.amount_cents < 0 || p.penalty_cents < 0)
    {
        return invalid("montants négatifs");
    }
    if let Some(i) = &l.insurance {
        if !(0.0..5.0).contains(&i.rate_pct) || i.monthly_cents.is_some_and(|m| m < 0) {
            return invalid("assurance invalide");
        }
        if i.borrowers
            .iter()
            .any(|b| !(0.0..=100.0).contains(&b.quota_pct))
        {
            return invalid("une quotité d'assurance est comprise entre 0 et 100 % par personne");
        }
    }
    Ok(())
}

/// Totals for one year of the schedule.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YearRow {
    pub year: i32,
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
    pub prepaid_cents: Cents,
    pub remaining_cents: Cents,
}

/// A borrower's death cover today.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    pub person_id: Option<i64>,
    pub quota_pct: f64,
    /// Principal the insurance would repay in case of death today.
    pub covered_cents: Cents,
}

/// Everything a loan's detail view shows (amounts for the whole loan).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoanSummary {
    pub index: usize,
    pub label: String,
    pub kind: LoanKind,
    pub amount_cents: Cents,
    pub rate_pct: f64,
    pub remaining_cents: Cents,
    /// Instalment for the current month.
    pub month: LoanMonth,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// Already paid since the start.
    pub paid_principal_cents: Cents,
    pub paid_interest_cents: Cents,
    pub paid_insurance_cents: Cents,
    pub total_interest_cents: Cents,
    pub total_insurance_cents: Cents,
    /// Arrangement fees, guarantee and early repayment penalties.
    pub fees_cents: Cents,
    /// Interest + insurance + fees: what the loan costs in total.
    pub total_cost_cents: Cents,
    pub taeg: Option<f64>,
    pub from_bank: bool,
    pub payments_left: u32,
    pub coverage: Vec<Coverage>,
    /// Insurance computed on the borrowed principal: equivalent annual rate per
    /// insured, to flag that switching (loi Lemoine) could cost less.
    pub insurance_initial_rate_pct: Option<f64>,
    pub by_year: Vec<YearRow>,
    pub rows: Vec<ScheduleRow>,
}

/// "What if I repaid €X now?"
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrepaySimulation {
    pub interest_saved_cents: Cents,
    pub insurance_saved_cents: Cents,
    /// Maximum penalties (6 months of interest, at most 3% of the outstanding balance).
    pub penalty_cents: Cents,
    pub end_date: NaiveDate,
    pub new_end_date: NaiveDate,
    pub payment_cents: Cents,
    pub new_payment_cents: Cents,
}

/// Simulates an early repayment at a date, with the same engine as everything else.
pub fn simulate_prepayment(
    loan: &Loan,
    date: NaiveDate,
    amount_cents: Cents,
    keep_payment: bool,
) -> PrepaySimulation {
    let before = loan.schedule();
    let remaining = loan.remaining_cents(date);
    let amount = amount_cents.clamp(0, remaining);
    let penalty = if matches!(loan.kind, LoanKind::Ptz | LoanKind::Employer) {
        0
    } else {
        ((amount as f64 * loan.rate_pct / 100.0 / 2.0).min(remaining as f64 * 0.03)).round()
            as Cents
    };
    let mut l = loan.clone();
    l.prepayments.push(Prepayment {
        date,
        amount_cents: amount,
        keep_payment,
        penalty_cents: 0,
    });
    let after = l.schedule();
    let sum = |rows: &[ScheduleRow], f: fn(&ScheduleRow) -> Cents| {
        rows.iter().filter(|r| r.date > date).map(f).sum::<Cents>()
    };
    let next = |rows: &[ScheduleRow]| {
        rows.iter()
            .find(|r| r.date > date && r.remaining_cents >= 0)
            .map_or(0, |r| r.payment_cents + r.insurance_cents)
    };
    let later = |rows: &[ScheduleRow]| {
        rows.iter()
            .filter(|r| r.date > date)
            .nth(1)
            .map_or(0, |r| r.payment_cents + r.insurance_cents)
    };
    PrepaySimulation {
        interest_saved_cents: sum(&before, |r| r.interest_cents)
            - sum(&after, |r| r.interest_cents),
        insurance_saved_cents: sum(&before, |r| r.insurance_cents)
            - sum(&after, |r| r.insurance_cents),
        penalty_cents: penalty,
        end_date: before.last().map_or(loan.start_date, |r| r.date),
        new_end_date: after
            .iter()
            .rev()
            .find(|r| r.payment_cents > 0 || r.prepaid_cents > 0)
            .map_or(loan.start_date, |r| r.date),
        payment_cents: next(&before),
        new_payment_cents: if keep_payment {
            next(&before)
        } else {
            later(&after)
        },
    }
}

pub fn summary(index: usize, loan: &Loan, today: NaiveDate) -> LoanSummary {
    let rows = loan.schedule();
    let past: Vec<&ScheduleRow> = rows.iter().filter(|r| r.date <= today).collect();
    let sum =
        |f: fn(&ScheduleRow) -> Cents, rs: &[&ScheduleRow]| rs.iter().map(|r| f(r)).sum::<Cents>();
    let all: Vec<&ScheduleRow> = rows.iter().collect();
    let remaining = loan.remaining_cents(today);
    let fees = loan.fees_cents + loan.guarantee_cents + sum(|r| r.penalty_cents, &all);
    let total_interest = sum(|r| r.interest_cents, &all);
    let total_insurance = sum(|r| r.insurance_cents, &all);
    let mut by_year: Vec<YearRow> = vec![];
    for r in &rows {
        let y = r.date.year();
        if by_year.last().is_none_or(|l| l.year != y) {
            by_year.push(YearRow {
                year: y,
                principal_cents: 0,
                interest_cents: 0,
                insurance_cents: 0,
                prepaid_cents: 0,
                remaining_cents: 0,
            });
        }
        let l = by_year.last_mut().expect("year");
        l.principal_cents += r.principal_cents;
        l.interest_cents += r.interest_cents;
        l.insurance_cents += r.insurance_cents;
        l.prepaid_cents += r.prepaid_cents;
        l.remaining_cents = r.remaining_cents;
    }
    let coverage = loan
        .insurance
        .as_ref()
        .map(|i| {
            let borrowers = if i.borrowers.is_empty() {
                vec![Borrower {
                    person_id: None,
                    quota_pct: 100.0,
                }]
            } else {
                i.borrowers.clone()
            };
            borrowers
                .into_iter()
                .map(|b| Coverage {
                    person_id: b.person_id,
                    quota_pct: b.quota_pct,
                    covered_cents: (remaining as f64 * (b.quota_pct / 100.0).min(1.0)).round()
                        as Cents,
                })
                .collect()
        })
        .unwrap_or_default();
    let insurance_initial_rate_pct = loan
        .insurance
        .as_ref()
        .filter(|i| i.base == InsuranceBase::Initial && loan.amount_cents > 0)
        .map(|i| match i.monthly_cents {
            Some(m) => {
                m as f64 * 12.0 / loan.amount_cents as f64 * 100.0 / i.total_quota().max(0.01)
            }
            None => i.rate_pct,
        });
    LoanSummary {
        index,
        label: loan.label.clone(),
        kind: loan.kind,
        amount_cents: loan.amount_cents,
        rate_pct: loan.rate_pct,
        remaining_cents: remaining,
        month: loan.month_at(today),
        start_date: loan.start_date,
        end_date: rows.last().map_or(loan.start_date, |r| r.date),
        // total deferral: interest is added to the principal, nothing is repaid yet
        paid_principal_cents: (loan.amount_cents - remaining).max(0),
        paid_interest_cents: sum(|r| r.payment_cents - r.principal_cents.max(0), &past),
        paid_insurance_cents: sum(|r| r.insurance_cents, &past),
        total_interest_cents: total_interest,
        total_insurance_cents: total_insurance,
        fees_cents: fees,
        total_cost_cents: total_interest + total_insurance + fees,
        taeg: loan.taeg(),
        from_bank: !loan.bank_schedule.is_empty(),
        payments_left: (rows.len() - past.len()) as u32,
        coverage,
        insurance_initial_rate_pct,
        by_year,
        rows,
    }
}

/// Outstanding principal of a loan, with the amortization schedule already computed (see `Loan::curve`).
#[derive(Debug, Clone)]
pub struct RemainingCurve {
    start: NaiveDate,
    amount_cents: Cents,
    rows: Vec<ScheduleRow>,
}

impl RemainingCurve {
    /// Same result as `Loan::remaining_cents`.
    pub fn remaining_cents(&self, date: NaiveDate) -> Cents {
        if date < self.start {
            return 0;
        }
        Loan::row_at(&self.rows, date)
            .map_or(self.amount_cents, |r| r.remaining_cents)
            .max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn classic_schedule_starts_with_interest() {
        let l = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        let rows = l.schedule();
        assert_eq!(rows.len(), 240);
        // standard monthly payment: €1,109.20
        assert_eq!(rows[0].payment_cents, 1_109_20);
        // 1st instalment: €500 interest, €609.20 principal
        assert_eq!(rows[0].interest_cents, 500_00);
        assert_eq!(rows[0].principal_cents, 609_20);
        // the last one pays off the loan
        assert_eq!(rows[239].remaining_cents, 0);
        let paid: Cents = rows.iter().map(|r| r.principal_cents).sum();
        assert_eq!(paid, 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-01-01")), 0);
        assert_eq!(l.remaining_cents(d("2020-01-15")), 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-02-14")), 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-02-15")), 200_000_00 - 609_20);
        let r = l.remaining_cents(d("2030-01-15"));
        assert!((r - 114_880_00).abs() < 100_00, "{r}");
        assert_eq!(l.remaining_cents(d("2040-01-15")), 0);
        assert_eq!(l.payment_cents(), 1_109_20);
    }

    #[test]
    fn insurance_on_initial_or_remaining_capital() {
        let mut l = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        l.insurance = Some(Insurance {
            rate_pct: 0.30,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![
                Borrower {
                    person_id: Some(1),
                    quota_pct: 100.0,
                },
                Borrower {
                    person_id: Some(2),
                    quota_pct: 100.0,
                },
            ],
        });
        let rows = l.schedule();
        // 0.30% × 200,000 / 12 × 2 insured = €100 per month, constant
        assert!(rows.iter().all(|r| r.insurance_cents == 100_00));
        let m = l.month_at(d("2020-03-01"));
        assert_eq!(m.total_cents(), 1_209_20);
        l.insurance.as_mut().unwrap().base = InsuranceBase::Remaining;
        let rows = l.schedule();
        assert_eq!(rows[0].insurance_cents, 100_00);
        assert!(rows[200].insurance_cents < 30_00);
        let s = summary(0, &l, d("2020-03-20"));
        assert_eq!(s.coverage[0].covered_cents, s.remaining_cents);
        assert!(s.taeg.unwrap() > 3.0);
    }

    #[test]
    fn deferral_partial_and_total() {
        let mut l = Loan::simple(100_000_00, 0.0, 120, d("2024-01-01"));
        l.kind = LoanKind::Ptz;
        l.deferral = Deferral::Total;
        l.deferral_months = 60;
        let rows = l.schedule();
        assert!(
            rows[..60]
                .iter()
                .all(|r| r.payment_cents == 0 && r.remaining_cents == 100_000_00)
        );
        assert_eq!(rows[60].payment_cents, 1_666_67);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);

        let mut l = Loan::simple(100_000_00, 2.4, 120, d("2024-01-01"));
        l.deferral = Deferral::Total;
        l.deferral_months = 12;
        let rows = l.schedule();
        // interest is added to the principal
        assert_eq!(rows[0].remaining_cents, 100_200_00);
        assert_eq!(rows[0].payment_cents, 0);
        assert!(rows[11].remaining_cents > 102_000_00);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
        assert_eq!(l.month_at(d("2024-03-01")).principal_cents, 0);

        l.deferral = Deferral::Partial;
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 200_00);
        assert_eq!(rows[11].remaining_cents, 100_000_00);
        assert_eq!(rows.len(), 120);
    }

    #[test]
    fn steps_then_annuity() {
        let mut l = Loan::simple(100_000_00, 3.0, 120, d("2024-01-01"));
        l.steps = vec![LoanStep {
            months: 24,
            payment_cents: 500_00,
        }];
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 500_00);
        assert_eq!(rows[23].payment_cents, 500_00);
        assert!(rows[24].payment_cents > 1_000_00);
        assert_eq!(rows.len(), 120);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn in_fine() {
        let mut l = Loan::simple(50_000_00, 4.0, 24, d("2024-01-01"));
        l.kind = LoanKind::InFine;
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 166_67);
        assert_eq!(rows[22].remaining_cents, 50_000_00);
        assert_eq!(rows[23].principal_cents, 50_000_00);
    }

    #[test]
    fn taeg_ignores_early_repayments() {
        // Audit of 2027-01-01, point C1: 4.20 %, and still 4.20 % afterwards.
        let mut l = Loan::simple(200_000_00, 3.5, 300, d("2026-01-05"));
        l.fees_cents = 3_400_00;
        l.insurance = Some(Insurance {
            rate_pct: 0.30,
            ..Default::default()
        });
        let offer = l.taeg().unwrap();
        assert!((offer - 4.20).abs() < 0.01, "{offer}");
        l.prepayments.push(Prepayment {
            date: d("2028-03-10"),
            amount_cents: 50_000_00,
            keep_payment: true,
            penalty_cents: 875_00,
        });
        assert_eq!(l.taeg(), Some(offer));
    }

    #[test]
    fn total_deferral_capitalizes_once_a_year() {
        // Point C2.
        let mut l = Loan::simple(100_000_00, 2.4, 240, d("2026-01-05"));
        l.deferral = Deferral::Total;
        l.deferral_months = 24;
        let rows = l.schedule();
        assert_eq!(rows[11].remaining_cents, 102_400_00);
        assert_eq!(rows[23].remaining_cents, 104_857_60);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn early_repayment_stops_interest_that_day() {
        // Point C3: €30,000 repaid on 16/01 on a 3 % loan, next instalment 15/02.
        let mut l = Loan::simple(200_000_00, 3.0, 240, d("2026-12-15"));
        let plain = l.schedule();
        l.prepayments.push(Prepayment {
            date: d("2027-01-16"),
            amount_cents: 30_000_00,
            keep_payment: true,
            penalty_cents: 0,
        });
        let rows = l.schedule();
        assert_eq!(rows[1].date, d("2027-02-15"));
        // 30 days out of 31 of 75 €
        assert_eq!(plain[1].interest_cents - rows[1].interest_cents, 72_58);
        assert_eq!(plain[1].payment_cents, rows[1].payment_cents);
        assert_eq!(
            plain[1].remaining_cents - rows[1].remaining_cents,
            30_072_58
        );
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn deferred_loan_announces_its_future_instalment() {
        // Point B4: €100,000 PTZ over 25 years, 10 of them deferred.
        let mut l = Loan::simple(100_000_00, 0.0, 300, d("2026-06-05"));
        l.kind = LoanKind::Ptz;
        l.deferral = Deferral::Total;
        l.deferral_months = 120;
        let (from, month) = l.after_deferral(d("2027-01-01")).unwrap();
        assert_eq!((from, month.total_cents()), (d("2036-07-05"), 555_56));
        assert_eq!(l.after_deferral(d("2036-07-05")), None);
    }

    #[test]
    fn prepayment_shortens_or_lowers() {
        let base = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        let mut l = base.clone();
        l.prepayments = vec![Prepayment {
            date: d("2025-01-20"),
            amount_cents: 30_000_00,
            keep_payment: true,
            penalty_cents: 900_00,
        }];
        let rows = l.schedule();
        assert!(rows.len() < 240);
        assert_eq!(rows[100].payment_cents, 1_109_20);
        // applied at the following instalment (15/02/2025)
        assert_eq!(
            l.remaining_cents(d("2025-02-01")),
            base.remaining_cents(d("2025-02-01"))
        );
        let before = base.remaining_cents(d("2025-02-20"));
        // and 26 days out of 31 of interest (75 €) are no longer due
        assert_eq!(
            l.remaining_cents(d("2025-02-20")),
            before - 30_000_00 - 62_90
        );
        assert!(l.total_interest_cents() < base.total_interest_cents());

        l.prepayments[0].keep_payment = false;
        let rows = l.schedule();
        assert_eq!(rows.len(), 240);
        assert!(rows[100].payment_cents < 1_000_00);
        let s = summary(0, &l, d("2026-01-01"));
        assert_eq!(s.fees_cents, 900_00);
    }

    #[test]
    fn bank_schedule_is_authoritative_until_prepayment() {
        let computed = Loan::simple(10_000_00, 1.2, 12, d("2024-01-01")).schedule();
        let mut bank = computed.clone();
        // the bank rounds slightly differently and charges €5 of insurance
        for r in &mut bank {
            r.insurance_cents = 5_00;
        }
        bank[0].interest_cents += 1;
        bank[0].payment_cents += 1;
        let mut l = Loan::simple(10_000_00, 1.2, 12, d("2024-01-01"));
        l.bank_schedule = bank.clone();
        assert_eq!(l.schedule(), bank);
        assert_eq!(l.month_at(d("2024-02-10")).insurance_cents, 5_00);
        l.prepayments = vec![Prepayment {
            date: d("2024-06-01"),
            amount_cents: 2_000_00,
            keep_payment: true,
            penalty_cents: 0,
        }];
        let rows = l.schedule();
        assert_eq!(rows[4].remaining_cents, bank[4].remaining_cents - 2_000_00);
        assert!(rows.len() < 12);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn old_loans_deserialize() {
        let l: Loan = serde_json::from_str(
            r#"{"amount_cents":100,"rate_pct":1.0,"months":12,"start_date":"2024-01-01"}"#,
        )
        .unwrap();
        assert_eq!(l, Loan::simple(100, 1.0, 12, d("2024-01-01")));
    }

    #[test]
    fn early_repayment_simulation() {
        let mut l = Loan::simple(200_000_00, 3.5, 300, d("2024-01-05"));
        l.insurance = Some(Insurance {
            rate_pct: 0.3,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![],
        });
        let sim = simulate_prepayment(&l, d("2026-06-10"), 30_000_00, true);
        // same monthly payment: the loan ends earlier, interest and insurance saved
        assert!(sim.new_end_date < sim.end_date);
        assert!(
            sim.interest_saved_cents > 10_000_00,
            "{}",
            sim.interest_saved_cents
        );
        assert!(sim.insurance_saved_cents > 0);
        // penalties: 6 months of interest on €30,000 at 3.5% = €525
        assert_eq!(sim.penalty_cents, 525_00);
        // same term: the monthly payment goes down, the end date doesn't move
        let sim = simulate_prepayment(&l, d("2026-06-10"), 30_000_00, false);
        assert_eq!(sim.new_end_date, sim.end_date);
        assert!(sim.new_payment_cents < sim.payment_cents);
        // insurance on the initial principal: rate flagged
        assert_eq!(
            summary(0, &l, d("2026-06-10")).insurance_initial_rate_pct,
            Some(0.3)
        );
        // PTZ: no penalties
        l.kind = LoanKind::Ptz;
        assert_eq!(
            simulate_prepayment(&l, d("2026-06-10"), 30_000_00, true).penalty_cents,
            0
        );
    }

    /// Counter-check of 2027-01-01, recomputed outside the engine:
    /// m = C × i / (1 − (1 + i)^−n) with i = 3.7 % / 12.
    #[test]
    fn reference_loan_200k_at_3_7_over_20_years() {
        let plain = Loan::simple(200_000_00, 3.7, 240, d("2027-01-15"));
        let rows = plain.schedule();
        assert_eq!(rows[0].payment_cents, 1_180_58);
        assert_eq!((rows[0].interest_cents, rows[0].principal_cents), (616_67, 563_91));
        assert_eq!(plain.total_interest_cents(), 83_338_81);
        // Insurance at 0.30 % of the borrowed principal: €50 a month, €12,000 in
        // all; actuarial APR of 240 payments of €1,230.58: 4.2568 %.
        let mut insured = plain.clone();
        insured.insurance = Some(Insurance {
            rate_pct: 0.30,
            ..Default::default()
        });
        let rows = insured.schedule();
        assert_eq!(rows.iter().map(|r| r.insurance_cents).sum::<Cents>(), 12_000_00);
        assert!((insured.taeg().unwrap() - 4.2568).abs() < 1e-3);
        // Partial deferral of 24 months: €616.67 of interest a month, then
        // €1,269.61 over the 216 months left.
        let mut partial = plain.clone();
        partial.deferral = Deferral::Partial;
        partial.deferral_months = 24;
        let rows = partial.schedule();
        assert_eq!((rows[23].payment_cents, rows[23].remaining_cents), (616_67, 200_000_00));
        assert_eq!(rows[24].payment_cents, 1_269_61);
        // Total deferral: interest joins the principal once a year (art. 1343-2 of
        // the Code civil): 200,000 × 1.037² = 215,073.80, then €1,365.30 a month.
        let mut total = plain.clone();
        total.deferral = Deferral::Total;
        total.deferral_months = 24;
        let rows = total.schedule();
        assert_eq!(rows[11].remaining_cents, 207_400_04); // 12 × 616.67, rounded each month
        assert!((rows[23].remaining_cents - 215_073_80).abs() <= 12);
        assert_eq!(rows[23].payment_cents, 0);
        assert!((rows[24].payment_cents - 1_365_30).abs() <= 1);
        // Penalty cap: 6 months of interest on the amount repaid (30,000 × 3.7 % / 2
        // = 555), or 3 % of the outstanding principal if lower.
        let sim = simulate_prepayment(&plain, d("2028-01-16"), 30_000_00, true);
        assert_eq!(sim.penalty_cents, 555_00);
        let almost_over = Loan::simple(200_000_00, 3.7, 240, d("2007-03-15"));
        let left = almost_over.remaining_cents(d("2027-01-16"));
        let sim = simulate_prepayment(&almost_over, d("2027-01-16"), left, true);
        assert_eq!(sim.penalty_cents, (left as f64 * 0.037 / 2.0).round() as Cents);
        assert!(sim.penalty_cents < (left as f64 * 0.03) as Cents);
    }
}
