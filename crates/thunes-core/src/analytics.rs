//! Dashboard calculations: total net worth, allocation, history.
//!
//! Principle: each account has point-in-time valuations. Between two
//! valuations, the value is assumed to stay that of the last statement
//! (forward fill). An archived account no longer counts after its last statement.
//!
//! Real estate: the valuation is that of the whole property, net of the
//! outstanding principal on the loan.
//!
//! Scope: each account is counted for the economic share of the selected
//! persons (joint account, usufruit, nue-propriété…), see `people`. The
//! shares are evaluated at the dashboard date; for a split-ownership
//! (démembré) account, the history also follows their past evolution (the
//! usufructuary moving to another bracket of the scale, their death ending the usufruit).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Days, NaiveDate};
use serde::Serialize;

use crate::model::{Account, AccountKind, Category, Cents, Valuation};
use crate::people::{Owner, Ownership, Person, Scope};
use crate::realestate::{self, Property};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryPoint {
    pub date: NaiveDate,
    pub total_cents: Cents,
    pub by_category: BTreeMap<Category, Cents>,
    /// Share of each selected person (empty outside the per-person dashboard).
    pub by_person: BTreeMap<i64, Cents>,
    /// What is owned, before debts (properties at their value, loans not deducted).
    pub assets_cents: Cents,
    /// What is owed, as a positive amount: outstanding mortgages and accounts in
    /// the red (consumer credit…). `assets_cents - debts_cents` ≈ `total_cents`.
    pub debts_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Slice<K> {
    pub key: K,
    pub value_cents: Cents,
    /// Share of the total, between 0 and 1.
    pub share: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Change {
    pub days: u64,
    pub delta_cents: Cents,
    /// Relative change, absent if the starting value is zero.
    pub pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AccountSummary {
    pub account: Account,
    pub value_cents: Cents,
    pub last_date: Option<NaiveDate>,
    pub change_30d: Option<Change>,
    /// Cumulative contributions (last known), if provided.
    pub invested_cents: Option<Cents>,
    /// Date of this contributed amount.
    pub invested_on: Option<NaiveDate>,
    /// Unrealized gain: current value - contributions.
    pub gain: Option<Gain>,
    /// Share of the account counted in the scope (0..1).
    pub weight: f64,
    /// Value of the whole account (property: net of the loan), before the share.
    pub full_value_cents: Cents,
    /// Account holders (empty if not provided).
    pub owners: Vec<Owner>,
    /// Property financed by a loan: outstanding principal, at the same share as the
    /// value (the displayed value is already net of it).
    pub loan_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gain {
    pub invested_cents: Cents,
    pub gain_cents: Cents,
    /// Relative performance, absent if nothing was contributed.
    pub pct: Option<f64>,
    /// The contributed amount is more than 3 months older than the last value: contributions
    /// made since then show up as gains. To be confirmed.
    #[serde(default)]
    pub stale: bool,
}

/// Tolerated gap between the date of the contributions and that of the value.
const STALE_INVESTED_DAYS: i64 = 92;

impl Gain {
    fn new(value: Cents, invested: Cents) -> Self {
        Self {
            invested_cents: invested,
            gain_cents: value - invested,
            pct: (invested > 0).then(|| (value - invested) as f64 / invested as f64),
            stale: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Dashboard {
    pub as_of: NaiveDate,
    pub total_cents: Cents,
    pub changes: Vec<Change>,
    pub by_category: Vec<Slice<Category>>,
    pub by_kind: Vec<Slice<AccountKind>>,
    /// Breakdown by person (economic share).
    pub by_person: Vec<Slice<i64>>,
    pub history: Vec<HistoryPoint>,
    pub accounts: Vec<AccountSummary>,
    /// Cumulative unrealized gain of the accounts whose contributions are provided.
    pub gain: Option<Gain>,
}

/// Economic shares (person, share) and weight of an account from a given date.
type DatedShares = (NaiveDate, Vec<(i64, f64)>, f64);

/// An account's values sorted by date, with "last known value" lookup.
struct Series<'a> {
    account: &'a Account,
    points: Vec<(NaiveDate, Cents)>,
    property: Option<&'a Property>,
    /// Known contributed amounts, sorted by date.
    invested: Vec<(NaiveDate, Cents)>,
    /// Economic share of each selected person.
    shares: Vec<(i64, f64)>,
    weight: f64,
    /// Split-ownership (démembré) account: successive shares, each valid from its
    /// date (the first one since forever). Empty otherwise: `shares` applies everywhere.
    dated: Vec<DatedShares>,
    /// The property's loans, schedules computed once (the history reads the outstanding
    /// principal at each date; recomputing it every time cost a quarter
    /// of the dashboard time, see the performance audit).
    loans: Vec<crate::loan::RemainingCurve>,
}

impl Series<'_> {
    /// Value of the whole account (property: net of the loan).
    fn full_at(&self, date: NaiveDate) -> Cents {
        let gross = self.gross_at(date);
        match self.property {
            Some(p) if date >= p.purchase_date => {
                gross
                    - self
                        .loans
                        .iter()
                        .map(|l| l.remaining_cents(date))
                        .sum::<Cents>()
            }
            Some(_) => 0,
            None => gross,
        }
    }

    /// (assets, debts) of the account on a date, full value (before the scope share):
    /// a property counts at its value and its loans as debts.
    fn assets_debts_at(&self, date: NaiveDate) -> (Cents, Cents) {
        let gross = match self.property {
            Some(p) if date < p.purchase_date => return (0, 0),
            _ => self.gross_at(date),
        };
        let loans: Cents = match self.property {
            Some(_) => self.loans.iter().map(|l| l.remaining_cents(date)).sum(),
            None => 0,
        };
        (gross.max(0), loans + (-gross).max(0))
    }

    fn scale(&self, c: Cents) -> Cents {
        if self.weight == 1.0 {
            c
        } else {
            (c as f64 * self.weight).round() as Cents
        }
    }

    /// Shares and weight in effect at a date.
    fn shares_at(&self, date: NaiveDate) -> (&[(i64, f64)], f64) {
        let idx = self.dated.partition_point(|(d, _, _)| *d <= date);
        match idx.checked_sub(1).and_then(|i| self.dated.get(i)) {
            Some((_, shares, weight)) => (shares, *weight),
            None => (&self.shares, self.weight),
        }
    }

    /// Value counted in the scope.
    fn value_at(&self, date: NaiveDate) -> Cents {
        let full = self.full_at(date);
        let (_, weight) = self.shares_at(date);
        if weight == 1.0 {
            full
        } else {
            (full as f64 * weight).round() as Cents
        }
    }

    fn gross_at(&self, date: NaiveDate) -> Cents {
        let idx = self.points.partition_point(|(d, _)| *d <= date);
        if idx == 0 {
            return 0;
        }
        let (last_date, v) = self.points[idx - 1];
        // closed account: nothing left after its last statement
        if self.account.archived && idx == self.points.len() && date > last_date {
            return 0;
        }
        v
    }

    /// Last known cumulative contributions at this date.
    fn invested_at(&self, date: NaiveDate) -> Option<Cents> {
        let idx = self.invested.partition_point(|(d, _)| *d <= date);
        (idx > 0).then(|| self.invested[idx - 1].1)
    }

    fn last(&self) -> Option<(NaiveDate, Cents)> {
        self.points.last().copied()
    }
}

fn change(from: Cents, to: Cents, days: u64) -> Change {
    Change {
        days,
        delta_cents: to - from,
        pct: (from != 0).then(|| (to - from) as f64 / from.abs() as f64),
    }
}

fn slices<K: Ord + Copy>(map: BTreeMap<K, Cents>, total: Cents) -> Vec<Slice<K>> {
    let mut v: Vec<_> = map
        .into_iter()
        .filter(|(_, c)| *c != 0)
        .map(|(key, value_cents)| Slice {
            key,
            value_cents,
            share: if total > 0 {
                value_cents as f64 / total as f64
            } else {
                0.0
            },
        })
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.value_cents));
    v
}

/// Dashboard without the notion of persons: every account at 100%, a property at
/// its share (`share_pct`).
pub fn dashboard(
    accounts: &[Account],
    valuations: &[Valuation],
    properties: &[Property],
    today: NaiveDate,
) -> Dashboard {
    let props: HashMap<i64, f64> = properties
        .iter()
        .map(|p| (p.account_id, p.share()))
        .collect();
    let shares = accounts
        .iter()
        .map(|a| (a.id, vec![(0, props.get(&a.id).copied().unwrap_or(1.0))]))
        .collect();
    let mut db = build(
        accounts,
        valuations,
        properties,
        shares,
        HashMap::new(),
        &HashMap::new(),
        today,
    );
    db.by_person.clear();
    for p in &mut db.history {
        p.by_person.clear();
    }
    db
}

/// Dashboard for a scope: persons and asset types.
pub fn dashboard_scoped(
    accounts: &[Account],
    valuations: &[Valuation],
    properties: &[Property],
    ownership: &Ownership,
    persons: &[Person],
    scope: &Scope,
    today: NaiveDate,
) -> Dashboard {
    let selected = scope.resolve_persons(persons);
    let shares = accounts
        .iter()
        .map(|a| {
            let s = if scope.includes_category(a.kind.category()) {
                ownership
                    .economic_shares(a.id, persons, today)
                    .into_iter()
                    .filter(|(p, s)| selected.contains(p) && *s > 0.0)
                    .collect()
            } else {
                vec![]
            };
            (a.id, s)
        })
        .collect();
    // Split-ownership accounts: the economic share changes at each bracket of the
    // scale crossed by the usufructuary and at their death.
    let in_scope = |a: &&Account| scope.includes_category(a.kind.category());
    let dated = accounts
        .iter()
        .filter(in_scope)
        .filter_map(|a| {
            let changes = ownership.share_changes(a.id, persons);
            let first = *changes.first()?;
            let at = |date: NaiveDate| {
                let s: Vec<(i64, f64)> = ownership
                    .economic_shares(a.id, persons, date)
                    .into_iter()
                    .filter(|(p, s)| selected.contains(p) && *s > 0.0)
                    .collect();
                let w = s.iter().map(|x| x.1).sum::<f64>().min(1.0);
                (s, w)
            };
            let before = first.pred_opt().unwrap_or(first);
            let mut steps = vec![(NaiveDate::MIN, at(before))];
            steps.extend(changes.into_iter().map(|d| (d, at(d))));
            Some((
                a.id,
                steps.into_iter().map(|(d, (s, w))| (d, s, w)).collect(),
            ))
        })
        .collect();
    let owners = accounts
        .iter()
        .map(|a| (a.id, ownership.owners_of(a.id)))
        .collect();
    build(
        accounts, valuations, properties, shares, dated, &owners, today,
    )
}

/// Splits a value between people, rounded to the cent, so that the shares always
/// add up to `total`: the largest share takes the rounding difference.
fn split(full: Cents, shares: &[(i64, f64)], total: Cents, mut add: impl FnMut(i64, Cents)) {
    let part = |share: f64| (full as f64 * share).round() as Cents;
    let gap = total - shares.iter().map(|(_, s)| part(*s)).sum::<Cents>();
    let largest = shares
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| *p);
    for (p, share) in shares {
        let fix = if Some(*p) == largest { gap } else { 0 };
        add(*p, part(*share) + fix);
    }
}

fn build(
    accounts: &[Account],
    valuations: &[Valuation],
    properties: &[Property],
    mut shares: HashMap<i64, Vec<(i64, f64)>>,
    mut dated: HashMap<i64, Vec<DatedShares>>,
    owners: &HashMap<i64, Vec<Owner>>,
    today: NaiveDate,
) -> Dashboard {
    let props: HashMap<i64, &Property> = properties.iter().map(|p| (p.account_id, p)).collect();
    let mut by_account: HashMap<i64, Vec<&Valuation>> = HashMap::new();
    for v in valuations.iter().filter(|v| v.date <= today) {
        by_account.entry(v.account_id).or_default().push(v);
    }
    let series: Vec<Series> = accounts
        .iter()
        .filter_map(|a| {
            let shares = shares.remove(&a.id).unwrap_or_default();
            let weight = shares.iter().map(|s| s.1).sum::<f64>().min(1.0);
            let dated = dated.remove(&a.id).unwrap_or_default();
            // an account no longer in scope today may have been in the past
            (weight > 0.0 || dated.iter().any(|d| d.2 > 0.0)).then_some((a, shares, weight, dated))
        })
        .map(|(a, shares, weight, dated)| {
            let mut vals = by_account.remove(&a.id).unwrap_or_default();
            vals.sort_by_key(|v| v.date);
            Series {
                account: a,
                points: vals.iter().map(|v| (v.date, v.value_cents)).collect(),
                invested: vals
                    .iter()
                    .filter_map(|v| Some((v.date, v.invested_cents?)))
                    .collect(),
                property: props.get(&a.id).copied(),
                loans: props
                    .get(&a.id)
                    .map(|p| p.loans.iter().map(|l| l.curve()).collect())
                    .unwrap_or_default(),
                shares,
                weight,
                dated,
            }
        })
        .collect();

    let total_at = |date: NaiveDate| -> Cents { series.iter().map(|s| s.value_at(date)).sum() };

    // History: one point at each date where at least one value changes, plus today.
    let mut dates: BTreeSet<NaiveDate> = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p.0))
        .collect();
    // The outstanding principal drops every month: one point per month during the loan.
    for s in &series {
        if let Some(p) = s.property {
            for loan in &p.loans {
                dates.extend(realestate::month_starts(
                    loan.start_date,
                    loan.end_date().min(today),
                ));
            }
        }
    }
    // One point at each share change of a split-ownership account.
    for s in series.iter().filter(|s| !s.points.is_empty()) {
        let start = s.points[0].0;
        dates.extend(
            s.dated
                .iter()
                .map(|d| d.0)
                .filter(|d| *d > start && *d <= today),
        );
    }
    if !dates.is_empty() {
        dates.insert(today);
    }
    let history = dates
        .into_iter()
        .map(|date| {
            let mut by_category = BTreeMap::new();
            let mut by_person = BTreeMap::new();
            let mut total = 0;
            let (mut assets, mut debts) = (0, 0);
            for s in &series {
                let full = s.full_at(date);
                let (shares, weight) = s.shares_at(date);
                let scaled = |x: Cents| {
                    if weight == 1.0 {
                        x
                    } else {
                        (x as f64 * weight).round() as Cents
                    }
                };
                let v = scaled(full);
                total += v;
                let (a, d) = s.assets_debts_at(date);
                assets += scaled(a);
                debts += scaled(d);
                *by_category.entry(s.account.kind.category()).or_insert(0) += v;
                split(full, shares, v, |p, x| {
                    *by_person.entry(p).or_insert(0) += x
                });
            }
            by_category.retain(|_, v| *v != 0);
            by_person.retain(|_, v| *v != 0);
            HistoryPoint {
                date,
                total_cents: total,
                by_category,
                by_person,
                assets_cents: assets,
                debts_cents: debts,
            }
        })
        .collect();

    let total_cents = total_at(today);
    let changes = [30u64, 365]
        .into_iter()
        .filter_map(|days| {
            let from = today.checked_sub_days(Days::new(days))?;
            Some(change(total_at(from), total_cents, days))
        })
        .collect();

    let mut cat = BTreeMap::new();
    let mut kind = BTreeMap::new();
    let mut person = BTreeMap::new();
    let mut summaries = Vec::with_capacity(series.len());
    let (mut total_invested, mut total_tracked_value, mut any_invested) = (0, 0, false);
    for s in series.iter().filter(|s| s.weight > 0.0) {
        let full = s.full_at(today);
        let value = s.scale(full);
        split(full, &s.shares, value, |p, x| {
            *person.entry(p).or_insert(0) += x
        });
        // A closed account (value back to 0) no longer counts in the gain.
        let invested = s
            .invested_at(today)
            .filter(|_| !(s.account.archived && value == 0))
            .map(|i| s.scale(i));
        let invested_on = invested.and_then(|_| {
            s.invested
                .iter()
                .rev()
                .find(|(d, _)| *d <= today)
                .map(|(d, _)| *d)
        });
        let stale = match (invested_on, s.last().map(|p| p.0)) {
            (Some(i), Some(v)) => (v - i).num_days() > STALE_INVESTED_DAYS,
            _ => false,
        };
        if let Some(inv) = invested {
            any_invested = true;
            total_invested += inv;
            total_tracked_value += value;
        }
        *cat.entry(s.account.kind.category()).or_insert(0) += value;
        *kind.entry(s.account.kind).or_insert(0) += value;
        let change_30d = today
            .checked_sub_days(Days::new(30))
            .filter(|_| !s.points.is_empty())
            .map(|from| change(s.value_at(from), value, 30));
        summaries.push(AccountSummary {
            account: s.account.clone(),
            value_cents: value,
            last_date: s.last().map(|p| p.0),
            change_30d,
            invested_cents: invested,
            invested_on,
            gain: invested.map(|inv| Gain {
                stale,
                ..Gain::new(value, inv)
            }),
            weight: s.weight,
            full_value_cents: full,
            owners: owners.get(&s.account.id).cloned().unwrap_or_default(),
            loan_cents: props
                .get(&s.account.id)
                .map(|p| p.loan_remaining_cents(today))
                .filter(|l| *l > 0)
                .map(|l| s.scale(l)),
        });
    }
    summaries.sort_by(|a, b| {
        a.account
            .archived
            .cmp(&b.account.archived)
            .then(b.value_cents.cmp(&a.value_cents))
    });

    Dashboard {
        as_of: today,
        total_cents,
        changes,
        by_category: slices(cat, total_cents),
        by_kind: slices(kind, total_cents),
        by_person: slices(person, total_cents),
        history,
        accounts: summaries,
        gain: any_invested.then(|| Gain::new(total_tracked_value, total_invested)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_add_up_to_the_cent() {
        let mut out = vec![];
        split(101, &[(1, 0.5), (2, 0.5)], 101, |p, x| out.push((p, x)));
        assert_eq!(out.iter().map(|x| x.1).sum::<Cents>(), 101);
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn acc(id: i64, kind: AccountKind, archived: bool) -> Account {
        Account {
            id,
            name: format!("compte {id}"),
            institution: String::new(),
            kind,
            currency: "EUR".into(),
            archived,
            created_at: String::new(),
            link_id: None,
        }
    }

    fn val(account_id: i64, date: &str, value_cents: Cents) -> Valuation {
        Valuation {
            id: 0,
            account_id,
            date: d(date),
            value_cents,
            source: "manual".into(),
            invested_cents: None,
        }
    }

    #[test]
    fn latent_gain_uses_last_known_invested() {
        let accounts = [
            acc(1, AccountKind::Pea, false),
            acc(2, AccountKind::Crypto, false),
            acc(3, AccountKind::LivretA, false),
        ];
        let mut vals = vec![
            val(1, "2026-01-01", 10_000_00),
            val(1, "2026-06-01", 12_000_00), // contributions not re-entered: we keep €9,000
            val(2, "2026-01-01", 3_000_00),
            val(3, "2026-01-01", 5_000_00), // no contributions: excluded from the calculation
        ];
        vals[0].invested_cents = Some(9_000_00);
        vals[2].invested_cents = Some(4_000_00);
        let db = dashboard(&accounts, &vals, &[], d("2026-07-01"));

        let pea = db.accounts.iter().find(|a| a.account.id == 1).unwrap();
        let g = pea.gain.as_ref().unwrap();
        assert_eq!((g.invested_cents, g.gain_cents), (9_000_00, 3_000_00));
        assert!((g.pct.unwrap() - 1.0 / 3.0).abs() < 1e-9);

        let crypto = db.accounts.iter().find(|a| a.account.id == 2).unwrap();
        assert_eq!(crypto.gain.as_ref().unwrap().gain_cents, -1_000_00);

        let savings = db.accounts.iter().find(|a| a.account.id == 3).unwrap();
        assert!(savings.gain.is_none());

        let total = db.gain.unwrap();
        assert_eq!(total.invested_cents, 13_000_00);
        assert_eq!(total.gain_cents, 2_000_00);
    }

    #[test]
    fn empty_portfolio() {
        let db = dashboard(&[], &[], &[], d("2026-12-03"));
        assert_eq!(db.total_cents, 0);
        assert!(db.history.is_empty());
        assert!(db.by_category.is_empty());
    }

    #[test]
    fn forward_fills_and_sums_accounts() {
        let accounts = [
            acc(1, AccountKind::LivretA, false),
            acc(2, AccountKind::Pea, false),
        ];
        let vals = [
            val(1, "2026-01-01", 10_000_00),
            val(2, "2026-02-01", 5_000_00),
            val(1, "2026-03-01", 12_000_00),
        ];
        let db = dashboard(&accounts, &vals, &[], d("2026-04-01"));

        assert_eq!(db.total_cents, 17_000_00);
        let totals: Vec<_> = db.history.iter().map(|p| (p.date, p.total_cents)).collect();
        assert_eq!(
            totals,
            vec![
                (d("2026-01-01"), 10_000_00),
                (d("2026-02-01"), 15_000_00),
                (d("2026-03-01"), 17_000_00),
                (d("2026-04-01"), 17_000_00),
            ]
        );
        assert_eq!(db.history[1].by_category[&Category::Stocks], 5_000_00);
        assert_eq!(
            db.history[1].by_category[&Category::RegulatedSavings],
            10_000_00
        );
    }

    #[test]
    fn allocation_shares_and_changes() {
        let accounts = [
            acc(1, AccountKind::LivretA, false),
            acc(2, AccountKind::Crypto, false),
        ];
        let vals = [
            val(1, "2025-01-01", 7_500_00),
            val(2, "2025-01-01", 2_500_00),
            val(2, "2025-12-20", 3_000_00),
        ];
        let db = dashboard(&accounts, &vals, &[], d("2026-01-01"));

        assert_eq!(db.total_cents, 10_500_00);
        assert_eq!(db.by_category[0].key, Category::RegulatedSavings);
        assert!((db.by_category[0].share - 7_500.0 / 10_500.0).abs() < 1e-9);

        let c30 = &db.changes[0];
        assert_eq!(c30.days, 30);
        assert_eq!(c30.delta_cents, 500_00);
        assert!((c30.pct.unwrap() - 0.05).abs() < 1e-9);

        let crypto = db.accounts.iter().find(|a| a.account.id == 2).unwrap();
        assert_eq!(crypto.last_date, Some(d("2025-12-20")));
        assert_eq!(crypto.change_30d.as_ref().unwrap().delta_cents, 500_00);
    }

    #[test]
    fn archived_account_drops_after_last_valuation() {
        let accounts = [
            acc(1, AccountKind::Cto, true),
            acc(2, AccountKind::Pea, false),
        ];
        let vals = [
            val(1, "2026-01-01", 1_000_00),
            val(2, "2026-01-01", 2_000_00),
        ];
        let db = dashboard(&accounts, &vals, &[], d("2026-06-01"));
        assert_eq!(db.history[0].total_cents, 3_000_00);
        assert_eq!(db.total_cents, 2_000_00);
        // active accounts first
        assert_eq!(db.accounts[0].account.id, 2);
    }

    #[test]
    fn ignores_future_valuations() {
        let accounts = [acc(1, AccountKind::Pea, false)];
        let vals = [val(1, "2026-01-01", 100), val(1, "2027-01-01", 999)];
        let db = dashboard(&accounts, &vals, &[], d("2026-06-01"));
        assert_eq!(db.total_cents, 100);
        assert_eq!(db.history.last().unwrap().date, d("2026-06-01"));
    }

    #[test]
    fn property_counts_share_net_of_loan() {
        use crate::realestate::{Loan, PropertyType, Usage};
        let accounts = [
            acc(1, AccountKind::RealEstate, false),
            acc(2, AccountKind::LivretA, false),
        ];
        let vals = [
            val(1, "2026-01-01", 300_000_00),
            val(2, "2025-12-01", 10_000_00),
        ];
        let prop = Property {
            account_id: 1,
            property_type: PropertyType::Apartment,
            usage: Usage::MainResidence,
            address: String::new(),
            commune_code: String::new(),
            commune_name: String::new(),
            surface_m2: None,
            purchase_date: d("2026-01-01"),
            purchase_price_cents: 300_000_00,
            notary_fees_cents: 0,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 50.0,
            loans: vec![Loan::simple(100_000_00, 0.0, 100, d("2026-01-01"))],
            acquisition: Default::default(),
        };
        let db = dashboard(&accounts, &vals, &[prop], d("2026-04-01"));
        // 3 installments paid: €97,000 left; (300,000 − 97,000) × 50% = €101,500
        let property_summary = db.accounts.iter().find(|a| a.account.id == 1).unwrap();
        assert_eq!(property_summary.value_cents, 101_500_00);
        // Outstanding principal at the same share: gross = 101,500 + 48,500 = €150,000.
        assert_eq!(property_summary.loan_cents, Some(48_500_00));
        assert_eq!(
            db.accounts
                .iter()
                .find(|a| a.account.id == 2)
                .unwrap()
                .loan_cents,
            None
        );
        assert_eq!(db.total_cents, 111_500_00);
        // one point per month during the loan
        let dates: Vec<_> = db.history.iter().map(|p| p.date).collect();
        assert!(dates.contains(&d("2026-02-01")) && dates.contains(&d("2026-03-01")));
        assert_eq!(db.history[0].date, d("2025-12-01"));
        assert_eq!(db.history[0].total_cents, 10_000_00);
        // Assets and debts: the property at its value, its loan as a debt.
        let last = db.history.last().unwrap();
        assert_eq!(last.debts_cents, 48_500_00);
        assert_eq!(last.assets_cents, 150_000_00 + 10_000_00);
        assert_eq!(last.assets_cents - last.debts_cents, last.total_cents);
        assert_eq!(
            (db.history[0].assets_cents, db.history[0].debts_cents),
            (10_000_00, 0)
        );
    }

    #[test]
    fn scoped_dashboard_by_person() {
        use crate::people::{Relation, Right};
        let person = |id, relation| Person {
            id,
            name: String::new(),
            relation,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        };
        let mut me = person(1, Relation::Me);
        me.birth_date = Some(d("1965-01-01")); // 61 years old: usufruit 40%
        let persons = [me, person(2, Relation::Spouse), person(3, Relation::Child)];
        let accounts = [
            acc(1, AccountKind::CurrentAccount, false), // joint 50/50
            acc(2, AccountKind::LivretA, false),        // the child's savings account
            acc(3, AccountKind::Cto, false),            // usufruit me, nue-propriété child
        ];
        let vals = [
            val(1, "2026-01-01", 2_000_00),
            val(2, "2026-01-01", 1_000_00),
            val(3, "2026-01-01", 10_000_00),
        ];
        let o = Owner::full;
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([
                (1, vec![o(1, 5_000), o(2, 5_000)]),
                (2, vec![o(3, 10_000)]),
                (
                    3,
                    vec![
                        Owner {
                            person_id: 1,
                            share_bp: 10_000,
                            right: Right::Usufruct,
                        },
                        Owner {
                            person_id: 3,
                            share_bp: 10_000,
                            right: Right::BareOwnership,
                        },
                    ],
                ),
            ]),
        };
        let today = d("2026-12-03");
        let household = dashboard_scoped(
            &accounts,
            &vals,
            &[],
            &ownership,
            &persons,
            &Scope::default(),
            today,
        );
        assert_eq!(household.total_cents, 13_000_00);
        let by_person: HashMap<i64, Cents> = household
            .by_person
            .iter()
            .map(|s| (s.key, s.value_cents))
            .collect();
        assert_eq!(by_person[&1], 1_000_00 + 4_000_00);
        assert_eq!(by_person[&2], 1_000_00);
        assert_eq!(by_person[&3], 1_000_00 + 6_000_00);

        let me_only = Scope {
            persons: vec![1],
            categories: vec![],
        };
        let db = dashboard_scoped(&accounts, &vals, &[], &ownership, &persons, &me_only, today);
        assert_eq!(db.total_cents, 5_000_00);
        assert_eq!(
            db.accounts.len(),
            2,
            "the child's savings account is out of scope"
        );
        let cto = db.accounts.iter().find(|a| a.account.id == 3).unwrap();
        assert_eq!(
            (cto.value_cents, cto.full_value_cents),
            (4_000_00, 10_000_00)
        );
        assert!((cto.weight - 0.4).abs() < 1e-9);

        let stocks = Scope {
            persons: vec![],
            categories: vec![Category::Stocks],
        };
        let db = dashboard_scoped(&accounts, &vals, &[], &ownership, &persons, &stocks, today);
        assert_eq!(db.total_cents, 10_000_00);
        assert_eq!(db.history.last().unwrap().by_person[&3], 6_000_00);
    }
}
