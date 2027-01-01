//! Monthly recap: what moved during a month, on one page.
//!
//! No new core computation: flows come from the operations engine
//! (`ledger::overview`, the same as Budget › Overview and the operations list),
//! net worth from the dashboard (`analytics`), actual savings from
//! `finance::Measured`, the planned budget from `finance::Budget`. This module
//! compares these figures month over month, spots what is out of the ordinary and
//! writes it up in a few sentences.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::finance::categorize::KindAmount;
use crate::finance::categorize::{OpCategory, Rule, label_stem, normalize};
use crate::finance::euros;
use crate::finance::profile::ExpenseKind;
use crate::ledger::{self, Filter, MonthStat, category_key};
use crate::model::{Category, Cents};
use crate::store::OperationRow;

/// Months of history looked at to judge what is usual.
pub const HISTORY_MONTHS: u32 = 6;
/// Previous months used as the reference average.
pub const AVERAGE_MONTHS: usize = 3;
/// A one-off expense is unusual from this amount…
pub const UNUSUAL_OP_MIN_CENTS: Cents = 100_00;
/// … and a never-seen expense from this one.
pub const NEW_OP_MIN_CENTS: Cents = 150_00;
/// A category is unusual if it exceeds its average by at least this amount…
pub const UNUSUAL_CAT_MIN_CENTS: Cents = 50_00;
/// … and by at least this share.
pub const UNUSUAL_CAT_SHARE: f64 = 0.3;
/// Days of the following month during which the recap is flagged in "À faire" (To do).
pub const NOTICE_DAYS: u32 = 10;

const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// "2026-11".
pub fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// "novembre".
pub fn month_name(d: NaiveDate) -> &'static str {
    MONTHS_FR[d.month0() as usize]
}

/// "d'octobre", "de novembre": elision before a vowel.
pub fn of_month(d: NaiveDate) -> String {
    let n = month_name(d);
    if n.starts_with(['a', 'o']) {
        format!("d'{n}")
    } else {
        format!("de {n}")
    }
}

/// First day of a date's month.
pub fn first_day(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Last day of a date's month.
pub fn last_day(d: NaiveDate) -> NaiveDate {
    first_day(d)
        .checked_add_months(Months::new(1))
        .and_then(|n| n.pred_opt())
        .unwrap_or(d)
}

/// "2026-11" → 1 November 2026.
pub fn parse_month(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d").ok()
}

/// "2026-11" → "novembre 2026" (unchanged if it is not a month).
pub fn month_label(s: &str) -> String {
    parse_month(s).map_or_else(
        || s.to_string(),
        |d| format!("{} {}", month_name(d), d.year()),
    )
}

/// Can a month still running be summed up? Not before its middle, nor before any
/// income: « 100 % mis de côté » on the 1st means nothing.
pub fn can_conclude(today: NaiveDate, income_cents: Cents) -> bool {
    today.day() >= 15 && income_cents > 0
}

/// Month recapped by default: the last completed month.
pub fn default_month(today: NaiveDate) -> NaiveDate {
    first_day(today)
        .checked_sub_months(Months::new(1))
        .unwrap_or(today)
}

// ------------------------------------------------------------------ inputs

/// Net worth at a date (dashboard for the same scope).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Worth {
    pub total_cents: Cents,
    pub by_category: BTreeMap<Category, Cents>,
}

pub struct Inputs<'a> {
    /// A day of the month being recapped.
    pub month: NaiveDate,
    pub today: NaiveDate,
    /// All operations (the scope is given by `weights`).
    pub rows: &'a [OperationRow],
    pub rules: &'a [Rule],
    pub weights: &'a HashMap<i64, f64>,
    /// Net worth on the day before the month and at its end (or today for the
    /// current month). `None`: no value known at that date.
    pub worth_start: Option<Worth>,
    pub worth_end: Option<Worth>,
    /// Savings actually built up that month according to net worth
    /// (`finance::Measured`, capital gains excluded), if measurable.
    pub measured_savings_cents: Option<Cents>,
    /// Properties received that month (gift, inheritance), net of their loans.
    pub received_cents: Cents,
    /// Loan principal repaid that month, scope share.
    pub principal_cents: Cents,
    /// Planned budget per category, per month (`finance::Budget::expenses_by_kind`).
    pub planned: &'a [KindAmount<ExpenseKind>],
    /// Who earns what (income counted for its earner, contributions set apart).
    pub attribution: Option<&'a crate::ledger::Attribution>,
}

