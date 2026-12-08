//! Wealth report (bilan patrimonial) as a PDF, to hand to a banker, a notary or a
//! wealth management advisor.
//!
//! Content based on what these professionals ask for:
//! - the inventory of assets and liabilities, section by section, with for
//!   each item the institution, the holder, the date and the value (modeled on
//!   the HATVP asset declaration (déclaration de situation patrimoniale): real estate with
//!   acquisition date and price, accounts with their balance at a date, life insurance at
//!   its surrender value, debts with creditor, amount borrowed, monthly payment and
//!   outstanding principal, "néant" (none) in empty sections);
//! - the loan application "fiche patrimoniale" (savings, current loans,
//!   income and expenses);
//! - the family and wealth situation, income and goals that
//!   the advisor must collect (AMF, CIF obligations);
//! - a clear distinction between synced figures and those entered by
//!   hand (the first request from Finary users for such an export).
//!
//! `Store::bilan` gathers the data (always the same engines as the
//! screens: dashboard, indicators, dossier pour mes proches),
//! [`render_pdf`] turns it into the file.

mod metrics;
pub mod pdf;
mod render;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::Cents;

pub use render::render_pdf;

/// Who the report is for: picks the default sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Loan application: assets, liabilities, income and expenses, debt.
    Banque,
    /// Estate, gift, marriage contract: ownership, démembrement (split ownership),
    /// beneficiaries and past gifts.
    Notaire,
    /// Wealth management advisor: everything.
    #[default]
    Conseiller,
    /// For oneself: everything.
    Moi,
}

impl Audience {
    pub fn label(self) -> &'static str {
        match self {
            Self::Banque => "Pour un banquier ou un courtier (dossier de prêt)",
            Self::Notaire => "Pour un notaire",
            Self::Conseiller => "Pour un conseiller en gestion de patrimoine",
            Self::Moi => "Pour moi",
        }
    }

    pub fn defaults(self) -> Sections {
        match self {
            Self::Banque => Sections {
                family: true,
                budget: true,
                transmission: false,
                positions: false,
                history: false,
            },
            Self::Notaire => Sections {
                family: true,
                budget: false,
                transmission: true,
                positions: false,
                history: false,
            },
            Self::Conseiller | Self::Moi => Sections {
                family: true,
                budget: true,
                transmission: true,
                positions: true,
                history: true,
            },
        }
    }
}

/// Optional sections (assets, liabilities and the summary are always included).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sections {
    /// Family situation: household, children, union.
    pub family: bool,
    /// Income, expenses, debt, savings, tax.
    pub budget: bool,
    /// Beneficiaries of life insurance and PER, gifts from the last 15 years.
    pub transmission: bool,
    /// Detail of the holdings of PEA and securities accounts.
    pub positions: bool,
    /// Net worth evolution chart.
    pub history: bool,
}

