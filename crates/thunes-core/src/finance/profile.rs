//! Profil financier saisi par l'utilisateur : revenus, dépenses, réglages des
//! indicateurs et informations complémentaires par compte (frais, ouverture).
//!
//! Le profil est stocké tel quel (JSON) dans la table `settings` du coffre
//! chiffré : il n'a pas besoin de requêtes SQL, et cela évite toute migration.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents};

/// Clé du profil dans la table `settings`.
pub const PROFILE_KEY: &str = "finance.profile";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Mensuel,
    Trimestriel,
    Annuel,
}

impl Frequency {
    /// Nombre d'occurrences par an.
    pub fn per_year(self) -> f64 {
        match self {
            Self::Mensuel => 12.0,
            Self::Trimestriel => 4.0,
            Self::Annuel => 1.0,
        }
    }

    pub fn monthly(self, amount: Cents) -> f64 {
        amount as f64 * self.per_year() / 12.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncomeKind {
    Salaire,
    Prime,
    TreiziemeMois,
    Interessement,
    Independant,
    Loyers,
    Dividendes,
    Pension,
    Allocations,
    Autre,
}

impl IncomeKind {
    /// Revenu d'activité (sert au plafond de déduction PER).
    pub fn is_professional(self) -> bool {
        matches!(self, Self::Salaire | Self::Prime | Self::TreiziemeMois | Self::Independant)
    }

    /// Revenu régulier et prévisible (le reste est variable : primes, intéressement…).
    pub fn is_recurring(self) -> bool {
        matches!(
            self,
            Self::Salaire | Self::Independant | Self::Loyers | Self::Pension | Self::Allocations
        )
    }

    /// Revenu qui ne dépend pas du travail (revenu « passif »).
    pub fn is_passive(self) -> bool {
        matches!(self, Self::Loyers | Self::Dividendes)
    }
}

/// Poste de dépense. Sert aussi de catégorie pour les opérations bancaires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseKind {
    Logement,
    CreditImmo,
    CreditConso,
    Impots,
    /// Cotisations sociales d'indépendant (URSSAF).
    Urssaf,
    Assurances,
    Energie,
    Telecom,
    Transport,
    Alimentation,
    Enfants,
    Sante,
    Abonnements,
    Shopping,
    Restaurants,
    Loisirs,
    Vacances,
    Dons,
    Autre,
}

impl ExpenseKind {
    pub const ALL: [Self; 19] = [
        Self::Logement,
        Self::CreditImmo,
        Self::CreditConso,
        Self::Impots,
        Self::Urssaf,
        Self::Assurances,
        Self::Energie,
        Self::Telecom,
        Self::Transport,
        Self::Alimentation,
        Self::Enfants,
        Self::Sante,
        Self::Abonnements,
        Self::Shopping,
        Self::Restaurants,
        Self::Loisirs,
        Self::Vacances,
        Self::Dons,
        Self::Autre,
    ];

    /// Dépense contrainte, difficile à réduire à court terme.
    pub fn is_essential(self) -> bool {
        matches!(
            self,
            Self::Logement
                | Self::CreditImmo
                | Self::CreditConso
                | Self::Impots
                | Self::Urssaf
                | Self::Assurances
                | Self::Energie
                | Self::Telecom
                | Self::Transport
                | Self::Alimentation
                | Self::Enfants
                | Self::Sante
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IncomeLine {
    pub id: String,
    /// Personne concernée ; absent = revenu du foyer.
    #[serde(default)]
    pub person_id: Option<i64>,
    pub label: String,
    pub kind: IncomeKind,
    /// Montant net versé (après prélèvement à la source) par occurrence, en centimes.
    pub amount_cents: Cents,
    pub frequency: Frequency,
    /// Montant tenu à jour par les bulletins de paie de la personne (net versé
    /// mensuel moyen sur 12 mois, primes lissées) : une seule source pour le salaire.
    #[serde(default)]
    pub from_payslips: bool,
    /// Montant tenu à jour par les factures encaissées de la personne (net
    /// après URSSAF, moyenne mensuelle sur 12 mois) : revenu d'indépendant.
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
    /// Dépense incompressible ; par défaut selon le poste.
    #[serde(default)]
    pub essential: Option<bool>,
}

impl ExpenseLine {
    pub fn is_essential(&self) -> bool {
        self.essential.unwrap_or_else(|| self.kind.is_essential())
    }
}

/// Informations complémentaires sur un compte.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountMeta {
    /// Frais annuels totaux (gestion + unités de compte), 0.006 = 0,6 %/an.
    #[serde(default)]
    pub annual_fee: Option<f64>,
    /// Date d'ouverture (fiscalité de l'assurance vie et du PEA).
    #[serde(default)]
    pub opened_on: Option<NaiveDate>,
    /// Taux d'intérêt d'un livret bancaire, d'un Livret jeune ou d'un PEL
    /// (0.03 = 3 %/an), quand il n'est pas réglementé ou fixé à l'ouverture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interest_rate: Option<f64>,
}

/// Où va l'épargne mensuelle quand on calcule la date d'indépendance financière.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SavingsSource {
    /// Le taux mesuré sur 12 mois s'il existe, sinon le budget déclaré.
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
    /// Infos complémentaires par compte (clé = id du compte).
    #[serde(default)]
    pub accounts: BTreeMap<i64, AccountMeta>,
    /// Taux de retrait « sûr » de la règle des 4 %.
    #[serde(default = "default_withdrawal_rate")]
    pub withdrawal_rate: f64,
    /// Dépenses annuelles visées une fois indépendant ; à défaut, les dépenses actuelles.
    #[serde(default)]
    pub fire_annual_spending_cents: Option<Cents>,
    /// Compter la résidence principale dans le patrimoine « FIRE » (non par défaut :
    /// on ne peut pas vivre de sa résidence principale).
    #[serde(default)]
    pub fire_include_main_residence: bool,
    #[serde(default)]
    pub savings_source: SavingsSource,
    /// Cible d'épargne de précaution, en mois de dépenses.
    #[serde(default = "default_emergency_months")]
    pub emergency_target_months: f64,
    /// Inflation retenue pour les rendements réels.
    #[serde(default = "default_inflation")]
    pub inflation: f64,
    /// Règles de catégorisation ajoutées par l'utilisateur (prioritaires).
    #[serde(default)]
    pub category_rules: Vec<crate::finance::categorize::Rule>,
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
        }
    }
}

impl FinanceProfile {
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

/// Frais annuels supposés quand l'utilisateur ne les a pas saisis.
pub fn default_fee(kind: AccountKind) -> f64 {
    match kind {
        // Frais de gestion sur unités de compte ~0,5 à 1 % + frais des fonds.
        AccountKind::AssuranceVie => 0.0075,
        AccountKind::Per => 0.008,
        // Courtier en ligne sans droits de garde, investi en ETF (frais courants 0,2 à 0,4 %).
        AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto => 0.003,
        // Fonds d'épargne salariale : frais courants moyens des FCPE.
        AccountKind::EpargneSalariale => 0.006,
        _ => 0.0,
    }
}
