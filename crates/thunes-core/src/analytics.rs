//! Calculs du tableau de bord : patrimoine total, répartition, historique.
//!
//! Principe : chaque compte a des valorisations ponctuelles. Entre deux
//! valorisations, on considère que la valeur reste celle du dernier relevé
//! (report en avant). Un compte archivé ne compte plus après son dernier relevé.
//!
//! Biens immobiliers : la valorisation est celle du bien entier ; on compte la
//! quote-part de l'utilisateur, nette du capital restant dû sur le crédit.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Days, NaiveDate};
use serde::Serialize;

use crate::model::{Account, AccountKind, Category, Cents, Valuation};
use crate::realestate::{self, Property};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HistoryPoint {
    pub date: NaiveDate,
    pub total_cents: Cents,
    pub by_category: BTreeMap<Category, Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Slice<K> {
    pub key: K,
    pub value_cents: Cents,
    /// Part du total, entre 0 et 1.
    pub share: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Change {
    pub days: u64,
    pub delta_cents: Cents,
    /// Variation relative, absente si la valeur de départ est nulle.
    pub pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AccountSummary {
    pub account: Account,
    pub value_cents: Cents,
    pub last_date: Option<NaiveDate>,
    pub change_30d: Option<Change>,
    /// Cumul des versements (dernier connu), si renseigné.
    pub invested_cents: Option<Cents>,
    /// Plus-value latente : valeur actuelle - versé.
    pub gain: Option<Gain>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gain {
    pub invested_cents: Cents,
    pub gain_cents: Cents,
    /// Performance relative, absente si rien n'a été versé.
    pub pct: Option<f64>,
}

impl Gain {
    fn new(value: Cents, invested: Cents) -> Self {
        Self {
            invested_cents: invested,
            gain_cents: value - invested,
            pct: (invested > 0).then(|| (value - invested) as f64 / invested as f64),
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
    pub history: Vec<HistoryPoint>,
    pub accounts: Vec<AccountSummary>,
    /// Plus-value latente cumulée des comptes dont le versé est renseigné.
    pub gain: Option<Gain>,
}

/// Valeurs d'un compte triées par date, avec recherche « dernière valeur connue ».
struct Series<'a> {
    account: &'a Account,
    points: Vec<(NaiveDate, Cents)>,
    property: Option<&'a Property>,
    /// Montants versés connus, triés par date.
    invested: Vec<(NaiveDate, Cents)>,
}

impl Series<'_> {
    fn value_at(&self, date: NaiveDate) -> Cents {
        let gross = self.gross_at(date);
        match self.property {
            Some(p) if date >= p.purchase_date => p.net_value_cents(gross, date),
            Some(_) => 0,
            None => gross,
        }
    }

    fn gross_at(&self, date: NaiveDate) -> Cents {
        let idx = self.points.partition_point(|(d, _)| *d <= date);
        if idx == 0 {
            return 0;
        }
        let (last_date, v) = self.points[idx - 1];
        // compte clôturé : plus rien après son dernier relevé
        if self.account.archived && idx == self.points.len() && date > last_date {
            return 0;
        }
        v
    }

    /// Dernier cumul de versements connu à cette date.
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
            share: if total > 0 { value_cents as f64 / total as f64 } else { 0.0 },
        })
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.value_cents));
    v
}

