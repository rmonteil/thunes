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

use chrono::NaiveDate;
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

/// Taux réglementés en vigueur (Livret A et LDDS au 1er août 2026).
pub const LIVRET_A_RATE: f64 = 0.017;
pub const LEP_RATE: f64 = 0.025;
pub const RATES_AS_OF: &str = "2026-08-01";

/// Hypothèses par défaut, prudentes et modifiables. Rendements avant frais du
/// compte (les frais saisis dans les indicateurs sont déduits ensuite).
pub fn default_assumption(kind: AccountKind) -> Assumption {
    let (r, v) = match kind {
        AccountKind::CompteCourant | AccountKind::Credit | AccountKind::Autre => (0.0, 0.0),
        AccountKind::LivretA | AccountKind::Ldds | AccountKind::LivretJeune => (LIVRET_A_RATE, 0.0),
        AccountKind::Lep => (LEP_RATE, 0.0),
        AccountKind::Pel => (0.02, 0.0),
        AccountKind::Cel => (0.0125, 0.0),
        AccountKind::AutreLivret => (0.01, 0.0),
        AccountKind::Pea => (0.07, 0.16),
        AccountKind::PeaPme => (0.07, 0.20),
        AccountKind::Cto => (0.065, 0.16),
        AccountKind::AssuranceVie => (0.04, 0.07),
        AccountKind::Per => (0.055, 0.12),
        AccountKind::EpargneSalariale => (0.055, 0.14),
        AccountKind::Crypto => (0.12, 0.50),
        AccountKind::Immobilier => (0.02, 0.06),
        AccountKind::Scpi => (0.035, 0.08),
        AccountKind::Metaux => (0.04, 0.15),
    };
    Assumption {
        annual_return: r,
        volatility: v,
    }
}

/// Taux brut d'un PEL, fixé à l'ouverture pour toute sa durée.
pub fn pel_rate(opened_on: NaiveDate) -> f64 {
    let d = |y, m| NaiveDate::from_ymd_opt(y, m, 1).expect("date valide");
    match opened_on {
        o if o >= d(2026, 1) => 0.02,
        o if o >= d(2025, 1) => 0.0175,
        o if o >= d(2024, 1) => 0.0225,
        o if o >= d(2023, 1) => 0.02,
        o if o >= d(2016, 8) => 0.01,
        o if o >= d(2016, 2) => 0.015,
        o if o >= d(2015, 2) => 0.02,
        o if o >= d(2011, 2) => 0.025,
        _ => 0.035,
    }
}

/// Livrets dont le taux suit l'inflation (formule de la Banque de France) quand
/// l'utilisateur ne l'a pas fixé lui-même.
fn indexed_rate(kind: AccountKind, inflation: f64) -> Option<f64> {
    // Formule simplifiée : inflation − 0,3 point (1,7 % pour 2 %), plancher 0,5 %.
    let livret_a = (inflation - 0.003).max(0.005);
    match kind {
        AccountKind::LivretA | AccountKind::Ldds | AccountKind::LivretJeune => Some(livret_a),
        // Règle du LEP : Livret A + 0,5 point, au moins l'inflation (les 2,5 % actuels sont une dérogation).
        AccountKind::Lep => Some((livret_a + 0.005).max(inflation)),
        AccountKind::Cel => Some(((livret_a * 2.0 / 3.0) * 400.0).round() / 400.0),
        _ => None,
    }
}

/// Hypothèse retenue pour un scénario : saisie de l'utilisateur, sinon défaut (indexé).
pub fn assumption_for(kind: AccountKind, scenario: &Scenario) -> Assumption {
    if let Some(a) = scenario.assumptions.get(&kind) {
        return *a;
    }
    let mut a = default_assumption(kind);
    if let Some(r) = indexed_rate(kind, scenario.inflation) {
        a.annual_return = r;
    }
    a
}

/// Sensibilité au facteur « marché » commun (0 = indépendant, 1 = suit le marché).
fn market_loading(kind: AccountKind) -> f64 {
    match kind {
        AccountKind::Pea | AccountKind::Cto => 0.9,
        AccountKind::PeaPme | AccountKind::Per | AccountKind::EpargneSalariale => 0.8,
        AccountKind::AssuranceVie => 0.7,
        AccountKind::Crypto => 0.5,
        AccountKind::Scpi => 0.3,
        AccountKind::Immobilier => 0.2,
        _ => 0.0,
    }
}

/// Plafond de versement (hors intérêts) au-delà duquel les versements sont redirigés.
pub fn deposit_ceiling_cents(kind: AccountKind) -> Option<Cents> {
    crate::finance::ceiling_cents(kind)
}

