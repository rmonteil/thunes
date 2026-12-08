//! Evolution of an account's balance, for its account page.
//!
//! An account's valuations come from very different sources: today's balance
//! read at sync, rebuilt month-ends, balances from imported
//! statements, entered values, contributions whose value is estimated, value
//! of brokerage holdings, crypto history… Displayed as they are, they
//! form a list of dates with no apparent logic, which looks like a list
//! of transactions. This module derives three separate views from them:
//!
//! - **the balance** day by day for the chart: when the account has
//!   transactions, each day's balance is recomputed from the nearest known
//!   balance (after, otherwise before) and the transactions between the
//!   two, which gives an accurate curve even if the recorded balances are
//!   sparse;
//! - **one balance per month** for the list (the last known one of the month);
//! - **the movements**: the account's transactions, or contributions and withdrawals
//!   deduced from the total contributed for an investment.
//!
//! Recorded balances that don't line up with the transactions are flagged
//! (transactions are missing, or the balance is wrong), never silently corrected.

use chrono::{Datelike, Days, NaiveDate};
use serde::Serialize;

use crate::model::{AccountKind, Cents, Valuation};

/// A transaction of the account, in chronological order.
#[derive(Debug, Clone)]
pub struct Op {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

/// Where a balance point comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Entered by hand.
    #[serde(rename = "saisi")]
    Manual,
    /// Balance read at sync (bank, crypto platform).
    #[serde(rename = "synchro")]
    Synced,
    /// Taken from an imported statement.
    #[serde(rename = "releve")]
    Statement,
    /// Recomputed from the transactions.
    #[serde(rename = "calcule")]
    Computed,
    /// Value estimated from the contributions (today's value unknown).
    #[serde(rename = "estime")]
    Estimated,
    /// Value of the holdings at the day's price.
    #[serde(rename = "cours")]
    MarketPrice,
    /// Rebuilt from the crypto transaction history.
    Crypto,
    /// Real estate: purchase price or market estimate.
    #[serde(rename = "marche")]
    Market,
}

impl Origin {
    pub fn of_source(source: &str) -> Origin {
        match source {
            "banque" | "coinbase" | "binance" => Origin::Synced,
            "import" => Origin::Statement,
            "historique" => Origin::Computed,
            crate::deposits::SOURCE => Origin::Estimated,
            crate::securities::VALUE_SOURCE => Origin::MarketPrice,
            "crypto_historique" => Origin::Crypto,
            "achat" | "estimation" => Origin::Market,
            _ => Origin::Manual,
        }
    }

    /// An "observed" balance (read, entered, imported): it serves as an anchor for the recomputation.
    /// Points already computed by Thunes are not.
    fn is_anchor(self) -> bool {
        !matches!(self, Origin::Computed | Origin::Estimated | Origin::Market)
    }
}

/// A point of the balance curve.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Point {
    pub date: NaiveDate,
    pub value_cents: Cents,
    /// Total contributed known at that date (investments).
    pub invested_cents: Option<Cents>,
    pub origin: Origin,
}

/// Balance of a month (the last known one of the month).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Month {
    /// YYYY-MM.
    pub month: String,
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub origin: Origin,
    /// Change since the previous month.
    pub change_cents: Option<Cents>,
}

/// Nature of a movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementKind {
    /// Bank or imported transaction.
    Operation,
    /// Contribution (increase of the total contributed).
    #[serde(rename = "versement")]
    Deposit,
    /// Withdrawal (decrease of the total contributed).
    #[serde(rename = "retrait")]
    Withdrawal,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Movement {
    pub date: NaiveDate,
    pub amount_cents: Cents,
    pub label: String,
    pub kind: MovementKind,
    /// History row that carries this contribution (to edit it).
    pub valuation_id: Option<i64>,
    pub operation_id: Option<i64>,
}

/// Recorded balance that doesn't match the transactions.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Mismatch {
    pub valuation_id: i64,
    pub date: NaiveDate,
    pub stored_cents: Cents,
    /// Balance given by the transactions since the next balance.
    pub computed_cents: Cents,
    /// Date of the next balance used as reference.
    pub reference_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct AccountHistory {
    /// Balance curve, from oldest to newest.
    pub points: Vec<Point>,
    /// One balance per month, from newest to oldest.
    pub months: Vec<Month>,
    /// Movements, from newest to oldest.
    pub movements: Vec<Movement>,
    /// Recorded balances that disagree with the transactions.
    pub mismatches: Vec<Mismatch>,
    /// The balance was recomputed from the transactions.
    pub from_operations: bool,
    /// The movements are contributions deduced from the total contributed.
    pub deposits: bool,
}