// ------------------------------------------------------------------ outputs

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CategoryDelta {
    pub category: Category,
    pub start_cents: Cents,
    pub end_cents: Cents,
    pub delta_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WorthChange {
    pub start_cents: Cents,
    pub end_cents: Cents,
    pub delta_cents: Cents,
    pub pct: Option<f64>,
    /// Savings built up (contributions, principal repaid): the part of the change
    /// that comes from you.
    pub savings_cents: Option<Cents>,
    /// Properties received as a gift or an inheritance: neither savings nor markets.
    pub received_cents: Cents,
    /// The rest: markets, crypto, revaluation of properties.
    pub market_cents: Option<Cents>,
    /// Same savings according to the operations (income − expenses + principal
    /// repaid), shown when the two differ by more than 10 %.
    pub savings_by_operations_cents: Option<Cents>,
    /// Categories that moved the most first.
    pub by_category: Vec<CategoryDelta>,
}

/// Totals for a month of operations.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Totals {
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Contributions to investments detected in the operations.
    pub placed_cents: Cents,
    /// Money put in by the other household members (or given to them, negative):
    /// neither income nor spending, but it counts in what is left.
    pub co_holders_cents: Cents,
    /// Part of `co_holders_cents` that is one's own money, from an account
    /// Thunes does not follow.
    pub from_untracked_cents: Cents,
    /// Income + contributions − expenses.
    pub left_cents: Cents,
    /// Loan principal repaid: spent in the statements, yet it builds wealth.
    pub principal_cents: Cents,
    /// `left_cents` + principal, on the resources of the month: the same rule as
    /// the reference savings rate.
    pub saved_cents: Cents,
    pub rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Flows {
    pub current: Totals,
    /// Previous month, if it has operations.
    pub previous: Option<Totals>,
    /// Average of the previous months (up to 3) that have operations.
    pub average: Option<Totals>,
    pub average_months: u32,
}

/// An expense or income category for the month.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    /// Category key ("depense:alimentation"), the same as for operations.
    pub key: String,
    pub amount_cents: Cents,
    pub previous_cents: Option<Cents>,
    pub average_cents: Option<Cents>,
    /// Planned budget for this category.
    pub planned_cents: Option<Cents>,
    /// The category is out of the ordinary (see `UNUSUAL_CAT_*`).
    pub unusual: bool,
}

/// A one-off expense that is out of the ordinary.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UnusualOp {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub category_key: String,
    /// Positive amount (scope share).
    pub amount_cents: Cents,
    /// Usual amount for this label (median), absent if never seen before.
    pub usual_cents: Option<Cents>,
    /// Already marked exceptional (see [`crate::exceptional`]).
    pub exceptional: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BudgetCheck {
    pub planned_cents: Cents,
    pub spent_cents: Cents,
    /// Categories over plan (key, overrun), largest first.
    pub over: Vec<(String, Cents)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Recap {
    /// "2026-11".
    pub month: String,
    /// "novembre 2026".
    pub label: String,
    pub from: NaiveDate,
    /// Last day of the month, or today for the current month.
    pub to: NaiveDate,
    /// The month is over.
    pub complete: bool,
    pub worth: Option<WorthChange>,
    /// Absent when there is no operation that month.
    pub flows: Option<Flows>,
    pub expenses: Vec<Line>,
    pub incomes: Vec<Line>,
    pub unusual_ops: Vec<UnusualOp>,
    pub budget: Option<BudgetCheck>,
    /// The key points in a few sentences, most important first.
    pub highlights: Vec<String>,
    /// How the expenses of the joint accounts are counted for the selection.
    pub joint_splits: Vec<crate::funding::SplitView>,
    /// Enough history to judge what is usual (at least 2 months before).
    pub has_history: bool,
}

// ------------------------------------------------------------------ computation

fn totals(m: &MonthStat, principal_cents: Cents) -> Totals {
    let left = m.income_cents + m.co_holders_cents - m.expense_cents;
    let s = crate::finance::saved(
        m.income_cents,
        m.co_holders_cents,
        m.expense_cents,
        m.by_category
            .get("depense:credit_immo")
            .copied()
            .unwrap_or(0),
        principal_cents,
    );
    Totals {
        month: m.month.clone(),
        income_cents: m.income_cents,
        expense_cents: m.expense_cents,
        co_holders_cents: m.co_holders_cents,
        from_untracked_cents: m.from_untracked_cents,
        placed_cents: m.savings_cents,
        left_cents: left,
        principal_cents: s.loan_principal_cents,
        saved_cents: s.net_cents,
        rate: s.rate,
    }
}

fn has_ops(m: &MonthStat) -> bool {
    m.income_cents != 0 || m.expense_cents != 0 || m.savings_cents != 0
}

pub(crate) fn median(v: &mut [Cents]) -> Option<Cents> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2
    })
}