/// Ce qu'il faut savoir d'une enveloppe au moment de tout retirer.
#[derive(Debug, Clone, Copy)]
pub struct Exit {
    /// Valeur retirée.
    pub value: f64,
    /// Versements (base fiscale).
    pub basis: f64,
    /// Ancienneté de l'enveloppe au moment du retrait, en années.
    pub held_years: f64,
    /// Tranche marginale d'imposition au moment du retrait (PER).
    pub tmi: f64,
    /// Versements PER déduits du revenu imposable.
    pub per_deducted: bool,
    /// Couple marié ou pacsé : abattement de l'assurance vie doublé (9 200 €).
    pub couple: bool,
}

const PS_2026: f64 = 0.186; // prélèvements sociaux (CSG relevée en 2026)
const PS_172: f64 = 0.172; // assurance vie, PEL, CEL : restent à 17,2 %
const IR_FLAT: f64 = 0.128;
const PFU_2026: f64 = IR_FLAT + PS_2026; // 31,4 %

/// Fiscalité à la sortie (2026) si tout est retiré.
pub fn exit_tax_cents(kind: AccountKind, e: Exit) -> f64 {
    let gain = e.value - e.basis;
    // PER : les versements déduits sont réintégrés au barème, même sans plus-value.
    let per_capital = if kind == AccountKind::Per && e.per_deducted {
        e.basis.max(0.0) * e.tmi
    } else {
        0.0
    };
    if gain <= 0.0 {
        return per_capital;
    }
    match kind {
        AccountKind::Pea | AccountKind::PeaPme => {
            if e.held_years >= 5.0 {
                gain * PS_2026
            } else {
                gain * PFU_2026
            }
        }
        AccountKind::Cto | AccountKind::Crypto | AccountKind::AutreLivret => gain * PFU_2026,
        AccountKind::Per => per_capital + gain * PFU_2026,
        AccountKind::EpargneSalariale => gain * PS_2026,
        // Plans ouverts depuis 2018 : flat tax avec prélèvements à 17,2 %.
        AccountKind::Pel | AccountKind::Cel => gain * (IR_FLAT + PS_172),
        AccountKind::AssuranceVie => {
            if e.held_years >= 8.0 {
                // 7,5 % sur la part des gains liée aux 150 000 premiers euros de primes,
                // 12,8 % au-delà ; abattement de 4 600 € (9 200 € pour un couple marié ou pacsé).
                let share_low = if e.basis > 0.0 {
                    (150_000_00.0 / e.basis).min(1.0)
                } else {
                    1.0
                };
                let ir_rate = 0.075 * share_low + IR_FLAT * (1.0 - share_low);
                let allowance = if e.couple { 920_000.0 } else { 460_000.0 };
                gain * PS_172 + (gain - allowance).max(0.0) * ir_rate
            } else {
                gain * (IR_FLAT + PS_172)
            }
        }
        AccountKind::Metaux => {
            // Taxe forfaitaire de 11,5 % du prix, ou régime des plus-values (36,2 %,
            // abattement de 5 %/an après 2 ans) s'il est plus favorable.
            let abatement = ((e.held_years.floor() - 2.0) * 0.05).clamp(0.0, 1.0);
            (e.value * 0.115).min(gain * 0.362 * (1.0 - abatement))
        }
        // Parts de SCPI détenues en direct : plus-values immobilières (19 % et
        // 17,2 %, abattements pour durée de détention).
        AccountKind::Scpi => {
            crate::realestate::gain_tax_cents(gain, e.held_years.max(0.0).floor() as u32)
        }
        // Livrets réglementés exonérés ; immobilier : résidence principale supposée.
        _ => 0.0,
    }
}

/// Scénario défini par l'utilisateur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub id: String,
    pub name: String,
    pub horizon_years: u32,
    /// Inflation annuelle (0.02 = 2 %) : l'hypothèse générale, réglée dans les
    /// Projections. Depuis la v0.56, un scénario ne garde plus la sienne.
    pub inflation: f64,
    /// Ancienne inflation propre au scénario (remise à faux au chargement depuis la v0.56).
    #[serde(default)]
    pub inflation_custom: bool,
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
    /// Tranche marginale d'imposition à la sortie du PER (0.11 = 11 %).
    #[serde(default = "default_tmi")]
    pub per_tmi: f64,
    /// Versements PER déduits du revenu (cas le plus courant).
    #[serde(default = "yes")]
    pub per_deducted: bool,
    /// Foyer marié ou pacsé (abattement de l'assurance vie à 9 200 €) : fixé
    /// par l'application d'après le statut du couple, pas par l'écran.
    #[serde(default)]
    pub couple: bool,
    /// Enveloppe qui reçoit les versements une fois un plafond atteint.
    #[serde(default = "default_overflow")]
    pub overflow_kind: AccountKind,
    /// Âge supposé du décès de l'usufruitier d'un bien démembré : la
    /// nue-propriété devient alors pleine propriété.
    #[serde(default = "default_usufruct_end_age")]
    pub usufruct_end_age: u32,
}

