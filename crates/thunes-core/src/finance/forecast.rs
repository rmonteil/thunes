//! Current-account balance forecast: 30 days ahead and at month end.
//!
//! - **Recurring transactions** (salary, rent, direct debits, standing
//!   transfers) are detected in the history: same account, same label
//!   (without its numbers), same direction, every month, stable amount. This
//!   is the app's only detector: the budget's subscription list reads it too.
//! - **Everyday spending** (card, one-off purchases) is smoothed per day,
//!   based on the last 90 days excluding recurring transactions.
//! - **Standing orders** entered or confirmed by the user (`crate::standing`)
//!   take priority: they replace the detected series they cover and add
//!   quarterly or yearly payments. A suspended standing order silences its
//!   series.
//! - **Joint account**: the transfers planned in « Compte commun » are expected
//!   on their usual day (`super::joint_transfers`), and leave the account that
//!   pays them.
//! - An account **rarely used** has no habits to carry forward: only expected
//!   transactions count. Each account can override this (`ForecastMode`).
//! - An **overdraft** is announced as soon as an account would go below zero,
//!   with the transfer that would avoid it.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::Serialize;

use super::categorize::{OpCategory, Operation, label_stem};
use super::joint_transfers::{Expected, JointInput, expected};
use super::profile::{ExpenseKind, ForecastMode};
use crate::model::{Account, AccountKind, Cents};
use crate::standing::StandingOrder;

/// A transaction that recurs every month.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Series {
    pub account_id: i64,
    /// Label without its numbers ("PRLV NETFLIX").
    pub label: String,
    /// Usual signed amount (median of the latest occurrences).
    pub amount_cents: Cents,
    /// Usual day of the month.
    pub day: u32,
    /// Number of distinct months in which it appeared.
    pub months: u32,
    pub last_date: NaiveDate,
    pub category: OpCategory,
}

impl Series {
    fn key(&self) -> (i64, String, bool) {
        (self.account_id, self.label.clone(), self.amount_cents > 0)
    }
}

fn month_index(d: NaiveDate) -> i32 {
    d.year() * 12 + d.month0() as i32
}

/// Day `day` of the month of `d`, clamped to the last day of the month if needed.
pub(crate) fn on_day(d: NaiveDate, day: u32) -> NaiveDate {
    let first = d.with_day(1).unwrap_or(d);
    let last = month_end(d).day();
    first.with_day(day.clamp(1, last)).unwrap_or(first)
}

pub fn month_end(d: NaiveDate) -> NaiveDate {
    let first = d.with_day(1).unwrap_or(d);
    first
        .checked_add_months(Months::new(1))
        .map_or(d, |n| n - Days::new(1))
}

/// An outflow of more than 3 times the median is a one-off: excluded from everyday spending.
const ONE_OFF_FACTOR: Cents = 3;

fn median(mut v: Vec<i64>) -> i64 {
    v.sort_unstable();
    match v.len() {
        0 => 0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2,
    }
}

/// Detects the monthly transactions among `ops` (categories `cats`, in the
/// same order) that are still active at date `reference`.
///
/// Criteria: at least 3 distinct months, 3 of them within the last 6 months,
/// no more than once per month (one duplicate tolerated), at least 80 % of
/// the latest amounts within ±10 % (outflows) or ±20 % (inflows: bonuses,
/// overtime) of the median, and seen less than 45 days ago.
pub fn recurring_series(
    ops: &[Operation],
    cats: &[OpCategory],
    reference: NaiveDate,
) -> Vec<Series> {
    type Seen = Vec<(NaiveDate, Cents, OpCategory)>;
    let mut groups: HashMap<(i64, String, bool), Seen> = HashMap::new();
    for (o, c) in ops.iter().zip(cats) {
        // Split transaction: a single occurrence, for its total amount
        // (category of the first share).
        let amount = match o.split {
            Some(s) if s.index > 0 => continue,
            Some(s) => s.total_cents,
            None => o.amount_cents,
        };
        if amount == 0 || o.date > reference {
            continue;
        }
        let stem = label_stem(&o.full_label());
        if stem.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            continue;
        }
        groups
            .entry((o.account_id, stem, amount > 0))
            .or_default()
            .push((o.date, amount, *c));
    }
    let ref_month = month_index(reference);
    let mut out: Vec<Series> = groups
        .into_iter()
        .filter_map(|((account_id, label, credit), mut v)| {
            v.sort_by_key(|x| x.0);
            let months: HashSet<i32> = v.iter().map(|x| month_index(x.0)).collect();
            if months.len() < 3 || v.len() > months.len() + 1 {
                return None;
            }
            let last = *v.last()?;
            if (reference - last.0).num_days() > 45 {
                return None;
            }
            let recent = months.iter().filter(|m| ref_month - **m < 6).count();
            if recent < 3 {
                return None;
            }
            let tail: Vec<_> = v.iter().rev().take(6).collect();
            let med = median(tail.iter().map(|x| x.1).collect());
            let tol = if credit { 0.2 } else { 0.1 };
            let close = tail
                .iter()
                .filter(|x| ((x.1 - med).abs() as f64) <= med.abs() as f64 * tol)
                .count();
            if (close as f64) < tail.len() as f64 * 0.8 {
                return None;
            }
            let day = median(tail.iter().map(|x| x.0.day() as i64).collect()) as u32;
            Some(Series {
                account_id,
                label,
                amount_cents: med,
                day,
                months: months.len() as u32,
                last_date: last.0,
                category: last.2,
            })
        })
        .collect();
    out.sort_by_key(|s| (std::cmp::Reverse(s.amount_cents.abs()), s.label.clone()));
    out
}

// ------------------------------------------------------------------ forecast

