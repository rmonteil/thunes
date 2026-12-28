//! Transfers expected on the joint account, for the balance forecast.
//!
//! The « Compte commun » screen knows how much each person transfers every
//! month; the forecast needs to know **when**, and what already arrived:
//!
//! - **amount**: the month's saved plan, otherwise the last one saved (up to
//!   `CARRY_MONTHS` months back), its deduction of the account's balance left out;
//! - **day**: the one entered by the user, otherwise the usual day of the
//!   person's past transfers, otherwise the day their salary lands;
//! - **no double counting**: a transfer already received, or covered by a
//!   standing order, is not expected again; a detected monthly series that is
//!   the same transfer gives way to the plan.
//!
//! What is unknown is reported (`Missing`), never invented.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use super::categorize::{OpCategory, Operation};
use super::forecast::{Series, on_day};
use super::profile::IncomeKind;
use crate::joint::{self, Participant, Plan, PlanInput};
use crate::ledger::{Attribution, Flow};
use crate::model::{Account, AccountKind, Cents};
use crate::standing::StandingOrder;

/// A saved plan stands in for the following months without one, no longer.
const CARRY_MONTHS: u32 = 3;
/// From this day on, a transfer feeds the next month (as `joint::default_month`).
const NEXT_MONTH_FROM: u32 = 20;
/// History read to find the usual day of a transfer or of a salary.
const HISTORY_MONTHS: u32 = 6;

/// The joint account as the forecast needs it.
pub struct JointInput<'a> {
    pub account_id: i64,
    /// People who fund the account, with the first name to display.
    pub persons: &'a [(i64, String)],
    /// Saved plans, oldest first.
    pub plans: &'a [Plan],
    /// Transfer day entered by the user, per person.
    pub days: &'a BTreeMap<i64, u32>,
    pub attribution: &'a Attribution,
}

/// Where a transfer day comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DaySource {
    #[serde(rename = "saisi")]
    Entered,
    #[serde(rename = "historique")]
    History,
    #[serde(rename = "salaire")]
    Salary,
}

/// Usual transfer day of a person (absent = unknown).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TransferDay {
    pub person_id: i64,
    pub day: Option<u32>,
    pub source: Option<DaySource>,
}

/// A transfer still expected on the joint account.
#[derive(Debug, Clone, PartialEq)]
pub struct Transfer {
    pub person_id: i64,
    pub name: String,
    pub due: NaiveDate,
    /// What is left to arrive (positive).
    pub amount_cents: Cents,
    /// Current account the money leaves, if tracked.
    pub from: Option<Origin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    pub account_id: i64,
    /// False: the person has several accounts and nothing says which one pays.
    pub certain: bool,
    /// The money already left this account, or a standing order takes it out.
    pub settled: bool,
}

