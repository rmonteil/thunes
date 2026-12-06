//! Versements dont on ignore la valeur du compte ce jour-là.
//!
//! Personne ne sait à combien était son PEA le jour d'un versement fait il y a
//! trois ans. On enregistre donc le versement seul (source [`SOURCE`]) et la
//! valeur de ce jour-là est **estimée** à partir des valeurs connues :
//!
//! - entre deux valeurs connues, la plus-value en euros (valeur − total versé)
//!   est interpolée linéairement dans le temps, puis ajoutée au total versé du
//!   jour : un versement fait monter la valeur estimée exactement de son
//!   montant, sans créer de fausse plus-value ni de fausse chute ;
//! - avant la première valeur connue, le compte part de « valeur = versé »
//!   (plus-value nulle) au premier versement ;
//! - après la dernière valeur connue, sa plus-value est figée.
//!
//! Les points estimés sont recalculés à chaque valeur saisie, modifiée ou
//! supprimée : une valeur connue prend toujours le pas sur une estimation.

use chrono::NaiveDate;

use crate::model::Cents;

/// Source des valorisations dont la valeur est estimée par Thunes.
pub const SOURCE: &str = "versement";

/// Une ligne d'historique, dans l'ordre chronologique.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    /// Valeur inconnue, à estimer.
    pub estimated: bool,
}

/// Nouvelle valeur de chaque ligne estimée (`None` pour une valeur connue).
pub fn estimate(rows: &[Row]) -> Vec<Option<Cents>> {
    // Total versé connu à chaque ligne (le dernier saisi vaut tant qu'il n'a pas changé).
    let mut invested = Vec::with_capacity(rows.len());
    let mut last = None;
    for r in rows {
        last = r.invested_cents.or(last);
        invested.push(last);
    }
    // Ancres : plus-value en euros des valeurs connues dont on connaît aussi le total versé.
    let mut anchors: Vec<(NaiveDate, f64)> = rows
        .iter()
        .zip(&invested)
        .filter(|(r, _)| !r.estimated)
        .filter_map(|(r, inv)| inv.map(|i| (r.date, (r.value_cents - i) as f64)))
        .collect();
    // Le compte démarre à « valeur = versé » s'il commence par des versements estimés.
    if let Some(first) = rows.first().filter(|r| r.estimated)
        && anchors.first().is_none_or(|a| a.0 > first.date)
    {
        anchors.insert(0, (first.date, 0.0));
    }

    rows.iter()
        .zip(&invested)
        .map(|(r, inv)| {
            if !r.estimated {
                return None;
            }
            let inv = inv.unwrap_or(0);
            let gain = gain_at(&anchors, r.date);
            Some(((inv as f64 + gain).round() as Cents).max(0))
        })
        .collect()
}

fn gain_at(anchors: &[(NaiveDate, f64)], date: NaiveDate) -> f64 {
    let next = anchors.partition_point(|a| a.0 < date);
    match (next.checked_sub(1).map(|i| anchors[i]), anchors.get(next)) {
        (_, Some(b)) if b.0 == date => b.1,
        (Some(a), Some(b)) => {
            let span = (b.0 - a.0).num_days() as f64;
            let t = (date - a.0).num_days() as f64 / span;
            a.1 + (b.1 - a.1) * t
        }
        (Some(a), None) => a.1,
        (None, Some(b)) => b.1,
        (None, None) => 0.0,
    }
}

/// Totaux versés saisis par erreur comme « versement du jour » : chaque ligne
/// prend la somme des montants jusqu'à elle (lignes chronologiques).
pub fn cumulate(invested: &[Option<Cents>]) -> Vec<Option<Cents>> {
    let mut sum = 0;
    invested
        .iter()
        .map(|i| {
            i.map(|c| {
                sum += c;
                sum
            })
        })
        .collect()
}

/// Le total versé baisse d'une ligne à l'autre : signe le plus courant d'un
/// versement du jour saisi à la place du cumul.
pub fn invested_drops(invested: &[Option<Cents>]) -> bool {
    let known: Vec<Cents> = invested.iter().flatten().copied().collect();
    known.windows(2).any(|w| w[1] < w[0])
}

