//! Financial profile entered by the user: incomes, expenses, indicator
//! settings and extra per-account information (fees, opening date).
//!
//! The profile is stored as is (JSON) in the `settings` table of the
//! encrypted vault: it needs no SQL queries, and this avoids any migration.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::Cents;

/// Key of the profile in the `settings` table.
pub const PROFILE_KEY: &str = "finance.profile";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    #[serde(rename = "mensuel")]
    Monthly,
    #[serde(rename = "trimestriel")]
    Quarterly,
    #[serde(rename = "annuel")]
    Yearly,
}

impl Frequency {
    /// Number of occurrences per year.
    pub fn per_year(self) -> f64 {
        match self {
            Self::Monthly => 12.0,
            Self::Quarterly => 4.0,
            Self::Yearly => 1.0,
        }
    }

    pub fn monthly(self, amount: Cents) -> f64 {
        amount as f64 * self.per_year() / 12.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncomeKind {
    #[serde(rename = "salaire")]
    Salary,
    #[serde(rename = "prime")]
    Bonus,
    #[serde(rename = "treizieme_mois")]
    ThirteenthMonth,
    #[serde(rename = "interessement")]
    ProfitSharing,
    #[serde(rename = "independant")]
    SelfEmployed,
    #[serde(rename = "loyers")]
    Rents,
    #[serde(rename = "dividendes")]
    Dividends,
    Pension,
    Allocations,
    #[serde(rename = "autre")]
    Other,
}

impl IncomeKind {
    /// Earned income (used for the PER deduction ceiling).
    pub fn is_professional(self) -> bool {
        matches!(
            self,
            Self::Salary | Self::Bonus | Self::ThirteenthMonth | Self::SelfEmployed
        )
    }

    /// Paid with the salary and already in the payslips' average net paid
    /// (bonuses smoothed): a line of this kind is not counted for a person whose
    /// salary follows the payslips.
    pub fn in_payslips(self) -> bool {
        matches!(self, Self::Bonus | Self::ThirteenthMonth)
    }

    /// Regular, predictable income (the rest is variable: bonuses, profit-sharing…).
    pub fn is_recurring(self) -> bool {
        matches!(
            self,
            Self::Salary | Self::SelfEmployed | Self::Rents | Self::Pension | Self::Allocations
        )
    }

    /// Income that does not depend on work ("passive" income).
    pub fn is_passive(self) -> bool {
        matches!(self, Self::Rents | Self::Dividends)
    }
}

/// Expense item. Also used as the category for bank transactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseKind {
    #[serde(rename = "logement")]
    Housing,
    #[serde(rename = "credit_immo")]
    Mortgage,
    #[serde(rename = "credit_conso")]
    ConsumerCredit,
    #[serde(rename = "impots")]
    Taxes,
    /// Self-employed social contributions (URSSAF).
    Urssaf,
    #[serde(rename = "assurances")]
    Insurance,
    #[serde(rename = "energie")]
    Energy,
    Telecom,
    Transport,
    #[serde(rename = "alimentation")]
    Groceries,
    #[serde(rename = "enfants")]
    Children,
    #[serde(rename = "sante")]
    Health,
    #[serde(rename = "abonnements")]
    Subscriptions,
    Shopping,
    Restaurants,
    #[serde(rename = "loisirs")]
    Leisure,
    #[serde(rename = "vacances")]
    Holidays,
    #[serde(rename = "dons")]
    Donations,
    #[serde(rename = "autre")]
    Other,
}

impl ExpenseKind {
    pub const ALL: [Self; 19] = [
        Self::Housing,
        Self::Mortgage,
        Self::ConsumerCredit,
        Self::Taxes,
        Self::Urssaf,
        Self::Insurance,
        Self::Energy,
        Self::Telecom,
        Self::Transport,
        Self::Groceries,
        Self::Children,
        Self::Health,
        Self::Subscriptions,
        Self::Shopping,
        Self::Restaurants,
        Self::Leisure,
        Self::Holidays,
        Self::Donations,
        Self::Other,
    ];