/// An expected transaction.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    pub date: NaiveDate,
    pub account_id: i64,
    pub label: String,
    pub amount_cents: Cents,
    pub category: OpCategory,
    /// Expected for more than 3 business days and still not seen on the account.
    pub late: bool,
    /// Date on which it was expected. Equal to `date`, except for a payment
    /// already past and not yet seen: `date` is then the day after the last
    /// known day (for the balance computation), `due` the real date to display.
    pub due: NaiveDate,
    /// Standing order the payment comes from; absent = detected in the history.
    pub standing_id: Option<i64>,
    /// Transfer to the joint account, from the plan of « Compte commun ».
    pub joint: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DayPoint {
    pub date: NaiveDate,
    pub balance_cents: Cents,
}

/// Overdraft announced on an account.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Overdraft {
    pub account_id: i64,
    pub account_name: String,
    /// First day below zero.
    pub date: NaiveDate,
    /// Lowest point over the period, and its date.
    pub lowest_cents: Cents,
    pub lowest_date: NaiveDate,
    /// Recommended transfer (rounded up to the next €50) to stay above zero.
    pub top_up_cents: Cents,
    /// Largest outflow expected on that day or just before: what tips it over.
    pub cause: Option<String>,
    /// Everyday spending carried forward weighs in this forecast.
    pub habits: bool,
    /// Transfers left out of the forecast, and what to fill in (joint account).
    pub note: Option<String>,
}

/// What becomes of an account's past purchases in its forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Habits {
    /// Carried forward, spread over each day.
    #[serde(rename = "comptees")]
    Counted,
    /// Too few of them to be a habit.
    #[serde(rename = "rares")]
    Rare,
    /// Left out by the user.
    #[serde(rename = "exclues")]
    Excluded,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AccountForecast {
    pub account_id: i64,
    pub name: String,
    /// Starting balance (last known balance, plus the transactions since then).
    pub balance_cents: Cents,
    pub balance_date: NaiveDate,
    /// Balance too old (more than 7 days): the forecast starts from there.
    pub stale: bool,
    pub end_of_month_cents: Cents,
    /// Balance after the transactions expected by month end (direct debits,
    /// transfers, salary), without everyday spending: the "upcoming balance".
    pub after_upcoming_cents: Cents,
    pub in_30_days_cents: Cents,
    pub lowest_cents: Cents,
    pub lowest_date: NaiveDate,
    /// Smoothed everyday spending, per month (positive).
    pub everyday_monthly_cents: Cents,
    pub habits: Habits,
    pub overdraft: Option<Overdraft>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Forecast {
    /// False if there is neither a current account with a balance, nor transactions.
    pub available: bool,
    pub month_end: Option<NaiveDate>,
    pub horizon_end: Option<NaiveDate>,
    /// Current accounts in scope, each in full (an overdraft belongs to the account).
    pub accounts: Vec<AccountForecast>,
    /// Total of the current accounts, weighted by the scope's share.
    pub daily: Vec<DayPoint>,
    pub balance_cents: Cents,
    pub end_of_month_cents: Cents,
    /// Upcoming balance (transactions expected by month end, without everyday spending).
    pub after_upcoming_cents: Cents,
    /// Outflows expected by month end (positive), without transfers between
    /// one's own accounts: money already committed, removed from the "true available".
    pub upcoming_out_cents: Cents,
    pub in_30_days_cents: Cents,
    /// Transactions expected from today to the end of the period, by date.
    pub events: Vec<Event>,
    /// Smoothed everyday spending of all accounts, per month.
    pub everyday_monthly_cents: Cents,
    pub overdrafts: Vec<Overdraft>,
}

/// The European payment system (TARGET) is closed on weekends, January 1st,
/// Good Friday, Easter Monday, May 1st, December 25th and 26th: no direct
/// debit is settled on those days.
/// <https://www.ecb.europa.eu/press/pr/date/2000/html/pr001214_4.fr.html>
pub(crate) fn is_bank_day(d: NaiveDate) -> bool {
    use chrono::Weekday;
    if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
        return false;
    }
    let easter = easter_sunday(d.year());
    let fixed = matches!((d.month(), d.day()), (1, 1) | (5, 1) | (12, 25) | (12, 26));
    !(fixed
        || Some(d) == easter.map(|e| e - Days::new(2))
        || Some(d) == easter.map(|e| e + Days::new(1)))
}

/// Easter Sunday (Gregorian calendar, Meeus algorithm).
fn easter_sunday(y: i32) -> Option<NaiveDate> {
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(y, month as u32, day as u32)
}

/// Bank business days after `from`, up to and including `to`.
pub(crate) fn bank_days_after(from: NaiveDate, to: NaiveDate) -> i64 {
    from.iter_days()
        .skip(1)
        .take_while(|d| *d <= to)
        .filter(|d| is_bank_day(*d))
        .count() as i64
}

/// A payment not yet seen is only "late" after 3 business days: a direct
/// debit falling on a weekend goes through the next business day, and the
/// bank often takes a day or two to show it (variable loan amount, "upcoming"
/// transaction not yet booked).
pub const LATE_AFTER_BANK_DAYS: i64 = 3;

/// What is known about the account: the last balance and the last transaction seen.
#[derive(Clone, Copy)]
struct Known {
    /// Start date of the forecast (last balance, or a more recent transaction).
    start: NaiveDate,
    /// Date of the last known balance.
    balance: NaiveDate,
    /// Date of the last known transaction on the account.
    ops_until: Option<NaiveDate>,
}

