//! Évolution de l'encours d'un compte, pour sa fiche.
//!
//! Les valorisations d'un compte viennent de sources très différentes : solde
//! du jour lu à la synchro, fins de mois reconstituées, soldes des relevés
//! importés, valeurs saisies, versements dont la valeur est estimée, valeur
//! des lignes de bourse, historique crypto… Affichées telles quelles, elles
//! forment une liste de dates sans logique apparente, qui ressemble à une liste
//! d'opérations. Ce module en tire trois vues séparées :
//!
//! - **l'encours** jour par jour pour le graphique : quand le compte a des
//!   opérations, le solde de chaque journée est recalculé à partir du solde
//!   connu le plus proche (après, sinon avant) et des opérations entre les
//!   deux, ce qui donne une courbe juste même si les soldes enregistrés sont
//!   épars ;
//! - **un solde par mois** pour la liste (le dernier connu du mois) ;
//! - **les mouvements** : opérations du compte, ou versements et retraits
//!   déduits du total versé pour un placement.
//!
//! Les soldes enregistrés qui ne retombent pas sur les opérations sont signalés
//! (il manque des opérations, ou le solde est faux), jamais corrigés en silence.

use chrono::{Datelike, Days, NaiveDate};
use serde::Serialize;

use crate::model::{AccountKind, Cents, Valuation};

/// Une opération du compte, dans l'ordre chronologique.
#[derive(Debug, Clone)]
pub struct Op {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

/// D'où vient un point de l'encours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Saisi à la main.
    Saisi,
    /// Solde lu à la synchronisation (banque, plateforme crypto).
    Synchro,
    /// Repris d'un relevé importé.
    Releve,
    /// Recalculé d'après les opérations.
    Calcule,
    /// Valeur estimée d'après les versements (valeur du jour inconnue).
    Estime,
    /// Valeur des lignes au cours du jour.
    Cours,
    /// Reconstitué depuis l'historique des transactions crypto.
    Crypto,
    /// Bien immobilier : prix d'achat ou estimation de marché.
    Marche,
}

impl Origin {
    pub fn of_source(source: &str) -> Origin {
        match source {
            "banque" | "coinbase" | "binance" => Origin::Synchro,
            "import" => Origin::Releve,
            "historique" => Origin::Calcule,
            crate::deposits::SOURCE => Origin::Estime,
            crate::securities::VALUE_SOURCE => Origin::Cours,
            "crypto_historique" => Origin::Crypto,
            "achat" | "estimation" => Origin::Marche,
            _ => Origin::Saisi,
        }
    }

    /// Un solde « constaté » (lu, saisi, importé) : il sert d'ancre au recalcul.
    /// Les points déjà calculés par Thunes n'en sont pas.
    fn is_anchor(self) -> bool {
        !matches!(self, Origin::Calcule | Origin::Estime | Origin::Marche)
    }
}

/// Un point de la courbe de l'encours.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Point {
    pub date: NaiveDate,
    pub value_cents: Cents,
    /// Total versé connu à cette date (placements).
    pub invested_cents: Option<Cents>,
    pub origin: Origin,
}

/// Solde d'un mois (le dernier connu du mois).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Month {
    /// AAAA-MM.
    pub month: String,
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub origin: Origin,
    /// Variation depuis le mois précédent.
    pub change_cents: Option<Cents>,
}

/// Nature d'un mouvement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementKind {
    /// Opération bancaire ou importée.
    Operation,
    /// Versement (hausse du total versé).
    Versement,
    /// Retrait (baisse du total versé).
    Retrait,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Movement {
    pub date: NaiveDate,
    pub amount_cents: Cents,
    pub label: String,
    pub kind: MovementKind,
    /// Ligne d'historique qui porte ce versement (pour la modifier).
    pub valuation_id: Option<i64>,
    pub operation_id: Option<i64>,
}

