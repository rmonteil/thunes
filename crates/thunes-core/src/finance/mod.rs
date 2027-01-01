//! Financial indicators: declared budget, savings rate (declared and measured),
//! disposable income after essentials, emergency fund, debt, gross / net worth,
//! financial independence (4 % rule), real return (IRR), fees,
//! regulatory ceilings, diversification, categorized spending, financial
//! health score and comparison with French households of the same age.
//!
//! Everything is computed for a **scope**: each account has a weight (its
//! share for the selected people, see `people`), and the income and expense
//! lines are filtered by person.

pub mod categorize;
pub mod custom;
pub mod fee;
pub mod forecast;
pub mod joint_transfers;
pub mod profile;
pub mod split;

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::loan::LoanMonth;
use crate::model::{Account, AccountKind, Category, Cents, Valuation};
use crate::projection::{Assumption, default_assumption};
use crate::realestate::{Property, Usage};
use categorize::{KindAmount, Operation, Spending};
use profile::{ExpenseKind, FinanceProfile, IncomeKind, SavingsSource};

// ------------------------------------------------------------------ benchmarks

/// Contribution ceilings (excluding capitalized interest), in cents.
pub fn ceiling_cents(kind: AccountKind) -> Option<Cents> {
    match kind {
        AccountKind::LivretA => Some(22_950_00),
        AccountKind::Ldds => Some(12_000_00),
        AccountKind::Lep => Some(10_000_00),
        AccountKind::Pel => Some(61_200_00),
        AccountKind::Cel => Some(15_300_00),
        AccountKind::LivretJeune => Some(1_600_00),
        AccountKind::Pea => Some(150_000_00),
        // PEA + PEA-PME: €225,000 combined
        AccountKind::PeaPme => Some(225_000_00),
        _ => None,
    }
}

/// Official source of an envelope's ceiling (identifier from `src/lib/sources.ts`).
pub fn ceiling_source(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::LivretA => "livret_a",
        AccountKind::Ldds => "ldds",
        AccountKind::Lep => "lep",
        AccountKind::Pel => "pel",
        AccountKind::Cel => "cel",
        AccountKind::LivretJeune => "livret_jeune",
        _ => "pea",
    }
}

/// Shared ceiling of the PEA and PEA-PME of a single holder.
pub const PEA_GLOBAL_CEILING_CENTS: Cents = 225_000_00;

/// Debt-ratio threshold recommended by the HCSF.
pub const DEBT_RATIO_LIMIT: f64 = 0.35;
/// Deposit guarantee (FGDR) per institution and per person.
pub const DEPOSIT_GUARANTEE_CENTS: Cents = 100_000_00;

/// Median gross wealth of households by age of the reference person
/// (Insee, Histoire de vie et Patrimoine survey, early 2024; insee.fr/fr/statistiques/8894780,
/// read on 12/12/2026).
pub const INSEE_MEDIAN_BY_AGE: [(u32, u32, &str, Cents); 6] = [
    (0, 29, "moins de 30 ans", 26_100_00),
    (30, 39, "30 à 39 ans", 146_200_00),
    (40, 49, "40 à 49 ans", 215_200_00),
    (50, 59, "50 à 59 ans", 254_100_00),
    (60, 69, "60 à 69 ans", 245_000_00),
    (70, 200, "70 ans ou plus", 247_600_00),
];
/// Median across all ages, same source.
pub const INSEE_MEDIAN_ALL_CENTS: Cents = 205_100_00;

/// PEA of an adult child attached to their parents' tax household (F2385).
pub const PEA_ATTACHED_CHILD_CEILING_CENTS: Cents = 20_000_00;

// ------------------------------------------------------------------ inputs

/// Holders and tax households, for the rules that apply per person or per tax
/// household rather than per account.
#[derive(Debug, Clone, Default)]
pub struct HouseholdFacts {
    /// Every holder of each account (absent: the main holder alone).
    pub owners: HashMap<i64, Vec<i64>>,
    /// Tax household of each person, named after one of its members (absent: alone).
    pub tax_household: HashMap<i64, i64>,
    /// The tax household of a couple taxed jointly.
    pub joint_household: Option<i64>,
    /// Adult children presumably still attached to their parents' tax household.
    pub attached_children: HashSet<i64>,
    /// Uninvested cash of the brokerage accounts (PEA, securities account).
    pub cash: BTreeMap<i64, Cents>,
}

/// Everything the indicators need.
pub struct Inputs<'a> {
    pub accounts: &'a [Account],
    pub valuations: &'a [Valuation],
    pub properties: &'a [Property],
    /// Transactions of the current accounts (for categorized spending).
    pub operations: &'a [Operation],
    pub profile: &'a FinanceProfile,
    /// Weight of each account in the scope (0..1, absent = 0).
    pub weights: &'a HashMap<i64, f64>,
    /// Same for the operations: a joint account counts by what each person puts
    /// in, not by who owns it (`Store::flows`).
    pub flow_weights: &'a HashMap<i64, f64>,
    /// Share of each property declared for the IFI by the scope
    /// (`Ownership::ifi_share_of`); absent: same as `weights`.
    pub ifi_weights: &'a HashMap<i64, f64>,
    /// Selected people (already resolved: the household if nothing is chosen).
    pub persons: &'a [i64],
    /// People in the household.
    pub household: &'a [i64],
    /// Share of each account held by the whole household: a loan on a property
    /// several members own is paid like the other shared expenses.
    pub household_weights: &'a HashMap<i64, f64>,
    /// Return assumptions edited in the reference scenario of the projections.
    pub assumptions: &'a BTreeMap<AccountKind, Assumption>,
    /// Age of the reference person, if known.
    pub age: Option<u32>,
    pub today: NaiveDate,
    /// Annual taxable net salary from payslips, per person:
    /// takes precedence over the budget for the PER ceiling.
    pub salary_taxable: &'a BTreeMap<i64, Cents>,
    /// Annual self-employment professional income from invoices (after the micro
    /// allowance or under the real regime), per person: takes precedence over the budget.
    pub freelance_pro: &'a BTreeMap<i64, Cents>,
    /// Adults under 70 of the scope: each has a PER ceiling, even without
    /// professional income (the floor, service-public.gouv.fr F34982).
    pub per_adults: &'a [i64],
    /// Employer match on a PER collectif, deducted from each person's ceiling.
    pub per_match: &'a BTreeMap<i64, Cents>,
    /// MSCI World prices (euro ETF) to compare performance, if cached.
    pub msci_world: Option<&'a BTreeMap<NaiveDate, f64>>,
    /// Money reserved for savings projects, per account (projects::Summary):
    /// it is not counted in the emergency fund.
    pub reserved: &'a BTreeMap<i64, Cents>,
    /// Envelopes for recurring expenses, per account (projects::Summary):
    /// neither emergency fund nor available money.
    pub provisions: &'a BTreeMap<i64, Cents>,
    /// Envelopes without a specific account: they sit on the current accounts.
    pub provisions_unassigned_cents: Cents,
    /// Mandatory pensions of the selected people (source: `Store::pension_plans`).
    pub pensions: &'a [crate::retirement::PensionPlan],
    /// Main holder of each account (PEA, PER: individual accounts).
    /// Absent: account of the default holder.
    pub holders: &'a HashMap<i64, i64>,
    /// Income tax withheld at source each month on the budget's income
    /// (payslips, or the rate from the tax notice): the banks' debt ratio
    /// starts from pre-tax income.
    pub withholding_monthly_cents: Cents,
    /// Average fees of each account's holdings (`Store::line_fees`), for the single fee estimate.
    pub line_fees: &'a BTreeMap<i64, f64>,
    /// Standing orders (`Store::list_standing_orders`): take precedence
    /// over the series detected in the balance forecast.
    pub standing: &'a [crate::standing::StandingOrder],
    /// URSSAF contributions already due on paid invoices (scope).
    pub freelance_due_cents: Cents,
    /// Who earns what (income counted for its earner, contributions set apart).
    pub attribution: Option<&'a crate::ledger::Attribution>,
    /// Who holds what and who files taxes with whom.
    pub household_facts: &'a HouseholdFacts,
    /// Joint account: transfers to expect from each person (« Compte commun »).
    pub joint: Option<joint_transfers::JointInput<'a>>,
}