pub fn dashboard(
    accounts: &[Account],
    valuations: &[Valuation],
    properties: &[Property],
    today: NaiveDate,
) -> Dashboard {
    let props: HashMap<i64, &Property> = properties.iter().map(|p| (p.account_id, p)).collect();
    let mut by_account: HashMap<i64, Vec<&Valuation>> = HashMap::new();
    for v in valuations.iter().filter(|v| v.date <= today) {
        by_account.entry(v.account_id).or_default().push(v);
    }
    let series: Vec<Series> = accounts
        .iter()
        .map(|a| {
            let mut vals = by_account.remove(&a.id).unwrap_or_default();
            vals.sort_by_key(|v| v.date);
            Series {
                account: a,
                points: vals.iter().map(|v| (v.date, v.value_cents)).collect(),
                invested: vals.iter().filter_map(|v| Some((v.date, v.invested_cents?))).collect(),
                property: props.get(&a.id).copied(),
            }
        })
        .collect();

    let total_at = |date: NaiveDate| -> Cents { series.iter().map(|s| s.value_at(date)).sum() };

    // Historique : un point à chaque date où au moins une valeur change, plus aujourd'hui.
    let mut dates: BTreeSet<NaiveDate> = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p.0))
        .collect();
    // Le capital restant dû baisse chaque mois : un point par mois pendant le crédit.
    for s in &series {
        if let Some(loan) = s.property.and_then(|p| p.loan.as_ref()) {
            let end = loan.start_date.checked_add_months(chrono::Months::new(loan.months)).unwrap_or(today);
            dates.extend(realestate::month_starts(loan.start_date, end.min(today)));
        }
    }
    if !dates.is_empty() {
        dates.insert(today);
    }
    let history = dates
        .into_iter()
        .map(|date| {
            let mut by_category = BTreeMap::new();
            let mut total = 0;
            for s in &series {
                let v = s.value_at(date);
                total += v;
                *by_category.entry(s.account.kind.category()).or_insert(0) += v;
            }
            by_category.retain(|_, v| *v != 0);
            HistoryPoint { date, total_cents: total, by_category }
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
    let mut summaries = Vec::with_capacity(series.len());
    let (mut total_invested, mut total_tracked_value, mut any_invested) = (0, 0, false);
    for s in &series {
        let value = s.value_at(today);
        // Un compte clôturé (valeur retombée à 0) ne compte plus dans la plus-value.
        let invested = s.invested_at(today).filter(|_| !(s.account.archived && value == 0));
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
            gain: invested.map(|inv| Gain::new(value, inv)),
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
        history,
        accounts: summaries,
        gain: any_invested.then(|| Gain::new(total_tracked_value, total_invested)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            val(1, "2026-06-01", 12_000_00), // versé non ressaisi : on garde 9 000 €
            val(2, "2026-01-01", 3_000_00),
            val(3, "2026-01-01", 5_000_00), // pas de versé : exclu du calcul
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

        let livret = db.accounts.iter().find(|a| a.account.id == 3).unwrap();
        assert!(livret.gain.is_none());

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
        let accounts = [acc(1, AccountKind::LivretA, false), acc(2, AccountKind::Pea, false)];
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
        assert_eq!(db.history[1].by_category[&Category::Bourse], 5_000_00);
        assert_eq!(db.history[1].by_category[&Category::EpargneReglementee], 10_000_00);
    }

    #[test]
    fn allocation_shares_and_changes() {
        let accounts = [acc(1, AccountKind::LivretA, false), acc(2, AccountKind::Crypto, false)];
        let vals = [
            val(1, "2025-01-01", 7_500_00),
            val(2, "2025-01-01", 2_500_00),
            val(2, "2025-12-20", 3_000_00),
        ];
        let db = dashboard(&accounts, &vals, &[], d("2026-01-01"));

        assert_eq!(db.total_cents, 10_500_00);
        assert_eq!(db.by_category[0].key, Category::EpargneReglementee);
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
        let accounts = [acc(1, AccountKind::Cto, true), acc(2, AccountKind::Pea, false)];
        let vals = [val(1, "2026-01-01", 1_000_00), val(2, "2026-01-01", 2_000_00)];
        let db = dashboard(&accounts, &vals, &[], d("2026-06-01"));
        assert_eq!(db.history[0].total_cents, 3_000_00);
        assert_eq!(db.total_cents, 2_000_00);
        // les comptes actifs d'abord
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
        let accounts = [acc(1, AccountKind::Immobilier, false), acc(2, AccountKind::LivretA, false)];
        let vals = [val(1, "2026-01-01", 300_000_00), val(2, "2025-12-01", 10_000_00)];
        let prop = Property {
            account_id: 1,
            property_type: PropertyType::Appartement,
            usage: Usage::ResidencePrincipale,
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
            loan: Some(Loan { amount_cents: 100_000_00, rate_pct: 0.0, months: 100, start_date: d("2026-01-01") }),
        };
        let db = dashboard(&accounts, &vals, &[prop], d("2026-04-01"));
        // 3 échéances payées : reste 97 000 € ; (300 000 − 97 000) × 50 % = 101 500 €
        let immo = db.accounts.iter().find(|a| a.account.id == 1).unwrap();
        assert_eq!(immo.value_cents, 101_500_00);
        assert_eq!(db.total_cents, 111_500_00);
        // un point par mois pendant le crédit
        let dates: Vec<_> = db.history.iter().map(|p| p.date).collect();
        assert!(dates.contains(&d("2026-02-01")) && dates.contains(&d("2026-03-01")));
        assert_eq!(db.history[0].date, d("2025-12-01"));
        assert_eq!(db.history[0].total_cents, 10_000_00);
    }
}
