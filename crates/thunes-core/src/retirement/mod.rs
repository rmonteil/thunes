//! Mandatory state pension: what the person has already earned (info-retraite
//! career statement, payslips), what they will earn until they retire, and the
//! estimated pension depending on the retirement age.
//!
//! Everything is expressed in today's euros: past income is uprated with
//! inflation (like the revaluation coefficients applied to recorded wages),
//! future income is assumed stable in purchasing power.
//!
//! Schemes computed: régime général and aligned schemes (basic pension),
//! Agirc-Arrco (private-sector employees' supplementary pension), civil service
//! (basic). The others (self-employed supplementary schemes, Ircantec, special
//! schemes…) are entered from the statement. An official estimate (EIG,
//! info-retraite simulator) serves as a benchmark: the other retirement ages
//! are adjusted to it.

pub mod pdf;
pub mod rules;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;
use rules::*;

// ------------------------------------------------------------------ entered data

/// Employment status, which decides which schemes keep accruing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Private-sector employee: régime général + Agirc-Arrco.
    #[default]
    #[serde(rename = "salarie")]
    Employee,
    /// Tenured civil servant: civil service pension.
    #[serde(rename = "fonctionnaire")]
    CivilServant,
    /// Self-employed (craftsman, shopkeeper, micro-entrepreneur, liberal profession).
    #[serde(rename = "independant")]
    SelfEmployed,
    /// Regulated liberal profession (CNAVPL, Cipav): a points-based basic
    /// pension, not computed here; the amounts come from the official simulator.
    #[serde(rename = "profession_liberale")]
    Liberal,
    /// Not working (stay-at-home, unpaid unemployment…): no new entitlements.
    #[serde(rename = "sans_activite")]
    NotWorking,
    /// Already retired: the pension paid is known.
    #[serde(rename = "retraite")]
    Retired,
}

/// Income recorded with the basic scheme for one year (career statement).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YearIncome {
    pub year: i32,
    /// Gross income for the year, in euros of the time (cents).
    pub income_cents: Cents,
    /// Quarters credited that year (otherwise derived from income).
    #[serde(default)]
    pub quarters: Option<u32>,
}

/// Amount given by an official document (estimation indicative globale,
/// info-retraite simulator), for a retirement age.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfficialEstimate {
    /// Retirement age, in months (62 years and 9 months = 753).
    pub age_months: u32,
    /// Monthly amount, all schemes.
    pub monthly_cents: Cents,
    /// Gross amount (otherwise net of social contributions).
    #[serde(default)]
    pub gross: bool,
}

/// Pension from another scheme, entered from the statement (Ircantec,
/// self-employed supplementary, special scheme…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OtherPension {
    pub label: String,
    /// Gross monthly amount at full rate.
    pub monthly_gross_cents: Cents,
}

/// What we know about a person's pension (one per person, encrypted in the vault).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub person_id: i64,
    pub status: Status,
    /// Career statement date: its totals hold up to 31 December of the previous year.
    pub statement_date: Option<NaiveDate>,
    /// Quarters credited across all schemes, from the statement.
    pub quarters: Option<u32>,
    /// Income recorded with the basic scheme, year by year.
    pub incomes: Vec<YearIncome>,
    /// Agirc-Arrco points earned, from the statement.
    pub agirc_arrco_points: Option<f64>,
    pub other: Vec<OtherPension>,
    pub official: Vec<OfficialEstimate>,
    /// Year of first job (without a statement: career assumed continuous since).
    pub career_start_year: Option<i32>,
    /// Current gross annual income, for the years ahead (otherwise: payslips, then budget).
    pub annual_income_cents: Option<Cents>,
    /// Civil servant: gross monthly traitement indiciaire (index-based salary, excluding bonuses).
    pub civil_servant_monthly_cents: Option<Cents>,
    /// Age at which work stops, in months (otherwise: the retirement age).
    pub stop_age_months: Option<u32>,
    /// Chosen retirement age, in months (otherwise: the first full-rate age).
    pub claim_age_months: Option<u32>,
    /// Children had or raised (otherwise: the household's children).
    pub children: Option<u32>,
    /// Quarters granted for children, already included in `quarters`.
    pub child_quarters: Option<u32>,
    /// Quarters actually paid for (cotisés), among `quarters`: they decide the
    /// increase of the minimum contributif.
    pub contributed_quarters: Option<u32>,
    /// Quarters in the current scheme, among `quarters`, when the career went
    /// through several schemes: each one pays for its own.
    pub scheme_quarters: Option<u32>,
    /// Already retired: net monthly pension paid today, all schemes.
    /// Legacy input, kept as a fallback: the pension is read from the budget
    /// (the person's "Pension, retraite" line), single source of truth.
    pub current_pension_cents: Option<Cents>,
    /// The status has been chosen (answer to "Touches-tu déjà ta retraite ?"
    /// or picked from the list): we don't ask the question again.
    pub status_confirmed: bool,
    pub note: String,
}

impl Record {
    pub fn is_empty(&self) -> bool {
        Record {
            person_id: self.person_id,
            ..Record::default()
        } == *self
    }
}

