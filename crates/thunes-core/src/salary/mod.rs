//! Long-term salary tracking: payslips (gross, taxable net, net paid, tax
//! withheld at source, health insurance, prévoyance (income protection),
//! meal vouchers), employee savings and off-payslip bonuses (intéressement,
//! participation, abondement), year-by-year change compared with inflation, and
//! quantified savings advice (emergency fund, PEE, PER, investments).
//!
//! Payslips are the single source of truth for salary: a budget "Salaire" line
//! can follow them (`IncomeLine::from_payslips`), and the PER ceiling is based
//! on their taxable net as soon as it is known.

pub mod declaration;
pub mod era;
pub mod notice;
pub mod pdf;
pub mod per;
pub mod tax;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Cents;

/// Median monthly net salary in the private sector, full-time equivalent, 2025:
/// €26,855 a year (Insee, series 010752342, read on 12/12/2026), divided by 12.
pub const INSEE_MEDIAN_NET_MONTHLY_CENTS: Cents = 2_238_00;

/// Average annual inflation in France (Insee, consumer price index).
pub const INFLATION: [(i32, f64); 26] = [
    (2000, 0.017),
    (2001, 0.016),
    (2002, 0.019),
    (2003, 0.021),
    (2004, 0.021),
    (2005, 0.018),
    (2006, 0.016),
    (2007, 0.015),
    (2008, 0.028),
    (2009, 0.001),
    (2010, 0.015),
    (2011, 0.021),
    (2012, 0.020),
    (2013, 0.009),
    (2014, 0.005),
    (2015, 0.000),
    (2016, 0.002),
    (2017, 0.010),
    (2018, 0.018),
    (2019, 0.011),
    (2020, 0.005),
    (2021, 0.016),
    (2022, 0.052),
    (2023, 0.049),
    (2024, 0.020),
    (2025, 0.009),
];

/// Inflation for a year: the Insee value if published (here or in the
/// official-rates feed), otherwise the assumption, and whether it is one.
pub fn inflation_of(year: i32, assumed: f64) -> (f64, bool) {
    INFLATION
        .iter()
        .find(|(y, _)| *y == year)
        .map(|(_, r)| *r)
        .or_else(|| crate::rules::feed::inflation(year))
        .map_or((assumed, true), |r| (r, false))
}

// ------------------------------------------------------------------ data

/// A payslip (one month, one employer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Payslip {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    /// Month paid, "YYYY-MM".
    pub month: String,
    #[serde(default)]
    pub employer: String,
    /// Gross salary (bonuses included).
    #[serde(default)]
    pub gross_cents: Option<Cents>,
    /// Net pay before income tax.
    #[serde(default)]
    pub net_before_tax_cents: Option<Cents>,
    /// Taxable net (or "net fiscal").
    #[serde(default)]
    pub net_taxable_cents: Option<Cents>,
    /// Income tax withheld at source.
    #[serde(default)]
    pub tax_cents: Option<Cents>,
    /// Withholding tax rate (0.054 = 5.4%).
    #[serde(default)]
    pub tax_rate: Option<f64>,
    /// Net paid into the account.
    pub net_paid_cents: Cents,
    /// Bonuses for the month (gross), already included in gross.
    #[serde(default)]
    pub bonus_cents: Option<Cents>,
    /// Health insurance (mutuelle), employee share.
    #[serde(default)]
    pub health_cents: Option<Cents>,
    /// Prévoyance (income protection), employee share.
    #[serde(default)]
    pub provident_cents: Option<Cents>,
    /// Meal vouchers: share paid by the employee (deducted) and by the employer.
    #[serde(default)]
    pub meal_employee_cents: Option<Cents>,
    #[serde(default)]
    pub meal_employer_cents: Option<Cents>,
    /// Total cost for the employer ("total versé par l'employeur").
    #[serde(default)]
    pub employer_cost_cents: Option<Cents>,
    #[serde(default)]
    pub note: String,
    /// "saisie" (manual entry) or "pdf".
    #[serde(default = "manual")]
    pub source: String,
}

fn manual() -> String {
    "saisie".into()
}

impl Payslip {
    pub fn date(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(&format!("{}-01", self.month), "%Y-%m-%d").ok()
    }

    pub fn year(&self) -> i32 {
        self.date().map_or(0, |d| d.year())
    }

    /// Payslip rules at its date (withholding tax, health insurance…).
    pub fn era(&self) -> era::PayslipEra {
        era::of(&self.month)
    }

    /// Net before tax: as printed on the payslip, otherwise net paid + tax withheld.
    pub fn net_before_tax(&self) -> Cents {
        self.net_before_tax_cents.unwrap_or(
            self.net_paid_cents
                + self.tax_cents.unwrap_or(0)
                + self.meal_employee_cents.unwrap_or(0),
        )
    }

    /// Taxable net: as printed on the payslip, otherwise net before tax (approximation).
    pub fn net_taxable(&self) -> Cents {
        self.net_taxable_cents
            .unwrap_or_else(|| self.net_before_tax())
    }

    pub fn validate(&self, today: NaiveDate) -> Result<()> {
        let bad = |m: &str| Err(Error::Invalid(m.into()));
        let Some(d) = self.date() else {
            return bad("mois du bulletin invalide (attendu AAAA-MM)");
        };
        if d > today {
            return bad("le bulletin ne peut pas être daté dans le futur");
        }
        if self.net_paid_cents <= 0 {
            return bad("le net versé doit être positif");
        }
        let amounts = [
            self.gross_cents,
            self.net_before_tax_cents,
            self.net_taxable_cents,
            self.tax_cents,
            self.bonus_cents,
            self.health_cents,
            self.provident_cents,
            self.meal_employee_cents,
            self.meal_employer_cents,
            self.employer_cost_cents,
        ];
        if amounts.iter().flatten().any(|a| *a < 0) {
            return bad("les montants du bulletin doivent être positifs");
        }
        if self.tax_rate.is_some_and(|r| !(0.0..=0.6).contains(&r)) {
            return bad("le taux de prélèvement à la source doit être compris entre 0 % et 60 %");
        }
        Ok(())
    }

