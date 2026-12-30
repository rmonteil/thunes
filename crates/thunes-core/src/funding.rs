//! Who funds the joint account, month by month: the share of its expenses
//! that counts for one person.
//!
//! The net worth follows the ownership of the account (often half each); its
//! *expenses* follow what each person really puts in. Someone who transfers
//! 1,200 € out of 2,000 € carries 60 % of what the account pays.
//!
//! - **what counts as put in**: transfers received from a household member
//!   and income paid straight into the account, minus what goes back to that
//!   member's own account;
//! - from the 20th on, money received feeds the next month (same rule as the
//!   « Compte commun » screen);
//! - **incomplete month** (nothing recognized, or someone who usually pays is
//!   missing): the month's plan, otherwise the usual split of the months
//!   before, otherwise the nearest plan or month, otherwise the ownership.
//!   The basis used is always reported ([`Basis`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::finance::categorize::OpCategory;
use crate::joint::Plan;
use crate::ledger::{Attribution, Flow};
use crate::model::Cents;
use crate::recap::month_key;
use crate::store::OperationRow;

/// From this day on, a transfer feeds the next month (as `joint::default_month`).
const NEXT_MONTH_FROM: u32 = 20;
/// Months looked at to know who usually pays, and the usual split.
const USUAL_MONTHS: usize = 3;
/// Two legs of a transfer: at most this many days apart (as `Categorizer`).
const PAIR_DAYS: i64 = 3;

/// Where a month's split comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Money really received that month.
    Observed,
    /// Plan saved in « Compte commun ».
    Planned,
    /// Usual split of the neighbouring months.
    Usual,
    /// Nothing known: ownership of the account.
    Ownership,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FunderShare {
    pub person_id: i64,
    /// Money recognized that month (zero when the split is not observed).
    pub paid_cents: Cents,
    /// 0..1, the shares of a month add up to 1.
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthSplit {
    pub basis: Basis,
    pub shares: Vec<FunderShare>,
}

/// An account several household members fund.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JointAccount {
    /// People who fund it.
    pub people: Vec<i64>,
    /// Ownership of each of them (any scale; equal parts if all zero).
    pub owned: Vec<f64>,
    /// Part of the account held by these people together (1 unless someone
    /// outside the household holds some).
    pub held: f64,
    /// Part held by the selected people who are not funders.
    pub outside: f64,
    /// « 2026-11 » → split. Every month of the history, no gap.
    pub months: BTreeMap<String, MonthSplit>,
}

impl JointAccount {
    /// Split of a month; beyond the known ones, the nearest.
    pub fn split(&self, month: &str) -> Option<&MonthSplit> {
        self.months
            .range(..=month.to_owned())
            .next_back()
            .or_else(|| self.months.iter().next())
            .map(|(_, s)| s)
    }

    /// Part of the account's flows of a month that counts for a selection.
    pub fn weight(&self, month: &str, scope: &HashSet<i64>) -> f64 {
        let chosen: f64 = match self.split(month) {
            Some(s) => s
                .shares
                .iter()
                .filter(|x| scope.contains(&x.person_id))
                .map(|x| x.share)
                .sum(),
            None => self
                .ownership()
                .iter()
                .filter(|x| scope.contains(&x.person_id))
                .map(|x| x.share)
                .sum(),
        };
        (self.held * chosen + self.outside).clamp(0.0, 1.0)
    }

    fn ownership(&self) -> Vec<FunderShare> {
        let total: f64 = self.owned.iter().sum();
        let n = self.people.len().max(1) as f64;
        self.people
            .iter()
            .enumerate()
            .map(|(i, p)| FunderShare {
                person_id: *p,
                paid_cents: 0,
                share: if total > 0.0 {
                    self.owned.get(i).copied().unwrap_or(0.0) / total
                } else {
                    1.0 / n
                },
            })
            .collect()
    }
}