/// Versements d'une année d'après l'historique du total versé (points datés,
/// dans l'ordre) : somme des hausses datées de l'année. Le premier total connu
/// ne compte que si le compte a été ouvert cette année-là (sinon il cumule
/// aussi les années précédentes).
pub fn paid_in_year(points: &[(NaiveDate, Cents)], year: i32, opened_in_year: bool) -> Cents {
    use chrono::Datelike;
    let mut prev: Option<Cents> = None;
    let mut sum = 0;
    for (d, inv) in points {
        if d.year() > year {
            break;
        }
        if d.year() == year {
            match prev {
                Some(p) => sum += (inv - p).max(0),
                None if opened_in_year => sum += (*inv).max(0),
                None => {}
            }
        }
        prev = Some(*inv);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn row(date: &str, value: Cents, invested: Option<Cents>, estimated: bool) -> Row {
        Row {
            date: d(date),
            value_cents: value,
            invested_cents: invested,
            estimated,
        }
    }

    #[test]
    fn versements_de_l_annee() {
        let pts = [
            (d("2025-12-31"), 10_000_00),
            (d("2026-03-01"), 12_000_00),
            (d("2026-10-15"), 17_000_00),
            (d("2027-01-10"), 20_000_00),
        ];
        assert_eq!(paid_in_year(&pts, 2026, false), 7_000_00);
        // Premier total connu dans l'année : compté seulement si le compte y a été ouvert
        assert_eq!(paid_in_year(&pts[1..], 2026, false), 5_000_00);
        assert_eq!(paid_in_year(&pts[1..], 2026, true), 17_000_00);
        // Un retrait ne compte pas comme un versement négatif
        let pts = [
            (d("2026-01-01"), 10_000_00),
            (d("2026-05-01"), 8_000_00),
            (d("2026-06-01"), 9_000_00),
        ];
        assert_eq!(paid_in_year(&pts, 2026, false), 1_000_00);
    }

    #[test]
    fn interpolates_the_gain_between_known_values() {
        let rows = [
            row("2024-01-01", 1_000_00, Some(1_000_00), false),
            // plus-value de 0 € puis 400 € : à mi-chemin ≈ 200 € ; 1 500 € versés → ≈ 1 700 €
            row("2024-07-01", 0, Some(1_500_00), true),
            row("2025-01-01", 2_400_00, Some(2_000_00), false),
        ];
        let span = (d("2025-01-01") - d("2024-01-01")).num_days() as f64;
        let t = (d("2024-07-01") - d("2024-01-01")).num_days() as f64 / span;
        let expected = (1_500_00.0 + 400_00.0 * t).round() as Cents;
        assert_eq!(estimate(&rows), vec![None, Some(expected), None]);
    }

    #[test]
    fn starts_at_invested_before_the_first_known_value() {
        let rows = [
            row("2020-01-01", 0, Some(1_000_00), true),
            row("2021-01-01", 0, Some(2_000_00), true),
            row("2022-01-01", 3_600_00, Some(3_000_00), false),
        ];
        let est = estimate(&rows);
        assert_eq!(est[0], Some(1_000_00), "premier versement : valeur = versé");
        // mi-chemin entre 0 € et 600 € de plus-value
        let v = est[1].unwrap();
        assert!((2_290_00..=2_310_00).contains(&v), "{v}");
    }

    #[test]
    fn keeps_the_last_gain_after_the_last_known_value() {
        let rows = [
            row("2024-01-01", 1_200_00, Some(1_000_00), false),
            row("2024-06-01", 0, Some(1_500_00), true),
        ];
        assert_eq!(estimate(&rows), vec![None, Some(1_700_00)]);
    }

    #[test]
    fn a_deposit_adds_exactly_its_amount_after_the_last_value() {
        // PEA à 30 000 € pour 15 000 € versés, puis 10 000 € versés : 40 000 €, pas 50 000 €.
        let rows = [
            row("2024-01-01", 30_000_00, Some(15_000_00), false),
            row("2026-12-01", 0, Some(25_000_00), true),
        ];
        assert_eq!(estimate(&rows), vec![None, Some(40_000_00)]);
    }

    #[test]
    fn a_deposit_between_two_values_does_not_create_a_fake_drop() {
        let rows = [
            row("2024-01-01", 30_000_00, Some(15_000_00), false),
            row("2024-02-01", 0, Some(30_000_00), true),
            row("2025-01-01", 49_500_00, Some(30_000_00), false),
        ];
        // plus-value de 15 000 € puis 19 500 € : ≈ 15 381 € un mois plus tard
        let v = estimate(&rows)[1].unwrap();
        assert!((45_370_00..=45_390_00).contains(&v), "{v}");
    }

    #[test]
    fn only_deposits_means_value_equals_invested() {
        let rows = [
            row("2024-01-01", 0, Some(500_00), true),
            row("2024-02-01", 0, Some(800_00), true),
        ];
        assert_eq!(estimate(&rows), vec![Some(500_00), Some(800_00)]);
    }

    #[test]
    fn known_value_without_invested_uses_the_previous_total() {
        let rows = [
            row("2024-01-01", 0, Some(1_000_00), true),
            row("2024-02-01", 1_100_00, None, false),
            row("2024-03-01", 0, Some(1_500_00), true),
        ];
        assert_eq!(estimate(&rows)[2], Some(1_600_00));
    }

    #[test]
    fn cumulates_daily_deposits() {
        assert_eq!(
            cumulate(&[Some(1_000_00), None, Some(500_00), Some(200_00)]),
            vec![Some(1_000_00), None, Some(1_500_00), Some(1_700_00)]
        );
        assert!(invested_drops(&[Some(1_000_00), None, Some(500_00)]));
        assert!(!invested_drops(&[
            Some(1_000_00),
            Some(1_000_00),
            Some(1_500_00)
        ]));
    }
}