/// Builds an account's history. `valuations` and `ops` in any order.
pub fn build(
    kind: AccountKind,
    valuations: &[Valuation],
    ops: &[Op],
    today: NaiveDate,
) -> AccountHistory {
    let mut vals: Vec<&Valuation> = valuations.iter().collect();
    vals.sort_by_key(|v| (v.date, v.id));
    let mut ops: Vec<&Op> = ops.iter().collect();
    ops.sort_by_key(|o| (o.date, o.id));

    let anchors: Vec<&Valuation> = vals
        .iter()
        .copied()
        .filter(|v| Origin::of_source(&v.source).is_anchor())
        .collect();
    let use_ops = !ops.is_empty() && !anchors.is_empty() && kind != AccountKind::RealEstate;

    let (points, mismatches) = if use_ops {
        from_operations(&vals, &anchors, &ops, today)
    } else {
        (stored_points(&vals), Vec::new())
    };

    let deposits = !use_ops
        && ops.is_empty()
        && kind != AccountKind::Crypto
        && vals.iter().any(|v| v.invested_cents.is_some());
    let movements = if deposits {
        deposit_movements(&vals)
    } else {
        op_movements(&ops)
    };

    AccountHistory {
        months: months(&points),
        points,
        movements,
        mismatches,
        from_operations: use_ops,
        deposits,
    }
}

fn stored_points(vals: &[&Valuation]) -> Vec<Point> {
    let mut last_invested = None;
    vals.iter()
        .map(|v| {
            last_invested = v.invested_cents.or(last_invested);
            Point {
                date: v.date,
                value_cents: v.value_cents,
                invested_cents: last_invested,
                origin: Origin::of_source(&v.source),
            }
        })
        .collect()
}

/// Balance of each day on which something happens (transaction or observed
/// balance), recomputed from the nearest observed balance.
fn from_operations(
    vals: &[&Valuation],
    anchors: &[&Valuation],
    ops: &[&Op],
    today: NaiveDate,
) -> (Vec<Point>, Vec<Mismatch>) {
    let first_op = ops[0].date;
    let start = first_op - Days::new(1);
    let last = ops
        .last()
        .map(|o| o.date)
        .into_iter()
        .chain(anchors.last().map(|a| a.date))
        .max()
        .unwrap_or(today)
        .max(start);

    // Cumulative transactions up to each date (inclusive): ops_until(d).
    let mut cum: Vec<(NaiveDate, Cents)> = Vec::with_capacity(ops.len());
    let mut running = 0;
    for o in ops {
        running += o.amount_cents;
        match cum.last_mut() {
            Some(l) if l.0 == o.date => l.1 = running,
            _ => cum.push((o.date, running)),
        }
    }
    let ops_until = |d: NaiveDate| -> Cents {
        let i = cum.partition_point(|(cd, _)| *cd <= d);
        if i == 0 { 0 } else { cum[i - 1].1 }
    };
    // One value per anchor date: the last one recorded that day.
    let mut day_anchors: Vec<&Valuation> = Vec::new();
    for a in anchors {
        match day_anchors.last_mut() {
            Some(l) if l.date == a.date => *l = a,
            _ => day_anchors.push(a),
        }
    }
    let balance = |d: NaiveDate| -> (Cents, Origin) {
        let i = day_anchors.partition_point(|a| a.date < d);
        if let Some(a) = day_anchors.get(i) {
            let origin = if a.date == d {
                Origin::of_source(&a.source)
            } else {
                Origin::Computed
            };
            (a.value_cents - (ops_until(a.date) - ops_until(d)), origin)
        } else {
            let a = day_anchors[day_anchors.len() - 1];
            (
                a.value_cents + (ops_until(d) - ops_until(a.date)),
                Origin::Computed,
            )
        }
    };

    // Dates: day before the first transaction, each transaction day, each
    // observed balance, each month-end (for the list), and the last date.
    let mut dates: Vec<NaiveDate> = vec![start, last];
    dates.extend(ops.iter().map(|o| o.date));
    dates.extend(day_anchors.iter().map(|a| a.date).filter(|d| *d >= start));
    let mut m = month_end(start);
    while m < last {
        dates.push(m);
        m = month_end(m + Days::new(1));
    }
    dates.sort();
    dates.dedup();

    let mut points: Vec<Point> = Vec::new();
    // Before the transactions: the recorded values as they are.
    for p in stored_points(vals) {
        if p.date < start && p.origin != Origin::Computed {
            points.push(p);
        }
    }
    for d in dates {
        let (value_cents, origin) = balance(d);
        points.push(Point {
            date: d,
            value_cents,
            invested_cents: None,
            origin,
        });
    }

    // Two successive observed balances must be joined by the transactions.
    let mut mismatches = Vec::new();
    for pair in day_anchors.windows(2) {
        let (older, newer) = (pair[0], pair[1]);
        if older.date < start {
            continue;
        }
        let computed = newer.value_cents - (ops_until(newer.date) - ops_until(older.date));
        if computed != older.value_cents {
            mismatches.push(Mismatch {
                valuation_id: older.id,
                date: older.date,
                stored_cents: older.value_cents,
                computed_cents: computed,
                reference_date: newer.date,
            });
        }
    }
    mismatches.reverse();
    (points, mismatches)
}

