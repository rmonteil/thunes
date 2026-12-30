//! Exceptional expenses: one-off spending (a washing machine, a car repair,
//! a wedding gift…) that really happened but says nothing about the usual
//! month.
//!
//! An operation marked « exceptionnelle » stays in the actual figures (the
//! operations list, the month's spending, the recap, the cash-flow chart) but
//! is left out of every *usual* figure: the average spending behind the
//! emergency fund and the savings rate (`finance::spending`), the per-category
//! averages offered as a budget (`ledger::overview`), the everyday spending of
//! the balance forecast and the joint account's recommended budget.
//!
//! The marks live in the vault (`exceptional_ops` setting, no migration). This
//! module also suggests which recent expenses look exceptional, and gives the
//! robust « usual month » used when nothing has been marked yet.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{OpCategory, Rule};
use crate::finance::profile::ExpenseKind;
use crate::ledger::{self, category_key};
use crate::model::Cents;
use crate::recap::{median, op_name};
use crate::standing::StandingOrder;
use crate::store::OperationRow;

/// A suggestion needs at least this amount…
pub const MIN_CENTS: Cents = 300_00;
/// … and at least this share of a usual month's spending.
pub const MONTH_SHARE: f64 = 0.25;
/// … and, if the same payee was already paid, this many times its usual amount.
pub const USUAL_FACTOR: Cents = 3;
/// Months (before the current one) in which expenses are looked at.
pub const LOOKBACK_MONTHS: u32 = 3;
/// Months of history used to judge what is usual (a little over a year: an
/// expense that comes back every year is not exceptional).
pub const HISTORY_MONTHS: u32 = 14;
/// Complete months needed to know what a usual month is.
pub const MIN_HISTORY_MONTHS: usize = 2;

/// Marks and dismissed suggestions, kept in the vault.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Operations marked exceptional.
    #[serde(default)]
    pub ids: Vec<i64>,
    /// Suggestions answered « non, c'est normal »: never suggested again.
    #[serde(default)]
    pub dismissed: Vec<i64>,
}

/// A recent expense that looks exceptional.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub category_key: String,
    /// Positive amount (scope share).
    pub amount_cents: Cents,
    /// Usual spending of a month (median of the previous months).
    pub usual_month_cents: Cents,
    /// Usual amount paid to the same payee, absent if never paid before.
    pub usual_cents: Option<Cents>,
}