/// Split shown on screen: how the expenses of an account are counted.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SplitView {
    pub account_id: i64,
    pub month: String,
    /// Part counted for the selection.
    pub weight: f64,
    #[serde(flatten)]
    pub split: MonthSplit,
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn next_month(d: NaiveDate) -> NaiveDate {
    let f = first_of(d);
    f.checked_add_months(Months::new(1)).unwrap_or(f)
}

/// Month fed by money received on `d`.
fn fed_month(d: NaiveDate) -> String {
    month_key(if d.day() >= NEXT_MONTH_FROM {
        next_month(d)
    } else {
        d
    })
}

/// Finds who put each amount on the joint accounts of `at`, and the split of
/// every month. `pieces`: categories of `rows` (`ledger::categorize_pieces`).
/// `plans`: those of the account followed in « Compte commun ».
pub fn fill(
    at: &mut Attribution,
    rows: &[OperationRow],
    pieces: &[Vec<(Cents, OpCategory)>],
    plans: Option<(i64, &[Plan])>,
) {
    if at.joint.is_empty() {
        return;
    }
    // Internal transfers by amount, to find the account at the other end.
    let mut internal: HashMap<Cents, Vec<usize>> = HashMap::new();
    for (i, ps) in pieces.iter().enumerate() {
        if matches!(ps[..], [(_, OpCategory::Internal)]) {
            internal.entry(rows[i].amount_cents).or_default().push(i);
        }
    }
    let ids: Vec<i64> = at.joint.keys().copied().collect();
    for id in ids {
        let people = at.joint[&id].people.clone();
        let plans: &[Plan] = match plans {
            Some((a, p)) if a == id => p,
            _ => &[],
        };
        // What the plan says of an amount received: whose it is, if only one
        // person was to transfer exactly that.
        let planned_by = |r: &OperationRow| -> Option<i64> {
            let month = fed_month(r.date);
            let plan = plans.iter().find(|p| p.month == month)?;
            let mut same = plan
                .contributions
                .iter()
                .filter(|c| (c.amount_cents - r.amount_cents).abs() <= 100);
            let first = same.next()?;
            same.next().is_none().then_some(first.person_id)
        };
        // The other end of an internal transfer, if one person holds it alone.
        let mut used: HashSet<usize> = HashSet::new();
        let mut other_end = |at: &Attribution, i: usize| -> Option<i64> {
            let r = &rows[i];
            let j = *internal.get(&-r.amount_cents)?.iter().find(|&&j| {
                !used.contains(&j)
                    && rows[j].account_id != r.account_id
                    && (rows[j].date - r.date).num_days().abs() <= PAIR_DAYS
            })?;
            used.insert(j);
            at.sole_owner.get(&rows[j].account_id).copied()
        };

        let mut paid: BTreeMap<String, HashMap<i64, Cents>> = BTreeMap::new();
        // Months with money received from nobody we know.
        let mut unknown: HashSet<String> = HashSet::new();
        let mut from: Vec<(usize, i64)> = vec![];
        let (mut first, mut last): (Option<NaiveDate>, Option<NaiveDate>) = (None, None);
        for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.account_id == id) {
            first = Some(first.map_or(r.date, |d| d.min(r.date)));
            last = Some(last.map_or(r.date, |d| d.max(r.date)));
            let [(amount, c)] = pieces[i][..] else {
                continue;
            };
            let flow = Flow::from(r);
            let who = match c {
                OpCategory::Income(_) if amount > 0 => at.earner_of(&flow),
                OpCategory::Internal => {
                    let end = other_end(at, i);
                    at.named_in(&flow.text()).or(end).or_else(|| planned_by(r))
                }
                OpCategory::Unknown if amount > 0 && r.category.is_none() => {
                    at.named_in(&flow.text()).or_else(|| planned_by(r))
                }
                _ => continue,
            };
            let month = fed_month(r.date);
            match who.filter(|p| people.contains(p)) {
                Some(p) => {
                    *paid.entry(month).or_default().entry(p).or_default() += amount;
                    if !matches!(c, OpCategory::Income(_)) {
                        from.push((i, p));
                    }
                }
                None if amount > 0 && !matches!(c, OpCategory::Income(_)) => {
                    unknown.insert(month);
                }
                None => {}
            }
        }
        for (i, p) in from {
            at.joint_from.insert(Flow::from(&rows[i]).key(), p);
        }
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        let mut months = vec![];
        let mut m = first_of(first);
        while m <= next_month(last) {
            months.push(month_key(m));
            m = next_month(m);
        }
        let account = at.joint.get_mut(&id).expect("listed above");
        account.months = splits(account, &months, &paid, &unknown, plans);
    }
}

