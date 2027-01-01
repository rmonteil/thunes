//! Mandatory pension parameters in force on 1 January 2027.
//!
//! Sources: loi de financement de la Sécurité sociale pour 2026 (social
//! security financing act, loi n° 2025-1403 of 30 December 2025, art. 105:
//! suspension of the increase of the legal age and the required insurance
//! period from 1 September 2026 to 1 January 2028), Agirc-Arrco (point service
//! value at 1 November 2026, 2026 purchase value), Urssaf (plafond annuel de la
//! Sécurité sociale, annual social security ceiling).

use chrono::{Datelike, NaiveDate};

use crate::model::Cents;

/// Age of the automatic full rate, whatever the contribution period: 67.
pub const FULL_RATE_AGE_MONTHS: u32 = 67 * 12;

/// Legal age (in months) and number of quarters required for the full rate, by
/// birth date, after the suspension of the 2023 reform by the LFSS 2026.
pub fn generation(birth: NaiveDate) -> (u32, u32) {
    let y = birth.year();
    let m = birth.month();
    let age = |years: u32, months: u32| years * 12 + months;
    match y {
        ..=1954 => (age(62, 0), 165),
        1955..=1957 => (age(62, 0), 166),
        1958..=1960 => (age(62, 0), 167),
        1961 if m < 9 => (age(62, 0), 168),
        1961 => (age(62, 3), 169),
        1962 => (age(62, 6), 169),
        1963 | 1964 => (age(62, 9), 170),
        1965 if m <= 3 => (age(62, 9), 170),
        1965 => (age(63, 0), 171),
        1966 => (age(63, 3), 172),
        1967 => (age(63, 6), 172),
        1968 => (age(63, 9), 172),
        _ => (age(64, 0), 172),
    }
}

/// Plafond annuel de la Sécurité sociale (PASS, annual social security ceiling), in cents.
/// Single source: [`crate::rules::pass`].
pub fn pass(year: i32) -> Cents {
    crate::rules::pass(year)
}

/// Before 2014, a quarter required 200 hours at the Smic (décret n° 2014-349 of
/// 19 March 2014 for the switch to 150 hours): about 5% of the PASS, an order of
/// magnitude in the absence of a statement.
pub const QUARTER_SHARE_OF_PASS_BEFORE_2014: f64 = 0.05;

/// Gross income of the year (in euros of the time, cents) that credits a
/// quarter; at most four quarters per year.
pub fn quarter_income(year: i32) -> f64 {
    crate::rules::quarter_income(year).map_or_else(
        || QUARTER_SHARE_OF_PASS_BEFORE_2014 * pass(year) as f64,
        |c| c as f64,
    )
}

/// Full rate of the régime général and aligned schemes (self-employed).
pub const BASE_FULL_RATE: f64 = 0.50;
/// Décote (penalty) per missing quarter (régime général), at most 20 quarters.
pub const BASE_DECOTE_PER_QUARTER: f64 = 0.00625;
/// Surcote (bonus) per quarter worked beyond the legal age and the full rate.
pub const SURCOTE_PER_QUARTER: f64 = 0.0125;
/// Best years used for the average annual salary.
pub const BEST_YEARS: usize = 25;
/// 24 years with an insurance-period increase for one child, 23 for two children
/// or more (service-public F21552).
pub fn best_years(child_quarters: u32, children: u32) -> usize {
    match (child_quarters, children) {
        (0, _) => BEST_YEARS,
        // Up to 8 quarters per child.
        (q, n) if n >= 2 || q > 8 => BEST_YEARS - 2,
        _ => BEST_YEARS - 1,
    }
}
/// Parental surcote: quarters worked during the year before the legal age once
/// the required duration is reached, for a parent with at least one child
/// quarter born on or after 1 April 1965: 1.25 % each, four at most
/// (lassuranceretraite.fr, "Parentalité : mes droits", read on 01/01/2027).
/// service-public F14043 and F16336 word it as a legal age lowered by one year,
/// which the Assurance retraite does not say: the legal age is left unchanged.
pub const PARENTAL_SURCOTE_MAX_QUARTERS: u32 = 4;
pub fn parental_surcote_from() -> NaiveDate {
    NaiveDate::from_ymd_opt(1965, 4, 1).expect("valid date")
}