/// What Thunes knows otherwise, useful for the estimate.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub birth: Option<NaiveDate>,
    pub today: NaiveDate,
    /// Payslip gross per year: (total in cents, number of months).
    pub payslip_years: BTreeMap<i32, (Cents, u32)>,
    /// Annual gross of the last 12 months of payslips (annualised), if there are at least 3.
    pub payslip_trailing_gross: Option<Cents>,
    /// Monthly net salary paid, from the budget (fallback without payslips).
    pub budget_net_monthly: Option<Cents>,
    /// Monthly net pension paid, from the budget (the person's "Pension, retraite"
    /// lines): a retiree's pension, entered only once.
    pub budget_pension_monthly: Option<Cents>,
    /// Children in the household.
    pub children: u32,
    /// Assumed inflation for years not yet published.
    pub inflation: f64,
    /// Married or PACS: gross annual pension of the spouse, when known. Both
    /// pensions and two shares then decide the CSG rate; otherwise one share
    /// and the person's own pension.
    pub spouse_pension_annual: Option<Cents>,
}

// ------------------------------------------------------------------ results

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Official estimate reused or used as benchmark.
    #[serde(rename = "officielle")]
    Official,
    /// Career statement filled in.
    #[serde(rename = "releve")]
    Statement,
    /// Payslips or assumed career: order of magnitude.
    #[serde(rename = "approximative")]
    Approximate,
}

/// Pension for a retirement age.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Claim {
    pub age_months: u32,
    pub date: NaiveDate,
    /// Quarters at retirement, all schemes.
    pub quarters: u32,
    /// Quarters missing for the full rate (décote, early-retirement penalty), at most 20.
    pub decote_quarters: u32,
    /// Surcote (late-retirement bonus) quarters.
    pub surcote_quarters: u32,
    pub full_rate: bool,
    /// Gross monthly amounts, today's euros.
    pub base_gross_cents: Cents,
    pub complementary_gross_cents: Cents,
    pub other_gross_cents: Cents,
    pub gross_cents: Cents,
    /// Net of social contributions, before income tax.
    pub net_cents: Cents,
    /// CSG, CRDS and Casa rate applied to the basic pension.
    pub social_rate: f64,
    /// Raised to the minimum contributif or minimum garanti.
    pub minimum: bool,
    /// Amount taken as-is from an official estimate.
    pub official: bool,
}

/// A piece of data that would improve the estimate, and where to enter it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Missing {
    pub field: &'static str,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    pub person_id: i64,
    pub legal_age_months: u32,
    pub required_quarters: u32,
    /// Quarters earned to date (end of last year + payslips since).
    pub quarters_now: u32,
    /// Where the quarters come from: "relevé" (statement), "bulletins" (payslips), "supposés" (assumed).
    pub quarters_source: &'static str,
    /// Average annual salary of the 25 best years (capped), today's euros.
    pub average_income_cents: Cents,
    pub years_counted: u32,
    pub agirc_arrco_points_now: Option<f64>,
    /// Gross annual income used for the years ahead, and its source.
    pub future_income_cents: Option<Cents>,
    pub future_income_source: &'static str,
    /// Age at which work stops, as used.
    pub stop_age_months: u32,
    /// First age at which the full rate is reached by working until then.
    pub full_rate_age_months: u32,
    /// Possible retirements (legal age, every year up to 67, full rate).
    pub claims: Vec<Claim>,
    /// Retirement used for projections.
    pub chosen: Claim,
    /// Net pension ÷ current net salary.
    pub replacement_rate: Option<f64>,
    /// Adjustment factor from the official estimate (1 = none).
    pub calibration: Option<f64>,
    pub confidence: Confidence,
    pub notes: Vec<String>,
    pub missing: Vec<Missing>,
    pub already_retired: bool,
    /// Retiree: where the pension paid comes from.
    pub pension_source: PensionSource,
}

/// Where an already-retired person's pension comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PensionSource {
    /// Not retired yet.
    #[default]
    #[serde(rename = "aucune")]
    NotRetired,
    /// "Pension, retraite" budget line (single source of truth).
    Budget,
    /// Legacy input from the Retraite page, to be moved into the budget.
    #[serde(rename = "saisie")]
    Entered,
    /// Retired with no known amount.
    #[serde(rename = "inconnue")]
    Unknown,
}

// ------------------------------------------------------------------ computation

fn add_months(d: NaiveDate, m: u32) -> NaiveDate {
    d.checked_add_months(Months::new(m)).unwrap_or(d)
}

fn months_between(a: NaiveDate, b: NaiveDate) -> i64 {
    (b.year() - a.year()) as i64 * 12 + b.month() as i64
        - a.month() as i64
        - i64::from(b.day() < a.day())
}