impl Default for Sections {
    fn default() -> Self {
        Audience::default().defaults()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BilanOptions {
    #[serde(default)]
    pub audience: Audience,
    #[serde(default)]
    pub sections: Sections,
}

// ------------------------------------------------------------------ content

/// Origin of a figure, shown next to each value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueOrigin {
    /// Read automatically from the institution.
    Synchro,
    /// Taken from a statement or an imported document.
    Releve,
    /// Holdings at the day's market price.
    Cours,
    /// Recomputed from transactions or history.
    Calcule,
    /// Estimated (contributions without a known value).
    Estime,
    /// Property: purchase price.
    PrixAchat,
    /// Property: estimate based on sales in the municipality (DVF).
    EstimationMarche,
    /// Entered by hand.
    Saisi,
}

impl ValueOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Synchro => "synchronisé",
            Self::Releve => "relevé importé",
            Self::Cours => "cours du jour",
            Self::Calcule => "recalculé",
            Self::Estime => "estimé",
            Self::PrixAchat => "prix d'achat",
            Self::EstimationMarche => "estimation DVF",
            Self::Saisi => "déclaré",
        }
    }

    /// Figure read at the institution (not declared or estimated).
    pub fn verified(self) -> bool {
        matches!(self, Self::Synchro | Self::Releve | Self::Cours)
    }

    pub fn of_source(source: &str) -> Self {
        use crate::history::Origin;
        match source {
            "achat" => return Self::PrixAchat,
            "estimation" => return Self::EstimationMarche,
            _ => {}
        }
        match Origin::of_source(source) {
            Origin::Synchro => Self::Synchro,
            Origin::Releve => Self::Releve,
            Origin::Cours => Self::Cours,
            Origin::Calcule | Origin::Crypto => Self::Calcule,
            Origin::Estime => Self::Estime,
            Origin::Marche => Self::EstimationMarche,
            Origin::Saisi => Self::Saisi,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Totals {
    /// Gross assets (before debts).
    pub gross_cents: Cents,
    /// Liabilities: outstanding principal and other debts.
    pub debt_cents: Cents,
    pub net_cents: Cents,
    /// Available checking and savings accounts.
    pub liquid_cents: Cents,
    pub real_estate_net_cents: Cents,
    pub financial_net_cents: Cents,
    /// Change in net worth over 12 months, if the history goes back far enough.
    pub change_12m_cents: Option<Cents>,
}

/// Slice of a breakdown (category, person).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub label: String,
    /// Color index (fixed order of the app's categories).
    pub color: usize,
    pub value_cents: Cents,
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FamilyMember {
    pub name: String,
    pub relation: String,
    pub birth_date: Option<NaiveDate>,
    pub age: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Family {
    pub members: Vec<FamilyMember>,
    /// "Mariés sous un régime de communauté", "Pacsés"…
    pub union: Option<String>,
    pub children: usize,
}

/// A real estate property.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PropertyRow {
    pub account_id: i64,
    pub name: String,
    /// "Appartement, 62 m² · Lyon 3e" or the address.
    pub description: String,
    pub usage: String,
    pub acquired_on: NaiveDate,
    pub purchase_price_cents: Cents,
    /// Ownership: "Robin 50 %, Julie 50 %".
    pub owners: String,
    /// Value of the whole property.
    pub value_cents: Cents,
    pub value_date: Option<NaiveDate>,
    pub origin: ValueOrigin,
    /// Gross value counted in the scope (share).
    pub counted_cents: Cents,
}

/// An account or an investment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssetRow {
    pub account_id: i64,
    pub name: String,
    pub institution: String,
    pub kind: String,
    pub owners: String,
    pub opened_on: Option<NaiveDate>,
    /// Value of the whole account.
    pub value_cents: Cents,
    pub value_date: Option<NaiveDate>,
    pub origin: ValueOrigin,
    /// Value counted in the scope (share, démembrement).
    pub counted_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
}

/// A family of accounts (cash, regulated savings, stocks…).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssetGroup {
    pub title: String,
    pub color: usize,
    pub rows: Vec<AssetRow>,
    pub total_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PositionRow {
    pub name: String,
    pub isin: String,
    pub quantity: f64,
    pub price: Option<f64>,
    pub value_cents: Cents,
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PositionsBlock {
    pub account: String,
    pub lines: Vec<PositionRow>,
    pub cash_cents: Cents,
    pub total_cents: Cents,
}

/// A debt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DebtRow {
    pub label: String,
    /// "Crédit immobilier · Appartement Lyon", "Crédit à la consommation".
    pub nature: String,
    pub borrowed_cents: Option<Cents>,
    pub rate_pct: Option<f64>,
    /// Monthly installment, insurance included.
    pub monthly_cents: Option<Cents>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    /// Outstanding principal on the whole debt.
    pub remaining_cents: Cents,
    /// Share counted in the scope.
    pub counted_cents: Cents,
    /// "Robin 100 %, Julie 100 %" (borrower insurance coverage ratios).
    pub insurance: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Budget {
    pub income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    /// "dépenses réelles (opérations)" or "budget saisi".
    pub expenses_source: String,
    pub loan_payments_monthly_cents: Cents,
    pub debt_ratio: Option<f64>,
    pub debt_limit: f64,
    pub debt_income_basis: String,
    pub savings_monthly_cents: Cents,
    pub savings_rate: Option<f64>,
    pub savings_source: String,
    pub tax: Option<TaxLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxLine {
    pub year: Option<i32>,
    pub rfr_cents: Option<Cents>,
    pub taxable_cents: Option<Cents>,
    pub parts: Option<f64>,
    pub withholding_rate: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContractRow {
    pub account_id: i64,
    pub name: String,
    pub insurer: String,
    pub kind: String,
    pub insured: String,
    pub value_cents: Option<Cents>,
    pub beneficiaries: Vec<String>,
    pub clause_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DonationRow {
    pub date: NaiveDate,
    pub donor: String,
    pub donee: String,
    pub kind: String,
    pub value_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transmission {
    pub contracts: Vec<ContractRow>,
    pub donations: Vec<DonationRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bilan {
    pub as_of: NaiveDate,
    pub options: BilanOptions,
    /// Who prepares it ("Moi").
    pub author: String,
    /// "Foyer de Robin et Julie", "Robin", "Robin · Immobilier".
    pub scope_label: String,
    pub totals: Totals,
    /// Gross assets by family.
    pub by_category: Vec<Share>,
    /// Net worth per person (empty if there is only one).
    pub by_person: Vec<Share>,
    pub family: Option<Family>,
    pub properties: Vec<PropertyRow>,
    pub groups: Vec<AssetGroup>,
    pub positions: Vec<PositionsBlock>,
    pub debts: Vec<DebtRow>,
    pub budget: Option<Budget>,
    pub transmission: Option<Transmission>,
    /// Month-end net worth (at most 10 years).
    pub history: Vec<(NaiveDate, Cents)>,
    /// Share of assets whose value was read at the institution.
    pub verified_share: f64,
    /// An account in scope is split-owned (usufruit, nue-propriété).
    pub has_dismemberment: bool,
    pub has_estimated_property: bool,
}