/// Why transfers are missing from the forecast.
#[derive(Debug, Clone, PartialEq)]
pub enum Missing {
    /// No recent plan saved in « Compte commun ».
    Plan,
    /// The transfer day of this person is unknown.
    Day(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Expected {
    pub transfers: Vec<Transfer>,
    pub missing: Vec<Missing>,
    /// Detected series that are these same transfers (index in `series`).
    pub replaced: HashSet<usize>,
}

impl Expected {
    /// What the overdraft alert must say about the transfers left out.
    pub fn note(&self) -> Option<String> {
        if self.missing.contains(&Missing::Plan) {
            return Some("Vos virements vers ce compte ne sont pas comptés : enregistre le mois dans Compte commun.".into());
        }
        let names: Vec<&str> = self
            .missing
            .iter()
            .filter_map(|m| match m {
                Missing::Day(n) => Some(n.as_str()),
                Missing::Plan => None,
            })
            .collect();
        match names[..] {
            [] => None,
            [one] => Some(format!(
                "Le virement de {one} n'est pas compté : indique son jour dans Compte commun."
            )),
            _ => Some(format!(
                "Les virements de {} ne sont pas comptés : indique leur jour dans Compte commun.",
                names.join(" et ")
            )),
        }
    }
}

// ------------------------------------------------------------------ dates

/// Position of a day around the month it feeds: the 28th is −3 (it feeds the
/// next month), the 2nd is 2. Lets a median span the end of a month.
fn position(day: u32) -> i32 {
    if day >= NEXT_MONTH_FROM {
        day as i32 - 31
    } else {
        day as i32
    }
}

/// First day of the month fed by a transfer made on `d`.
fn fed_month(d: NaiveDate) -> NaiveDate {
    let first = d.with_day(1).unwrap_or(d);
    if d.day() >= NEXT_MONTH_FROM {
        next_month(first)
    } else {
        first
    }
}

fn next_month(first: NaiveDate) -> NaiveDate {
    first.checked_add_months(Months::new(1)).unwrap_or(first)
}

fn previous_month(first: NaiveDate) -> NaiveDate {
    first.checked_sub_months(Months::new(1)).unwrap_or(first)
}

/// Date of the transfer that feeds the month starting on `month`.
fn due_date(month: NaiveDate, day: u32) -> NaiveDate {
    if day >= NEXT_MONTH_FROM {
        on_day(previous_month(month), day)
    } else {
        on_day(month, day)
    }
}

/// A transfer for a month arrives between the 20th of the previous month and
/// the end of the month (same window as `joint::match_received`).
fn window(month: NaiveDate) -> (NaiveDate, NaiveDate) {
    (
        on_day(previous_month(month), NEXT_MONTH_FROM),
        next_month(month),
    )
}

/// Median day of transactions, keeping the largest one of each month fed.
/// Needs two months: a single date is not a habit.
fn usual_day(seen: impl Iterator<Item = (NaiveDate, Cents)>) -> Option<u32> {
    let mut by_month: BTreeMap<NaiveDate, (Cents, NaiveDate)> = BTreeMap::new();
    for (date, amount) in seen {
        let slot = by_month.entry(fed_month(date)).or_insert((amount, date));
        if amount > slot.0 {
            *slot = (amount, date);
        }
    }
    if by_month.len() < 2 {
        return None;
    }
    let mut p: Vec<i32> = by_month.values().map(|v| position(v.1.day())).collect();
    p.sort_unstable();
    let mid = p[p.len() / 2];
    Some(if mid <= 0 { mid + 31 } else { mid } as u32)
}

// ------------------------------------------------------------------ matching

/// Something that may be a planned transfer: a credit, an order or a series.
struct Candidate {
    amount_cents: Cents,
    /// The only household member named in the label.
    named: Option<i64>,
    /// Classified as something else than a transfer (salary, refund…): only
    /// the exact amount or the person's name can make it a match.
    other_kind: bool,
}

fn is_other_kind(c: OpCategory) -> bool {
    matches!(c, OpCategory::Income(_) | OpCategory::Expense(_))
}

fn within(a: Cents, b: Cents, pct: Cents) -> bool {
    (a - b).abs() * 100 <= b.abs() * pct
}

/// Shares `candidates` out among the `planned` transfers (person, amount).
/// Returns what is left to expect from each person, and the candidates used.
///
/// By exact amount, then by first name, then by close amount (`pct` %), and
/// finally a single credit for everybody's total. `partial`: the named credits
/// add up (a transfer made in two goes); otherwise one of at least half the
/// amount stands for the whole transfer.
fn share_out(
    planned: &[(i64, Cents)],
    candidates: &[Candidate],
    pct: Cents,
    partial: bool,
) -> (Vec<Cents>, HashSet<usize>) {
    let mut left: Vec<Cents> = planned.iter().map(|p| p.1).collect();
    let mut used: HashSet<usize> = HashSet::new();
    // Those naming the person first, so that two equal transfers don't swap.
    for named_only in [true, false] {
        for (i, (person, amount)) in planned.iter().enumerate() {
            if left[i] == 0 {
                continue;
            }
            let hit = candidates.iter().enumerate().find(|(k, c)| {
                !used.contains(k)
                    && (c.amount_cents - amount).abs() <= 100
                    && if named_only {
                        c.named == Some(*person)
                    } else {
                        c.named.is_none()
                    }
            });
            if let Some((k, _)) = hit {
                used.insert(k);
                left[i] = 0;
            }
        }
    }
    for (i, (person, amount)) in planned.iter().enumerate() {
        for (k, c) in candidates.iter().enumerate() {
            if left[i] == 0 || used.contains(&k) || c.named != Some(*person) {
                continue;
            }
            if partial {
                used.insert(k);
                left[i] = (left[i] - c.amount_cents).max(0);
                if left[i] * 10 <= *amount {
                    left[i] = 0;
                }
            } else if c.amount_cents * 2 >= *amount {
                used.insert(k);
                left[i] = 0;
            }
        }
    }
    for (i, (_, amount)) in planned.iter().enumerate() {
        if left[i] != *amount {
            continue;
        }
        let hit = candidates.iter().enumerate().find(|(k, c)| {
            !used.contains(k)
                && c.named.is_none()
                && !c.other_kind
                && within(c.amount_cents, *amount, pct)
        });
        if let Some((k, _)) = hit {
            used.insert(k);
            left[i] = 0;
        }
    }
    let total: Cents = left.iter().sum();
    if left.iter().filter(|l| **l > 0).count() >= 2
        && let Some((k, _)) = candidates.iter().enumerate().find(|(k, c)| {
            !used.contains(k)
                && c.named.is_none()
                && !c.other_kind
                && within(c.amount_cents, total, 10)
        })
    {
        used.insert(k);
        left.fill(0);
    }
    (left, used)
}

// ------------------------------------------------------------------ history

/// Whole transactions (a split one counts once, for its total).
fn whole(o: &Operation) -> Option<Cents> {
    match o.split {
        Some(s) if s.index > 0 => None,
        Some(s) => Some(s.total_cents),
        None => Some(o.amount_cents),
    }
}

/// Past transfers of a person to the joint account: the credits naming them,
/// and those of exactly the planned amount.
fn past_transfers(
    inp: &JointInput,
    person: i64,
    ops: &[Operation],
    cats: &[OpCategory],
    today: NaiveDate,
) -> Vec<(NaiveDate, Cents)> {
    let since = today
        .checked_sub_months(Months::new(HISTORY_MONTHS))
        .unwrap_or(today);
    ops.iter()
        .zip(cats)
        .filter(|(o, _)| o.account_id == inp.account_id && o.date > since && o.date <= today)
        .filter_map(|(o, c)| Some((o, c, whole(o).filter(|a| *a > 0)?)))
        .filter(|(o, c, amount)| {
            match inp.attribution.named_in(&o.full_label()) {
                Some(p) => p == person && !is_other_kind(**c),
                None => {
                    let month = joint::month_key(fed_month(o.date));
                    inp.plans.iter().filter(|p| p.month == month).any(|p| {
                        let same =
                            |c: &&joint::Contribution| (c.amount_cents - amount).abs() <= 100;
                        // Two people transferring the same amount: nothing says whose it is.
                        p.contributions.iter().filter(same).count() == 1
                            && p.contributions
                                .iter()
                                .find(same)
                                .is_some_and(|c| c.person_id == person)
                    })
                }
            }
        })
        .map(|(o, _, amount)| (o.date, amount))
        .collect()
}

/// Salaries received by a person: account, date, amount.
fn salaries(
    inp: &JointInput,
    person: i64,
    ops: &[Operation],
    cats: &[OpCategory],
    today: NaiveDate,
) -> Vec<(i64, NaiveDate, Cents)> {
    let since = today
        .checked_sub_months(Months::new(HISTORY_MONTHS))
        .unwrap_or(today);
    ops.iter()
        .zip(cats)
        .filter(|(o, c)| {
            **c == OpCategory::Income(IncomeKind::Salary) && o.date > since && o.date <= today
        })
        .filter_map(|(o, _)| Some((o, whole(o).filter(|a| *a > 0)?)))
        .filter(|(o, _)| inp.attribution.earner_of(&Flow::from(*o)) == Some(person))
        .map(|(o, amount)| (o.account_id, o.date, amount))
        .collect()
}

/// Usual transfer day of each person who funds the account.
pub fn transfer_days(
    inp: &JointInput,
    ops: &[Operation],
    cats: &[OpCategory],
    today: NaiveDate,
) -> Vec<TransferDay> {
    inp.persons
        .iter()
        .map(|(id, _)| {
            let found = inp
                .days
                .get(id)
                .map(|d| (*d, DaySource::Entered))
                .or_else(|| {
                    let past = past_transfers(inp, *id, ops, cats, today);
                    Some((usual_day(past.into_iter())?, DaySource::History))
                })
                .or_else(|| {
                    let pay = salaries(inp, *id, ops, cats, today);
                    let day = usual_day(pay.into_iter().map(|(_, d, a)| (d, a)))?;
                    Some((day, DaySource::Salary))
                });
            TransferDay {
                person_id: *id,
                day: found.map(|f| f.0),
                source: found.map(|f| f.1),
            }
        })
        .collect()
}

/// Tracked current account a person's transfers leave from: the one a past
/// transfer left, otherwise the one their salary lands on, otherwise theirs.
fn origin(
    inp: &JointInput,
    person: i64,
    accounts: &[Account],
    ops: &[Operation],
    cats: &[OpCategory],
    today: NaiveDate,
) -> Option<(i64, bool)> {
    let current = |id: i64| {
        id != inp.account_id
            && accounts
                .iter()
                .any(|a| a.id == id && a.kind == AccountKind::CurrentAccount && !a.archived)
    };
    let mut past = past_transfers(inp, person, ops, cats, today);
    past.sort_unstable();
    let paid_from = past.iter().rev().find_map(|(date, amount)| {
        ops.iter()
            .find(|o| {
                current(o.account_id)
                    && whole(o) == Some(-amount)
                    && (o.date - *date).num_days().abs() <= 3
            })
            .map(|o| o.account_id)
    });
    if let Some(id) = paid_from {
        return Some((id, true));
    }
    let salary = salaries(inp, person, ops, cats, today)
        .into_iter()
        .filter(|s| current(s.0))
        .max_by_key(|s| s.1);
    if let Some((id, _, _)) = salary {
        return Some((id, true));
    }
    let mut own: Vec<i64> = inp
        .attribution
        .sole_owner
        .iter()
        .filter(|(id, p)| **p == person && current(**id))
        .map(|(id, _)| *id)
        .collect();
    own.sort_unstable();
    Some((*own.first()?, own.len() == 1))
}

// ------------------------------------------------------------------ plan

/// Planned amount of each person for the month starting on `month`.
fn planned(inp: &JointInput, month: NaiveDate) -> Option<Vec<(i64, Cents)>> {
    let key = joint::month_key(month);
    let amounts = |p: &Plan| -> Vec<(i64, Cents)> {
        p.contributions
            .iter()
            .filter(|c| c.amount_cents > 0)
            .map(|c| (c.person_id, c.amount_cents))
            .collect()
    };
    if let Some(p) = inp.plans.iter().find(|p| p.month == key) {
        return Some(amounts(p));
    }
    let oldest = joint::month_key(month.checked_sub_months(Months::new(CARRY_MONTHS))?);
    let last = inp
        .plans
        .iter()
        .rfind(|p| p.month < key && p.month >= oldest)?;
    // The balance deducted that month says nothing about this one.
    let input = PlanInput {
        month: key,
        budget_cents: last.budget_cents,
        mode: last.mode,
        deduct_balance: false,
        cushion_cents: last.cushion_cents,
        rounding_cents: last.rounding_cents,
        participants: last
            .contributions
            .iter()
            .map(|c| Participant {
                person_id: c.person_id,
                income_cents: c.income_cents,
                share_bp: c.share_bp,
                paid: false,
            })
            .collect(),
        note: String::new(),
    };
    joint::compute(&input, None).ok().map(|p| amounts(&p))
}

/// Transfers still expected on the joint account between `from` and `to`
/// (`from` a few days in the past, for those not seen yet).
#[allow(clippy::too_many_arguments)]
pub fn expected(
    inp: &JointInput,
    accounts: &[Account],
    ops: &[Operation],
    cats: &[OpCategory],
    series: &[Series],
    orders: &[StandingOrder],
    (from, to): (NaiveDate, NaiveDate),
    today: NaiveDate,
) -> Expected {
    let mut out = Expected::default();
    let named = |label: &str| inp.attribution.named_in(label);
    let active = |o: &&StandingOrder, account: i64, inflow: bool| {
        o.account_id == account && !o.paused && (o.amount_cents > 0) == inflow
    };
    let days = transfer_days(inp, ops, cats, today);

    // The last month fed by a transfer made on `to`.
    let last_month = fed_month(to);
    let mut month = fed_month(from);
    let mut months = vec![];
    while month <= last_month {
        months.push(month);
        month = next_month(month);
    }

    // No plan to rely on: say so, unless other inflows are already expected.
    if months.iter().all(|m| planned(inp, *m).is_none()) {
        let fed = orders
            .iter()
            .any(|o| active(&o, inp.account_id, true) && o.next_due(today).is_some())
            || series
                .iter()
                .any(|s| s.account_id == inp.account_id && s.amount_cents > 0);
        if !fed && inp.persons.len() >= 2 {
            out.missing.push(Missing::Plan);
        }
        return out;
    }

    let mut received: Vec<(NaiveDate, usize, Cents)> = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.account_id == inp.account_id && o.date <= today)
        .filter_map(|(i, o)| Some((o.date, i, whole(o).filter(|a| *a > 0)?)))
        .collect();
    received.sort_unstable();
    let mut taken: HashSet<usize> = HashSet::new();
    let mut unknown: BTreeSet<i64> = BTreeSet::new();

    // One month earlier, so that a late transfer isn't taken for the next one.
    let first = months.first().map(|m| previous_month(*m));
    for month in first.into_iter().chain(months.iter().copied()) {
        let Some(plan) = planned(inp, month) else {
            continue;
        };
        let (start, end) = window(month);
        // Explicit standing orders come first: they carry their own date.
        let entered: Vec<Candidate> = orders
            .iter()
            .filter(|o| active(o, inp.account_id, true))
            .filter(|o| {
                !o.occurrences(start, end.pred_opt().unwrap_or(end))
                    .is_empty()
            })
            .map(|o| Candidate {
                amount_cents: o.amount_cents,
                named: named(&format!("{} {}", o.label, o.match_label)),
                other_kind: false,
            })
            .collect();
        let (left, _) = share_out(&plan, &entered, 20, false);
        let plan: Vec<(i64, Cents)> = plan
            .iter()
            .zip(&left)
            .filter(|(_, l)| **l > 0)
            .map(|(p, _)| *p)
            .collect();

        let arrived: Vec<&(NaiveDate, usize, Cents)> = received
            .iter()
            .filter(|(d, i, _)| {
                *d >= start
                    && *d < end
                    && !taken.contains(i)
                    && !orders
                        .iter()
                        .any(|o| active(&o, inp.account_id, true) && o.matches(&ops[*i]))
            })
            .collect();
        let credits: Vec<Candidate> = arrived
            .iter()
            .map(|(_, i, amount)| Candidate {
                amount_cents: *amount,
                named: named(&ops[*i].full_label()),
                other_kind: is_other_kind(cats[*i]),
            })
            .collect();
        let (left, used) = share_out(&plan, &credits, 10, true);
        taken.extend(used.iter().map(|k| arrived[*k].1));
        if Some(month) == first {
            continue;
        }

        // A salary paid straight into the joint account is already forecast:
        // that person's share comes out of it.
        let salaried = |person: i64| {
            series.iter().any(|s| {
                s.account_id == inp.account_id
                    && s.category == OpCategory::Income(IncomeKind::Salary)
                    && inp.attribution.earner_in(&s.label, s.account_id) == Some(person)
            })
        };
        let (plan, left): (Vec<(i64, Cents)>, Vec<Cents>) = plan
            .into_iter()
            .zip(left)
            .filter(|((p, _), _)| !salaried(*p))
            .unzip();

        // Detected series that are these transfers: the plan replaces them.
        let habits: Vec<(usize, &Series)> = series
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.account_id == inp.account_id
                    && s.amount_cents > 0
                    && s.category != OpCategory::Income(IncomeKind::Salary)
            })
            .collect();
        let candidates: Vec<Candidate> = habits
            .iter()
            .map(|(_, s)| Candidate {
                amount_cents: s.amount_cents,
                named: named(&s.label),
                other_kind: is_other_kind(s.category),
            })
            .collect();