/// Calendar quarters since year 0: two dates of the same quarter share it.
fn quarter_index(d: NaiveDate) -> i64 {
    d.year() as i64 * 4 + d.month0() as i64 / 3
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

/// Uprates an amount from year `year` into today's euros.
fn revalue(cents: f64, year: i32, today: NaiveDate, inflation: f64) -> f64 {
    (year..today.year()).fold(cents, |v, y| {
        v * (1.0 + crate::salary::inflation_of(y, inflation).0)
    })
}

/// Quarters credited by a year's income, given the income of one quarter.
fn quarters_for(income: f64, quarter: f64) -> u32 {
    if income <= 0.0 {
        return 0;
    }
    ((income / quarter).floor() as u32).min(4)
}

/// CSG rate of a pension: the household's reference income once retired, from
/// pensions only (10% allowance, deductible CSG removed).
fn rate_for(gross_annual: f64, ctx: &Context) -> crate::rules::PensionRate {
    let (pensions, parts) = match ctx.spouse_pension_annual {
        Some(s) => (vec![c(gross_annual), s], 2.0),
        None => (vec![c(gross_annual)], 1.0),
    };
    let year = ctx.today.year() - 1;
    let limits = crate::rules::pension_rate_limits(parts);
    // Lowest rate consistent with the income it leads to.
    crate::rules::PENSION_RATES
        .iter()
        .zip(limits)
        .find(|(r, limit)| {
            let taxable: Vec<Cents> = pensions
                .iter()
                .map(|p| c(*p as f64 * (1.0 - r.deductible)))
                .collect();
            crate::salary::tax::taxable_from_pensions(&taxable, year) <= *limit
        })
        .map_or(crate::rules::PENSION_RATES[3], |(r, _)| *r)
}

/// Net of social contributions of monthly gross amounts (basic schemes,
/// supplementary), and the rate used.
fn net_of(base: f64, complementary: f64, ctx: &Context) -> (f64, f64) {
    let r = rate_for((base + complementary) * 12.0, ctx);
    (
        base * (1.0 - r.social) + complementary * (1.0 - r.social - r.supplementary),
        r.social,
    )
}

fn points_for(income: f64, pass_value: f64) -> f64 {
    let t1 = income.min(pass_value).max(0.0);
    let t2 = (income.min(pass_value * AGIRC_ARRCO_T2_CEILING_PASS) - pass_value).max(0.0);
    (t1 * AGIRC_ARRCO_RATE_T1 + t2 * AGIRC_ARRCO_RATE_T2) / 100.0 / AGIRC_ARRCO_POINT_PRICE
}

/// One career year, in today's euros.
#[derive(Debug, Clone, Copy)]
struct Year {
    /// Income capped at the PASS (annual social security ceiling).
    capped: f64,
    /// Agirc-Arrco points of the year's whole income.
    points: f64,
    quarters: u32,
}

/// Past career, frozen (everything before 1 January of this year).
struct Past {
    years: BTreeMap<i32, Year>,
    quarters: u32,
    quarters_source: &'static str,
    /// Quarters actually paid for, and whether the count was entered.
    contributed: u32,
    /// Quarters that count for the pension of the current scheme.
    scheme: u32,
    points: Option<f64>,
}

fn past(rec: &Record, ctx: &Context) -> Past {
    let today = ctx.today;
    let this_year = today.year();
    let statement_year = rec.statement_date.map_or(this_year, |d| d.year());
    let mut nominal: BTreeMap<i32, (f64, Option<u32>)> = BTreeMap::new();
    for y in &rec.incomes {
        if y.year < this_year {
            let e = nominal.entry(y.year).or_insert((0.0, None));
            e.0 += y.income_cents as f64;
            if let Some(q) = y.quarters {
                e.1 = Some((e.1.unwrap_or(0) + q).min(4));
            }
        }
    }
    let from_statement: Vec<i32> = nominal.keys().copied().collect();
    // Payslips fill in the years the statement doesn't cover.
    for (y, (gross, _)) in &ctx.payslip_years {
        if *y < this_year && !nominal.contains_key(y) {
            nominal.insert(*y, (*gross as f64, None));
        }
    }
    // Career assumed continuous since the first job, at the level of the first known year.
    if let Some(start) = rec.career_start_year {
        let first_known = nominal.keys().next().copied();
        let fill_until = first_known.unwrap_or(this_year);
        let level_real = first_known
            .map(|y| revalue(nominal[&y].0, y, today, ctx.inflation))
            .or_else(|| future_income(rec, ctx).0.map(|x| x as f64));
        if let Some(level) = level_real {
            for y in start..fill_until {
                if y < this_year {
                    // Income of the time equivalent to the same purchasing power.
                    let back = revalue(1.0, y, today, ctx.inflation);
                    nominal.entry(y).or_insert((level / back, Some(4)));
                }
            }
        }
    }
    let years: BTreeMap<i32, Year> = nominal
        .iter()
        .map(|(y, (income, q))| {
            let p = pass(*y) as f64;
            let capped = revalue(income.min(p), *y, today, ctx.inflation);
            // 2026 on: the year's own ceiling and the known purchase price.
            // Before: uprated income, today's ceiling (order of magnitude).
            let points = if *y >= 2026 {
                points_for(*income, p)
            } else {
                points_for(
                    revalue(*income, *y, today, ctx.inflation),
                    pass(this_year) as f64,
                )
            };
            (
                *y,
                Year {
                    capped,
                    points,
                    quarters: q.unwrap_or_else(|| quarters_for(*income, quarter_income(*y))),
                },
            )
        })
        .collect();
    // Quarters: the statement (up to the end of the year before its date), then the following years.
    let (quarters, source) = match rec.quarters {
        Some(q) => (
            q + years
                .range(statement_year..this_year)
                .map(|(_, y)| y.quarters)
                .sum::<u32>(),
            "relevé",
        ),
        None => (
            years.values().map(|y| y.quarters).sum(),
            if from_statement.is_empty() && rec.career_start_year.is_some() {
                "supposés"
            } else if from_statement.is_empty() {
                "bulletins"
            } else {
                "relevé"
            },
        ),
    };
    let salaried = rec.status == Status::Employee || rec.status == Status::Retired;
    let points = match rec.agirc_arrco_points {
        Some(p) => Some(
            p + years
                .range(statement_year..this_year)
                .map(|(_, y)| y.points)
                .sum::<f64>(),
        ),
        None if salaried && !years.is_empty() => {
            Some(years.values().map(|y| y.points).sum())
        }
        None => None,
    };
    let since_statement = || {
        years
            .range(statement_year..this_year)
            .map(|(_, y)| y.quarters)
            .sum::<u32>()
    };
    // Paid quarters: entered, else those the recorded income pays for (a
    // statement year may hold unemployment or sick leave), else all but the
    // children's.
    let without_children = quarters.saturating_sub(rec.child_quarters.unwrap_or(0));
    let contributed = match rec.contributed_quarters {
        Some(q) => q + since_statement(),
        None if !rec.incomes.is_empty() => nominal
            .iter()
            .map(|(y, (income, _))| quarters_for(*income, quarter_income(*y)))
            .sum::<u32>(),
        None => without_children,
    }
    .min(without_children);
    let scheme = rec
        .scheme_quarters
        .map_or(quarters, |q| (q + since_statement()).min(quarters));
    Past {
        contributed,
        scheme,
        years,
        quarters,
        quarters_source: source,
        points,
    }
}

/// Gross annual income for the years ahead (today's euros) and its source.
fn future_income(rec: &Record, ctx: &Context) -> (Option<Cents>, &'static str) {
    if matches!(rec.status, Status::NotWorking | Status::Retired) {
        return (None, "aucun");
    }
    if rec.status == Status::CivilServant
        && let Some(t) = rec.civil_servant_monthly_cents
    {
        // The traitement indiciaire counts for quarters; bonuses come on top (RAFP, not estimated).
        return (
            Some(rec.annual_income_cents.unwrap_or(t * 12)),
            "traitement",
        );
    }
    if let Some(x) = rec.annual_income_cents {
        return (Some(x), "saisi");
    }
    if rec.status == Status::Employee {
        if let Some(x) = ctx.payslip_trailing_gross {
            return (Some(x), "bulletins");
        }
        if let Some(n) = ctx.budget_net_monthly.filter(|n| *n > 0) {
            return (Some(c(n as f64 * 12.0 / NET_TO_GROSS)), "budget");
        }
    }
    (None, "inconnu")
}

/// Entitlements accrued until work stops.
struct Accrual {
    quarters: u32,
    /// Quarters accrued from now on (all of them paid for, in the current scheme).
    added: u32,
    /// Capped annual incomes (today's euros), past and future.
    capped: Vec<f64>,
    points: Option<f64>,
    /// Date on which the required duration is reached, if it is.
    reach_required: Option<NaiveDate>,
}

fn accrue(
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    stop: NaiveDate,
    claim: NaiveDate,
    required: u32,
) -> Accrual {
    let today = ctx.today;
    let this_year = today.year();
    let now_pass = pass(this_year) as f64;
    let quarter = quarter_income(this_year);
    let mut quarters = past.quarters;
    let mut capped: Vec<f64> = past.years.values().map(|y| y.capped).collect();
    let mut points = past.points;
    let mut reach =
        (quarters >= required).then_some(NaiveDate::from_ymd_opt(this_year, 1, 1).unwrap_or(today));
    if let Some(income) = future.filter(|x| *x > 0.0) {
        let mut y = this_year;
        loop {
            let start = NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or(today);
            let months = months_between(start, stop).clamp(0, 12) as u32;
            if months == 0 {
                break;
            }
            let earned = income * months as f64 / 12.0;
            // Year of the retirement: only whole calendar quarters count, and its
            // income is left out of the average (service-public F1761, F21552).
            let leaving = months < 12 && y == claim.year();
            let q = if leaving {
                quarters_for(earned, quarter).min(months / 3)
            } else {
                quarters_for(earned, quarter)
            };
            if reach.is_none() && quarters + q >= required && q > 0 {
                // A quarter is credited once the year's cumulative income reaches the
                // threshold; the surcote then counts whole calendar quarters.
                let needed = required - quarters;
                let month = ((needed as f64 * quarter / (income / 12.0)).ceil() as u32)
                    .max(needed * 3)
                    .div_ceil(3)
                    * 3;
                reach = Some(add_months(start, month.min(12)));
            }
            quarters += q;
            if !leaving {
                capped.push(earned.min(now_pass * months as f64 / 12.0).min(now_pass));
            }
            if rec.status == Status::Employee {
                *points.get_or_insert(0.0) += points_for(earned, now_pass * months as f64 / 12.0);
            }
            if months < 12 {
                break;
            }
            y += 1;
            if y > this_year + 60 {
                break;
            }
        }
    }
    Accrual {
        added: quarters - past.quarters,
        quarters,
        capped,
        points,
        reach_required: reach,
    }
}

fn average_best(capped: &[f64], years: usize) -> (f64, u32) {
    let mut v: Vec<f64> = capped.iter().copied().filter(|x| *x > 0.0).collect();
    v.sort_by(|a, b| b.total_cmp(a));
    v.truncate(years);
    if v.is_empty() {
        (0.0, 0)
    } else {
        (v.iter().sum::<f64>() / v.len() as f64, v.len() as u32)
    }
}

/// Pension for retiring at `claim_age` after stopping work at `stop_age` (ages in months).
fn claim_at(
    birth: NaiveDate,
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    claim_age: u32,
    stop_age: u32,
) -> Claim {
    let (legal, required) = generation(birth);
    let claim_date = add_months(birth, claim_age);
    let stop_date = add_months(birth, stop_age.min(claim_age)).max(ctx.today);
    let acc = accrue(past, future, rec, ctx, stop_date, claim_date, required);
    let to_67 = FULL_RATE_AGE_MONTHS.saturating_sub(claim_age).div_ceil(3);
    let decote = required.saturating_sub(acc.quarters).min(to_67).min(20);
    // Surcote: whole calendar quarters worked after the quarter of the legal age
    // and once the required duration is reached (service-public F19643).
    let working = future.is_some_and(|x| x > 0.0);
    let legal_date = add_months(birth, legal);
    let this_year = quarter_index(NaiveDate::from_ymd_opt(ctx.today.year(), 1, 1).unwrap_or(ctx.today));
    let until = quarter_index(stop_date);
    let surcote = match acc.reach_required {
        Some(r) if working => {
            let first = quarter_index(legal_date) + 1;
            let ahead = (until - first.max(quarter_index(r)).max(this_year)).max(0) as u32;
            // Before this year: the quarters beyond the required duration, as far
            // as they were worked after the legal age.
            let beyond = past.quarters.saturating_sub(required);
            let behind = (this_year.min(until) - first).max(0) as u32;
            ahead + beyond.min(behind)
        }
        _ => 0,
    };
    // Parental surcote: the four quarters up to the one of the legal age.
    let child_quarters = rec.child_quarters.unwrap_or(0);
    let parental = match acc.reach_required {
        Some(r) if working && child_quarters > 0 && birth >= parental_surcote_from() => {
            let last = quarter_index(legal_date);
            let first = (last - 3).max(quarter_index(r)).max(this_year);
            ((until.min(last + 1) - first).max(0) as u32).min(PARENTAL_SURCOTE_MAX_QUARTERS)
        }
        _ => 0,
    };
    let surcote = surcote + parental;
    let surcote_factor = SURCOTE_PER_QUARTER * surcote as f64;
    let children = rec.children.unwrap_or(ctx.children);
    let bonus = if children >= 3 {
        1.0 + CHILDREN_BONUS
    } else {
        1.0
    };
    let scheme_quarters = (past.scheme + acc.added).min(acc.quarters);
    let prorata = (scheme_quarters.min(required) as f64) / required as f64;
    let now_pass = pass(ctx.today.year()) as f64;
    let other: f64 = rec.other.iter().map(|o| o.monthly_gross_cents as f64).sum();
    // Agirc-Arrco: early-retirement coefficient without full rate (1% per missing quarter
    // for the first 12, then 1.25%, i.e. 22% at most).
    let aa_coef = 1.0 - (decote.min(12) as f64 * 0.01 + decote.saturating_sub(12) as f64 * 0.0125);
    let compl =
        acc.points.unwrap_or(0.0) * AGIRC_ARRCO_POINT_VALUE * 100.0 * aa_coef * bonus / 12.0;
    let (base, minimum) = match rec.status {
        Status::CivilServant => {
            let t = rec.civil_servant_monthly_cents.unwrap_or(0) as f64;
            let rate = CIVIL_FULL_RATE * (1.0 - CIVIL_DECOTE_PER_QUARTER * decote as f64);
            let pension = t * rate * prorata;
            let floor = if decote == 0 && t > 0.0 {
                civil_minimum(scheme_quarters, required)
            } else {
                0.0
            };
            // Three children: +10%, then +5% for each one more, within the traitement.
            let extra = CIVIL_EXTRA_CHILD_BONUS * children.saturating_sub(3) as f64;
            let bonus = if children >= 3 { bonus + extra } else { 1.0 };
            let before_bonus = (pension * (1.0 + surcote_factor)).max(floor);
            (
                (before_bonus * bonus).min(before_bonus.max(t)),
                floor > pension * (1.0 + surcote_factor),
            )
        }
        // Points-based basic scheme: entered under "Autres régimes".
        Status::Liberal => (0.0, false),
        _ => {
            let (sam, _) = average_best(&acc.capped, best_years(child_quarters, children));
            let rate = BASE_FULL_RATE - BASE_DECOTE_PER_QUARTER * decote as f64;
            // The maximum (50% of the PASS) applies before the surcote, which is added on top.
            let pension = (sam * rate * prorata).min(now_pass * BASE_FULL_RATE) / 12.0;
            // Minimum contributif at the full rate, as far as all pensions stay under the cap.
            let raised = if decote == 0 && pension > 0.0 {
                let contributed = past.contributed + acc.added;
                let several = scheme_quarters < acc.quarters;
                let floor = if several {
                    // Each scheme pays its share of the minimum.
                    minimum_contributif(acc.quarters.max(required), contributed, required) * prorata
                } else {
                    minimum_contributif(acc.quarters, contributed, required)
                };
                let room = MINIMUM_ALL_PENSIONS_CAP - compl - other;
                floor.min(room).max(pension)
            } else {
                pension
            };
            (
                (raised + pension * surcote_factor) * bonus,
                raised > pension,
            )
        }
    };
    let gross = base + compl + other;
    let (net, social_rate) = net_of(base + other, compl, ctx);
    Claim {
        age_months: claim_age,
        date: claim_date,
        quarters: acc.quarters,
        decote_quarters: decote,
        surcote_quarters: surcote,
        full_rate: decote == 0,
        base_gross_cents: c(base),
        complementary_gross_cents: c(compl),
        other_gross_cents: c(other),
        gross_cents: c(gross),
        net_cents: c(net),
        social_rate,
        minimum,
        official: false,
    }
}

/// Net of an official amount (gross split between basic and supplementary
/// pensions as in the computed retirement).
fn official_net(o: &OfficialEstimate, like: &Claim, ctx: &Context) -> Cents {
    if !o.gross {
        return o.monthly_cents;
    }
    let gross = o.monthly_cents as f64;
    let share = like.complementary_gross_cents as f64 / like.gross_cents.max(1) as f64;
    c(net_of(gross * (1.0 - share), gross * share, ctx).0)
}

fn scale(cl: &mut Claim, k: f64) {
    for v in [
        &mut cl.base_gross_cents,
        &mut cl.complementary_gross_cents,
        &mut cl.gross_cents,
        &mut cl.net_cents,
    ] {
        *v = c(*v as f64 * k);
    }
}

/// First age (≥ legal age) at which the required duration is reached by working until then; 67 at most.
fn full_rate_age(
    birth: NaiveDate,
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    stop: Option<u32>,
) -> u32 {
    let (legal, _) = generation(birth);
    let mut a = legal.max(months_between(birth, ctx.today).max(0) as u32);
    while a < FULL_RATE_AGE_MONTHS {
        let cl = claim_at(birth, past, future, rec, ctx, a, stop.unwrap_or(a));
        if cl.full_rate {
            return a;
        }
        a += 3;
    }
    FULL_RATE_AGE_MONTHS
}

/// Full estimate for a person. `None` without a birth date.
pub fn estimate(rec: &Record, ctx: &Context) -> Option<Estimate> {
    estimate_inner(rec, ctx, None)
}

/// Pension if work stops at `stop` (financial independence projection):
/// retirement at the chosen age, otherwise at the first full-rate age given that stop.
pub fn claim_if_stopping(rec: &Record, ctx: &Context, stop: NaiveDate) -> Option<Claim> {
    let birth = ctx.birth?;
    let stop_age = months_between(birth, stop).max(0) as u32;
    estimate_inner(rec, ctx, Some(stop_age)).map(|e| e.chosen)
}

fn estimate_inner(rec: &Record, ctx: &Context, stop_override: Option<u32>) -> Option<Estimate> {
    let birth = ctx.birth?;
    let (legal, required) = generation(birth);
    let age_now = months_between(birth, ctx.today).max(0) as u32;
    let mut notes = Vec::new();
    let mut missing = Vec::new();

    // Already retired: the pension paid is the reference.
    if rec.status == Status::Retired {
        let (net, source) = match (ctx.budget_pension_monthly, rec.current_pension_cents) {
            (Some(b), _) => (b, PensionSource::Budget),
            (None, Some(m)) => (m, PensionSource::Entered),
            (None, None) => (0, PensionSource::Unknown),
        };
        if source == PensionSource::Unknown {
            missing.push(Missing {
                field: "current_pension",
                label: "Indique le montant de ta pension nette versée chaque mois : il ira dans ton budget, ton impôt et ton plan.".into(),
            });
        }
        let claim = Claim {
            age_months: age_now,
            date: ctx.today,
            quarters: rec.quarters.unwrap_or(0),
            decote_quarters: 0,
            surcote_quarters: 0,
            full_rate: true,
            base_gross_cents: 0,
            complementary_gross_cents: 0,
            other_gross_cents: 0,
            gross_cents: net,
            net_cents: net,
            social_rate: 0.0,
            minimum: false,
            official: true,
        };
        return Some(Estimate {
            person_id: rec.person_id,
            legal_age_months: legal,
            required_quarters: required,
            quarters_now: rec.quarters.unwrap_or(0),
            quarters_source: "relevé",
            average_income_cents: 0,
            years_counted: 0,
            agirc_arrco_points_now: rec.agirc_arrco_points,
            future_income_cents: None,
            future_income_source: "aucun",
            stop_age_months: age_now,
            full_rate_age_months: age_now,
            claims: vec![claim.clone()],
            chosen: claim,
            replacement_rate: None,
            calibration: None,
            confidence: Confidence::Official,
            notes,
            missing,
            already_retired: true,
            pension_source: source,
        });
    }

    let p = past(rec, ctx);
    let (future_cents, future_source) = future_income(rec, ctx);
    let future = future_cents.map(|x| x as f64);
    let stop_rec = stop_override.or(rec.stop_age_months);
    let full = full_rate_age(birth, &p, future, rec, ctx, stop_rec);

    // Ages offered: legal age, each birthday up to 67, full rate, chosen age.
    let first = legal.max(age_now);
    let mut ages: Vec<u32> = vec![first, full];
    let mut a = first.div_ceil(12) * 12;
    while a <= FULL_RATE_AGE_MONTHS {
        ages.push(a);
        a += 12;
    }
    if let Some(ch) = rec.claim_age_months {
        ages.push(ch.max(first));
    }
    ages.sort_unstable();
    ages.dedup();
    let chosen_age = rec.claim_age_months.map_or(full, |x| x.max(first));
    let mut claims: Vec<Claim> = ages
        .iter()
        .map(|&a| claim_at(birth, &p, future, rec, ctx, a, stop_rec.unwrap_or(a)))
        .collect();

    // Calibration on the official estimate closest to the chosen retirement.
    let mut calibration = None;
    let official = rec
        .official
        .iter()
        .filter(|o| o.monthly_cents > 0)
        .min_by_key(|o| (o.age_months as i64 - chosen_age as i64).abs());
    if let Some(o) = official {
        // The official estimate assumes work continues until retirement.
        let at = claim_at(
            birth,
            &p,
            future,
            rec,
            ctx,
            o.age_months,
            rec.stop_age_months.unwrap_or(o.age_months),
        );
        let k = official_net(o, &at, ctx) as f64 / at.net_cents.max(1) as f64;
        if (0.4..=2.5).contains(&k) {
            calibration = Some(k);
            for cl in &mut claims {
                scale(cl, k);
            }
        } else if stop_override.is_none() {
            notes.push(format!(
                "L'estimation officielle ({} €/mois à {}) est très éloignée du calcul de Thunes : vérifie les montants saisis.",
                official_net(o, &at, ctx) / 100,
                age_label(o.age_months)
            ));
        }
        for cl in claims.iter_mut().filter(|_| stop_override.is_none()) {
            if let Some(o) = rec
                .official
                .iter()
                .find(|o| (o.age_months as i64 - cl.age_months as i64).abs() <= 1)
            {
                let net = official_net(o, cl, ctx);
                let k = net as f64 / cl.net_cents.max(1) as f64;
                scale(cl, k);
                cl.net_cents = net;
                cl.official = true;
            }
        }
    }
    let chosen = claims
        .iter()
        .find(|c| c.age_months == chosen_age)
        .cloned()
        .unwrap_or_else(|| claims[0].clone());

    // What's missing, what to know.
    let has_statement = rec.quarters.is_some() || !rec.incomes.is_empty();
    if !has_statement && rec.official.is_empty() {
        missing.push(Missing {
            field: "statement",
            label: "Importe ton relevé de carrière (info-retraite.fr › Mon relevé de carrière) : trimestres et revenus exacts.".into(),
        });
    }
    if future.is_none() && !matches!(rec.status, Status::NotWorking) && age_now < legal {
        missing.push(Missing {
            field: if rec.status == Status::CivilServant { "civil_servant" } else { "income" },
            label: if rec.status == Status::CivilServant {
                "Indique ton traitement indiciaire brut mensuel (ligne « traitement brut » de ta fiche de paie).".into()
            } else {
                "Indique ton revenu annuel brut actuel, ou ajoute tes bulletins de paie.".into()
            },
        });
    }
    if !has_statement
        && rec.career_start_year.is_none()
        && ctx.payslip_years.len() < 3
        && rec.official.is_empty()
    {
        missing.push(Missing {
            field: "career_start",
            label: "Indique l'année de ton premier emploi.".into(),
        });
    }
    if rec.status == Status::Employee
        && rec.agirc_arrco_points.is_none()
        && has_statement
        && rec.official.is_empty()
    {
        missing.push(Missing { field: "points", label: "Ajoute tes points Agirc-Arrco (relevé de carrière, partie « Retraite complémentaire »).".into() });
    }
    if rec.status == Status::SelfEmployed && rec.other.is_empty() && rec.official.is_empty() {
        notes.push("Ta retraite complémentaire d'indépendant n'est pas calculée : ajoute son montant estimé (relevé ou simulateur info-retraite) dans « Autres régimes ».".into());
    }
    if rec.status == Status::Liberal {
        if rec.other.is_empty() && rec.official.is_empty() {
            missing.push(Missing {
                field: "other",
                label: "Ta retraite de base de profession libérale se compte en points : ajoute ta pension de base et ta complémentaire (simulateur info-retraite) dans « Autres régimes ».".into(),
            });
        } else {
            notes.push("Profession libérale réglementée : Thunes reprend les montants saisis, sans recalculer les régimes en points.".into());
        }
    }
    if rec.status == Status::CivilServant {
        notes.push("Les primes ne comptent pas pour la pension de base : elles alimentent la RAFP (retraite additionnelle), faible et non estimée ici.".into());
    }
    if p.quarters_source == "supposés" {
        notes.push("Carrière supposée complète depuis ton premier emploi : le relevé de carrière donnera les vrais trimestres (chômage, études, temps partiel…).".into());
    }
    if chosen.full_rate && rec.status == Status::Employee && chosen.complementary_gross_cents > 0 {
        notes.push("La complémentaire Agirc-Arrco n'a plus de malus depuis décembre 2023 : partir au taux plein ne la réduit pas.".into());
    }
    if chosen.minimum {
        notes.push(if rec.status == Status::CivilServant {
            "Ta pension de base est portée au minimum garanti de la fonction publique.".into()
        } else {
            format!(
                "Ta pension de base est portée au minimum contributif, dans la limite de {} brut par mois toutes pensions comprises{}.",
                crate::salary::euros(c(MINIMUM_ALL_PENSIONS_CAP)),
                if rec.contributed_quarters.is_none() {
                    ". Il dépend de tes trimestres réellement cotisés, à indiquer dans « Cas particuliers »"
                } else {
                    ""
                }
            )
        });
    }
    let children = rec.children.unwrap_or(ctx.children);
    if children > 0
        && rec.child_quarters.is_none()
        && !matches!(rec.status, Status::CivilServant | Status::Liberal)
    {
        notes.push(format!(
            "Si ton relevé compte des trimestres pour enfants, indique-les dans « Cas particuliers » : la moyenne portera sur {} années au lieu de 25.",
            best_years(1, children)
        ));
    }
    if rec.child_quarters.is_some_and(|q| q > 0) && birth >= parental_surcote_from() {
        // The Assurance retraite (lassuranceretraite.fr, "Parentalité : mes droits",
        // read on 01/01/2027) describes a surcote, not an earlier legal age; two
        // service-public pages (F14043, F16336) word it as an age lowered by a year.
        notes.push("Parent né à partir du 1er avril 1965 : pas de départ plus tôt, mais une surcote parentale (5 % au plus) si tu as tous tes trimestres avant l'âge légal, comptée ici. Service-public.gouv.fr parle d'un âge « abaissé d'un an » : l'Assurance retraite ne le confirme pas.".into());
    }
    if children >= 3 && chosen.complementary_gross_cents > 1_900_00 {
        notes.push("La majoration Agirc-Arrco pour 3 enfants est plafonnée, et Thunes ne connaît pas le plafond de l'année : ta complémentaire peut être un peu plus basse, à confirmer sur agirc-arrco.fr.".into());
    }
    let confidence = if calibration.is_some() || chosen.official {
        Confidence::Official
    } else if has_statement {
        Confidence::Statement
    } else {
        Confidence::Approximate
    };
    let (sam, years_counted) = {
        let acc = accrue(
            &p,
            future,
            rec,
            ctx,
            add_months(birth, stop_rec.unwrap_or(chosen_age).min(chosen_age)).max(ctx.today),
            add_months(birth, chosen_age),
            required,
        );
        average_best(
            &acc.capped,
            best_years(
                rec.child_quarters.unwrap_or(0),
                rec.children.unwrap_or(ctx.children),
            ),
        )
    };
    let replacement_rate = future
        .filter(|x| *x > 0.0)
        .map(|x| chosen.net_cents as f64 / (x * NET_TO_GROSS / 12.0));
    Some(Estimate {
        person_id: rec.person_id,
        legal_age_months: legal,
        required_quarters: required,
        quarters_now: p.quarters,
        quarters_source: p.quarters_source,
        average_income_cents: c(sam),
        years_counted,
        agirc_arrco_points_now: p.points.map(|x| (x * 100.0).round() / 100.0),
        future_income_cents: future_cents,
        future_income_source: future_source,
        stop_age_months: stop_rec.unwrap_or(chosen_age).min(chosen_age),
        full_rate_age_months: full,
        claims,
        chosen,
        replacement_rate,
        calibration,
        confidence,
        notes,
        missing,
        already_retired: false,
        pension_source: PensionSource::NotRetired,
    })
}

/// "62 ans et 9 mois" (62 years and 9 months).
pub fn age_label(months: u32) -> String {
    let (y, m) = (months / 12, months % 12);
    if m == 0 {
        format!("{y} ans")
    } else {
        format!("{y} ans et {m} mois")
    }
}

// ------------------------------------------------------------------ household

/// A person's pension, as used by projections and FIRE.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PensionStream {
    pub person_id: i64,
    /// Payments start.
    pub start: NaiveDate,
    /// Monthly net, today's euros.
    pub monthly_net_cents: Cents,
    pub age_months: u32,
    pub confidence: Confidence,
}

