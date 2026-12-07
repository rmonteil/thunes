//! Calculs du tableau de bord : patrimoine total, répartition, historique.
//!
//! Principe : chaque compte a des valorisations ponctuelles. Entre deux
//! valorisations, on considère que la valeur reste celle du dernier relevé
//! (report en avant). Un compte archivé ne compte plus après son dernier relevé.
//!
//! Biens immobiliers : la valorisation est celle du bien entier, nette du
//! capital restant dû sur le crédit.
//!
//! Périmètre : chaque compte est compté pour la part économique des personnes
//! sélectionnées (compte joint, usufruit, nue-propriété…), voir `people`. Les
//! quote-parts sont évaluées à la date du tableau de bord ; pour un compte
//! démembré, l'historique suit aussi leur évolution passée (l'usufruitier qui
//! change de tranche du barème, son décès qui éteint l'usufruit).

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
    /// Part de chaque personne sélectionnée (vide hors tableau de bord par personne).
    pub by_person: BTreeMap<i64, Cents>,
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
    /// Date de ce versé.
    pub invested_on: Option<NaiveDate>,
    /// Plus-value latente : valeur actuelle - versé.
    pub gain: Option<Gain>,
    /// Part du compte comptée dans le périmètre (0..1).
    pub weight: f64,
    /// Valeur du compte entier (bien : net du crédit), avant quote-part.
    pub full_value_cents: Cents,
    /// Titulaires du compte (vide si non renseigné).
    pub owners: Vec<Owner>,
    /// Bien financé à crédit : capital restant dû, à la même quote-part que la
    /// valeur (la valeur affichée en est déjà nette).
    pub loan_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gain {
    pub invested_cents: Cents,
    pub gain_cents: Cents,
    /// Performance relative, absente si rien n'a été versé.
    pub pct: Option<f64>,
    /// Le versé date de plus de 3 mois avant la dernière valeur : les versements
    /// faits depuis passent pour de la plus-value. À confirmer.
    #[serde(default)]
    pub stale: bool,
}

/// Écart toléré entre la date du versé et celle de la valeur.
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
    /// Répartition par personne (part économique).
    pub by_person: Vec<Slice<i64>>,
    pub history: Vec<HistoryPoint>,
    pub accounts: Vec<AccountSummary>,
    /// Plus-value latente cumulée des comptes dont le versé est renseigné.
    pub gain: Option<Gain>,
}

/// Parts économiques (personne, part) et poids d'un compte à partir d'une date.
type DatedShares = (NaiveDate, Vec<(i64, f64)>, f64);

/// Valeurs d'un compte triées par date, avec recherche « dernière valeur connue ».
struct Series<'a> {
    account: &'a Account,
    points: Vec<(NaiveDate, Cents)>,
    property: Option<&'a Property>,
    /// Montants versés connus, triés par date.
    invested: Vec<(NaiveDate, Cents)>,
    /// Part économique de chaque personne retenue.
    shares: Vec<(i64, f64)>,
    weight: f64,
    /// Compte démembré : parts successives, chacune valable à partir de sa
    /// date (la première depuis toujours). Vide sinon : `shares` vaut partout.
    dated: Vec<DatedShares>,
    /// Prêts du bien, tableaux calculés une fois (l'historique lit le capital
    /// restant dû à chaque date ; le recalculer à chaque fois coûtait le quart
    /// du temps du tableau de bord, voir l'audit de performances).
    loans: Vec<crate::loan::RemainingCurve>,
}

impl Series<'_> {
    /// Valeur du compte entier (bien : net du crédit).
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

    fn scale(&self, c: Cents) -> Cents {
        if self.weight == 1.0 {
            c
        } else {
            (c as f64 * self.weight).round() as Cents
        }
    }

    /// Parts et poids en vigueur à une date.
    fn shares_at(&self, date: NaiveDate) -> (&[(i64, f64)], f64) {
        let idx = self.dated.partition_point(|(d, _, _)| *d <= date);
        match idx.checked_sub(1).and_then(|i| self.dated.get(i)) {
            Some((_, shares, weight)) => (shares, *weight),
            None => (&self.shares, self.weight),
        }
    }

    /// Valeur comptée dans le périmètre.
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

/// Tableau de bord sans notion de personnes : tout compte à 100 %, un bien à
/// sa quote-part (`share_pct`).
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