/// Espérance de vie à 65 ans en France (Insee 2023 : 19,7 ans pour les hommes,
/// 23,4 pour les femmes), arrondie : décès supposé vers 87 ans.
pub const DEFAULT_USUFRUCT_END_AGE: u32 = 87;
/// Au-delà de l'âge supposé, on laisse encore quelques années à l'usufruitier.
const MIN_REMAINING_YEARS: f64 = 5.0;

fn default_usufruct_end_age() -> u32 {
    DEFAULT_USUFRUCT_END_AGE
}

fn default_tmi() -> f64 {
    0.11
}
fn yes() -> bool {
    true
}
fn default_overflow() -> AccountKind {
    AccountKind::AssuranceVie
}

/// Situation de départ d'un compte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub kind: AccountKind,
    /// Valeur actuelle (bien immobilier : valeur brute, avant crédit).
    pub value_cents: Cents,
    /// Versé connu ; à défaut la valeur actuelle sert de base fiscale.
    pub invested_cents: Option<Cents>,
    /// Ancienneté du compte aujourd'hui, en années (fiscalité PEA / assurance vie).
    #[serde(default)]
    pub age_years: Option<f64>,
    /// Frais annuels déduits du rendement (0.0075 = 0,75 %/an).
    #[serde(default)]
    pub annual_fee: f64,
    /// Capital restant dû des crédits adossés, à chaque anniversaire (indice 0 = aujourd'hui).
    #[serde(default)]
    pub debt_by_year: Vec<Cents>,
    /// Taux propre au compte (PEL : fixé à l'ouverture), sauf hypothèse saisie dans le scénario.
    #[serde(default)]
    pub fixed_rate: Option<f64>,
    /// Bien démembré : évolution de la part détenue (nue-propriété qui grandit
    /// avec l'âge de l'usufruitier, puis pleine propriété à son décès).
    #[serde(default)]
    pub share_outlook: Option<crate::people::ShareOutlook>,
}

impl Position {
    pub fn simple(kind: AccountKind, value_cents: Cents) -> Self {
        Self {
            kind,
            value_cents,
            invested_cents: None,
            age_years: None,
            annual_fee: 0.0,
            debt_by_year: vec![],
            fixed_rate: None,
            share_outlook: None,
        }
    }