fn months(points: &[Point]) -> Vec<Month> {
    let mut out: Vec<Month> = Vec::new();
    for p in points {
        let key = format!("{:04}-{:02}", p.date.year(), p.date.month());
        let row = Month {
            month: key.clone(),
            date: p.date,
            value_cents: p.value_cents,
            invested_cents: p.invested_cents,
            origin: p.origin,
            change_cents: None,
        };
        match out.last_mut() {
            Some(l) if l.month == key => *l = row,
            _ => out.push(row),
        }
    }
    for i in 1..out.len() {
        out[i].change_cents = Some(out[i].value_cents - out[i - 1].value_cents);
    }
    out.reverse();
    out
}

fn op_movements(ops: &[&Op]) -> Vec<Movement> {
    ops.iter()
        .rev()
        .map(|o| Movement {
            date: o.date,
            amount_cents: o.amount_cents,
            label: o.label.clone(),
            kind: MovementKind::Operation,
            valuation_id: None,
            operation_id: Some(o.id),
        })
        .collect()
}

/// Contributions and withdrawals: each change of the total contributed.
fn deposit_movements(vals: &[&Valuation]) -> Vec<Movement> {
    let mut out = Vec::new();
    let mut before: Option<Cents> = None;
    for v in vals {
        let Some(inv) = v.invested_cents else {
            continue;
        };
        let delta = inv - before.unwrap_or(0);
        before = Some(inv);
        if delta == 0 {
            continue;
        }
        let first = out.is_empty();
        out.push(Movement {
            date: v.date,
            amount_cents: delta,
            label: match (delta > 0, first) {
                (true, true) => "Premier versement connu".into(),
                (true, false) => "Versement".into(),
                (false, _) => "Retrait".into(),
            },
            kind: if delta > 0 {
                MovementKind::Deposit
            } else {
                MovementKind::Withdrawal
            },
            valuation_id: Some(v.id),
            operation_id: None,
        });
    }
    out.reverse();
    out
}

