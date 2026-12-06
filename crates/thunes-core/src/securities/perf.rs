//! Rendement annualisé comparé : « et si les mêmes versements, aux mêmes dates,
//! avaient été placés sur un Livret A, simplement protégés de l'inflation, ou
//! investis dans un fonds MSCI World ? »

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::xirr;
use crate::model::Cents;
use crate::salary::inflation_of;

/// Taux du Livret A (et du LDDS) depuis 2008, avec leur date d'effet.
pub const LIVRET_A_RATES: &[((i32, u32), f64)] = &[
    ((2008, 8), 0.0400),
    ((2009, 2), 0.0250),
    ((2009, 5), 0.0175),
    ((2009, 8), 0.0125),
    ((2010, 8), 0.0175),
    ((2011, 2), 0.0200),
    ((2011, 8), 0.0225),
    ((2013, 2), 0.0175),
    ((2013, 8), 0.0125),
    ((2014, 8), 0.0100),
    ((2015, 8), 0.0075),
    ((2020, 2), 0.0050),
    ((2022, 2), 0.0100),
    ((2022, 8), 0.0200),
    ((2023, 2), 0.0300),
    ((2025, 2), 0.0240),
    ((2025, 8), 0.0170),
    ((2026, 2), 0.0150),
    ((2026, 8), 0.0170),
];

fn ym(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).expect("date")
}

/// Taux du Livret A en vigueur à une date (4 % avant août 2008, ordre de grandeur).
pub fn livret_a_rate(d: NaiveDate) -> f64 {
    LIVRET_A_RATES
        .iter()
        .rev()
        .find(|((y, m), _)| ym(*y, *m) <= d)
        .map_or(0.04, |(_, r)| *r)
}

/// Fait croître un montant entre deux dates avec un taux qui change par paliers.
fn grow(
    amount: f64,
    from: NaiveDate,
    to: NaiveDate,
    breaks: &[NaiveDate],
    rate: impl Fn(NaiveDate) -> f64,
) -> f64 {
    if to <= from {
        return amount;
    }
    let mut v = amount;
    let mut cur = from;
    for &b in breaks
        .iter()
        .filter(|b| **b > from && **b < to)
        .chain(std::iter::once(&to))
    {
        let days = (b - cur).num_days() as f64;
        v *= (1.0 + rate(cur)).powf(days / 365.0);
        cur = b;
    }
    v
}

fn livret_breaks() -> Vec<NaiveDate> {
    LIVRET_A_RATES
        .iter()
        .map(|((y, m), _)| ym(*y, *m))
        .collect()
}

fn year_breaks(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    (from.year() + 1..=to.year()).map(|y| ym(y, 1)).collect()
}

