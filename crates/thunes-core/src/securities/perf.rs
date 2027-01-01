//! Compared annualized return: "what if the same deposits, on the same dates,
//! had been put in a Livret A (regulated savings account), simply protected from inflation, or
//! invested in an MSCI World fund?"

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::xirr;
use crate::model::Cents;
use crate::salary::inflation_of;

/// Livret A (and LDDS) rates since 1996, with their effective dates. Source:
/// Banque de France, Webstat series MIR1.M.FR.B.L23FRLA.D.R.A.2230U6.EUR.O
/// ("Taux du Livret A"), read on 12/12/2026. Before March 1996: 4.5 %.
pub const LIVRET_A_RATES: &[((i32, u32), f64)] = &[
    ((1996, 3), 0.0350),
    ((1998, 6), 0.0300),
    ((1999, 8), 0.0225),
    ((2000, 7), 0.0300),
    ((2003, 8), 0.0225),
    ((2005, 8), 0.0200),
    ((2006, 2), 0.0225),
    ((2006, 8), 0.0275),
    ((2007, 8), 0.0300),
    ((2008, 2), 0.0350),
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

/// Livret A rate in force on a date (4.5 % before March 1996).
pub fn livret_a_rate(d: NaiveDate) -> f64 {
    // Completed by the official-rates feed (rates announced after this release).
    crate::rules::feed::extend_rates(LIVRET_A_RATES, crate::rules::feed::Regulated::LivretA)
        .iter()
        .rev()
        .find(|((y, m), _)| ym(*y, *m) <= d)
        .map_or(0.045, |(_, r)| *r)
}

/// Livret A rate in force on a date, and the day it took effect.
pub fn livret_a_in_force(d: NaiveDate) -> (NaiveDate, f64) {
    let since = livret_breaks().into_iter().rfind(|b| *b <= d).unwrap_or(d);
    (since, livret_a_rate(d))
}

/// Grows an amount between two dates with a rate that changes in steps.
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
        v *= (1.0 + rate(cur)).powf(days / 365.25);
        cur = b;
    }
    v
}

fn livret_breaks() -> Vec<NaiveDate> {
    crate::rules::feed::extend_rates(LIVRET_A_RATES, crate::rules::feed::Regulated::LivretA)
        .iter()
        .map(|((y, m), _)| ym(*y, *m))
        .collect()
}

fn year_breaks(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    (from.year() + 1..=to.year()).map(|y| ym(y, 1)).collect()
}

/// Price of a series on a date: the last one known before, otherwise the first
/// within the following 10 days (weekend, public holiday, start of the series).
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
    /// What the same deposits would be worth today.
    pub value_cents: Cents,
    pub irr: Option<f64>,
}

/// Flat tax (prélèvement forfaitaire unique) on securities-account gains
/// in 2026: 12.8 % income tax and 18.6 % social contributions (CSG raised by
/// the LFSS 2026).
pub const FLAT_TAX_2026: f64 = 0.314;

/// What the investment would be worth if sold today, with flat tax paid
/// on the gains: the right measure against the Livret A, which is tax-free.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AfterTax {
    pub rate: f64,
    pub value_cents: Cents,
    pub irr: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Comparison {
    pub since: NaiveDate,
    /// Net deposits (withdrawals deducted), starting value included.
    pub invested_cents: Cents,
    pub value_cents: Cents,
    pub irr: Option<f64>,
    pub benchmarks: Vec<Bench>,
    /// Securities account only: value and return after flat tax.
    pub after_tax: Option<AfterTax>,
    /// The same comparison over time, one point per month (empty when not computed).
    pub curve: Vec<CurvePoint>,
    /// MSCI World prices known but starting after the first deposit: the
    /// date they start from (no MSCI World line then).
    pub msci_from: Option<NaiveDate>,
}

/// One date of the comparison over time: what was paid in, what it was worth,
/// and what the same deposits would have been worth elsewhere.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CurvePoint {
    pub date: NaiveDate,
    pub invested_cents: Cents,
    /// Actual value; absent when unknown at that date.
    pub value_cents: Option<Cents>,
    pub livret_a_cents: Cents,
    pub inflation_cents: Cents,
    /// Absent when the MSCI World prices don't cover the date or a deposit.
    pub msci_world_cents: Option<Cents>,
}

