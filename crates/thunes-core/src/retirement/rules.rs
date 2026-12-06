//! Paramètres des retraites obligatoires en vigueur fin 2026.
//!
//! Sources : loi de financement de la Sécurité sociale pour 2026 (loi
//! n° 2025-1403 du 30 décembre 2025, art. 105 : suspension du relèvement de
//! l'âge légal et de la durée d'assurance du 1er septembre 2026 au 1er janvier
//! 2028), Agirc-Arrco (valeur de service du point au 1er novembre 2026,
//! valeur d'achat 2026), Urssaf (plafond annuel de la Sécurité sociale).

use chrono::{Datelike, NaiveDate};

use crate::model::Cents;

/// Âge du taux plein automatique, quelle que soit la durée cotisée : 67 ans.
pub const FULL_RATE_AGE_MONTHS: u32 = 67 * 12;

/// Âge légal (en mois) et nombre de trimestres exigés pour le taux plein, par
/// date de naissance, après la suspension de la réforme de 2023 par la LFSS 2026.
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

/// Plafond annuel de la Sécurité sociale (PASS), en centimes.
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
        // Avant 2002 : environ +2,5 % par an.
        (first_v as f64 / 1.025f64.powi(first - year)).round() as Cents
    } else {
        (last_v as f64 * 1.02f64.powi(year - last)).round() as Cents
    }
}

/// Revenu qui valide un trimestre : 150 heures au Smic (1 803 € en 2026), soit
/// environ 3,75 % du PASS de l'année. Quatre trimestres au plus par an.
pub const QUARTER_SHARE_OF_PASS: f64 = 0.0375;

/// Avant 2014, un trimestre demandait 200 heures au Smic (décret n° 2014-349 du
/// 19 mars 2014 pour le passage à 150 heures) : environ 5 % du PASS, ordre de
/// grandeur faute de relevé.
pub const QUARTER_SHARE_OF_PASS_BEFORE_2014: f64 = 0.05;

/// Part du PASS qui valide un trimestre l'année `year`.
pub fn quarter_share_of_pass(year: i32) -> f64 {
    if year < 2014 {
        QUARTER_SHARE_OF_PASS_BEFORE_2014
    } else {
        QUARTER_SHARE_OF_PASS
    }
}

/// Taux plein du régime général et des régimes alignés (indépendants).
pub const BASE_FULL_RATE: f64 = 0.50;
/// Décote par trimestre manquant (régime général), au plus 20 trimestres.
pub const BASE_DECOTE_PER_QUARTER: f64 = 0.00625;
/// Surcote par trimestre travaillé au-delà de l'âge légal et du taux plein.
pub const SURCOTE_PER_QUARTER: f64 = 0.0125;
/// Meilleures années retenues pour le salaire annuel moyen.
pub const BEST_YEARS: usize = 25;
/// Majoration pour avoir eu ou élevé au moins 3 enfants.
pub const CHILDREN_BONUS: f64 = 0.10;

/// Fonction publique : 75 % du traitement indiciaire des 6 derniers mois au
/// taux plein ; décote de 1,25 % par trimestre manquant (20 au plus).
pub const CIVIL_FULL_RATE: f64 = 0.75;
pub const CIVIL_DECOTE_PER_QUARTER: f64 = 0.0125;

/// Agirc-Arrco : valeur de service du point au 1er novembre 2026, valeur
/// d'achat (« salaire de référence ») 2026, taux d'acquisition des points.
pub const AGIRC_ARRCO_POINT_VALUE: f64 = 1.4587;
pub const AGIRC_ARRCO_POINT_PRICE: f64 = 20.1877;
pub const AGIRC_ARRCO_RATE_T1: f64 = 0.062;
pub const AGIRC_ARRCO_RATE_T2: f64 = 0.17;
/// Tranche 2 : de 1 à 8 PASS.
pub const AGIRC_ARRCO_T2_CEILING_PASS: f64 = 8.0;

/// Prélèvements sociaux sur les pensions au taux normal : CSG 8,3 %, CRDS
/// 0,5 %, Casa 0,3 % ; plus 1 % d'assurance maladie sur les complémentaires.
/// (Taux réduits ou exonération selon le revenu fiscal de référence.)
pub const BASE_SOCIAL_RATE: f64 = 0.091;
pub const COMPLEMENTARY_SOCIAL_RATE: f64 = 0.101;

/// Net versé ≈ 78 % du brut pour un salarié du privé (cotisations salariales).
pub const NET_TO_GROSS: f64 = 0.78;

/// Date d'application des valeurs ci-dessus.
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
