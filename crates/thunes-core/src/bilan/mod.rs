//! Bilan patrimonial en PDF, à remettre à un banquier, un notaire ou un
//! conseiller en gestion de patrimoine.
//!
//! Contenu fondé sur ce que ces professionnels demandent :
//! - l'inventaire de l'actif et du passif, rubrique par rubrique, avec pour
//!   chaque bien l'établissement, le titulaire, la date et la valeur (modèle de
//!   la déclaration de situation patrimoniale de la HATVP : immeubles avec date
//!   et prix d'acquisition, comptes avec leur solde à une date, assurance vie à
//!   sa valeur de rachat, dettes avec créancier, montant emprunté, mensualité et
//!   capital restant dû, « néant » dans les rubriques vides) ;
//! - la « fiche patrimoniale » des dossiers de prêt (épargne, crédits en cours,
//!   revenus et charges) ;
//! - la situation familiale et patrimoniale, les revenus et les objectifs que
//!   le conseiller doit recueillir (AMF, obligations du CIF) ;
//! - une distinction nette entre les chiffres synchronisés et ceux saisis à la
//!   main (première demande des utilisateurs de Finary pour un tel export).
//!
//! `Store::bilan` rassemble les données (toujours les mêmes moteurs que les
//! écrans : tableau de bord, indicateurs, dossier pour mes proches),
//! [`render_pdf`] en fait le fichier.

mod metrics;
pub mod pdf;
mod render;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::Cents;

pub use render::render_pdf;

/// À qui le bilan est destiné : choisit les rubriques par défaut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Dossier de prêt : actif, passif, revenus et charges, endettement.
    Banque,
    /// Succession, donation, contrat de mariage : détention, démembrement,
    /// bénéficiaires et donations passées.
    Notaire,
    /// Conseiller en gestion de patrimoine : tout.
    #[default]
    Conseiller,
    /// Pour soi : tout.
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

/// Rubriques facultatives (l'actif, le passif et la synthèse y sont toujours).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sections {
    /// Situation familiale : foyer, enfants, union.
    pub family: bool,
    /// Revenus, charges, endettement, épargne, impôt.
    pub budget: bool,
    /// Bénéficiaires des assurances vie et PER, donations des 15 dernières années.
    pub transmission: bool,
    /// Détail des lignes des PEA et comptes-titres.
    pub positions: bool,
    /// Courbe de l'évolution du patrimoine.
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

// ------------------------------------------------------------------ contenu

/// Origine d'un chiffre, montrée à côté de chaque valeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueOrigin {
    /// Lu automatiquement auprès de l'établissement.
    Synchro,
    /// Repris d'un relevé ou d'un document importé.
    Releve,
    /// Lignes au cours de bourse du jour.
    Cours,
    /// Recalculé d'après les opérations ou l'historique.
    Calcule,
    /// Estimé (versements sans valeur connue).
    Estime,
    /// Bien : prix d'achat.
    PrixAchat,
    /// Bien : estimation d'après les ventes de la commune (DVF).
    EstimationMarche,
    /// Saisi à la main.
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

    /// Chiffre lu chez l'établissement (et non déclaré ou estimé).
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
    /// Actif brut (avant dettes).
    pub gross_cents: Cents,
    /// Passif : capital restant dû et autres dettes.
    pub debt_cents: Cents,
    pub net_cents: Cents,
    /// Comptes courants et livrets disponibles.
    pub liquid_cents: Cents,
    pub real_estate_net_cents: Cents,
    pub financial_net_cents: Cents,
    /// Variation du patrimoine net sur 12 mois, si l'historique remonte assez.
    pub change_12m_cents: Option<Cents>,
}

/// Part d'une répartition (catégorie, personne).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Share {
    pub label: String,
    /// Index de couleur (ordre fixe des catégories de l'application).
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
    /// « Mariés sous un régime de communauté », « Pacsés »…
    pub union: Option<String>,
    pub children: usize,
}

/// Un bien immobilier.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PropertyRow {
    pub account_id: i64,
    pub name: String,
    /// « Appartement, 62 m² · Lyon 3e » ou l'adresse.
    pub description: String,
    pub usage: String,
    pub acquired_on: NaiveDate,
    pub purchase_price_cents: Cents,
    /// Détention : « Robin 50 %, Julie 50 % ».
    pub owners: String,
    /// Valeur du bien entier.
    pub value_cents: Cents,
    pub value_date: Option<NaiveDate>,
    pub origin: ValueOrigin,
    /// Valeur brute retenue dans le périmètre (quote-part).
    pub counted_cents: Cents,
}

/// Un compte ou un placement.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssetRow {
    pub account_id: i64,
    pub name: String,
    pub institution: String,
    pub kind: String,
    pub owners: String,
    pub opened_on: Option<NaiveDate>,
    /// Valeur du compte entier.
    pub value_cents: Cents,
    pub value_date: Option<NaiveDate>,
    pub origin: ValueOrigin,
    /// Valeur retenue dans le périmètre (quote-part, démembrement).
    pub counted_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
}

/// Une famille de comptes (liquidités, épargne réglementée, bourse…).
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

/// Une dette.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DebtRow {
    pub label: String,
    /// « Crédit immobilier · Appartement Lyon », « Crédit à la consommation ».
    pub nature: String,
    pub borrowed_cents: Option<Cents>,
    pub rate_pct: Option<f64>,
    /// Échéance du mois, assurance comprise.
    pub monthly_cents: Option<Cents>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    /// Capital restant dû sur la dette entière.
    pub remaining_cents: Cents,
    /// Part retenue dans le périmètre.
    pub counted_cents: Cents,
    /// « Robin 100 %, Julie 100 % » (quotités d'assurance emprunteur).
    pub insurance: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Budget {
    pub income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    /// « dépenses réelles (opérations) » ou « budget saisi ».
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
    /// Qui l'établit (« Moi »).
    pub author: String,
    /// « Foyer de Robin et Julie », « Robin », « Robin · Immobilier ».
    pub scope_label: String,
    pub totals: Totals,
    /// Actif brut par famille.
    pub by_category: Vec<Share>,
    /// Patrimoine net par personne (vide s'il n'y en a qu'une).
    pub by_person: Vec<Share>,
    pub family: Option<Family>,
    pub properties: Vec<PropertyRow>,
    pub groups: Vec<AssetGroup>,
    pub positions: Vec<PositionsBlock>,
    pub debts: Vec<DebtRow>,
    pub budget: Option<Budget>,
    pub transmission: Option<Transmission>,
    /// Patrimoine net en fin de mois (au plus 10 ans).
    pub history: Vec<(NaiveDate, Cents)>,
    /// Part de l'actif dont la valeur a été lue chez l'établissement.
    pub verified_share: f64,
    /// Un compte est démembré (usufruit, nue-propriété) dans le périmètre.
    pub has_dismemberment: bool,
    pub has_estimated_property: bool,
}
