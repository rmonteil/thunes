//! Net worth projections: contributions, returns, inflation, taxation, and a
//! Monte Carlo simulation to measure uncertainty.
//!
//! Model:
//! - each wrapper type has a mean annual return and a volatility;
//! - each month, the value evolves according to a log-normal distribution, with a
//!   common "market" factor so that risky assets fall together;
//! - monthly contributions are added at the start of the month, and can be
//!   increased every year;
//! - at the horizon, the after-tax value if everything were withdrawn is
//!   estimated, under French taxation in force.
//!
//! Everything is in nominal euros; the "real" value is deflated by inflation.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents};
use crate::passive::rates;

/// Return assumptions for a wrapper type.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Assumption {
    /// Expected mean annual return (0.05 = 5%).
    pub annual_return: f64,
    /// Annual volatility (standard deviation, 0.15 = 15%).
    pub volatility: f64,
}

/// Default assumptions, conservative and editable. Returns before account fees
/// (fees entered in the indicators are deducted afterwards). Regulated livrets:
/// see [`default_assumption`], which uses the rate in force on a date.
pub fn base_assumption(kind: AccountKind) -> Assumption {
    let (r, v) = match kind {
        AccountKind::Pel => (rates::latest_pel_rate(), 0.0),
        AccountKind::OtherSavingsAccount => (rates::DEFAULT_OTHER_RATE, 0.0),
        AccountKind::Pea => (0.07, 0.16),
        AccountKind::PeaPme => (0.07, 0.20),
        AccountKind::Cto => (0.065, 0.16),
        AccountKind::LifeInsurance => (0.04, 0.07),
        AccountKind::Per => (0.055, 0.12),
        AccountKind::EmployeeSavings => (0.055, 0.14),
        // No income, no long-run reference: Thunes assumes no gain by itself.
        AccountKind::Crypto => (0.0, 0.50),
        AccountKind::RealEstate => (0.02, 0.06),
        AccountKind::Scpi => (0.035, 0.08),
        AccountKind::PreciousMetals => (0.04, 0.15),
        _ => (0.0, 0.0),
    };
    Assumption {
        annual_return: r,
        volatility: v,
    }
}

/// Default assumptions on a date: the livrets set by the State at their rate in
/// force that day (official-rates feed included), the others from [`base_assumption`].
pub fn default_assumption(kind: AccountKind, today: NaiveDate) -> Assumption {
    match kind {
        AccountKind::LivretA
        | AccountKind::Ldds
        | AccountKind::LivretJeune
        | AccountKind::Lep
        | AccountKind::Cel => Assumption {
            annual_return: rates::livret_rate(kind, today, None).0,
            volatility: 0.0,
        },
        _ => base_assumption(kind),
    }
}

/// Deterministic growth of each account up to a future date, at its expected mean
/// return net of fees, without new contributions: to value an estate later on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Growth {
    pub years: f64,
    /// Expected annual return net of fees, per account.
    pub rates: std::collections::HashMap<i64, f64>,
}

impl Growth {
    /// Value multiplier of an account at the horizon (1 when unknown or today).
    pub fn factor(&self, account_id: i64) -> f64 {
        if self.years <= 0.0 {
            return 1.0;
        }
        (1.0 + self.rates.get(&account_id).copied().unwrap_or(0.0)).powf(self.years)
    }
}

/// Expected annual return of an account, net of its fees: the rate entered on the
/// account or fixed at opening (bank savings, PEL), otherwise the default
/// assumption of its type.
pub fn expected_rate(
    kind: AccountKind,
    meta: Option<&crate::finance::profile::AccountMeta>,
    today: NaiveDate,
) -> f64 {
    own_rate(kind, meta, today).unwrap_or_else(|| default_assumption(kind, today).annual_return)
        - meta.and_then(|m| m.annual_fee).unwrap_or(0.0)
}

/// Rate proper to an account, the one « Revenus du patrimoine » uses: entered on
/// its sheet, or fixed when a PEL was opened (and lost once the plan has turned
/// into an ordinary savings account). `None`: the assumption of its type applies.
pub fn own_rate(
    kind: AccountKind,
    meta: Option<&crate::finance::profile::AccountMeta>,
    today: NaiveDate,
) -> Option<f64> {
    use crate::passive::rates::{RateSource, livret_rate};
    let m = meta?;
    let savings = matches!(
        kind,
        AccountKind::Pel | AccountKind::LivretJeune | AccountKind::OtherSavingsAccount
    );
    if !savings || (m.interest_rate.is_none() && m.opened_on.is_none()) {
        return None;
    }
    match livret_rate(kind, today, meta) {
        (r, RateSource::Entered | RateSource::AtOpening) => Some(r),
        (r, RateSource::Assumed) if kind == AccountKind::Pel => Some(r),
        _ => None,
    }
}

/// Gross annual return expected from an account: the assumption edited by the user
/// for its type, its own rate, otherwise the (indexed) default.
pub fn gross_return(
    kind: AccountKind,
    meta: Option<&crate::finance::profile::AccountMeta>,
    assumptions: &BTreeMap<AccountKind, Assumption>,
    inflation: f64,
    today: NaiveDate,
) -> f64 {
    assumptions
        .get(&kind)
        .map(|a| a.annual_return)
        .or_else(|| own_rate(kind, meta, today))
        .or_else(|| indexed_rate(kind, inflation))
        .unwrap_or_else(|| default_assumption(kind, today).annual_return)
}

/// Years before a PEL becomes an ordinary savings account, and the rate assumed
/// from then on: nothing for one opened before March 2011, or already expired.
pub fn pel_switch(
    meta: Option<&crate::finance::profile::AccountMeta>,
    today: NaiveDate,
) -> Option<(f64, f64)> {
    use crate::passive::rates::{DEFAULT_OTHER_RATE, pel_expired};
    let opened = meta?.opened_on?;
    let end = opened.checked_add_months(chrono::Months::new(180))?;
    (pel_expired(opened, end) && end > today)
        .then(|| ((end - today).num_days() as f64 / 365.25, DEFAULT_OTHER_RATE))
}

/// Livrets whose rate follows inflation (Banque de France formula) when the user
/// hasn't set it themselves.
fn indexed_rate(kind: AccountKind, inflation: f64) -> Option<f64> {
    // Simplified formula: inflation − 0.3 point (1.7% for 2%), floor 0.5%.
    let livret_a = (inflation - 0.003).max(0.005);
    match kind {
        AccountKind::LivretA | AccountKind::Ldds | AccountKind::LivretJeune => Some(livret_a),
        // LEP rule: Livret A + 0.5 point, at least inflation (the State may set more).
        AccountKind::Lep => Some((livret_a + 0.005).max(inflation)),
        AccountKind::Cel => Some(((livret_a * 2.0 / 3.0) * 400.0).round() / 400.0),
        _ => None,
    }
}

/// Assumption used for a scenario: the user's input, otherwise the (indexed) default.
pub fn assumption_for(kind: AccountKind, scenario: &Scenario) -> Assumption {
    if let Some(a) = scenario.assumptions.get(&kind) {
        return *a;
    }
    let mut a = base_assumption(kind);
    if let Some(r) = indexed_rate(kind, scenario.inflation) {
        a.annual_return = r;
    }
    a
}