    /// Multiplicateur de la part détenue à chaque année (1 aujourd'hui).
    fn share_factors(&self, years: usize, end_age: u32) -> Option<Vec<f64>> {
        let o = self.share_outlook.as_ref()?;
        let now = *o.by_year.first()?;
        if now <= 0.0 {
            return None;
        }
        let reunion = o
            .usufructuary_age
            .map(|age| (f64::from(end_age) - age).max(MIN_REMAINING_YEARS).ceil() as usize);
        Some(
            (0..=years)
                .map(|y| match reunion {
                    Some(r) if y >= r => o.after_reunion / now,
                    _ => {
                        o.by_year
                            .get(y)
                            .or(o.by_year.last())
                            .copied()
                            .unwrap_or(now)
                            / now
                    }
                })
                .collect(),
        )
    }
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
    /// Médiane à l'horizon, en euros courants (net du crédit restant pour l'immobilier).
    pub median_cents: Cents,
    /// Impôt estimé sur la médiane si tout est retiré.
    pub tax_cents: Cents,
    /// Rendement annuel retenu, frais déduits.
    pub net_return: f64,
    /// Frais annuels déduits.
    pub annual_fee: f64,
    /// Année où le plafond de versement est atteint, s'il l'est.
    pub ceiling_year: Option<u32>,
    /// Versements redirigés vers l'enveloppe de débordement, en centimes.
    pub redirected_cents: Cents,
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

#[allow(clippy::needless_range_loop)] // indices mois / enveloppe partagés entre plusieurs tableaux
pub fn project(positions: &[Position], scenario: &Scenario, paths: u32) -> Projection {
    let years = scenario.horizon_years.clamp(1, 60) as usize;
    let months = years * 12;
    let paths = paths.clamp(1, 20_000) as usize;

    // Enveloppes à simuler : celles détenues, celles qui reçoivent des versements,
    // et l'enveloppe de débordement si un plafond peut être atteint.
    let funded = |k: &AccountKind| scenario.monthly.get(k).is_some_and(|c| *c > 0);
    let mut kinds: Vec<AccountKind> = positions
        .iter()
        .filter(|p| p.value_cents != 0)
        .map(|p| p.kind)
        .collect();
    kinds.extend(scenario.monthly.keys().filter(|k| funded(k)).copied());
    if kinds
        .iter()
        .any(|k| funded(k) && deposit_ceiling_cents(*k).is_some())
    {
        kinds.push(scenario.overflow_kind);
    }
    kinds.sort();
    kinds.dedup();
    // Un bien démembré a sa propre poche : sa part évolue indépendamment.
    let factors: Vec<Option<Vec<f64>>> = positions
        .iter()
        .map(|p| p.share_factors(years, scenario.usufruct_end_age))
        .collect();
    let mut groups: Vec<(AccountKind, Option<usize>)> = kinds.iter().map(|k| (*k, None)).collect();
    for (i, p) in positions.iter().enumerate() {
        if p.value_cents != 0 && factors[i].is_some() {
            groups.push((p.kind, Some(i)));
        }
    }
    groups.sort();

    struct Pocket {
        kind: AccountKind,
        /// Multiplicateur de part, par année ; vide = constant.
        factor: Vec<f64>,
        /// Poche principale du type (reçoit les versements).
        main: bool,
        start: f64,
        basis: f64,
        age: f64,
        fee: f64,
        net_return: f64,
        debt: Vec<f64>,
        drift: f64,
        sigma: f64,
        loading: f64,
        expected_monthly_growth: f64,
    }
    let pockets: Vec<Pocket> = groups
        .iter()
        .map(|&(kind, own)| {
            let held: Vec<&Position> = positions
                .iter()
                .enumerate()
                .filter(|(i, p)| {
                    p.kind == kind
                        && p.value_cents != 0
                        && match own {
                            Some(o) => *i == o,
                            None => factors[*i].is_none(),
                        }
                })
                .map(|(_, p)| p)
                .collect();
            let start: f64 = held.iter().map(|p| p.value_cents as f64).sum();
            let basis: f64 = held
                .iter()
                .map(|p| p.invested_cents.unwrap_or(p.value_cents) as f64)
                .sum();
            let weight: f64 = held.iter().map(|p| (p.value_cents as f64).abs()).sum();
            let weighted = |f: &dyn Fn(&Position) -> f64| {
                if weight > 0.0 {
                    held.iter()
                        .map(|p| f(p) * (p.value_cents as f64).abs())
                        .sum::<f64>()
                        / weight
                } else {
                    0.0
                }
            };
            // Ancienneté inconnue : on suppose le compte ouvert aujourd'hui (prudent).
            let age = weighted(&|p| p.age_years.unwrap_or(0.0));
            let fee = if weight > 0.0 {
                weighted(&|p| p.annual_fee)
            } else {
                crate::finance::fee::default_fee(kind)
            };
            let debt = (0..=years)
                .map(|y| {
                    held.iter()
                        .map(|p| p.debt_by_year.get(y).copied().unwrap_or(0) as f64)
                        .sum()
                })
                .collect();
            let a = assumption_for(kind, scenario);
            let gross = if weight > 0.0 && !scenario.assumptions.contains_key(&kind) {
                weighted(&|p| p.fixed_rate.unwrap_or(a.annual_return))
            } else {
                a.annual_return
            };
            let net_return = (gross - fee).max(-0.99);
            let sigma_m = a.volatility / 12f64.sqrt();
            // Espérance annuelle = net_return  =>  dérive log mensuelle corrigée de la variance.
            let drift = (1.0 + net_return).ln() / 12.0 - sigma_m * sigma_m / 2.0;
            Pocket {
                kind,
                factor: own.and_then(|o| factors[o].clone()).unwrap_or_default(),
                main: own.is_none(),
                start,
                basis,
                age,
                fee,
                net_return,
                debt,
                drift,
                sigma: sigma_m,
                loading: market_loading(kind),
                expected_monthly_growth: (1.0 + net_return).powf(1.0 / 12.0),
            }
        })
        .collect();

    // Calendrier des versements (déterministe), plafonds appliqués : l'excédent
    // part vers l'enveloppe de débordement.
    let growth = 1.0 + scenario.contribution_growth;
    let overflow = pockets
        .iter()
        .position(|p| p.main && p.kind == scenario.overflow_kind);
    // Saut de part d'une poche démembrée au passage de l'année `y`.
    let step = |p: &Pocket, y: usize| -> f64 {
        match (p.factor.get(y - 1), p.factor.get(y)) {
            (Some(a), Some(b)) if *a > 0.0 => b / a,
            _ => 1.0,
        }
    };
    let mut sched = vec![vec![0.0f64; months]; pockets.len()];
    let mut ceiling_year = vec![None; pockets.len()];
    let mut redirected = vec![0.0f64; pockets.len()];
    {
        let mut deposited: Vec<f64> = pockets.iter().map(|p| p.basis).collect();
        for m in 0..months {
            let mut spill = 0.0;
            for (i, p) in pockets.iter().enumerate() {
                let mut c = if p.main {
                    *scenario.monthly.get(&p.kind).unwrap_or(&0) as f64
                        * growth.powi((m / 12) as i32)
                } else {
                    0.0
                };
                if let (Some(cap), true) = (deposit_ceiling_cents(p.kind), Some(i) != overflow) {
                    let put = c.min((cap as f64 - deposited[i]).max(0.0));
                    if put < c {
                        ceiling_year[i].get_or_insert(m as u32 / 12 + 1);
                        redirected[i] += c - put;
                        spill += c - put;
                    }
                    c = put;
                }
                deposited[i] += c;
                sched[i][m] = c;
            }
            if let Some(o) = overflow {
                sched[o][m] += spill;
            }
        }
    }
    let kind_contrib: Vec<f64> = sched.iter().map(|s| s.iter().sum()).collect();
    let debt_total = |y: usize| pockets.iter().map(|p| p.debt[y]).sum::<f64>();
    let deflator = |m: usize| (1.0 + scenario.inflation).powf(m as f64 / 12.0);

    // Trajectoire attendue et versements cumulés (déterministes).
    let mut expected = vec![0.0f64; years + 1];
    let mut contributed = vec![0.0f64; years + 1];
    {
        let mut vals: Vec<f64> = pockets.iter().map(|p| p.start).collect();
        let mut cum: f64 = vals.iter().sum::<f64>() - debt_total(0);
        expected[0] = cum;
        contributed[0] = cum;
        for m in 0..months {
            for (i, p) in pockets.iter().enumerate() {
                cum += sched[i][m];
                vals[i] = (vals[i] + sched[i][m]) * p.expected_monthly_growth;
            }
            if (m + 1) % 12 == 0 {
                let y = (m + 1) / 12;
                for (v, p) in vals.iter_mut().zip(&pockets) {
                    *v *= step(p, y);
                }
                expected[y] = vals.iter().sum::<f64>() - debt_total(y);
                // Le capital remboursé chaque année est de l'épargne.
                contributed[y] = cum + debt_total(0) - debt_total(y);
            }
        }
    }

    // Monte-Carlo : totaux annuels, valeurs finales par enveloppe, et net d'impôts
    // calculé trajectoire par trajectoire.
    // La part gagnée par une nue-propriété n'est pas une plus-value : la base suit.
    let exit = |p: &Pocket, i: usize, value: f64| Exit {
        value,
        basis: p.basis * p.factor.get(years).copied().unwrap_or(1.0) + kind_contrib[i],
        held_years: p.age + years as f64,
        tmi: scenario.per_tmi,
        per_deducted: scenario.per_deducted,
        couple: scenario.couple,
    };
    let mut totals = vec![vec![0.0f64; paths]; years + 1];
    let mut finals = vec![vec![0.0f64; paths]; pockets.len()];
    let mut after_tax = vec![0.0f64; paths];
    let mut rng = Rng::new(0x7468_756e_6573 ^ scenario.horizon_years as u64);
    let mut vals = vec![0.0f64; pockets.len()];
    for path in 0..paths {
        for (v, p) in vals.iter_mut().zip(&pockets) {
            *v = p.start;
        }
        totals[0][path] = vals.iter().sum::<f64>() - debt_total(0);
        for m in 0..months {
            let market = rng.normal();
            for (i, p) in pockets.iter().enumerate() {
                let shock = if p.sigma > 0.0 {
                    let own = rng.normal();
                    p.loading * market + (1.0 - p.loading * p.loading).sqrt() * own
                } else {
                    0.0
                };
                vals[i] = (vals[i] + sched[i][m]) * (p.drift + p.sigma * shock).exp();
            }
            if (m + 1) % 12 == 0 {
                let y = (m + 1) / 12;
                for (v, p) in vals.iter_mut().zip(&pockets) {
                    *v *= step(p, y);
                }
                totals[y][path] = vals.iter().sum::<f64>() - debt_total(y);
            }
        }
        let tax: f64 = pockets
            .iter()
            .enumerate()
            .map(|(i, p)| exit_tax_cents(p.kind, exit(p, i, vals[i])))
            .sum();
        after_tax[path] = totals[years][path] - tax;
        for (i, v) in vals.iter().enumerate() {
            finals[i][path] = *v;
        }
    }

    // Probabilité d'atteindre l'objectif (euros d'aujourd'hui) à l'horizon, sur les trajectoires.
    let goal_probability = scenario.goal_cents.filter(|g| *g > 0).map(|goal| {
        let d = deflator(months);
        totals[years]
            .iter()
            .filter(|t| **t / d >= goal as f64)
            .count() as f64
            / paths as f64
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

    let by_kind: Vec<KindOutcome> = pockets
        .iter()
        .enumerate()
        .filter(|(i, p)| p.start != 0.0 || kind_contrib[*i] > 0.0)
        .map(|(i, p)| {
            let f = &mut finals[i];
            f.sort_by(f64::total_cmp);
            let median = percentile(f, 0.5);
            KindOutcome {
                kind: p.kind,
                start_cents: (p.start - p.debt[0]).round() as Cents,
                contributed_cents: kind_contrib[i].round() as Cents,
                median_cents: (median - p.debt[years]).round() as Cents,
                tax_cents: exit_tax_cents(p.kind, exit(p, i, median)).round() as Cents,
                net_return: p.net_return,
                annual_fee: p.fee,
                ceiling_year: ceiling_year[i],
                redirected_cents: redirected[i].round() as Cents,
            }
        })
        .fold(Vec::<KindOutcome>::new(), |mut acc, o| {
            // une poche démembrée rejoint la ligne de son type
            match acc.iter_mut().find(|a| a.kind == o.kind) {
                Some(a) => {
                    a.start_cents += o.start_cents;
                    a.contributed_cents += o.contributed_cents;
                    a.median_cents += o.median_cents;
                    a.tax_cents += o.tax_cents;
                    a.redirected_cents += o.redirected_cents;
                    a.ceiling_year = a.ceiling_year.or(o.ceiling_year);
                }
                None => acc.push(o),
            }
            acc
        });

    after_tax.sort_by(f64::total_cmp);
    let median_after_tax_nominal = percentile(&after_tax, 0.5);
    let final_deflator = deflator(months);

    let goal_year = scenario.goal_cents.filter(|g| *g > 0).and_then(|goal| {
        year_points
            .iter()
            .find(|p| p.real[2] >= goal)
            .map(|p| p.year)
    });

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
            inflation_custom: true,
            monthly: BTreeMap::new(),
            contribution_growth: 0.0,
            assumptions: BTreeMap::new(),
            goal_cents: None,
            per_tmi: 0.11,
            per_deducted: true,
            couple: false,
            overflow_kind: AccountKind::AssuranceVie,
            usufruct_end_age: DEFAULT_USUFRUCT_END_AGE,
        }
    }

    fn pos(kind: AccountKind, value: Cents) -> Position {
        Position::simple(kind, value)
    }

    fn exit(value: f64, basis: f64, held: f64) -> Exit {
        Exit {
            value,
            basis,
            held_years: held,
            tmi: 0.11,
            per_deducted: true,
            couple: false,
        }
    }

    #[test]
    fn riskless_savings_compound_exactly() {
        // Livret à 1,5 % sans volatilité : toutes les trajectoires sont identiques.
        let mut s = scenario(10);
        s.assumptions.insert(
            AccountKind::LivretA,
            Assumption {
                annual_return: 0.015,
                volatility: 0.0,
            },
        );
        let p = project(&[pos(AccountKind::LivretA, 10_000_00)], &s, 200);
        let last = &p.years[10];
        let expected = 10_000_00.0 * 1.015f64.powi(10);
        assert!(
            (last.nominal[2] as f64 - expected).abs() < 2.0,
            "{}",
            last.nominal[2]
        );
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
        assert_eq!(
            p.years[5].nominal[2], 7_326_12,
            "pas de rendement sur un compte courant"
        );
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
        let ps = [
            pos(AccountKind::Crypto, 5_000_00),
            pos(AccountKind::Pea, 20_000_00),
        ];
        assert_eq!(project(&ps, &s, 500), project(&ps, &s, 500));
    }

    #[test]
    fn exit_taxes_2026() {
        let t = |k, e| exit_tax_cents(k, e);
        assert_eq!(
            t(AccountKind::LivretA, exit(2_000_00.0, 1_000_00.0, 10.0)),
            0.0
        );
        // PEA : 18,6 % après 5 ans, flat tax avant
        assert!(
            (t(AccountKind::Pea, exit(20_000_00.0, 10_000_00.0, 6.0)) - 1_860_00.0).abs() < 1e-6
        );
        assert!(
            (t(AccountKind::Pea, exit(20_000_00.0, 10_000_00.0, 3.0)) - 3_140_00.0).abs() < 1e-6
        );
        assert!(
            (t(AccountKind::Cto, exit(20_000_00.0, 10_000_00.0, 1.0)) - 3_140_00.0).abs() < 1e-6
        );
        // AV après 8 ans : 17,2 % sur tout + 7,5 % au-delà de 4 600 €
        let av = t(
            AccountKind::AssuranceVie,
            exit(20_000_00.0, 10_000_00.0, 9.0),
        );
        assert!((av - (1_720_00.0 + 405_00.0)).abs() < 1e-6);
        // AV avant 8 ans : 12,8 % + 17,2 %
        let av = t(
            AccountKind::AssuranceVie,
            exit(20_000_00.0, 10_000_00.0, 2.0),
        );
        assert!((av - 3_000_00.0).abs() < 1e-6);
        // AV au-delà de 150 000 € de primes : 12,8 % sur la part correspondante
        let av = t(
            AccountKind::AssuranceVie,
            exit(400_000_00.0, 300_000_00.0, 10.0),
        );
        let gain = 100_000_00.0;
        let expected = gain * 0.172 + (gain - 4_600_00.0) * (0.075 * 0.5 + 0.128 * 0.5);
        assert!((av - expected).abs() < 1e-3);
        // PEL (depuis 2018) : 30 % ; livret bancaire : 31,4 %
        assert!((t(AccountKind::Pel, exit(11_000_00.0, 10_000_00.0, 4.0)) - 300_00.0).abs() < 1e-6);
        assert!(
            (t(
                AccountKind::AutreLivret,
                exit(11_000_00.0, 10_000_00.0, 4.0)
            ) - 314_00.0)
                .abs()
                < 1e-6
        );
        // PER : versements déduits au barème (TMI 11 %) + flat tax sur les gains
        let per = t(AccountKind::Per, exit(15_000_00.0, 10_000_00.0, 20.0));
        assert!((per - (1_100_00.0 + 1_570_00.0)).abs() < 1e-6);
        let mut e = exit(15_000_00.0, 10_000_00.0, 20.0);
        e.per_deducted = false;
        assert!((t(AccountKind::Per, e) - 1_570_00.0).abs() < 1e-6);
        // Or : forfait 11,5 % du prix ou plus-value abattue, le moins cher
        let gold = t(AccountKind::Metaux, exit(10_000_00.0, 9_000_00.0, 1.0));
        assert!((gold - 362_00.0).abs() < 1e-6);
        assert_eq!(t(AccountKind::Cto, exit(9_000_00.0, 10_000_00.0, 1.0)), 0.0);
    }

    #[test]
    fn abattement_assurance_vie_du_couple_et_sortie_de_scpi() {
        let t = exit_tax_cents;
        // Couple marié ou pacsé : 17,2 % sur tout + 7,5 % au-delà de 9 200 €
        let mut e = exit(20_000_00.0, 10_000_00.0, 9.0);
        e.couple = true;
        assert!((t(AccountKind::AssuranceVie, e) - (1_720_00.0 + 60_00.0)).abs() < 1e-6);
        // SCPI : 50 000 € investis, 60 000 € au bout de 6 ans ; abattements de
        // 6 % (impôt) et 1,65 % (prélèvements sociaux) : 19 % × 9 400 + 17,2 % × 9 835
        let scpi = t(AccountKind::Scpi, exit(60_000_00.0, 50_000_00.0, 6.0));
        assert!((scpi - (1_786_00.0 + 1_691_62.0)).abs() < 1_00.0, "{scpi}");
        assert_eq!(
            t(AccountKind::Scpi, exit(40_000_00.0, 50_000_00.0, 6.0)),
            0.0
        );
    }

    #[test]
    fn regulated_rates_follow_inflation() {
        let mut s = scenario(1);
        s.inflation = 0.02;
        assert!((assumption_for(AccountKind::LivretA, &s).annual_return - 0.017).abs() < 1e-9);
        assert!((assumption_for(AccountKind::Lep, &s).annual_return - 0.022).abs() < 1e-9);
        s.inflation = 0.0;
        assert!((assumption_for(AccountKind::LivretA, &s).annual_return - 0.005).abs() < 1e-9);
        s.assumptions.insert(
            AccountKind::LivretA,
            Assumption {
                annual_return: 0.03,
                volatility: 0.0,
            },
        );
        assert_eq!(assumption_for(AccountKind::LivretA, &s).annual_return, 0.03);
    }

    #[test]
    fn ceilings_redirect_contributions() {
        let mut s = scenario(2);
        s.monthly.insert(AccountKind::LivretA, 1_000_00);
        s.assumptions.insert(
            AccountKind::AssuranceVie,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        let p = project(&[pos(AccountKind::LivretA, 20_000_00)], &s, 10);
        let la = p
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::LivretA)
            .unwrap();
        // 2 950 € de place, puis tout part vers l'assurance vie
        assert_eq!(la.contributed_cents, 2_950_00);
        assert_eq!(la.ceiling_year, Some(1));
        assert_eq!(la.redirected_cents, 24_000_00 - 2_950_00);
        let av = p
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::AssuranceVie)
            .unwrap();
        assert_eq!(av.contributed_cents, 24_000_00 - 2_950_00);
    }