/// Tableau de bord d'un périmètre : personnes et types de patrimoine.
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
    // Comptes démembrés : la part économique change à chaque tranche du
    // barème franchie par l'usufruitier et à son décès.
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
            // un compte qui n'est plus dans le périmètre aujourd'hui peut l'avoir été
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

    // Historique : un point à chaque date où au moins une valeur change, plus aujourd'hui.
    let mut dates: BTreeSet<NaiveDate> = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p.0))
        .collect();
    // Le capital restant dû baisse chaque mois : un point par mois pendant le crédit.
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
    // Un point à chaque changement de part d'un compte démembré.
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
            for s in &series {
                let full = s.full_at(date);
                let (shares, weight) = s.shares_at(date);
                let v = if weight == 1.0 {
                    full
                } else {
                    (full as f64 * weight).round() as Cents
                };
                total += v;
                *by_category.entry(s.account.kind.category()).or_insert(0) += v;
                for (p, share) in shares {
                    *by_person.entry(*p).or_insert(0) += (full as f64 * share).round() as Cents;
                }
            }
            by_category.retain(|_, v| *v != 0);
            by_person.retain(|_, v| *v != 0);
            HistoryPoint {
                date,
                total_cents: total,
                by_category,
                by_person,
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
        for (p, share) in &s.shares {
            *person.entry(*p).or_insert(0) += (full as f64 * share).round() as Cents;
        }
        // Un compte clôturé (valeur retombée à 0) ne compte plus dans la plus-value.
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
        assert_eq!(db.history[1].by_category[&Category::Bourse], 5_000_00);
        assert_eq!(
            db.history[1].by_category[&Category::EpargneReglementee],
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
        let accounts = [
            acc(1, AccountKind::Immobilier, false),
            acc(2, AccountKind::LivretA, false),
        ];
        let vals = [
            val(1, "2026-01-01", 300_000_00),
            val(2, "2025-12-01", 10_000_00),
        ];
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
            loans: vec![Loan::simple(100_000_00, 0.0, 100, d("2026-01-01"))],
            acquisition: Default::default(),
        };
        let db = dashboard(&accounts, &vals, &[prop], d("2026-04-01"));
        // 3 échéances payées : reste 97 000 € ; (300 000 − 97 000) × 50 % = 101 500 €
        let immo = db.accounts.iter().find(|a| a.account.id == 1).unwrap();
        assert_eq!(immo.value_cents, 101_500_00);
        // Capital restant dû à la même quote-part : brut = 101 500 + 48 500 = 150 000 €.
        assert_eq!(immo.loan_cents, Some(48_500_00));
        assert_eq!(
            db.accounts
                .iter()
                .find(|a| a.account.id == 2)
                .unwrap()
                .loan_cents,
            None
        );
        assert_eq!(db.total_cents, 111_500_00);
        // un point par mois pendant le crédit
        let dates: Vec<_> = db.history.iter().map(|p| p.date).collect();
        assert!(dates.contains(&d("2026-02-01")) && dates.contains(&d("2026-03-01")));
        assert_eq!(db.history[0].date, d("2025-12-01"));
        assert_eq!(db.history[0].total_cents, 10_000_00);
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
        };
        let mut me = person(1, Relation::Moi);
        me.birth_date = Some(d("1965-01-01")); // 61 ans : usufruit 40 %
        let persons = [
            me,
            person(2, Relation::Conjoint),
            person(3, Relation::Enfant),
        ];
        let accounts = [
            acc(1, AccountKind::CompteCourant, false), // joint 50/50
            acc(2, AccountKind::LivretA, false),       // livret de l'enfant
            acc(3, AccountKind::Cto, false),           // usufruit moi, nue-propriété enfant
        ];
        let vals = [
            val(1, "2026-01-01", 2_000_00),
            val(2, "2026-01-01", 1_000_00),
            val(3, "2026-01-01", 10_000_00),
        ];
        let o = Owner::full;
        let ownership = Ownership {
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
                            right: Right::Usufruit,
                        },
                        Owner {
                            person_id: 3,
                            share_bp: 10_000,
                            right: Right::NuePropriete,
                        },
                    ],
                ),
            ]),
        };
        let today = d("2026-12-03");
        let foyer = dashboard_scoped(
            &accounts,
            &vals,
            &[],
            &ownership,
            &persons,
            &Scope::default(),
            today,
        );
        assert_eq!(foyer.total_cents, 13_000_00);
        let by_person: HashMap<i64, Cents> = foyer
            .by_person
            .iter()
            .map(|s| (s.key, s.value_cents))
            .collect();
        assert_eq!(by_person[&1], 1_000_00 + 4_000_00);
        assert_eq!(by_person[&2], 1_000_00);
        assert_eq!(by_person[&3], 1_000_00 + 6_000_00);

        let moi = Scope {
            persons: vec![1],
            categories: vec![],
        };
        let db = dashboard_scoped(&accounts, &vals, &[], &ownership, &persons, &moi, today);
        assert_eq!(db.total_cents, 5_000_00);
        assert_eq!(
            db.accounts.len(),
            2,
            "le livret de l'enfant est hors périmètre"
        );
        let cto = db.accounts.iter().find(|a| a.account.id == 3).unwrap();
        assert_eq!(
            (cto.value_cents, cto.full_value_cents),
            (4_000_00, 10_000_00)
        );
        assert!((cto.weight - 0.4).abs() < 1e-9);

        let bourse = Scope {
            persons: vec![],
            categories: vec![Category::Bourse],
        };
        let db = dashboard_scoped(&accounts, &vals, &[], &ownership, &persons, &bourse, today);
        assert_eq!(db.total_cents, 10_000_00);
        assert_eq!(db.history.last().unwrap().by_person[&3], 6_000_00);
    }
}