/// Short label of a category, for sentences.
pub fn key_label(key: &str) -> String {
    let l = match key {
        "depense:logement" => "loyer et charges",
        "depense:credit_immo" => "crédit immobilier",
        "depense:credit_conso" => "crédit conso",
        "depense:impots" => "impôts",
        "depense:urssaf" => "cotisations URSSAF",
        "depense:assurances" => "assurances",
        "depense:energie" => "énergie",
        "depense:telecom" => "internet et téléphone",
        "depense:transport" => "transport",
        "depense:alimentation" => "courses",
        "depense:enfants" => "enfants",
        "depense:sante" => "santé",
        "depense:abonnements" => "abonnements",
        "depense:shopping" => "shopping",
        "depense:restaurants" => "restaurants",
        "depense:loisirs" => "loisirs",
        "depense:vacances" => "vacances",
        "depense:dons" => "dons",
        "depense:autre" => "autres dépenses",
        "inconnu" => "dépenses non classées",
        "revenu:salaire" => "salaire",
        "revenu:prime" => "prime",
        "revenu:treizieme_mois" => "13e mois",
        "revenu:interessement" => "intéressement",
        "revenu:independant" => "revenus d'indépendant",
        "revenu:loyers" => "loyers",
        "revenu:dividendes" => "dividendes et intérêts",
        "revenu:pension" => "pension",
        "revenu:allocations" => "allocations",
        _ => "autres revenus",
    };
    l.to_owned()
}

/// "2,7 %" (one decimal, as on screen), "28 %" if the decimal is zero.
fn pct_str(x: f64) -> String {
    let t = (x * 1000.0).round().abs() as i64;
    if t % 10 == 0 {
        format!("{} %", t / 10)
    } else {
        format!("{},{} %", t / 10, t % 10)
    }
}

/// Operation name used to group its repetitions: the counterparty, otherwise the label.
pub(crate) fn op_name(r: &OperationRow) -> String {
    r.counterparty
        .as_deref()
        .map(normalize)
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| label_stem(&r.label))
}