    #[test]
    fn fees_reduce_returns() {
        let mut s = scenario(10);
        s.assumptions.insert(
            AccountKind::AssuranceVie,
            Assumption {
                annual_return: 0.04,
                volatility: 0.0,
            },
        );
        let mut av = pos(AccountKind::AssuranceVie, 10_000_00);
        av.annual_fee = 0.01;
        let p = project(&[av], &s, 10);
        let expected = 10_000_00.0 * 1.03f64.powi(10);
        assert!((p.years[10].nominal[2] as f64 - expected).abs() < 2.0);
        assert!((p.by_kind[0].net_return - 0.03).abs() < 1e-9);
    }

    #[test]
    fn bare_ownership_grows_then_becomes_full() {
        let mut s = scenario(25);
        s.assumptions.insert(
            AccountKind::Immobilier,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        s.monthly.insert(AccountKind::Immobilier, 0);
        let mut maison = pos(AccountKind::Immobilier, 120_000_00); // 30 % de 400 000 €
        let mut by_year = vec![0.30; 26];
        for (y, v) in by_year.iter_mut().enumerate() {
            if y >= 3 {
                *v = 0.35;
            }
            if y >= 13 {
                *v = 0.40;
            }
        }
        maison.share_outlook = Some(crate::people::ShareOutlook {
            by_year,
            after_reunion: 0.5,
            usufructuary_age: Some(68.7),
        });
        let other = pos(AccountKind::Immobilier, 100_000_00);
        let pr = project(&[maison, other], &s, 50);
        let at = |y: usize| pr.years[y].expected_nominal;
        assert_eq!(at(0), 220_000_00);
        assert_eq!(at(3), 240_000_00); // 71 ans : 35 %
        assert_eq!(at(13), 260_000_00); // 81 ans : 40 %
        // décès supposé à 87 ans : dans 19 ans, pleine propriété (50 %)
        assert_eq!(at(18), 260_000_00);
        assert_eq!(at(19), 300_000_00);
        assert_eq!(pr.years[19].nominal[2], 300_000_00);
        // une seule ligne immobilier, et pas d'impôt sur la part gagnée
        assert_eq!(
            pr.by_kind
                .iter()
                .filter(|k| k.kind == AccountKind::Immobilier)
                .count(),
            1
        );
        let immo = pr
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::Immobilier)
            .unwrap();
        assert_eq!(immo.median_cents, 300_000_00);
        assert_eq!(immo.tax_cents, 0);
        // un scénario plus prudent : décès à 95 ans
        s.usufruct_end_age = 95;
        let pr = project(&[pr_pos()], &s, 10);
        assert_eq!(pr.years[19].expected_nominal, 160_000_00);
        assert_eq!(pr.years[25].expected_nominal, 160_000_00);
    }