/// Comparison over time: on the 1st of each month from the first deposit to
/// `today` (and on `today`), the deposits made so far grown at the Livret A
/// rate, with inflation and in the MSCI World, next to the actual value
/// given by `value_at`.
pub fn curve(
    deposits: &[(NaiveDate, f64)],
    today: NaiveDate,
    assumed_inflation: f64,
    msci_world: Option<&BTreeMap<NaiveDate, f64>>,
    value_at: impl Fn(NaiveDate) -> Option<f64>,
) -> Vec<CurvePoint> {
    let Some(since) = deposits.iter().map(|d| d.0).min() else {
        return vec![];
    };
    let mut dates = vec![since];
    let mut m = ym(since.year(), since.month());
    loop {
        m = m
            .checked_add_months(chrono::Months::new(1))
            .expect("next month");
        if m >= today {
            break;
        }
        dates.push(m);
    }
    if today > since {
        dates.push(today);
    }
    let lb = livret_breaks();
    let yb = year_breaks(since, today);
    dates
        .into_iter()
        .map(|at| {
            let paid: Vec<&(NaiveDate, f64)> = deposits.iter().filter(|(d, _)| *d <= at).collect();
            let livret: f64 = paid
                .iter()
                .map(|(d, v)| grow(*v, *d, at, &lb, livret_a_rate))
                .sum();
            let infl: f64 = paid
                .iter()
                .map(|(d, v)| {
                    grow(*v, *d, at, &yb, |x| {
                        inflation_of(x.year(), assumed_inflation).0
                    })
                })
                .sum();
            let msci = msci_world.and_then(|s| {
                let last = price_near(s, at)?;
                paid.iter().try_fold(0.0, |t, (d, v)| {
                    let p = price_near(s, *d).filter(|p| *p > 0.0)?;
                    Some(t + v / p * last)
                })
            });
            CurvePoint {
                date: at,
                invested_cents: paid.iter().map(|d| d.1).sum::<f64>().round() as Cents,
                value_cents: value_at(at).map(|v| v.round() as Cents),
                livret_a_cents: livret.round() as Cents,
                inflation_cents: infl.round() as Cents,
                msci_world_cents: msci.map(|v| v.round() as Cents),
            }
        })
        .collect()
}

/// Years of the period whose inflation is not published yet (the assumption is
/// used instead). The year that has only just begun is left out on its first day.
fn estimated_years(since: NaiveDate, today: NaiveDate, assumed_inflation: f64) -> Vec<i32> {
    (since.year()..=today.year())
        .filter(|y| NaiveDate::from_ymd_opt(*y, 1, 1).is_some_and(|d| d < today))
        .filter(|y| inflation_of(*y, assumed_inflation).1)
        .collect()
}