pub fn recap(inp: &Inputs) -> Recap {
    let from = first_day(inp.month);
    let end = last_day(inp.month);
    let complete = inp.today > end;
    let to = if complete { end } else { inp.today.max(from) };
    let history_from = from
        .checked_sub_months(Months::new(HISTORY_MONTHS))
        .unwrap_or(from);
    let key = month_key(from);

    // Flows: the operations engine, over the month and the months before.
    let span = ledger::overview(
        inp.rows,
        inp.rules,
        inp.weights,
        &Filter {
            from: Some(history_from),
            to: Some(to),
            limit: Some(0),
            attribution: inp.attribution.cloned(),
            ..Default::default()
        },
    );
    let this = span
        .months
        .iter()
        .find(|m| m.month == key)
        .filter(|m| has_ops(m));
    let before: Vec<&MonthStat> = span
        .months
        .iter()
        .filter(|m| m.month < key && has_ops(m))
        .collect();
    let prev_key = month_key(from.checked_sub_months(Months::new(1)).unwrap_or(from));
    let previous = before.iter().find(|m| m.month == prev_key).copied();
    // The month the history starts in is often partial: not in the average.
    let full_from = inp
        .rows
        .iter()
        .filter(|r| inp.weights.get(&r.account_id).is_some_and(|w| *w > 0.0))
        .map(|r| r.date)
        .min()
        .map(|d| month_key(crate::finance::categorize::first_full_month(d)));
    let before: Vec<&MonthStat> = before
        .into_iter()
        .filter(|m| full_from.as_ref().is_none_or(|f| m.month >= *f))
        .collect();
    let recent: Vec<&MonthStat> = before.iter().rev().take(AVERAGE_MONTHS).copied().collect();
    let has_history = before.len() >= 2;

    let flows = this.map(|m| {
        let n = recent.len() as Cents;
        let average = (n > 0).then(|| {
            let inc = recent.iter().map(|m| m.income_cents).sum::<Cents>() / n;
            let exp = recent.iter().map(|m| m.expense_cents).sum::<Cents>() / n;
            let sav = recent.iter().map(|m| m.savings_cents).sum::<Cents>() / n;
            let paid = recent
                .iter()
                .filter_map(|m| m.by_category.get("depense:credit_immo"))
                .sum::<Cents>()
                / n;
            let mean = MonthStat {
                month: "moyenne".into(),
                income_cents: inc,
                expense_cents: exp,
                savings_cents: sav,
                co_holders_cents: recent.iter().map(|m| m.co_holders_cents).sum::<Cents>() / n,
                by_category: BTreeMap::from([("depense:credit_immo".into(), paid)]),
                from_untracked_cents: 0,
            };
            totals(&mean, inp.principal_cents)
        });
        Flows {
            current: {
                let mut t = totals(m, inp.principal_cents);
                if !complete && !can_conclude(to, t.income_cents) {
                    t.rate = None;
                }
                t
            },
            previous: previous.map(|m| totals(m, inp.principal_cents)),
            average,
            average_months: recent.len() as u32,
        }
    });

    // Expense categories: actual, previous month, average, planned.
    let planned: HashMap<String, Cents> = inp
        .planned
        .iter()
        .filter(|k| k.amount_cents > 0)
        .map(|k| (category_key(&OpCategory::Expense(k.kind)), k.amount_cents))
        .collect();
    let mut keys: Vec<String> = this
        .map(|m| m.by_category.keys().cloned().collect())
        .unwrap_or_default();
    for k in recent
        .iter()
        .flat_map(|m| m.by_category.keys())
        .chain(planned.keys())
    {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    let mut expenses: Vec<Line> = if this.is_some() {
        keys.iter()
            .map(|k| {
                let amount = this
                    .and_then(|m| m.by_category.get(k))
                    .copied()
                    .unwrap_or(0);
                let average = (!recent.is_empty()).then(|| {
                    recent
                        .iter()
                        .map(|m| m.by_category.get(k).copied().unwrap_or(0))
                        .sum::<Cents>()
                        / recent.len() as Cents
                });
                let unusual = has_history
                    && complete
                    && average.is_some_and(|a| {
                        // A new category already shows up among unusual expenses.
                        let over = amount - a;
                        a > 0
                            && over >= UNUSUAL_CAT_MIN_CENTS
                            && over as f64 >= a as f64 * UNUSUAL_CAT_SHARE
                    });
                Line {
                    key: k.clone(),
                    amount_cents: amount,
                    previous_cents: previous.map(|m| m.by_category.get(k).copied().unwrap_or(0)),
                    average_cents: average,
                    planned_cents: planned.get(k).copied(),
                    unusual,
                }
            })
            .filter(|l| {
                l.amount_cents != 0
                    || l.planned_cents.is_some()
                    || l.average_cents.unwrap_or(0) != 0
            })
            .collect()
    } else {
        vec![]
    };
    expenses.sort_by_key(|l| (std::cmp::Reverse(l.amount_cents), l.key.clone()));

    // Month's income by category, compared with the previous month.
    let month_ov = |from: NaiveDate, to: NaiveDate| {
        ledger::overview(
            inp.rows,
            inp.rules,
            inp.weights,
            &Filter {
                from: Some(from),
                to: Some(to),
                limit: Some(0),
                attribution: inp.attribution.cloned(),
                ..Default::default()
            },
        )
    };
    let mut incomes = vec![];
    if let Some(m) = this {
        let cur = month_ov(from, to);
        let prev_from = from.checked_sub_months(Months::new(1)).unwrap_or(from);
        let prev = previous.map(|_| month_ov(prev_from, from.pred_opt().unwrap_or(from)));
        let by_key = |ov: &ledger::Overview| -> BTreeMap<String, Cents> {
            let mut out: BTreeMap<String, Cents> = ov
                .categories
                .iter()
                .filter(|c| c.key.starts_with("revenu:"))
                .map(|c| (c.key.clone(), c.total_cents))
                .collect();
            // The rest of the inflows (uncategorized credits): "autres revenus" (other income).
            let rest = ov.income_cents - out.values().sum::<Cents>();
            if rest != 0 {
                *out.entry("revenu:autre".into()).or_default() += rest;
            }
            out.retain(|_, v| *v != 0);
            out
        };
        let cur_k = by_key(&cur);
        let prev_k = prev.as_ref().map(by_key);
        for (k, v) in &cur_k {
            incomes.push(Line {
                key: k.clone(),
                amount_cents: *v,
                previous_cents: prev_k.as_ref().map(|p| p.get(k).copied().unwrap_or(0)),
                average_cents: None,
                planned_cents: None,
                unusual: false,
            });
        }
        // A usual income missing this month also shows up.
        if let Some(p) = &prev_k {
            for (k, v) in p.iter().filter(|(k, _)| !cur_k.contains_key(*k)) {
                incomes.push(Line {
                    key: k.clone(),
                    amount_cents: 0,
                    previous_cents: Some(*v),
                    average_cents: None,
                    planned_cents: None,
                    unusual: false,
                });
            }
        }
        incomes.sort_by_key(|l| (std::cmp::Reverse(l.amount_cents), l.key.clone()));
        debug_assert_eq!(cur.income_cents, m.income_cents);
    }

    // Unusual one-off expenses: much more expensive than usual for the same label,
    // or never seen before and large.
    let mut unusual_ops = vec![];
    if this.is_some() && has_history && complete {
        // Pieces of each operation (a split operation counts for each of its pieces).
        let pieces = ledger::categorize_pieces(inp.rows, inp.rules);
        let mut seen: HashMap<String, Vec<Cents>> = HashMap::new();
        let mut candidates = vec![];
        for (r, parts) in inp.rows.iter().zip(&pieces) {
            let w = inp.weights.get(&r.account_id).copied().unwrap_or(0.0);
            if w <= 0.0 || r.date < history_from || r.date > to {
                continue;
            }
            for (cents, c) in parts {
                if *cents >= 0
                    || matches!(
                        c,
                        OpCategory::Internal | OpCategory::Savings | OpCategory::Income(_)
                    )
                {
                    continue;
                }
                let w = inp
                    .attribution
                    .map_or(w, |at| at.weight(&ledger::Flow::from(r), c, w));
                let amount = -(*cents as f64 * w).round() as Cents;
                if r.date < from {
                    seen.entry(op_name(r)).or_default().push(amount);
                } else {
                    candidates.push((r, c, amount));
                }
            }
        }
        for (r, c, amount) in candidates {
            let usual = seen.get_mut(&op_name(r)).and_then(|v| median(v));
            let flagged = match usual {
                Some(u) => {
                    amount >= UNUSUAL_OP_MIN_CENTS
                        && amount >= 2 * u
                        && amount - u >= UNUSUAL_CAT_MIN_CENTS
                }
                None => amount >= NEW_OP_MIN_CENTS,
            };
            if flagged {
                unusual_ops.push(UnusualOp {
                    id: r.id,
                    account_id: r.account_id,
                    date: r.date,
                    label: r
                        .counterparty
                        .clone()
                        .filter(|c| !c.trim().is_empty())
                        .unwrap_or_else(|| r.label.clone()),
                    category_key: category_key(c),
                    amount_cents: amount,
                    usual_cents: usual,
                    exceptional: r.exceptional,
                });
            }
        }
        unusual_ops.sort_by_key(|o| (std::cmp::Reverse(o.amount_cents), o.id));
        unusual_ops.truncate(5);
    }

    // Planned vs actual budget.
    let budget = (this.is_some() && !planned.is_empty()).then(|| {
        let mut over: Vec<(String, Cents)> = expenses
            .iter()
            .filter_map(|l| {
                let p = l.planned_cents?;
                let d = l.amount_cents - p;
                (d >= 20_00 && d as f64 >= p as f64 * 0.1).then(|| (l.key.clone(), d))
            })
            .collect();
        over.sort_by_key(|(_, d)| std::cmp::Reverse(*d));
        BudgetCheck {
            planned_cents: planned.values().sum(),
            spent_cents: this.map_or(0, |m| m.expense_cents),
            over,
        }
    });

    // Net worth: change and the part coming from savings.
    let worth = match (&inp.worth_start, &inp.worth_end) {
        (Some(a), Some(b)) => {
            let delta = b.total_cents - a.total_cents;
            let mut by_category: Vec<CategoryDelta> = a
                .by_category
                .keys()
                .chain(b.by_category.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .map(|c| {
                    let s = a.by_category.get(c).copied().unwrap_or(0);
                    let e = b.by_category.get(c).copied().unwrap_or(0);
                    CategoryDelta {
                        category: *c,
                        start_cents: s,
                        end_cents: e,
                        delta_cents: e - s,
                    }
                })
                .filter(|d| d.delta_cents != 0)
                .collect();
            by_category.sort_by_key(|d| std::cmp::Reverse(d.delta_cents.abs()));
            let savings = inp.measured_savings_cents.filter(|_| complete);
            let by_operations = flows
                .as_ref()
                .map(|f| f.current.saved_cents)
                .zip(savings)
                .filter(|(o, s)| {
                    (o - s).abs() > 50_00 && (o - s).abs() as f64 > 0.1 * s.abs() as f64
                })
                .map(|(o, _)| o);
            Some(WorthChange {
                start_cents: a.total_cents,
                end_cents: b.total_cents,
                delta_cents: delta,
                pct: (a.total_cents != 0).then(|| delta as f64 / a.total_cents.abs() as f64),
                savings_cents: savings,
                market_cents: savings.map(|s| delta - s - inp.received_cents),
                received_cents: inp.received_cents,
                savings_by_operations_cents: by_operations,
                by_category,
            })
        }
        _ => None,
    };

    let joint_splits = inp
        .attribution
        .map(|at| at.split_views(&key))
        .unwrap_or_default();
    let mut r = Recap {
        joint_splits,
        month: key,
        label: format!("{} {}", month_name(from), from.year()),
        from,
        to,
        complete,
        worth,
        flows,
        expenses,
        incomes,
        unusual_ops,
        budget,
        highlights: vec![],
        has_history,
    };
    r.highlights = highlights(&r, from);
    r
}

/// The month's key points in short sentences.
fn highlights(r: &Recap, from: NaiveDate) -> Vec<String> {
    let mut out = vec![];
    let prev = from.checked_sub_months(Months::new(1)).unwrap_or(from);
    let since = if r.complete {
        ""
    } else {
        " depuis le début du mois"
    };

    if let Some(w) = &r.worth {
        let verb = if w.delta_cents >= 0 {
            "gagné"
        } else {
            "perdu"
        };
        let pct = w
            .pct
            .map(|p| {
                format!(
                    " ({}{})",
                    if w.delta_cents >= 0 { "+" } else { "-" },
                    pct_str(p)
                )
            })
            .unwrap_or_default();
        let split = match (w.savings_cents, w.market_cents) {
            (Some(s), Some(m)) if s != 0 || m != 0 => {
                let mk = if m >= 0 {
                    format!("{} de hausse des marchés et des biens", euros(m))
                } else {
                    format!("{} de baisse des marchés et des biens", euros(-m))
                };
                let gift = if w.received_cents > 0 {
                    format!(
                        "{} reçus par donation ou succession, ",
                        euros(w.received_cents)
                    )
                } else {
                    String::new()
                };
                if s >= 0 {
                    format!(
                        " : {gift}{} de versements et de crédit remboursé, {mk}",
                        euros(s)
                    )
                } else {
                    format!(" : {gift}{} puisés dans tes comptes, {mk}", euros(-s))
                }
            }
            _ => String::new(),
        };
        out.push(format!(
            "Ton patrimoine net a {verb} {}{pct}{since}{split}.",
            euros(w.delta_cents.abs())
        ));
    }

    if let Some(f) = &r.flows {
        let c = &f.current;
        let cmp = match &f.previous {
            Some(p) if r.complete && p.expense_cents > 0 => {
                let d = c.expense_cents - p.expense_cents;
                if d.abs() < 10_00 {
                    format!(", autant qu'en {}", month_name(prev))
                } else {
                    format!(
                        ", {} de {} qu'en {}",
                        euros(d.abs()),
                        if d > 0 { "plus" } else { "moins" },
                        month_name(prev)
                    )
                }
            }
            _ => String::new(),
        };
        out.push(format!(
            "Tu as dépensé {}{since}{cmp}.",
            euros(c.expense_cents)
        ));
        if !r.complete && !can_conclude(r.to, c.income_cents) {
            // Too early to say what is left.
        } else if c.income_cents > 0 {
            if c.left_cents >= 0 {
                let contributions = if c.co_holders_cents > 0 {
                    format!(" et {} d'apports", euros(c.co_holders_cents))
                } else {
                    String::new()
                };
                out.push(format!(
                    "Il te reste {} sur {} de revenus{contributions}{}.",
                    euros(c.left_cents),
                    euros(c.income_cents),
                    c.rate
                        .filter(|_| c.saved_cents >= 0)
                        .map(|x| {
                            if c.principal_cents > 0 {
                                format!(
                                    " ; avec {} de crédit remboursé, {} mis de côté",
                                    euros(c.principal_cents),
                                    pct_str(x)
                                )
                            } else {
                                format!(", soit {} mis de côté", pct_str(x))
                            }
                        })
                        .unwrap_or_default()
                ));
            } else {
                out.push(format!(
                    "Tes dépenses ont dépassé tes revenus ({}) de {}.",
                    euros(c.income_cents),
                    euros(-c.left_cents)
                ));
            }
        }
    }

    if let Some(l) = r
        .expenses
        .iter()
        .filter(|l| l.unusual)
        .max_by_key(|l| l.amount_cents - l.average_cents.unwrap_or(0))
    {
        let a = l.average_cents.unwrap_or(0);
        out.push(format!(
            "Poste en hausse : {}, {} au lieu de {} d'habitude.",
            key_label(&l.key),
            euros(l.amount_cents),
            euros(a)
        ));
    }
    if let Some(o) = r.unusual_ops.first() {
        let usual = o
            .usual_cents
            .map(|u| format!(" (d'habitude {})", euros(u)))
            .unwrap_or_else(|| " (nouvelle dépense)".into());
        out.push(format!(
            "Dépense inhabituelle : {} le {}, {}{usual}.",
            o.label.trim(),
            o.date.format("%d/%m"),
            euros(o.amount_cents)
        ));
    }
    if let Some(b) = r.budget.as_ref().filter(|_| r.complete) {
        match b.over.first() {
            Some((k, d)) => out.push(format!(
                "Budget dépassé sur {} poste{} ; le plus gros : {} (+{}).",
                b.over.len(),
                if b.over.len() > 1 { "s" } else { "" },
                key_label(k),
                euros(*d)
            )),
            None if b.spent_cents <= b.planned_cents => out.push(format!(
                "Budget tenu : {} dépensés pour {} prévus.",
                euros(b.spent_cents),
                euros(b.planned_cents)
            )),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests;
