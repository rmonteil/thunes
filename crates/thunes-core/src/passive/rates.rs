//! Livret (savings account) rates at a given date: historical regulated rates, PEL
//! rate fixed at opening, or rate entered on the account record.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::profile::AccountMeta;
use crate::model::AccountKind;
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

/// PEL rates by opening month, excluding the State premium (the bank does not pay
/// it each year). Source: service-public.gouv.fr F16140, read on 01/01/2027. The
/// page gives nothing before July 1999: the rate must then be entered.
pub const PEL_RATES: &[((i32, u32), f64)] = &[
    ((1999, 7), 0.0261),
    ((2000, 6), 0.0327),
    ((2003, 8), 0.0250),
    ((2015, 2), 0.0200),
    ((2016, 2), 0.0150),
    ((2016, 8), 0.0100),
    ((2023, 1), 0.0200),
    ((2024, 1), 0.0225),
    ((2025, 1), 0.0175),
    ((2026, 1), 0.0200),
    ((2027, 1), 0.0250),
];

/// PEL opened before July 1999: no official rate at hand, the oldest known one is
/// shown as assumed until the user enters theirs.
const PEL_RATE_BEFORE_1999: f64 = 0.0261;

fn pel_rates() -> std::borrow::Cow<'static, [((i32, u32), f64)]> {
    crate::rules::feed::extend_rates(PEL_RATES, crate::rules::feed::Regulated::Pel)
}

/// Gross rate of a PEL, fixed at opening for its whole life (`None` before July 1999).
pub fn pel_rate(opened_on: NaiveDate) -> Option<f64> {
    let month = (opened_on.year(), opened_on.month());
    (month >= PEL_RATES[0].0).then(|| table(&pel_rates(), opened_on, PEL_RATE_BEFORE_1999))
}

/// Rate of the PELs opened at the latest known date.
pub fn latest_pel_rate() -> f64 {
    pel_rates().last().map_or(0.0, |(_, r)| *r)
}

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
                Some(o) => match pel_rate(o) {
                    Some(r) => (r, RateSource::AtOpening),
                    None => (PEL_RATE_BEFORE_1999, RateSource::Assumed),
                },
                None => (latest_pel_rate(), RateSource::Assumed),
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
            let before_2018 = |o: &NaiveDate| o.year() < 2018;
            match opened_on.filter(before_2018) {
                // The income-tax exemption of a PEL stops with its 12th year: from
                // the 13th, 12.8 % is added to the social levies (F16140).
                Some(o) if kind == AccountKind::Pel && d >= o + chrono::Months::new(144) => {
                    super::PFU_PEL
                }
                Some(_) => super::SOCIAL_LEVIES_172,
                None => super::PFU_PEL,
            }
        }
        _ => super::PFU_LIVRET,
    }
}