/// Sensitivity to the common "market" factor (0 = independent, 1 = follows the market).
fn market_loading(kind: AccountKind) -> f64 {
    match kind {
        AccountKind::Pea | AccountKind::Cto => 0.9,
        AccountKind::PeaPme | AccountKind::Per | AccountKind::EmployeeSavings => 0.8,
        AccountKind::LifeInsurance => 0.7,
        AccountKind::Crypto => 0.5,
        AccountKind::Scpi => 0.3,
        AccountKind::RealEstate => 0.2,
        _ => 0.0,
    }
}

/// Deposit ceiling (excluding interest) beyond which contributions are redirected.
pub fn deposit_ceiling_cents(kind: AccountKind) -> Option<Cents> {
    crate::finance::ceiling_cents(kind)
}

/// What needs to be known about a wrapper when withdrawing everything.
#[derive(Debug, Clone, Copy, Default)]
pub struct Exit<'a> {
    /// Value withdrawn.
    pub value: f64,
    /// Contributions (tax basis).
    pub basis: f64,
    /// Age of the wrapper at withdrawal, in years.
    pub held_years: f64,
    /// Marginal tax bracket at withdrawal (PER).
    pub tmi: f64,
    /// PER contributions deducted from taxable income.
    pub per_deducted: bool,
    /// Married or PACS couple: life insurance allowance doubled (€9,200).
    pub couple: bool,
    /// Part of the life-insurance premiums paid before 27 September 2017.
    pub premiums_before_2017: f64,
    /// PER capital taken out in one go: it climbs the brackets of this scale.
    /// `None`: taken out in instalments, every euro taxed at `tmi`.
    pub lump_scale: Option<&'a LumpScale>,
}

/// Income-tax scale seen by a PER capital withdrawn in a single year: it is added
/// on top of the year's other income, assumed to sit in the middle of the
/// household's bracket.
#[derive(Debug, Clone, PartialEq)]
pub struct LumpScale {
    /// Upper bound of each bracket for the household, and its rate.
    brackets: Vec<(f64, f64)>,
    other_income: f64,
}

impl LumpScale {
    /// `indexation`: what the scale will have gained by then (it follows inflation).
    pub fn new(tax: &crate::rules::IncomeTax, parts: f64, tmi: f64, indexation: f64) -> Self {
        let brackets: Vec<(f64, f64)> = tax
            .brackets
            .iter()
            .map(|(upper, rate)| match *upper {
                Cents::MAX => (f64::INFINITY, *rate),
                u => (u as f64 * parts * indexation, *rate),
            })
            .collect();
        let i = brackets
            .iter()
            .rposition(|(_, rate)| *rate <= tmi + 1e-9)
            .unwrap_or(0);
        let lower = if i == 0 { 0.0 } else { brackets[i - 1].0 };
        let upper = brackets[i].0;
        Self {
            other_income: if upper.is_finite() {
                (lower + upper) / 2.0
            } else {
                lower
            },
            brackets,
        }
    }

    /// Income tax added by `amount` of extra taxable income.
    pub fn tax_on(&self, amount: f64) -> f64 {
        let (from, to) = (self.other_income, self.other_income + amount.max(0.0));
        let mut lower = 0.0;
        let mut tax = 0.0;
        for (upper, rate) in &self.brackets {
            tax += (to.min(*upper) - from.max(lower)).max(0.0) * rate;
            lower = *upper;
        }
        tax
    }
}

const PS_186: f64 = 0.186; // social levies (CSG raised in 2026)
const PS_172: f64 = 0.172; // life insurance, PEL, CEL: stay at 17.2%
const IR_FLAT: f64 = 0.128;
const PFU: f64 = IR_FLAT + PS_186; // 31.4%

/// Yearly income-tax allowance on the gains withdrawn from life-insurance
/// contracts older than 8 years, for all the contracts of a tax household (F22414).
pub fn life_insurance_allowance_cents(couple: bool) -> Cents {
    if couple { 9_200_00 } else { 4_600_00 }
}

/// Premiums whose gains keep the 7.5% rate (CGI art. 200 A, 1 B).
const LIFE_INSURANCE_LOW_RATE_PREMIUMS: f64 = 150_000_00.0;

/// Exit taxation if everything is withdrawn in one year.
pub fn exit_tax_cents(kind: AccountKind, e: Exit) -> f64 {
    let gain = e.value - e.basis;
    // PER: deducted contributions are added back at the income tax scale, even without a gain.
    let per_capital = if kind == AccountKind::Per && e.per_deducted {
        let flat = e.basis.max(0.0) * e.tmi;
        e.lump_scale
            .map_or(flat, |scale| scale.tax_on(e.basis).max(flat))
    } else {
        0.0
    };
    if gain <= 0.0 {
        return per_capital;
    }
    match kind {
        AccountKind::Pea | AccountKind::PeaPme => {
            if e.held_years >= 5.0 {
                gain * PS_186
            } else {
                gain * PFU
            }
        }
        AccountKind::Cto | AccountKind::Crypto | AccountKind::OtherSavingsAccount => {
            gain * PFU
        }
        AccountKind::Per => per_capital + gain * PFU,
        AccountKind::EmployeeSavings => gain * PS_186,
        // Plans opened since 2018: flat tax with levies at 17.2%.
        AccountKind::Pel | AccountKind::Cel => gain * (IR_FLAT + PS_172),
        AccountKind::LifeInsurance => {
            if e.held_years >= 8.0 {
                // 7.5% on the gains tied to the premiums paid before 27/09/2017 and
                // to the first €150,000 (older premiums use up that amount), 12.8%
                // on the rest. The allowance goes to the 7.5% share first.
                let share_low = if e.basis > 0.0 {
                    e.premiums_before_2017
                        .max(LIFE_INSURANCE_LOW_RATE_PREMIUMS)
                        .min(e.basis)
                        / e.basis
                } else {
                    1.0
                };
                let allowance = life_insurance_allowance_cents(e.couple) as f64;
                let low = gain * share_low;
                let high = gain - low;
                let left = (allowance - low).max(0.0);
                gain * PS_172
                    + (low - allowance).max(0.0) * 0.075
                    + (high - left).max(0.0) * IR_FLAT
            } else {
                gain * (IR_FLAT + PS_172)
            }
        }
        AccountKind::PreciousMetals => {
            // Flat tax of 11.5% of the price, or the capital gains regime (36.2%,
            // 5%/year allowance after 2 years) if more favourable.
            let abatement = ((e.held_years.floor() - 2.0) * 0.05).clamp(0.0, 1.0);
            (e.value * 0.115).min(gain * 0.362 * (1.0 - abatement))
        }
        // SCPI shares held directly: real estate capital gains (19% and 17.2%,
        // holding-period allowances).
        AccountKind::Scpi => {
            crate::realestate::gain_tax_cents(gain, e.held_years.max(0.0).floor() as u32)
        }
        // Regulated savings accounts exempt. A property of the vault is taxed by its
        // own [`crate::realestate::SaleTerms`], not here.
        _ => 0.0,
    }
}