fn month_end(d: NaiveDate) -> NaiveDate {
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).expect("valid date") - Days::new(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn val(id: i64, date: &str, value: Cents, source: &str, invested: Option<Cents>) -> Valuation {
        Valuation {
            id,
            account_id: 1,
            date: d(date),
            value_cents: value,
            source: source.into(),
            invested_cents: invested,
        }
    }
    fn op(id: i64, date: &str, amount: Cents) -> Op {
        Op {
            id,
            date: d(date),
            label: format!("op {id}"),
            amount_cents: amount,
        }
    }

    #[test]
    fn livret_balance_rebuilt_from_operations_and_kept_apart() {
        // Livret A: balance read at sync today, transactions from past months,
        // stale old "historique" month-end that must not be displayed.
        let vals = [
            val(1, "2026-12-05", 1_500_00, "banque", None),
            val(2, "2026-10-31", 9_999_00, "historique", None),
        ];
        let ops = [
            op(1, "2026-10-10", 1_000_00),
            op(2, "2026-11-15", 300_00),
            op(3, "2026-12-02", 200_00),
        ];
        let h = build(AccountKind::LivretA, &vals, &ops, d("2026-12-05"));
        assert!(h.from_operations);
        assert!(!h.deposits);
        let at = |s: &str| {
            h.points
                .iter()
                .find(|p| p.date == d(s))
                .unwrap()
                .value_cents
        };
        assert_eq!(at("2026-10-09"), 0);
        assert_eq!(at("2026-10-10"), 1_000_00);
        assert_eq!(at("2026-10-31"), 1_000_00);
        assert_eq!(at("2026-11-15"), 1_300_00);
        assert_eq!(at("2026-12-05"), 1_500_00);
        assert!(h.points.iter().all(|p| p.value_cents != 9_999_00));
        // One balance per month, from newest to oldest, with the change.
        let months: Vec<_> = h
            .months
            .iter()
            .map(|m| (m.month.as_str(), m.value_cents, m.change_cents))
            .collect();
        assert_eq!(
            months,
            vec![
                ("2026-12", 1_500_00, Some(200_00)),
                ("2026-11", 1_300_00, Some(300_00)),
                ("2026-10", 1_000_00, None)
            ]
        );
        assert_eq!(h.months[0].origin, Origin::Synced);
        assert_eq!(h.months[1].origin, Origin::Computed);
        // Transactions stay apart, from newest to oldest.
        assert_eq!(
            h.movements
                .iter()
                .map(|m| m.amount_cents)
                .collect::<Vec<_>>(),
            vec![200_00, 300_00, 1_000_00]
        );
        assert!(h.mismatches.is_empty());
    }

    #[test]
    fn statement_balances_reanchor_and_gaps_are_reported() {
        // Statement imported at end of June, sync today; transactions are missing between the two.
        let vals = [
            val(1, "2026-06-30", 2_000_00, "import", None),
            val(2, "2026-12-05", 5_000_00, "banque", None),
        ];
        let ops = [op(1, "2026-06-10", 500_00), op(2, "2026-11-20", 1_000_00)];
        let h = build(AccountKind::LivretA, &vals, &ops, d("2026-12-05"));
        let at = |s: &str| {
            h.points
                .iter()
                .find(|p| p.date == d(s))
                .unwrap()
                .value_cents
        };
        // Before the statement: recomputed from the statement (not from today's balance).
        assert_eq!(at("2026-06-09"), 1_500_00);
        assert_eq!(at("2026-06-30"), 2_000_00);
        // In between: recomputed from today's balance.
        assert_eq!(at("2026-10-31"), 4_000_00);
        assert_eq!(h.mismatches.len(), 1);
        let m = &h.mismatches[0];
        assert_eq!(
            (
                m.valuation_id,
                m.stored_cents,
                m.computed_cents,
                m.reference_date
            ),
            (1, 2_000_00, 4_000_00, d("2026-12-05"))
        );
    }

    #[test]
    fn several_balances_the_same_day_keep_the_last_one() {
        let vals = [
            val(1, "2026-11-30", 1_000_00, "import", None),
            val(5, "2026-11-30", 1_100_00, "banque", None),
        ];
        let ops = [op(1, "2026-11-10", 100_00)];
        let h = build(AccountKind::CurrentAccount, &vals, &ops, d("2026-12-05"));
        assert_eq!(
            h.points
                .iter()
                .find(|p| p.date == d("2026-11-09"))
                .unwrap()
                .value_cents,
            1_000_00
        );
        assert!(h.mismatches.is_empty());
    }

    #[test]
    fn investment_shows_values_and_deposits_separately() {
        // PEA: contributions entered without a value (estimated) and one known value.
        let vals = [
            val(1, "2024-01-10", 1_000_00, "versement", Some(1_000_00)),
            val(2, "2024-03-10", 1_520_00, "versement", Some(1_500_00)),
            val(3, "2024-05-31", 1_800_00, "manual", Some(1_500_00)),
            val(4, "2024-07-01", 1_700_00, "manual", Some(1_200_00)),
        ];
        let h = build(AccountKind::Pea, &vals, &[], d("2026-12-05"));
        assert!(!h.from_operations);
        assert!(h.deposits);
        assert_eq!(h.points.len(), 4);
        assert_eq!(h.points[0].origin, Origin::Estimated);
        let mv: Vec<_> = h
            .movements
            .iter()
            .map(|m| (m.kind, m.amount_cents, m.valuation_id))
            .collect();
        assert_eq!(
            mv,
            vec![
                (MovementKind::Withdrawal, -300_00, Some(4)),
                (MovementKind::Deposit, 500_00, Some(2)),
                (MovementKind::Deposit, 1_000_00, Some(1)),
            ]
        );
        assert_eq!(h.months.len(), 4);
        assert_eq!(h.months[0].invested_cents, Some(1_200_00));
    }

    #[test]
    fn values_before_the_first_operation_stay_as_entered() {
        let vals = [
            val(1, "2025-01-31", 800_00, "manual", None),
            val(2, "2026-12-05", 1_000_00, "banque", None),
        ];
        let ops = [op(1, "2026-11-01", 100_00)];
        let h = build(AccountKind::LivretA, &vals, &ops, d("2026-12-05"));
        assert_eq!(h.points[0].date, d("2025-01-31"));
        assert_eq!(h.points[0].value_cents, 800_00);
        assert_eq!(h.points[1].date, d("2026-10-31"));
        assert_eq!(h.points[1].value_cents, 900_00);
    }

    #[test]
    fn no_anchor_falls_back_to_stored_values() {
        let vals = [val(1, "2026-10-31", 900_00, "historique", None)];
        let ops = [op(1, "2026-11-01", 100_00)];
        let h = build(AccountKind::LivretA, &vals, &ops, d("2026-12-05"));
        assert!(!h.from_operations);
        assert_eq!(h.points.len(), 1);
        assert_eq!(h.movements.len(), 1);
    }
}
