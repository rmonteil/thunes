use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Amount in euro cents. Floats are never used to store money.
pub type Cents = i64;

/// Type of tax wrapper or investment vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    CompteCourant,
    LivretA,
    Ldds,
    Lep,
    Pel,
    AutreLivret,
    Pea,
    Cto,
    AssuranceVie,
    Per,
    Crypto,
    Immobilier,
    Autre,
    Cel,
    LivretJeune,
    PeaPme,
    EpargneSalariale,
    Scpi,
    Metaux,
    /// Debt (consumer credit, student loan…): negative value.
    Credit,
}

impl AccountKind {
    /// Display order.
    pub const ALL: [AccountKind; 20] = [
        Self::CompteCourant,
        Self::LivretA,
        Self::Ldds,
        Self::Lep,
        Self::LivretJeune,
        Self::Pel,
        Self::Cel,
        Self::AutreLivret,
        Self::Pea,
        Self::PeaPme,
        Self::Cto,
        Self::AssuranceVie,
        Self::Per,
        Self::EpargneSalariale,
        Self::Crypto,
        Self::Immobilier,
        Self::Scpi,
        Self::Metaux,
        Self::Autre,
        Self::Credit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CompteCourant => "compte_courant",
            Self::LivretA => "livret_a",
            Self::Ldds => "ldds",
            Self::Lep => "lep",
            Self::Pel => "pel",
            Self::AutreLivret => "autre_livret",
            Self::Pea => "pea",
            Self::Cto => "cto",
            Self::AssuranceVie => "assurance_vie",
            Self::Per => "per",
            Self::Crypto => "crypto",
            Self::Immobilier => "immobilier",
            Self::Autre => "autre",
            Self::Cel => "cel",
            Self::LivretJeune => "livret_jeune",
            Self::PeaPme => "pea_pme",
            Self::EpargneSalariale => "epargne_salariale",
            Self::Scpi => "scpi",
            Self::Metaux => "metaux",
            Self::Credit => "credit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Broad family used for the net worth breakdown.
    pub fn category(self) -> Category {
        match self {
            Self::CompteCourant => Category::Liquidites,
            Self::LivretA
            | Self::Ldds
            | Self::Lep
            | Self::LivretJeune
            | Self::Pel
            | Self::Cel
            | Self::AutreLivret => Category::EpargneReglementee,
            Self::Pea | Self::PeaPme | Self::Cto => Category::Bourse,
            Self::AssuranceVie | Self::Per | Self::EpargneSalariale => Category::AssuranceRetraite,
            Self::Crypto => Category::Crypto,
            Self::Immobilier | Self::Scpi => Category::Immobilier,
            Self::Metaux | Self::Autre => Category::Autre,
            Self::Credit => Category::Dettes,
        }
    }

    /// Bank savings: the value only moves through deposits, withdrawals and interest.
    pub fn is_cash(self) -> bool {
        matches!(
            self,
            Self::CompteCourant
                | Self::LivretA
                | Self::Ldds
                | Self::Lep
                | Self::LivretJeune
                | Self::Pel
                | Self::Cel
                | Self::AutreLivret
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
                | Self::AssuranceVie
                | Self::Per
                | Self::EpargneSalariale
                | Self::Crypto
                | Self::Scpi
                | Self::Metaux
                | Self::Autre
        )
    }

    /// Availability of the money: immediate, within a few days, or locked.
    pub fn liquidity(self) -> Liquidity {
        match self {
            Self::CompteCourant
            | Self::LivretA
            | Self::Ldds
            | Self::Lep
            | Self::LivretJeune
            | Self::AutreLivret => Liquidity::Immediate,
            Self::Pea
            | Self::PeaPme
            | Self::Cto
            | Self::AssuranceVie
            | Self::Crypto
            | Self::Metaux => Liquidity::Jours,
            Self::Pel
            | Self::Cel
            | Self::Per
            | Self::EpargneSalariale
            | Self::Immobilier
            | Self::Scpi => Liquidity::Bloquee,
            Self::Autre | Self::Credit => Liquidity::Jours,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Liquidites,
    EpargneReglementee,
    Bourse,
    AssuranceRetraite,
    Crypto,
    Immobilier,
    Autre,
    Dettes,
}

/// Delay before the money is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Liquidity {
    Immediate,
    Jours,
    Bloquee,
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
