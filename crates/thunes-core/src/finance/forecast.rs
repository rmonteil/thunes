//! Prévision du solde des comptes courants : à 30 jours et en fin de mois.
//!
//! - Les **opérations régulières** (salaire, loyer, prélèvements, virements
//!   permanents) sont repérées dans l'historique : même compte, même libellé
//!   (sans ses numéros), même sens, chaque mois, montant stable. C'est le seul
//!   détecteur de l'application : la liste des abonnements du budget le lit aussi.
//! - Les **dépenses courantes** (carte, achats ponctuels) sont lissées par jour,
//!   d'après les 90 derniers jours hors opérations régulières.
//! - Les **opérations permanentes** saisies ou confirmées (`crate::standing`)
//!   passent en priorité : elles remplacent la série détectée qu'elles
//!   couvrent et ajoutent les échéances trimestrielles ou annuelles. Une
//!   opération permanente suspendue fait taire sa série.
//! - Un **découvert** est annoncé dès qu'un compte passerait sous zéro, avec le
//!   virement qui l'éviterait.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::Serialize;

use super::categorize::{OpCategory, Operation, label_stem};
use super::profile::ExpenseKind;
use crate::model::{Account, AccountKind, Cents};
use crate::standing::StandingOrder;

/// Une opération qui revient chaque mois.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Series {
    pub account_id: i64,
    /// Libellé sans ses numéros (« PRLV NETFLIX »).
    pub label: String,
    /// Montant signé habituel (médiane des dernières fois).
    pub amount_cents: Cents,
    /// Jour du mois habituel.
    pub day: u32,
    /// Nombre de mois distincts où elle est apparue.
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

/// Jour `day` du mois de `d`, ramené au dernier jour du mois si besoin.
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

/// Une sortie de plus de 3 fois la médiane est ponctuelle : hors des dépenses courantes.
const ONE_OFF_FACTOR: Cents = 3;

fn median(mut v: Vec<i64>) -> i64 {
    v.sort_unstable();
    if v.is_empty() { 0 } else { v[v.len() / 2] }
}

