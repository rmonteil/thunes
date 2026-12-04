//! Projections patrimoniales : versements, rendements, inflation, fiscalité,
//! et simulation de Monte-Carlo pour mesurer l'incertitude.
//!
//! Modèle :
//! - chaque type d'enveloppe a un rendement annuel moyen et une volatilité ;
//! - chaque mois, la valeur évolue selon une loi log-normale, avec un facteur
//!   « marché » commun pour que les actifs risqués baissent ensemble ;
//! - les versements mensuels sont ajoutés en début de mois, et peuvent être
//!   revalorisés chaque année ;
//! - à l'horizon, on estime la valeur nette d'impôts si tout était retiré,
//!   selon la fiscalité française en vigueur en 2026.
//!
//! Tout est en euros courants ; la valeur « réelle » est déflatée par l'inflation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents};

/// Hypothèses de rendement pour un type d'enveloppe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Assumption {
    /// Rendement annuel moyen attendu (0.05 = 5 %).
    pub annual_return: f64,
    /// Volatilité annuelle (écart-type, 0.15 = 15 %).
    pub volatility: f64,
}

/// Hypothèses par défaut, prudentes et modifiables.
pub fn default_assumption(kind: AccountKind) -> Assumption {
    let (r, v) = match kind {
        AccountKind::CompteCourant => (0.0, 0.0),
        AccountKind::LivretA | AccountKind::Ldds => (0.015, 0.0),
        AccountKind::Lep => (0.025, 0.0),
        AccountKind::Pel => (0.0175, 0.0),
        AccountKind::AutreLivret => (0.01, 0.0),
        AccountKind::Pea => (0.07, 0.16),
        AccountKind::Cto => (0.065, 0.16),
        AccountKind::AssuranceVie => (0.035, 0.07),
        AccountKind::Per => (0.05, 0.12),
        AccountKind::Crypto => (0.12, 0.50),
        AccountKind::Immobilier => (0.02, 0.06),
        AccountKind::Autre => (0.0, 0.0),
    };
    Assumption { annual_return: r, volatility: v }
}

/// Sensibilité au facteur « marché » commun (0 = indépendant, 1 = suit le marché).
fn market_loading(kind: AccountKind) -> f64 {
    match kind {
        AccountKind::Pea | AccountKind::Cto => 0.9,
        AccountKind::Per => 0.8,
        AccountKind::AssuranceVie => 0.7,
        AccountKind::Crypto => 0.5,
        AccountKind::Immobilier => 0.2,
        _ => 0.0,
    }
}

/// Fiscalité à la sortie (2026) : prélèvements sur la plus-value si tout est retiré.
pub fn exit_tax_cents(kind: AccountKind, gain_cents: f64) -> f64 {
    if gain_cents <= 0.0 {
        return 0.0;
    }
    const PS_2026: f64 = 0.186; // prélèvements sociaux (CSG relevée en 2026)
    const PS_AV: f64 = 0.172; // l'assurance vie reste à 17,2 %
    const PFU_2026: f64 = 0.314; // 12,8 % d'impôt + 18,6 % de prélèvements sociaux
    match kind {
        AccountKind::Pea => gain_cents * PS_2026, // après 5 ans
        AccountKind::Cto | AccountKind::Crypto | AccountKind::Per => gain_cents * PFU_2026,
        AccountKind::AssuranceVie => {
            // après 8 ans : 7,5 % d'impôt au-delà de l'abattement de 4 600 € (personne seule)
            gain_cents * PS_AV + (gain_cents - 460_000.0).max(0.0) * 0.075
        }
        _ => 0.0,
    }
}

/// Scénario défini par l'utilisateur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub id: String,
    pub name: String,
    pub horizon_years: u32,
    /// Inflation annuelle (0.02 = 2 %).
    pub inflation: f64,
    /// Versements mensuels par type d'enveloppe, en centimes.
    #[serde(default)]
    pub monthly: BTreeMap<AccountKind, Cents>,
    /// Revalorisation annuelle des versements (0.02 = +2 %/an).
    #[serde(default)]
    pub contribution_growth: f64,
    /// Hypothèses modifiées par l'utilisateur.
    #[serde(default)]
    pub assumptions: BTreeMap<AccountKind, Assumption>,
    /// Objectif de patrimoine en euros d'aujourd'hui, en centimes.
    #[serde(default)]
    pub goal_cents: Option<Cents>,
}