/// Cours d'une série à une date : le dernier connu avant, sinon le premier
/// dans les 10 jours qui suivent (week-end, jour férié, début de la série).
pub fn price_near(series: &BTreeMap<NaiveDate, f64>, d: NaiveDate) -> Option<f64> {
    if let Some((k, p)) = series.range(..=d).next_back()
        && (d - *k).num_days() <= 10
    {
        return Some(*p);
    }
    series
        .range(d..)
        .next()
        .filter(|(k, _)| (**k - d).num_days() <= 10)
        .map(|(_, p)| *p)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Bench {
    /// livret_a | inflation | msci_world
    pub code: String,
    pub label: String,
    /// Ce que vaudraient aujourd'hui les mêmes versements.
    pub value_cents: Cents,
    pub irr: Option<f64>,
}

/// Flat tax (prélèvement forfaitaire unique) sur les gains d'un compte-titres
/// en 2026 : 12,8 % d'impôt et 18,6 % de prélèvements sociaux (CSG relevée par
/// la LFSS 2026).
pub const FLAT_TAX_2026: f64 = 0.314;

/// Ce que vaudrait le placement s'il était vendu aujourd'hui, flat tax payée
/// sur les gains : la bonne mesure face au Livret A, net d'impôt.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AfterTax {
    pub rate: f64,
    pub value_cents: Cents,
    pub irr: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Comparison {
    pub since: NaiveDate,
    /// Versements nets (retraits déduits), valeur de départ comprise.
    pub invested_cents: Cents,
    pub value_cents: Cents,
    pub irr: Option<f64>,
    pub benchmarks: Vec<Bench>,
    /// Compte-titres seulement : valeur et rendement après flat tax.
    pub after_tax: Option<AfterTax>,
}

/// Compare des versements datés (positif = versé, négatif = retiré, en centimes)
/// et la valeur actuelle aux mêmes versements placés ailleurs. `gain_tax` :
/// taux d'imposition des gains à la sortie (flat tax d'un compte-titres), pour
/// ajouter la valeur après impôt.
pub fn compare(
    deposits: &[(NaiveDate, f64)],
    value_cents: f64,
    today: NaiveDate,
    assumed_inflation: f64,
    msci_world: Option<&BTreeMap<NaiveDate, f64>>,
    gain_tax: Option<f64>,
) -> Option<Comparison> {
    let since = deposits.iter().map(|d| d.0).min()?;
    if (today - since).num_days() < 365 {
        return None;
    }
    let flows = |end: f64| -> Vec<(NaiveDate, f64)> {
        deposits
            .iter()
            .map(|(d, v)| (*d, -v))
            .chain(std::iter::once((today, end)))
            .collect()
    };
    let lb = livret_breaks();
    let yb = year_breaks(since, today);
    let livret: f64 = deposits
        .iter()
        .map(|(d, v)| grow(*v, *d, today, &lb, livret_a_rate))
        .sum();
    let infl: f64 = deposits
        .iter()
        .map(|(d, v)| {
            grow(*v, *d, today, &yb, |x| {
                inflation_of(x.year(), assumed_inflation).0
            })
        })
        .sum();
    let mut benchmarks = vec![
        Bench {
            code: "livret_a".into(),
            label: "Livret A".into(),
            value_cents: livret.round() as Cents,
            irr: xirr(&flows(livret)),
        },
        Bench {
            code: "inflation".into(),
            label: "Inflation".into(),
            value_cents: infl.round() as Cents,
            irr: xirr(&flows(infl)),
        },
    ];
    if let Some(s) = msci_world
        && let Some(last) = price_near(s, today)
    {
        let mut total = 0.0;
        let mut ok = true;
        for (d, v) in deposits {
            match price_near(s, *d) {
                Some(p) if p > 0.0 => total += v / p * last,
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            benchmarks.push(Bench {
                code: "msci_world".into(),
                label: "MSCI World".into(),
                value_cents: total.round() as Cents,
                irr: xirr(&flows(total)),
            });
        }
    }
    let invested: f64 = deposits.iter().map(|d| d.1).sum();
    let after_tax = gain_tax.map(|rate| {
        let net = value_cents - (value_cents - invested).max(0.0) * rate;
        AfterTax {
            rate,
            value_cents: net.round() as Cents,
            irr: xirr(&flows(net)),
        }
    });
    Some(Comparison {
        since,
        invested_cents: invested.round() as Cents,
        value_cents: value_cents.round() as Cents,
        irr: xirr(&flows(value_cents)),
        benchmarks,
        after_tax,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn livret_a_rates_follow_official_changes() {
        assert_eq!(livret_a_rate(d("2023-03-15")), 0.03);
        assert_eq!(livret_a_rate(d("2026-01-31")), 0.017);
        assert_eq!(livret_a_rate(d("2026-02-01")), 0.015);
        assert_eq!(livret_a_rate(d("2026-12-05")), 0.017);
    }

    #[test]
    fn same_deposits_on_livret_a_and_msci_world() {
        // 10 000 € versés le 1er février 2023 : 3 % pendant deux ans.
        let deps = [(d("2023-02-01"), 1_000_000.0)];
        let msci: BTreeMap<NaiveDate, f64> = [(d("2023-01-31"), 80.0), (d("2025-01-31"), 100.0)]
            .into_iter()
            .collect();
        let c = compare(&deps, 1_100_000.0, d("2025-02-01"), 0.02, Some(&msci), None).unwrap();
        let livret = &c.benchmarks[0];
        assert!(
            (livret.value_cents - 1_060_900).abs() < 200,
            "{}",
            livret.value_cents
        );
        assert!((livret.irr.unwrap() - 0.03).abs() < 1e-3);
        let world = c
            .benchmarks
            .iter()
            .find(|b| b.code == "msci_world")
            .unwrap();
        assert_eq!(world.value_cents, 1_250_000);
        assert!((c.irr.unwrap() - 0.0488).abs() < 1e-3);
        // Inflation Insee 2023 et 2024.
        let infl = c.benchmarks.iter().find(|b| b.code == "inflation").unwrap();
        assert!(infl.value_cents > 1_000_000 && infl.value_cents < 1_080_000);
    }

    #[test]
    fn no_comparison_under_one_year_or_without_market_history() {
        let deps = [(d("2025-06-01"), 100_000.0)];
        assert!(compare(&deps, 110_000.0, d("2026-01-01"), 0.02, None, None).is_none());
        let deps = [(d("2020-06-01"), 100_000.0)];
        let c = compare(&deps, 110_000.0, d("2026-01-01"), 0.02, None, None).unwrap();
        assert!(c.benchmarks.iter().all(|b| b.code != "msci_world"));
    }

    #[test]
    fn compte_titres_apres_flat_tax() {
        // 10 000 € versés il y a deux ans, 12 000 € aujourd'hui : 2 000 € de gain,
        // 628 € de flat tax, 11 372 € nets.
        let deps = [(d("2023-02-01"), 1_000_000.0)];
        let c = compare(
            &deps,
            1_200_000.0,
            d("2025-02-01"),
            0.02,
            None,
            Some(FLAT_TAX_2026),
        )
        .unwrap();
        let t = c.after_tax.unwrap();
        assert_eq!(t.value_cents, 1_137_200);
        assert!(t.irr.unwrap() < c.irr.unwrap());
        // En perte : rien à payer.
        let c = compare(
            &deps,
            900_000.0,
            d("2025-02-01"),
            0.02,
            None,
            Some(FLAT_TAX_2026),
        )
        .unwrap();
        assert_eq!(c.after_tax.unwrap().value_cents, 900_000);
        // Sans taux : pas de ligne après impôt (PEA, assurance vie…).
        assert!(
            compare(&deps, 900_000.0, d("2025-02-01"), 0.02, None, None)
                .unwrap()
                .after_tax
                .is_none()
        );
    }
}