    /// Required fields for this month that are missing: those printed on every
    /// payslip of the era (no withholding tax before 2019). An imported payslip
    /// missing one goes through the "À vérifier" (to check) screen.
    pub fn missing_required(&self) -> Vec<&'static str> {
        let mut out = vec![];
        if self.date().is_none() {
            out.push("le mois");
        }
        if self.employer.trim().is_empty() {
            out.push("l'employeur");
        }
        if self.gross_cents.is_none_or(|v| v <= 0) {
            out.push("le salaire brut");
        }
        if era::withholding(&self.month) && self.net_before_tax_cents.is_none_or(|v| v <= 0) {
            out.push("le net avant impôt");
        }
        if self.net_taxable_cents.is_none_or(|v| v <= 0) {
            out.push("le net imposable");
        }
        if era::withholding(&self.month) && self.tax_cents.is_none() && self.tax_rate.is_none() {
            out.push("l'impôt prélevé à la source");
        }
        if self.net_paid_cents <= 0 {
            out.push("le net payé");
        }
        out
    }

    /// Optional details every payslip of the era should carry: health
    /// insurance (mandatory since 2016, unless exempted) and employer cost
    /// (clarified payslip, 2018). To be filled in later, never blocking.
    pub fn missing_details(&self) -> Vec<&'static str> {
        self.missing_detail_fields()
            .into_iter()
            .map(|(_, label)| label)
            .collect()
    }

    /// Like `missing_details`, with the field name (`health_cents`…) to
    /// highlight these fields in the form.
    pub fn missing_detail_fields(&self) -> Vec<(&'static str, &'static str)> {
        let e = self.era();
        let mut out = vec![];
        if e.health_mandatory && self.health_cents.is_none() {
            out.push(("health_cents", "la mutuelle"));
        }
        if e.clarified && self.employer_cost_cents.is_none() {
            out.push(("employer_cost_cents", "le coût employeur"));
        }
        out
    }

    /// Reasons to show an imported payslip before saving it: missing required
    /// field, rejected amount, or a consistency check that signals a likely
    /// parsing error. A missing optional detail (health insurance, employer
    /// cost…) is never one: it gets filled in later. Empty: the payslip can be
    /// saved as is.
    pub fn to_check(&self, today: NaiveDate) -> Vec<String> {
        let mut out = vec![];
        let missing = self.missing_required();
        if !missing.is_empty() {
            out.push(format!("Pas lu sur le bulletin : {}.", join_fr(&missing)));
        }
        if let Err(e) = self.validate(today) {
            out.push(capitalize(&e.to_string()));
        }
        out.extend(
            self.alerts()
                .into_iter()
                .filter(|a| a.blocking)
                .map(|a| a.text),
        );
        out
    }

    /// Net paid is matched within €2: net before tax − tax, with or without
    /// meal vouchers (some payroll software, Silae for example, already
    /// deducts them before the "Net à payer avant impôt" line).
    /// `None` when one of the amounts is missing.
    fn net_chain_ok(&self) -> Option<bool> {
        let tax = if era::withholding(&self.month) {
            self.tax_cents?
        } else {
            self.tax_cents.unwrap_or(0)
        };
        let n = self.net_before_tax_cents?;
        let meal = self.meal_employee_cents.unwrap_or(0);
        Some(
            [n - tax, n - tax - meal]
                .iter()
                .any(|e| (self.net_paid_cents - e).abs() <= 2_00),
        )
    }

    /// Consistency checks before saving: warnings, never blocking.
    pub fn checks(&self) -> Vec<String> {
        self.alerts().into_iter().map(|a| a.text).collect()
    }

    /// Consistency checks, each saying whether it betrays a likely parsing
    /// error (`blocking`: the imported payslip goes through "À vérifier") or
    /// a normal situation worth flagging (allowances outside gross…).
    pub fn alerts(&self) -> Vec<Alert> {
        let mut out = vec![];
        let block = |t: String| Alert {
            text: t,
            blocking: true,
        };
        let chain_ok = self.net_chain_ok();
        if let (Some(g), Some(n)) = (self.gross_cents, self.net_before_tax_cents)
            && g > 0
        {
            if n > g {
                // Net paid consistent to the cent: the amounts were read
                // correctly, net exceeds gross because of allowances paid
                // outside gross salary (short-time work, daily sickness allowances…).
                if chain_ok == Some(true) {
                    out.push(Alert {
                            text: "Le net avant impôt dépasse le brut : normal si le mois comporte des indemnités hors salaire brut (activité partielle, indemnités journalières de la Sécurité sociale…).".into(),
                            blocking: false,
                        });
                } else {
                    out.push(block(
                        "Le net avant impôt dépasse le brut : vérifie les deux montants.".into(),
                    ));
                }
            } else {
                let r = n as f64 / g as f64;
                if r > 0.9 && chain_ok == Some(true) {
                    // Apprentices and interns pay few or no contributions.
                    out.push(Alert {
                        text: format!("Le net représente {} du brut : normal pour un apprenti ou un stagiaire, peu cotisant. Sinon, vérifie le brut.", pct(r)),
                        blocking: false,
                    });
                } else if !(0.6..=0.9).contains(&r) {
                    out.push(block(format!(
                            "Le net représente {} du brut, d'habitude entre 75 et 80 % : vérifie le brut.",
                            pct(r)
                        )));
                }
            }
        }
        let withholding = era::withholding(&self.month);
        if chain_ok == Some(false)
            && let Some(n) = self.net_before_tax_cents
        {
            let t = self.tax_cents.unwrap_or(0);
            let expected = n - t - self.meal_employee_cents.unwrap_or(0);
            let gap = self.net_paid_cents - expected;
            out.push(block(format!(
                    "{}{} = {}, mais le net versé est {} (écart {}) : acompte, avance, remboursement de frais ou saisie sur salaire ?",
                    if withholding { "Net avant impôt − impôt" } else { "Net" },
                    if self.meal_employee_cents.is_some() { " − titres-restaurant" } else { "" },
                    euros(expected),
                    euros(self.net_paid_cents),
                    euros(gap)
                )));
        }
        if let (Some(b), Some(r), Some(t)) = (self.net_taxable_cents, self.tax_rate, self.tax_cents)
        {
            let expected = (b as f64 * r).round() as Cents;
            if (expected - t).abs() > 1_00 {
                out.push(block(format!(
                    "Impôt prélevé {} pour un taux de {} sur {} : on attendrait {}.",
                    euros(t),
                    pct(r),
                    euros(b),
                    euros(expected)
                )));
            }
        }
        if let (Some(b), Some(n)) = (self.net_taxable_cents, self.net_before_tax_cents)
            && n > 0
            && !(0.95..=1.3).contains(&(b as f64 / n as f64))
        {
            out.push(block("Le net imposable s'écarte beaucoup du net avant impôt : vérifie-le (ligne « Net imposable » ou « Net fiscal »).".into()));
        }
        if withholding {
            if self.tax_cents.is_none() && self.tax_rate.is_none() {
                // Already counted among the missing required fields.
                out.push(Alert {
                    text: "Impôt prélevé à la source non renseigné : indique 0 si tu n'es pas imposable.".into(),
                    blocking: false,
                });
            }
        } else if self.tax_cents.is_some_and(|t| t > 0) {
            out.push(block(format!(
                "Le prélèvement à la source n'existe que depuis janvier 2019 : rien n'a été retenu sur un bulletin de {}. {}",
                self.month.get(..4).unwrap_or(""),
                if self.month.as_str() >= "2018-09" {
                    "La ligne d'impôt de fin 2018 n'était qu'une simulation : vide ce champ."
                } else {
                    "Ce montant est sans doute une autre ligne (CSG non déductible, total des retenues…) : vide ce champ."
                }
            )));
        }
        out
    }
}

/// Consistency warning for a payslip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub text: String,
    /// Likely parsing error: the imported payslip is shown before being saved.
    pub blocking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraKind {
    #[serde(rename = "interessement")]
    ProfitSharing,
    Participation,
    /// Employer matching on the PEE or PER collectif.
    #[serde(rename = "abondement")]
    EmployerMatch,
    /// Bonus paid outside the payslip (prime de partage de la valeur…).
    #[serde(rename = "prime")]
    Bonus,
    /// Benefit in kind or other supplement.
    #[serde(rename = "avantage")]
    BenefitInKind,
}

impl ExtraKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProfitSharing => "interessement",
            Self::Participation => "participation",
            Self::EmployerMatch => "abondement",
            Self::Bonus => "prime",
            Self::BenefitInKind => "avantage",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "interessement" => Self::ProfitSharing,
            "participation" => Self::Participation,
            "abondement" => Self::EmployerMatch,
            "prime" => Self::Bonus,
            "avantage" => Self::BenefitInKind,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ProfitSharing => "Intéressement",
            Self::Participation => "Participation",
            Self::EmployerMatch => "Abondement",
            Self::Bonus => "Prime hors bulletin",
            Self::BenefitInKind => "Avantage",
        }
    }
}

/// Intéressement, participation, abondement or bonus paid outside the payslip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PayExtra {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    pub date: NaiveDate,
    pub kind: ExtraKind,
    pub amount_cents: Cents,
    /// Invested in the PEE or PER (income-tax exempt) rather than received.
    #[serde(default)]
    pub placed: bool,
    /// Paid into a PER collectif (PERECO/PERCO) rather than a PEE: an employer match
    /// there reduces the PER deduction ceiling.
    #[serde(default)]
    pub to_per: bool,
    #[serde(default)]
    pub label: String,
}