/// Solde enregistré qui ne colle pas avec les opérations.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Mismatch {
    pub valuation_id: i64,
    pub date: NaiveDate,
    pub stored_cents: Cents,
    /// Solde que donnent les opérations depuis le solde suivant.
    pub computed_cents: Cents,
    /// Date du solde suivant qui sert de référence.
    pub reference_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct AccountHistory {
    /// Courbe de l'encours, du plus ancien au plus récent.
    pub points: Vec<Point>,
    /// Un solde par mois, du plus récent au plus ancien.
    pub months: Vec<Month>,
    /// Mouvements, du plus récent au plus ancien.
    pub movements: Vec<Movement>,
    /// Soldes enregistrés en désaccord avec les opérations.
    pub mismatches: Vec<Mismatch>,
    /// L'encours a été recalculé d'après les opérations.
    pub from_operations: bool,
    /// Les mouvements sont des versements déduits du total versé.
    pub deposits: bool,
}

/// Construit l'historique d'un compte. `valuations` et `ops` dans n'importe quel ordre.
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
    let use_ops = !ops.is_empty() && !anchors.is_empty() && kind != AccountKind::Immobilier;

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

/// Solde de chaque journée où il se passe quelque chose (opération ou solde
/// constaté), recalculé depuis le solde constaté le plus proche.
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

    // Cumul des opérations jusqu'à chaque date (inclus) : ops_until(d).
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
    // Une valeur par date d'ancre : la dernière enregistrée ce jour-là.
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
                Origin::Calcule
            };
            (a.value_cents - (ops_until(a.date) - ops_until(d)), origin)
        } else {
            let a = day_anchors[day_anchors.len() - 1];
            (
                a.value_cents + (ops_until(d) - ops_until(a.date)),
                Origin::Calcule,
            )
        }
    };

    // Dates : veille de la première opération, chaque jour d'opération, chaque
    // solde constaté, chaque fin de mois (pour la liste), et la dernière date.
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
    // Avant les opérations : les valeurs enregistrées telles quelles.
    for p in stored_points(vals) {
        if p.date < start && p.origin != Origin::Calcule {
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

    // Deux soldes constatés successifs doivent se rejoindre par les opérations.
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

/// Versements et retraits : chaque variation du total versé.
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
                MovementKind::Versement
            } else {
                MovementKind::Retrait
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
    NaiveDate::from_ymd_opt(y, m, 1).expect("date valide") - Days::new(1)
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
        // Livret A : solde lu à la synchro aujourd'hui, opérations des mois passés,
        // vieille fin de mois « historique » périmée qui ne doit pas s'afficher.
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
        // Un solde par mois, du plus récent au plus ancien, avec la variation.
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
        assert_eq!(h.months[0].origin, Origin::Synchro);
        assert_eq!(h.months[1].origin, Origin::Calcule);
        // Les opérations restent à part, de la plus récente à la plus ancienne.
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
        // Relevé importé fin juin, synchro aujourd'hui ; il manque des opérations entre les deux.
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
        // Avant le relevé : recalculé depuis le relevé (pas depuis le solde du jour).
        assert_eq!(at("2026-06-09"), 1_500_00);
        assert_eq!(at("2026-06-30"), 2_000_00);
        // Entre les deux : recalculé depuis le solde du jour.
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
        let h = build(AccountKind::CompteCourant, &vals, &ops, d("2026-12-05"));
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
        // PEA : versements saisis sans valeur (estimés) et une valeur connue.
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
        assert_eq!(h.points[0].origin, Origin::Estime);
        let mv: Vec<_> = h
            .movements
            .iter()
            .map(|m| (m.kind, m.amount_cents, m.valuation_id))
            .collect();
        assert_eq!(
            mv,
            vec![
                (MovementKind::Retrait, -300_00, Some(4)),
                (MovementKind::Versement, 500_00, Some(2)),
                (MovementKind::Versement, 1_000_00, Some(1)),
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