    fn pr_pos() -> Position {
        let mut p = pos(AccountKind::Immobilier, 120_000_00);
        let by_year: Vec<f64> = (0..=25)
            .map(|y| if y >= 13 { 0.40 } else { 0.30 })
            .collect();
        p.share_outlook = Some(crate::people::ShareOutlook {
            by_year,
            after_reunion: 0.5,
            usufructuary_age: Some(68.7),
        });
        p
    }

    #[test]
    fn property_loan_is_repaid_over_time() {
        let mut s = scenario(2);
        s.assumptions.insert(
            AccountKind::Immobilier,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        let mut home = pos(AccountKind::Immobilier, 300_000_00);
        home.debt_by_year = vec![200_000_00, 190_000_00, 180_000_00];
        let p = project(&[home], &s, 10);
        assert_eq!(p.years[0].nominal[2], 100_000_00);
        assert_eq!(p.years[2].nominal[2], 120_000_00);
        // le capital remboursé compte comme de l'épargne
        assert_eq!(p.years[2].contributed, 120_000_00);
        assert_eq!(p.by_kind[0].median_cents, 120_000_00);
    }

    #[test]
    fn debts_are_kept() {
        let p = project(
            &[
                pos(AccountKind::Pea, 10_000_00),
                pos(AccountKind::Credit, -4_000_00),
            ],
            &scenario(1),
            10,
        );
        assert_eq!(p.years[0].nominal[2], 6_000_00);
    }

    #[test]
    fn after_tax_uses_invested_basis() {
        let mut s = scenario(1);
        s.assumptions.insert(
            AccountKind::Cto,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        let mut cto = pos(AccountKind::Cto, 15_000_00);
        cto.invested_cents = Some(10_000_00);
        let p = project(&[cto], &s, 10);
        // plus-value latente de 5 000 € taxée à 31,4 %
        assert_eq!(p.by_kind[0].tax_cents, 1_570_00);
        assert_eq!(p.median_after_tax_nominal, 15_000_00 - 1_570_00);
    }

    #[test]
    fn goal_probability_and_year() {
        let mut s = scenario(10);
        s.monthly.insert(AccountKind::Lep, 500_00);
        s.goal_cents = Some(30_000_00);
        let p = project(&[pos(AccountKind::CompteCourant, 10_000_00)], &s, 100);
        assert_eq!(p.goal_probability, Some(1.0));
        // 10 000 + 6 000/an (+ intérêts) : 30 000 € dépassés pendant la 4e année
        assert_eq!(p.goal_year, Some(4));
        s.goal_cents = Some(1_000_000_00);
        let p = project(&[pos(AccountKind::CompteCourant, 10_000_00)], &s, 100);
        assert_eq!((p.goal_probability, p.goal_year), (Some(0.0), None));
    }
}

#[cfg(test)]
mod pel_tests {
    use super::*;

    #[test]
    fn pel_rate_depends_on_opening_date() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(pel_rate(d("2020-05-01")), 0.01);
        assert_eq!(pel_rate(d("2023-06-01")), 0.02);
        assert_eq!(pel_rate(d("2024-03-01")), 0.0225);
        assert_eq!(pel_rate(d("2025-03-01")), 0.0175);
        assert_eq!(pel_rate(d("2026-02-01")), 0.02);
    }
}