/// User-defined scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub id: String,
    pub name: String,
    pub horizon_years: u32,
    /// Annual inflation (0.02 = 2%): the general assumption, set in Projections.
    /// Since v0.56, a scenario no longer keeps its own.
    pub inflation: f64,
    /// Former scenario-specific inflation (reset to false on load since v0.56).
    #[serde(default)]
    pub inflation_custom: bool,
    /// Monthly contributions per wrapper type, in cents.
    #[serde(default)]
    pub monthly: BTreeMap<AccountKind, Cents>,
    /// Annual increase of contributions (0.02 = +2%/year).
    #[serde(default)]
    pub contribution_growth: f64,
    /// Assumptions modified by the user.
    #[serde(default)]
    pub assumptions: BTreeMap<AccountKind, Assumption>,
    /// Net worth goal in today's euros, in cents.
    #[serde(default)]
    pub goal_cents: Option<Cents>,
    /// Marginal tax bracket on PER exit (0.11 = 11%).
    #[serde(default = "default_tmi")]
    pub per_tmi: f64,
    /// PER contributions deducted from income (the most common case).
    #[serde(default = "yes")]
    pub per_deducted: bool,
    /// Married or PACS household (life insurance allowance of €9,200): set by the
    /// app from the couple's status, not by the screen.
    #[serde(default)]
    pub couple: bool,
    /// Wrapper that receives contributions once a ceiling is reached.
    #[serde(default = "default_overflow")]
    pub overflow_kind: AccountKind,
    /// Assumed age at death of the usufructuary of a dismembered asset: the bare
    /// ownership then becomes full ownership.
    #[serde(default = "default_usufruct_end_age")]
    pub usufruct_end_age: u32,
}

/// Life expectancy at 65 in France (Insee 2023: 19.7 years for men, 23.4 for
/// women), rounded: death assumed around 87.
pub const DEFAULT_USUFRUCT_END_AGE: u32 = 87;
/// Past the assumed age, the usufructuary is still given a few more years.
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
    AccountKind::LifeInsurance
}

/// Starting position of an account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub kind: AccountKind,
    /// Current value (property: gross value, before the loan).
    pub value_cents: Cents,
    /// Known amount invested; otherwise the current value is used as the tax basis.
    pub invested_cents: Option<Cents>,
    /// Age of the account today, in years (PEA / life insurance taxation).
    #[serde(default)]
    pub age_years: Option<f64>,
    /// Life insurance: part of the amount invested paid in before 27 September 2017
    /// (gains taxed at 7.5% after 8 years whatever the amount).
    #[serde(default)]
    pub invested_before_2017_cents: Cents,
    /// Annual fees deducted from the return (0.0075 = 0.75%/year).
    #[serde(default)]
    pub annual_fee: f64,
    /// Outstanding principal of attached loans, at each anniversary (index 0 = today).
    #[serde(default)]
    pub debt_by_year: Vec<Cents>,
    /// Account-specific rate (PEL: fixed at opening), unless an assumption is entered in the scenario.
    #[serde(default)]
    pub fixed_rate: Option<f64>,
    /// Years after which that rate changes, and the next one (PEL at 15 years).
    #[serde(default)]
    pub next_rate: Option<(f64, f64)>,
    /// Deposits still allowed on this account; absent: ceiling minus amount invested.
    /// The ceiling is per holder, so it is counted account by account.
    #[serde(default)]
    pub room_cents: Option<Cents>,
    /// Property of the vault: how its sale would be taxed.
    #[serde(skip)]
    pub sale: Option<crate::realestate::SaleTerms>,
    /// Dismembered asset: evolution of the share held (bare ownership growing with
    /// the usufructuary's age, then full ownership on their death).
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
            invested_before_2017_cents: 0,
            annual_fee: 0.0,
            debt_by_year: vec![],
            fixed_rate: None,
            next_rate: None,
            room_cents: None,
            sale: None,
            share_outlook: None,
        }
    }

    /// Something to project: a value, or a debt to repay.
    fn counts(&self) -> bool {
        self.value_cents != 0 || self.debt_by_year.first().is_some_and(|d| *d != 0)
    }

    /// Years before the usufruct is assumed to end.
    fn reunion(&self, end_age: u32) -> Option<usize> {
        let age = self.share_outlook.as_ref()?.usufructuary_age?;
        Some((f64::from(end_age) - age).max(MIN_REMAINING_YEARS).ceil() as usize)
    }

    /// Room left under the deposit ceiling of this account.
    fn room(&self) -> Option<Cents> {
        let cap = deposit_ceiling_cents(self.kind)?;
        Some(
            self.room_cents
                .unwrap_or(cap - self.invested_cents.unwrap_or(self.value_cents))
                .max(0),
        )
    }

    /// Multiplier of the share held for each year (1 today).
    fn share_factors(&self, years: usize, end_age: u32) -> Option<Vec<f64>> {
        let o = self.share_outlook.as_ref()?;
        let now = *o.by_year.first()?;
        if now <= 0.0 {
            return None;
        }
        let reunion = self.reunion(end_age);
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
    /// Net worth percentiles 10, 25, 50, 75, 90, in nominal euros.
    pub nominal: [Cents; 5],
    /// Same percentiles in today's euros.
    pub real: [Cents; 5],
    /// "Average" path without randomness (expected returns).
    pub expected_nominal: Cents,
    pub expected_real: Cents,
    /// Cumulative starting net worth and contributions.
    pub contributed: Cents,
    /// The same in today's euros: the starting net worth as it is, each
    /// contribution deflated at its own date. Value − this = the real gain, which
    /// is negative when returns don't keep up with inflation.
    pub contributed_real: Cents,
    /// Median without the main residences (nominal and today's euros): what one
    /// can actually draw an income from.
    pub spendable_nominal: Cents,
    pub spendable_real: Cents,
    /// What fees cost by that year on the expected path: the same path without
    /// any fee, minus the expected value (nominal euros).
    pub fees_nominal: Cents,
    /// The same in today's euros.
    pub fees_real: Cents,
    /// What makes up the median that year, per wrapper (nominal euros): the detail
    /// shown when a year is clicked. The horizon year matches `by_kind`.
    pub kinds: Vec<KindYear>,
}

