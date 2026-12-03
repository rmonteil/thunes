use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Montant en centimes d'euro. On n'utilise jamais de flottant pour stocker de l'argent.
pub type Cents = i64;

/// Type d'enveloppe ou de support.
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
}

impl AccountKind {
    pub const ALL: [AccountKind; 13] = [
        Self::CompteCourant,
        Self::LivretA,
        Self::Ldds,
        Self::Lep,
        Self::Pel,
        Self::AutreLivret,
        Self::Pea,
        Self::Cto,
        Self::AssuranceVie,
        Self::Per,
        Self::Crypto,
        Self::Immobilier,
        Self::Autre,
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
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Grande famille utilisée pour la répartition du patrimoine.
    pub fn category(self) -> Category {
        match self {
            Self::CompteCourant => Category::Liquidites,
            Self::LivretA | Self::Ldds | Self::Lep | Self::Pel | Self::AutreLivret => {
                Category::EpargneReglementee
            }
            Self::Pea | Self::Cto => Category::Bourse,
            Self::AssuranceVie | Self::Per => Category::AssuranceRetraite,
            Self::Crypto => Category::Crypto,
            Self::Immobilier => Category::Immobilier,
            Self::Autre => Category::Autre,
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
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewAccount {
    pub name: String,
    #[serde(default)]
    pub institution: String,
    pub kind: AccountKind,
}

/// Valeur d'un compte à une date donnée (relevé, saisie manuelle, import…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Valuation {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub source: String,
}