/// Split of each month, falling back when the money received is incomplete.
fn splits(
    account: &JointAccount,
    months: &[String],
    paid: &BTreeMap<String, HashMap<i64, Cents>>,
    unknown: &HashSet<String>,
    plans: &[Plan],
) -> BTreeMap<String, MonthSplit> {
    let people = &account.people;
    let amounts = |m: &str| -> Vec<Cents> {
        people
            .iter()
            .map(|p| {
                paid.get(m)
                    .and_then(|x| x.get(p))
                    .copied()
                    .unwrap_or(0)
                    .max(0)
            })
            .collect()
    };
    let shares = |basis: Basis, v: &[Cents], shown: &[Cents]| -> Option<MonthSplit> {
        let total: Cents = v.iter().sum();
        (total > 0).then(|| MonthSplit {
            basis,
            shares: people
                .iter()
                .enumerate()
                .map(|(i, p)| FunderShare {
                    person_id: *p,
                    paid_cents: shown[i],
                    share: v[i] as f64 / total as f64,
                })
                .collect(),
        })
    };
    let plan_of = |p: &Plan| -> Vec<Cents> {
        people
            .iter()
            .map(|id| {
                p.contributions
                    .iter()
                    .filter(|c| c.person_id == *id)
                    .map(|c| c.amount_cents.max(0))
                    .sum()
            })
            .collect()
    };
    let seen: Vec<Vec<Cents>> = months.iter().map(|m| amounts(m)).collect();
    // A month can be trusted when everyone who was to pay did.
    let complete: Vec<bool> = months
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let plan = plans.iter().find(|p| p.month == *m).map(&plan_of);
            seen[i].iter().sum::<Cents>() > 0
                && (0..people.len()).all(|k| {
                    seen[i][k] > 0
                        || !(unknown.contains(m)
                            || plan.as_ref().is_some_and(|p| p[k] > 0)
                            || seen[i.saturating_sub(USUAL_MONTHS)..i]
                                .iter()
                                .any(|s| s[k] > 0))
                })
        })
        .collect();
    months
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let here = &seen[i];
            let observed = || complete[i].then(|| shares(Basis::Observed, here, here))?;
            let planned = || {
                let p = plans.iter().find(|p| p.month == *m)?;
                shares(Basis::Planned, &plan_of(p), here)
            };
            let usual = || {
                let mut sum = vec![0; people.len()];
                for j in (0..i).rev().filter(|j| complete[*j]).take(USUAL_MONTHS) {
                    sum.iter_mut().zip(&seen[j]).for_each(|(a, b)| *a += b);
                }
                shares(Basis::Usual, &sum, here)
            };
            let last_plan = || {
                let p = plans
                    .iter()
                    .rfind(|p| p.month < *m)
                    .or_else(|| plans.first())?;
                shares(Basis::Planned, &plan_of(p), here)
            };
            let later = || {
                let j = (i + 1..months.len()).find(|j| complete[*j])?;
                shares(Basis::Usual, &seen[j], here)
            };
            let split = observed()
                .or_else(planned)
                .or_else(usual)
                .or_else(last_plan)
                .or_else(later)
                .unwrap_or_else(|| MonthSplit {
                    basis: Basis::Ownership,
                    shares: account
                        .ownership()
                        .into_iter()
                        .enumerate()
                        .map(|(k, s)| FunderShare {
                            paid_cents: here[k],
                            ..s
                        })
                        .collect(),
                });
            (m.clone(), split)
        })
        .collect()
}

#[cfg(test)]
#[path = "funding_tests.rs"]
mod tests;