impl PayExtra {
    pub fn validate(&self, today: NaiveDate) -> Result<()> {
        if self.amount_cents <= 0 {
            return Err(Error::Invalid("le montant doit être positif".into()));
        }
        if self.date > today {
            return Err(Error::Invalid(
                "la date ne peut pas être dans le futur".into(),
            ));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ analysis

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct YearStat {
    pub year: i32,
    /// Months covered by at least one payslip.
    pub months: u32,
    pub complete: bool,
    pub gross_cents: Cents,
    pub net_before_tax_cents: Cents,
    pub net_taxable_cents: Cents,
    pub tax_cents: Cents,
    pub net_paid_cents: Cents,
    pub bonus_cents: Cents,
    pub health_cents: Cents,
    pub provident_cents: Cents,
    pub meal_employee_cents: Cents,
    pub meal_employer_cents: Cents,
    pub employer_cost_cents: Cents,
    pub interessement_cents: Cents,
    pub participation_cents: Cents,
    pub abondement_cents: Cents,
    pub other_extras_cents: Cents,
    /// Employee savings invested (exempt) rather than received.
    pub placed_cents: Cents,
    /// Average monthly net before tax (to compare years, bonuses included).
    pub monthly_net_cents: Cents,
    /// Average withholding tax rate over the year.
    pub tax_rate: Option<f64>,
    /// Withholding-tax year (2019 and later): before that, tax was paid
    /// separately and doesn't appear on payslips.
    pub withholding: bool,
    /// Share of gross that ends up as net before tax.
    pub net_to_gross: Option<f64>,
    /// Change in average monthly net over one year.
    pub change: Option<f64>,
    pub inflation: f64,
    pub inflation_estimated: bool,
    /// Change in purchasing power (inflation-adjusted net).
    pub real_change: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthStat {
    pub month: String,
    pub gross_cents: Cents,
    pub net_before_tax_cents: Cents,
    pub net_paid_cents: Cents,
    pub tax_cents: Cents,
    pub bonus_cents: Cents,
}

/// Change over the whole tracked period.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Trend {
    pub from_year: i32,
    pub to_year: i32,
    pub nominal: f64,
    pub inflation: f64,
    /// Years whose inflation isn't published yet: the assumption is used.
    #[serde(default)]
    pub estimated_years: Vec<i32>,
    pub real: f64,
    /// The last year's average monthly net, expressed in the first year's euros.
    pub first_monthly_cents: Cents,
    pub last_monthly_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PersonSalary {
    pub person_id: i64,
    pub employer: String,
    pub last_month: String,
    /// Known months out of the last 12.
    pub months_12m: u32,
    /// Average monthly net paid over 12 months (bonuses smoothed): this is what the budget follows.
    pub net_paid_monthly_cents: Cents,
    pub net_before_tax_monthly_cents: Cents,
    /// Annual taxable net used for the PER ceiling and tax.
    pub net_taxable_annual_cents: Cents,
    /// Year of the taxable net used; `None` = last 12 months annualised.
    pub taxable_year: Option<i32>,
    pub per_ceiling_cents: Cents,
    /// Employer match paid into a PER collectif over the same period, already
    /// deducted from `per_ceiling_cents`.
    #[serde(default)]
    pub per_match_cents: Cents,
    /// Monthly net before tax / private-sector median net salary.
    pub median_ratio: Option<f64>,
    pub last_tax_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SalaryReport {
    pub years: Vec<YearStat>,
    pub months: Vec<MonthStat>,
    pub trend: Option<Trend>,
    pub persons: Vec<PersonSalary>,
    pub total_net_paid_cents: Cents,
    pub total_tax_cents: Cents,
    pub payslips: u32,
    pub median_net_monthly_cents: Cents,
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn pct(r: f64) -> String {
    format!("{:.1} %", r * 100.0)
        .replace('.', ",")
        .replace(",0 %", " %")
}

pub fn euros(cents: Cents) -> String {
    crate::finance::euros(cents)
}

/// "a, b et c" (French list join).
pub fn join_fr(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} et {last}", rest.join(", ")),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// "YYYY-MM" months of the last 12 full months and the current month.
fn last_12_months(today: NaiveDate) -> BTreeSet<String> {
    (0..12)
        .filter_map(|i| today.checked_sub_months(Months::new(i)))
        .map(|d| d.format("%Y-%m").to_string())
        .collect()
}

/// PER deduction ceiling for contributions paid in `contribution_year`, from
/// the previous year's taxable net salaries.
pub fn per_ceiling(net_taxable_annual: Cents, contribution_year: i32) -> Cents {
    per_ceiling_with(net_taxable_annual, 0, contribution_year)
}

/// Same, with self-employment income (no 10 % expense allowance). Single
/// formula for every screen; without any income, the floor applies (F34982).
pub fn per_ceiling_with(salaries: Cents, self_employed: Cents, contribution_year: i32) -> Cents {
    let (floor, cap) = crate::rules::per_bounds(contribution_year);
    let base = tax::taxable_from_salaries(salaries, contribution_year - 1) + self_employed.max(0);
    c((base as f64 * 0.10).clamp(floor as f64, cap as f64))
}

/// Employer match on a PER collectif counted against each person's ceiling
/// (F34982): the reference year of the payslips, or the last 12 months.
pub fn per_match_by_person(
    payslips: &[Payslip],
    extras: &[PayExtra],
    today: NaiveDate,
) -> BTreeMap<i64, Cents> {
    let mut ids: BTreeSet<i64> = payslips.iter().map(|p| p.person_id).collect();
    ids.extend(extras.iter().map(|e| e.person_id));
    ids.into_iter()
        .map(|id| {
            let months: BTreeSet<&str> = payslips
                .iter()
                .filter(|p| p.person_id == id && p.year() == today.year() - 1)
                .map(|p| p.month.as_str())
                .collect();
            let reference = (months.len() >= 11).then_some(today.year() - 1);
            (id, per_match(extras, id, reference, today))
        })
        .collect()
}

fn per_match(extras: &[PayExtra], person: i64, year: Option<i32>, today: NaiveDate) -> Cents {
    extras
        .iter()
        .filter(|e| e.person_id == person && e.kind == ExtraKind::EmployerMatch && e.to_per)
        .filter(|e| match year {
            Some(y) => e.date.year() == y,
            None => e.date > today - chrono::Duration::days(365) && e.date <= today,
        })
        .map(|e| e.amount_cents)
        .sum()
}

/// Is this child counted in the household's parts? Under 21 on 1 January of
/// the income year, born during the year included (service-public.gouv.fr F3085).
pub fn counted_child(birth: Option<NaiveDate>, income_year: i32) -> bool {
    birth.is_none_or(|b| b.year() <= income_year && b > first_of(income_year - 21))
}

fn first_of(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 1, 1).expect("1 January")
}

/// Analysis of payslips and extras for the selected persons.
pub fn report(
    payslips: &[Payslip],
    extras: &[PayExtra],
    persons: &[i64],
    today: NaiveDate,
    assumed_inflation: f64,
) -> SalaryReport {
    let slips: Vec<&Payslip> = payslips
        .iter()
        .filter(|p| persons.contains(&p.person_id) && p.date().is_some())
        .collect();
    let extras: Vec<&PayExtra> = extras
        .iter()
        .filter(|e| persons.contains(&e.person_id))
        .collect();

    // ---- years
    let mut years: BTreeMap<i32, YearStat> = BTreeMap::new();
    // months covered per person and per year, for the monthly average
    let mut covered: BTreeMap<(i32, i64), BTreeSet<String>> = BTreeMap::new();
    let mut net_by: BTreeMap<(i32, i64), Cents> = BTreeMap::new();
    let mut tax_base: BTreeMap<i32, (Cents, Cents)> = BTreeMap::new();
    for p in &slips {
        let y = years.entry(p.year()).or_insert_with(|| YearStat {
            year: p.year(),
            ..Default::default()
        });
        y.gross_cents += p.gross_cents.unwrap_or(0);
        y.net_before_tax_cents += p.net_before_tax();
        y.net_taxable_cents += p.net_taxable();
        y.tax_cents += p.tax_cents.unwrap_or(0);
        y.net_paid_cents += p.net_paid_cents;
        y.bonus_cents += p.bonus_cents.unwrap_or(0);
        y.health_cents += p.health_cents.unwrap_or(0);
        y.provident_cents += p.provident_cents.unwrap_or(0);
        y.meal_employee_cents += p.meal_employee_cents.unwrap_or(0);
        y.meal_employer_cents += p.meal_employer_cents.unwrap_or(0);
        y.employer_cost_cents += p.employer_cost_cents.unwrap_or(0);
        covered
            .entry((p.year(), p.person_id))
            .or_default()
            .insert(p.month.clone());
        *net_by.entry((p.year(), p.person_id)).or_default() += p.net_before_tax();
        if let Some(t) = p.tax_cents {
            let e = tax_base.entry(p.year()).or_default();
            e.0 += t;
            e.1 += p.net_taxable();
        }
    }
    for e in &extras {
        let y = years.entry(e.date.year()).or_insert_with(|| YearStat {
            year: e.date.year(),
            ..Default::default()
        });
        match e.kind {
            ExtraKind::ProfitSharing => y.interessement_cents += e.amount_cents,
            ExtraKind::Participation => y.participation_cents += e.amount_cents,
            ExtraKind::EmployerMatch => y.abondement_cents += e.amount_cents,
            _ => y.other_extras_cents += e.amount_cents,
        }
        if e.placed {
            y.placed_cents += e.amount_cents;
        }
    }
    let current_year = today.year();
    let mut prev_monthly: Option<(i32, Cents)> = None;
    for (year, y) in years.iter_mut() {
        let per_person: Vec<(usize, Cents)> = covered
            .iter()
            .filter(|((yy, _), _)| yy == year)
            .map(|((yy, pid), months)| {
                (months.len(), net_by.get(&(*yy, *pid)).copied().unwrap_or(0))
            })
            .collect();
        y.months = per_person.iter().map(|(m, _)| *m as u32).max().unwrap_or(0);
        // Past year with (almost) all its payslips.
        y.complete = *year < current_year && y.months >= 11;
        y.monthly_net_cents = per_person
            .iter()
            .filter(|(m, _)| *m > 0)
            .map(|(m, net)| net / *m as Cents)
            .sum();
        y.tax_rate = tax_base
            .get(year)
            .filter(|(_, b)| *b > 0)
            .map(|(t, b)| *t as f64 / *b as f64);
        y.withholding = era::withholding(&format!("{year:04}-12"));
        y.net_to_gross =
            (y.gross_cents > 0).then(|| y.net_before_tax_cents as f64 / y.gross_cents as f64);
        let (inf, est) = inflation_of(*year, assumed_inflation);
        y.inflation = inf;
        y.inflation_estimated = est;
        if y.monthly_net_cents > 0 {
            if let Some((py, pm)) = prev_monthly
                && py == year - 1
                && pm > 0
            {
                let ch = y.monthly_net_cents as f64 / pm as f64 - 1.0;
                y.change = Some(ch);
                y.real_change = Some((1.0 + ch) / (1.0 + inf) - 1.0);
            }
            prev_monthly = Some((*year, y.monthly_net_cents));
        }
    }

    // ---- trend: from the first to the last year with at least 3 months
    let usable: Vec<&YearStat> = years
        .values()
        .filter(|y| y.months >= 3 && y.monthly_net_cents > 0)
        .collect();
    let trend = match (usable.first(), usable.last()) {
        (Some(a), Some(b)) if b.year > a.year => {
            let nominal = b.monthly_net_cents as f64 / a.monthly_net_cents as f64 - 1.0;
            let inflation = ((a.year + 1)..=b.year)
                .map(|y| 1.0 + inflation_of(y, assumed_inflation).0)
                .product::<f64>()
                - 1.0;
            Some(Trend {
                from_year: a.year,
                to_year: b.year,
                nominal,
                inflation,
                estimated_years: ((a.year + 1)..=b.year)
                    .filter(|y| inflation_of(*y, assumed_inflation).1)
                    .collect(),
                real: (1.0 + nominal) / (1.0 + inflation) - 1.0,
                first_monthly_cents: a.monthly_net_cents,
                last_monthly_cents: b.monthly_net_cents,
            })
        }
        _ => None,
    };

    // ---- months (sum over persons)
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    for p in &slips {
        let m = months.entry(p.month.clone()).or_insert_with(|| MonthStat {
            month: p.month.clone(),
            gross_cents: 0,
            net_before_tax_cents: 0,
            net_paid_cents: 0,
            tax_cents: 0,
            bonus_cents: 0,
        });
        m.gross_cents += p.gross_cents.unwrap_or(0);
        m.net_before_tax_cents += p.net_before_tax();
        m.net_paid_cents += p.net_paid_cents;
        m.tax_cents += p.tax_cents.unwrap_or(0);
        m.bonus_cents += p.bonus_cents.unwrap_or(0);
    }

    // ---- persons
    let window = last_12_months(today);
    let mut people: Vec<PersonSalary> = vec![];
    let pids: BTreeSet<i64> = slips.iter().map(|p| p.person_id).collect();
    for pid in pids {
        let mine: Vec<&&Payslip> = slips.iter().filter(|p| p.person_id == pid).collect();
        let last = mine
            .iter()
            .max_by(|a, b| a.month.cmp(&b.month))
            .expect("at least one payslip");
        let recent: Vec<&&&Payslip> = mine.iter().filter(|p| window.contains(&p.month)).collect();
        let recent_months: BTreeSet<&str> = recent.iter().map(|p| p.month.as_str()).collect();
        let n = recent_months.len() as Cents;
        let sum = |f: &dyn Fn(&Payslip) -> Cents| -> Cents { recent.iter().map(|p| f(p)).sum() };
        let (net_paid_monthly, net_before_monthly) = if n > 0 {
            (
                sum(&|p| p.net_paid_cents) / n,
                sum(&|p| p.net_before_tax()) / n,
            )
        } else {
            (0, 0)
        };
        // PER ceiling for this year's contributions: last year's income if complete.
        let last_year = today.year() - 1;
        let ly: Vec<&&Payslip> = mine
            .iter()
            .filter(|p| p.year() == last_year)
            .copied()
            .collect();
        let ly_months: BTreeSet<&str> = ly.iter().map(|p| p.month.as_str()).collect();
        let (taxable, taxable_year) = if ly_months.len() >= 11 {
            (
                ly.iter().map(|p| p.net_taxable()).sum::<Cents>(),
                Some(last_year),
            )
        } else if n > 0 {
            (sum(&|p| p.net_taxable()) * 12 / n, None)
        } else {
            let all_months: BTreeSet<&str> = mine.iter().map(|p| p.month.as_str()).collect();
            (
                mine.iter().map(|p| p.net_taxable()).sum::<Cents>() * 12
                    / all_months.len().max(1) as Cents,
                None,
            )
        };
        // the employer's match on a PER collectif counts against the ceiling
        // (service-public F34982): over the year of reference, or the last 12 months
        let all: Vec<PayExtra> = extras.iter().map(|e| (*e).clone()).collect();
        let per_match = per_match(&all, pid, taxable_year, today);
        let ratio = (net_before_monthly > 0)
            .then(|| net_before_monthly as f64 / INSEE_MEDIAN_NET_MONTHLY_CENTS as f64);
        people.push(PersonSalary {
            person_id: pid,
            employer: last.employer.clone(),
            last_month: last.month.clone(),
            months_12m: n as u32,
            net_paid_monthly_cents: net_paid_monthly,
            net_before_tax_monthly_cents: net_before_monthly,
            net_taxable_annual_cents: taxable,
            taxable_year,
            per_ceiling_cents: (per_ceiling(taxable, today.year()) - per_match).max(0),
            per_match_cents: per_match,
            median_ratio: ratio,
            last_tax_rate: last.tax_rate,
        });
    }

    SalaryReport {
        total_net_paid_cents: slips.iter().map(|p| p.net_paid_cents).sum(),
        total_tax_cents: slips.iter().filter_map(|p| p.tax_cents).sum(),
        payslips: slips.len() as u32,
        years: years.into_values().collect(),
        months: months.into_values().collect(),
        trend,
        persons: people,
        median_net_monthly_cents: INSEE_MEDIAN_NET_MONTHLY_CENTS,
    }
}

/// A person's average monthly net paid over the last 12 months: what a budget
/// "Salaire" line linked to payslips follows.
pub fn linked_monthly(payslips: &[Payslip], person_id: i64, today: NaiveDate) -> Option<Cents> {
    let r = report(payslips, &[], &[person_id], today, 0.02);
    r.persons
        .first()
        .filter(|p| p.months_12m > 0)
        .map(|p| p.net_paid_monthly_cents)
}

/// Annual taxable net of each person with payslips (PER ceiling).
pub fn taxable_by_person(payslips: &[Payslip], today: NaiveDate) -> BTreeMap<i64, Cents> {
    let ids: BTreeSet<i64> = payslips.iter().map(|p| p.person_id).collect();
    let ids: Vec<i64> = ids.into_iter().collect();
    report(payslips, &[], &ids, today, 0.02)
        .persons
        .into_iter()
        .map(|p| (p.person_id, p.net_taxable_annual_cents))
        .collect()
}

// ------------------------------------------------------------------ advice

/// What the advice needs to know besides payslips.
pub struct AdviceInputs {
    /// Other monthly income in scope (rents, pensions, salaries without payslips…).
    pub other_income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    /// "operations", "budget" or "aucune" (none).
    pub expenses_source: String,
    /// Actually measured savings (reference rate), if known.
    pub actual_monthly_cents: Option<Cents>,
    pub actual_source: String,
    /// Shortfall for the emergency fund (negative = surplus).
    pub emergency_gap_cents: Cents,
    pub emergency_target_cents: Cents,
    /// Tax household's tax (entered notice or estimate), if computable.
    pub tax: Option<TaxEstimate>,
    /// Yearly PER ceiling of the tax household's adults under 70, estimated from
    /// their income (`finance::PerCeiling`); absent: from the payslips only.
    pub per_ceiling_estimate_cents: Option<Cents>,
    /// Contributions of the previous year, to know what the last notice left.
    pub per_paid_last_year_cents: Cents,
    /// PER contributions are no longer deductible from age 70 (LF 2026):
    /// true if all adults in the tax household are past that age.
    pub per_too_old: bool,
    /// Adults aged 70 or more: their PER ceiling is not counted.
    pub per_too_old_persons: Vec<i64>,
    /// Contributions made this year to the tax household's PERs (increases in
    /// total paid dated this year): to subtract from the ceiling.
    pub per_paid_cents: Cents,
    /// Bracket at PER exit and horizon, from the estimated pension
    /// (`per::guess_exit`); absent: one bracket below the current one.
    pub per_exit: Option<per::ExitGuess>,
    pub has_pee: bool,
    pub has_per: bool,
    /// The household has a LEP: the emergency fund goes there first.
    pub has_lep: bool,
    /// Revenu fiscal de référence from the tax notice, if entered.
    pub rfr_cents: Option<Cents>,
    pub territory: Territory,
    /// Ongoing savings projects (projects::Summary): total monthly effort.
    pub projects_monthly_cents: Cents,
    pub projects_count: usize,
    pub projects_late: usize,
    /// Recurring expenses (projects::Summary): total to set aside per month
    /// and count. These are smoothed expenses, not savings.
    pub provisions_monthly_cents: Cents,
    pub provisions_count: usize,
}

/// Tax notice figures, entered by the user: they take precedence over the estimate.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TaxNotice {
    /// Income year (notice received the following year).
    pub year: Option<i32>,
    /// Household's net taxable income.
    pub taxable_cents: Option<Cents>,
    /// Revenu fiscal de référence (reference taxable income).
    pub rfr_cents: Option<Cents>,
    pub parts: Option<f64>,
    /// Withholding tax rate, as a fraction (0.075 = 7.5%).
    pub withholding_rate: Option<f64>,
    /// Household's available retirement savings ceiling (carry-overs included).
    pub per_room_cents: Option<Cents>,
    /// Box T: parent living alone.
    pub lives_alone: Option<bool>,
    /// Tax reductions (donations, rental investment, school fees…):
    /// non-refundable, they cannot make the tax negative.
    pub reductions_cents: Option<Cents>,
    /// Tax credits (home help, childcare…): refunded even beyond the tax,
    /// they don't change the value of a deduction.
    pub credits_cents: Option<Cents>,
    /// Why the notice counts more parts than the family: each reason has its
    /// own quotient familial cap.
    pub extra_part: Option<tax::ExtraPart>,
}

impl TaxNotice {
    pub fn is_empty(&self) -> bool {
        self.taxable_cents.is_none()
            && self.parts.is_none()
            && self.withholding_rate.is_none()
            && self.per_room_cents.is_none()
            && self.rfr_cents.is_none()
            && self.reductions_cents.is_none()
            && self.credits_cents.is_none()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TaxEstimate {
    /// Household's net taxable income (after the 10% allowance).
    pub taxable_cents: Cents,
    pub parts: f64,
    pub couple: bool,
    pub single_parent: bool,
    pub tax_cents: Cents,
    /// Rate of the bracket reached (0, 11, 30, 41 or 45%).
    pub marginal_rate: f64,
    /// Extra tax per €1,000 of extra income: accounts for the décote and the quotient cap.
    pub effective_rate: f64,
    pub average_rate: Option<f64>,
    pub qf_capped: bool,
    pub decote_cents: Cents,
    /// true if income and parts come from the tax notice.
    pub from_notice: bool,
    pub per_room_cents: Option<Cents>,
    /// Contribution year of `per_room_cents`: the notice received in that year
    /// (F34982). Read it with [`TaxEstimate::per_room_for`].
    pub per_room_year: i32,
    pub withholding_rate: Option<f64>,
    /// Half-parts of the notice with a cap of their own.
    pub extra: Option<(tax::ExtraPart, f64)>,
    /// Said when the cap of some half-parts is only approximate.
    pub parts_note: Option<String>,
    /// Exceptional contribution on high incomes (CEHR), on top of the tax.
    pub high_income_cents: Cents,
    /// Said above the thresholds of the contributions on high incomes.
    pub high_income_note: Option<String>,
    /// Parts computed from the household members, to check the notice.
    pub computed_parts: f64,
    /// Income counted only for the effective rate (micro under versement
    /// libératoire, after allowance): it raises the rate applied to the rest.
    pub effective_rate_extra_cents: Cents,
    /// Tax reductions and credits from the notice (0 if not entered).
    pub reductions_cents: Cents,
    pub credits_cents: Cents,
    /// Tax after reductions, 0 below the €61 collection threshold (before credits).
    pub net_tax_cents: Cents,
    /// Income year of the computation: selects the scale (notice year, or the
    /// current year for an estimate).
    pub income_year: i32,
    /// Whether the scale of that year is official, from a bill, or carried forward.
    pub rules_status: crate::rules::Status,
    /// What to tell the user when the scale is not the official one of the year.
    pub rules_note: Option<String>,
    /// Quotient familial cap per half-part of that year.
    pub qf_half_part_cap_cents: Cents,
}

impl TaxEstimate {
    pub fn household(&self) -> tax::Household {
        tax::Household {
            parts: self.parts,
            couple: self.couple,
            single_parent: self.single_parent,
            year: self.income_year,
            extra: self.extra,
        }
    }

    /// PER ceiling of the notice, if it is about contributions paid that year.
    pub fn per_room_for(&self, contribution_year: i32) -> Option<Cents> {
        self.per_room_cents
            .filter(|_| self.per_room_year == contribution_year)
    }

    /// Tax from the progressive scale (quotient cap and décote included) for a taxable income.
    fn scale_tax_at(&self, taxable_cents: Cents) -> Cents {
        tax::compute_effective(
            taxable_cents.max(0),
            self.effective_rate_extra_cents,
            self.household(),
        )
        .tax_cents
    }

    /// Progressive-scale tax at the current income, before reductions and credits.
    pub fn gross_tax_cents(&self) -> Cents {
        self.scale_tax_at(self.taxable_cents)
    }

    /// Tax actually due for a taxable income: progressive scale, minus
    /// reductions (without going negative), set to 0 below €61. Tax credits,
    /// refunded anyway, are not included.
    pub fn net_tax_at(&self, taxable_cents: Cents) -> Cents {
        let t = (self.scale_tax_at(taxable_cents) - self.reductions_cents.max(0)).max(0);
        if t < per::RECOVERY_THRESHOLD_CENTS {
            0
        } else {
            t
        }
    }

    /// Tax avoided by a deduction (PER contribution), bracket by bracket, on
    /// the tax actually due (reductions and €61 threshold included).
    pub fn saving(&self, deduction_cents: Cents) -> Cents {
        let d = deduction_cents.clamp(0, self.taxable_cents.max(0));
        self.net_tax_at(self.taxable_cents) - self.net_tax_at(self.taxable_cents - d)
    }
}

/// Tax household as the app knows it: adults taxed jointly, dependent
/// children, single parent, and taxable income estimated from payslips.
pub struct TaxHousehold {
    pub adults: u32,
    pub children: u32,
    pub lives_alone: bool,
    /// Widowed with dependent children: same parts as a couple (CGI art. 194).
    pub widowed: bool,
    /// Estimated net taxable income (10% allowance already applied per person).
    pub taxable_cents: Cents,
    /// Micro income subject to versement libératoire, after allowance: outside
    /// the progressive scale, but counted for the effective rate (CGI art. 197 C).
    pub effective_rate_extra_cents: Cents,
    /// Year of the estimated income (the current year).
    pub income_year: i32,
}

/// Income of an adult in the tax household, before allowances.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PersonIncome {
    /// Salaries at taxable net (before the 10% expense allowance).
    pub salaries_cents: Cents,
    /// Pensions at taxable net (before their 10% allowance).
    pub pensions_cents: Cents,
    /// Income already net of its allowance: self-employed, micro-foncier rents.
    pub other_cents: Cents,
}

/// Household's net taxable income: 10% salary allowance per person,
/// pension allowance capped for the whole household.
pub fn household_taxable(persons: &[PersonIncome], income_year: i32) -> Cents {
    household_taxable_with(persons, income_year, false, 0)
}

/// Same, for a household exempt from the €1,000 pension cap (`untaxed_notice`)
/// or with members aged 65 or over (special allowance on modest incomes).
pub fn household_taxable_with(
    persons: &[PersonIncome],
    income_year: i32,
    pension_cap_exempt: bool,
    seniors: u32,
) -> Cents {
    let salaries: Cents = persons
        .iter()
        .map(|p| tax::taxable_from_salaries(p.salaries_cents, income_year))
        .sum();
    let pensions: Vec<Cents> = persons.iter().map(|p| p.pensions_cents).collect();
    let other: Cents = persons.iter().map(|p| p.other_cents).sum();
    let cap = crate::rules::pension_cap(income_year, pension_cap_exempt);
    let net = salaries + tax::taxable_from_pensions_capped(&pensions, income_year, cap) + other;
    (net - crate::rules::senior_allowance(net, income_year, seniors)).max(0)
}

/// Is this notice about a year without tax (under €61)? Its household keeps the
/// old pension allowance cap the following year (service-public.gouv.fr F415).
pub fn untaxed_notice(h: &TaxHousehold, notice: &TaxNotice, income_year: i32) -> bool {
    notice.year == Some(income_year)
        && notice.taxable_cents.is_some_and(|t| {
            t <= 0 || estimate_tax(h, Some(notice)).is_some_and(|e| e.net_tax_cents == 0)
        })
}

/// Household tax: the entered notice takes precedence (income, parts), otherwise estimate.
pub fn estimate_tax(h: &TaxHousehold, notice: Option<&TaxNotice>) -> Option<TaxEstimate> {
    let notice = notice.filter(|n| !n.is_empty());
    let lives_alone = notice.and_then(|n| n.lives_alone).unwrap_or(h.lives_alone);
    let widowed = h.widowed && h.adults == 1 && h.children > 0;
    let computed_parts = if widowed {
        tax::parts(2, h.children, false)
    } else {
        tax::parts(h.adults, h.children, lives_alone)
    };
    let taxable = notice
        .and_then(|n| n.taxable_cents)
        .unwrap_or(h.taxable_cents);
    if taxable <= 0 {
        return None;
    }
    let parts = notice
        .and_then(|n| n.parts)
        .filter(|p| *p >= 1.0)
        .unwrap_or(computed_parts);
    let couple = h.adults >= 2 && parts >= 2.0;
    let from_notice = notice.and_then(|n| n.taxable_cents).is_some();
    // A notice is computed with the scale of its own income year.
    let income_year = notice
        .filter(|_| from_notice)
        .and_then(|n| n.year)
        .unwrap_or(h.income_year);
    let rules = crate::rules::income_tax(income_year);
    // Half-parts of the notice that the family doesn't explain.
    let surplus = (parts - computed_parts).max(0.0) * 2.0;
    let extra_part = notice
        .and_then(|n| n.extra_part)
        .filter(|_| surplus > 0.01)
        .map(|why| (why, surplus));
    let household = tax::Household {
        parts,
        couple,
        single_parent: !couple && !widowed && lives_alone && h.children > 0,
        year: income_year,
        extra: extra_part,
    };
    let extra = h.effective_rate_extra_cents.max(0);
    let r = tax::compute_effective(taxable, extra, household);
    let parts_note = if surplus > 0.01 && extra_part.is_none() && r.qf_capped {
        Some("Ton avis compte plus de parts que ta famille dans Thunes : le plafond de l'avantage est approximatif, l'impôt affiché aussi. Indique d'où vient la part en plus dans ton avis.".to_owned())
    } else if widowed && r.qf_capped {
        Some("Veuf ou veuve avec enfants : la réduction d'impôt propre à ta situation n'est pas calculée. L'impôt affiché peut être trop haut : le montant de ton avis d'impôt fait foi.".to_owned())
    } else {
        None
    };
    // The reference income of the notice, or the taxable income as a minimum.
    let notice_rfr = notice.filter(|_| from_notice).and_then(|n| n.rfr_cents);
    let rfr = notice_rfr.unwrap_or(taxable + extra).max(taxable);
    let above = rfr > crate::rules::high_income_threshold(couple);
    let high_income_note = above.then(|| {
        // Without the reference income, the taxable income only gives a minimum.
        let basis = if notice_rfr.is_some() {
            "calculée sur ton revenu fiscal de référence"
        } else {
            "calculée ici sur ton revenu imposable, faute de revenu fiscal de référence : c'est un minimum"
        };
        // The differential contribution exists from 2025 income (F31130).
        let differential = if income_year >= 2025 {
            " La contribution différentielle (au moins 20 % d'impôt au total) n'est pas calculée : vois-la avec un professionnel, un acompte se paie en décembre."
        } else {
            ""
        };
        format!("contribution sur les hauts revenus, {basis}.{differential}")
    });
    Some(TaxEstimate {
        taxable_cents: taxable,
        parts,
        couple,
        single_parent: household.single_parent,
        tax_cents: r.tax_cents,
        marginal_rate: r.bracket_rate,
        effective_rate: tax::effective_marginal_with(taxable, extra, household),
        average_rate: ratio(r.tax_cents, taxable),
        qf_capped: r.qf_capped,
        decote_cents: r.decote_cents,
        from_notice,
        per_room_cents: notice.and_then(|n| n.per_room_cents),
        per_room_year: notice.and_then(|n| n.year).map_or(h.income_year, |y| y + 1),
        extra: extra_part,
        parts_note,
        high_income_cents: crate::rules::high_income_contribution(rfr, couple),
        high_income_note,
        withholding_rate: notice.and_then(|n| n.withholding_rate),
        computed_parts,
        effective_rate_extra_cents: extra,
        reductions_cents: notice.and_then(|n| n.reductions_cents).unwrap_or(0).max(0),
        credits_cents: notice.and_then(|n| n.credits_cents).unwrap_or(0).max(0),
        net_tax_cents: 0,
        income_year,
        rules_status: rules.status,
        rules_note: crate::rules::income_tax_note(&rules),
        qf_half_part_cap_cents: rules.qf_half_part_cap_cents,
    })
    .map(|mut t| {
        t.net_tax_cents = t.net_tax_at(t.taxable_cents);
        t
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub key: &'static str,
    pub title: String,
    pub detail: String,
    /// Amount at stake (suggested contribution, ceiling…).
    pub amount_cents: Option<Cents>,
    /// Estimated gain (tax avoided, matching captured), per year.
    pub gain_cents: Option<Cents>,
    pub done: bool,
    /// Skipped step (not a priority), not to be shown as done.
    pub skipped: bool,
    /// Screen to act on: "patrimoine", "objectifs"… and tab.
    pub view: Option<&'static str>,
    pub tab: Option<&'static str>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Advice {
    pub salary_monthly_cents: Cents,
    pub other_income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub expenses_source: String,
    /// Income − current expenses.
    pub possible_monthly_cents: Cents,
    /// Income − essential expenses only.
    pub max_monthly_cents: Cents,
    pub possible_rate: Option<f64>,
    pub max_rate: Option<f64>,
    pub actual_monthly_cents: Option<Cents>,
    pub actual_source: String,
    pub tax: Option<TaxEstimate>,
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
    /// Value of a PER contribution (single source: `per::evaluate`).
    pub per: Option<per::PerAdvice>,
}

fn ratio(a: Cents, b: Cents) -> Option<f64> {
    (b > 0).then(|| a as f64 / b as f64)
}

/// Where the household lives: some ceilings are higher overseas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Territory {
    #[default]
    #[serde(rename = "metropole")]
    Mainland,
    /// Guadeloupe, Martinique or Réunion.
    #[serde(rename = "antilles_reunion")]
    WestIndiesReunion,
    #[serde(rename = "guyane_mayotte")]
    GuianaMayotte,
}

/// Revenu fiscal de référence ceiling to open a LEP, by number of parts (quarters
/// included). 2026 table of service-public.gouv.fr F2367, read on 01/01/2027; the
/// 2027 ceilings are not published yet.
pub fn lep_rfr_limit(parts: f64, territory: Territory) -> Cents {
    // One part, first half-part, each following half-part, lone quarter.
    let (base, first_half, quarter) = match territory {
        Territory::Mainland => (23_028_00, 6_149_00, 3_075_00),
        Territory::WestIndiesReunion => (27_251_00, 6_507_00, 3_254_00),
        Territory::GuianaMayotte => (28_489_00, 7_841_00, 3_921_00),
    };
    let quarters = ((parts.max(1.0) - 1.0) * 4.0).round() as Cents;
    let (halves, lone) = (quarters / 2, quarters % 2);
    let half_parts = if halves > 0 {
        first_half + (halves - 1) * 6_149_00
    } else {
        0
    };
    base + half_parts + lone * quarter
}

/// Income-tax exemption of the profit-sharing invested, per person and per year:
/// 75 % of the PASS, for the intéressement and for the participation (F2140, F2142).
pub fn profit_sharing_exemption_cap(year: i32) -> Cents {
    crate::rules::pass(year) * 75 / 100
}

/// When the money of a PEE can come out early (F2142, law of 29/12/2026 included).
const PEE_LOCK: &str = "Sur le PEE, l'argent est bloqué 5 ans, sauf cas de déblocage (résidence principale, mariage ou pacs, 3e enfant ; pour la participation, naissance ou adoption de tout enfant). Sur le PER collectif, il l'est jusqu'à la retraite, sauf résidence principale ou accident de la vie.";

/// Savings statistics and action plan in the recommended order: emergency fund,
/// employer matching, PER if the bracket justifies it, then investments.
pub fn advice(
    r: &SalaryReport,
    inp: &AdviceInputs,
    extras: &[PayExtra],
    persons: &[i64],
    today: NaiveDate,
) -> Advice {
    let salary: Cents = r.persons.iter().map(|p| p.net_paid_monthly_cents).sum();
    let income = salary + inp.other_income_monthly_cents;
    let possible = income - inp.expenses_monthly_cents;
    let max = income - inp.essential_monthly_cents;
    let mut steps = vec![];
    let mut notes = vec![];
    let has_expenses = inp.expenses_monthly_cents > 0;
    if !has_expenses {
        notes.push("Dépenses inconnues : importe tes relevés ou remplis ton budget pour chiffrer l'épargne possible.".into());
    }
    let left = possible.max(0);
    let mut pending_precaution = false;

    let tax = inp.tax.clone();
    // Actual rate on one euro more or less (décote and quotient cap included).
    let marginal = tax.as_ref().map_or(0.0, |t| t.effective_rate);

    // 1. Emergency fund: first on the LEP (better paid) if the household
    // has one or if its revenu fiscal de référence makes it eligible.
    let parts = tax.as_ref().map_or(1.0, |t| t.parts);
    let lep_eligible = inp.has_lep || inp.rfr_cents.is_some_and(|rfr| rfr <= lep_rfr_limit(parts, inp.territory));
    let where_ = if lep_eligible {
        format!(
            "Le LEP ({}, jusqu'à 10 000 €) rapporte plus que le Livret A et le LDDS ({}) ; tous sont disponibles à tout moment.",
            pct(crate::passive::rates::lep_rate(today)),
            pct(crate::securities::perf::livret_a_rate(today))
        )
    } else {
        "Sur un Livret A ou un LDDS, l'argent reste disponible à tout moment.".to_string()
    };
    let mut precaution_monthly = 0;
    let mut precaution_months = None;
    if inp.emergency_target_cents > 0 {
        if inp.emergency_gap_cents > 0 {
            let monthly = left.min(inp.emergency_gap_cents);
            let months = (monthly > 0)
                .then(|| (inp.emergency_gap_cents as f64 / monthly as f64).ceil() as i64);
            precaution_monthly = monthly;
            precaution_months = months;
            steps.push(Step {
                key: "precaution",
                title: format!("Compléter ton épargne de précaution : il manque {}", euros(inp.emergency_gap_cents)),
                detail: match months {
                    Some(m) => format!("{where_} À {} par mois, c'est fait en {m} mois. C'est la priorité avant d'investir.", euros(monthly)),
                    None => format!("{where_} C'est la priorité avant d'investir."),
                },
                amount_cents: Some(inp.emergency_gap_cents),
                gain_cents: None,
                done: false,
                skipped: false,
                // The target (in months) is set in the step itself, on the savings plan.
                view: None,
                tab: None,
                action: None,
            });
            pending_precaution = true;
        } else {
            steps.push(Step {
                key: "precaution",
                title: "Épargne de précaution au complet".into(),
                detail: format!(
                    "Tes liquidités couvrent ta cible de {}. Le surplus peut servir à tes autres projets.",
                    euros(inp.emergency_target_cents)
                ),
                amount_cents: None,
                gain_cents: None,
                done: true,
                skipped: false,
                view: None,
                tab: None,
                action: None,
            });
        }
    }

    // 1a. Named savings projects: the effort they require is taken before investing.
    let projects = inp.projects_monthly_cents.max(0);
    if inp.projects_count > 0 {
        let n = inp.projects_count;
        let plural = if n > 1 { "s" } else { "" };
        let mut detail = if projects == 0 {
            format!(
                "Le{plural} {n} projet{plural} en cours {} financé{plural} : il ne reste qu'à attendre la date.",
                if n > 1 { "sont" } else { "est" }
            )
        } else if has_expenses && precaution_monthly > 0 && projects > left - precaution_monthly {
            // The emergency fund comes first: it takes its share of the remainder before projects.
            format!(
                "Ta précaution passe d'abord : {} par mois{}. Il reste environ {} par mois pour {} projet{plural}, qui demande{} {} : repousse une date, vise moins, ou commence par le plus urgent une fois la précaution complète.",
                euros(precaution_monthly),
                precaution_months
                    .map(|m| format!(" pendant {m} mois"))
                    .unwrap_or_default(),
                euros(left - precaution_monthly),
                if n > 1 {
                    format!("tes {n}")
                } else {
                    "ton".into()
                },
                if n > 1 { "nt" } else { "" },
                euros(projects)
            )
        } else if has_expenses && projects > left {
            format!(
                "Tes {n} projet{plural} demande{} {} par mois, mais tu peux épargner environ {} : repousse une date, vise moins, ou commence par le plus urgent.",
                if n > 1 { "nt" } else { "" },
                euros(projects),
                euros(left)
            )
        } else {
            format!(
                "Un virement programmé juste après la paie vers le compte de chaque projet, pour {n} projet{plural} en cours."
            )
        };
        if inp.projects_late > 0 {
            detail.push_str(&format!(
                " {} projet{} en retard sur sa date.",
                inp.projects_late,
                if inp.projects_late > 1 { "s" } else { "" }
            ));
        }
        steps.push(Step {
            key: "projets",
            title: if projects > 0 {
                format!(
                    "Mettre de côté pour tes projets : {} par mois",
                    euros(projects)
                )
            } else {
                "Tes projets sont financés".into()
            },
            detail,
            amount_cents: Some(projects),
            gain_cents: None,
            done: projects == 0,
            skipped: false,
            view: Some("objectifs"),
            tab: Some("plan"),
            action: None,
        });
    }
    let left = (left - projects).max(0);

    // 1b. Recurring expenses: smoothed expenses, not savings. They don't
    // reduce what's left to invest when expenses come from statements
    // (they're already included there, averaged over 12 months).
    if inp.provisions_count > 0 && inp.provisions_monthly_cents > 0 {
        let n = inp.provisions_count;
        let plural = if n > 1 { "s" } else { "" };
        let basis = if inp.expenses_source == "operations" {
            "Elles sont déjà comptées dans tes dépenses moyennes des 12 derniers mois : ce n'est pas de l'épargne en plus, juste de l'argent à ne pas dépenser avant l'échéance."
        } else {
            "Vérifie qu'elles figurent dans ton budget, ramenées au mois : ce n'est pas de l'épargne en plus, juste de l'argent à ne pas dépenser avant l'échéance."
        };
        steps.push(Step {
            key: "provisions",
            title: format!(
                "Mettre de côté pour tes dépenses qui reviennent : {} par mois",
                euros(inp.provisions_monthly_cents)
            ),
            detail: format!(
                "{n} dépense{plural} espacée{plural} (taxe, assurance…). {basis} Un virement programmé chaque mois vers un livret à part évite la mauvaise surprise le jour du paiement."
            ),
            amount_cents: Some(inp.provisions_monthly_cents),
            gain_cents: None,
            done: false,
            skipped: false,
            view: Some("objectifs"),
            tab: Some("plan"),
            action: None,
        });
    }

    // 2. Employee savings: matching and invested intéressement
    let since = today.checked_sub_months(Months::new(12)).unwrap_or(today);
    let recent: Vec<&PayExtra> = extras
        .iter()
        .filter(|e| persons.contains(&e.person_id) && e.date > since)
        .collect();
    // Exemption ceiling: per person, separately for each kind of bonus.
    let exempt_cap = profit_sharing_exemption_cap(today.year());
    let mut received: BTreeMap<(i64, bool), Cents> = BTreeMap::new();
    for e in recent.iter().filter(|e| !e.placed) {
        if matches!(e.kind, ExtraKind::ProfitSharing | ExtraKind::Participation) {
            *received
                .entry((e.person_id, e.kind == ExtraKind::Participation))
                .or_default() += e.amount_cents;
        }
    }
    let not_placed: Cents = received.values().sum();
    let exemptible: Cents = received.values().map(|v| (*v).min(exempt_cap)).sum();
    if not_placed > 0 {
        let gain = c(exemptible as f64 * marginal);
        let capped = format!(
            "L'exonération s'arrête à {} par an et par personne, pour l'intéressement comme pour la participation.",
            euros(exempt_cap)
        );
        steps.push(Step {
            key: "interessement",
            title: format!("Placer ton intéressement et ta participation ({} perçus sur 12 mois)", euros(not_placed)),
            detail: if marginal > 0.0 {
                format!("Perçus, ils sont imposés : environ {} d'impôt pour 100 € avec ta tranche. Placés dans les 15 jours sur le PEE ou le PER collectif, ils sont exonérés d'impôt sur le revenu (la CSG-CRDS de 9,7 % reste prélevée) : sur ces montants, environ {} d'impôt évité. Ils peuvent aussi déclencher l'abondement de ton employeur. {capped} {PEE_LOCK}", euros(c(10_000.0 * marginal)), euros(gain))
            } else {
                format!("Placés sur le PEE ou le PER collectif, ils peuvent déclencher l'abondement de ton employeur. {PEE_LOCK}")
            },
            amount_cents: Some(not_placed),
            gain_cents: (gain > 0).then_some(gain),
            done: false,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    }
    // Employer match: the ceilings are per person and per calendar year, and the
    // PEE and the PER collectif each have their own.
    let match_in = |year: i32| {
        let mut by_person: BTreeMap<i64, (Cents, Cents)> = BTreeMap::new();
        for e in extras.iter().filter(|e| {
            e.kind == ExtraKind::EmployerMatch
                && persons.contains(&e.person_id)
                && e.date.year() == year
        }) {
            let m = by_person.entry(e.person_id).or_default();
            if e.to_per {
                m.1 += e.amount_cents;
            } else {
                m.0 += e.amount_cents;
            }
        }
        by_person
    };
    // Early in the year, last year's match is the useful one.
    let (match_year, matched) = match match_in(today.year()) {
        m if m.is_empty() => (today.year() - 1, match_in(today.year() - 1)),
        m => (today.year(), m),
    };
    if !matched.is_empty() {
        let pee_cap = crate::rules::pee_match_cap(match_year);
        let per_cap = crate::rules::per_collectif_match_cap(match_year);
        let total: Cents = matched.values().map(|(pee, per)| pee + per).sum();
        // Maximum reached by everyone, on each plan that received a match.
        let maxed = matched
            .values()
            .all(|(pee, per)| (*pee == 0 || *pee >= pee_cap) && (*per == 0 || *per >= per_cap));
        let caps = format!(
            "{} par an sur le PEE (8 % du plafond de la Sécurité sociale) et {} sur le PER collectif (16 %)",
            euros(pee_cap),
            euros(per_cap)
        );
        steps.push(Step {
            key: "abondement",
            title: format!("Abondement de l'employeur : {} reçus en {match_year}", euros(total)),
            detail: if maxed {
                format!("Le maximum légal est atteint sur le plan qui l'a reçu : {caps}.")
            } else {
                format!("Cette somme s'ajoute à tes versements : ton accord d'entreprise dit combien il faut verser pour toucher l'abondement maximal. La loi le limite, par personne, à {caps}.")
            },
            amount_cents: Some(total),
            gain_cents: None,
            done: maxed,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    } else if inp.has_pee || !r.persons.is_empty() {
        steps.push(Step {
            key: "abondement",
            title: "Vérifier l'abondement de ton employeur".into(),
            detail: format!("Si ton entreprise a un PEE ou un PER collectif, elle peut compléter tes versements : jusqu'à {} par an sur le PEE. L'accord d'entreprise, à demander aux RH, donne les règles ; note ensuite l'abondement reçu ici.", euros(crate::rules::pee_match_cap(today.year()))),
            amount_cents: None,
            gain_cents: None,
            done: false,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    }

    // 3. PER: verdict from the single engine (salary::per) — actual saving on
    // the tax due, useful amount, taxed exit, comparison with PEA / assurance vie.
    let computed_ceiling: Cents = r
        .persons
        .iter()
        .filter(|p| !inp.per_too_old_persons.contains(&p.person_id))
        .map(|p| p.per_ceiling_cents)
        .sum();
    let computed_ceiling = inp.per_ceiling_estimate_cents.unwrap_or(computed_ceiling);
    let room_for = |y| tax.as_ref().and_then(|t| t.per_room_for(y));
    let from_notice = room_for(today.year());
    // No notice for this year yet: this year's ceiling is estimated, plus what
    // the last notice left unused.
    let carried = room_for(today.year() - 1)
        .filter(|_| from_notice.is_none())
        .map_or(0, |r| (r - inp.per_paid_last_year_cents).max(0));
    let ceiling = from_notice.unwrap_or(computed_ceiling + carried);
    let per_advice = tax.as_ref().filter(|_| ceiling > 0).map(|t| {
        per::evaluate(&per::PerInputs {
            tax: t,
            ceiling_cents: ceiling,
            ceiling_from_notice: from_notice.is_some(),
            carried_cents: carried,
            paid_cents: inp.per_paid_cents,
            all_too_old: inp.per_too_old,
            some_too_old: !inp.per_too_old_persons.is_empty(),
            exit: inp
                .per_exit
                .clone()
                .unwrap_or_else(|| per::guess_exit(Some(t), &[], None, today)),
            precaution_gap_cents: if inp.emergency_target_cents > 0 {
                inp.emergency_gap_cents.max(0)
            } else {
                0
            },
            // Savings capacity over one year, only if income and expenses are known.
            yearly_capacity_cents: (has_expenses && income > 0).then_some(left * 12),
            today,
        })
    });
    if let Some(p) = &per_advice {
        use per::Verdict as V;
        let shown_gain = matches!(p.verdict, V::Worthwhile | V::Neutral | V::NotNow);
        steps.push(Step {
            key: "per",
            title: p.title.clone(),
            detail: p.detail.clone(),
            amount_cents: match p.verdict {
                V::TooOld | V::NoTax => None,
                V::CeilingReached => Some(p.ceiling_cents),
                _ => Some(p.amount_cents),
            },
            gain_cents: shown_gain.then_some(p.saving_cents),
            done: p.verdict == V::CeilingReached,
            skipped: matches!(
                p.verdict,
                V::TooOld | V::NoTax | V::NotWorthwhile | V::Neutral
            ),
            view: (p.verdict == V::Worthwhile).then_some("objectifs"),
            tab: None,
            action: (p.verdict == V::Worthwhile).then(|| "Voir les plafonds".into()),
        });
    }

    // 4. The rest: long-term investments
    if left > 0 && has_expenses {
        steps.push(Step {
            key: "investir",
            title: if pending_precaution {
                format!("Ensuite, environ {} par mois pour le long terme", euros(left))
            } else {
                format!("Il reste environ {} par mois pour le long terme", euros(left))
            },
            detail: "Au-delà de 5 à 8 ans, on utilise en général un PEA ou une assurance vie, alimentés par un versement programmé. En échange d'un rendement espéré plus élevé qu'un livret, la valeur peut baisser et tu peux perdre une partie de la somme.".into(),
            amount_cents: Some(left),
            gain_cents: None,
            done: false,
            skipped: false,
            view: Some("objectifs"),
            tab: None,
            action: Some("Simuler dans mes projections".into()),
        });
    }

    // Additional statistics
    if let Some(t) = &r.trend
        && t.to_year > t.from_year
    {
        let estimated = if t.estimated_years.is_empty() {
            String::new()
        } else {
            format!(
                " (dont {} estimée)",
                t.estimated_years
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(" et ")
            )
        };
        notes.push(if t.real >= 0.0 {
                format!("Depuis {}, ton salaire net a progressé de {} et l'inflation de {}{estimated} : ton pouvoir d'achat a gagné {}.", t.from_year, pct(t.nominal), pct(t.inflation), pct(t.real))
            } else {
                format!("Depuis {}, ton salaire net a progressé de {} mais l'inflation de {}{estimated} : ton pouvoir d'achat a reculé de {}. Un argument pour ta prochaine négociation.", t.from_year, pct(t.nominal), pct(t.inflation), pct(-t.real))
            });
    }
    if let Some(y) = r.years.iter().rev().find(|y| y.meal_employer_cents > 0) {
        notes.push(format!(
            "Titres-restaurant {} : {} payés par ton employeur, sans impôt ni cotisations.",
            y.year,
            euros(y.meal_employer_cents)
        ));
    }
    if let Some(y) = r
        .years
        .iter()
        .rev()
        .find(|y| y.health_cents + y.provident_cents > 0)
    {
        notes.push(format!(
            "Mutuelle et prévoyance {} : {} de ta poche sur l'année.",
            y.year,
            euros(y.health_cents + y.provident_cents)
        ));
    }

    Advice {
        salary_monthly_cents: salary,
        other_income_monthly_cents: inp.other_income_monthly_cents,
        expenses_monthly_cents: inp.expenses_monthly_cents,
        essential_monthly_cents: inp.essential_monthly_cents,
        expenses_source: inp.expenses_source.clone(),
        possible_monthly_cents: possible,
        max_monthly_cents: max,
        possible_rate: ratio(possible, income),
        max_rate: ratio(max, income),
        actual_monthly_cents: inp.actual_monthly_cents,
        actual_source: inp.actual_source.clone(),
        tax,
        steps,
        notes,
        per: per_advice,
    }
}

#[cfg(test)]
mod tests;