/// One wrapper in a given year of the projection (nominal euros).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KindYear {
    pub kind: AccountKind,
    /// Median value that year (net of the remaining loan for real estate).
    pub median_cents: Cents,
    /// Contributions made from today to that year.
    pub contributed_cents: Cents,
    /// Estimated tax on the median if everything were withdrawn that year.
    pub tax_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KindOutcome {
    pub kind: AccountKind,
    pub start_cents: Cents,
    pub contributed_cents: Cents,
    /// Median at the horizon, in nominal euros (net of the remaining loan for real estate).
    pub median_cents: Cents,
    /// Estimated tax on the median if everything is withdrawn.
    pub tax_cents: Cents,
    /// Annual return used, net of fees.
    pub net_return: f64,
    /// Annual fees deducted.
    pub annual_fee: f64,
    /// Year in which the deposit ceiling is reached, if it is.
    pub ceiling_year: Option<u32>,
    /// Contributions redirected to the overflow wrapper, in cents.
    pub redirected_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Projection {
    pub years: Vec<YearPoint>,
    pub by_kind: Vec<KindOutcome>,
    /// After-tax median at the horizon, in nominal and today's euros.
    pub median_after_tax_nominal: Cents,
    pub median_after_tax_real: Cents,
    /// Probability of reaching the goal (in today's euros) at the horizon.
    pub goal_probability: Option<f64>,
    /// First year in which the median (today's euros) exceeds the goal.
    pub goal_year: Option<u32>,
    pub paths: u32,
}

/// Deterministic pseudo-random generator (xoshiro256**): same inputs, same curves.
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

    /// Standard normal distribution (Box-Muller).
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

/// Median of values, the same as `percentile(sorted, 0.5)` without a full sort.
fn median_f32(v: &mut [f32]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let n = v.len();
    let lo_i = (n - 1) / 2;
    let (_, lo, rest) = v.select_nth_unstable_by(lo_i, f32::total_cmp);
    let lo = *lo as f64;
    if n % 2 == 1 {
        return lo;
    }
    let hi = rest.iter().copied().fold(f32::INFINITY, f32::min) as f64;
    (lo + hi) / 2.0
}

const PCTS: [f64; 5] = [0.10, 0.25, 0.50, 0.75, 0.90];

#[allow(clippy::needless_range_loop)] // month / wrapper indices shared across several arrays
pub fn project(positions: &[Position], scenario: &Scenario, paths: u32) -> Projection {
    let years = scenario.horizon_years.clamp(1, 60) as usize;
    let months = years * 12;
    let paths = paths.clamp(1, 20_000) as usize;

    // Wrappers to simulate: those held, those receiving contributions, and the
    // overflow wrapper if a ceiling can be reached.
    let funded = |k: &AccountKind| scenario.monthly.get(k).is_some_and(|c| *c > 0);
    let mut kinds: Vec<AccountKind> = positions
        .iter()
        .filter(|p| p.counts())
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
    // A dismembered asset has its own pocket: its share evolves independently. So
    // does a property, whose sale is taxed by its own history.
    let factors: Vec<Option<Vec<f64>>> = positions
        .iter()
        .map(|p| p.share_factors(years, scenario.usufruct_end_age))
        .collect();
    let mut groups: Vec<(AccountKind, Option<usize>)> = kinds.iter().map(|k| (*k, None)).collect();
    for (i, p) in positions.iter().enumerate() {
        if p.counts() && (factors[i].is_some() || p.sale.is_some()) {
            groups.push((p.kind, Some(i)));
        }
    }
    groups.sort();

    struct Pocket {
        kind: AccountKind,
        /// Share multiplier, per year; empty = constant.
        factor: Vec<f64>,
        /// Main pocket of the type (receives contributions).
        main: bool,
        start: f64,
        basis: f64,
        before_2017: f64,
        age: f64,
        fee: f64,
        net_return: f64,
        debt: Vec<f64>,
        /// Deposits still allowed (capped types).
        room: Option<f64>,
        sale: Option<(crate::realestate::SaleTerms, Option<usize>)>,
        /// Monthly log drift and expected growth, month by month when the rate of an
        /// account changes along the way (one entry otherwise).
        drift: Vec<f64>,
        growth: Vec<f64>,
        sigma: f64,
        loading: f64,
    }
    impl Pocket {
        fn at(v: &[f64], m: usize) -> f64 {
            v.get(m).or(v.last()).copied().unwrap_or(0.0)
        }
        fn exit_tax(&self, e: Exit, y: usize) -> f64 {
            match &self.sale {
                Some((s, reunion)) => {
                    s.tax_cents(e.value, y as u32, reunion.is_some_and(|r| y >= r))
                }
                None => exit_tax_cents(self.kind, e),
            }
        }
        fn main_residence(&self) -> bool {
            self.sale
                .as_ref()
                .is_some_and(|(s, _)| s.is_main_residence())
        }
    }
    let pockets: Vec<Pocket> = groups
        .iter()
        .map(|&(kind, own)| {
            let held: Vec<&Position> = positions
                .iter()
                .enumerate()
                .filter(|(i, p)| {
                    p.kind == kind
                        && p.counts()
                        && match own {
                            Some(o) => *i == o,
                            None => factors[*i].is_none() && p.sale.is_none(),
                        }
                })
                .map(|(_, p)| p)
                .collect();
            let start: f64 = held.iter().map(|p| p.value_cents as f64).sum();
            let basis: f64 = held
                .iter()
                .map(|p| p.invested_cents.unwrap_or(p.value_cents) as f64)
                .sum();
            let before_2017: f64 = held
                .iter()
                .map(|p| p.invested_before_2017_cents as f64)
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
            // Unknown age: assume the account was opened today (conservative).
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
            let own_rates = weight > 0.0 && !scenario.assumptions.contains_key(&kind);
            let net_at = |t: f64| {
                let gross = if own_rates {
                    weighted(&|p| match p.next_rate {
                        Some((from, rate)) if p.fixed_rate.is_some() && t >= from => rate,
                        _ => p.fixed_rate.unwrap_or(a.annual_return),
                    })
                } else {
                    a.annual_return
                };
                (gross - fee).max(-0.99)
            };
            let changes = own_rates && held.iter().any(|p| p.next_rate.is_some());
            let rates: Vec<f64> = (0..if changes { months } else { 1 })
                .map(|m| net_at(m as f64 / 12.0))
                .collect();
            let net_return = rates[0];
            let sigma_m = a.volatility / 12f64.sqrt();
            let room = deposit_ceiling_cents(kind).map(|cap| {
                if held.is_empty() {
                    cap as f64
                } else {
                    held.iter().filter_map(|p| p.room()).sum::<Cents>() as f64
                }
            });
            let sale = own.and_then(|o| {
                let p = &positions[o];
                Some((p.sale.clone()?, p.reunion(scenario.usufruct_end_age)))
            });
            Pocket {
                kind,
                factor: own.and_then(|o| factors[o].clone()).unwrap_or_default(),
                main: own.is_none(),
                start,
                basis,
                before_2017,
                age,
                fee,
                net_return,
                debt,
                room,
                sale,
                // Annual expectation = net return  =>  monthly log drift corrected for variance.
                drift: rates
                    .iter()
                    .map(|r| (1.0 + r).ln() / 12.0 - sigma_m * sigma_m / 2.0)
                    .collect(),
                growth: rates.iter().map(|r| (1.0 + r).powf(1.0 / 12.0)).collect(),
                sigma: sigma_m,
                loading: market_loading(kind),
            }
        })
        .collect();

    // Contribution schedule (deterministic), with ceilings applied: the excess goes
    // to the overflow wrapper.
    let growth = 1.0 + scenario.contribution_growth;
    let overflow = pockets
        .iter()
        .position(|p| p.main && p.kind == scenario.overflow_kind);
    // Share jump of a dismembered pocket when moving into year `y`.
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
        let mut room: Vec<Option<f64>> = pockets.iter().map(|p| p.room).collect();
        for m in 0..months {
            let mut spill = 0.0;
            for (i, p) in pockets.iter().enumerate() {
                let mut c = if p.main {
                    *scenario.monthly.get(&p.kind).unwrap_or(&0) as f64
                        * growth.powi((m / 12) as i32)
                } else {
                    0.0
                };
                if let (Some(left), true) = (room[i].as_mut(), Some(i) != overflow) {
                    let put = c.min(*left);
                    *left -= put;
                    if put < c {
                        ceiling_year[i].get_or_insert(m as u32 / 12 + 1);
                        redirected[i] += c - put;
                        spill += c - put;
                    }
                    c = put;
                }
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

    // Expected path and cumulative contributions (deterministic).
    let mut expected = vec![0.0f64; years + 1];
    let mut contributed = vec![0.0f64; years + 1];
    let mut contributed_real = vec![0.0f64; years + 1];
    {
        let mut vals: Vec<f64> = pockets.iter().map(|p| p.start).collect();
        let mut cum: f64 = vals.iter().sum::<f64>() - debt_total(0);
        expected[0] = cum;
        contributed[0] = cum;
        contributed_real[0] = cum;
        let mut cum_real = cum;
        for m in 0..months {
            for (i, p) in pockets.iter().enumerate() {
                cum += sched[i][m];
                cum_real += sched[i][m] / deflator(m);
                vals[i] = (vals[i] + sched[i][m]) * Pocket::at(&p.growth, m);
            }
            if (m + 1) % 12 == 0 {
                let y = (m + 1) / 12;
                for (v, p) in vals.iter_mut().zip(&pockets) {
                    *v *= step(p, y);
                }
                expected[y] = vals.iter().sum::<f64>() - debt_total(y);
                // Principal repaid each year counts as savings.
                contributed[y] = cum + debt_total(0) - debt_total(y);
                // repaid all along the year: deflated at its middle
                cum_real += (debt_total(y - 1) - debt_total(y)) / deflator(m + 1 - 6);
                contributed_real[y] = cum_real;
            }
        }
    }

    // The same expected path without any fee: the gap is what fees cost.
    let mut no_fees = vec![0.0f64; years + 1];
    {
        // Gross rate = net rate + fee, whatever the month.
        let growth = |p: &Pocket, m: usize| {
            let net = Pocket::at(&p.growth, m).powi(12);
            (net + p.fee).max(0.01).powf(1.0 / 12.0)
        };
        let mut vals: Vec<f64> = pockets.iter().map(|p| p.start).collect();
        no_fees[0] = vals.iter().sum::<f64>() - debt_total(0);
        for m in 0..months {
            for (i, v) in vals.iter_mut().enumerate() {
                *v = (*v + sched[i][m]) * growth(&pockets[i], m);
            }
            if (m + 1) % 12 == 0 {
                let y = (m + 1) / 12;
                for (v, p) in vals.iter_mut().zip(&pockets) {
                    *v *= step(p, y);
                }
                no_fees[y] = vals.iter().sum::<f64>() - debt_total(y);
            }
        }
    }

    // Monte Carlo: annual totals, final values per wrapper, and after-tax value
    // computed path by path.
    // The share gained by a bare ownership is not a capital gain: the basis follows.
    // Contributions made by the end of each year, per pocket.
    let contrib_by_year: Vec<Vec<f64>> = sched
        .iter()
        .map(|s| (0..=years).map(|y| s[..y * 12].iter().sum()).collect())
        .collect();
    // PER capital taken out in one go: the scale of that year, indexed on inflation.
    let scale = crate::rules::income_tax(crate::rules::latest_income_year());
    let lump_scales: Vec<LumpScale> = (0..=years)
        .map(|y| {
            let parts = if scenario.couple { 2.0 } else { 1.0 };
            LumpScale::new(&scale, parts, scenario.per_tmi, deflator(y * 12))
        })
        .collect();
    let exit_at = |p: &Pocket, i: usize, y: usize, value: f64| Exit {
        value,
        basis: p.basis * p.factor.get(y).copied().unwrap_or(1.0) + contrib_by_year[i][y],
        held_years: p.age + y as f64,
        tmi: scenario.per_tmi,
        per_deducted: scenario.per_deducted,
        couple: scenario.couple,
        premiums_before_2017: p.before_2017,
        lump_scale: Some(&lump_scales[y]),
    };
    let exit = |p: &Pocket, i: usize, value: f64| exit_at(p, i, years, value);
    let mut totals = vec![vec![0.0f64; paths]; years + 1];
    let mut finals = vec![vec![0.0f64; paths]; pockets.len()];
    // Each pocket's value at the end of each intermediate year, path by path
    // (f32 is plenty for a median and halves the memory).
    let mut yearly = vec![vec![vec![0.0f32; paths]; years]; pockets.len()];
    let mut after_tax = vec![0.0f64; paths];
    // Without the main residences, when there is one.
    let homes: Vec<usize> = (0..pockets.len())
        .filter(|&i| pockets[i].main_residence())
        .collect();
    let mut spendable = vec![vec![0.0f32; paths]; if homes.is_empty() { 0 } else { years + 1 }];
    let home_net = |vals: &[f64], y: usize| -> f64 {
        homes.iter().map(|&i| vals[i] - pockets[i].debt[y]).sum()
    };
    let mut rng = Rng::new(0x7468_756e_6573 ^ scenario.horizon_years as u64);
    let mut vals = vec![0.0f64; pockets.len()];
    for path in 0..paths {
        for (v, p) in vals.iter_mut().zip(&pockets) {
            *v = p.start;
        }
        totals[0][path] = vals.iter().sum::<f64>() - debt_total(0);
        if !homes.is_empty() {
            spendable[0][path] = (totals[0][path] - home_net(&vals, 0)) as f32;
        }
        for m in 0..months {
            let market = rng.normal();
            for (i, p) in pockets.iter().enumerate() {
                let shock = if p.sigma > 0.0 {
                    let own = rng.normal();
                    p.loading * market + (1.0 - p.loading * p.loading).sqrt() * own
                } else {
                    0.0
                };
                vals[i] =
                    (vals[i] + sched[i][m]) * (Pocket::at(&p.drift, m) + p.sigma * shock).exp();
            }
            if (m + 1) % 12 == 0 {
                let y = (m + 1) / 12;
                for (v, p) in vals.iter_mut().zip(&pockets) {
                    *v *= step(p, y);
                }
                totals[y][path] = vals.iter().sum::<f64>() - debt_total(y);
                if !homes.is_empty() {
                    spendable[y][path] = (totals[y][path] - home_net(&vals, y)) as f32;
                }
                if y < years {
                    for (i, v) in vals.iter().enumerate() {
                        yearly[i][y][path] = *v as f32;
                    }
                }
            }
        }
        let tax: f64 = pockets
            .iter()
            .enumerate()
            .map(|(i, p)| p.exit_tax(exit(p, i, vals[i]), years))
            .sum();
        after_tax[path] = totals[years][path] - tax;
        for (i, v) in vals.iter().enumerate() {
            finals[i][path] = *v;
        }
    }

    // Probability of reaching the goal (today's euros) at the horizon, across paths.
    let goal_probability = scenario.goal_cents.filter(|g| *g > 0).map(|goal| {
        let d = deflator(months);
        totals[years]
            .iter()
            .filter(|t| **t / d >= goal as f64)
            .count() as f64
            / paths as f64
    });

    // Median of each pocket at the horizon (paths sorted once, reused by `by_kind`).
    for f in finals.iter_mut() {
        f.sort_by(f64::total_cmp);
    }
    let shown: Vec<usize> = (0..pockets.len())
        .filter(|&i| pockets[i].start != 0.0 || pockets[i].debt[0] != 0.0 || kind_contrib[i] > 0.0)
        .collect();
    let kinds_at = |y: usize, yearly: &mut [Vec<Vec<f32>>]| -> Vec<KindYear> {
        let mut out: Vec<KindYear> = vec![];
        for &i in &shown {
            let p = &pockets[i];
            let median = if y == 0 {
                p.start
            } else if y == years {
                percentile(&finals[i], 0.5)
            } else {
                median_f32(&mut yearly[i][y])
            };
            let k = KindYear {
                kind: p.kind,
                median_cents: (median - p.debt[y]).round() as Cents,
                contributed_cents: contrib_by_year[i][y].round() as Cents,
                tax_cents: if y == 0 {
                    0
                } else {
                    p.exit_tax(exit_at(p, i, y, median), y).round() as Cents
                },
            };
            // a dismembered pocket joins the line of its type
            match out.iter_mut().find(|a| a.kind == k.kind) {
                Some(a) => {
                    a.median_cents += k.median_cents;
                    a.contributed_cents += k.contributed_cents;
                    a.tax_cents += k.tax_cents;
                }
                None => out.push(k),
            }
        }
        out
    };
    let year_kinds: Vec<Vec<KindYear>> = (0..=years).map(|y| kinds_at(y, &mut yearly)).collect();
    drop(yearly);

    let mut year_kinds = year_kinds.into_iter();
    let mut without_homes = |y: usize, sorted: &[f64]| match spendable.get_mut(y) {
        Some(v) => median_f32(v),
        None => percentile(sorted, 0.5),
    };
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
                contributed_real: contributed_real[y].round() as Cents,
                spendable_nominal: without_homes(y, &t).round() as Cents,
                spendable_real: (without_homes(y, &t) / d).round() as Cents,
                fees_nominal: (no_fees[y] - expected[y]).max(0.0).round() as Cents,
                fees_real: ((no_fees[y] - expected[y]).max(0.0) / d).round() as Cents,
                kinds: year_kinds.next().unwrap_or_default(),
            }
        })
        .collect();

    let by_kind: Vec<KindOutcome> = pockets
        .iter()
        .enumerate()
        .filter(|(i, _)| shown.contains(i))
        .map(|(i, p)| {
            let median = percentile(&finals[i], 0.5);
            KindOutcome {
                kind: p.kind,
                start_cents: (p.start - p.debt[0]).round() as Cents,
                contributed_cents: kind_contrib[i].round() as Cents,
                median_cents: (median - p.debt[years]).round() as Cents,
                tax_cents: p.exit_tax(exit(p, i, median), years).round() as Cents,
                net_return: p.net_return,
                annual_fee: p.fee,
                ceiling_year: ceiling_year[i],
                redirected_cents: redirected[i].round() as Cents,
            }
        })
        .fold(Vec::<KindOutcome>::new(), |mut acc, o| {
            // a dismembered pocket joins the line of its type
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
            overflow_kind: AccountKind::LifeInsurance,
            usufruct_end_age: DEFAULT_USUFRUCT_END_AGE,
        }
    }

    fn pos(kind: AccountKind, value: Cents) -> Position {
        Position::simple(kind, value)
    }

    #[test]
    fn each_year_details_its_wrappers_and_the_horizon_matches_by_kind() {
        let mut s = scenario(15);
        s.monthly.insert(AccountKind::Pea, 300_00);
        let ps = [
            pos(AccountKind::Pea, 20_000_00),
            pos(AccountKind::LivretA, 10_000_00),
        ];
        let p = project(&ps, &s, 1_000);
        assert_eq!(p.years.len(), 16);
        // Today: starting values, nothing contributed, no tax.
        let y0 = &p.years[0].kinds;
        let pea0 = y0.iter().find(|k| k.kind == AccountKind::Pea).unwrap();
        assert_eq!(pea0.median_cents, 20_000_00);
        assert_eq!((pea0.contributed_cents, pea0.tax_cents), (0, 0));
        // Year 5: five years of 300 € a month on the PEA, none on the Livret A.
        let y5 = &p.years[5].kinds;
        let pea5 = y5.iter().find(|k| k.kind == AccountKind::Pea).unwrap();
        assert_eq!(pea5.contributed_cents, 18_000_00);
        assert!(pea5.median_cents > 38_000_00);
        let la5 = y5.iter().find(|k| k.kind == AccountKind::LivretA).unwrap();
        assert_eq!((la5.contributed_cents, la5.tax_cents), (0, 0));
        // The sum of the wrappers' medians is close to the overall median
        // (not equal: a sum of medians isn't the median of sums).
        let sum: Cents = y5.iter().map(|k| k.median_cents).sum();
        let total = p.years[5].nominal[2];
        assert!((sum - total).abs() < total / 20, "{sum} vs {total}");
        // Horizon: the same figures as the detail by wrapper.
        for k in &p.by_kind {
            let y = p.years[15].kinds.iter().find(|x| x.kind == k.kind).unwrap();
            assert_eq!(
                (y.median_cents, y.contributed_cents, y.tax_cents),
                (k.median_cents, k.contributed_cents, k.tax_cents)
            );
        }
    }

    #[test]
    fn median_without_sorting_matches_the_percentile() {
        for n in [1usize, 2, 7, 10, 1_001] {
            let v: Vec<f64> = (0..n).map(|i| ((i * 7919) % 1_009) as f64).collect();
            let mut sorted = v.clone();
            sorted.sort_by(f64::total_cmp);
            let mut f: Vec<f32> = v.iter().map(|x| *x as f32).collect();
            assert_eq!(median_f32(&mut f), percentile(&sorted, 0.5), "n = {n}");
        }
    }

    fn exit(value: f64, basis: f64, held: f64) -> Exit<'static> {
        Exit {
            value,
            basis,
            held_years: held,
            tmi: 0.11,
            per_deducted: true,
            ..Default::default()
        }
    }

    #[test]
    fn riskless_savings_compound_exactly() {
        // Livret at 1.5% with no volatility: all paths are identical.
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
        s.monthly.insert(AccountKind::CurrentAccount, 100_00);
        s.inflation = 0.02;
        s.contribution_growth = 0.10;
        let p = project(&[], &s, 50);
        // 12×100 + 12×110 + 12×121 + 12×133.1 + 12×146.41 = €7,326.12
        assert_eq!(p.years[5].contributed, 7_326_12);
        assert_eq!(
            p.years[5].nominal[2], 7_326_12,
            "no return on a current account"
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
        // Median below the expectation (log-normal distribution), wide spread.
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
        // PEA: 18.6% after 5 years, flat tax before
        assert!(
            (t(AccountKind::Pea, exit(20_000_00.0, 10_000_00.0, 6.0)) - 1_860_00.0).abs() < 1e-6
        );
        assert!(
            (t(AccountKind::Pea, exit(20_000_00.0, 10_000_00.0, 3.0)) - 3_140_00.0).abs() < 1e-6
        );
        assert!(
            (t(AccountKind::Cto, exit(20_000_00.0, 10_000_00.0, 1.0)) - 3_140_00.0).abs() < 1e-6
        );
        // Life insurance after 8 years: 17.2% on everything + 7.5% above €4,600
        let av = t(
            AccountKind::LifeInsurance,
            exit(20_000_00.0, 10_000_00.0, 9.0),
        );
        assert!((av - (1_720_00.0 + 405_00.0)).abs() < 1e-6);
        // Life insurance before 8 years: 12.8% + 17.2%
        let av = t(
            AccountKind::LifeInsurance,
            exit(20_000_00.0, 10_000_00.0, 2.0),
        );
        assert!((av - 3_000_00.0).abs() < 1e-6);
        // Life insurance above €150,000 of premiums: 12.8% on the corresponding share
        let av = t(
            AccountKind::LifeInsurance,
            exit(400_000_00.0, 300_000_00.0, 10.0),
        );
        // 17,200 + (50,000 − 4,600) × 7.5% + 50,000 × 12.8%: allowance on the 7.5% share
        assert!((av - 27_005_00.0).abs() < 1e-3);
        // €200,000 of those premiums paid before 27/09/2017: two thirds of the gains at 7.5%
        let mut e = exit(400_000_00.0, 300_000_00.0, 10.0);
        e.premiums_before_2017 = 200_000_00.0;
        let (low, high) = (100_000_00.0 * 2.0 / 3.0, 100_000_00.0 / 3.0);
        let expected = 17_200_00.0 + (low - 4_600_00.0) * 0.075 + high * 0.128;
        assert!((t(AccountKind::LifeInsurance, e) - expected).abs() < 1e-3);
        // PEL (since 2018): 30%; bank savings account: 31.4%
        assert!((t(AccountKind::Pel, exit(11_000_00.0, 10_000_00.0, 4.0)) - 300_00.0).abs() < 1e-6);
        assert!(
            (t(
                AccountKind::OtherSavingsAccount,
                exit(11_000_00.0, 10_000_00.0, 4.0)
            ) - 314_00.0)
                .abs()
                < 1e-6
        );
        // PER: deducted contributions at the scale (11% bracket) + flat tax on gains
        let per = t(AccountKind::Per, exit(15_000_00.0, 10_000_00.0, 20.0));
        assert!((per - (1_100_00.0 + 1_570_00.0)).abs() < 1e-6);
        let mut e = exit(15_000_00.0, 10_000_00.0, 20.0);
        e.per_deducted = false;
        assert!((t(AccountKind::Per, e) - 1_570_00.0).abs() < 1e-6);
        // Gold: flat 11.5% of the price or reduced capital gain, whichever is cheaper
        let gold = t(
            AccountKind::PreciousMetals,
            exit(10_000_00.0, 9_000_00.0, 1.0),
        );
        assert!((gold - 362_00.0).abs() < 1e-6);
        assert_eq!(t(AccountKind::Cto, exit(9_000_00.0, 10_000_00.0, 1.0)), 0.0);
    }

    #[test]
    fn couple_life_insurance_allowance_and_scpi_exit() {
        let t = exit_tax_cents;
        // Married or PACS couple: 17.2% on everything + 7.5% above €9,200
        let mut e = exit(20_000_00.0, 10_000_00.0, 9.0);
        e.couple = true;
        assert!((t(AccountKind::LifeInsurance, e) - (1_720_00.0 + 60_00.0)).abs() < 1e-6);
        // SCPI: €50,000 invested, €60,000 after 6 years; allowances of 6% (income
        // tax) and 1.65% (social levies): 19% × 9,400 + 17.2% × 9,835
        let scpi = t(AccountKind::Scpi, exit(60_000_00.0, 50_000_00.0, 6.0));
        assert!((scpi - (1_786_00.0 + 1_691_62.0)).abs() < 1_00.0, "{scpi}");
        assert_eq!(
            t(AccountKind::Scpi, exit(40_000_00.0, 50_000_00.0, 6.0)),
            0.0
        );
    }

    /// A PER capital taken out in one go climbs the brackets.
    #[test]
    fn per_lump_sum_climbs_the_brackets() {
        let tax = crate::rules::income_tax(2025);
        let [b1, b2, b3, ..] = tax.brackets.map(|(u, _)| u as f64);
        let scale = LumpScale::new(&tax, 1.0, 0.11, 1.0);
        let start = (b1 + b2) / 2.0;
        // Small capital: stays in the 11% bracket.
        assert!((scale.tax_on(5_000_00.0) - 550_00.0).abs() < 1e-6);
        // €150,000: the rest of the 11% bracket, all of the 30% one, then 41%.
        let over = start + 150_000_00.0 - b3;
        let expected = (b2 - start) * 0.11 + (b3 - b2) * 0.30 + over * 0.41;
        assert!((scale.tax_on(150_000_00.0) - expected).abs() < 1e-6);
        let mut e = exit(150_000_00.0, 150_000_00.0, 20.0);
        assert!((exit_tax_cents(AccountKind::Per, e) - 16_500_00.0).abs() < 1e-6);
        e.lump_scale = Some(&scale);
        assert!((exit_tax_cents(AccountKind::Per, e) - expected).abs() < 1e-6);
        // Couple: twice as wide. Indexed scale: same share of a capital that grew as much.
        assert!(LumpScale::new(&tax, 2.0, 0.11, 1.0).tax_on(150_000_00.0) < expected);
        let indexed = LumpScale::new(&tax, 1.0, 0.11, 1.5).tax_on(225_000_00.0);
        assert!((indexed - expected * 1.5).abs() < 1e-3);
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
            AccountKind::LifeInsurance,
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
        // €2,950 of room, then everything goes to life insurance
        assert_eq!(la.contributed_cents, 2_950_00);
        assert_eq!(la.ceiling_year, Some(1));
        assert_eq!(la.redirected_cents, 24_000_00 - 2_950_00);
        let av = p
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::LifeInsurance)
            .unwrap();
        assert_eq!(av.contributed_cents, 24_000_00 - 2_950_00);
    }

    #[test]
    fn fees_reduce_returns() {
        let mut s = scenario(10);
        s.assumptions.insert(
            AccountKind::LifeInsurance,
            Assumption {
                annual_return: 0.04,
                volatility: 0.0,
            },
        );
        let mut av = pos(AccountKind::LifeInsurance, 10_000_00);
        av.annual_fee = 0.01;
        let p = project(&[av], &s, 10);
        let expected = 10_000_00.0 * 1.03f64.powi(10);
        assert!((p.years[10].nominal[2] as f64 - expected).abs() < 2.0);
        assert!((p.by_kind[0].net_return - 0.03).abs() < 1e-9);
        // Cost of the fees: 4 % without fees against 3 % with them.
        let cost = 10_000_00.0 * (1.04f64.powi(10) - 1.03f64.powi(10));
        assert!(
            (p.years[10].fees_nominal as f64 - cost).abs() < 2.0,
            "{}",
            p.years[10].fees_nominal
        );
        assert_eq!(p.years[0].fees_nominal, 0);
    }

    #[test]
    fn bare_ownership_grows_then_becomes_full() {
        let mut s = scenario(25);
        s.assumptions.insert(
            AccountKind::RealEstate,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        s.monthly.insert(AccountKind::RealEstate, 0);
        let mut house = pos(AccountKind::RealEstate, 120_000_00); // 30% of €400,000
        let mut by_year = vec![0.30; 26];
        for (y, v) in by_year.iter_mut().enumerate() {
            if y >= 3 {
                *v = 0.35;
            }
            if y >= 13 {
                *v = 0.40;
            }
        }
        house.share_outlook = Some(crate::people::ShareOutlook {
            by_year,
            after_reunion: 0.5,
            usufructuary_age: Some(68.7),
        });
        let other = pos(AccountKind::RealEstate, 100_000_00);
        let pr = project(&[house, other], &s, 50);
        let at = |y: usize| pr.years[y].expected_nominal;
        assert_eq!(at(0), 220_000_00);
        assert_eq!(at(3), 240_000_00); // 71 years old: 35%
        assert_eq!(at(13), 260_000_00); // 81 years old: 40%
        // death assumed at 87: in 19 years, full ownership (50%)
        assert_eq!(at(18), 260_000_00);
        assert_eq!(at(19), 300_000_00);
        assert_eq!(pr.years[19].nominal[2], 300_000_00);
        // a single real estate line, and no tax on the share gained
        assert_eq!(
            pr.by_kind
                .iter()
                .filter(|k| k.kind == AccountKind::RealEstate)
                .count(),
            1
        );
        let real_estate = pr
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::RealEstate)
            .unwrap();
        assert_eq!(real_estate.median_cents, 300_000_00);
        assert_eq!(real_estate.tax_cents, 0);
        // a more conservative scenario: death at 95
        s.usufruct_end_age = 95;
        let pr = project(&[pr_pos()], &s, 10);
        assert_eq!(pr.years[19].expected_nominal, 160_000_00);
        assert_eq!(pr.years[25].expected_nominal, 160_000_00);
    }

    fn pr_pos() -> Position {
        let mut p = pos(AccountKind::RealEstate, 120_000_00);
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
            AccountKind::RealEstate,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        let mut home = pos(AccountKind::RealEstate, 300_000_00);
        home.debt_by_year = vec![200_000_00, 190_000_00, 180_000_00];
        let p = project(&[home], &s, 10);
        assert_eq!(p.years[0].nominal[2], 100_000_00);
        assert_eq!(p.years[2].nominal[2], 120_000_00);
        // principal repaid counts as savings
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
        // €5,000 unrealized gain taxed at 31.4%
        assert_eq!(p.by_kind[0].tax_cents, 1_570_00);
        assert_eq!(p.median_after_tax_nominal, 15_000_00 - 1_570_00);
    }

    #[test]
    fn goal_probability_and_year() {
        let mut s = scenario(10);
        s.monthly.insert(AccountKind::Lep, 500_00);
        s.goal_cents = Some(30_000_00);
        let p = project(&[pos(AccountKind::CurrentAccount, 10_000_00)], &s, 100);
        assert_eq!(p.goal_probability, Some(1.0));
        // 10,000 + 6,000/year (+ interest): €30,000 exceeded during the 4th year
        assert_eq!(p.goal_year, Some(4));
        s.goal_cents = Some(1_000_000_00);
        let p = project(&[pos(AccountKind::CurrentAccount, 10_000_00)], &s, 100);
        assert_eq!((p.goal_probability, p.goal_year), (Some(0.0), None));
    }

    #[test]
    fn each_livret_has_its_own_ceiling() {
        // Audit of 2027-01-01, point 5: two Livrets A at €15,000, €500 a month.
        let mut s = scenario(10);
        s.monthly.insert(AccountKind::LivretA, 500_00);
        let two = [
            pos(AccountKind::LivretA, 15_000_00),
            pos(AccountKind::LivretA, 15_000_00),
        ];
        let p = project(&two, &s, 1);
        let la = p
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::LivretA)
            .unwrap();
        assert_eq!(la.contributed_cents, 15_900_00);
        assert_eq!(la.ceiling_year, Some(3));
        // One over the ceiling thanks to its interest doesn't eat the other's room.
        let uneven = [
            pos(AccountKind::LivretA, 25_000_00),
            pos(AccountKind::LivretA, 20_000_00),
        ];
        let p = project(&uneven, &s, 1);
        let la = p
            .by_kind
            .iter()
            .find(|k| k.kind == AccountKind::LivretA)
            .unwrap();
        assert_eq!(la.contributed_cents, 2_950_00);
    }

    #[test]
    fn real_gains_can_be_a_loss_of_purchasing_power() {
        // Point 7: €100,000 on a Livret A at 1.7 % for 20 years, 2 % inflation.
        let mut s = scenario(20);
        s.inflation = 0.02;
        let p = project(&[pos(AccountKind::LivretA, 100_000_00)], &s, 1);
        let y = &p.years[20];
        assert_eq!(y.contributed_real, 100_000_00);
        assert!((y.real[2] - 94_279_00).abs() < 1_00, "{}", y.real[2]);
        assert!((y.real[2] - y.contributed_real + 5_721_00).abs() < 1_00);
        // A contribution counts for what it is worth the day it is made.
        s.monthly.insert(AccountKind::LifeInsurance, 100_00);
        let p = project(&[pos(AccountKind::LivretA, 100_000_00)], &s, 1);
        let paid = p.years[20].contributed_real - 100_000_00;
        let expected: f64 = (0..240)
            .map(|m| 100.0 / 1.02f64.powf(m as f64 / 12.0))
            .sum();
        assert!(
            (paid as f64 / 100.0 - expected).abs() < 0.02,
            "{paid} {expected}"
        );
    }

    #[test]
    fn a_consumer_credit_is_paid_off_along_the_way() {
        // Point 16: €6,200 left, €320 a month.
        let mut credit = pos(AccountKind::Credit, 0);
        credit.debt_by_year = vec![6_200_00, 2_360_00, 0];
        let p = project(&[credit], &scenario(2), 1);
        let net: Vec<Cents> = p.years.iter().map(|y| y.nominal[2]).collect();
        assert_eq!(net, [-6_200_00, -2_360_00, 0]);
        assert_eq!(p.by_kind[0].start_cents, -6_200_00);
        // Repaying it is savings, not a gain.
        assert_eq!(p.years[2].contributed, 0);
    }

    #[test]
    fn a_pel_loses_its_rate_at_fifteen_years() {
        let mut pel = pos(AccountKind::Pel, 10_000_00);
        pel.fixed_rate = Some(0.025);
        pel.next_rate = Some((2.0, 0.01));
        let p = project(&[pel], &scenario(4), 1);
        let want = 10_000.0 * 1.025f64.powi(2) * 1.01f64.powi(2);
        assert!((p.years[4].nominal[2] as f64 / 100.0 - want).abs() < 0.05);
    }

    #[test]
    fn a_rented_property_is_taxed_like_on_its_page() {
        // Immobilier report, point B2.
        use crate::realestate::{SaleTerms, Seller, Usage};
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let property = crate::realestate::Property {
            account_id: 1,
            property_type: crate::realestate::PropertyType::Apartment,
            usage: Usage::Rental,
            address: String::new(),
            commune_code: String::new(),
            commune_name: String::new(),
            surface_m2: None,
            purchase_date: d("2024-01-01"),
            purchase_price_cents: 200_000_00,
            notary_fees_cents: 15_000_00,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 100.0,
            acquisition: Default::default(),
            loans: vec![],
        };
        let mut s = scenario(2);
        s.assumptions.insert(
            AccountKind::RealEstate,
            Assumption {
                annual_return: 0.0,
                volatility: 0.0,
            },
        );
        let mut p = pos(AccountKind::RealEstate, 305_000_00);
        p.annual_fee = 0.0;
        let terms = |shares: &[f64], usage| SaleTerms {
            property: crate::realestate::Property {
                usage,
                ..property.clone()
            },
            today: d("2027-01-01"),
            sellers: shares
                .iter()
                .map(|s| Seller {
                    share: *s,
                    value_share: *s,
                    price_share: *s,
                })
                .collect(),
        };
        let tax = |p: &Position, s: &Scenario| {
            project(std::slice::from_ref(p), s, 1).by_kind[0].tax_cents
        };
        p.sale = Some(terms(&[1.0], Usage::Rental));
        let page = crate::realestate::capital_gain(&property, 305_000_00, d("2029-01-01"));
        assert_eq!(tax(&p, &s), page.total_tax_cents);
        // Two owners: no surtax, €45,000 each.
        p.sale = Some(terms(&[0.5, 0.5], Usage::Rental));
        assert_eq!(tax(&p, &s), page.ir_cents + page.ps_cents);
        // Main residence: no tax, and not counted in what one can live on.
        p.sale = Some(terms(&[1.0], Usage::MainResidence));
        let r = project(&[p, pos(AccountKind::LivretA, 10_000_00)], &s, 1);
        assert_eq!(r.by_kind.iter().map(|k| k.tax_cents).sum::<Cents>(), 0);
        assert_eq!(r.years[0].spendable_nominal, 10_000_00);
        assert!(r.years[2].spendable_nominal < 11_000_00);
    }
}
