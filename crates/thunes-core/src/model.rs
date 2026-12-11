use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Amount in euro cents. Floats are never used to store money.
pub type Cents = i64;

/// Type of tax wrapper or investment vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    #[serde(rename = "compte_courant")]
    CurrentAccount,
    LivretA,
    Ldds,
    Lep,
    Pel,
    #[serde(rename = "autre_livret")]
    OtherSavingsAccount,
    Pea,
    Cto,
    #[serde(rename = "assurance_vie")]
    LifeInsurance,
    Per,
    Crypto,
    #[serde(rename = "immobilier")]
    RealEstate,
    #[serde(rename = "autre")]
    Other,
    Cel,
    LivretJeune,
    PeaPme,
    #[serde(rename = "epargne_salariale")]
    EmployeeSavings,
    Scpi,
    #[serde(rename = "metaux")]
    PreciousMetals,
    /// Debt (consumer credit, student loan…): negative value.
    Credit,
}

impl AccountKind {
    /// Display order.
    pub const ALL: [AccountKind; 20] = [
        Self::CurrentAccount,
        Self::LivretA,
        Self::Ldds,
        Self::Lep,
        Self::LivretJeune,
        Self::Pel,
        Self::Cel,
        Self::OtherSavingsAccount,
        Self::Pea,
        Self::PeaPme,
        Self::Cto,
        Self::LifeInsurance,
        Self::Per,
        Self::EmployeeSavings,
        Self::Crypto,
        Self::RealEstate,
        Self::Scpi,
        Self::PreciousMetals,
        Self::Other,
        Self::Credit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CurrentAccount => "compte_courant",
            Self::LivretA => "livret_a",
            Self::Ldds => "ldds",
            Self::Lep => "lep",
            Self::Pel => "pel",
            Self::OtherSavingsAccount => "autre_livret",
            Self::Pea => "pea",
            Self::Cto => "cto",
            Self::LifeInsurance => "assurance_vie",
            Self::Per => "per",
            Self::Crypto => "crypto",
            Self::RealEstate => "immobilier",
            Self::Other => "autre",
            Self::Cel => "cel",
            Self::LivretJeune => "livret_jeune",
            Self::PeaPme => "pea_pme",
            Self::EmployeeSavings => "epargne_salariale",
            Self::Scpi => "scpi",
            Self::PreciousMetals => "metaux",
            Self::Credit => "credit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Broad family used for the net worth breakdown.
    pub fn category(self) -> Category {
        match self {
            Self::CurrentAccount => Category::Cash,
            Self::LivretA
            | Self::Ldds
            | Self::Lep
            | Self::LivretJeune
            | Self::Pel
            | Self::Cel
            | Self::OtherSavingsAccount => Category::RegulatedSavings,
            Self::Pea | Self::PeaPme | Self::Cto => Category::Stocks,
            Self::LifeInsurance | Self::Per | Self::EmployeeSavings => {
                Category::InsuranceAndRetirement
            }
            Self::Crypto => Category::Crypto,
            Self::RealEstate | Self::Scpi => Category::RealEstate,
            Self::PreciousMetals | Self::Other => Category::Other,
            Self::Credit => Category::Debts,
        }
    }

    /// Bank savings: the value only moves through deposits, withdrawals and interest.
    pub fn is_cash(self) -> bool {
        matches!(
            self,
            Self::CurrentAccount
                | Self::LivretA
                | Self::Ldds
                | Self::Lep
                | Self::LivretJeune
                | Self::Pel
                | Self::Cel
                | Self::OtherSavingsAccount
        )
    }

    /// Available immediately (emergency savings).
    pub fn is_liquid(self) -> bool {
        self.liquidity() == Liquidity::Immediate
    }

    /// Investment whose value moves without deposits: the "amount invested" is used
    /// to separate the saving effort from performance.
    pub fn is_market(self) -> bool {
        matches!(
            self,
            Self::Pea
                | Self::PeaPme
                | Self::Cto
                | Self::LifeInsurance
                | Self::Per
                | Self::EmployeeSavings
                | Self::Crypto
                | Self::Scpi
                | Self::PreciousMetals
                | Self::Other
        )
    }

    /// Availability of the money: immediate, within a few days, or locked.
    pub fn liquidity(self) -> Liquidity {
        match self {
            Self::CurrentAccount
            | Self::LivretA
            | Self::Ldds
            | Self::Lep
            | Self::LivretJeune
            | Self::OtherSavingsAccount => Liquidity::Immediate,
            Self::Pea
            | Self::PeaPme
            | Self::Cto
            | Self::LifeInsurance
            | Self::Crypto
            | Self::PreciousMetals => Liquidity::Days,
            Self::Pel
            | Self::Cel
            | Self::Per
            | Self::EmployeeSavings
            | Self::RealEstate
            | Self::Scpi => Liquidity::Locked,
            Self::Other | Self::Credit => Liquidity::Days,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[serde(rename = "liquidites")]
    Cash,
    #[serde(rename = "epargne_reglementee")]
    RegulatedSavings,
    #[serde(rename = "bourse")]
    Stocks,
    #[serde(rename = "assurance_retraite")]
    InsuranceAndRetirement,
    Crypto,
    #[serde(rename = "immobilier")]
    RealEstate,
    #[serde(rename = "autre")]
    Other,
    #[serde(rename = "dettes")]
    Debts,
}

/// Delay before the money is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Liquidity {
    Immediate,
    #[serde(rename = "jours")]
    Days,
    #[serde(rename = "bloquee")]
    Locked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub institution: String,
    pub kind: AccountKind,
    pub currency: String,
    pub archived: bool,
    pub created_at: String,
    /// Automatic connection that feeds this account, if any.
    pub link_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewAccount {
    pub name: String,
    #[serde(default)]
    pub institution: String,
    pub kind: AccountKind,
}

/// Value of an account on a given date (statement, manual entry, import…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Valuation {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub source: String,
    /// Cumulative deposits at this date, if known.
    pub invested_cents: Option<Cents>,
}

/// Automatic data source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Coinbase,
    EnableBanking,
    Binance,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coinbase => "coinbase",
            Self::EnableBanking => "enable_banking",
            Self::Binance => "binance",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "coinbase" => Some(Self::Coinbase),
            "enable_banking" => Some(Self::EnableBanking),
            "binance" => Some(Self::Binance),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkStatus {
    /// Working (or not synced yet).
    Active,
    /// The last sync failed.
    Error,
    /// The bank consent has expired: a reconnection is needed.
    Expired,
}

impl LinkStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Error => "error",
            Self::Expired => "expired",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "error" => Self::Error,
            "expired" => Self::Expired,
            _ => Self::Active,
        }
    }
}

/// Automatic connection, without its secrets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub id: i64,
    pub provider: Provider,
    pub label: String,
    pub status: LinkStatus,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
}