/// Situation de départ d'une enveloppe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub kind: AccountKind,
    pub value_cents: Cents,
    /// Versé connu ; à défaut la valeur actuelle sert de base fiscale.
    pub invested_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct YearPoint {
    pub year: u32,
    /// Percentiles 10, 25, 50, 75, 90 du patrimoine, en euros courants.
    pub nominal: [Cents; 5],
    /// Mêmes percentiles en euros d'aujourd'hui.
    pub real: [Cents; 5],
    /// Trajectoire « moyenne » sans aléa (rendements attendus).
    pub expected_nominal: Cents,
    pub expected_real: Cents,
    /// Cumul du patrimoine de départ et des versements.
    pub contributed: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KindOutcome {
    pub kind: AccountKind,
    pub start_cents: Cents,
    pub contributed_cents: Cents,
    /// Médiane à l'horizon, en euros courants.
    pub median_cents: Cents,
    /// Impôt estimé sur la médiane si tout est retiré.
    pub tax_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Projection {
    pub years: Vec<YearPoint>,
    pub by_kind: Vec<KindOutcome>,
    /// Médiane nette d'impôts à l'horizon, euros courants et d'aujourd'hui.
    pub median_after_tax_nominal: Cents,
    pub median_after_tax_real: Cents,
    /// Probabilité d'atteindre l'objectif (en euros d'aujourd'hui) à l'horizon.
    pub goal_probability: Option<f64>,
    /// Première année où la médiane (euros d'aujourd'hui) dépasse l'objectif.
    pub goal_year: Option<u32>,
    pub paths: u32,
}

/// Générateur pseudo-aléatoire déterministe (xoshiro256**) : mêmes entrées, mêmes courbes.
struct Rng([u64; 4]);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        Self([next(), next(), next(), next()])
    }

    fn next_u64(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// Loi normale centrée réduite (Box-Muller).
    fn normal(&mut self) -> f64 {
        let (u1, u2) = (self.uniform(), self.uniform());
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = p * (sorted.len() - 1) as f64;
    let (lo, hi) = (idx.floor() as usize, idx.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (idx - lo as f64)
}

const PCTS: [f64; 5] = [0.10, 0.25, 0.50, 0.75, 0.90];

pub fn project(positions: &[Position], scenario: &Scenario, paths: u32) -> Projection {
    let months = scenario.horizon_years.clamp(1, 60) as usize * 12;
    let paths = paths.clamp(1, 20_000) as usize;

    // Enveloppes à simuler : celles détenues et celles qui reçoivent des versements.
    let mut kinds: Vec<AccountKind> = positions.iter().map(|p| p.kind).collect();
    kinds.extend(scenario.monthly.iter().filter(|(_, c)| **c > 0).map(|(k, _)| *k));
    kinds.sort();
    kinds.dedup();

    struct Pocket {
        kind: AccountKind,
        start: f64,
        basis: f64,
        monthly: f64,
        drift: f64,
        sigma: f64,
        loading: f64,
        expected_monthly_growth: f64,
    }
    let pockets: Vec<Pocket> = kinds
        .iter()
        .map(|&kind| {
            let held: Vec<_> = positions.iter().filter(|p| p.kind == kind).collect();
            let start: f64 = held.iter().map(|p| p.value_cents as f64).sum();
            let basis: f64 = held
                .iter()
                .map(|p| p.invested_cents.unwrap_or(p.value_cents) as f64)
                .sum();
            let a = scenario.assumptions.get(&kind).copied().unwrap_or_else(|| default_assumption(kind));
            let sigma_m = a.volatility / 12f64.sqrt();
            // Espérance annuelle = annual_return  =>  dérive log mensuelle corrigée de la variance.
            let drift = (1.0 + a.annual_return).ln() / 12.0 - sigma_m * sigma_m / 2.0;
            Pocket {
                kind,
                start,
                basis,
                monthly: *scenario.monthly.get(&kind).unwrap_or(&0) as f64,
                drift,
                sigma: sigma_m,
                loading: market_loading(kind),
                expected_monthly_growth: (1.0 + a.annual_return).powf(1.0 / 12.0),
            }
        })
        .collect();

    let growth = 1.0 + scenario.contribution_growth;
    let deflator = |m: usize| (1.0 + scenario.inflation).powf(m as f64 / 12.0);
    let contribution = |p: &Pocket, m: usize| p.monthly * growth.powi((m / 12) as i32);

    // Trajectoire attendue et versements cumulés (déterministes).
    let mut expected = vec![0.0f64; scenario.horizon_years as usize + 1];
    let mut contributed = vec![0.0f64; scenario.horizon_years as usize + 1];
    let mut kind_contrib = vec![0.0f64; pockets.len()];
    {
        let mut vals: Vec<f64> = pockets.iter().map(|p| p.start).collect();
        let mut cum: f64 = pockets.iter().map(|p| p.start).sum();
        expected[0] = vals.iter().sum();
        contributed[0] = cum;
        for m in 0..months {
            for (i, p) in pockets.iter().enumerate() {
                let c = contribution(p, m);
                kind_contrib[i] += c;
                cum += c;
                vals[i] = (vals[i] + c) * p.expected_monthly_growth;
            }
            if (m + 1) % 12 == 0 {
                expected[(m + 1) / 12] = vals.iter().sum();
                contributed[(m + 1) / 12] = cum;
            }
        }
    }

    // Monte-Carlo : totaux annuels par trajectoire et valeurs finales par enveloppe.
    let years = scenario.horizon_years as usize;
    let mut totals = vec![vec![0.0f64; paths]; years + 1];
    let mut finals = vec![vec![0.0f64; paths]; pockets.len()];
    let mut rng = Rng::new(0x7468_756e_6573 ^ scenario.horizon_years as u64);
    let mut vals = vec![0.0f64; pockets.len()];
    for path in 0..paths {
        for (v, p) in vals.iter_mut().zip(&pockets) {
            *v = p.start;
        }
        totals[0][path] = vals.iter().sum();
        for m in 0..months {
            let market = rng.normal();
            for (i, p) in pockets.iter().enumerate() {
                let shock = if p.sigma > 0.0 {
                    let own = rng.normal();
                    p.loading * market + (1.0 - p.loading * p.loading).sqrt() * own
                } else {
                    0.0
                };
                vals[i] = (vals[i] + contribution(p, m)) * (p.drift + p.sigma * shock).exp();
            }
            if (m + 1) % 12 == 0 {
                totals[(m + 1) / 12][path] = vals.iter().sum();
            }
        }
        for (i, v) in vals.iter().enumerate() {
            finals[i][path] = *v;
        }
    }

    // Probabilité d'atteindre l'objectif (euros d'aujourd'hui) à l'horizon, sur les trajectoires.
    let goal_probability = scenario.goal_cents.filter(|g| *g > 0).map(|goal| {
        let d = deflator(months);
        totals[years].iter().filter(|t| **t / d >= goal as f64).count() as f64 / paths as f64
    });

    let year_points: Vec<YearPoint> = (0..=years)
        .map(|y| {
            let mut t = std::mem::take(&mut totals[y]);
            t.sort_by(f64::total_cmp);
            let d = deflator(y * 12);
            YearPoint {
                year: y as u32,
                nominal: PCTS.map(|p| percentile(&t, p).round() as Cents),
                real: PCTS.map(|p| (percentile(&t, p) / d).round() as Cents),
                expected_nominal: expected[y].round() as Cents,
                expected_real: (expected[y] / d).round() as Cents,
                contributed: contributed[y].round() as Cents,
            }
        })
        .collect();

    let mut total_tax = 0.0;
    let by_kind: Vec<KindOutcome> = pockets
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let f = &mut finals[i];
            f.sort_by(f64::total_cmp);
            let median = percentile(f, 0.5);
            let tax = exit_tax_cents(p.kind, median - (p.basis + kind_contrib[i]));
            total_tax += tax;
            KindOutcome {
                kind: p.kind,
                start_cents: p.start.round() as Cents,
                contributed_cents: kind_contrib[i].round() as Cents,
                median_cents: median.round() as Cents,
                tax_cents: tax.round() as Cents,
            }
        })
        .collect();

    let last = &year_points[years];
    let final_deflator = deflator(months);
    let median_after_tax_nominal = last.nominal[2] as f64 - total_tax;

    let goal_year = scenario
        .goal_cents
        .filter(|g| *g > 0)
        .and_then(|goal| year_points.iter().find(|p| p.real[2] >= goal).map(|p| p.year));

    Projection {
        years: year_points,
        by_kind,
        median_after_tax_nominal: median_after_tax_nominal.round() as Cents,
        median_after_tax_real: (median_after_tax_nominal / final_deflator).round() as Cents,
        goal_probability,
        goal_year,
        paths: paths as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario(years: u32) -> Scenario {
        Scenario {
            id: "s".into(),
            name: "Test".into(),
            horizon_years: years,
            inflation: 0.0,
            monthly: BTreeMap::new(),
            contribution_growth: 0.0,
            assumptions: BTreeMap::new(),
            goal_cents: None,
        }
    }

    fn pos(kind: AccountKind, value: Cents) -> Position {
        Position { kind, value_cents: value, invested_cents: None }
    }

    #[test]
    fn riskless_savings_compound_exactly() {
        // Livret à 1,5 % sans volatilité : toutes les trajectoires sont identiques.
        let p = project(&[pos(AccountKind::LivretA, 10_000_00)], &scenario(10), 200);
        let last = &p.years[10];
        let expected = 10_000_00.0 * 1.015f64.powi(10);
        assert!((last.nominal[2] as f64 - expected).abs() < 2.0, "{}", last.nominal[2]);
        assert_eq!(last.nominal[0], last.nominal[4]);
        assert_eq!(p.by_kind[0].tax_cents, 0);
    }

    #[test]
    fn contributions_and_inflation() {
        let mut s = scenario(5);
        s.monthly.insert(AccountKind::CompteCourant, 100_00);
        s.inflation = 0.02;
        s.contribution_growth = 0.10;
        let p = project(&[], &s, 50);
        // 12×100 + 12×110 + 12×121 + 12×133,1 + 12×146,41 = 7 326,12 €
        assert_eq!(p.years[5].contributed, 7_326_12);
        assert_eq!(p.years[5].nominal[2], 7_326_12, "pas de rendement sur un compte courant");
        let real = 7_326_12.0 / 1.02f64.powi(5);
        assert!((p.years[5].real[2] as f64 - real).abs() < 2.0);
    }

    #[test]
    fn monte_carlo_matches_expected_return_and_spreads() {
        let p = project(&[pos(AccountKind::Pea, 100_000_00)], &scenario(20), 4_000);
        let last = &p.years[20];
        let expected = 100_000_00.0 * 1.07f64.powi(20);
        assert!((last.expected_nominal as f64 - expected).abs() < 100.0);
        // Médiane sous l'espérance (loi log-normale), dispersion large.
        assert!((last.nominal[2] as f64) < expected);
        assert!((last.nominal[2] as f64) > expected * 0.6);
        assert!(last.nominal[0] < last.nominal[2] && last.nominal[2] < last.nominal[4]);
        assert!(last.nominal[4] as f64 > 2.0 * last.nominal[0] as f64);
    }

    #[test]
    fn deterministic_for_same_inputs() {
        let s = scenario(10);
        let ps = [pos(AccountKind::Crypto, 5_000_00), pos(AccountKind::Pea, 20_000_00)];
        assert_eq!(project(&ps, &s, 500), project(&ps, &s, 500));
    }

    #[test]
    fn exit_taxes_2026() {
        assert_eq!(exit_tax_cents(AccountKind::LivretA, 1_000_00.0), 0.0);
        assert!((exit_tax_cents(AccountKind::Pea, 10_000_00.0) - 1_860_00.0).abs() < 1e-6);
        assert!((exit_tax_cents(AccountKind::Cto, 10_000_00.0) - 3_140_00.0).abs() < 1e-6);
        // AV : 17,2 % sur tout + 7,5 % au-delà de 4 600 €
        let av = exit_tax_cents(AccountKind::AssuranceVie, 10_000_00.0);
        assert!((av - (1_720_00.0 + 405_00.0)).abs() < 1e-6);
        assert_eq!(exit_tax_cents(AccountKind::Cto, -500.0), 0.0);
    }

    #[test]
    fn after_tax_uses_invested_basis() {
        let mut s = scenario(1);
        s.assumptions.insert(AccountKind::Cto, Assumption { annual_return: 0.0, volatility: 0.0 });
        let p = project(
            &[Position { kind: AccountKind::Cto, value_cents: 15_000_00, invested_cents: Some(10_000_00) }],
            &s,
            10,
        );
        // plus-value latente de 5 000 € taxée à 31,4 %
        assert_eq!(p.by_kind[0].tax_cents, 1_570_00);
        assert_eq!(p.median_after_tax_nominal, 15_000_00 - 1_570_00);
    }

    #[test]
    fn goal_probability_and_year() {
        let mut s = scenario(10);
        s.monthly.insert(AccountKind::LivretA, 500_00);
        s.goal_cents = Some(30_000_00);
        let p = project(&[pos(AccountKind::LivretA, 10_000_00)], &s, 100);
        assert_eq!(p.goal_probability, Some(1.0));
        // 10 000 + 6 000/an (+ intérêts) : 30 000 € dépassés pendant la 4e année
        assert_eq!(p.goal_year, Some(4));
        s.goal_cents = Some(1_000_000_00);
        let p = project(&[pos(AccountKind::LivretA, 10_000_00)], &s, 100);
        assert_eq!((p.goal_probability, p.goal_year), (Some(0.0), None));
    }
}