impl Known {
    /// Payment `due` passed without a recognized transaction. If no transaction
    /// of the account is known at that date while the balance is more recent
    /// (synced balance, transactions imported from an older statement), it is
    /// probably already in that balance: don't count it a second time.
    fn blind(&self, due: NaiveDate) -> bool {
        self.balance >= due && self.ops_until.is_none_or(|d| d < due)
    }
}

/// Payment `due` already past on the last known day `start`, not yet seen:
/// it remains expected on the day after `start` (for the balance), and is
/// only late beyond the grace period. `start` rather than today: after an old
/// sync, the transaction may have gone through without us knowing.
fn overdue(due: NaiveDate, start: NaiveDate) -> (NaiveDate, bool) {
    (
        start + Days::new(1),
        bank_days_after(due, start) > LATE_AFTER_BANK_DAYS,
    )
}

/// Next payments of a series after `start`, up to and including `end`:
/// (computation date, expected date, late).
fn schedule(s: &Series, known: Known, end: NaiveDate) -> Vec<(NaiveDate, NaiveDate, bool)> {
    let start = known.start;
    let mut out = vec![];
    let mut next = on_day(
        s.last_date
            .checked_add_months(Months::new(1))
            .unwrap_or(s.last_date),
        s.day,
    );
    // Expected before the start date and not yet seen: still expected
    // (one week at most), otherwise that month is considered skipped.
    while next <= start {
        if (start - next).num_days() <= 7 && !known.blind(next) {
            let (date, late) = overdue(next, start);
            out.push((date, next, late));
        }
        next = on_day(
            next.checked_add_months(Months::new(1)).unwrap_or(end),
            s.day,
        );
    }
    while next <= end {
        out.push((next, next, false));
        next = on_day(
            next.checked_add_months(Months::new(1))
                .unwrap_or(end + Days::new(1)),
            s.day,
        );
        if next <= start {
            break;
        }
    }
    out
}

/// A standing-order payment not yet seen remains expected for
/// `STANDING_WAIT_DAYS` days (it was entered or confirmed: it carries more
/// weight than a detected habit), then the month is considered skipped.
const STANDING_WAIT_DAYS: u64 = crate::standing::MATCH_DAYS as u64;

/// Payments of the account's active standing orders, from `start` (excluded)
/// to `end`. A payment already seen on the account (transaction recognized
/// within ±10 days) is not counted twice; a past payment not yet seen remains
/// expected tomorrow, and is only late after 3 business days.
fn standing_events(
    orders: &[StandingOrder],
    account_id: i64,
    mine: &[(&Operation, &OpCategory)],
    known: Known,
    end: NaiveDate,
    today: NaiveDate,
) -> Vec<Event> {
    let start = known.start;
    let ops: Vec<Operation> = mine.iter().map(|(o, _)| (*o).clone()).collect();
    let mut out = vec![];
    for so in orders
        .iter()
        .filter(|o| o.account_id == account_id && !o.paused)
    {
        let category = so.category.unwrap_or(OpCategory::Unknown);
        for due in so.occurrences(start - Days::new(STANDING_WAIT_DAYS), end) {
            if so.paid(due, &ops, today) || (due <= start && known.blind(due)) {
                continue;
            }
            let (date, late) = if due <= start {
                overdue(due, start)
            } else {
                (due, false)
            };
            out.push(Event {
                date,
                account_id,
                label: so.label.clone(),
                amount_cents: so.amount_cents,
                category,
                late,
                due,
                standing_id: Some(so.id),
                joint: false,
            });
        }
    }
    out
}

fn round_up_50(cents: Cents) -> Cents {
    let step = 50_00;
    ((cents + step - 1) / step).max(1) * step
}

/// Everyday purchases are a habit when they fall in at least 2 weeks out of 5,
/// and in 3 different weeks: a few purchases, or a single busy week, say
/// nothing about the coming month.
fn is_habit(days: impl Iterator<Item = NaiveDate>, start: NaiveDate, covered: i64) -> bool {
    let weeks: HashSet<i64> = days.map(|d| (start - d).num_days() / 7).collect();
    let total = (covered + 6) / 7;
    weeks.len() >= 3 && weeks.len() as i64 * 5 >= total * 2
}

/// What completes the transactions: per-account choices, joint account.
#[derive(Default)]
pub struct Extras<'a> {
    pub modes: HashMap<i64, ForecastMode>,
    pub joint: Option<&'a JointInput<'a>>,
}

#[cfg(test)]
pub fn forecast(
    accounts: &[Account],
    balances: &HashMap<i64, (NaiveDate, Cents)>,
    ops: &[Operation],
    cats: &[OpCategory],
    weights: &HashMap<i64, f64>,
    orders: &[StandingOrder],
    today: NaiveDate,
) -> Forecast {
    forecast_with(
        accounts,
        balances,
        ops,
        cats,
        weights,
        orders,
        today,
        &Extras::default(),
    )
}