    /// Committed expense, hard to reduce in the short term.
    pub fn is_essential(self) -> bool {
        matches!(
            self,
            Self::Housing
                | Self::Mortgage
                | Self::ConsumerCredit
                | Self::Taxes
                | Self::Urssaf
                | Self::Insurance
                | Self::Energy
                | Self::Telecom
                | Self::Transport
                | Self::Groceries
                | Self::Children
                | Self::Health
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IncomeLine {
    pub id: String,
    /// Person concerned; absent = household income.
    #[serde(default)]
    pub person_id: Option<i64>,
    pub label: String,
    pub kind: IncomeKind,
    /// Net amount paid (after withholding tax) per occurrence, in cents.
    pub amount_cents: Cents,
    pub frequency: Frequency,
    /// Amount kept up to date by the person's payslips (average monthly net
    /// pay over 12 months, bonuses smoothed): a single source for the salary.
    #[serde(default)]
    pub from_payslips: bool,
    /// Amount kept up to date by the person's paid invoices (net after
    /// URSSAF, monthly average over 12 months): self-employment income.
    #[serde(default)]
    pub from_invoices: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExpenseLine {
    pub id: String,
    #[serde(default)]
    pub person_id: Option<i64>,
    pub label: String,
    pub kind: ExpenseKind,
    pub amount_cents: Cents,
    pub frequency: Frequency,
    /// Non-discretionary expense; defaults according to the item.
    #[serde(default)]
    pub essential: Option<bool>,
}

impl ExpenseLine {
    pub fn is_essential(&self) -> bool {
        self.essential.unwrap_or_else(|| self.kind.is_essential())
    }
}

/// Extra information about an account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountMeta {
    /// Total annual fees (management + unit-linked funds), 0.006 = 0.6 %/year.
    #[serde(default)]
    pub annual_fee: Option<f64>,
    /// Opening date (taxation of the assurance vie and the PEA).
    #[serde(default)]
    pub opened_on: Option<NaiveDate>,
    /// Interest rate of a bank savings account, a Livret jeune or a PEL
    /// (0.03 = 3 %/year), when it is not regulated or set at opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interest_rate: Option<f64>,
    /// Married without contract: the account or asset belongs to its owner alone
    /// (held before the marriage, received by gift or inheritance), not to the
    /// community. Used by the estate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_property: bool,
    /// Held with an institution or insurer outside France, to declare on form 3916
    /// (`None`: guessed from the institution's name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_abroad: Option<bool>,
    /// PER held on a securities account (« PER bancaire »): no beneficiary clause, it
    /// joins the estate. An insurance-based PER otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub securities_per: bool,
    /// Current account: what the balance forecast relies on.
    #[serde(default, skip_serializing_if = "ForecastMode::is_auto")]
    pub forecast: ForecastMode,
}

/// What the forecast of a current account relies on, chosen on its sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ForecastMode {
    /// Everyday spending carried forward only if the account is used regularly.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// Everyday spending always carried forward.
    #[serde(rename = "habitudes")]
    Habits,
    /// Only expected transactions (direct debits, standing orders, transfers).
    #[serde(rename = "prevu")]
    PlannedOnly,
    /// No overdraft announced on this account; forecast like `Auto`.
    #[serde(rename = "sans_alerte")]
    Muted,
}

impl ForecastMode {
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

/// Where monthly savings come from when computing the financial independence date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SavingsSource {
    /// The rate measured over 12 months if available, otherwise the declared budget.
    #[default]
    Auto,
    Declared,
    Measured,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinanceProfile {
    #[serde(default)]
    pub incomes: Vec<IncomeLine>,
    #[serde(default)]
    pub expenses: Vec<ExpenseLine>,
    /// Extra information per account (key = account id).
    #[serde(default)]
    pub accounts: BTreeMap<i64, AccountMeta>,
    /// "Safe" withdrawal rate of the 4 % rule.
    #[serde(default = "default_withdrawal_rate")]
    pub withdrawal_rate: f64,
    /// Target annual spending once independent; failing that, current spending.
    #[serde(default)]
    pub fire_annual_spending_cents: Option<Cents>,
    /// Count the main residence in the "FIRE" net worth (off by default:
    /// you cannot live off your main residence).
    #[serde(default)]
    pub fire_include_main_residence: bool,
    #[serde(default)]
    pub savings_source: SavingsSource,
    /// Emergency fund target, in months of spending.
    #[serde(default = "default_emergency_months")]
    pub emergency_target_months: f64,
    /// Inflation assumed for real returns.
    #[serde(default = "default_inflation")]
    pub inflation: f64,
    /// Categorization rules added by the user (take precedence).
    #[serde(default)]
    pub category_rules: Vec<crate::finance::categorize::Rule>,
    /// Categories created by the user, each filed under a Thunes category.
    #[serde(default)]
    pub custom_categories: Vec<crate::finance::custom::CustomCategory>,
    /// Where the household lives (LEP income ceiling).
    #[serde(default)]
    pub territory: crate::salary::Territory,
}

fn default_withdrawal_rate() -> f64 {
    0.04
}
fn default_emergency_months() -> f64 {
    6.0
}
fn default_inflation() -> f64 {
    0.02
}

impl Default for FinanceProfile {
    fn default() -> Self {
        Self {
            incomes: vec![],
            expenses: vec![],
            accounts: BTreeMap::new(),
            withdrawal_rate: default_withdrawal_rate(),
            fire_annual_spending_cents: None,
            fire_include_main_residence: false,
            savings_source: SavingsSource::Auto,
            emergency_target_months: default_emergency_months(),
            inflation: default_inflation(),
            category_rules: vec![],
            custom_categories: vec![],
            territory: Default::default(),
        }
    }
}

impl FinanceProfile {
    /// A bonus or 13th month entered for someone whose salary follows the
    /// payslips: already in their average net paid, so not counted again.
    pub fn in_payslips(&self, l: &IncomeLine) -> bool {
        l.kind.in_payslips()
            && l.person_id.is_some_and(|p| {
                self.incomes
                    .iter()
                    .any(|s| s.from_payslips && s.person_id == Some(p))
            })
    }

    pub fn validate(&self) -> crate::Result<()> {
        let bad = |m: &str| Err(crate::Error::Invalid(m.into()));
        if !(0.005..=0.2).contains(&self.withdrawal_rate) {
            return bad("le taux de retrait doit être compris entre 0,5 % et 20 %");
        }
        if !(0.0..=60.0).contains(&self.emergency_target_months) {
            return bad("la cible d'épargne de précaution doit être comprise entre 0 et 60 mois");
        }
        if !(-0.05..=0.3).contains(&self.inflation) {
            return bad("l'inflation doit être comprise entre -5 % et 30 %");
        }
        if self.incomes.iter().any(|l| l.amount_cents < 0)
            || self.expenses.iter().any(|l| l.amount_cents < 0)
        {
            return bad("les montants doivent être positifs");
        }
        for m in self.accounts.values() {
            if m.annual_fee.is_some_and(|f| !(0.0..=0.1).contains(&f)) {
                return bad("les frais annuels doivent être compris entre 0 % et 10 %");
            }
            if m.interest_rate.is_some_and(|r| !(0.0..=0.15).contains(&r)) {
                return bad("le taux d'intérêt doit être compris entre 0 % et 15 %");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(person: Option<i64>, kind: IncomeKind, from_payslips: bool) -> IncomeLine {
        IncomeLine {
            id: format!("{person:?}{kind:?}"),
            person_id: person,
            label: String::new(),
            kind,
            amount_cents: 4_000_00,
            frequency: Frequency::Yearly,
            from_payslips,
            from_invoices: false,
        }
    }

    #[test]
    fn a_bonus_already_in_the_payslips_is_not_counted_again() {
        let p = FinanceProfile {
            incomes: vec![
                line(Some(1), IncomeKind::Salary, true),
                line(Some(1), IncomeKind::Bonus, false),
                line(Some(2), IncomeKind::Bonus, false),
                line(Some(1), IncomeKind::ProfitSharing, false),
            ],
            ..Default::default()
        };
        assert!(p.in_payslips(&p.incomes[1]));
        // Someone else's bonus, or profit-sharing (often paid apart): counted.
        assert!(!p.in_payslips(&p.incomes[2]));
        assert!(!p.in_payslips(&p.incomes[3]));
        assert!(!p.in_payslips(&p.incomes[0]));
    }
}