impl PensionStream {
    pub fn from_estimate(e: &Estimate) -> Self {
        Self {
            person_id: e.person_id,
            start: e.chosen.date,
            monthly_net_cents: e.chosen.net_cents,
            age_months: e.chosen.age_months,
            confidence: e.confidence,
        }
    }
}

/// Each person's pension depending on the year they stop working, for
/// financial independence: `(stop year, stream)`, from this year to +45 years.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PensionPlan {
    pub person_id: i64,
    /// Planned retirement working until then (reference).
    pub planned: PensionStream,
    pub if_stopping: Vec<(i32, PensionStream)>,
}

pub fn plan(rec: &Record, ctx: &Context) -> Option<PensionPlan> {
    let e = estimate(rec, ctx)?;
    let planned = PensionStream::from_estimate(&e);
    let birth = ctx.birth?;
    let mut if_stopping = Vec::new();
    if !e.already_retired {
        let last = add_months(birth, e.chosen.age_months).year();
        for y in ctx.today.year()..=last.min(ctx.today.year() + 45) {
            let stop = NaiveDate::from_ymd_opt(y, 1, 1)
                .unwrap_or(ctx.today)
                .max(ctx.today);
            if let Some(cl) = claim_if_stopping(rec, ctx, stop) {
                if_stopping.push((
                    y,
                    PensionStream {
                        person_id: rec.person_id,
                        start: cl.date,
                        monthly_net_cents: cl.net_cents,
                        age_months: cl.age_months,
                        confidence: e.confidence,
                    },
                ));
            }
        }
    }
    Some(PensionPlan {
        person_id: rec.person_id,
        planned,
        if_stopping,
    })
}