/// Events of the joint account's transfers on account `account_id`: the money
/// arriving, or leaving the account that pays. Transfers whose departure cannot
/// be placed go to `untraced` (account, date, amount): they stay neutral in the total.
fn transfer_events(
    planned: &Expected,
    joint_id: i64,
    account_id: i64,
    events: &[Event],
    mine: &[(&Operation, &OpCategory)],
    known: Known,
    untraced: &mut Vec<(i64, NaiveDate, Cents)>,
) -> Vec<Event> {
    let start = known.start;
    let mut out = vec![];
    for t in &planned.transfers {
        // Passed for more than 10 days, or probably in the balance already.
        if t.due <= start
            && ((start - t.due).num_days() > STANDING_WAIT_DAYS as i64 || known.blind(t.due))
        {
            continue;
        }
        let (date, late) = if t.due <= start {
            overdue(t.due, start)
        } else {
            (t.due, false)
        };
        let event = |label: String, amount_cents: Cents| Event {
            date,
            account_id,
            label,
            amount_cents,
            category: OpCategory::Internal,
            late,
            due: t.due,
            standing_id: None,
            joint: true,
        };
        if account_id == joint_id {
            out.push(event(format!("Virement de {}", t.name), t.amount_cents));
            continue;
        }
        let Some(from) = t.from.filter(|f| f.account_id == account_id && !f.settled) else {
            continue;
        };
        // The transfer follows the salary: without a salary seen or expected
        // there, taking the money out would announce a false overdraft.
        let near = |d: NaiveDate| (-3..=15).contains(&(t.due - d).num_days());
        let funded = events
            .iter()
            .any(|e| e.amount_cents >= t.amount_cents && near(e.date))
            || mine
                .iter()
                .any(|(o, _)| o.amount_cents >= t.amount_cents && near(o.date));
        if from.certain && funded {
            out.push(event(
                "Virement vers le compte commun".into(),
                -t.amount_cents,
            ));
        } else {
            untraced.push((account_id, date, t.amount_cents));
        }
    }
    out
}