/// Compares dated deposits (positive = paid in, negative = withdrawn, in cents)
/// and the current value with the same deposits invested elsewhere. `gain_tax`:
/// tax rate on gains at exit (securities-account flat tax), to
/// add the after-tax value.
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
            // Insee publishes a year's average in mid-January of the next one:
            // until then the assumption stands in, and the line says so.
            label: match estimated_years(since, today, assumed_inflation).as_slice() {
                [] => "Inflation".into(),
                [y] => format!("Inflation (dont {y} estimée)"),
                years => format!(
                    "Inflation (dont {} estimées)",
                    years
                        .iter()
                        .map(i32::to_string)
                        .collect::<Vec<_>>()
                        .join(" et ")
                ),
            },
            value_cents: infl.round() as Cents,
            irr: xirr(&flows(infl)),
        },
    ];
    let mut msci_from = None;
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
        if !ok {
            msci_from = s.keys().next().copied();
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
        curve: vec![],
        msci_from,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn curve_grows_deposits_month_by_month() {
        let deps = [(d("2023-02-01"), 1_000_000.0), (d("2024-02-01"), 500_000.0)];
        let msci: BTreeMap<NaiveDate, f64> = [
            (d("2023-01-31"), 80.0),
            (d("2024-01-31"), 90.0),
            (d("2025-01-31"), 100.0),
        ]
        .into_iter()
        .collect();
        let c = curve(&deps, d("2025-02-01"), 0.02, Some(&msci), |at| {
            (at >= d("2024-01-01")).then_some(42.0)
        });
        assert_eq!(c.first().unwrap().date, d("2023-02-01"));
        assert_eq!(c.last().unwrap().date, d("2025-02-01"));
        // 1st of each month in between, plus today.
        assert_eq!(c.len(), 25);
        let first = &c[0];
        assert_eq!(
            (first.invested_cents, first.livret_a_cents),
            (1_000_000, 1_000_000)
        );
        assert_eq!(first.value_cents, None);
        let last = c.last().unwrap();
        assert_eq!(last.invested_cents, 1_500_000);
        assert_eq!(last.value_cents, Some(42));
        // Same end value as the one-shot comparison.
        let one = compare(&deps, 1_600_000.0, d("2025-02-01"), 0.02, Some(&msci), None).unwrap();
        assert_eq!(last.livret_a_cents, one.benchmarks[0].value_cents);
        assert_eq!(last.inflation_cents, one.benchmarks[1].value_cents);
        assert_eq!(last.msci_world_cents, Some(one.benchmarks[2].value_cents));
        // A month with no MSCI World price within 10 days has no MSCI value.
        assert_eq!(c[6].msci_world_cents, None);
    }

    #[test]
    fn livret_a_rates_follow_official_changes() {
        assert_eq!(livret_a_rate(d("2023-03-15")), 0.03);
        assert_eq!(livret_a_rate(d("2026-01-31")), 0.017);
        assert_eq!(livret_a_rate(d("2026-02-01")), 0.015);
        assert_eq!(livret_a_rate(d("2026-12-05")), 0.017);
        // Older rates (Banque de France series).
        assert_eq!(livret_a_rate(d("2004-06-01")), 0.0225);
        assert_eq!(livret_a_rate(d("2008-03-01")), 0.035);
        assert_eq!(livret_a_rate(d("1995-01-01")), 0.045);
    }

    #[test]
    fn same_deposits_on_livret_a_and_msci_world() {
        // €10,000 paid in on 1 February 2023: 3 % for two years.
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
        // Insee inflation for 2023 and 2024.
        let infl = c.benchmarks.iter().find(|b| b.code == "inflation").unwrap();
        assert!(infl.value_cents > 1_000_000 && infl.value_cents < 1_080_000);
        assert_eq!(infl.label, "Inflation");
    }

    #[test]
    fn inflation_not_published_yet_is_said_to_be_estimated() {
        // Insee publishes the 2026 average in mid-January 2027: on 1 January the
        // assumption (2 %) stands in for 2026. 2027 has not begun.
        let deps = [(d("2025-01-01"), 1_000_000.0)];
        let c = compare(&deps, 1_100_000.0, d("2027-01-01"), 0.02, None, None).unwrap();
        let infl = c.benchmarks.iter().find(|b| b.code == "inflation").unwrap();
        assert_eq!(infl.label, "Inflation (dont 2026 estimée)");
        // 10 000 × 1.009 (Insee, 2025) × 1.02 (assumed, 2026) = 10 291.80.
        assert!(
            (infl.value_cents - 1_029_180).abs() < 100,
            "{}",
            infl.value_cents
        );
        let c = compare(&deps, 1_100_000.0, d("2027-07-01"), 0.02, None, None).unwrap();
        let infl = c.benchmarks.iter().find(|b| b.code == "inflation").unwrap();
        assert_eq!(infl.label, "Inflation (dont 2026 et 2027 estimées)");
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
    fn securities_account_after_flat_tax() {
        // €10,000 paid in two years ago, €12,000 today: €2,000 gain,
        // €628 flat tax, €11,372 net.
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
        // At a loss: nothing to pay.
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
        // Without a rate: no after-tax line (PEA, assurance vie…).
        assert!(
            compare(&deps, 900_000.0, d("2025-02-01"), 0.02, None, None)
                .unwrap()
                .after_tax
                .is_none()
        );
    }
}