impl PensionPlan {
    /// Stream if work stops in year `year` (beyond the planned retirement: the planned retirement).
    pub fn stopping_in(&self, year: i32) -> &PensionStream {
        self.if_stopping
            .iter()
            .find(|(y, _)| *y == year)
            .map(|(_, s)| s)
            .unwrap_or(&self.planned)
    }
}

/// Capital needed at a date to cover annual spending `spending` (today's
/// euros) indefinitely, when pensions take over: full spending until the first
/// retirement, then the uncovered share, and the withdrawal rule beyond the
/// last retirement.
pub fn required_capital(
    spending: f64,
    withdrawal_rate: f64,
    real_return: f64,
    at: NaiveDate,
    pensions: &[&PensionStream],
) -> f64 {
    if withdrawal_rate <= 0.0 {
        return 0.0;
    }
    let total: f64 = pensions
        .iter()
        .map(|p| p.monthly_net_cents as f64 * 12.0)
        .sum();
    let last = pensions
        .iter()
        .map(|p| months_between(at, p.start).max(0))
        .max()
        .unwrap_or(0);
    let rm = (1.0 + real_return).powf(1.0 / 12.0) - 1.0;
    let mut pv = 0.0;
    let mut disc = 1.0;
    for m in 0..last {
        let paid: f64 = pensions
            .iter()
            .filter(|p| months_between(at, p.start) <= m)
            .map(|p| p.monthly_net_cents as f64 * 12.0)
            .sum();
        pv += ((spending - paid) / 12.0).max(0.0) * disc;
        disc /= 1.0 + rm;
    }
    pv + (spending - total).max(0.0) / withdrawal_rate * disc
}
