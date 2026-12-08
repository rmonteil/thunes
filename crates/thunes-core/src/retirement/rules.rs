//! Mandatory pension parameters in force at the end of 2026.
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
pub fn pass(year: i32) -> Cents {
    const TABLE: [(i32, Cents); 25] = [
        (2002, 28_224_00),
        (2003, 29_184_00),
        (2004, 29_712_00),
        (2005, 30_192_00),
        (2006, 31_068_00),
        (2007, 32_184_00),
        (2008, 33_276_00),
        (2009, 34_308_00),
        (2010, 34_620_00),
        (2011, 35_352_00),
        (2012, 36_372_00),
        (2013, 37_032_00),
        (2014, 37_548_00),
        (2015, 38_040_00),
        (2016, 38_616_00),
        (2017, 39_228_00),
        (2018, 39_732_00),
        (2019, 40_524_00),
        (2020, 41_136_00),
        (2021, 41_136_00),
        (2022, 41_136_00),
        (2023, 43_992_00),
        (2024, 46_368_00),
        (2025, 47_100_00),
        (2026, 48_060_00),
    ];
    if let Some((_, v)) = TABLE.iter().find(|(y, _)| *y == year) {
        return *v;
    }
    let (first, first_v) = TABLE[0];
    let (last, last_v) = TABLE[TABLE.len() - 1];
    if year < first {
        // Before 2002: about +2.5% per year.
        (first_v as f64 / 1.025f64.powi(first - year)).round() as Cents
    } else {
        (last_v as f64 * 1.02f64.powi(year - last)).round() as Cents
    }
}

/// Income that credits a quarter: 150 hours at the Smic (€1,803 in 2026), i.e.
/// about 3.75% of the year's PASS. At most four quarters per year.
pub const QUARTER_SHARE_OF_PASS: f64 = 0.0375;

/// Before 2014, a quarter required 200 hours at the Smic (décret n° 2014-349 of
/// 19 March 2014 for the switch to 150 hours): about 5% of the PASS, an order of
/// magnitude in the absence of a statement.
pub const QUARTER_SHARE_OF_PASS_BEFORE_2014: f64 = 0.05;

/// Share of the PASS that credits a quarter in year `year`.
pub fn quarter_share_of_pass(year: i32) -> f64 {
    if year < 2014 {
        QUARTER_SHARE_OF_PASS_BEFORE_2014
    } else {
        QUARTER_SHARE_OF_PASS
    }
}

/// Full rate of the régime général and aligned schemes (self-employed).
pub const BASE_FULL_RATE: f64 = 0.50;
/// Décote (penalty) per missing quarter (régime général), at most 20 quarters.
pub const BASE_DECOTE_PER_QUARTER: f64 = 0.00625;
/// Surcote (bonus) per quarter worked beyond the legal age and the full rate.
pub const SURCOTE_PER_QUARTER: f64 = 0.0125;
/// Best years used for the average annual salary.
pub const BEST_YEARS: usize = 25;
/// Increase for having had or raised at least 3 children.
pub const CHILDREN_BONUS: f64 = 0.10;

/// Civil service: 75% of the traitement indiciaire of the last 6 months at the
/// full rate; décote of 1.25% per missing quarter (20 at most).
pub const CIVIL_FULL_RATE: f64 = 0.75;
pub const CIVIL_DECOTE_PER_QUARTER: f64 = 0.0125;

/// Agirc-Arrco: point service value at 1 November 2026, 2026 purchase value
/// ("salaire de référence"), point acquisition rates.
pub const AGIRC_ARRCO_POINT_VALUE: f64 = 1.4587;
pub const AGIRC_ARRCO_POINT_PRICE: f64 = 20.1877;
pub const AGIRC_ARRCO_RATE_T1: f64 = 0.062;
pub const AGIRC_ARRCO_RATE_T2: f64 = 0.17;
/// Bracket 2: from 1 to 8 PASS.
pub const AGIRC_ARRCO_T2_CEILING_PASS: f64 = 8.0;

/// Social contributions on pensions at the standard rate: CSG 8.3%, CRDS
/// 0.5%, Casa 0.3%; plus 1% health insurance on supplementary pensions.
/// (Reduced rates or exemption depending on the revenu fiscal de référence.)
pub const BASE_SOCIAL_RATE: f64 = 0.091;
pub const COMPLEMENTARY_SOCIAL_RATE: f64 = 0.101;

/// Net paid ≈ 78% of gross for a private-sector employee (employee contributions).
pub const NET_TO_GROSS: f64 = 0.78;

/// Effective date of the values above.
pub const RULES_AS_OF: &str = "1er novembre 2026";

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