/// Repère les opérations mensuelles parmi `ops` (catégories `cats`, dans le
/// même ordre), encore actives à la date `reference`.
///
/// Critères : au moins 3 mois distincts dont 3 dans les 6 derniers mois, pas
/// plus d'une fois par mois (un doublon toléré), au moins 80 % des derniers
/// montants à ±10 % (sorties) ou ±20 % (entrées : primes, heures sup) de la
/// médiane, et vue il y a moins de 45 jours.
pub fn recurring_series(
    ops: &[Operation],
    cats: &[OpCategory],
    reference: NaiveDate,
) -> Vec<Series> {
    type Seen = Vec<(NaiveDate, Cents, OpCategory)>;
    let mut groups: HashMap<(i64, String, bool), Seen> = HashMap::new();
    for (o, c) in ops.iter().zip(cats) {
        // Opération ventilée : une seule occurrence, pour son montant total
        // (catégorie de la première part).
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

// ------------------------------------------------------------------ prévision

/// Une opération attendue.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    pub date: NaiveDate,
    pub account_id: i64,
    pub label: String,
    pub amount_cents: Cents,
    pub category: OpCategory,
    /// Attendue plus tôt d'après l'habitude, pas encore passée.
    pub late: bool,
    /// Opération permanente d'où vient l'échéance ; absente = repérée dans l'historique.
    pub standing_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DayPoint {
    pub date: NaiveDate,
    pub balance_cents: Cents,
}

/// Découvert annoncé sur un compte.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Overdraft {
    pub account_id: i64,
    pub account_name: String,
    /// Premier jour sous zéro.
    pub date: NaiveDate,
    /// Point le plus bas sur la période, et sa date.
    pub lowest_cents: Cents,
    pub lowest_date: NaiveDate,
    /// Virement conseillé (arrondi aux 50 € supérieurs) pour rester au-dessus de zéro.
    pub top_up_cents: Cents,
    /// Plus grosse sortie attendue ce jour-là ou juste avant : ce qui fait basculer.
    pub cause: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AccountForecast {
    pub account_id: i64,
    pub name: String,
    /// Solde de départ (dernier solde connu, plus les opérations passées depuis).
    pub balance_cents: Cents,
    pub balance_date: NaiveDate,
    /// Solde trop ancien (plus de 7 jours) : la prévision part de là.
    pub stale: bool,
    pub end_of_month_cents: Cents,
    /// Solde après les opérations attendues d'ici la fin du mois (prélèvements,
    /// virements, salaire), sans les dépenses courantes : le « solde à venir ».
    pub after_upcoming_cents: Cents,
    pub in_30_days_cents: Cents,
    pub lowest_cents: Cents,
    pub lowest_date: NaiveDate,
    /// Dépenses courantes lissées, par mois (positif).
    pub everyday_monthly_cents: Cents,
    pub overdraft: Option<Overdraft>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Forecast {
    /// Faux s'il n'y a ni compte courant avec un solde, ni opérations.
    pub available: bool,
    pub month_end: Option<NaiveDate>,
    pub horizon_end: Option<NaiveDate>,
    /// Comptes courants du périmètre, chacun en entier (un découvert est celui du compte).
    pub accounts: Vec<AccountForecast>,
    /// Total des comptes courants, à hauteur de la quote-part du périmètre.
    pub daily: Vec<DayPoint>,
    pub balance_cents: Cents,
    pub end_of_month_cents: Cents,
    /// Solde à venir (opérations attendues d'ici la fin du mois, sans les dépenses courantes).
    pub after_upcoming_cents: Cents,
    /// Sorties attendues d'ici la fin du mois (positif), sans les virements entre
    /// ses propres comptes : l'argent déjà promis, retiré du « vrai disponible ».
    pub upcoming_out_cents: Cents,
    pub in_30_days_cents: Cents,
    /// Opérations attendues d'aujourd'hui à la fin de la période, par date.
    pub events: Vec<Event>,
    /// Dépenses courantes lissées de tous les comptes, par mois.
    pub everyday_monthly_cents: Cents,
    pub overdrafts: Vec<Overdraft>,
}

/// Prochaines échéances d'une série après `start`, jusqu'à `end` inclus.
fn schedule(s: &Series, start: NaiveDate, end: NaiveDate) -> Vec<(NaiveDate, bool)> {
    let mut out = vec![];
    let mut next = on_day(
        s.last_date
            .checked_add_months(Months::new(1))
            .unwrap_or(s.last_date),
        s.day,
    );
    // Attendue avant la date de départ et pas encore vue : en retard (une semaine
    // au plus), sinon on considère ce mois-là comme sauté.
    while next <= start {
        if (start - next).num_days() <= 7 {
            out.push((start + Days::new(1), true));
        }
        next = on_day(
            next.checked_add_months(Months::new(1)).unwrap_or(end),
            s.day,
        );
    }
    while next <= end {
        out.push((next, false));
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

/// Échéances des opérations permanentes actives du compte, de `start` (exclu)
/// à `end`. Une échéance déjà passée sur le compte (opération reconnue à
/// ±10 jours) n'est pas comptée deux fois ; une échéance de la semaine passée,
/// pas encore vue, est attendue demain (en retard).
fn standing_events(
    orders: &[StandingOrder],
    account_id: i64,
    mine: &[(&Operation, &OpCategory)],
    start: NaiveDate,
    end: NaiveDate,
    today: NaiveDate,
) -> Vec<Event> {
    let ops: Vec<Operation> = mine.iter().map(|(o, _)| (*o).clone()).collect();
    let mut out = vec![];
    for so in orders
        .iter()
        .filter(|o| o.account_id == account_id && !o.paused)
    {
        let category = so.category.unwrap_or(OpCategory::Inconnu);
        for due in so.occurrences(start - Days::new(7), end) {
            if so.paid(due, &ops, today) {
                continue;
            }
            let (date, late) = if due <= start {
                (start + Days::new(1), true)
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
                standing_id: Some(so.id),
            });
        }
    }
    out
}

fn round_up_50(cents: Cents) -> Cents {
    let step = 50_00;
    ((cents + step - 1) / step).max(1) * step
}

/// Prévoit le solde de chaque compte courant du périmètre (`weights` > 0).
///
/// `balances` : dernier solde connu de chaque compte (date, centimes).
/// `cats` : catégorie de chaque opération (même ordre que `ops`).
/// `orders` : opérations permanentes (toutes, suspendues comprises).
pub fn forecast(
    accounts: &[Account],
    balances: &HashMap<i64, (NaiveDate, Cents)>,
    ops: &[Operation],
    cats: &[OpCategory],
    weights: &HashMap<i64, f64>,
    orders: &[StandingOrder],
    today: NaiveDate,
) -> Forecast {
    let month_end_d = month_end(today);
    let horizon = (today + Days::new(30)).max(month_end_d);
    let in_30 = today + Days::new(30);
    let current: Vec<&Account> = accounts
        .iter()
        .filter(|a| {
            a.kind == AccountKind::CompteCourant
                && !a.archived
                && weights.get(&a.id).copied().unwrap_or(0.0) > 0.0
        })
        .collect();
    // Une série couverte par une opération permanente laisse la place à celle-ci.
    let series: Vec<Series> = recurring_series(ops, cats, today)
        .into_iter()
        .filter(|s| !orders.iter().any(|o| o.covers(s)))
        .collect();
    let regular: HashSet<(i64, String, bool)> = series.iter().map(Series::key).collect();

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
        // Opérations passées après le dernier solde (relevé importé, synchro partielle).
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
        let start_bal = bal + after.iter().map(|(o, _)| o.amount_cents).sum::<Cents>();

        // Dépenses courantes : sorties non régulières des 90 jours avant le départ.
        let first_op = mine.iter().map(|(o, _)| o.date).min();
        let window_start = start - Days::new(90);
        let covered = first_op.map_or(0, |f| (start - f.max(window_start)).num_days());
        let everyday_daily = if covered >= 28 {
            // Sans les impôts (taxe foncière, solde d'impôt) ni les grosses sorties
            // ponctuelles (plus de 3 fois la sortie médiane) : elles ne se
            // reproduisent pas chaque mois et annonceraient de faux découverts.
            let outflows: Vec<Cents> = mine
                .iter()
                .filter(|(o, c)| {
                    o.amount_cents < 0
                        && o.date > window_start
                        && o.date <= start
                        && matches!(c, OpCategory::Depense(_) | OpCategory::Inconnu)
                        && **c != OpCategory::Depense(ExpenseKind::Impots)
                        && !regular.contains(&(a.id, label_stem(&o.full_label()), false))
                        && !orders.iter().any(|so| so.matches(o))
                })
                .map(|(o, _)| -o.amount_cents)
                .collect();
            let limit = if outflows.len() >= 5 {
                median(outflows.clone()) * ONE_OFF_FACTOR
            } else {
                Cents::MAX
            };
            let spent: Cents = outflows.iter().filter(|x| **x <= limit).sum();
            spent as f64 / covered as f64
        } else {
            0.0
        };

        let mut events: Vec<Event> = series
            .iter()
            .filter(|s| s.account_id == a.id)
            .flat_map(|s| {
                schedule(s, start, horizon)
                    .into_iter()
                    .map(move |(date, late)| Event {
                        date,
                        account_id: a.id,
                        label: s.label.clone(),
                        amount_cents: s.amount_cents,
                        category: s.category,
                        late,
                        standing_id: None,
                    })
            })
            .collect();
        events.extend(standing_events(orders, a.id, &mine, start, horizon, today));
        events.sort_by_key(|e| (e.date, e.amount_cents));

        // Solde jour par jour, de la date de départ à la fin de la période.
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
        let overdraft = points.iter().find(|p| p.1 < -50.0).map(|p| {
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
                e.date <= month_end_d && e.amount_cents < 0 && e.category != OpCategory::Interne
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
            overdraft,
        });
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
        }
    }
    fn account() -> Account {
        Account {
            id: 1,
            name: "Compte courant".into(),
            institution: "Banque".into(),
            kind: AccountKind::CompteCourant,
            currency: "EUR".into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        }
    }

    /// Six mois : salaire le 28, loyer le 5, Netflix le 12, courses chaque semaine.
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
        // Courses chaque semaine : pas une opération mensuelle.
        assert!(!labels.iter().any(|l| l.0 == "CB CARREFOUR"));
        // Arrêtée depuis plus de 45 jours : plus active.
        assert!(recurring_series(&ops, &cats, d("2027-02-20")).is_empty());
    }

    #[test]
    fn split_monthly_payment_stays_one_series() {
        use crate::finance::categorize::Rule;
        use crate::finance::profile::ExpenseKind;
        use crate::finance::split::{RuleShare, expand_splits};
        // Le loyer ventilé (80 % logement, 20 % charges en énergie) reste une échéance de 900 €.
        let mut rule = Rule::contains("LOYER", OpCategory::Depense(ExpenseKind::Logement));
        rule.shares = vec![RuleShare {
            category: OpCategory::Depense(ExpenseKind::Energie),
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
        // Courses : 1 000 € par mois environ, lissés sur 90 jours.
        assert!(
            (a.everyday_monthly_cents - 100_000).abs() < 15_000,
            "{}",
            a.everyday_monthly_cents
        );
        // Netflix le 12, salaire le 28, loyer de janvier le 5 : dans les 30 jours.
        let ev: Vec<_> = f
            .events
            .iter()
            .map(|e| (e.date, e.label.as_str()))
            .collect();
        assert_eq!(ev[0], (d("2026-12-12"), "PRLV NETFLIX"));
        assert!(ev.contains(&(d("2026-12-28"), "VIR SALAIRE ACME")));
        assert!(ev.contains(&(d("2027-01-05"), "PRLV LOYER AGENCE")));
        // Le loyer de décembre est déjà passé : pas compté deux fois.
        assert!(!ev.contains(&(d("2026-12-05"), "PRLV LOYER AGENCE")));
        // 600 € de départ, ~33 €/jour de courses : à découvert avant le salaire.
        let o = a.overdraft.as_ref().expect("découvert prévu");
        assert!(
            o.date > d("2026-12-12") && o.date < d("2026-12-28"),
            "{o:?}"
        );
        assert!(o.top_up_cents >= -o.lowest_cents && o.top_up_cents % 5_000 == 0);
        // Fin de mois : remonté grâce au salaire.
        assert!(a.end_of_month_cents > 0);
        assert_eq!(f.daily.first().unwrap().date, d("2026-12-06"));
        assert_eq!(f.daily.last().unwrap().date, d("2027-01-05"));
    }

    #[test]
    fn grosses_depenses_ponctuelles_hors_des_depenses_courantes() {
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
        // Une sortie de 1 200 € en octobre (achat ponctuel) ne gonfle pas les dépenses courantes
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
        // Solde du 30 novembre : le loyer et les courses de décembre passés s'y ajoutent.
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
        // Pas de solde : pas de prévision pour ce compte.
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
        // Le loyer confirmé à 950 € (hausse annoncée), une assurance trimestrielle,
        // Netflix suspendu.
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
                frequency: Frequency::Trimestrielle,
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
        // Le loyer de décembre est passé (5/12) : seul celui de janvier, au nouveau montant.
        assert!(ev.contains(&(d("2027-01-05"), "Loyer", -95_000, Some(1))));
        assert!(!ev.iter().any(|e| e.1 == "PRLV LOYER AGENCE"));
        assert!(
            !ev.iter()
                .any(|e| e.1.contains("NETFLIX") || e.1 == "Netflix")
        );
        // Solde à venir : aujourd'hui + assurance + salaire d'ici la fin du mois.
        let a = &f.accounts[0];
        assert_eq!(a.after_upcoming_cents, 300_000 - 18_000 + 250_000);
    }
}
