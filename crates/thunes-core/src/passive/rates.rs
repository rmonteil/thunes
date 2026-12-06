//! Taux des livrets à une date donnée : taux réglementés historiques, taux du
//! PEL fixé à l'ouverture, ou taux saisi sur la fiche du compte.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::profile::AccountMeta;
use crate::model::AccountKind;
use crate::projection::pel_rate;
use crate::securities::perf::livret_a_rate;

/// Taux du LEP avec leur date d'effet. Depuis août 2010 : tableau des anciens
/// taux de service-public.fr (F2367), vérifié le 06/12/2026 ; avant, ordre de
/// grandeur suffisant pour des intérêts anciens.
pub const LEP_RATES: &[((i32, u32), f64)] = &[
    ((2008, 8), 0.0550),
    ((2009, 2), 0.0400),
    ((2009, 5), 0.0250),
    ((2009, 8), 0.0175),
    ((2010, 8), 0.0225),
    ((2011, 2), 0.0250),
    ((2011, 8), 0.0275),
    ((2013, 2), 0.0225),
    ((2013, 8), 0.0150),
    ((2014, 8), 0.0125),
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

/// Taux par défaut d'un livret bancaire dont on ne connaît pas le taux.
pub const DEFAULT_OTHER_RATE: f64 = 0.01;

/// D'où vient le taux affiché.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RateSource {
    /// Taux réglementé fixé par l'État.
    Reglemente,
    /// Taux du PEL, fixé à l'ouverture.
    Ouverture,
    /// Saisi sur la fiche du compte.
    Saisi,
    /// Supposé : à vérifier sur le relevé.
    Suppose,
}

fn table(rates: &[((i32, u32), f64)], d: NaiveDate, before: f64) -> f64 {
    rates
        .iter()
        .rev()
        .find(|((y, m), _)| (d.year(), d.month()) >= (*y, *m))
        .map_or(before, |(_, r)| *r)
}

pub fn lep_rate(d: NaiveDate) -> f64 {
    table(LEP_RATES, d, 0.0475)
}

/// CEL : deux tiers du Livret A, arrondis au quart de point.
pub fn cel_rate(d: NaiveDate) -> f64 {
    ((livret_a_rate(d) * 2.0 / 3.0) * 400.0).round() / 400.0
}

/// Taux d'un livret à une date, et sa source.
pub fn livret_rate(
    kind: AccountKind,
    d: NaiveDate,
    meta: Option<&AccountMeta>,
) -> (f64, RateSource) {
    let custom = meta.and_then(|m| m.interest_rate);
    match kind {
        AccountKind::LivretA | AccountKind::Ldds => (livret_a_rate(d), RateSource::Reglemente),
        AccountKind::Lep => (lep_rate(d), RateSource::Reglemente),
        AccountKind::Cel => (cel_rate(d), RateSource::Reglemente),
        // Le Livret jeune rapporte au moins le Livret A ; la banque peut faire mieux.
        AccountKind::LivretJeune => match custom {
            Some(r) => (r.max(livret_a_rate(d)), RateSource::Saisi),
            None => (livret_a_rate(d), RateSource::Reglemente),
        },
        AccountKind::Pel => {
            if let Some(r) = custom {
                return (r, RateSource::Saisi);
            }
            match meta.and_then(|m| m.opened_on) {
                // Un PEL ouvert depuis mars 2011 devient à 15 ans un livret
                // ordinaire, rémunéré au taux de la banque (supposé ici).
                Some(o) if pel_expired(o, d) => (DEFAULT_OTHER_RATE, RateSource::Suppose),
                Some(o) => (pel_rate(o), RateSource::Ouverture),
                None => (0.02, RateSource::Suppose),
            }
        }
        _ => match custom {
            Some(r) => (r, RateSource::Saisi),
            None => (DEFAULT_OTHER_RATE, RateSource::Suppose),
        },
    }
}

/// PEL ouvert depuis mars 2011 et âgé de plus de 15 ans : livret ordinaire.
pub fn pel_expired(opened_on: NaiveDate, d: NaiveDate) -> bool {
    opened_on >= NaiveDate::from_ymd_opt(2011, 3, 1).expect("date")
        && d >= opened_on + chrono::Months::new(180)
}

/// Prélèvements sur les intérêts à la date `d` : 0 pour les livrets exonérés.
pub fn tax_rate(kind: AccountKind, opened_on: Option<NaiveDate>, d: NaiveDate) -> f64 {
    match kind {
        AccountKind::LivretA | AccountKind::Ldds | AccountKind::Lep | AccountKind::LivretJeune => {
            0.0
        }
        // PEL de plus de 15 ans devenu livret ordinaire : intérêts fiscalisés.
        AccountKind::Pel if opened_on.is_some_and(|o| pel_expired(o, d)) => super::PFU_LIVRET,
        AccountKind::Pel | AccountKind::Cel => {
            // Avant 2018 : exonérés d'impôt sur le revenu (12 premières années du PEL), prélèvements sociaux seuls.
            if opened_on.is_some_and(|o| o < NaiveDate::from_ymd_opt(2018, 1, 1).expect("date")) {
                0.172
            } else {
                super::PFU_PEL
            }
        }
        _ => super::PFU_LIVRET,
    }
}