// ------------------------------------------------------------------ outputs

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Budget {
    pub income_monthly_cents: Cents,
    /// Salaries, pensions, rents…: regular income.
    pub recurring_income_monthly_cents: Cents,
    /// Bonuses, 13th month, profit-sharing… smoothed over 12 months.
    pub variable_income_monthly_cents: Cents,
    pub passive_income_monthly_cents: Cents,
    pub income_by_kind: Vec<KindAmount<IncomeKind>>,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub discretionary_monthly_cents: Cents,
    pub expenses_by_kind: Vec<KindAmount<ExpenseKind>>,
    /// Mortgage payments taken from the properties (if not entered by hand).
    pub auto_loan_monthly_cents: Cents,
    /// "Principal" part of loan payments: counted as savings in the rates.
    pub loan_principal_monthly_cents: Cents,
    /// Interest and borrower insurance of the month (amortization schedule): costs.
    pub loan_interest_monthly_cents: Cents,
    pub loan_insurance_monthly_cents: Cents,
    /// Properties with a loan running this month: the property page is the loan's reference.
    pub loan_account_ids: Vec<i64>,
    /// Income − expenses (cash available each month).
    pub savings_capacity_monthly_cents: Cents,
    /// Income − essential expenses: what is left to live on and save.
    pub remaining_to_live_monthly_cents: Cents,
    pub savings_rate: Option<f64>,
    /// Savings rate if only essential expenses were kept.
    pub max_savings_rate: Option<f64>,
    /// Savings rate on regular income only (without bonuses).
    pub savings_rate_without_bonus: Option<f64>,
    pub has_incomes: bool,
    pub has_expenses: bool,
    /// Filtered on some members: part of the shared expenses counted for them,
    /// the same as in the actual expenses (what they put in the joint account).
    pub shared_expense_share: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthSavings {
    pub month: String,
    pub savings_cents: Cents,
    /// Property received that month as a gift or an inheritance: neither savings
    /// nor a market effect.
    pub received_cents: Cents,
    pub rate: Option<f64>,
    /// No account had a value yet at the start of the month.
    pub unknown: bool,
}

/// Savings actually built up, measured on net worth (capital gains excluded).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Measured {
    pub months: Vec<MonthSavings>,
    pub last_12m_cents: Cents,
    /// Number of months actually measured out of the 12.
    pub months_known: u32,
    pub monthly_avg_cents: Option<Cents>,
    pub rate: Option<f64>,
    /// Investments without an "amount paid in": contributions and capital gains
    /// cannot be separated, so they are excluded from the measurement.
    pub excluded_accounts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Wealth {
    pub gross_cents: Cents,
    pub debt_cents: Cents,
    pub net_cents: Cents,
    /// Available current accounts and savings accounts (PEL excluded).
    pub liquid_cents: Cents,
    /// Everything except real estate.
    pub financial_cents: Cents,
    pub real_estate_net_cents: Cents,
    pub main_residence_net_cents: Cents,
    pub by_category: Vec<KindAmount<Category>>,
    /// Same before debts: the base of the diversification shares, which add up to
    /// 100 % whatever the loans.
    pub gross_by_category: Vec<KindAmount<Category>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Emergency {
    pub liquid_cents: Cents,
    pub monthly_expenses_cents: Cents,
    pub months: Option<f64>,
    pub target_months: f64,
    pub target_cents: Cents,
    /// Positive = shortfall, negative = surplus that could be invested.
    pub gap_cents: Cents,
    /// Cash reserved for savings projects, removed from `liquid_cents`.
    pub reserved_cents: Cents,
    /// Envelopes for recurring expenses, removed from `liquid_cents`.
    pub provisions_cents: Cents,
}

/// "True available": the current-account balance minus the money already
/// committed in it (outflows planned by month end, envelopes for recurring
/// expenses, shares reserved for projects, URSSAF contributions already due).
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Available {
    /// Current-account balance today (the same as the forecast balance).
    pub balance_cents: Cents,
    /// Envelopes sitting on the current accounts.
    pub provisions_cents: Cents,
    /// Shares of current accounts reserved for savings projects.
    pub projects_cents: Cents,
    /// Outflows planned by month end (standing and recurring transactions).
    pub upcoming_out_cents: Cents,
    /// URSSAF contributions on self-employment invoices already paid, not yet paid to URSSAF.
    pub urssaf_cents: Cents,
    /// Balance − planned outflows − envelopes − projects − URSSAF: what can really be spent.
    pub available_cents: Cents,
    /// All envelopes, wherever they sit (savings accounts included).
    pub all_provisions_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LoanLine {
    pub account_id: i64,
    pub name: String,
    /// Payment of the month, insurance included.
    pub monthly_cents: Cents,
    /// Of which interest and insurance (the rest is principal, hence savings).
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
    pub remaining_cents: Cents,
    /// Unknown for a consumer credit entered as an account.
    pub rate_pct: Option<f64>,
    pub end_date: Option<NaiveDate>,
}

/// Loan whose repayment is deferred: what it will add, and when.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeferredLoan {
    pub name: String,
    pub from: NaiveDate,
    /// Payment from that date, insurance included.
    pub monthly_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Debt {
    /// Monthly income used: before withholding tax, rents at 70 %.
    pub income_monthly_cents: Cents,
    /// "calculé comme les banques : …" (computed like the banks)
    pub income_basis: String,
    pub monthly_payments_cents: Cents,
    /// Of which consumer credits: budget lines, otherwise the average of the last
    /// three months of transactions.
    pub consumer_monthly_cents: Cents,
    pub ratio: Option<f64>,
    pub limit: f64,
    /// All debts, as in the net worth.
    pub remaining_cents: Cents,
    /// Loans still deferred, and the highest payments once they start: lenders
    /// look at that month, so the borrowing capacity does too.
    pub deferred: Vec<DeferredLoan>,
    pub peak_payments_cents: Cents,
    /// Debt ratio in that month, when a deferred loan raises it above today's.
    pub peak_ratio: Option<f64>,
    /// Outstanding principal / value of the properties.
    pub loan_to_value: Option<f64>,
    pub loans: Vec<LoanLine>,
    /// Additional monthly payment possible before 35 %.
    pub extra_capacity_monthly_cents: Option<Cents>,
    /// Amount borrowable over 20 and 25 years with that monthly payment (assumed rate).
    pub borrowing_capacity_20y_cents: Option<Cents>,
    pub borrowing_capacity_25y_cents: Option<Cents>,
    pub assumed_rate: f64,
    /// Month those market rates were read ("2026-11").
    pub assumed_rate_as_of: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fire {
    pub annual_spending_cents: Cents,
    pub withdrawal_rate: f64,
    pub target_cents: Cents,
    pub assets_cents: Cents,
    pub progress: Option<f64>,
    /// Monthly income the net worth can pay out today according to the rule.
    pub passive_income_monthly_cents: Cents,
    /// Expected real return (after inflation) of the selected assets.
    pub expected_real_return: f64,
    pub monthly_savings_cents: Cents,
    /// Loan principal repaid on a main residence that is left out of the assets,
    /// taken off the savings above: it builds a wealth that is not counted here.
    pub home_principal_monthly_cents: Cents,
    pub savings_source: SavingsSource,
    pub months_to_fire: Option<u32>,
    pub fire_date: Option<NaiveDate>,
    pub fire_age: Option<u32>,
    /// Net worth that, without any further contributions, would reach the target at 64.
    pub coast_target_cents: Option<Cents>,
    /// Effect of saving +€100/month on the date.
    pub months_saved_per_100: Option<i64>,
    /// Target without taking pensions into account (spending ÷ withdrawal rate).
    pub target_without_pension_cents: Cents,
    /// Planned mandatory pensions in scope (monthly net, today's euros),
    /// working until the planned retirement date.
    pub pension_monthly_cents: Option<Cents>,
    /// Earliest planned retirement.
    pub pension_start: Option<NaiveDate>,
    /// Target at the independence date (pensions are lower if one stops early).
    pub target_at_fire_cents: Option<Cents>,
    /// Pensions at that date (work stops at independence).
    pub pension_at_fire_monthly_cents: Option<Cents>,
    /// Age targeted by "Coast FIRE" (planned retirement, otherwise 64).
    pub coast_age: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AccountReturn {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
    /// Annualized internal rate of return, if at least 1 year of history.
    pub irr: Option<f64>,
    /// First statement the IRR starts from: gains made before are not in it.
    pub irr_since: Option<NaiveDate>,
    pub expected: f64,
    /// Same contributions placed on a Livret A, inflation-protected, or on the MSCI World.
    pub compare: Option<crate::securities::perf::Comparison>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Returns {
    pub expected_nominal: Option<f64>,
    pub expected_real: Option<f64>,
    pub irr: Option<f64>,
    pub accounts: Vec<AccountReturn>,
    /// Comparison of all investments (at least 1 year of history).
    pub compare: Option<crate::securities::perf::Comparison>,
    /// Current rates of savings accounts (no IRR: their return is their rate).
    pub livret_rates: Vec<LivretRate>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LivretRate {
    pub account_id: i64,
    pub rate: f64,
    pub source: crate::passive::rates::RateSource,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FeeLine {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub value_cents: Cents,
    pub fee: f64,
    pub estimated: bool,
    /// Where the rate comes from (entered, holdings, institution, market average).
    pub fee_source: fee::FeeSource,
    /// "frais habituels chez BoursoBank", "frais moyens des fonds"…
    pub fee_label: String,
    pub annual_cents: Cents,
    /// Opportunity cost over 20 years (cumulative effect of fees on compound interest).
    pub cost_20y_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fees {
    pub annual_cents: Cents,
    pub weighted_fee: Option<f64>,
    pub cost_20y_cents: Cents,
    pub accounts: Vec<FeeLine>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CeilingLine {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub limit_cents: Cents,
    pub used_cents: Cents,
    /// `used` comes from the amount paid in (otherwise from the value, interest included).
    pub from_invested: bool,
    pub fill: f64,
    pub room_cents: Cents,
    /// PEA of an adult child attached to their parents' tax household: ceiling of
    /// €20,000 as long as they are.
    pub attached_child: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Maturity {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub opened_on: Option<NaiveDate>,
    /// 8 years for the assurance vie, 5 years for the PEA.
    pub matures_on: Option<NaiveDate>,
    pub mature: bool,
    /// Opening date not entered: the first known value is used (the contract
    /// is at least that old, so the real maturity is earlier).
    pub opened_estimated: bool,
}

/// What a tax household can withdraw this year free of income tax from its
/// life-insurance contracts older than 8 years. One allowance for all of them;
/// the social levies remain due.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LifeInsuranceWithdrawal {
    /// Couple taxed jointly: €9,200 instead of €4,600.
    pub joint: bool,
    pub allowance_cents: Cents,
    /// Largest withdrawal covered, starting with the contracts with the smallest share of gains.
    pub withdrawal_cents: Cents,
    /// Gains inside that withdrawal.
    pub gains_cents: Cents,
    /// Contracts concerned, in the order used.
    pub accounts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PerCeiling {
    pub person_id: Option<i64>,
    pub professional_income_cents: Cents,
    pub ceiling_cents: Cents,
    /// Computed on the taxable net of the payslips (otherwise estimated from the budget).
    pub from_payslips: bool,
    /// Self-employment income computed from invoices.
    #[serde(default)]
    pub from_invoices: bool,
    /// Paid in this year into the person's PERs (increases of the total paid in).
    pub paid_this_year_cents: Cents,
    /// Paid in the previous year: what the last tax notice's ceiling has left.
    #[serde(default)]
    pub paid_last_year_cents: Cents,
    /// Remaining deductible this year: ceiling minus this year's contributions.
    pub room_cents: Cents,
    /// Minimum ceiling of the year: 10 % of the previous year's PASS.
    pub floor_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Ceilings {
    pub accounts: Vec<CeilingLine>,
    pub maturities: Vec<Maturity>,
    pub life_insurance: Vec<LifeInsuranceWithdrawal>,
    pub per: Vec<PerCeiling>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstitutionExposure {
    pub institution: String,
    pub deposits_cents: Cents,
    pub total_cents: Cents,
    /// Deposits of the person who has the most there (joint accounts split equally).
    pub max_person_cents: Cents,
    /// Someone is above the guarantee: €100,000 per person and per bank, and as
    /// much again for the Livret A, LDDS and LEP.
    pub over_guarantee: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Diversification {
    pub liquid_share: Option<f64>,
    pub real_estate_share: Option<f64>,
    pub market_share: Option<f64>,
    pub crypto_share: Option<f64>,
    pub largest_category: Option<KindAmount<Category>>,
    pub largest_category_share: Option<f64>,
    pub institutions: Vec<InstitutionExposure>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Runway {
    /// Months of everyday spending covered by liquid assets.
    pub liquid_months: Option<f64>,
    /// Months of essential spending covered by all financial assets.
    pub financial_months: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ScorePart {
    pub key: &'static str,
    pub label: &'static str,
    /// 0..1
    pub score: f64,
    pub weight: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Health {
    /// 0..100, absent if too little data.
    pub score: Option<u32>,
    pub parts: Vec<ScorePart>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Peers {
    pub age: u32,
    pub bracket: &'static str,
    pub median_gross_cents: Cents,
    pub gross_cents: Cents,
    pub ratio: f64,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Good,
    Info,
    Warning,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Insight {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// Where to fix or dig deeper: a screen, or an account field.
    pub action: Option<InsightAction>,
    /// Official source of the quoted figure: identifier in the single table
    /// `src/lib/sources.ts` (link shown under the alert).
    pub source: Option<&'static str>,
}

/// Link from an alert to the place where to act.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct InsightAction {
    pub label: String,
    /// Screen ("budget", "objectifs", "reglages"…) and optional tab.
    pub view: Option<String>,
    pub tab: Option<String>,
    /// Account to open, by id or by name, and field to highlight.
    pub account_id: Option<i64>,
    pub account_name: Option<String>,
    pub field: Option<String>,
}

impl InsightAction {
    fn view(label: &str, view: &str, tab: Option<&str>) -> Option<Self> {
        Some(Self {
            label: label.into(),
            view: Some(view.into()),
            tab: tab.map(Into::into),
            ..Default::default()
        })
    }
    fn account(label: &str, account_id: i64, field: &str) -> Option<Self> {
        Some(Self {
            label: label.into(),
            account_id: Some(account_id),
            field: Some(field.into()),
            ..Default::default()
        })
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Indicators {
    pub as_of: NaiveDate,
    pub budget: Budget,
    pub measured: Measured,
    pub spending: Spending,
    pub wealth: Wealth,
    pub emergency: Emergency,
    pub debt: Debt,
    pub fire: Fire,
    pub returns: Returns,
    pub fees: Fees,
    pub ceilings: Ceilings,
    pub diversification: Diversification,
    pub runway: Runway,
    pub health: Health,
    pub peers: Option<Peers>,
    pub insights: Vec<Insight>,
    /// Estimated real-estate wealth tax (IFI) (real-estate wealth in scope).
    pub ifi: Ifi,
    /// The reference savings rate, the only one displayed as such.
    pub savings: SavingsRate,
    /// Reference monthly spending (emergency fund, FIRE, runway).
    pub expenses: ExpenseBasis,
    /// Forecast balance of the current accounts (30 days, month end) and overdrafts.
    pub forecast: forecast::Forecast,
    /// True available of the current accounts (balance − envelopes − projects).
    pub available: Available,
}

/// Where a reference figure comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Bank transactions (at least 3 months).
    Operations,
    /// Net worth changes (contributions, principal repaid).
    #[serde(rename = "patrimoine")]
    NetWorth,
    /// Entered budget.
    Budget,
    #[serde(rename = "aucune")]
    Unavailable,
}

/// Single savings rate: transactions, otherwise net worth, otherwise budget.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SavingsRate {
    pub rate: Option<f64>,
    pub monthly_cents: Cents,
    pub income_monthly_cents: Cents,
    /// Money put in each month by other household members (or from one's
    /// untracked accounts): part of the resources the rate is measured on.
    #[serde(default)]
    pub contributions_monthly_cents: Cents,
    pub source: Source,
    /// Number of months the measurement covers.
    pub months: u32,
    /// Mortgage principal repaid each month, counted as savings
    /// (interest and insurance remain expenses).
    #[serde(default)]
    pub loan_principal_cents: Cents,
    /// Part of the expenses marked exceptional (monthly average): they are money
    /// spent, so they lower the rate, unlike a « usual month ».
    #[serde(default)]
    pub exceptional_monthly_cents: Cents,
}

/// Monthly spending used: actual from 3 months of transactions, otherwise budget.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExpenseBasis {
    pub monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub source: Source,
}

/// Months of transactions needed to prefer actuals over the entered budget.
pub const MIN_REAL_MONTHS: usize = 3;

/// What was put aside over a period, per month, and the rate on the resources.
/// The only place where it is computed: the reference rate and the Budget screen
/// both come from here.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Saved {
    /// Loan principal repaid: an expense in the statements, yet it builds wealth.
    pub loan_principal_cents: Cents,
    pub net_cents: Cents,
    /// Income plus what the others put in.
    pub resources_cents: Cents,
    pub rate: Option<f64>,
}

/// `expenses`: everything spent, exceptional expenses included; `mortgage_paid`:
/// the loan payments among them; `principal`: principal part of the schedule.
pub fn saved(
    income: Cents,
    contributions: Cents,
    expenses: Cents,
    mortgage_paid: Cents,
    principal: Cents,
) -> Saved {
    let principal = principal.clamp(0, mortgage_paid.max(0));
    let net = income + contributions - expenses + principal;
    // Rate on the resources: income plus what the others put in (otherwise
    // a partner paid on an untracked account would « save » over 100 %).
    let resources = income + contributions.max(0);
    Saved {
        loan_principal_cents: principal,
        net_cents: net,
        resources_cents: resources,
        rate: ratio(net as f64, resources as f64),
    }
}

fn savings_rate(budget: &Budget, measured: &Measured, spending: &Spending) -> SavingsRate {
    if spending.months.len() >= MIN_REAL_MONTHS
        && spending.avg_income_cents + spending.avg_co_holders_cents.max(0) > 0
    {
        // Loan payments are expenses in the statements; yet their "principal"
        // part builds wealth (the debt goes down): add it back.
        let paid = spending
            .avg_by_expense
            .iter()
            .find(|k| k.kind == ExpenseKind::Mortgage)
            .map_or(0, |k| k.amount_cents);
        let s = saved(
            spending.avg_income_cents,
            spending.avg_co_holders_cents,
            spending.avg_expense_cents + spending.avg_exceptional_cents,
            paid,
            budget.loan_principal_monthly_cents,
        );
        return SavingsRate {
            loan_principal_cents: s.loan_principal_cents,
            rate: s.rate,
            monthly_cents: s.net_cents,
            income_monthly_cents: spending.avg_income_cents,
            contributions_monthly_cents: spending.avg_co_holders_cents.max(0),
            source: Source::Operations,
            months: spending.months.len() as u32,
            exceptional_monthly_cents: spending.avg_exceptional_cents,
        };
    }
    // Measurement on usable net worth: 6 known months, 3 of them with a movement
    // (otherwise the statements are too sparse to reflect actual savings).
    let active = measured
        .months
        .iter()
        .filter(|m| !m.unknown && m.savings_cents != 0)
        .count();
    let usable = measured.months_known >= 6 && active >= 3 && budget.has_incomes;
    if let (Some(avg), true) = (measured.monthly_avg_cents, usable) {
        return SavingsRate {
            rate: measured.rate,
            monthly_cents: avg,
            income_monthly_cents: budget.income_monthly_cents,
            contributions_monthly_cents: 0,
            source: Source::NetWorth,
            months: measured.months_known,
            exceptional_monthly_cents: 0,
            loan_principal_cents: budget.loan_principal_monthly_cents,
        };
    }
    if budget.has_incomes {
        return SavingsRate {
            rate: budget.savings_rate,
            // Same rule as the rate: the principal repaid is savings.
            monthly_cents: budget.savings_capacity_monthly_cents
                + budget.loan_principal_monthly_cents,
            income_monthly_cents: budget.income_monthly_cents,
            contributions_monthly_cents: 0,
            source: Source::Budget,
            months: 0,
            exceptional_monthly_cents: 0,
            loan_principal_cents: budget.loan_principal_monthly_cents,
        };
    }
    SavingsRate {
        rate: None,
        monthly_cents: 0,
        income_monthly_cents: 0,
        contributions_monthly_cents: 0,
        source: Source::Unavailable,
        months: 0,
        exceptional_monthly_cents: 0,
        loan_principal_cents: 0,
    }
}

fn expense_basis(budget: &Budget, spending: &Spending) -> ExpenseBasis {
    if spending.months.len() >= MIN_REAL_MONTHS || (!budget.has_expenses && spending.operations > 0)
    {
        let essential = spending
            .avg_by_expense
            .iter()
            .filter(|k| k.kind.is_essential())
            .map(|k| k.amount_cents)
            .sum();
        return ExpenseBasis {
            monthly_cents: spending.avg_expense_cents,
            essential_monthly_cents: essential,
            source: Source::Operations,
        };
    }
    if budget.has_expenses {
        return ExpenseBasis {
            monthly_cents: budget.expenses_monthly_cents,
            essential_monthly_cents: budget.essential_monthly_cents,
            source: Source::Budget,
        };
    }
    ExpenseBasis {
        monthly_cents: 0,
        essential_monthly_cents: 0,
        source: Source::Unavailable,
    }
}

// ------------------------------------------------------------------ series

fn is_cash(kind: AccountKind) -> bool {
    kind.is_cash()
}

fn is_liquid(kind: AccountKind) -> bool {
    kind.is_liquid()
}

fn is_market(kind: AccountKind) -> bool {
    kind.is_market()
}

struct Track<'a> {
    account: &'a Account,
    points: Vec<(NaiveDate, Cents)>,
    invested: Vec<(NaiveDate, Cents)>,
    property: Option<&'a Property>,
    weight: f64,
}

impl Track<'_> {
    fn gross_at(&self, date: NaiveDate) -> Cents {
        let idx = self.points.partition_point(|(d, _)| *d <= date);
        if idx == 0 {
            return 0;
        }
        let (last, v) = self.points[idx - 1];
        if self.account.archived && idx == self.points.len() && date > last {
            return 0;
        }
        v
    }

    fn invested_at(&self, date: NaiveDate) -> Option<Cents> {
        let idx = self.invested.partition_point(|(d, _)| *d <= date);
        (idx > 0).then(|| self.invested[idx - 1].1)
    }

    fn first_date(&self) -> Option<NaiveDate> {
        self.points.first().map(|p| p.0)
    }

    fn loan_at(&self, date: NaiveDate) -> f64 {
        self.property
            .map_or(0.0, |p| p.loan_remaining_cents(date) as f64 * self.weight)
    }

    /// Weighted gross value (whole property × weight for real estate).
    fn gross(&self, date: NaiveDate) -> f64 {
        match self.property {
            Some(p) if date < p.purchase_date => 0.0,
            _ => self.gross_at(date) as f64 * self.weight,
        }
    }

    fn net(&self, date: NaiveDate) -> f64 {
        self.gross(date) - self.loan_at(date)
    }
}

fn tracks<'a>(inp: &Inputs<'a>) -> Vec<Track<'a>> {
    let props: HashMap<i64, &Property> = inp.properties.iter().map(|p| (p.account_id, p)).collect();
    let mut by_account: HashMap<i64, Vec<&Valuation>> = HashMap::new();
    for v in inp.valuations.iter().filter(|v| v.date <= inp.today) {
        by_account.entry(v.account_id).or_default().push(v);
    }
    inp.accounts
        .iter()
        .filter_map(|a| {
            let weight = inp.weights.get(&a.id).copied().unwrap_or(0.0);
            if weight <= 0.0 {
                return None;
            }
            let mut vals = by_account.remove(&a.id).unwrap_or_default();
            vals.sort_by_key(|v| v.date);
            Some(Track {
                account: a,
                points: vals.iter().map(|v| (v.date, v.value_cents)).collect(),
                invested: vals
                    .iter()
                    .filter_map(|v| Some((v.date, v.invested_cents?)))
                    .collect(),
                property: props.get(&a.id).copied(),
                weight,
            })
        })
        .collect()
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn ratio(a: f64, b: f64) -> Option<f64> {
    (b > 0.0).then(|| a / b)
}

// ------------------------------------------------------------------ budget

/// Share of the "household" lines attributed to the selection: 1 if the whole
/// household is selected, otherwise pro rata of personal income (failing that, of the number of people).
fn household_factor(inp: &Inputs) -> f64 {
    let all = inp.household.iter().all(|p| inp.persons.contains(p));
    if all || inp.household.is_empty() {
        return 1.0;
    }
    let personal = |pred: &dyn Fn(i64) -> bool| -> f64 {
        inp.profile
            .incomes
            .iter()
            .filter(|l| !inp.profile.in_payslips(l))
            .filter_map(|l| {
                l.person_id
                    .filter(|p| pred(*p))
                    .map(|_| l.frequency.monthly(l.amount_cents))
            })
            .sum()
    };
    let total = personal(&|p| inp.household.contains(&p));
    let mine = personal(&|p| inp.persons.contains(&p) && inp.household.contains(&p));
    if total > 0.0 {
        mine / total
    } else {
        let n = inp
            .persons
            .iter()
            .filter(|p| inp.household.contains(p))
            .count();
        n as f64 / inp.household.len() as f64
    }
}

/// Part of the shared expenses that counts for the selection: what it puts in the
/// joint account (average of the last twelve full months), exactly like the
/// actual expenses. `None` without a filter or without a joint account.
fn shared_expense_share(inp: &Inputs) -> Option<f64> {
    let at = inp.attribution.filter(|a| !a.scope.is_empty())?;
    if inp.household.iter().all(|p| inp.persons.contains(p)) {
        return None;
    }
    let j = inp
        .joint
        .as_ref()
        .and_then(|j| at.joint.get(&j.account_id))
        .or_else(|| at.joint.iter().min_by_key(|(id, _)| **id).map(|(_, j)| j))?;
    let current = month_start(inp.today);
    let keys: Vec<String> = (1..=12u32)
        .filter_map(|i| current.checked_sub_months(Months::new(i)))
        .map(|d| format!("{:04}-{:02}", d.year(), d.month()))
        .collect();
    let known: Vec<&String> = keys.iter().filter(|k| j.months.contains_key(*k)).collect();
    if known.is_empty() {
        return Some(j.weight(&keys[0], &at.scope));
    }
    Some(known.iter().map(|k| j.weight(k, &at.scope)).sum::<f64>() / known.len() as f64)
}

fn line_factor(person: Option<i64>, inp: &Inputs, hh: f64) -> f64 {
    match person {
        None => hh,
        Some(p) if inp.persons.contains(&p) => 1.0,
        Some(_) => 0.0,
    }
}

fn budget(inp: &Inputs, tracks: &[Track]) -> Budget {
    let hh = household_factor(inp);
    let mut by_income: BTreeMap<IncomeKind, f64> = BTreeMap::new();
    let (mut recurring, mut variable, mut passive) = (0.0, 0.0, 0.0);
    for l in inp
        .profile
        .incomes
        .iter()
        .filter(|l| !inp.profile.in_payslips(l))
    {
        let m = l.frequency.monthly(l.amount_cents) * line_factor(l.person_id, inp, hh);
        *by_income.entry(l.kind).or_default() += m;
        if l.kind.is_recurring() {
            recurring += m;
        } else {
            variable += m;
        }
        if l.kind.is_passive() {
            passive += m;
        }
    }
    let mut by_expense: BTreeMap<ExpenseKind, f64> = BTreeMap::new();
    let mut essential = 0.0;
    let shared = shared_expense_share(inp);
    let hh_expense = shared.unwrap_or(hh);
    for l in &inp.profile.expenses {
        let m = l.frequency.monthly(l.amount_cents) * line_factor(l.person_id, inp, hh_expense);
        *by_expense.entry(l.kind).or_default() += m;
        if l.is_essential() {
            essential += m;
        }
    }
    // Monthly payments of the mortgages entered with the properties, if the user
    // has not already put them in their expenses.
    let month = loan_month(inp, tracks, shared);
    let auto_loans = if by_expense.contains_key(&ExpenseKind::Mortgage) {
        0.0
    } else {
        month.total_cents() as f64
    };
    if auto_loans > 0.0 {
        *by_expense.entry(ExpenseKind::Mortgage).or_default() += auto_loans;
        essential += auto_loans;
    }
    let income = recurring + variable;
    let expenses: f64 = by_expense.values().sum();
    // Principal repaid each month builds wealth: it's savings (same convention
    // as the "measured" savings, which counts it too).
    let principal = loan_principal(tracks, inp.today);
    fn sort<K>(mut v: Vec<KindAmount<K>>) -> Vec<KindAmount<K>> {
        v.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
        v
    }
    Budget {
        income_monthly_cents: c(income),
        recurring_income_monthly_cents: c(recurring),
        variable_income_monthly_cents: c(variable),
        passive_income_monthly_cents: c(passive),
        income_by_kind: sort(
            by_income
                .into_iter()
                .map(|(kind, v)| KindAmount {
                    kind,
                    amount_cents: c(v),
                })
                .collect(),
        ),
        expenses_monthly_cents: c(expenses),
        essential_monthly_cents: c(essential),
        discretionary_monthly_cents: c(expenses - essential),
        expenses_by_kind: sort(
            by_expense
                .into_iter()
                .map(|(kind, v)| KindAmount {
                    kind,
                    amount_cents: c(v),
                })
                .collect(),
        ),
        auto_loan_monthly_cents: c(auto_loans),
        loan_principal_monthly_cents: c(principal),
        loan_interest_monthly_cents: month.interest_cents,
        loan_insurance_monthly_cents: month.insurance_cents,
        loan_account_ids: tracks
            .iter()
            .filter(|t| {
                t.weight > 0.0
                    && t.property
                        .is_some_and(|p| p.loan_month(inp.today).total_cents() > 0)
            })
            .map(|t| t.account.id)
            .collect(),
        savings_capacity_monthly_cents: c(income - expenses),
        remaining_to_live_monthly_cents: c(income - essential),
        savings_rate: (expenses > 0.0)
            .then_some(())
            .and(ratio(income - expenses + principal, income)),
        max_savings_rate: ratio(income - essential + principal, income),
        savings_rate_without_bonus: (expenses > 0.0)
            .then_some(())
            .and(ratio(recurring - expenses + principal, recurring)),
        has_incomes: income > 0.0,
        has_expenses: expenses > 0.0,
        shared_expense_share: shared,
    }
}

/// Principal repaid over the last month (savings part of the payments).
fn loan_principal(tracks: &[Track], today: NaiveDate) -> f64 {
    // The instalment's principal, as shown next to its interest and insurance.
    tracks
        .iter()
        .filter_map(|t| Some(t.property?.loan_month(today).principal_cents as f64 * t.weight))
        .sum()
}

/// Payment of the month for all properties (principal, interest, insurance), at
/// the share the selection pays.
fn loan_month(inp: &Inputs, tracks: &[Track], shared: Option<f64>) -> LoanMonth {
    let mut m = LoanMonth::default();
    for t in tracks {
        if let Some(p) = t.property {
            m.add(
                p.loan_month(inp.today)
                    .scaled(payment_share(inp, t, shared)),
            );
        }
    }
    m
}

/// Share of a property's loan payments: the share owned, except for a property
/// several household members own, whose loan is paid like the shared expenses.
fn payment_share(inp: &Inputs, t: &Track, shared: Option<f64>) -> f64 {
    let household = inp
        .household_weights
        .get(&t.account.id)
        .copied()
        .unwrap_or(t.weight);
    match shared {
        Some(s) if t.weight > 0.0 && t.weight < household - 1e-9 => household * s,
        _ => t.weight,
    }
}

// ------------------------------------------------------------------ measured savings

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Movements of the net worth between two dates that are not a market effect.
struct Moves {
    saved: f64,
    /// Properties received (gift, inheritance), loans taken over deducted.
    received: f64,
    /// At least one account was already followed.
    known: bool,
}

/// Savings built up between two dates, and accounts impossible to measure.
fn saved_between(
    tracks: &[Track],
    start: NaiveDate,
    end: NaiveDate,
    excluded: &mut Vec<String>,
) -> Moves {
    let mut total = 0.0;
    let mut received = 0.0;
    let mut any_known = false;
    for t in tracks {
        let Some(first) = t.first_date() else {
            continue;
        };
        if let Some(p) = t.property {
            // Principal repaid + down payment at purchase.
            any_known |= first <= start;
            total += t.loan_at(start) - t.loan_at(end);
            if p.purchase_date > start && p.purchase_date <= end {
                let loan = p.loan_amount_cents();
                if p.acquisition.is_free() {
                    // Nothing was paid for it: not savings. The duties left the
                    // accounts, hence are already deducted from what was saved.
                    received += (p.purchase_price_cents - loan).max(0) as f64 * t.weight;
                } else {
                    total += (p.total_cost_cents() - loan).max(0) as f64 * t.weight;
                }
            }
            continue;
        }
        if first > start {
            // Account appeared during the period: we don't know whether it is new.
            continue;
        }
        any_known = true;
        let kind = t.account.kind;
        if is_cash(kind) || kind == AccountKind::Credit {
            // For a loan, the principal repaid is savings (the debt rises back towards 0).
            total += (t.gross_at(end) - t.gross_at(start)) as f64 * t.weight;
        } else if is_market(kind) {
            match (t.invested_at(start), t.invested_at(end)) {
                (Some(a), Some(b)) => total += (b - a) as f64 * t.weight,
                (None, Some(b)) if t.gross_at(start) == 0 => total += b as f64 * t.weight,
                _ if t.gross_at(start) == t.gross_at(end) => {}
                _ => {
                    if !excluded.contains(&t.account.name) {
                        excluded.push(t.account.name.clone());
                    }
                }
            }
        }
    }
    Moves {
        saved: total,
        received,
        known: any_known,
    }
}

fn measured(tracks: &[Track], today: NaiveDate, income_monthly: f64) -> Measured {
    let current = month_start(today);
    let mut excluded = vec![];
    let mut months = vec![];
    for i in (1..=12u32).rev() {
        let start = current
            .checked_sub_months(Months::new(i))
            .unwrap_or(current);
        let end = start.checked_add_months(Months::new(1)).unwrap_or(current);
        // Difference between the day before the month and its last day.
        let Moves {
            saved,
            received,
            known,
        } = saved_between(
            tracks,
            start.pred_opt().unwrap_or(start),
            end.pred_opt().unwrap_or(end),
            &mut excluded,
        );
        months.push(MonthSavings {
            month: format!("{:04}-{:02}", start.year(), start.month()),
            savings_cents: if known { c(saved) } else { 0 },
            received_cents: c(received),
            rate: known.then_some(()).and(ratio(saved, income_monthly)),
            unknown: !known,
        });
    }
    let known: Vec<&MonthSavings> = months.iter().filter(|m| !m.unknown).collect();
    let total: Cents = known.iter().map(|m| m.savings_cents).sum();
    let n = known.len() as u32;
    let avg = (n > 0).then(|| total / n as Cents);
    Measured {
        last_12m_cents: total,
        months_known: n,
        monthly_avg_cents: avg,
        rate: avg.and_then(|a| ratio(a as f64, income_monthly)),
        excluded_accounts: excluded,
        months,
    }
}

// ------------------------------------------------------------------ net worth

fn wealth(tracks: &[Track], today: NaiveDate) -> Wealth {
    let (mut gross, mut debt, mut liquid, mut re, mut rp) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut by_cat: BTreeMap<Category, f64> = BTreeMap::new();
    let mut gross_by_cat: BTreeMap<Category, f64> = BTreeMap::new();
    for t in tracks {
        let g = t.gross(today);
        let l = t.loan_at(today);
        // A consumer loan (or an overdraft) is a debt, not a negative asset.
        if g < 0.0 {
            debt -= g;
        } else {
            gross += g;
            *gross_by_cat.entry(t.account.kind.category()).or_default() += g;
        }
        debt += l;
        *by_cat.entry(t.account.kind.category()).or_default() += g - l;
        if is_liquid(t.account.kind) {
            liquid += g;
        }
        if let Some(p) = t.property {
            re += g - l;
            if p.usage == Usage::MainResidence {
                rp += g - l;
            }
        }
    }
    let sorted = |m: BTreeMap<Category, f64>| {
        let mut v: Vec<_> = m
            .into_iter()
            .map(|(kind, v)| KindAmount {
                kind,
                amount_cents: c(v),
            })
            .filter(|k| k.amount_cents != 0)
            .collect();
        v.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
        v
    };
    let net = gross - debt;
    Wealth {
        // Shown side by side: gross − debts = net and financial + real estate =
        // net, to the cent (each rounded on its own, they could differ by one).
        gross_cents: c(net) + c(debt),
        debt_cents: c(debt),
        net_cents: c(net),
        liquid_cents: c(liquid),
        financial_cents: c(net) - c(re),
        real_estate_net_cents: c(re),
        main_residence_net_cents: c(rp),
        by_category: sorted(by_cat),
        gross_by_category: sorted(gross_by_cat),
    }
}

// ------------------------------------------------------------------ debt

/// Borrowable principal for a monthly payment, an annual rate and a duration.
pub fn borrowable(monthly: f64, annual_rate: f64, years: u32) -> f64 {
    let n = years as f64 * 12.0;
    let r = annual_rate / 12.0;
    if r == 0.0 {
        monthly * n
    } else {
        monthly * (1.0 - (1.0 + r).powf(-n)) / r
    }
}

/// Insurance assumed for the borrowing capacity: 0.30 % of the principal per year,
/// on top of the market rates of [`crate::rules::mortgage_rates`].
const ASSUMED_INSURANCE_RATE: f64 = 0.003;

/// Borrowable principal when the monthly payment must also cover the insurance.
pub fn borrowable_insured(monthly: f64, annual_rate: f64, years: u32) -> f64 {
    let per_euro = 1.0 / borrowable(1.0, annual_rate, years) + ASSUMED_INSURANCE_RATE / 12.0;
    monthly / per_euro
}

/// Income used for the debt ratio, computed like the banks:
/// income before withholding tax, rents counted at 70 %.
pub fn debt_income_cents(budget: &Budget, withholding_monthly_cents: Cents) -> Cents {
    let rents: Cents = budget
        .income_by_kind
        .iter()
        .filter(|k| k.kind == IncomeKind::Rents)
        .map(|k| k.amount_cents)
        .sum();
    budget.income_monthly_cents + withholding_monthly_cents.max(0)
        - c(rents as f64 * (1.0 - DEBT_RENT_SHARE))
}

/// Share of rents used by the banks (vacancy, charges).
pub const DEBT_RENT_SHARE: f64 = 0.70;
/// Label of the debt-ratio basis.
pub const DEBT_INCOME_BASIS: &str =
    "calculé comme les banques : revenus avant impôt, 70 % des loyers";

/// Average of an expense over the last three full months of transactions.
fn recent_monthly(spending: &Spending, kind: ExpenseKind) -> Cents {
    let recent = &spending.months[spending.months.len().saturating_sub(3)..];
    let total: Cents = recent
        .iter()
        .flat_map(|m| &m.by_expense)
        .filter(|k| k.kind == kind)
        .map(|k| k.amount_cents)
        .sum();
    c(total as f64 / recent.len().max(1) as f64)
}

/// Loan payments can be above the schedule by the insurance, when it was not
/// entered: beyond this, the transactions show something else.
const MAX_INSURANCE_GAP: f64 = 1.25;

fn debt(
    inp: &Inputs,
    tracks: &[Track],
    budget: &Budget,
    spending: &Spending,
    wealth: &Wealth,
) -> Debt {
    let today = inp.today;
    let shared = budget.shared_expense_share;
    let mut deferred = vec![];
    // Payments of every property loan on a date, at the share paid.
    let payments_on = |d: NaiveDate| -> Cents {
        tracks
            .iter()
            .filter_map(|t| {
                let p = t.property?;
                Some(
                    p.loans
                        .iter()
                        .map(|l| l.month_at(d).scaled(payment_share(inp, t, shared)))
                        .map(|m| m.total_cents())
                        .sum::<Cents>(),
                )
            })
            .sum()
    };
    let mut loans = vec![];
    let mut property_value = 0.0;
    for t in tracks {
        let Some(p) = t.property else { continue };
        property_value += t.gross(today);
        for (i, l) in p.loans.iter().enumerate() {
            let remaining = l.remaining_cents(today);
            if remaining <= 0 {
                continue;
            }
            let paid = payment_share(inp, t, shared);
            let month = l.month_at(today).scaled(paid);
            let name = if p.loans.len() > 1 {
                let label = if l.label.trim().is_empty() {
                    format!("prêt {}", i + 1)
                } else {
                    l.label.trim().to_owned()
                };
                format!("{} · {label}", t.account.name)
            } else {
                t.account.name.clone()
            };
            if let Some((from, m)) = l.after_deferral(today) {
                deferred.push(DeferredLoan {
                    name: name.clone(),
                    from,
                    monthly_cents: m.scaled(paid).total_cents(),
                });
            }
            loans.push(LoanLine {
                account_id: t.account.id,
                name,
                monthly_cents: month.total_cents(),
                interest_cents: month.interest_cents,
                insurance_cents: month.insurance_cents,
                remaining_cents: c(remaining as f64 * t.weight),
                rate_pct: Some(l.rate_pct),
                end_date: Some(l.end_date()),
            });
        }
    }
    let remaining: Cents = loans.iter().map(|l| l.remaining_cents).sum();
    let planned = |kind| -> Cents {
        budget
            .expenses_by_kind
            .iter()
            .filter(|k| k.kind == kind)
            .map(|k| k.amount_cents)
            .sum()
    };
    // Mortgages: the budget (which takes the schedules by itself). When no insurance
    // was entered, what the bank really debits includes it.
    let mut mortgage = planned(ExpenseKind::Mortgage);
    if budget.auto_loan_monthly_cents > 0 && budget.loan_insurance_monthly_cents == 0 {
        let debited = recent_monthly(spending, ExpenseKind::Mortgage);
        if debited > mortgage && debited as f64 <= mortgage as f64 * MAX_INSURANCE_GAP {
            mortgage = debited;
        }
    }
    // Consumer credits: the budget, otherwise what the transactions show.
    let consumer = match planned(ExpenseKind::ConsumerCredit) {
        0 => recent_monthly(spending, ExpenseKind::ConsumerCredit),
        x => x,
    };
    let owed: f64 = tracks
        .iter()
        .filter(|t| t.account.kind == AccountKind::Credit)
        .map(|t| -t.gross(today).min(0.0))
        .sum();
    for t in tracks
        .iter()
        .filter(|t| t.account.kind == AccountKind::Credit)
    {
        let left = -t.gross(today).min(0.0);
        if left < 1.0 {
            continue;
        }
        let monthly = consumer as f64 * left / owed;
        loans.push(LoanLine {
            account_id: t.account.id,
            name: t.account.name.clone(),
            monthly_cents: c(monthly),
            interest_cents: 0,
            insurance_cents: 0,
            remaining_cents: c(left),
            rate_pct: None,
            end_date: (monthly >= 1.0)
                .then(|| today.checked_add_months(Months::new((left / monthly).ceil() as u32)))
                .flatten(),
        });
    }
    let monthly = mortgage + consumer;
    let scheduled = payments_on(today);
    // Consumer credits still running on that date add up with the deferred loan.
    let consumer_on = |d: NaiveDate| -> Cents {
        let ended: Cents = loans
            .iter()
            .filter(|l| l.rate_pct.is_none() && l.end_date.is_some_and(|e| e <= d))
            .map(|l| l.monthly_cents)
            .sum();
        (consumer - ended).max(0)
    };
    let peak = deferred
        .iter()
        .map(|d| mortgage - scheduled + payments_on(d.from) + consumer_on(d.from))
        .max()
        .unwrap_or(0)
        .max(monthly);
    let income_cents = debt_income_cents(budget, inp.withholding_monthly_cents);
    let income = income_cents as f64;
    let extra = (income > 0.0).then(|| c((income * DEBT_RATIO_LIMIT - peak as f64).max(0.0)));
    let market = crate::rules::mortgage_rates();
    Debt {
        income_monthly_cents: income_cents,
        income_basis: DEBT_INCOME_BASIS.into(),
        monthly_payments_cents: monthly,
        consumer_monthly_cents: consumer,
        ratio: ratio(monthly as f64, income),
        limit: DEBT_RATIO_LIMIT,
        remaining_cents: wealth.debt_cents,
        peak_ratio: (peak > monthly)
            .then(|| ratio(peak as f64, income))
            .flatten(),
        deferred,
        peak_payments_cents: peak,
        loan_to_value: (remaining > 0)
            .then_some(())
            .and(ratio(remaining as f64, property_value)),
        loans,
        extra_capacity_monthly_cents: extra,
        borrowing_capacity_20y_cents: extra
            .map(|m| c(borrowable_insured(m as f64, market.rate_20y, 20))),
        borrowing_capacity_25y_cents: extra
            .map(|m| c(borrowable_insured(m as f64, market.rate_25y, 25))),
        assumed_rate: market.rate_25y,
        assumed_rate_as_of: market.as_of,
    }
}

// ------------------------------------------------------------------ IFI

/// IFI taxation threshold: net taxable real-estate wealth on January 1st.
pub const IFI_THRESHOLD_CENTS: Cents = 1_300_000_00;
/// IFI scale (art. 977 of the CGI): upper limits and rates.
const IFI_BRACKETS: [(f64, f64); 6] = [
    (800_000_00.0, 0.0),
    (1_300_000_00.0, 0.005),
    (2_570_000_00.0, 0.007),
    (5_000_000_00.0, 0.01),
    (10_000_000_00.0, 0.0125),
    (f64::MAX, 0.015),
];

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Ifi {
    /// Real estate and SCPI, main residence with a 30 % allowance, debts deducted.
    pub taxable_cents: Cents,
    pub duty_cents: Cents,
    pub main_home_allowance_cents: Cents,
    pub debts_cents: Cents,
    /// A dismembered property is involved: declared in full by the usufructuary.
    pub dismembered: bool,
}

/// IFI due for a net taxable wealth, including the reduction between €1.3M and €1.4M.
pub fn ifi_duty(taxable_cents: Cents) -> Cents {
    let p = taxable_cents as f64;
    // « supérieure à 1 300 000 € » (art. 964; service-public F138)
    if taxable_cents <= IFI_THRESHOLD_CENTS {
        return 0;
    }
    let mut duty = 0.0;
    let mut lower = 0.0;
    for (upper, rate) in IFI_BRACKETS {
        if p > lower {
            duty += (p.min(upper) - lower) * rate;
        }
        lower = upper;
    }
    if p < 1_400_000_00.0 {
        duty -= 17_500_00.0 - 0.0125 * p;
    }
    duty.max(0.0).round() as Cents
}

fn ifi(tracks: &[Track], weights: &HashMap<i64, f64>, today: NaiveDate) -> Ifi {
    let mut gross = 0.0;
    let mut allowance = 0.0;
    let mut debts = 0.0;
    let mut dismembered = false;
    for t in tracks {
        // dismembered: what is declared is not the economic share
        let declared = weights.get(&t.account.id).map_or(1.0, |w| w / t.weight);
        dismembered |= (declared - 1.0).abs() > 1e-6;
        match (t.property, t.account.kind) {
            (Some(p), _) => {
                let g = t.gross(today) * declared;
                gross += g;
                if p.usage == crate::realestate::Usage::MainResidence {
                    allowance += g * 0.30;
                }
                debts += t.loan_at(today) * declared;
            }
            // SCPI shares: real estate, counted in full
            (None, AccountKind::Scpi) => gross += t.gross(today) * declared,
            _ => {}
        }
    }
    let taxable = c((gross - allowance - debts).max(0.0));
    Ifi {
        taxable_cents: taxable,
        duty_cents: ifi_duty(taxable),
        main_home_allowance_cents: c(allowance),
        debts_cents: c(debts),
        dismembered,
    }
}

// ------------------------------------------------------------------ returns

/// Annualized internal rate of return of dated flows (negative = contribution).
pub fn xirr(flows: &[(NaiveDate, f64)]) -> Option<f64> {
    let t0 = flows.iter().map(|f| f.0).min()?;
    let npv = |r: f64| -> f64 {
        flows
            .iter()
            .map(|(d, v)| v / (1.0 + r).powf((*d - t0).num_days() as f64 / 365.25))
            .sum()
    };
    let (mut lo, mut hi) = (-0.99, 10.0);
    let (flo, fhi) = (npv(lo), npv(hi));
    if !(flo.is_finite() && fhi.is_finite()) || flo.signum() == fhi.signum() {
        return None;
    }
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        let f = npv(mid);
        if f.signum() == flo.signum() {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-7 {
            break;
        }
    }
    Some((lo + hi) / 2.0)
}

/// Flows of an account: value at the first statement with a known paid-in amount,
/// subsequent contributions, current value.
fn account_flows(t: &Track, today: NaiveDate) -> Option<Vec<(NaiveDate, f64)>> {
    let (d0, i0) = *t.invested.first()?;
    if (today - d0).num_days() < 365 {
        return None;
    }
    let mut flows = vec![(d0, -(t.gross_at(d0) as f64))];
    let mut prev = i0;
    for &(d, i) in &t.invested[1..] {
        if i != prev {
            flows.push((d, -((i - prev) as f64)));
            prev = i;
        }
    }
    flows.push((today, t.gross_at(today) as f64));
    Some(flows)
}

/// Contributions (positive) taken from an IRR's flows, without the final value.
fn deposits_of(flows: &[(NaiveDate, f64)]) -> Vec<(NaiveDate, f64)> {
    flows[..flows.len().saturating_sub(1)]
        .iter()
        .map(|(d, v)| (*d, -v))
        .collect()
}

/// Gross return expected from an account: the reference scenario's assumption, the
/// account's own rate, otherwise the default. The same order as the projections.
fn expected_return(inp: &Inputs, a: &Account) -> f64 {
    crate::projection::gross_return(
        a.kind,
        inp.profile.accounts.get(&a.id),
        inp.assumptions,
        inp.profile.inflation,
        inp.today,
    )
}

fn returns(inp: &Inputs, tracks: &[Track]) -> Returns {
    let (today, inflation, msci) = (inp.today, inp.profile.inflation, inp.msci_world);
    let mut accounts = vec![];
    let mut all_flows = vec![];
    // Accounts behind the overall comparison, with the date their flows start.
    let mut compared: Vec<(&Track, NaiveDate)> = vec![];
    let (mut wsum, mut vsum) = (0.0, 0.0);
    for t in tracks {
        let value = t.net(today);
        let expected = expected_return(inp, t.account);
        if value > 0.0 {
            wsum += value * expected;
            vsum += value;
        }
        if !is_market(t.account.kind) || value <= 0.0 {
            continue;
        }
        let flows = account_flows(t, today);
        let irr = flows.as_deref().and_then(xirr);
        let irr_since = irr.and(flows.as_ref()).and_then(|f| f.first()).map(|f| f.0);
        let compare = flows.as_deref().and_then(|f| {
            let last = f.last()?.1;
            let deposits: Vec<(NaiveDate, f64)> = deposits_of(f)
                .into_iter()
                .map(|(d, v)| (d, v * t.weight))
                .collect();
            let tax = (t.account.kind == AccountKind::Cto)
                .then_some(crate::securities::perf::FLAT_TAX_2026);
            crate::securities::perf::compare(
                &deposits,
                last * t.weight,
                today,
                inflation,
                msci,
                tax,
            )
        });
        if let Some(f) = flows {
            if let Some(first) = f.first() {
                compared.push((t, first.0));
            }
            all_flows.extend(f.into_iter().map(|(d, v)| (d, v * t.weight)));
        }
        let invested = t.invested_at(today).map(|i| c(i as f64 * t.weight));
        accounts.push(AccountReturn {
            account_id: t.account.id,
            name: t.account.name.clone(),
            kind: t.account.kind,
            value_cents: c(value),
            invested_cents: invested,
            gain_cents: invested.map(|i| c(value) - i),
            irr,
            irr_since,
            expected,
            compare,
        });
    }
    accounts.sort_by_key(|a| std::cmp::Reverse(a.value_cents));
    let compare = (!all_flows.is_empty())
        .then(|| {
            all_flows.sort_by_key(|f| f.0);
            let value: f64 = all_flows
                .iter()
                .filter(|f| f.0 == today && f.1 > 0.0)
                .map(|f| f.1)
                .sum();
            let deposits: Vec<(NaiveDate, f64)> = all_flows
                .iter()
                .filter(|f| !(f.0 == today && f.1 > 0.0))
                .map(|(d, v)| (*d, -v))
                .collect();
            // Only securities accounts: the after-flat-tax line also applies to the total.
            let tax = accounts
                .iter()
                .all(|a| a.kind == AccountKind::Cto)
                .then_some(crate::securities::perf::FLAT_TAX_2026);
            crate::securities::perf::compare(&deposits, value, today, inflation, msci, tax).map(
                |mut c| {
                    // Actual value on a date: the accounts already followed then.
                    let value_at = |at: NaiveDate| {
                        let started: Vec<&(&Track, NaiveDate)> =
                            compared.iter().filter(|(_, from)| *from <= at).collect();
                        (!started.is_empty()).then(|| {
                            started
                                .iter()
                                .map(|(t, _)| t.gross_at(at) as f64 * t.weight)
                                .sum()
                        })
                    };
                    c.curve =
                        crate::securities::perf::curve(&deposits, today, inflation, msci, value_at);
                    c
                },
            )
        })
        .flatten();
    let expected = ratio(wsum, vsum);
    Returns {
        expected_nominal: expected,
        expected_real: expected.map(|e| (1.0 + e) / (1.0 + inflation) - 1.0),
        irr: xirr(&all_flows),
        accounts,
        compare,
        livret_rates: vec![],
    }
}

// ------------------------------------------------------------------ fees

fn fees(
    tracks: &[Track],
    profile: &FinanceProfile,
    line_fees: &BTreeMap<i64, f64>,
    today: NaiveDate,
) -> Fees {
    let mut lines = vec![];
    for t in tracks.iter().filter(|t| is_market(t.account.kind)) {
        let value = t.net(today);
        if value <= 0.0 {
            continue;
        }
        let est = fee::for_account(&t.account, profile, line_fees);
        let fee = est.rate;
        let r = default_assumption(t.account.kind, today).annual_return;
        let cost = value * ((1.0 + r).powi(20) - (1.0 + r - fee).powi(20));
        lines.push(FeeLine {
            account_id: t.account.id,
            name: t.account.name.clone(),
            kind: t.account.kind,
            value_cents: c(value),
            fee,
            estimated: est.estimated(),
            fee_source: est.source,
            fee_label: est.label,
            annual_cents: c(value * fee),
            cost_20y_cents: c(cost),
        });
    }
    lines.sort_by_key(|l| std::cmp::Reverse(l.annual_cents));
    let annual: Cents = lines.iter().map(|l| l.annual_cents).sum();
    // Cryptos have no management fee: counting them would dilute the average of
    // the accounts that do.
    let managed = |f: fn(&FeeLine) -> Cents| {
        lines
            .iter()
            .filter(|l| l.kind != AccountKind::Crypto)
            .map(f)
            .sum::<Cents>() as f64
    };
    Fees {
        annual_cents: annual,
        weighted_fee: ratio(managed(|l| l.annual_cents), managed(|l| l.value_cents)),
        cost_20y_cents: lines.iter().map(|l| l.cost_20y_cents).sum(),
        accounts: lines,
    }
}

// ------------------------------------------------------------------ ceilings

/// Shares the yearly allowance of each tax household between its mature contracts
/// `(tax household, name, value, invested)`.
fn life_insurance_withdrawals(
    contracts: Vec<(Option<i64>, String, Cents, Cents)>,
    joint_household: Option<i64>,
) -> Vec<LifeInsuranceWithdrawal> {
    let mut households: BTreeMap<Option<i64>, Vec<(String, f64, f64)>> = BTreeMap::new();
    for (household, name, value, invested) in contracts {
        if value > invested && invested > 0 {
            households
                .entry(household)
                .or_default()
                .push((name, value as f64, (value - invested) as f64));
        }
    }
    households
        .into_iter()
        .map(|(household, mut list)| {
            let joint = household.is_some() && household == joint_household;
            let allowance = crate::projection::life_insurance_allowance_cents(joint);
            list.sort_by(|a, b| (a.2 / a.1).total_cmp(&(b.2 / b.1)));
            let (mut left, mut withdrawal, mut names) = (allowance as f64, 0.0, vec![]);
            for (name, value, gains) in list {
                if left < 1.0 {
                    break;
                }
                let used = gains.min(left);
                withdrawal += value * used / gains;
                left -= used;
                names.push(name);
            }
            LifeInsuranceWithdrawal {
                joint,
                allowance_cents: allowance,
                withdrawal_cents: c(withdrawal),
                gains_cents: allowance - c(left),
                accounts: names,
            }
        })
        .collect()
}

/// Tax milestone of an envelope: 8 years for the assurance vie, 5 years for the PEA.
pub fn maturity_years(kind: AccountKind) -> Option<u32> {
    match kind {
        AccountKind::LifeInsurance => Some(8),
        AccountKind::Pea | AccountKind::PeaPme => Some(5),
        _ => None,
    }
}

/// Date of the tax milestone (ceilings and maturities, reminders).
pub fn matures_on(kind: AccountKind, opened: NaiveDate) -> Option<NaiveDate> {
    opened.checked_add_months(Months::new(maturity_years(kind)? * 12))
}

fn ceilings(tracks: &[Track], inp: &Inputs) -> Ceilings {
    let today = inp.today;
    let mut accounts = vec![];
    let mut maturities = vec![];
    let mut contracts = vec![];
    // PEA and PEA-PME: the ceiling is assessed on the highest total paid in (a
    // withdrawal does not free up room), and the two plans of a single holder
    // share €225,000.
    let holder = |id: i64| inp.holders.get(&id).copied();
    let mut pea_used: HashMap<(Option<i64>, AccountKind), Cents> = HashMap::new();
    let used_of = |t: &Track| -> (Cents, bool) {
        let invested = t.invested.iter().map(|(_, v)| *v).max();
        match (t.account.kind, invested) {
            (AccountKind::Pea | AccountKind::PeaPme, Some(max)) => (max, true),
            (_, _) => match t.invested_at(today) {
                Some(i) => (i, true),
                None => (t.gross_at(today), false),
            },
        }
    };
    for t in tracks.iter().filter(|t| {
        !t.account.archived && matches!(t.account.kind, AccountKind::Pea | AccountKind::PeaPme)
    }) {
        *pea_used
            .entry((holder(t.account.id), t.account.kind))
            .or_default() += used_of(t).0;
    }
    for t in tracks.iter().filter(|t| !t.account.archived) {
        let kind = t.account.kind;
        if let Some(mut limit) = ceiling_cents(kind) {
            // The ceiling is per account (hence per holder): no weighting.
            let (used, from_invested) = used_of(t);
            let h = holder(t.account.id);
            let attached_child = kind == AccountKind::Pea
                && h.is_some_and(|p| inp.household_facts.attached_children.contains(&p));
            if attached_child {
                limit = PEA_ATTACHED_CHILD_CEILING_CENTS;
            }
            let room = match kind {
                AccountKind::Pea | AccountKind::PeaPme => {
                    let pea = pea_used.get(&(h, AccountKind::Pea)).copied().unwrap_or(0);
                    let pme = pea_used
                        .get(&(h, AccountKind::PeaPme))
                        .copied()
                        .unwrap_or(0);
                    let global = PEA_GLOBAL_CEILING_CENTS - pea - pme;
                    if kind == AccountKind::Pea {
                        (limit - used).min(global)
                    } else {
                        global
                    }
                }
                _ => limit - used,
            }
            .max(0);
            accounts.push(CeilingLine {
                account_id: t.account.id,
                name: t.account.name.clone(),
                kind,
                limit_cents: limit,
                used_cents: used,
                from_invested,
                fill: (limit - room) as f64 / limit as f64,
                room_cents: room,
                attached_child,
            });
        }
        if maturity_years(kind).is_none() {
            continue;
        }
        let typed = inp
            .profile
            .accounts
            .get(&t.account.id)
            .and_then(|m| m.opened_on);
        let opened = typed.or_else(|| t.first_date());
        let matures = opened.and_then(|o| matures_on(kind, o));
        let mature = matures.is_some_and(|m| m <= today);
        if kind == AccountKind::LifeInsurance
            && mature
            && let Some(invested) = t.invested_at(today)
        {
            let household = holder(t.account.id)
                .map(|p| *inp.household_facts.tax_household.get(&p).unwrap_or(&p));
            contracts.push((
                household,
                t.account.name.clone(),
                t.gross_at(today),
                invested,
            ));
        }
        maturities.push(Maturity {
            account_id: t.account.id,
            name: t.account.name.clone(),
            kind,
            opened_on: opened,
            matures_on: matures,
            mature,
            opened_estimated: typed.is_none() && opened.is_some(),
        });
    }
    // PER ceiling: 10 % of earned income net of the 10 % allowance,
    // between 10 % and 8 × 10 % of the previous year's PASS. Salaries are
    // entered as "net paid" (after withholding tax): we go back up to taxable
    // net with a conservative factor, then apply the 10 % allowance.
    // Self-employment income has no 10 % allowance.
    const NET_PAID_TO_TAXABLE: f64 = 1.10;
    // Per person: taxable salaries, self-employment income.
    let mut pro: BTreeMap<Option<i64>, (f64, f64)> = inp
        .per_adults
        .iter()
        .map(|p| (Some(*p), (0.0, 0.0)))
        .collect();
    let hh = household_factor(inp);
    // Payslips give the real taxable net: they replace the person's
    // salaries and bonuses from the budget.
    let from_slips: Vec<i64> = inp
        .salary_taxable
        .keys()
        .copied()
        .filter(|p| inp.persons.contains(p))
        .collect();
    for p in &from_slips {
        pro.entry(Some(*p)).or_default().0 += inp.salary_taxable[p] as f64;
    }
    // Invoices give the real self-employment income (after the micro allowance):
    // they replace the "Revenu d'indépendant" line of the budget.
    let from_invoices: Vec<i64> = inp
        .freelance_pro
        .keys()
        .copied()
        .filter(|p| inp.persons.contains(p))
        .collect();
    for p in &from_invoices {
        pro.entry(Some(*p)).or_default().1 += inp.freelance_pro[p] as f64;
    }
    for l in inp
        .profile
        .incomes
        .iter()
        .filter(|l| l.kind.is_professional())
    {
        if l.kind != IncomeKind::SelfEmployed
            && l.person_id.is_some_and(|p| from_slips.contains(&p))
        {
            continue;
        }
        if l.kind == IncomeKind::SelfEmployed
            && l.person_id.is_some_and(|p| from_invoices.contains(&p))
        {
            continue;
        }
        let f = line_factor(l.person_id, inp, hh);
        if f > 0.0 {
            let annual = l.amount_cents as f64 * l.frequency.per_year() * f;
            let e = pro.entry(l.person_id).or_default();
            if l.kind == IncomeKind::SelfEmployed {
                e.1 += annual;
            } else {
                e.0 += annual * NET_PAID_TO_TAXABLE;
            }
        }
    }
    let (floor, _) = crate::rules::per_bounds(today.year());
    // This year's contributions to each holder's PERs.
    let mut paid: BTreeMap<Option<i64>, (Cents, Cents)> = BTreeMap::new();
    for t in tracks.iter().filter(|t| t.account.kind == AccountKind::Per) {
        let opened = inp
            .profile
            .accounts
            .get(&t.account.id)
            .and_then(|m| m.opened_on);
        let in_year = |y: i32| {
            crate::deposits::paid_in_year(&t.invested, y, opened.is_some_and(|o| o.year() == y))
        };
        let e = paid.entry(holder(t.account.id)).or_default();
        e.0 += in_year(today.year());
        e.1 += in_year(today.year() - 1);
    }
    let mut per: Vec<PerCeiling> = pro
        .into_iter()
        .map(|(person_id, (salaries, self_employed))| {
            let matched = person_id.and_then(|p| inp.per_match.get(&p)).copied();
            let ceiling = (crate::salary::per_ceiling_with(
                c(salaries),
                c(self_employed),
                today.year(),
            ) - matched.unwrap_or(0))
            .max(0);
            let (p, last) = paid.get(&person_id).copied().unwrap_or_default();
            PerCeiling {
                person_id,
                professional_income_cents: c(salaries + self_employed),
                ceiling_cents: ceiling,
                from_payslips: person_id.is_some_and(|p| from_slips.contains(&p)),
                from_invoices: person_id.is_some_and(|p| from_invoices.contains(&p)),
                paid_this_year_cents: p,
                paid_last_year_cents: last,
                room_cents: (ceiling - p).max(0),
                floor_cents: floor,
            }
        })
        .collect();
    // PER without a known holder: contributions assigned to the first ceiling that doesn't already have them.
    if let Some((p, last)) = paid.get(&None).copied().filter(|p| p.0 > 0 || p.1 > 0)
        && !per.iter().any(|x| x.person_id.is_none())
        && let Some(first) = per.first_mut()
    {
        first.paid_this_year_cents += p;
        first.paid_last_year_cents += last;
        first.room_cents = (first.ceiling_cents - first.paid_this_year_cents).max(0);
    }
    Ceilings {
        accounts,
        maturities,
        life_insurance: life_insurance_withdrawals(
            contracts,
            inp.household_facts.joint_household,
        ),
        per,
    }
}

// ------------------------------------------------------------------ diversification

fn diversification(tracks: &[Track], wealth: &Wealth, inp: &Inputs) -> Diversification {
    let today = inp.today;
    // Before debts: with loans, shares of the net worth would exceed 100 %.
    let gross = wealth.gross_cents as f64;
    let cat = |k: Category| {
        wealth
            .gross_by_category
            .iter()
            .find(|x| x.kind == k)
            .map_or(0, |x| x.amount_cents) as f64
    };
    let market = cat(Category::Stocks) + cat(Category::InsuranceAndRetirement);
    #[derive(Default)]
    struct Exposure {
        deposits: f64,
        total: f64,
        /// Deposits of each person: (FGDR guarantee, State guarantee of the
        /// Livret A, LDDS and LEP), €100,000 each.
        persons: HashMap<Option<i64>, (f64, f64)>,
    }
    let mut inst: BTreeMap<String, Exposure> = BTreeMap::new();
    for t in tracks.iter().filter(|t| t.property.is_none()) {
        let name = if t.account.institution.trim().is_empty() {
            "Sans établissement".to_string()
        } else {
            t.account.institution.trim().to_string()
        };
        let e = inst.entry(name).or_default();
        let v = t.net(today);
        e.total += v;
        let whole = t.gross_at(today) as f64;
        let (fgdr, state) = match t.account.kind {
            AccountKind::CurrentAccount
            | AccountKind::Pel
            | AccountKind::Cel
            | AccountKind::LivretJeune
            | AccountKind::OtherSavingsAccount => {
                e.deposits += v;
                (whole, 0.0)
            }
            AccountKind::LivretA | AccountKind::Ldds | AccountKind::Lep => (0.0, whole),
            // The cash of a brokerage account held in a bank counts with the deposits.
            AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto => {
                let cash = inp.household_facts.cash.get(&t.account.id).copied();
                let cash = cash.unwrap_or(0) as f64;
                e.deposits += cash * t.weight;
                (cash, 0.0)
            }
            _ => continue,
        };
        // A joint account is shared equally between its holders (garantiedesdepots.fr).
        let owners: Vec<Option<i64>> = match inp.household_facts.owners.get(&t.account.id) {
            Some(o) if !o.is_empty() => o.iter().map(|p| Some(*p)).collect(),
            _ => vec![inp.holders.get(&t.account.id).copied()],
        };
        let n = owners.len() as f64;
        for p in owners {
            if p.is_some_and(|p| !inp.persons.contains(&p)) {
                continue;
            }
            let x = e.persons.entry(p).or_default();
            x.0 += fgdr / n;
            x.1 += state / n;
        }
    }
    let limit = DEPOSIT_GUARANTEE_CENTS as f64;
    let mut institutions: Vec<_> = inst
        .into_iter()
        .map(|(institution, e)| {
            let max = |f: fn(&(f64, f64)) -> f64| e.persons.values().map(f).fold(0.0, f64::max);
            let (fgdr, state) = (max(|x| x.0), max(|x| x.1));
            InstitutionExposure {
                institution,
                deposits_cents: c(e.deposits),
                total_cents: c(e.total),
                max_person_cents: c(if state > limit { fgdr.max(state) } else { fgdr }),
                over_guarantee: fgdr > limit || state > limit,
            }
        })
        .filter(|i| i.total_cents != 0)
        .collect();
    institutions.sort_by_key(|i| std::cmp::Reverse(i.total_cents));
    let largest = wealth.gross_by_category.first().cloned();
    Diversification {
        liquid_share: ratio(wealth.liquid_cents as f64, gross),
        real_estate_share: ratio(cat(Category::RealEstate), gross),
        market_share: ratio(market, gross),
        crypto_share: ratio(cat(Category::Crypto), gross),
        largest_category_share: largest
            .as_ref()
            .and_then(|l| ratio(l.amount_cents as f64, gross)),
        largest_category: largest,
        institutions,
    }
}

// ------------------------------------------------------------------ FIRE

/// Months to go from `assets` to `target` with an annual real return and
/// constant monthly savings (in today's euros). `None` beyond 80 years.
pub fn months_to_target(assets: f64, target: f64, real_return: f64, monthly: f64) -> Option<u32> {
    if assets >= target {
        return Some(0);
    }
    let r = (1.0 + real_return).powf(1.0 / 12.0) - 1.0;
    let mut a = assets;
    for m in 1..=960 {
        a = a * (1.0 + r) + monthly;
        if a >= target {
            return Some(m);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn fire(
    inp: &Inputs,
    tracks: &[Track],
    wealth: &Wealth,
    budget: &Budget,
    measured: &Measured,
    expenses: &ExpenseBasis,
    savings: &SavingsRate,
    fees: &Fees,
) -> Fire {
    let p = inp.profile;
    let annual = p
        .fire_annual_spending_cents
        .map(|x| x as f64)
        .unwrap_or(expenses.monthly_cents as f64 * 12.0);
    let target = annual / p.withdrawal_rate;
    let assets = if p.fire_include_main_residence {
        wealth.net_cents as f64
    } else {
        (wealth.net_cents - wealth.main_residence_net_cents) as f64
    };
    // Expected return of the selected assets.
    let (mut w, mut v) = (0.0, 0.0);
    for t in tracks {
        if !p.fire_include_main_residence
            && t.property
                .is_some_and(|pr| pr.usage == Usage::MainResidence)
        {
            continue;
        }
        let val = t.net(inp.today);
        if val > 0.0 {
            w += val * expected_return(inp, t.account);
            v += val;
        }
    }
    // Return net of the investments' actual fees.
    let nominal = if v > 0.0 {
        w / v - fees.annual_cents as f64 / v
    } else {
        0.0
    };
    let real = (1.0 + nominal) / (1.0 + p.inflation) - 1.0;
    // Usable measurement: at least 6 known months, 3 of them with a movement
    // (otherwise the statements are too sparse to reflect actual savings).
    let active = measured
        .months
        .iter()
        .filter(|m| !m.unknown && m.savings_cents != 0)
        .count();
    let usable = measured
        .monthly_avg_cents
        .filter(|_| measured.months_known >= 6 && active >= 3);
    let (monthly, source) = match (p.savings_source, usable) {
        // Automatic: the reference savings rate (transactions, net worth or budget).
        (SavingsSource::Auto, _) if savings.source != Source::Unavailable => (
            savings.monthly_cents as f64,
            if savings.source == Source::Budget {
                SavingsSource::Declared
            } else {
                SavingsSource::Measured
            },
        ),
        (SavingsSource::Declared, _) | (SavingsSource::Auto, None) => (
            (budget.savings_capacity_monthly_cents + budget.loan_principal_monthly_cents) as f64,
            SavingsSource::Declared,
        ),
        (_, Some(m)) => (m as f64, SavingsSource::Measured),
        (SavingsSource::Measured, None) => (0.0, SavingsSource::Measured),
    };
    let monthly = monthly.max(0.0);
    // Every measure of the savings counts the loan principal repaid. On a main
    // residence left out of the assets it builds equity that is not in them: adding
    // it to them each month would bring the date forward for no reason.
    let home_principal = if p.fire_include_main_residence {
        0.0
    } else {
        tracks
            .iter()
            .filter_map(|t| {
                let pr = t.property?;
                (pr.usage == Usage::MainResidence)
                    .then(|| pr.loan_month(inp.today).principal_cents as f64 * t.weight)
            })
            .sum::<f64>()
            .clamp(0.0, monthly)
    };
    let monthly = monthly - home_principal;
    // Pensions: they take over from spending at their start date. If work
    // stops earlier, they are lower (fewer quarters and points).
    let plans = inp.pensions;
    let required_at = |date: NaiveDate| -> f64 {
        if plans.is_empty() {
            return target;
        }
        let streams: Vec<&crate::retirement::PensionStream> =
            plans.iter().map(|pl| pl.stopping_in(date.year())).collect();
        crate::retirement::required_capital(annual, p.withdrawal_rate, real, date, &streams)
    };
    let target_now = required_at(inp.today);
    let months_to = |extra: f64| -> Option<u32> {
        if annual <= 0.0 {
            return None;
        }
        if plans.is_empty() {
            return months_to_target(assets, target, real, monthly + extra);
        }
        let r = (1.0 + real).powf(1.0 / 12.0) - 1.0;
        let mut a = assets;
        let mut need = target_now;
        for m in 0..=960u32 {
            if m > 0 {
                a = a * (1.0 + r) + monthly + extra;
                // Target recomputed every quarter (it moves slowly).
                if m % 3 == 0 {
                    need = required_at(
                        inp.today
                            .checked_add_months(Months::new(m))
                            .unwrap_or(inp.today),
                    );
                }
            }
            if a >= need {
                return Some(m);
            }
        }
        None
    };
    let months = months_to(0.0);
    let with_100 = months_to(100_00.0);
    let fire_date = months.and_then(|m| inp.today.checked_add_months(Months::new(m)));
    let planned: Vec<&crate::retirement::PensionStream> =
        plans.iter().map(|pl| &pl.planned).collect();
    let pension_total: Cents = planned.iter().map(|s| s.monthly_net_cents).sum();
    let last_start = planned.iter().map(|s| s.start).max();
    // "Coast FIRE": without contributing anything more, reach the target at the planned retirement.
    let (coast, coast_age) = match (last_start, inp.age) {
        (Some(last), Some(age)) if last > inp.today => {
            let years = (last - inp.today).num_days() as f64 / 365.25;
            let need = crate::retirement::required_capital(
                annual,
                p.withdrawal_rate,
                real,
                last,
                &planned,
            );
            (
                Some(c(need / (1.0 + real).powf(years))),
                Some(age + years.round() as u32),
            )
        }
        (None, Some(a)) if a < 64 => (Some(c(target / (1.0 + real).powi(64 - a as i32))), Some(64)),
        _ => (None, None),
    };
    let at_fire = fire_date.filter(|_| !plans.is_empty());
    // Displayed target: the one at the date the trajectory reaches it. Today's
    // (stop right now, reduced pension, years to finance before retirement)
    // often exceeds "spending ÷ withdrawal rate" and suggested that the
    // pension increased the target.
    let target = at_fire.map(&required_at).unwrap_or(target_now);
    Fire {
        annual_spending_cents: c(annual),
        withdrawal_rate: p.withdrawal_rate,
        target_cents: c(target),
        target_without_pension_cents: c(annual / p.withdrawal_rate),
        pension_monthly_cents: (!plans.is_empty()).then_some(pension_total),
        pension_start: planned.iter().map(|s| s.start).min(),
        target_at_fire_cents: at_fire.map(|d| c(required_at(d))),
        pension_at_fire_monthly_cents: at_fire.map(|d| {
            plans
                .iter()
                .map(|pl| pl.stopping_in(d.year()).monthly_net_cents)
                .sum()
        }),
        coast_age,
        assets_cents: c(assets),
        progress: ratio(assets, target),
        passive_income_monthly_cents: c(assets.max(0.0) * p.withdrawal_rate / 12.0),
        expected_real_return: real,
        monthly_savings_cents: c(monthly),
        home_principal_monthly_cents: c(home_principal),
        savings_source: source,
        months_to_fire: months,
        fire_date,
        fire_age: months.and_then(|m| inp.age.map(|a| a + m / 12)),
        coast_target_cents: coast,
        months_saved_per_100: months.zip(with_100).map(|(a, b)| a as i64 - b as i64),
    }
}

// ------------------------------------------------------------------ score and benchmarks

fn lin(x: f64, zero: f64, full: f64) -> f64 {
    ((x - zero) / (full - zero)).clamp(0.0, 1.0)
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0).replace('.', ",")
}

fn months_str(x: f64) -> String {
    format!("{x:.1} mois").replace('.', ",")
}

/// Amount rounded to the euro, with thin spaces: "12 345 €".
pub fn euros(cents: Cents) -> String {
    let e = (cents as f64 / 100.0).round() as i64;
    let s = e.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    format!("{}{out} €", if e < 0 { "-" } else { "" })
}

fn peers(age: Option<u32>, wealth: &Wealth) -> Option<Peers> {
    let age = age?;
    let (_, _, bracket, median) = INSEE_MEDIAN_BY_AGE
        .iter()
        .find(|(lo, hi, _, _)| (*lo..=*hi).contains(&age))?;
    Some(Peers {
        age,
        bracket,
        median_gross_cents: *median,
        gross_cents: wealth.gross_cents,
        ratio: wealth.gross_cents as f64 / *median as f64,
    })
}

#[allow(clippy::too_many_arguments)]
fn health(
    savings: &SavingsRate,
    emergency: &Emergency,
    debt: &Debt,
    fees: &Fees,
    div: &Diversification,
    peers: Option<&Peers>,
    fire: &Fire,
) -> Health {
    let mut parts = vec![];
    if let Some(rate) = savings.rate {
        parts.push(ScorePart {
            key: "epargne",
            label: "Taux d'épargne",
            score: lin(rate, 0.0, 0.25),
            weight: 25.0,
            detail: format!("{} (plein score à 25 %)", pct(rate)),
        });
    }
    if let Some(m) = emergency.months {
        parts.push(ScorePart {
            key: "precaution",
            label: "Épargne de précaution",
            score: lin(m, 0.0, emergency.target_months.max(1.0)),
            weight: 20.0,
            detail: format!(
                "{} de dépenses (cible {})",
                months_str(m),
                months_str(emergency.target_months)
            ),
        });
    }
    if let Some(r) = debt.ratio {
        parts.push(ScorePart {
            key: "endettement",
            label: "Endettement",
            score: if r <= 0.25 {
                1.0
            } else {
                1.0 - lin(r, 0.25, 0.50)
            },
            weight: 20.0,
            detail: format!(
                "{} des revenus avant impôt (limite {})",
                pct(r),
                pct(DEBT_RATIO_LIMIT)
            ),
        });
    }
    if let Some(p) = peers {
        parts.push(ScorePart {
            key: "patrimoine",
            label: "Patrimoine pour ton âge",
            score: lin(p.ratio, 0.0, 1.5),
            weight: 15.0,
            detail: format!("{} de la médiane des {}", pct(p.ratio), p.bracket),
        });
    } else if let Some(pr) = fire.progress {
        parts.push(ScorePart {
            key: "patrimoine",
            label: "Indépendance financière",
            score: lin(pr, 0.0, 0.5),
            weight: 15.0,
            detail: format!("{} de l'objectif atteint", pct(pr)),
        });
    }
    if let Some(share) = div.largest_category_share {
        let crypto = div.crypto_share.unwrap_or(0.0);
        let s = (1.0 - lin(share, 0.6, 0.95)) * (1.0 - lin(crypto, 0.10, 0.40));
        parts.push(ScorePart {
            key: "diversification",
            label: "Diversification",
            score: s,
            weight: 10.0,
            detail: format!("première famille {}, crypto {}", pct(share), pct(crypto)),
        });
    }
    if let Some(f) = fees.weighted_fee {
        parts.push(ScorePart {
            key: "frais",
            label: "Frais",
            score: 1.0 - lin(f, 0.005, 0.015),
            weight: 10.0,
            detail: format!("{:.2} %/an en moyenne", f * 100.0).replace('.', ","),
        });
    }
    let total_w: f64 = parts.iter().map(|p| p.weight).sum();
    let score = (parts.len() >= 3).then(|| {
        (parts.iter().map(|p| p.score * p.weight).sum::<f64>() / total_w * 100.0).round() as u32
    });
    Health { score, parts }
}

#[allow(clippy::too_many_arguments)]
fn insights(
    budget: &Budget,
    savings: &SavingsRate,
    spending: &Spending,
    emergency: &Emergency,
    debt: &Debt,
    fire: &Fire,
    fees: &Fees,
    ceilings: &Ceilings,
    div: &Diversification,
    today: NaiveDate,
) -> Vec<Insight> {
    // Missing data (income, fees, dates, total paid in, categories)
    // is listed by `crate::gaps`, not here: each piece of information in one place.
    let mut out = vec![];
    macro_rules! push {
        ($l:expr, $t:expr, $d:expr $(,)?) => {
            out.push(Insight {
                level: $l,
                title: $t,
                detail: $d,
                action: None,
                source: None,
            })
        };
    }
    // The source is attached to the last alert added.
    macro_rules! src {
        ($s:expr) => {
            if let Some(last) = out.last_mut() {
                last.source = Some($s);
            }
        };
    }
    // The action is attached to the last alert added.
    macro_rules! act {
        ($a:expr) => {
            if let Some(last) = out.last_mut() {
                last.action = $a;
            }
        };
    }

    // A budget far below what is really spent says nothing about savings.
    let partial_budget = savings.source == Source::Operations
        && budget.has_expenses
        && budget.expenses_monthly_cents * 115 / 100 < spending.avg_expense_cents;
    if let (Some(rate), Some(max), false) =
        (budget.savings_rate, budget.max_savings_rate, partial_budget)
    {
        let gap = budget.discretionary_monthly_cents;
        if max - rate > 0.15 && gap > 0 {
            push!(
                Level::Info,
                format!("Tu pourrais épargner jusqu'à {}", pct(max)),
                format!(
                    "Tu épargnes {} ; {} par mois partent en dépenses non contraintes.",
                    pct(rate),
                    euros(gap)
                ),
            );
        }
    }
    // A single budget / actual gap: the one of the reference savings rate.
    let measured_by = match savings.source {
        Source::Operations => Some("tes opérations"),
        Source::NetWorth => Some("ton patrimoine"),
        _ => None,
    };
    if let (Some(declared), Some(real), Some(by)) = (budget.savings_rate, savings.rate, measured_by)
        && declared - real > 0.10
    {
        if partial_budget {
            push!(
                Level::Warning,
                "Ton budget est incomplet".into(),
                format!(
                    "Il prévoit {} de dépenses par mois ; tu en dépenses {} en moyenne. Complète-le pour qu'il te serve de repère.",
                    euros(budget.expenses_monthly_cents),
                    euros(spending.avg_expense_cents)
                )
            );
        } else {
            push!(
                Level::Warning,
                "Ton épargne réelle est sous ton budget".into(),
                format!(
                    "Budget : {} d'épargne ; mesuré sur {by} : {}. Des dépenses manquent sans doute dans ton budget.",
                    pct(declared),
                    pct(real)
                )
            );
        }
        act!(InsightAction::view(
            "Comparer prévu et réel",
            "budget",
            Some("flux")
        ));
    }
    if let Some(m) = emergency.months {
        if m < 3.0 {
            push!(
                Level::Warning,
                "Épargne de précaution trop faible".into(),
                format!(
                    "{} de dépenses de côté ; il manque {} pour atteindre {}.",
                    months_str(m),
                    euros(emergency.gap_cents.max(0)),
                    months_str(emergency.target_months)
                )
            );
            act!(InsightAction::view(
                "Voir mon plan d'épargne",
                "objectifs",
                Some("plan")
            ));
        } else if m > emergency.target_months * 2.0 && emergency.gap_cents < 0 {
            push!(
                Level::Info,
                "Beaucoup de liquidités qui dorment".into(),
                format!(
                    "{} au-delà de ta cible de précaution. À placer selon tes projets, leur date et le risque que tu acceptes.",
                    euros(-emergency.gap_cents)
                )
            );
        } else if m >= emergency.target_months {
            push!(
                Level::Good,
                "Épargne de précaution au complet".into(),
                format!("{} de dépenses couvertes.", months_str(m))
            );
        }
    }
    if let Some(r) = debt.ratio {
        if r > DEBT_RATIO_LIMIT {
            push!(
                Level::Warning,
                "Taux d'endettement au-dessus de 35 %".into(),
                format!(
                    "{} de tes revenus partent en crédits ({DEBT_INCOME_BASIS}) : au-delà de 35 % (plafond fixé aux banques par le Haut Conseil de stabilité financière), la plupart refusent un nouveau prêt.",
                    pct(r)
                )
            );
            src!("hcsf");
        } else if let Some(cap) = debt.borrowing_capacity_25y_cents.filter(|c| *c > 10_000_00) {
            push!(
                Level::Info,
                "Capacité d'emprunt".into(),
                format!(
                    "Endettement {} : tu pourrais encore emprunter environ {} sur 25 ans (taux de {} en {}).",
                    pct(r),
                    euros(cap),
                    format!("{:.1} %", debt.assumed_rate * 100.0).replace('.', ","),
                    crate::recap::month_label(&debt.assumed_rate_as_of)
                )
            );
            src!("hcsf");
        }
        if let Some(d) = debt.deferred.iter().min_by_key(|d| d.from) {
            // Lenders count the payments after the deferral: above 35 % then,
            // a new loan is as unlikely as if it were above today.
            let over = debt.peak_ratio.filter(|p| *p > DEBT_RATIO_LIMIT);
            push!(
                if over.is_some() {
                    Level::Warning
                } else {
                    Level::Info
                },
                "Un prêt en différé s'ajoutera à tes mensualités".into(),
                format!(
                    "« {} » : {} par mois dès {}.{} Les banques en tiennent déjà compte ; la capacité d'emprunt affichée aussi.",
                    d.name,
                    euros(d.monthly_cents),
                    crate::recap::month_label(&format!(
                        "{:04}-{:02}",
                        d.from.year(),
                        d.from.month()
                    )),
                    debt.peak_ratio
                        .map(|p| format!(
                            " Ton endettement passera alors à {}{}.",
                            pct(p),
                            if over.is_some() {
                                ", au-dessus des 35 %"
                            } else {
                                ""
                            }
                        ))
                        .unwrap_or_default()
                )
            );
            src!("hcsf");
        }
    }
    if let Some(p) = fire.progress {
        if p >= 1.0 {
            push!(
                Level::Good,
                "Indépendance financière atteinte".into(),
                format!(
                    "Ton patrimoine peut verser {} par mois selon la règle des {}.",
                    euros(fire.passive_income_monthly_cents),
                    pct(fire.withdrawal_rate)
                )
            );
        } else if let (Some(d), Some(saved)) = (fire.fire_date, fire.months_saved_per_100) {
            push!(
                Level::Info,
                format!("Indépendance financière vers {}", d.year()),
                // "0 mois" says nothing: the sentence is dropped.
                format!(
                    "{} de l'objectif ({}).{}",
                    pct(p),
                    euros(fire.target_cents),
                    if saved > 0 {
                        format!(" Épargner 100 € de plus par mois te ferait gagner {saved} mois.")
                    } else {
                        String::new()
                    }
                )
            );
            act!(InsightAction::view(
                "Voir mes objectifs",
                "objectifs",
                Some("plan")
            ));
        }
    }
    for f in fees.accounts.iter().filter(|f| f.fee >= 0.01) {
        push!(
            Level::Warning,
            format!("Frais élevés sur {}", f.name),
            format!(
                "{} %/an, soit {} par an et environ {} de manque à gagner sur 20 ans.",
                format!("{:.2}", f.fee * 100.0).replace('.', ","),
                euros(f.annual_cents),
                euros(f.cost_20y_cents)
            )
        );
        act!(InsightAction::account(
            "Vérifier les frais",
            f.account_id,
            "fee"
        ));
    }
    for cl in &ceilings.accounts {
        if cl.fill >= 0.999 {
            push!(
                Level::Info,
                format!("{} au plafond", cl.name),
                "Les prochains versements devront aller sur un autre compte.".into()
            );
            act!(InsightAction::view(
                "Voir les plafonds",
                "patrimoine",
                Some("comptes")
            ));
            src!(ceiling_source(cl.kind));
        }
    }
    for m in &ceilings.maturities {
        match (m.matures_on, m.mature) {
            (Some(d), false) if (d - today).num_days() <= 365 => {
                push!(
                    Level::Info,
                    format!("{} passe un cap fiscal le {}", m.name, d.format("%d/%m/%Y")),
                    if m.kind == AccountKind::LifeInsurance {
                        "Après 8 ans : abattement annuel de 4 600 € sur les gains retirés (9 200 € pour un couple imposé en commun), pour tous tes contrats réunis.".into()
                    } else {
                        "Après 5 ans : retraits possibles sans clôturer le PEA, gains soumis aux seuls prélèvements sociaux.".into()
                    },
                );
                src!(if m.kind == AccountKind::LifeInsurance {
                    "assurance_vie"
                } else {
                    "pea_tax"
                });
            }
            _ => {}
        }
    }
    if let Some(cs) = div.crypto_share.filter(|c| *c > 0.15) {
        push!(
            Level::Warning,
            "Forte exposition crypto".into(),
            format!(
                "{} de ton patrimoine brut, sur un actif très volatil.",
                pct(cs)
            )
        );
    }
    for i in div.institutions.iter().filter(|i| i.over_guarantee) {
        push!(
            Level::Warning,
            format!("Plus de 100 000 € par personne chez {}", i.institution),
            format!(
                "La garantie couvre 100 000 € par personne et par banque (un compte joint compte à parts égales) ; une même personne y a environ {}.",
                euros(i.max_person_cents)
            )
        );
        src!("fgdr");
    }
    out.sort_by_key(|i| match i.level {
        Level::Warning => 0,
        Level::Info => 1,
        Level::Good => 2,
    });
    out
}

// ------------------------------------------------------------------ forecast

fn balance_forecast(inp: &Inputs, tracks: &[Track]) -> forecast::Forecast {
    let balances: HashMap<i64, (NaiveDate, Cents)> = tracks
        .iter()
        .filter(|t| t.account.kind == AccountKind::CurrentAccount)
        .filter_map(|t| Some((t.account.id, *t.points.last()?)))
        .collect();
    let cats = categorize::Categorizer::new(&inp.profile.category_rules).categorize(inp.operations);
    let modes = inp
        .profile
        .accounts
        .iter()
        .map(|(id, m)| (*id, m.forecast))
        .collect();
    forecast::forecast_with(
        inp.accounts,
        &balances,
        inp.operations,
        &cats,
        inp.weights,
        inp.standing,
        inp.today,
        &forecast::Extras {
            modes,
            joint: inp.joint.as_ref(),
        },
    )
}

/// True available: the current-account balance from the forecast, minus what is
/// committed in it. Envelopes without a specific account count on the current accounts.
fn available(inp: &Inputs, tracks: &[Track], fc: &forecast::Forecast) -> Available {
    let current = |id: i64| {
        tracks
            .iter()
            .find(|t| t.account.id == id && t.account.kind == AccountKind::CurrentAccount)
            .map(|t| t.weight)
    };
    let on_current = |m: &BTreeMap<i64, Cents>| -> Cents {
        m.iter()
            .filter_map(|(id, v)| current(*id).map(|w| (*v as f64 * w).round() as Cents))
            .sum()
    };
    let provisions = on_current(inp.provisions) + inp.provisions_unassigned_cents.max(0);
    let projects = on_current(inp.reserved);
    let all_provisions: Cents = inp
        .provisions
        .iter()
        .filter_map(|(id, v)| {
            tracks
                .iter()
                .find(|t| t.account.id == *id)
                .map(|t| (*v as f64 * t.weight).round() as Cents)
        })
        .sum::<Cents>()
        + inp.provisions_unassigned_cents.max(0);
    let balance = if fc.available { fc.balance_cents } else { 0 };
    let upcoming = if fc.available {
        fc.upcoming_out_cents
    } else {
        0
    };
    let urssaf = if fc.available {
        inp.freelance_due_cents.max(0)
    } else {
        0
    };
    Available {
        balance_cents: balance,
        provisions_cents: provisions,
        projects_cents: projects,
        upcoming_out_cents: upcoming,
        urssaf_cents: urssaf,
        available_cents: balance - upcoming - provisions - projects - urssaf,
        all_provisions_cents: all_provisions,
    }
}

// ------------------------------------------------------------------ assembly

pub fn indicators(inp: &Inputs) -> Indicators {
    let tracks = tracks(inp);
    let budget = budget(inp, &tracks);
    let spending = categorize::spending_with(
        inp.operations,
        inp.flow_weights,
        &inp.profile.category_rules,
        inp.today,
        12,
        inp.attribution,
    );
    let measured = measured(&tracks, inp.today, budget.income_monthly_cents as f64);
    let wealth = wealth(&tracks, inp.today);

    let expenses = expense_basis(&budget, &spending);
    let savings = savings_rate(&budget, &measured, &spending);
    let monthly_expenses = expenses.monthly_cents;
    let target = c(monthly_expenses as f64 * inp.profile.emergency_target_months);
    // Money set aside for a project (trip, down payment…) is not an emergency reserve.
    // Nor is the envelope of a recurring expense (taxe foncière…).
    let mut reserved = 0.0;
    let mut provisioned = 0.0;
    for t in tracks.iter().filter(|t| is_liquid(t.account.kind)) {
        let room = t.gross(inp.today).max(0.0);
        let r = inp
            .reserved
            .get(&t.account.id)
            .map_or(0.0, |r| *r as f64 * t.weight)
            .min(room);
        let p = inp
            .provisions
            .get(&t.account.id)
            .map_or(0.0, |p| *p as f64 * t.weight)
            .min(room - r);
        reserved += r;
        provisioned += p.max(0.0);
    }
    let current_room: f64 = tracks
        .iter()
        .filter(|t| t.account.kind == AccountKind::CurrentAccount)
        .map(|t| t.gross(inp.today).max(0.0))
        .sum::<f64>()
        - tracks
            .iter()
            .filter(|t| t.account.kind == AccountKind::CurrentAccount)
            .map(|t| {
                (inp.reserved.get(&t.account.id).copied().unwrap_or(0)
                    + inp.provisions.get(&t.account.id).copied().unwrap_or(0))
                    as f64
                    * t.weight
            })
            .sum::<f64>();
    provisioned += (inp.provisions_unassigned_cents.max(0) as f64).min(current_room.max(0.0));
    let liquid = wealth.liquid_cents - c(reserved) - c(provisioned);
    let emergency = Emergency {
        liquid_cents: liquid,
        monthly_expenses_cents: monthly_expenses,
        months: ratio(liquid as f64, monthly_expenses as f64),
        target_months: inp.profile.emergency_target_months,
        target_cents: target,
        gap_cents: target - liquid,
        reserved_cents: c(reserved),
        provisions_cents: c(provisioned),
    };
    let debt = debt(inp, &tracks, &budget, &spending, &wealth);
    let mut returns = returns(inp, &tracks);
    returns.livret_rates = tracks
        .iter()
        .filter(|t| t.account.kind.is_cash() && t.account.kind != AccountKind::CurrentAccount)
        .map(|t| {
            let (rate, source) = crate::passive::rates::livret_rate(
                t.account.kind,
                inp.today,
                inp.profile.accounts.get(&t.account.id),
            );
            LivretRate {
                account_id: t.account.id,
                rate,
                source,
            }
        })
        .collect();
    let fees = fees(&tracks, inp.profile, inp.line_fees, inp.today);
    let fire = fire(
        inp, &tracks, &wealth, &budget, &measured, &expenses, &savings, &fees,
    );
    let ceilings = ceilings(&tracks, inp);
    let diversification = diversification(&tracks, &wealth, inp);
    let runway = Runway {
        liquid_months: emergency.months,
        financial_months: ratio(
            wealth.financial_cents.max(0) as f64,
            expenses.essential_monthly_cents as f64,
        ),
    };
    // The Insee median is about households: no comparison for a single person
    // in a household that has several.
    let individual = inp.persons.len() == 1 && inp.household.len() > 1;
    let peers = if individual {
        None
    } else {
        peers(inp.age, &wealth)
    };
    let health = health(
        &savings,
        &emergency,
        &debt,
        &fees,
        &diversification,
        peers.as_ref(),
        &fire,
    );
    let ifi = ifi(&tracks, inp.ifi_weights, inp.today);
    let mut insights = insights(
        &budget,
        &savings,
        &spending,
        &emergency,
        &debt,
        &fire,
        &fees,
        &ceilings,
        &diversification,
        inp.today,
    );
    // limits said where the figure is shown
    let ifi_source = Some(if ifi.dismembered { "ifi_who" } else { "ifi" });
    let ifi_notes = format!(
        "{} Thunes prend les valeurs d'aujourd'hui, et ne compte ni les autres dettes, ni la limite de déduction des prêts in fine, ni les règles propres aux SCI.",
        if ifi.dismembered {
            " Un bien en usufruit est compté en entier, une nue-propriété ne l'est pas."
        } else {
            ""
        }
    );
    if ifi.taxable_cents > IFI_THRESHOLD_CENTS {
        insights.push(Insight {
            level: Level::Warning,
            title: format!("Impôt sur la fortune immobilière : environ {} par an", euros(ifi.duty_cents)),
            detail: format!(
                "Ton patrimoine immobilier net taxable est estimé à {} (résidence principale abattue de 30 %, crédits déduits), au-dessus du seuil de 1,3 M€. La déclaration se fait avec celle des revenus, d'après les valeurs au 1er janvier.{ifi_notes}",
                euros(ifi.taxable_cents)
            ),
            action: InsightAction::view("Voir mes biens", "patrimoine", Some("immobilier")),
            source: ifi_source,
        });
    } else if ifi.taxable_cents >= 1_100_000_00 {
        insights.push(Insight {
            level: Level::Info,
            title: "Proche du seuil de l'IFI".into(),
            detail: format!(
                "Ton patrimoine immobilier net taxable est estimé à {} : l'impôt sur la fortune immobilière s'applique au-delà de 1,3 M€ au 1er janvier (résidence principale abattue de 30 %, crédits déduits).{ifi_notes}",
                euros(ifi.taxable_cents)
            ),
            action: None,
            source: ifi_source,
        });
    }
    let forecast = balance_forecast(inp, &tracks);
    let available = available(inp, &tracks, &forecast);
    // The forecast overdraft is not advice but a due date: it lives in
    // "À faire › Bientôt" (gaps.rs, `overdraft:` item), and nowhere else.
    Indicators {
        forecast,
        available,
        as_of: inp.today,
        budget,
        measured,
        spending,
        wealth,
        emergency,
        debt,
        fire,
        returns,
        fees,
        ceilings,
        diversification,
        runway,
        health,
        peers,
        insights,
        ifi,
        savings,
        expenses,
    }
}

#[cfg(test)]
mod tests;