/// Categories that are never exceptional: loan instalments, taxes and social
/// contributions come back on a schedule (taxes once a year: an envelope of
/// « Dépenses qui reviennent », not an exceptional expense).
fn never_exceptional(c: &OpCategory) -> bool {
    matches!(
        c,
        OpCategory::Internal
            | OpCategory::Savings
            | OpCategory::Income(_)
            | OpCategory::Expense(
                ExpenseKind::Mortgage
                    | ExpenseKind::ConsumerCredit
                    | ExpenseKind::Taxes
                    | ExpenseKind::Urssaf
            )
    )
}

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Recent expenses (current month and the `LOOKBACK_MONTHS` before) that look
/// exceptional: large, a sizeable share of a usual month, and never paid to
/// this payee before (or several times its usual amount). Already marked or
/// dismissed operations are left out. Largest first.
///
/// `weights`: share of each account in the scope (absent = not in scope).
/// `orders`: standing orders: what they pay is planned, never exceptional.
pub fn suggestions(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    attribution: Option<&ledger::Attribution>,
    orders: &[StandingOrder],
    state: &State,
    today: NaiveDate,
) -> Vec<Suggestion> {
    let current = month_start(today);
    let window_from = current
        .checked_sub_months(Months::new(LOOKBACK_MONTHS))
        .unwrap_or(current);
    let history_from = current
        .checked_sub_months(Months::new(HISTORY_MONTHS))
        .unwrap_or(current);
    let dismissed: HashSet<i64> = state.dismissed.iter().copied().collect();
    let pieces = ledger::categorize_pieces(rows, rules);

    // Usual spending of a month: complete months before the current one,
    // exceptional expenses left out.
    let mut by_month: HashMap<NaiveDate, Cents> = HashMap::new();
    // Amounts paid to each payee, with their date.
    let mut by_name: HashMap<String, Vec<(NaiveDate, i64, Cents)>> = HashMap::new();
    let mut candidates = vec![];
    for (r, parts) in rows.iter().zip(&pieces) {
        let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
        if w <= 0.0 || r.date < history_from || r.date > today {
            continue;
        }
        let mut spent = 0;
        let mut eligible = 0;
        let mut main: Option<(Cents, OpCategory)> = None;
        for (cents, c) in parts {
            if matches!(
                c,
                OpCategory::Internal | OpCategory::Savings | OpCategory::Income(_)
            ) {
                continue;
            }
            let w = attribution.map_or(w, |at| at.weight(&ledger::Flow::from(r), c, w));
            let amount = -(*cents as f64 * w).round() as Cents;
            spent += amount;
            if amount > 0 && !never_exceptional(c) {
                eligible += amount;
                if main.is_none_or(|(a, _)| amount > a) {
                    main = Some((amount, *c));
                }
            }
        }
        if r.date < current && !r.exceptional {
            *by_month.entry(month_start(r.date)).or_default() += spent;
        }
        if eligible > 0 {
            by_name
                .entry(op_name(r))
                .or_default()
                .push((r.date, r.id, eligible));
        }
        if let Some((_, c)) = main
            && r.date >= window_from
            && !r.exceptional
            && !dismissed.contains(&r.id)
            && !orders.iter().any(|so| so.matches(&ledger::as_operation(r)))
        {
            candidates.push((r, c, eligible));
        }
    }
    let mut months: Vec<Cents> = by_month.into_values().filter(|v| *v > 0).collect();
    if months.len() < MIN_HISTORY_MONTHS {
        return vec![];
    }
    let Some(usual_month) = median(&mut months) else {
        return vec![];
    };
    let mut out: Vec<Suggestion> = candidates
        .into_iter()
        .filter_map(|(r, c, amount)| {
            if amount < MIN_CENTS || (amount as f64) < MONTH_SHARE * usual_month as f64 {
                return None;
            }
            let mut before: Vec<Cents> = by_name
                .get(&op_name(r))
                .map(|v| {
                    v.iter()
                        .filter(|(d, id, _)| *id != r.id && *d < r.date)
                        .map(|(_, _, a)| *a)
                        .collect()
                })
                .unwrap_or_default();
            let usual = median(&mut before);
            if usual.is_some_and(|u| amount < USUAL_FACTOR * u) {
                return None;
            }
            Some(Suggestion {
                id: r.id,
                account_id: r.account_id,
                date: r.date,
                label: r
                    .counterparty
                    .clone()
                    .filter(|c| !c.trim().is_empty())
                    .unwrap_or_else(|| r.label.clone()),
                category_key: category_key(&c),
                amount_cents: amount,
                usual_month_cents: usual_month,
                usual_cents: usual,
            })
        })
        .collect();
    out.sort_by_key(|s| (std::cmp::Reverse(s.amount_cents), s.id));
    out
}

/// Robust ceiling of a usual month: a month far above the others (a one-off
/// expense nobody marked yet) is counted at this value at most. Median plus
/// three robust deviations (MAD), and never below 35 % above the median.
/// `None` with fewer than 3 months (nothing to compare with).
pub fn usual_ceiling(values: &[f64]) -> Option<f64> {
    if values.len() < 3 {
        return None;
    }
    let med = median_f(values);
    let deviations: Vec<f64> = values.iter().map(|v| (v - med).abs()).collect();
    let mad = median_f(&deviations) * 1.4826;
    Some((med + 3.0 * mad).max(med * 1.35))
}

fn median_f(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

#[cfg(test)]
mod tests;