        let ticked = inp
            .plans
            .iter()
            .find(|p| p.month == joint::month_key(month));
        let last_op = received.last().map(|r| r.0);
        let known_day = |person: i64| {
            days.iter()
                .find(|d| d.person_id == person)
                .and_then(|d| d.day)
        };
        // A series only gives way to transfers whose day is known.
        let dated: Vec<(i64, Cents)> = plan
            .iter()
            .copied()
            .filter(|(p, _)| known_day(*p).is_some())
            .collect();
        let (_, same) = share_out(&dated, &candidates, 20, false);
        out.replaced.extend(same.iter().map(|k| habits[*k].0));
        let undated: Vec<(i64, Cents)> = plan
            .iter()
            .copied()
            .filter(|(p, _)| known_day(*p).is_none())
            .collect();
        let rest: Vec<Candidate> = candidates
            .into_iter()
            .enumerate()
            .filter(|(k, _)| !same.contains(k))
            .map(|(_, c)| c)
            .collect();
        let (undated_left, _) = share_out(&undated, &rest, 20, false);

        for ((person, _), amount) in plan.iter().zip(left) {
            if amount == 0 {
                continue;
            }
            let Some(name) = inp
                .persons
                .iter()
                .find(|(id, _)| id == person)
                .map(|p| p.1.clone())
            else {
                continue;
            };
            // Ticked « viré » on an account without recent transactions: it is
            // in the entered balance.
            let paid = ticked
                .and_then(|p| p.contributions.iter().find(|c| c.person_id == *person))
                .is_some_and(|c| c.paid);
            if paid && last_op.is_none_or(|d| d < start) {
                continue;
            }
            let Some(day) = known_day(*person) else {
                let covered = undated
                    .iter()
                    .zip(&undated_left)
                    .any(|((p, _), l)| p == person && *l == 0);
                if !covered {
                    unknown.insert(*person);
                }
                continue;
            };
            let due = due_date(month, day);
            if due < from || due > to {
                continue;
            }
            let from = origin(inp, *person, accounts, ops, cats, today).map(|(id, certain)| {
                let left_already = ops.iter().any(|o| {
                    o.account_id == id
                        && o.date <= today
                        && (o.date - due).num_days().abs() <= 10
                        && whole(o).is_some_and(|a| a < 0 && (a + amount).abs() <= 100)
                });
                let ordered = orders.iter().any(|o| {
                    active(&o, id, false)
                        && within(-o.amount_cents, amount, 10)
                        && !o.occurrences(start, end).is_empty()
                });
                if certain && !ordered {
                    let habit = series.iter().position(|s| {
                        s.account_id == id
                            && s.amount_cents < 0
                            && matches!(s.category, OpCategory::Internal | OpCategory::Unknown)
                            && within(-s.amount_cents, amount, 10)
                    });
                    out.replaced.extend(habit);
                }
                Origin {
                    account_id: id,
                    certain,
                    settled: left_already || ordered,
                }
            });
            out.transfers.push(Transfer {
                person_id: *person,
                name,
                due,
                amount_cents: amount,
                from,
            });
        }
    }
    out.missing.extend(
        inp.persons
            .iter()
            .filter(|(id, _)| unknown.contains(id))
            .map(|(_, n)| Missing::Day(n.clone())),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::categorize::Categorizer;
    use crate::finance::forecast::{Extras, Forecast, forecast_with};
    use crate::joint::SplitMode;
    use crate::ledger::Earner;
    use std::collections::HashMap;

    const JOINT: i64 = 1;
    const MINE: i64 = 2;
    const ROBIN: i64 = 10;
    const LEA: i64 = 11;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn op(account_id: i64, date: &str, label: &str, amount_cents: Cents) -> Operation {
        Operation {
            account_id,
            date: d(date),
            label: label.into(),
            counterparty: None,
            amount_cents,
            category: None,
            splits: vec![],
            split: None,
            exceptional: false,
        }
    }
    fn plan(month: &str, robin: Cents, lea: Cents) -> Plan {
        let input = PlanInput {
            month: month.into(),
            budget_cents: robin + lea,
            mode: SplitMode::Prorata,
            deduct_balance: false,
            cushion_cents: 0,
            rounding_cents: 1,
            participants: [(ROBIN, robin), (LEA, lea)]
                .map(|(person_id, a)| Participant {
                    person_id,
                    income_cents: a * 2,
                    share_bp: None,
                    paid: false,
                })
                .to_vec(),
            note: String::new(),
        };
        joint::compute(&input, None).unwrap()
    }

    struct Case {
        plans: Vec<Plan>,
        days: BTreeMap<i64, u32>,
        orders: Vec<StandingOrder>,
        ops: Vec<Operation>,
        joint_balance: Cents,
        today: &'static str,
    }

    impl Case {
        /// Salary on the 28th on Robin's account; rent on the 5th on the joint
        /// one. Léa's accounts are not tracked. Today is December 26th, €300
        /// left on the joint account.
        fn new() -> Self {
            let mut ops = vec![];
            for m in ["2026-07", "2026-08", "2026-09", "2026-10", "2026-11"] {
                ops.push(op(
                    MINE,
                    &format!("{m}-28"),
                    "VIR SEPA ACME SALAIRE",
                    300_000,
                ));
                ops.push(op(JOINT, &format!("{m}-05"), "PRLV LOYER AGENCE", -100_000));
            }
            ops.push(op(JOINT, "2026-12-05", "PRLV LOYER AGENCE", -100_000));
            Self {
                plans: vec![plan("2027-01", 90_000, 60_000)],
                days: BTreeMap::new(),
                orders: vec![],
                ops,
                joint_balance: 30_000,
                today: "2026-12-26",
            }
        }

        fn run(&self) -> Forecast {
            let account = |id: i64, name: &str| Account {
                id,
                name: name.into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
                currency: "EUR".into(),
                archived: false,
                created_at: String::new(),
                link_id: None,
            };
            let attribution = Attribution {
                people: vec![
                    Earner {
                        person_id: ROBIN,
                        name: "ROBIN".into(),
                        employers: vec![],
                    },
                    Earner {
                        person_id: LEA,
                        name: "LEA".into(),
                        employers: vec![],
                    },
                ],
                scope: HashSet::new(),
                sole_owner: HashMap::from([(MINE, ROBIN)]),
                ..Default::default()
            };
            let persons = [(ROBIN, "Robin".to_string()), (LEA, "Léa".to_string())];
            let input = JointInput {
                account_id: JOINT,
                persons: &persons,
                plans: &self.plans,
                days: &self.days,
                attribution: &attribution,
            };
            let today = d(self.today);
            let cats = Categorizer::new(&[]).categorize(&self.ops);
            forecast_with(
                &[account(JOINT, "Commun"), account(MINE, "Robin")],
                &HashMap::from([
                    (JOINT, (today, self.joint_balance)),
                    (MINE, (today, 50_000)),
                ]),
                &self.ops,
                &cats,
                &HashMap::from([(JOINT, 1.0), (MINE, 1.0)]),
                &self.orders,
                today,
                &Extras {
                    modes: HashMap::new(),
                    joint: Some(&input),
                },
            )
        }
    }

    fn inflows(f: &Forecast) -> Vec<(NaiveDate, &str, Cents)> {
        f.events
            .iter()
            .filter(|e| e.account_id == JOINT && e.amount_cents > 0)
            .map(|e| (e.date, e.label.as_str(), e.amount_cents))
            .collect()
    }

    fn overdraft(f: &Forecast) -> Option<&crate::finance::forecast::Overdraft> {
        f.overdrafts.iter().find(|o| o.account_id == JOINT)
    }

    #[test]
    fn salary_day_transfers_avoid_the_false_overdraft() {
        let mut c = Case::new();
        c.days.insert(LEA, 2);
        let f = c.run();
        assert_eq!(
            inflows(&f),
            [
                (d("2026-12-28"), "Virement de Robin", 90_000),
                (d("2027-01-02"), "Virement de Léa", 60_000),
            ]
        );
        // €300 + €1,500 − €1,000 of rent: no overdraft.
        assert!(overdraft(&f).is_none());
        // The money leaves Robin's account the same day; Léa's isn't tracked.
        let out: Vec<_> = f
            .events
            .iter()
            .filter(|e| e.account_id == MINE && e.amount_cents < 0)
            .map(|e| (e.date, e.amount_cents))
            .collect();
        assert_eq!(out, [(d("2026-12-28"), -90_000)]);
        // Total: €800 + salary €3,000 + Léa's €600 − rent.
        assert_eq!(f.in_30_days_cents, 80_000 + 300_000 + 60_000 - 100_000);
    }

    #[test]
    fn unknown_day_is_said_not_invented() {
        let mut c = Case::new();
        c.joint_balance = 0;
        let f = c.run();
        assert_eq!(inflows(&f).len(), 1);
        let o = overdraft(&f).expect("Léa's transfer is not counted");
        let note = o.note.as_deref().unwrap();
        assert!(note.contains("virement de Léa n'est pas compté"), "{note}");
        // No plan at all: says to save the month.
        c.plans.clear();
        let f = c.run();
        assert!(inflows(&f).is_empty());
        let note = overdraft(&f).unwrap().note.clone().unwrap();
        assert!(note.contains("enregistre le mois"), "{note}");
        // Neither is an old plan relied on.
        c.plans = vec![plan("2026-06", 90_000, 60_000)];
        assert!(inflows(&c.run()).is_empty());
    }

    #[test]
    fn past_transfers_give_the_day_and_replace_the_detected_series() {
        let mut c = Case::new();
        // The last saved plan is December's: its amounts carry over.
        c.plans = vec![plan("2026-12", 90_000, 60_000)];
        for (m, extra) in [("2026-09", 0), ("2026-10", 1_000), ("2026-11", 2_000)] {
            c.ops.push(op(
                JOINT,
                &format!("{m}-29"),
                "VIREMENT DE ROBIN",
                88_000 + extra,
            ));
            c.ops
                .push(op(JOINT, &format!("{m}-30"), "VIREMENT DE LEA", 60_000));
        }
        let f = c.run();
        assert_eq!(
            inflows(&f),
            [
                (d("2026-12-29"), "Virement de Robin", 90_000),
                (d("2026-12-30"), "Virement de Léa", 60_000),
            ]
        );
    }

    #[test]
    fn received_transfers_are_not_expected_again() {
        let mut c = Case::new();
        c.days.insert(LEA, 28);
        c.today = "2026-12-28";
        // Robin's arrived, not of the exact amount; Léa sent a first part.
        c.ops
            .push(op(JOINT, "2026-12-28", "VIR INST ROBIN", 92_000));
        c.ops.push(op(JOINT, "2026-12-27", "VIR LEA", 20_000));
        let f = c.run();
        assert_eq!(inflows(&f), [(d("2026-12-29"), "Virement de Léa", 40_000)]);
        // Both in one unnamed credit.
        let mut c = Case::new();
        c.days.insert(LEA, 28);
        c.today = "2026-12-28";
        c.ops
            .push(op(JOINT, "2026-12-27", "VIR SEPA RECU", 150_000));
        assert!(inflows(&c.run()).is_empty());
    }

    #[test]
    fn standing_orders_win_over_the_plan() {
        let mut c = Case::new();
        c.days.insert(LEA, 2);
        c.orders = vec![StandingOrder {
            id: 1,
            account_id: JOINT,
            label: "Virement Robin".into(),
            amount_cents: 85_000,
            first_date: d("2026-12-30"),
            ..Default::default()
        }];
        let f = c.run();
        assert_eq!(
            inflows(&f),
            [
                (d("2026-12-30"), "Virement Robin", 85_000),
                (d("2027-01-02"), "Virement de Léa", 60_000),
            ]
        );
    }

    #[test]
    fn salary_paid_into_the_joint_account_is_not_doubled() {
        let mut c = Case::new();
        c.days.insert(LEA, 28);
        for m in ["2026-09", "2026-10", "2026-11"] {
            c.ops.push(op(
                JOINT,
                &format!("{m}-27"),
                "VIR SALAIRE LEA DUPONT",
                180_000,
            ));
        }
        let f = c.run();
        assert_eq!(
            inflows(&f).iter().map(|i| i.2).collect::<Vec<_>>(),
            [180_000, 90_000]
        );
    }

    #[test]
    fn days_span_the_end_of_the_month() {
        let days = ["2026-09-30", "2026-11-01", "2026-12-02", "2026-12-28"].map(|x| (d(x), 1));
        assert_eq!(usual_day(days.into_iter()), Some(1));
        assert_eq!(usual_day([(d("2026-12-02"), 1)].into_iter()), None);
        assert_eq!(due_date(d("2027-03-01"), 30), d("2027-02-28"));
        assert_eq!(due_date(d("2027-03-01"), 3), d("2027-03-03"));
    }
}
