//! Livret (savings account) rates at a given date: historical regulated rates, PEL
//! rate fixed at opening, or rate entered on the account record.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::profile::AccountMeta;
use crate::model::AccountKind;
use crate::projection::pel_rate;
use crate::securities::perf::livret_a_rate;

/// LEP rates with their effective date, since 1996. Source: Banque de France,
/// Webstat series MIR1.M.FR.B.L23FRLP.H.R.A.2250U6.EUR.O ("Taux du LEP"), read
/// on 12/12/2026. Until 2020 the LEP paid the Livret A rate plus 0.5 point, which
/// the series follows (service-public.fr F2367 shows 1.50 % from August 2013 and
/// 1.25 % from August 2014, one step early). Before March 1996: 5.5 %.
pub const LEP_RATES: &[((i32, u32), f64)] = &[
    ((1996, 3), 0.0475),
    ((1999, 8), 0.0400),
    ((2000, 7), 0.0425),
    ((2004, 8), 0.0325),
    ((2005, 8), 0.0300),
    ((2006, 2), 0.0325),
    ((2006, 8), 0.0375),
    ((2007, 8), 0.0400),
    ((2008, 2), 0.0425),
    ((2008, 8), 0.0450),
    ((2009, 2), 0.0300),
    ((2009, 5), 0.0225),
    ((2009, 8), 0.0175),
    ((2010, 8), 0.0225),
    ((2011, 2), 0.0250),
    ((2011, 8), 0.0275),
    ((2013, 2), 0.0225),
    ((2013, 8), 0.0175),
    ((2014, 8), 0.0150),
    ((2015, 8), 0.0125),
    ((2020, 2), 0.0100),
    ((2022, 2), 0.0220),
    ((2022, 8), 0.0460),
    ((2023, 2), 0.0610),
    ((2023, 8), 0.0600),
    ((2024, 2), 0.0500),
    ((2024, 8), 0.0400),
    ((2025, 2), 0.0350),
    ((2025, 8), 0.0270),
    ((2026, 2), 0.0250),
];

/// Default rate of a bank savings account whose rate is unknown.
pub const DEFAULT_OTHER_RATE: f64 = 0.01;

/// Where the displayed rate comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RateSource {
    /// Regulated rate set by the State.
    #[serde(rename = "reglemente")]
    Regulated,
    /// PEL rate, fixed at opening.
    #[serde(rename = "ouverture")]
    AtOpening,
    /// Entered on the account record.
    #[serde(rename = "saisi")]
    Entered,
    /// Assumed: to be checked against the statement.
    #[serde(rename = "suppose")]
    Assumed,
}

fn table(rates: &[((i32, u32), f64)], d: NaiveDate, before: f64) -> f64 {
    rates
        .iter()
        .rev()
        .find(|((y, m), _)| (d.year(), d.month()) >= (*y, *m))
        .map_or(before, |(_, r)| *r)
}

pub fn lep_rate(d: NaiveDate) -> f64 {
    // Completed by the official-rates feed (rates announced after this release).
    let rates = crate::rules::feed::extend_rates(LEP_RATES, crate::rules::feed::Regulated::Lep);
    table(&rates, d, 0.055)
}

/// CEL: two thirds of the Livret A rate, rounded to the quarter point.
pub fn cel_rate(d: NaiveDate) -> f64 {
    ((livret_a_rate(d) * 2.0 / 3.0) * 400.0).round() / 400.0
}

/// Rate of a livret at a date, and its source.
pub fn livret_rate(
    kind: AccountKind,
    d: NaiveDate,
    meta: Option<&AccountMeta>,
) -> (f64, RateSource) {
    let custom = meta.and_then(|m| m.interest_rate);
    match kind {
        AccountKind::LivretA | AccountKind::Ldds => (livret_a_rate(d), RateSource::Regulated),
        AccountKind::Lep => (lep_rate(d), RateSource::Regulated),
        AccountKind::Cel => (cel_rate(d), RateSource::Regulated),
        // The Livret jeune earns at least the Livret A rate; the bank may do better.
        AccountKind::LivretJeune => match custom {
            Some(r) => (r.max(livret_a_rate(d)), RateSource::Entered),
            None => (livret_a_rate(d), RateSource::Regulated),
        },
        AccountKind::Pel => {
            if let Some(r) = custom {
                return (r, RateSource::Entered);
            }
            match meta.and_then(|m| m.opened_on) {
                // A PEL opened since March 2011 becomes an ordinary savings account at
                // 15 years, paid at the bank's rate (assumed here).
                Some(o) if pel_expired(o, d) => (DEFAULT_OTHER_RATE, RateSource::Assumed),
                Some(o) => (pel_rate(o), RateSource::AtOpening),
                None => (0.02, RateSource::Assumed),
            }
        }
        _ => match custom {
            Some(r) => (r, RateSource::Entered),
            None => (DEFAULT_OTHER_RATE, RateSource::Assumed),
        },
    }
}

/// PEL opened since March 2011 and more than 15 years old: ordinary savings account.
pub fn pel_expired(opened_on: NaiveDate, d: NaiveDate) -> bool {
    opened_on >= NaiveDate::from_ymd_opt(2011, 3, 1).expect("date")
        && d >= opened_on + chrono::Months::new(180)
}

/// Levies on interest at date `d`: 0 for exempt livrets.
pub fn tax_rate(kind: AccountKind, opened_on: Option<NaiveDate>, d: NaiveDate) -> f64 {
    match kind {
        AccountKind::LivretA | AccountKind::Ldds | AccountKind::Lep | AccountKind::LivretJeune => {
            0.0
        }
        // PEL over 15 years old turned ordinary savings account: interest is taxed.
        AccountKind::Pel if opened_on.is_some_and(|o| pel_expired(o, d)) => super::PFU_LIVRET,
        AccountKind::Pel | AccountKind::Cel => {
            // Before 2018: exempt from income tax (first 12 years of the PEL), social levies only.
            if opened_on.is_some_and(|o| o < NaiveDate::from_ymd_opt(2018, 1, 1).expect("date")) {
                0.172
            } else {
                super::PFU_PEL
            }
        }
        _ => super::PFU_LIVRET,
    }
}