/// Minimum contributif in 2027, per month (service-public F21552): basic amount,
/// amount increased for contributed quarters, and cap on all pensions.
pub const MINIMUM_BASIC: f64 = 787_14.0;
pub const MINIMUM_INCREASED: f64 = 940_81.0;
pub const MINIMUM_ALL_PENSIONS_CAP: f64 = 1_468_00.0;
/// Contributed quarters that open the increase.
pub const MINIMUM_CONTRIBUTED_QUARTERS: u32 = 120;

/// Monthly minimum of a full-rate basic pension, in cents.
pub fn minimum_contributif(quarters: u32, contributed: u32, required: u32) -> f64 {
    let required_f = required as f64;
    if quarters < required {
        // Full rate at 67 (or for incapacity) without the whole duration.
        return MINIMUM_BASIC * quarters as f64 / required_f;
    }
    let increase = MINIMUM_INCREASED - MINIMUM_BASIC;
    if contributed < MINIMUM_CONTRIBUTED_QUARTERS {
        MINIMUM_BASIC
    } else {
        MINIMUM_BASIC + increase * contributed.min(required) as f64 / required_f
    }
}

/// Civil service minimum garanti for 40 years of service, per month
/// (service-public F13300).
pub const CIVIL_MINIMUM: f64 = 1_390_94.0;

/// Monthly minimum garanti of a full-rate civil service pension, in cents.
pub fn civil_minimum(service_quarters: u32, required: u32) -> f64 {
    let years = (service_quarters / 4) as f64;
    let share = if years < 15.0 {
        service_quarters as f64 / required as f64
    } else if years >= 40.0 {
        1.0
    } else {
        0.575 + 0.025 * (years.min(30.0) - 15.0) + 0.005 * (years - 30.0).max(0.0)
    };
    CIVIL_MINIMUM * share
}

/// Increase for having had or raised at least 3 children.
pub const CHILDREN_BONUS: f64 = 0.10;

/// Civil service: 75% of the traitement indiciaire of the last 6 months at the
/// full rate; 5% more for each child beyond the third (pension capped at the
/// traitement); décote of 1.25% per missing quarter (20 at most).
pub const CIVIL_FULL_RATE: f64 = 0.75;
pub const CIVIL_DECOTE_PER_QUARTER: f64 = 0.0125;
pub const CIVIL_EXTRA_CHILD_BONUS: f64 = 0.05;

/// Agirc-Arrco: point service value at 1 November 2026, 2026 purchase value
/// ("salaire de référence"), point acquisition rates.
pub const AGIRC_ARRCO_POINT_VALUE: f64 = 1.4587;
pub const AGIRC_ARRCO_POINT_PRICE: f64 = 20.1877;
pub const AGIRC_ARRCO_RATE_T1: f64 = 0.062;
pub const AGIRC_ARRCO_RATE_T2: f64 = 0.17;
/// Bracket 2: from 1 to 8 PASS.
pub const AGIRC_ARRCO_T2_CEILING_PASS: f64 = 8.0;

/// Net paid ≈ 78% of gross for a private-sector employee (employee contributions).
pub const NET_TO_GROSS: f64 = 0.78;

/// Effective date of the values above.
pub const RULES_AS_OF: &str = "1er janvier 2027";

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 15).unwrap()
    }

    #[test]
    fn generations_after_suspension() {
        assert_eq!(generation(d(1960, 5)), (744, 167));
        assert_eq!(generation(d(1964, 6)), (62 * 12 + 9, 170));
        assert_eq!(generation(d(1965, 2)), (62 * 12 + 9, 170));
        assert_eq!(generation(d(1965, 7)), (63 * 12, 171));
        assert_eq!(generation(d(1966, 7)), (63 * 12 + 3, 172));
        assert_eq!(generation(d(1968, 7)), (63 * 12 + 9, 172));
        assert_eq!(generation(d(1985, 3)), (64 * 12, 172));
    }

    #[test]
    fn pass_table_and_extrapolation() {
        assert_eq!(pass(2026), 48_060_00);
        assert!(pass(1995) < pass(2002));
        assert!(pass(2030) > pass(2026));
    }
}