/// Forecasts the balance of each current account in scope (`weights` > 0).
///
/// `balances`: last known balance of each account (date, cents).
/// `cats`: category of each transaction (same order as `ops`).
/// `orders`: standing orders (all of them, suspended ones included).
#[allow(clippy::too_many_arguments)]
pub fn forecast_with(
    accounts: &[Account],
    balances: &HashMap<i64, (NaiveDate, Cents)>,
    ops: &[Operation],
    cats: &[OpCategory],
    weights: &HashMap<i64, f64>,
    orders: &[StandingOrder],
    today: NaiveDate,
    extras: &Extras,
) -> Forecast {
    let month_end_d = month_end(today);
    let horizon = (today + Days::new(30)).max(month_end_d);
    let in_30 = today + Days::new(30);
    let current: Vec<&Account> = accounts
        .iter()
        .filter(|a| {
            a.kind == AccountKind::CurrentAccount
                && !a.archived
                && weights.get(&a.id).copied().unwrap_or(0.0) > 0.0
        })
        .collect();
    // A series covered by a standing order gives way to it.
    let series: Vec<Series> = recurring_series(ops, cats, today)
        .into_iter()
        .filter(|s| !orders.iter().any(|o| o.covers(s)))
        .collect();
    let regular: HashSet<(i64, String, bool)> = series.iter().map(Series::key).collect();
    let transfers = extras.joint.map(|j| {
        let from = today - Days::new(STANDING_WAIT_DAYS);
        (
            j.account_id,
            expected(
                j,
                accounts,
                ops,
                cats,
                &series,
                orders,
                (from, horizon),
                today,
            ),
        )
    });
    let is_transfer = |i: usize| {
        transfers
            .as_ref()
            .is_some_and(|t| t.1.replaced.contains(&i))
    };
    let mut untraced: Vec<(i64, NaiveDate, Cents)> = vec![];

    let mut out = Forecast {
        month_end: Some(month_end_d),
        horizon_end: Some(horizon),
        ..Default::default()
    };
    let mut total: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for a in current {
        let Some(&(bal_date, bal)) = balances.get(&a.id) else {
            continue;
        };
        let w = weights.get(&a.id).copied().unwrap_or(0.0).min(1.0);
        let mine: Vec<(&Operation, &OpCategory)> = ops
            .iter()
            .zip(cats)
            .filter(|(o, _)| o.account_id == a.id)
            .collect();
        // Transactions after the last balance (imported statement, partial sync).
        let after: Vec<_> = mine
            .iter()
            .filter(|(o, _)| o.date > bal_date && o.date <= today)
            .collect();
        let start = after
            .iter()
            .map(|(o, _)| o.date)
            .max()
            .unwrap_or(bal_date)
            .min(today);
        let known = Known {
            start,
            balance: bal_date,
            ops_until: mine
                .iter()
                .map(|(o, _)| o.date)
                .filter(|d| *d <= today)
                .max(),
        };
        let start_bal = bal + after.iter().map(|(o, _)| o.amount_cents).sum::<Cents>();

        // Everyday spending: non-recurring outflows of the 90 days before the start.
        let first_op = mine.iter().map(|(o, _)| o.date).min();
        let window_start = start - Days::new(90);
        let covered = first_op.map_or(0, |f| (start - f.max(window_start)).num_days());
        let mode = extras.modes.get(&a.id).copied().unwrap_or_default();
        let mut habits = Habits::Counted;
        let everyday_daily = if mode == ForecastMode::PlannedOnly {
            habits = Habits::Excluded;
            0.0
        } else if covered >= 28 {
            // Without taxes (taxe foncière, income tax balance) or large one-off
            // outflows (more than 3 times the median outflow): they don't recur
            // every month and would announce false overdrafts.
            let bought: Vec<(NaiveDate, Cents)> = mine
                .iter()
                .filter(|(o, c)| {
                    o.amount_cents < 0
                        && !o.exceptional
                        && o.date > window_start
                        && o.date <= start
                        && matches!(c, OpCategory::Expense(_) | OpCategory::Unknown)
                        && **c != OpCategory::Expense(ExpenseKind::Taxes)
                        && !regular.contains(&(a.id, label_stem(&o.full_label()), false))
                        && !orders.iter().any(|so| so.matches(o))
                })
                .map(|(o, _)| (o.date, -o.amount_cents))
                .collect();
            let outflows: Vec<Cents> = bought.iter().map(|b| b.1).collect();
            let limit = if outflows.len() >= 5 {
                median(outflows.clone()) * ONE_OFF_FACTOR
            } else {
                Cents::MAX
            };
            let spent: Cents = outflows.iter().filter(|x| **x <= limit).sum();
            if mode != ForecastMode::Habits
                && spent > 0
                && !is_habit(bought.iter().map(|b| b.0), start, covered)
            {
                habits = Habits::Rare;
                0.0
            } else {
                spent as f64 / covered as f64
            }
        } else {
            0.0
        };

        let mut events: Vec<Event> = series
            .iter()
            .enumerate()
            .filter(|(i, s)| s.account_id == a.id && !is_transfer(*i))
            .flat_map(|(_, s)| {
                schedule(s, known, horizon)
                    .into_iter()
                    .map(move |(date, due, late)| Event {
                        date,
                        account_id: a.id,
                        label: s.label.clone(),
                        amount_cents: s.amount_cents,
                        category: s.category,
                        late,
                        due,
                        standing_id: None,
                        joint: false,
                    })
            })
            .collect();
        events.extend(standing_events(orders, a.id, &mine, known, horizon, today));
        if let Some((joint_id, planned)) = &transfers {
            let more = transfer_events(
                planned,
                *joint_id,
                a.id,
                &events,
                &mine,
                known,
                &mut untraced,
            );
            events.extend(more);
        }
        events.sort_by_key(|e| (e.date, e.amount_cents));

        // Day-by-day balance, from the start date to the end of the period.
        let mut balance = start_bal as f64;
        let mut day = start;
        let mut points: Vec<(NaiveDate, f64)> = vec![];
        let mut ev = events.iter().peekable();
        while ev.peek().is_some_and(|e| e.date <= start) {
            balance += ev.next().map_or(0, |e| e.amount_cents) as f64;
        }
        while day <= horizon {
            if day >= today {
                points.push((day, balance));
            }
            day = day + Days::new(1);
            balance -= everyday_daily;
            while ev.peek().is_some_and(|e| e.date <= day) {
                balance += ev.next().map_or(0, |e| e.amount_cents) as f64;
            }
        }
        let at = |d: NaiveDate| {
            points
                .iter()
                .rev()
                .find(|p| p.0 <= d)
                .map_or(start_bal as f64, |p| p.1)
        };
        let (lowest_date, lowest) = points
            .iter()
            .copied()
            .fold((today, f64::MAX), |m, p| if p.1 < m.1 { p } else { m });
        let announced = points
            .iter()
            .find(|p| p.1 < -50.0)
            .filter(|_| mode != ForecastMode::Muted);
        let overdraft = announced.map(|p| {
            let cause = events
                .iter()
                .filter(|e| e.amount_cents < 0 && e.date <= p.0 && (p.0 - e.date).num_days() <= 3)
                .min_by_key(|e| e.amount_cents)
                .map(|e| e.label.clone());
            Overdraft {
                account_id: a.id,
                account_name: a.name.clone(),
                date: p.0,
                lowest_cents: lowest.round() as Cents,
                lowest_date,
                top_up_cents: round_up_50(-lowest.round() as Cents),
                cause,
                habits: everyday_daily > 0.0,
                note: transfers
                    .as_ref()
                    .filter(|t| t.0 == a.id)
                    .and_then(|t| t.1.note()),
            }
        });
        let after_upcoming = start_bal
            + events
                .iter()
                .filter(|e| e.date <= month_end_d)
                .map(|e| e.amount_cents)
                .sum::<Cents>();
        for (d, v) in &points {
            *total.entry(*d).or_default() += v * w;
        }
        out.everyday_monthly_cents += (everyday_daily * 30.4 * w).round() as Cents;
        out.balance_cents += (start_bal as f64 * w).round() as Cents;
        out.after_upcoming_cents += (after_upcoming as f64 * w).round() as Cents;
        let promised: Cents = events
            .iter()
            .filter(|e| {
                e.date <= month_end_d && e.amount_cents < 0 && e.category != OpCategory::Internal
            })
            .map(|e| -e.amount_cents)
            .sum();
        out.upcoming_out_cents += (promised as f64 * w).round() as Cents;
        out.events
            .extend(events.into_iter().filter(|e| e.date >= today));
        if let Some(o) = &overdraft {
            out.overdrafts.push(o.clone());
        }
        out.accounts.push(AccountForecast {
            account_id: a.id,
            name: a.name.clone(),
            balance_cents: start_bal,
            balance_date: start,
            stale: (today - start).num_days() > 7,
            end_of_month_cents: at(month_end_d).round() as Cents,
            after_upcoming_cents: after_upcoming,
            in_30_days_cents: at(in_30).round() as Cents,
            lowest_cents: if points.is_empty() {
                start_bal
            } else {
                lowest.round() as Cents
            },
            lowest_date,
            everyday_monthly_cents: (everyday_daily * 30.4).round() as Cents,
            habits,
            overdraft,
        });
    }
    // A transfer between two tracked accounts doesn't change the total, even
    // when its departure couldn't be placed on an account.
    if let Some((joint_id, _)) = &transfers
        && out.accounts.iter().any(|a| a.account_id == *joint_id)
    {
        for (id, date, amount) in &untraced {
            let w = weights.get(id).copied().unwrap_or(0.0).min(1.0);
            for (_, v) in total.range_mut(*date..) {
                *v -= *amount as f64 * w;
            }
            if *date <= month_end_d {
                out.after_upcoming_cents -= (*amount as f64 * w).round() as Cents;
            }
        }
    }
    out.daily = total
        .into_iter()
        .map(|(date, v)| DayPoint {
            date,
            balance_cents: v.round() as Cents,
        })
        .collect();
    let at = |d: NaiveDate| {
        out.daily
            .iter()
            .rev()
            .find(|p| p.date <= d)
            .map_or(out.balance_cents, |p| p.balance_cents)
    };
    out.end_of_month_cents = at(month_end_d);
    out.in_30_days_cents = at(in_30);
    out.events.sort_by_key(|e| (e.date, e.amount_cents));
    out.available = !out.accounts.is_empty();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_of_an_even_count_is_the_middle_average() {
        assert_eq!(median(vec![40, 10, 20, 30]), 25);
        assert_eq!(median(vec![3, 1, 2]), 2);
        assert_eq!(median(vec![]), 0);
    }

    use crate::finance::categorize::Categorizer;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn op(date: &str, label: &str, amount_cents: Cents) -> Operation {
        Operation {
            account_id: 1,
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
    fn account() -> Account {
        Account {
            id: 1,
            name: "Compte courant".into(),
            institution: "Banque".into(),
            kind: AccountKind::CurrentAccount,
            currency: "EUR".into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        }
    }

    /// Six months: salary on the 28th, rent on the 5th, Netflix on the 12th, groceries every week.
    fn history() -> Vec<Operation> {
        let mut ops = vec![];
        for m in [
            "2026-06", "2026-07", "2026-08", "2026-09", "2026-10", "2026-11",
        ] {
            ops.push(op(
                &format!("{m}-28"),
                "VIR SALAIRE ACME",
                250_000 + if m == "2026-09" { 20_000 } else { 0 },
            ));
            ops.push(op(&format!("{m}-05"), "PRLV LOYER AGENCE 0526", -90_000));
            ops.push(op(&format!("{m}-12"), &format!("PRLV NETFLIX {m}"), -1_399));
            for day in ["03", "10", "17", "24"] {
                ops.push(op(&format!("{m}-{day}"), "CB CARREFOUR", -25_000));
            }
        }
        ops.push(op("2026-12-03", "CB CARREFOUR", -25_000));
        ops.push(op("2026-12-05", "PRLV LOYER AGENCE 1226", -90_000));
        ops
    }

    #[test]
    fn detects_monthly_series_only() {
        let ops = history();
        let cats = Categorizer::new(&[]).categorize(&ops);
        let s = recurring_series(&ops, &cats, d("2026-12-06"));
        let labels: Vec<_> = s
            .iter()
            .map(|s| (s.label.as_str(), s.amount_cents, s.day))
            .collect();
        assert!(
            labels.contains(&("VIR SALAIRE ACME", 250_000, 28)),
            "{labels:?}"
        );
        assert!(labels.contains(&("PRLV LOYER AGENCE", -90_000, 5)));
        assert!(labels.contains(&("PRLV NETFLIX", -1_399, 12)));
        // Groceries every week: not a monthly transaction.
        assert!(!labels.iter().any(|l| l.0 == "CB CARREFOUR"));
        // Stopped for more than 45 days: no longer active.
        assert!(recurring_series(&ops, &cats, d("2027-02-20")).is_empty());
    }

    #[test]
    fn split_monthly_payment_stays_one_series() {
        use crate::finance::categorize::Rule;
        use crate::finance::profile::ExpenseKind;
        use crate::finance::split::{RuleShare, expand_splits};
        // The split rent (80 % housing, 20 % utilities as energy) remains a single €900 payment.
        let mut rule = Rule::contains("LOYER", OpCategory::Expense(ExpenseKind::Housing));
        rule.shares = vec![RuleShare {
            category: OpCategory::Expense(ExpenseKind::Energy),
            custom: None,
            percent: Some(20.0),
            amount_cents: None,
        }];
        let ops = expand_splits(history(), std::slice::from_ref(&rule));
        let cats = Categorizer::new(&[rule]).categorize(&ops);
        let s = recurring_series(&ops, &cats, d("2026-12-06"));
        assert!(
            s.iter()
                .any(|s| s.label == "PRLV LOYER AGENCE" && s.amount_cents == -90_000),
            "{s:?}"
        );
    }

    #[test]
    fn forecasts_month_end_and_overdraft() {
        let ops = history();
        let cats = Categorizer::new(&[]).categorize(&ops);
        let balances = HashMap::from([(1, (d("2026-12-06"), 60_000))]);
        let w = HashMap::from([(1, 1.0)]);
        let f = forecast(
            &[account()],
            &balances,
            &ops,
            &cats,
            &w,
            &[],
            d("2026-12-06"),
        );
        assert!(f.available);
        let a = &f.accounts[0];
        // Groceries: about €1,000 per month, smoothed over 90 days.
        assert!(
            (a.everyday_monthly_cents - 100_000).abs() < 15_000,
            "{}",
            a.everyday_monthly_cents
        );
        // Netflix on the 12th, salary on the 28th, January rent on the 5th: within the 30 days.
        let ev: Vec<_> = f
            .events
            .iter()
            .map(|e| (e.date, e.label.as_str()))
            .collect();
        assert_eq!(ev[0], (d("2026-12-12"), "PRLV NETFLIX"));
        assert!(ev.contains(&(d("2026-12-28"), "VIR SALAIRE ACME")));
        assert!(ev.contains(&(d("2027-01-05"), "PRLV LOYER AGENCE")));
        // December's rent has already gone through: not counted twice.
        assert!(!ev.contains(&(d("2026-12-05"), "PRLV LOYER AGENCE")));
        // €600 to start with, ~€33/day of groceries: overdrawn before the salary.
        let o = a.overdraft.as_ref().expect("overdraft expected");
        assert!(
            o.date > d("2026-12-12") && o.date < d("2026-12-28"),
            "{o:?}"
        );
        assert!(o.top_up_cents >= -o.lowest_cents && o.top_up_cents % 5_000 == 0);
        // Month end: back up thanks to the salary.
        assert!(a.end_of_month_cents > 0);
        assert_eq!(f.daily.first().unwrap().date, d("2026-12-06"));
        assert_eq!(f.daily.last().unwrap().date, d("2027-01-05"));
    }

    #[test]
    fn large_one_off_expenses_excluded_from_everyday_spending() {
        let ops = history();
        let cats = Categorizer::new(&[]).categorize(&ops);
        let balances = HashMap::from([(1, (d("2026-12-06"), 60_000))]);
        let w = HashMap::from([(1, 1.0)]);
        let base = forecast(
            &[account()],
            &balances,
            &ops,
            &cats,
            &w,
            &[],
            d("2026-12-06"),
        )
        .accounts[0]
            .everyday_monthly_cents;
        // A €1,200 outflow in October (one-off purchase) does not inflate everyday spending
        let mut with = ops.clone();
        with.push(op("2026-10-15", "CB MEUBLES DUPONT", -120_000));
        let cats2 = Categorizer::new(&[]).categorize(&with);
        let a = forecast(
            &[account()],
            &balances,
            &with,
            &cats2,
            &w,
            &[],
            d("2026-12-06"),
        );
        assert_eq!(a.accounts[0].everyday_monthly_cents, base);
    }

    #[test]
    fn late_payment_and_stale_balance() {
        let ops = history();
        let cats = Categorizer::new(&[]).categorize(&ops);
        // Balance of November 30th: December's rent and groceries already gone through are added to it.
        let balances = HashMap::from([(1, (d("2026-11-30"), 500_000))]);
        let w = HashMap::from([(1, 1.0)]);
        let f = forecast(
            &[account()],
            &balances,
            &ops,
            &cats,
            &w,
            &[],
            d("2026-12-08"),
        );
        let a = &f.accounts[0];
        assert_eq!(a.balance_cents, 500_000 - 25_000 - 90_000);
        assert_eq!(a.balance_date, d("2026-12-05"));
        assert!(!a.stale);
        assert!(a.overdraft.is_none());
        // No balance: no forecast for this account.
        let f = forecast(
            &[account()],
            &HashMap::new(),
            &ops,
            &cats,
            &w,
            &[],
            d("2026-12-08"),
        );
        assert!(!f.available);
    }

    #[test]
    fn standing_orders_take_priority() {
        use crate::standing::{Frequency, StandingOrder};
        let ops = history();
        let cats = Categorizer::new(&[]).categorize(&ops);
        let balances = HashMap::from([(1, (d("2026-12-06"), 300_000))]);
        let w = HashMap::from([(1, 1.0)]);
        // Rent confirmed at €950 (announced increase), a quarterly insurance,
        // Netflix suspended.
        let orders = vec![
            StandingOrder {
                id: 1,
                account_id: 1,
                label: "Loyer".into(),
                amount_cents: -95_000,
                first_date: d("2026-01-05"),
                match_label: "LOYER AGENCE".into(),
                ..Default::default()
            },
            StandingOrder {
                id: 2,
                account_id: 1,
                label: "Assurance auto".into(),
                amount_cents: -18_000,
                frequency: Frequency::Quarterly,
                first_date: d("2026-03-20"),
                ..Default::default()
            },
            StandingOrder {
                id: 3,
                account_id: 1,
                label: "Netflix".into(),
                amount_cents: -1_399,
                match_label: "NETFLIX".into(),
                first_date: d("2026-01-12"),
                paused: true,
                ..Default::default()
            },
        ];
        let f = forecast(
            &[account()],
            &balances,
            &ops,
            &cats,
            &w,
            &orders,
            d("2026-12-06"),
        );
        let ev: Vec<_> = f
            .events
            .iter()
            .map(|e| (e.date, e.label.as_str(), e.amount_cents, e.standing_id))
            .collect();
        assert!(
            ev.contains(&(d("2026-12-20"), "Assurance auto", -18_000, Some(2))),
            "{ev:?}"
        );
        // December's rent has gone through (5/12): only January's, at the new amount.
        assert!(ev.contains(&(d("2027-01-05"), "Loyer", -95_000, Some(1))));
        assert!(!ev.iter().any(|e| e.1 == "PRLV LOYER AGENCE"));
        assert!(
            !ev.iter()
                .any(|e| e.1.contains("NETFLIX") || e.1 == "Netflix")
        );
        // Upcoming balance: today + insurance + salary by month end.
        let a = &f.accounts[0];
        assert_eq!(a.after_upcoming_cents, 300_000 - 18_000 + 250_000);
    }

    #[test]
    fn bank_days_skip_weekends_and_target_holidays() {
        assert_eq!(easter_sunday(2027), Some(d("2027-03-28")));
        assert!(!is_bank_day(d("2027-03-26"))); // Good Friday
        assert!(!is_bank_day(d("2027-03-29"))); // Easter Monday
        assert!(!is_bank_day(d("2026-12-26")));
        assert!(is_bank_day(d("2026-12-07")));
        // Thursday 24th → Monday 28th December: a single business day (the 28th).
        assert_eq!(bank_days_after(d("2026-12-24"), d("2026-12-28")), 1);
        assert_eq!(bank_days_after(d("2026-12-07"), d("2026-12-08")), 1);
    }

    /// Robin's mortgage: debited around the 7th, amount varying around
    /// €1,248, label entered differently from the bank's.
    #[test]
    fn mortgage_with_varying_amount_is_not_late() {
        use crate::standing::StandingOrder;
        let mut ops = history();
        for (m, cents) in [
            ("2026-07", 124_783),
            ("2026-08", 124_812),
            ("2026-09", 124_766),
            ("2026-10", 124_802),
            ("2026-11", 124_779),
        ] {
            ops.push(op(
                &format!("{m}-07"),
                &format!("PRLV SEPA LBP CREDIT IMMO ECH/{m} REF 0042"),
                -cents,
            ));
        }
        ops.push(op("2026-12-08", "CB BOULANGERIE", -850));
        let orders = vec![StandingOrder {
            id: 9,
            account_id: 1,
            label: "PRELEVEMENT DE LBP CREDIT IMMO".into(),
            amount_cents: -124_800,
            first_date: d("2026-01-07"),
            ..Default::default()
        }];
        let w = HashMap::from([(1, 1.0)]);
        let balances = HashMap::from([(1, (d("2026-12-08"), 400_000))]);
        let run = |ops: &[Operation], balances: &HashMap<i64, (NaiveDate, Cents)>, today: &str| {
            let cats = Categorizer::new(&[]).categorize(ops);
            forecast(&[account()], balances, ops, &cats, &w, &orders, d(today))
                .events
                .into_iter()
                .filter(|e| e.standing_id == Some(9))
                .collect::<Vec<_>>()
        };

        // Went through on the 7th under the bank's label, at €1,247.91: settled.
        let mut paid = ops.clone();
        paid.push(op(
            "2026-12-07",
            "PRLV SEPA LBP CREDIT IMMO ECH/2026-12 REF 0042",
            -124_791,
        ));
        let ev = run(&paid, &balances, "2026-12-08");
        assert_eq!(ev[0].date, d("2027-01-07"));
        assert!(!ev[0].late);

        // Went through under a completely different label, at a close amount: settled too.
        let mut other = ops.clone();
        other.push(op("2026-12-08", "ECHEANCE PRET 00123456", -124_790));
        assert_eq!(
            run(&other, &balances, "2026-12-08")[0].date,
            d("2027-01-07")
        );

        // Not yet seen the next day: expected (shown on the 7th), not late.
        let ev = run(&ops, &balances, "2026-12-08");
        assert_eq!(ev[0].due, d("2026-12-07"));
        assert_eq!(ev[0].date, d("2026-12-09"));
        assert!(!ev[0].late);

        // Still nothing after 3 business days: late.
        let mut later = ops.clone();
        later.push(op("2026-12-14", "CB BOULANGERIE", -850));
        let b14 = HashMap::from([(1, (d("2026-12-14"), 400_000))]);
        let ev = run(&later, &b14, "2026-12-14");
        assert!(ev[0].late);
        assert_eq!(ev[0].due, d("2026-12-07"));

        // Balance synced on the 8th, transactions known only up to November 30th:
        // the payment of the 7th is probably in the balance, not counted twice.
        let old: Vec<Operation> = ops
            .iter()
            .filter(|o| o.date <= d("2026-11-30"))
            .cloned()
            .collect();
        let ev = run(&old, &balances, "2026-12-08");
        assert_eq!(ev[0].date, d("2027-01-07"));
    }

    fn run(
        ops: &[Operation],
        balance: Cents,
        mode: ForecastMode,
        orders: &[StandingOrder],
    ) -> AccountForecast {
        let cats = Categorizer::new(&[]).categorize(ops);
        forecast_with(
            &[account()],
            &HashMap::from([(1, (d("2026-12-06"), balance))]),
            ops,
            &cats,
            &HashMap::from([(1, 1.0)]),
            orders,
            d("2026-12-06"),
            &Extras {
                modes: HashMap::from([(1, mode)]),
                joint: None,
            },
        )
        .accounts
        .remove(0)
    }

    /// Robin's report: an account used now and then was announced overdrawn.
    #[test]
    fn rarely_used_account_has_no_habits() {
        // Three purchases in three months, €120 left.
        let ops = vec![
            op("2026-07-01", "CB DECATHLON", -4_000),
            op("2026-09-20", "CB FNAC", -15_000),
            op("2026-10-25", "CB SNCF", -12_000),
            op("2026-11-28", "CB DARTY", -14_000),
        ];
        let a = run(&ops, 12_000, ForecastMode::Auto, &[]);
        assert_eq!((a.habits, a.everyday_monthly_cents), (Habits::Rare, 0));
        assert!(a.overdraft.is_none());
        assert_eq!(a.in_30_days_cents, 12_000);

        // One busy week is not a habit either.
        let mut week = vec![op("2026-07-01", "CB DECATHLON", -4_000)];
        for day in 10..=17 {
            week.push(op(&format!("2026-11-{day}"), "CB RESTAURANT", -5_000));
        }
        assert_eq!(
            run(&week, 12_000, ForecastMode::Auto, &[]).habits,
            Habits::Rare
        );

        // A known payment above the balance is still announced.
        let bill = [StandingOrder {
            id: 1,
            account_id: 1,
            label: "Assurance".into(),
            amount_cents: -30_000,
            first_date: d("2026-12-15"),
            ..Default::default()
        }];
        let o = run(&ops, 12_000, ForecastMode::Auto, &bill)
            .overdraft
            .expect("known payment");
        assert_eq!((o.date, o.habits), (d("2026-12-15"), false));

        // The user's choice wins, both ways.
        assert!(
            run(&ops, 12_000, ForecastMode::Habits, &[])
                .overdraft
                .is_some()
        );
        assert!(
            run(&ops, 12_000, ForecastMode::Muted, &bill)
                .overdraft
                .is_none()
        );
        let regular = history();
        assert_eq!(
            run(&regular, 60_000, ForecastMode::Auto, &[]).habits,
            Habits::Counted
        );
        let a = run(&regular, 60_000, ForecastMode::PlannedOnly, &[]);
        assert_eq!((a.habits, a.everyday_monthly_cents), (Habits::Excluded, 0));
    }
}
