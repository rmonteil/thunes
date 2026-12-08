//! Indicateurs financiers : budget déclaré, taux d'épargne (déclaré et mesuré),
//! reste à vivre, épargne de précaution, endettement, patrimoine brut / net,
//! indépendance financière (règle des 4 %), rendement réel (TRI), frais,
//! plafonds réglementaires, diversification, dépenses catégorisées, score de
//! santé financière et comparaison aux ménages français du même âge.
//!
//! Tout est calculé pour un **périmètre** : chaque compte a un poids (sa
//! quote-part pour les personnes retenues, voir `people`), et les lignes de
//! revenus et dépenses sont filtrées par personne.

pub mod categorize;
pub mod custom;
pub mod fee;
pub mod forecast;
pub mod profile;
pub mod split;

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::loan::LoanMonth;
use crate::model::{Account, AccountKind, Category, Cents, Valuation};
use crate::projection::default_assumption;
use crate::realestate::{Property, Usage};
use categorize::{KindAmount, Operation, Spending};
use profile::{ExpenseKind, FinanceProfile, IncomeKind, SavingsSource};

// ------------------------------------------------------------------ repères 2026

/// Plafonds de versement 2026 (hors intérêts capitalisés), en centimes.
pub fn ceiling_cents(kind: AccountKind) -> Option<Cents> {
    match kind {
        AccountKind::LivretA => Some(22_950_00),
        AccountKind::Ldds => Some(12_000_00),
        AccountKind::Lep => Some(10_000_00),
        AccountKind::Pel => Some(61_200_00),
        AccountKind::Cel => Some(15_300_00),
        AccountKind::LivretJeune => Some(1_600_00),
        AccountKind::Pea => Some(150_000_00),
        // PEA + PEA-PME : 225 000 € cumulés
        AccountKind::PeaPme => Some(225_000_00),
        _ => None,
    }
}

/// Source officielle du plafond d'une enveloppe (identifiant de `src/lib/sources.ts`).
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

/// Plafond commun du PEA et du PEA-PME d'un même titulaire.
pub const PEA_GLOBAL_CEILING_CENTS: Cents = 225_000_00;

/// Plafond annuel de la Sécurité sociale de l'année précédente (base du plafond
/// de déduction PER des versements 2026) : 47 100 € (PASS 2025).
pub const PASS_PREVIOUS_CENTS: Cents = 47_100_00;
/// Seuil d'endettement recommandé par le HCSF.
pub const DEBT_RATIO_LIMIT: f64 = 0.35;
/// Garantie des dépôts (FGDR) par établissement et par personne.
pub const DEPOSIT_GUARANTEE_CENTS: Cents = 100_000_00;

/// Patrimoine brut médian des ménages selon l'âge de la personne de référence
/// (Insee, enquête Histoire de vie et Patrimoine, début 2024).
pub const INSEE_MEDIAN_BY_AGE: [(u32, u32, &str, Cents); 6] = [
    (0, 29, "moins de 30 ans", 26_100_00),
    (30, 39, "30 à 39 ans", 146_200_00),
    (40, 49, "40 à 49 ans", 215_200_00),
    (50, 59, "50 à 59 ans", 254_100_00),
    (60, 69, "60 à 69 ans", 245_000_00),
    (70, 200, "70 ans ou plus", 247_600_00),
];
/// Médiane tous âges confondus, même source.
pub const INSEE_MEDIAN_ALL_CENTS: Cents = 205_100_00;

// ------------------------------------------------------------------ entrées

/// Tout ce dont les indicateurs ont besoin.
pub struct Inputs<'a> {
    pub accounts: &'a [Account],
    pub valuations: &'a [Valuation],
    pub properties: &'a [Property],
    /// Opérations des comptes courants (pour les dépenses catégorisées).
    pub operations: &'a [Operation],
    pub profile: &'a FinanceProfile,
    /// Poids de chaque compte dans le périmètre (0..1, absent = 0).
    pub weights: &'a HashMap<i64, f64>,
    /// Personnes retenues (déjà résolues : le foyer si rien n'est choisi).
    pub persons: &'a [i64],
    /// Personnes du foyer.
    pub household: &'a [i64],
    /// Âge de la personne de référence, s'il est connu.
    pub age: Option<u32>,
    pub today: NaiveDate,
    /// Net imposable annuel des salaires d'après les bulletins de paie, par personne :
    /// prioritaire sur le budget pour le plafond PER.
    pub salary_taxable: &'a BTreeMap<i64, Cents>,
    /// Revenu professionnel annuel d'indépendant d'après les factures (après
    /// abattement micro ou au réel), par personne : prioritaire sur le budget.
    pub freelance_pro: &'a BTreeMap<i64, Cents>,
    /// Cours du MSCI World (ETF en euros) pour comparer les performances, s'ils sont en cache.
    pub msci_world: Option<&'a BTreeMap<NaiveDate, f64>>,
    /// Argent réservé aux projets d'épargne, par compte (projects::Summary) :
    /// il n'est pas compté dans l'épargne de précaution.
    pub reserved: &'a BTreeMap<i64, Cents>,
    /// Enveloppes des dépenses qui reviennent, par compte (projects::Summary) :
    /// ni précaution, ni argent disponible.
    pub provisions: &'a BTreeMap<i64, Cents>,
    /// Enveloppes sans compte précis : elles attendent sur les comptes courants.
    pub provisions_unassigned_cents: Cents,
    /// Retraites obligatoires des personnes retenues (source : `Store::pension_plans`).
    pub pensions: &'a [crate::retirement::PensionPlan],
    /// Titulaire principal de chaque compte (PEA, PER : comptes individuels).
    /// Absent : compte du titulaire par défaut.
    pub holders: &'a HashMap<i64, i64>,
    /// Impôt sur le revenu prélevé à la source chaque mois sur les revenus du
    /// budget (bulletins, ou taux de l'avis) : le taux d'endettement des
    /// banques part des revenus avant impôt.
    pub withholding_monthly_cents: Cents,
    /// Frais moyens des lignes de chaque compte (`Store::line_fees`), pour l'estimation unique des frais.
    pub line_fees: &'a BTreeMap<i64, f64>,
    /// Opérations permanentes (`Store::list_standing_orders`) : prioritaires
    /// sur les séries détectées dans la prévision de solde.
    pub standing: &'a [crate::standing::StandingOrder],
    /// Cotisations URSSAF déjà dues sur les factures encaissées (périmètre).
    pub freelance_due_cents: Cents,
}

// ------------------------------------------------------------------ sorties

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Budget {
    pub income_monthly_cents: Cents,
    /// Salaires, pensions, loyers… : revenus réguliers.
    pub recurring_income_monthly_cents: Cents,
    /// Primes, 13e mois, intéressement… lissés sur 12 mois.
    pub variable_income_monthly_cents: Cents,
    pub passive_income_monthly_cents: Cents,
    pub income_by_kind: Vec<KindAmount<IncomeKind>>,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub discretionary_monthly_cents: Cents,
    pub expenses_by_kind: Vec<KindAmount<ExpenseKind>>,
    /// Mensualités de crédit immobilier reprises des biens (si non saisies à la main).
    pub auto_loan_monthly_cents: Cents,
    /// Part « capital » des mensualités de crédit : comptée comme épargne dans les taux.
    pub loan_principal_monthly_cents: Cents,
    /// Intérêts et assurance emprunteur du mois (tableau d'amortissement) : des coûts.
    pub loan_interest_monthly_cents: Cents,
    pub loan_insurance_monthly_cents: Cents,
    /// Biens dont un crédit court ce mois-ci : la fiche du bien est la référence du crédit.
    pub loan_account_ids: Vec<i64>,
    /// Revenus − dépenses (trésorerie disponible chaque mois).
    pub savings_capacity_monthly_cents: Cents,
    /// Revenus − dépenses contraintes : ce qui reste pour vivre et épargner.
    pub remaining_to_live_monthly_cents: Cents,
    pub savings_rate: Option<f64>,
    /// Taux d'épargne si l'on ne gardait que les dépenses contraintes.
    pub max_savings_rate: Option<f64>,
    /// Taux d'épargne sur les seuls revenus réguliers (sans les primes).
    pub savings_rate_without_bonus: Option<f64>,
    pub has_incomes: bool,
    pub has_expenses: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthSavings {
    pub month: String,
    pub savings_cents: Cents,
    pub rate: Option<f64>,
    /// Aucun compte n'avait encore de valeur au début du mois.
    pub unknown: bool,
}

/// Épargne réellement constituée, mesurée sur le patrimoine (plus-values exclues).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Measured {
    pub months: Vec<MonthSavings>,
    pub last_12m_cents: Cents,
    /// Nombre de mois réellement mesurés parmi les 12.
    pub months_known: u32,
    pub monthly_avg_cents: Option<Cents>,
    pub rate: Option<f64>,
    /// Placements sans « montant versé » : on ne peut pas séparer versements
    /// et plus-values, ils sont exclus de la mesure.
    pub excluded_accounts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Wealth {
    pub gross_cents: Cents,
    pub debt_cents: Cents,
    pub net_cents: Cents,
    /// Comptes courants et livrets disponibles (PEL exclu).
    pub liquid_cents: Cents,
    /// Tout sauf l'immobilier.
    pub financial_cents: Cents,
    pub real_estate_net_cents: Cents,
    pub main_residence_net_cents: Cents,
    pub by_category: Vec<KindAmount<Category>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Emergency {
    pub liquid_cents: Cents,
    pub monthly_expenses_cents: Cents,
    pub months: Option<f64>,
    pub target_months: f64,
    pub target_cents: Cents,
    /// Positif = il manque, négatif = surplus qui pourrait être investi.
    pub gap_cents: Cents,
    /// Liquidités réservées à des projets d'épargne, retirées de `liquid_cents`.
    pub reserved_cents: Cents,
    /// Enveloppes des dépenses qui reviennent, retirées de `liquid_cents`.
    pub provisions_cents: Cents,
}

/// « Vrai disponible » : le solde des comptes courants moins l'argent qui y est
/// déjà promis (sorties prévues d'ici la fin du mois, enveloppes des dépenses qui
/// reviennent, parts réservées aux projets, cotisations URSSAF déjà dues).
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Available {
    /// Solde des comptes courants aujourd'hui (le même que le solde prévu).
    pub balance_cents: Cents,
    /// Enveloppes qui attendent sur les comptes courants.
    pub provisions_cents: Cents,
    /// Parts de comptes courants réservées aux projets d'épargne.
    pub projects_cents: Cents,
    /// Sorties prévues d'ici la fin du mois (opérations permanentes et régulières).
    pub upcoming_out_cents: Cents,
    /// Cotisations URSSAF des factures d'indépendant déjà encaissées, pas encore payées.
    pub urssaf_cents: Cents,
    /// Solde − sorties prévues − enveloppes − projets − URSSAF : ce qui peut vraiment être dépensé.
    pub available_cents: Cents,
    /// Toutes les enveloppes, où qu'elles attendent (livret compris).
    pub all_provisions_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LoanLine {
    pub account_id: i64,
    pub name: String,
    /// Échéance du mois, assurance comprise.
    pub monthly_cents: Cents,
    /// Dont intérêts et assurance (le reste est du capital, donc de l'épargne).
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
    pub remaining_cents: Cents,
    pub rate_pct: f64,
    pub end_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Debt {
    /// Revenus mensuels retenus : avant impôt à la source, loyers à 70 %.
    pub income_monthly_cents: Cents,
    /// « calculé comme les banques : … »
    pub income_basis: String,
    pub monthly_payments_cents: Cents,
    pub ratio: Option<f64>,
    pub limit: f64,
    pub remaining_cents: Cents,
    /// Capital restant dû / valeur des biens.
    pub loan_to_value: Option<f64>,
    pub loans: Vec<LoanLine>,
    /// Mensualité supplémentaire possible avant 35 %.
    pub extra_capacity_monthly_cents: Option<Cents>,
    /// Montant empruntable sur 20 et 25 ans avec cette mensualité (taux supposé).
    pub borrowing_capacity_20y_cents: Option<Cents>,
    pub borrowing_capacity_25y_cents: Option<Cents>,
    pub assumed_rate: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fire {
    pub annual_spending_cents: Cents,
    pub withdrawal_rate: f64,
    pub target_cents: Cents,
    pub assets_cents: Cents,
    pub progress: Option<f64>,
    /// Revenu mensuel que le patrimoine peut verser aujourd'hui selon la règle.
    pub passive_income_monthly_cents: Cents,
    /// Rendement réel attendu (après inflation) du patrimoine retenu.
    pub expected_real_return: f64,
    pub monthly_savings_cents: Cents,
    pub savings_source: SavingsSource,
    pub months_to_fire: Option<u32>,
    pub fire_date: Option<NaiveDate>,
    pub fire_age: Option<u32>,
    /// Patrimoine qui, sans plus rien verser, atteindrait l'objectif à 64 ans.
    pub coast_target_cents: Option<Cents>,
    /// Effet d'une épargne de +100 €/mois sur la date.
    pub months_saved_per_100: Option<i64>,
    /// Objectif sans tenir compte des retraites (dépenses ÷ taux de retrait).
    pub target_without_pension_cents: Cents,
    /// Retraites obligatoires prévues du périmètre (net mensuel, euros d'aujourd'hui),
    /// en travaillant jusqu'au départ prévu.
    pub pension_monthly_cents: Option<Cents>,
    /// Premier départ à la retraite prévu.
    pub pension_start: Option<NaiveDate>,
    /// Objectif à la date d'indépendance (les retraites y sont plus faibles si l'on arrête tôt).
    pub target_at_fire_cents: Option<Cents>,
    /// Retraites à cette date (arrêt de l'activité au moment de l'indépendance).
    pub pension_at_fire_monthly_cents: Option<Cents>,
    /// Âge visé par le « Coast FIRE » (départ à la retraite prévu, sinon 64 ans).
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
    /// Taux de rendement interne annualisé, si au moins 1 an d'historique.
    pub irr: Option<f64>,
    pub expected: f64,
    /// Mêmes versements placés sur Livret A, protégés de l'inflation ou sur le MSCI World.
    pub compare: Option<crate::securities::perf::Comparison>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Returns {
    pub expected_nominal: Option<f64>,
    pub expected_real: Option<f64>,
    pub irr: Option<f64>,
    pub accounts: Vec<AccountReturn>,
    /// Comparaison de l'ensemble des placements (au moins 1 an d'historique).
    pub compare: Option<crate::securities::perf::Comparison>,
    /// Taux du jour des livrets (pas de TRI : leur rendement est leur taux).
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
    /// D'où vient le taux (saisi, lignes, établissement, moyenne du marché).
    pub fee_source: fee::FeeSource,
    /// « frais habituels chez BoursoBank », « frais moyens des fonds »…
    pub fee_label: String,
    pub annual_cents: Cents,
    /// Manque à gagner sur 20 ans (effet cumulé des frais sur les intérêts composés).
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
    /// `used` vient du montant versé (sinon de la valeur, intérêts compris).
    pub from_invested: bool,
    pub fill: f64,
    pub room_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Maturity {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub opened_on: Option<NaiveDate>,
    /// 8 ans pour l'assurance vie, 5 ans pour le PEA.
    pub matures_on: Option<NaiveDate>,
    pub mature: bool,
    /// Date d'ouverture non saisie : on prend la première valeur connue (le
    /// contrat est au moins aussi ancien, l'échéance réelle est donc antérieure).
    pub opened_estimated: bool,
    /// Assurance vie de plus de 8 ans : rachat possible cette année sans impôt
    /// sur le revenu (abattement de 4 600 € sur la part de gains ; 9 200 € pour
    /// un couple marié ou pacsé). Seuls les prélèvements sociaux restent dus.
    pub tax_free_withdrawal_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PerCeiling {
    pub person_id: Option<i64>,
    pub professional_income_cents: Cents,
    pub ceiling_cents: Cents,
    /// Calculé sur le net imposable des bulletins de paie (sinon estimé depuis le budget).
    pub from_payslips: bool,
    /// Revenu d'indépendant calculé d'après les factures.
    #[serde(default)]
    pub from_invoices: bool,
    /// Versé cette année sur les PER de la personne (hausses du total versé).
    pub paid_this_year_cents: Cents,
    /// Reste déductible cette année : plafond moins les versements de l'année.
    pub room_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Ceilings {
    pub accounts: Vec<CeilingLine>,
    pub maturities: Vec<Maturity>,
    pub per: Vec<PerCeiling>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstitutionExposure {
    pub institution: String,
    pub deposits_cents: Cents,
    pub total_cents: Cents,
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
    /// Mois de dépenses courantes couverts par les liquidités.
    pub liquid_months: Option<f64>,
    /// Mois de dépenses contraintes couverts par tout le patrimoine financier.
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
    /// 0..100, absent si trop peu de données.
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
    /// Où corriger ou approfondir : un écran, ou le champ d'un compte.
    pub action: Option<InsightAction>,
    /// Source officielle du chiffre cité : identifiant de la table unique
    /// `src/lib/sources.ts` (lien affiché sous l'alerte).
    pub source: Option<&'static str>,
}

/// Passerelle d'une alerte vers l'endroit où agir.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct InsightAction {
    pub label: String,
    /// Écran (« budget », « objectifs », « reglages »…) et onglet éventuel.
    pub view: Option<String>,
    pub tab: Option<String>,
    /// Compte à ouvrir, par identifiant ou par nom, et champ à mettre en avant.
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
    /// Impôt sur la fortune immobilière estimé (patrimoine immobilier du périmètre).
    pub ifi: Ifi,
    /// Le taux d'épargne de référence, le seul affiché comme tel.
    pub savings: SavingsRate,
    /// Dépenses mensuelles de référence (précaution, FIRE, autonomie).
    pub expenses: ExpenseBasis,
    /// Solde prévu des comptes courants (30 jours, fin de mois) et découverts.
    pub forecast: forecast::Forecast,
    /// Vrai disponible des comptes courants (solde − enveloppes − projets).
    pub available: Available,
}

/// D'où vient un chiffre de référence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Opérations bancaires (au moins 3 mois).
    Operations,
    /// Variations du patrimoine (versements, capital remboursé).
    Patrimoine,
    /// Budget saisi.
    Budget,
    Aucune,
}

/// Taux d'épargne unique : opérations, sinon patrimoine, sinon budget.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SavingsRate {
    pub rate: Option<f64>,
    pub monthly_cents: Cents,
    pub income_monthly_cents: Cents,
    pub source: Source,
    /// Nombre de mois sur lesquels porte la mesure.
    pub months: u32,
    /// Capital de crédit immobilier remboursé chaque mois, compté comme épargne
    /// (les intérêts et l'assurance restent des dépenses).
    #[serde(default)]
    pub loan_principal_cents: Cents,
}

/// Dépenses mensuelles retenues : réelles dès 3 mois d'opérations, sinon budget.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExpenseBasis {
    pub monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub source: Source,
}

/// Mois d'opérations nécessaires pour préférer le réel au budget saisi.
pub const MIN_REAL_MONTHS: usize = 3;

fn savings_rate(budget: &Budget, measured: &Measured, spending: &Spending) -> SavingsRate {
    if spending.months.len() >= MIN_REAL_MONTHS && spending.avg_income_cents > 0 {
        // Les échéances de prêt sont des dépenses dans les relevés ; leur part
        // « capital » enrichit pourtant (la dette baisse) : on la rajoute.
        let paid = spending
            .avg_by_expense
            .iter()
            .find(|k| k.kind == ExpenseKind::CreditImmo)
            .map_or(0, |k| k.amount_cents);
        let principal = budget.loan_principal_monthly_cents.clamp(0, paid);
        let monthly = spending.avg_income_cents - spending.avg_expense_cents + principal;
        return SavingsRate {
            loan_principal_cents: principal,
            rate: ratio(monthly as f64, spending.avg_income_cents as f64),
            monthly_cents: monthly,
            income_monthly_cents: spending.avg_income_cents,
            source: Source::Operations,
            months: spending.months.len() as u32,
        };
    }
    // Mesure sur le patrimoine exploitable : 6 mois connus dont 3 avec un mouvement
    // (sinon les relevés sont trop rares pour refléter l'épargne réelle).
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
            source: Source::Patrimoine,
            months: measured.months_known,
            loan_principal_cents: budget.loan_principal_monthly_cents,
        };
    }
    if budget.has_incomes {
        return SavingsRate {
            rate: budget.savings_rate,
            monthly_cents: budget.savings_capacity_monthly_cents,
            income_monthly_cents: budget.income_monthly_cents,
            source: Source::Budget,
            months: 0,
            loan_principal_cents: budget.loan_principal_monthly_cents,
        };
    }
    SavingsRate {
        rate: None,
        monthly_cents: 0,
        income_monthly_cents: 0,
        source: Source::Aucune,
        months: 0,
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
        source: Source::Aucune,
    }
}

// ------------------------------------------------------------------ séries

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

    /// Valeur brute pondérée (bien entier × poids pour l'immobilier).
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

/// Part des lignes « foyer » attribuée à la sélection : 1 si tout le foyer est
/// retenu, sinon au prorata des revenus personnels (à défaut, du nombre de personnes).
fn household_factor(inp: &Inputs) -> f64 {
    let all = inp.household.iter().all(|p| inp.persons.contains(p));
    if all || inp.household.is_empty() {
        return 1.0;
    }
    let personal = |pred: &dyn Fn(i64) -> bool| -> f64 {
        inp.profile
            .incomes
            .iter()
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
    for l in &inp.profile.incomes {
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
    for l in &inp.profile.expenses {
        let m = l.frequency.monthly(l.amount_cents) * line_factor(l.person_id, inp, hh);
        *by_expense.entry(l.kind).or_default() += m;
        if l.is_essential() {
            essential += m;
        }
    }
    // Mensualités des crédits immobiliers saisis avec les biens, si l'utilisateur
    // ne les a pas déjà mises dans ses dépenses.
    let month = loan_month(tracks, inp.today);
    let auto_loans = if by_expense.contains_key(&ExpenseKind::CreditImmo) {
        0.0
    } else {
        month.total_cents() as f64
    };
    if auto_loans > 0.0 {
        *by_expense.entry(ExpenseKind::CreditImmo).or_default() += auto_loans;
        essential += auto_loans;
    }
    let income = recurring + variable;
    let expenses: f64 = by_expense.values().sum();
    // Le capital remboursé chaque mois enrichit : c'est de l'épargne (convention
    // de l'épargne « mesurée », qui le compte aussi).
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
    }
}

/// Capital remboursé sur le dernier mois (part épargne des mensualités).
fn loan_principal(tracks: &[Track], today: NaiveDate) -> f64 {
    let before = today.checked_sub_months(Months::new(1)).unwrap_or(today);
    tracks
        .iter()
        .filter(|t| t.property.is_some())
        .map(|t| t.loan_at(before) - t.loan_at(today))
        .sum()
}

/// Échéance du mois de tous les biens (capital, intérêts, assurance), à la quote-part.
fn loan_month(tracks: &[Track], today: NaiveDate) -> LoanMonth {
    let mut m = LoanMonth::default();
    for t in tracks {
        if let Some(p) = t.property {
            m.add(p.loan_month(today).scaled(t.weight));
        }
    }
    m
}

// ------------------------------------------------------------------ épargne mesurée

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Épargne constituée entre deux dates, et comptes impossibles à mesurer.
fn saved_between(
    tracks: &[Track],
    start: NaiveDate,
    end: NaiveDate,
    excluded: &mut Vec<String>,
) -> (f64, bool) {
    let mut total = 0.0;
    let mut any_known = false;
    for t in tracks {
        let Some(first) = t.first_date() else {
            continue;
        };
        if let Some(p) = t.property {
            // Capital remboursé + apport à l'achat.
            any_known |= first <= start;
            total += t.loan_at(start) - t.loan_at(end);
            if p.purchase_date > start && p.purchase_date <= end {
                let loan = p.loan_amount_cents();
                total += (p.total_cost_cents() - loan).max(0) as f64 * t.weight;
            }
            continue;
        }
        if first > start {
            // Compte apparu pendant la période : on ne sait pas s'il est nouveau.
            continue;
        }
        any_known = true;
        let kind = t.account.kind;
        if is_cash(kind) || kind == AccountKind::Credit {
            // Pour un crédit, le capital remboursé est de l'épargne (la dette remonte vers 0).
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
    (total, any_known)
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
        // Différence entre la veille du mois et son dernier jour.
        let (saved, known) = saved_between(
            tracks,
            start.pred_opt().unwrap_or(start),
            end.pred_opt().unwrap_or(end),
            &mut excluded,
        );
        months.push(MonthSavings {
            month: format!("{:04}-{:02}", start.year(), start.month()),
            savings_cents: if known { c(saved) } else { 0 },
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

// ------------------------------------------------------------------ patrimoine

fn wealth(tracks: &[Track], today: NaiveDate) -> Wealth {
    let (mut gross, mut debt, mut liquid, mut re, mut rp) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut by_cat: BTreeMap<Category, f64> = BTreeMap::new();
    for t in tracks {
        let g = t.gross(today);
        let l = t.loan_at(today);
        // Un crédit conso (ou un découvert) est une dette, pas un actif négatif.
        if g < 0.0 {
            debt -= g;
        } else {
            gross += g;
        }
        debt += l;
        *by_cat.entry(t.account.kind.category()).or_default() += g - l;
        if is_liquid(t.account.kind) {
            liquid += g;
        }
        if let Some(p) = t.property {
            re += g - l;
            if p.usage == Usage::ResidencePrincipale {
                rp += g - l;
            }
        }
    }
    let mut by_category: Vec<_> = by_cat
        .into_iter()
        .map(|(kind, v)| KindAmount {
            kind,
            amount_cents: c(v),
        })
        .filter(|k| k.amount_cents != 0)
        .collect();
    by_category.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
    let net = gross - debt;
    Wealth {
        gross_cents: c(gross),
        debt_cents: c(debt),
        net_cents: c(net),
        liquid_cents: c(liquid),
        financial_cents: c(net - re),
        real_estate_net_cents: c(re),
        main_residence_net_cents: c(rp),
        by_category,
    }
}

// ------------------------------------------------------------------ endettement

/// Capital empruntable pour une mensualité, un taux annuel et une durée.
pub fn borrowable(monthly: f64, annual_rate: f64, years: u32) -> f64 {
    let n = years as f64 * 12.0;
    let r = annual_rate / 12.0;
    if r == 0.0 {
        monthly * n
    } else {
        monthly * (1.0 - (1.0 + r).powf(-n)) / r
    }
}

/// Taux supposés pour la capacité d'emprunt (courtiers, novembre 2026 : 3,7 %
/// sur 20 ans, 3,8 % sur 25 ans), plus une assurance de 0,30 % par an du capital.
const ASSUMED_MORTGAGE_RATE: f64 = 0.038;
const ASSUMED_MORTGAGE_RATE_20Y: f64 = 0.037;
const ASSUMED_INSURANCE_RATE: f64 = 0.003;

/// Capital empruntable quand la mensualité doit aussi payer l'assurance.
pub fn borrowable_insured(monthly: f64, annual_rate: f64, years: u32) -> f64 {
    let per_euro = 1.0 / borrowable(1.0, annual_rate, years) + ASSUMED_INSURANCE_RATE / 12.0;
    monthly / per_euro
}

/// Revenus retenus pour le taux d'endettement, calculé comme les banques :
/// revenus avant impôt à la source, loyers comptés à 70 %.
pub fn debt_income_cents(budget: &Budget, withholding_monthly_cents: Cents) -> Cents {
    let rents: Cents = budget
        .income_by_kind
        .iter()
        .filter(|k| k.kind == IncomeKind::Loyers)
        .map(|k| k.amount_cents)
        .sum();
    budget.income_monthly_cents + withholding_monthly_cents.max(0)
        - c(rents as f64 * (1.0 - DEBT_RENT_SHARE))
}

/// Part des loyers retenue par les banques (vacance, charges).
pub const DEBT_RENT_SHARE: f64 = 0.70;
/// Libellé de la base du taux d'endettement.
pub const DEBT_INCOME_BASIS: &str =
    "calculé comme les banques : revenus avant impôt, 70 % des loyers";

fn debt(
    tracks: &[Track],
    budget: &Budget,
    today: NaiveDate,
    withholding_monthly_cents: Cents,
) -> Debt {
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
            let month = l.month_at(today).scaled(t.weight);
            loans.push(LoanLine {
                account_id: t.account.id,
                name: if p.loans.len() > 1 {
                    let label = if l.label.trim().is_empty() {
                        format!("prêt {}", i + 1)
                    } else {
                        l.label.trim().to_owned()
                    };
                    format!("{} · {label}", t.account.name)
                } else {
                    t.account.name.clone()
                },
                monthly_cents: month.total_cents(),
                interest_cents: month.interest_cents,
                insurance_cents: month.insurance_cents,
                remaining_cents: c(remaining as f64 * t.weight),
                rate_pct: l.rate_pct,
                end_date: l.end_date(),
            });
        }
    }
    let remaining: Cents = loans.iter().map(|l| l.remaining_cents).sum();
    // Mensualités : crédits saisis dans le budget (ils incluent les automatiques).
    let monthly: Cents = budget
        .expenses_by_kind
        .iter()
        .filter(|k| matches!(k.kind, ExpenseKind::CreditImmo | ExpenseKind::CreditConso))
        .map(|k| k.amount_cents)
        .sum();
    let income_cents = debt_income_cents(budget, withholding_monthly_cents);
    let income = income_cents as f64;
    let extra = (income > 0.0).then(|| c((income * DEBT_RATIO_LIMIT - monthly as f64).max(0.0)));
    Debt {
        income_monthly_cents: income_cents,
        income_basis: DEBT_INCOME_BASIS.into(),
        monthly_payments_cents: monthly,
        ratio: ratio(monthly as f64, income),
        limit: DEBT_RATIO_LIMIT,
        remaining_cents: remaining,
        loan_to_value: (remaining > 0)
            .then_some(())
            .and(ratio(remaining as f64, property_value)),
        loans,
        extra_capacity_monthly_cents: extra,
        borrowing_capacity_20y_cents: extra
            .map(|m| c(borrowable_insured(m as f64, ASSUMED_MORTGAGE_RATE_20Y, 20))),
        borrowing_capacity_25y_cents: extra
            .map(|m| c(borrowable_insured(m as f64, ASSUMED_MORTGAGE_RATE, 25))),
        assumed_rate: ASSUMED_MORTGAGE_RATE,
    }
}

// ------------------------------------------------------------------ IFI

/// Seuil d'imposition à l'IFI : patrimoine immobilier net taxable au 1er janvier.
pub const IFI_THRESHOLD_CENTS: Cents = 1_300_000_00;
/// Barème de l'IFI (art. 977 du CGI) : limites hautes et taux.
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
    /// Biens immobiliers et SCPI, résidence principale abattue de 30 %, dettes déduites.
    pub taxable_cents: Cents,
    pub duty_cents: Cents,
    pub main_home_allowance_cents: Cents,
    pub debts_cents: Cents,
}

/// IFI dû pour un patrimoine net taxable, décote comprise entre 1,3 et 1,4 M€.
pub fn ifi_duty(taxable_cents: Cents) -> Cents {
    let p = taxable_cents as f64;
    if taxable_cents < IFI_THRESHOLD_CENTS {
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

fn ifi(tracks: &[Track], today: NaiveDate) -> Ifi {
    let mut gross = 0.0;
    let mut allowance = 0.0;
    let mut debts = 0.0;
    for t in tracks {
        match (t.property, t.account.kind) {
            (Some(p), _) => {
                let g = t.gross(today);
                gross += g;
                if p.usage == crate::realestate::Usage::ResidencePrincipale {
                    allowance += g * 0.30;
                }
                debts += t.loan_at(today);
            }
            // parts de SCPI : immobilières, retenues en entier
            (None, AccountKind::Scpi) => gross += t.gross(today),
            _ => {}
        }
    }
    let taxable = c((gross - allowance - debts).max(0.0));
    Ifi {
        taxable_cents: taxable,
        duty_cents: ifi_duty(taxable),
        main_home_allowance_cents: c(allowance),
        debts_cents: c(debts),
    }
}

// ------------------------------------------------------------------ rendement

/// Taux de rendement interne annualisé de flux datés (négatif = versement).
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

/// Flux d'un compte : valeur au premier relevé avec versé connu, versements
/// suivants, valeur actuelle.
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

/// Versements (positif) tirés des flux d'un TRI, sans la valeur finale.
fn deposits_of(flows: &[(NaiveDate, f64)]) -> Vec<(NaiveDate, f64)> {
    flows[..flows.len().saturating_sub(1)]
        .iter()
        .map(|(d, v)| (*d, -v))
        .collect()
}

fn returns(
    tracks: &[Track],
    today: NaiveDate,
    inflation: f64,
    msci: Option<&BTreeMap<NaiveDate, f64>>,
) -> Returns {
    let mut accounts = vec![];
    let mut all_flows = vec![];
    let (mut wsum, mut vsum) = (0.0, 0.0);
    for t in tracks {
        let value = t.net(today);
        let expected = default_assumption(t.account.kind).annual_return;
        if value > 0.0 {
            wsum += value * expected;
            vsum += value;
        }
        if !is_market(t.account.kind) || value <= 0.0 {
            continue;
        }
        let flows = account_flows(t, today);
        let irr = flows.as_deref().and_then(xirr);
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
            // Que des comptes-titres : la ligne après flat tax vaut aussi pour le total.
            let tax = accounts
                .iter()
                .all(|a| a.kind == AccountKind::Cto)
                .then_some(crate::securities::perf::FLAT_TAX_2026);
            crate::securities::perf::compare(&deposits, value, today, inflation, msci, tax)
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

// ------------------------------------------------------------------ frais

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
        let r = default_assumption(t.account.kind).annual_return;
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
    let value: Cents = lines.iter().map(|l| l.value_cents).sum();
    Fees {
        annual_cents: annual,
        weighted_fee: ratio(annual as f64, value as f64),
        cost_20y_cents: lines.iter().map(|l| l.cost_20y_cents).sum(),
        accounts: lines,
    }
}

// ------------------------------------------------------------------ plafonds

/// Abattement annuel sur les gains d'un rachat d'assurance vie de plus de 8 ans (personne seule).
const AV_GAINS_ALLOWANCE_CENTS: Cents = 4_600_00;

/// Cap fiscal d'une enveloppe : 8 ans pour l'assurance vie, 5 ans pour le PEA.
pub fn maturity_years(kind: AccountKind) -> Option<u32> {
    match kind {
        AccountKind::AssuranceVie => Some(8),
        AccountKind::Pea | AccountKind::PeaPme => Some(5),
        _ => None,
    }
}

/// Date du cap fiscal (plafonds et échéances, rappels).
pub fn matures_on(kind: AccountKind, opened: NaiveDate) -> Option<NaiveDate> {
    opened.checked_add_months(Months::new(maturity_years(kind)? * 12))
}

fn ceilings(tracks: &[Track], inp: &Inputs) -> Ceilings {
    let today = inp.today;
    let mut accounts = vec![];
    let mut maturities = vec![];
    // PEA et PEA-PME : le plafond s'apprécie sur le plus haut total versé (un
    // retrait ne rend pas de place), et les deux plans d'un même titulaire
    // partagent 225 000 €.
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
        if let Some(limit) = ceiling_cents(kind) {
            // Le plafond est par compte (donc par titulaire) : on ne pondère pas.
            let (used, from_invested) = used_of(t);
            let h = holder(t.account.id);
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
        // Purge annuelle des gains : 4 600 € de gains sortent sans impôt sur le revenu.
        let value = t.gross_at(today);
        let tax_free_withdrawal_cents = match (kind, mature, t.invested_at(today)) {
            (AccountKind::AssuranceVie, true, Some(inv)) if value > inv && inv > 0 => {
                let gains_share = (value - inv) as f64 / value as f64;
                Some(((AV_GAINS_ALLOWANCE_CENTS as f64 / gains_share).round() as Cents).min(value))
            }
            _ => None,
        };
        maturities.push(Maturity {
            account_id: t.account.id,
            name: t.account.name.clone(),
            kind,
            opened_on: opened,
            matures_on: matures,
            mature,
            opened_estimated: typed.is_none() && opened.is_some(),
            tax_free_withdrawal_cents,
        });
    }
    // Plafond PER : 10 % des revenus d'activité nets de l'abattement de 10 %,
    // entre 10 % et 8 × 10 % du PASS de l'année précédente. Les salaires sont
    // saisis « net versé » (après impôt à la source) : on remonte au net
    // imposable avec un facteur prudent, puis on applique l'abattement de 10 %.
    // Les revenus d'indépendant n'ont pas d'abattement de 10 %.
    const NET_PAID_TO_TAXABLE: f64 = 1.10;
    let mut pro: BTreeMap<Option<i64>, (f64, f64)> = BTreeMap::new();
    let hh = household_factor(inp);
    // Les bulletins de paie donnent le vrai net imposable : ils remplacent les
    // salaires et primes du budget de la personne.
    let from_slips: Vec<i64> = inp
        .salary_taxable
        .keys()
        .copied()
        .filter(|p| inp.persons.contains(p))
        .collect();
    for p in &from_slips {
        let annual = inp.salary_taxable[p] as f64;
        let e = pro.entry(Some(*p)).or_default();
        e.0 += annual;
        e.1 += crate::salary::tax::taxable_from_salaries(inp.salary_taxable[p]) as f64;
    }
    // Les factures donnent le vrai revenu d'indépendant (après abattement micro) :
    // elles remplacent la ligne « Revenu d'indépendant » du budget.
    let from_invoices: Vec<i64> = inp
        .freelance_pro
        .keys()
        .copied()
        .filter(|p| inp.persons.contains(p))
        .collect();
    for p in &from_invoices {
        let annual = inp.freelance_pro[p] as f64;
        let e = pro.entry(Some(*p)).or_default();
        e.0 += annual;
        e.1 += annual;
    }
    for l in inp
        .profile
        .incomes
        .iter()
        .filter(|l| l.kind.is_professional())
    {
        if l.kind != IncomeKind::Independant && l.person_id.is_some_and(|p| from_slips.contains(&p))
        {
            continue;
        }
        if l.kind == IncomeKind::Independant
            && l.person_id.is_some_and(|p| from_invoices.contains(&p))
        {
            continue;
        }
        let f = line_factor(l.person_id, inp, hh);
        if f > 0.0 {
            let annual = l.amount_cents as f64 * l.frequency.per_year() * f;
            let e = pro.entry(l.person_id).or_default();
            if l.kind == IncomeKind::Independant {
                e.0 += annual;
                e.1 += annual;
            } else {
                e.0 += annual * NET_PAID_TO_TAXABLE;
                e.1 += annual * NET_PAID_TO_TAXABLE * 0.9;
            }
        }
    }
    let floor = PASS_PREVIOUS_CENTS as f64 * 0.10;
    let cap = PASS_PREVIOUS_CENTS as f64 * 0.8;
    // Versements de l'année sur les PER de chaque titulaire.
    let mut paid: BTreeMap<Option<i64>, Cents> = BTreeMap::new();
    for t in tracks.iter().filter(|t| t.account.kind == AccountKind::Per) {
        let opened = inp
            .profile
            .accounts
            .get(&t.account.id)
            .and_then(|m| m.opened_on);
        let p = crate::deposits::paid_in_year(
            &t.invested,
            today.year(),
            opened.is_some_and(|o| o.year() == today.year()),
        );
        *paid.entry(holder(t.account.id)).or_default() += p;
    }
    let mut per: Vec<PerCeiling> = pro
        .into_iter()
        .map(|(person_id, (annual, base))| {
            let ceiling = c((base * 0.10).clamp(floor, cap));
            let p = paid.get(&person_id).copied().unwrap_or(0);
            PerCeiling {
                person_id,
                professional_income_cents: c(annual),
                ceiling_cents: ceiling,
                from_payslips: person_id.is_some_and(|p| from_slips.contains(&p)),
                from_invoices: person_id.is_some_and(|p| from_invoices.contains(&p)),
                paid_this_year_cents: p,
                room_cents: (ceiling - p).max(0),
            }
        })
        .collect();
    // PER sans titulaire connu : versements attribués au premier plafond qui ne les a pas déjà.
    if let Some(p) = paid.get(&None).copied().filter(|p| *p > 0)
        && !per.iter().any(|x| x.person_id.is_none())
        && let Some(first) = per.first_mut()
    {
        first.paid_this_year_cents += p;
        first.room_cents = (first.ceiling_cents - first.paid_this_year_cents).max(0);
    }
    Ceilings {
        accounts,
        maturities,
        per,
    }
}

// ------------------------------------------------------------------ diversification

fn diversification(tracks: &[Track], wealth: &Wealth, today: NaiveDate) -> Diversification {
    let net = wealth.net_cents as f64;
    let cat = |k: Category| {
        wealth
            .by_category
            .iter()
            .find(|x| x.kind == k)
            .map_or(0, |x| x.amount_cents) as f64
    };
    let market = cat(Category::Bourse) + cat(Category::AssuranceRetraite);
    let mut inst: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for t in tracks.iter().filter(|t| t.property.is_none()) {
        let name = if t.account.institution.trim().is_empty() {
            "Sans établissement".to_string()
        } else {
            t.account.institution.trim().to_string()
        };
        let e = inst.entry(name).or_default();
        let v = t.net(today);
        e.1 += v;
        // Livret A, LDDS et LEP ont leur propre garantie : on ne compte que les
        // comptes courants, PEL et autres livrets bancaires.
        if matches!(
            t.account.kind,
            AccountKind::CompteCourant
                | AccountKind::Pel
                | AccountKind::Cel
                | AccountKind::LivretJeune
                | AccountKind::AutreLivret
        ) {
            e.0 += v;
        }
    }
    let mut institutions: Vec<_> = inst
        .into_iter()
        .map(|(institution, (dep, tot))| InstitutionExposure {
            institution,
            deposits_cents: c(dep),
            total_cents: c(tot),
            over_guarantee: dep > DEPOSIT_GUARANTEE_CENTS as f64,
        })
        .filter(|i| i.total_cents != 0)
        .collect();
    institutions.sort_by_key(|i| std::cmp::Reverse(i.total_cents));
    let largest = wealth.by_category.first().cloned();
    Diversification {
        liquid_share: ratio(wealth.liquid_cents as f64, net),
        real_estate_share: ratio(wealth.real_estate_net_cents as f64, net),
        market_share: ratio(market, net),
        crypto_share: ratio(cat(Category::Crypto), net),
        largest_category_share: largest
            .as_ref()
            .and_then(|l| ratio(l.amount_cents as f64, net)),
        largest_category: largest,
        institutions,
    }
}

// ------------------------------------------------------------------ FIRE

/// Mois pour passer de `assets` à `target` avec un rendement réel annuel et une
/// épargne mensuelle constante (en euros d'aujourd'hui). `None` au-delà de 80 ans.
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
    // Rendement attendu des actifs retenus.
    let (mut w, mut v) = (0.0, 0.0);
    for t in tracks {
        if !p.fire_include_main_residence
            && t.property
                .is_some_and(|pr| pr.usage == Usage::ResidencePrincipale)
        {
            continue;
        }
        let val = t.net(inp.today);
        if val > 0.0 {
            w += val * default_assumption(t.account.kind).annual_return;
            v += val;
        }
    }
    // Rendement net des frais réels des placements.
    let nominal = if v > 0.0 {
        w / v - fees.annual_cents as f64 / v
    } else {
        0.0
    };
    let real = (1.0 + nominal) / (1.0 + p.inflation) - 1.0;
    // Mesure exploitable : au moins 6 mois connus, dont 3 avec un mouvement
    // (sinon les relevés sont trop rares pour refléter l'épargne réelle).
    let active = measured
        .months
        .iter()
        .filter(|m| !m.unknown && m.savings_cents != 0)
        .count();
    let usable = measured
        .monthly_avg_cents
        .filter(|_| measured.months_known >= 6 && active >= 3);
    let (monthly, source) = match (p.savings_source, usable) {
        // Automatique : le taux d'épargne de référence (opérations, patrimoine ou budget).
        (SavingsSource::Auto, _) if savings.source != Source::Aucune => (
            savings.monthly_cents as f64,
            if savings.source == Source::Budget {
                SavingsSource::Declared
            } else {
                SavingsSource::Measured
            },
        ),
        (SavingsSource::Declared, _) | (SavingsSource::Auto, None) => (
            budget.savings_capacity_monthly_cents as f64,
            SavingsSource::Declared,
        ),
        (_, Some(m)) => (m as f64, SavingsSource::Measured),
        (SavingsSource::Measured, None) => (0.0, SavingsSource::Measured),
    };
    let monthly = monthly.max(0.0);
    // Retraites : elles prennent le relais des dépenses à leur date de départ. Si
    // l'activité s'arrête plus tôt, elles sont plus faibles (moins de trimestres et de points).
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
                // Objectif recalculé chaque trimestre (il bouge lentement).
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
    // « Coast FIRE » : sans plus rien verser, atteindre l'objectif au départ à la retraite prévu.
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
    // Objectif affiché : celui de la date où la trajectoire l'atteint. Celui
    // d'aujourd'hui (arrêter tout de suite, pension réduite, des années à financer
    // avant le départ) dépasse souvent « dépenses ÷ taux de retrait » et laissait
    // croire que la retraite augmentait l'objectif.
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
        savings_source: source,
        months_to_fire: months,
        fire_date,
        fire_age: months.and_then(|m| inp.age.map(|a| a + m / 12)),
        coast_target_cents: coast,
        months_saved_per_100: months.zip(with_100).map(|(a, b)| a as i64 - b as i64),
    }
}

// ------------------------------------------------------------------ score et repères

fn lin(x: f64, zero: f64, full: f64) -> f64 {
    ((x - zero) / (full - zero)).clamp(0.0, 1.0)
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0).replace('.', ",")
}

fn months_str(x: f64) -> String {
    format!("{x:.1} mois").replace('.', ",")
}

/// Montant arrondi à l'euro, avec espaces fines : « 12 345 € ».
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
    // Les données manquantes (revenus, frais, dates, total versé, catégories)
    // sont listées par `crate::gaps`, pas ici : une info à un seul endroit.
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
    // La source se pose sur la dernière alerte ajoutée.
    macro_rules! src {
        ($s:expr) => {
            if let Some(last) = out.last_mut() {
                last.source = Some($s);
            }
        };
    }
    // L'action se pose sur la dernière alerte ajoutée.
    macro_rules! act {
        ($a:expr) => {
            if let Some(last) = out.last_mut() {
                last.action = $a;
            }
        };
    }

    if let (Some(rate), Some(max)) = (budget.savings_rate, budget.max_savings_rate) {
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
    // Un seul écart budget / réel : celui du taux d'épargne de référence.
    let measured_by = match savings.source {
        Source::Operations => Some("tes opérations"),
        Source::Patrimoine => Some("ton patrimoine"),
        _ => None,
    };
    if let (Some(declared), Some(real), Some(by)) = (budget.savings_rate, savings.rate, measured_by)
        && declared - real > 0.10
    {
        let detail = if savings.source == Source::Operations
            && budget.has_expenses
            && spending.avg_expense_cents > budget.expenses_monthly_cents * 115 / 100
        {
            format!(
                "Budget : {} d'épargne ; mesuré sur {by} : {}. Tu dépenses {} par mois en moyenne contre {} prévus : complète ton budget.",
                pct(declared),
                pct(real),
                euros(spending.avg_expense_cents),
                euros(budget.expenses_monthly_cents)
            )
        } else {
            format!(
                "Budget : {} d'épargne ; mesuré sur {by} : {}. Des dépenses manquent sans doute dans ton budget.",
                pct(declared),
                pct(real)
            )
        };
        push!(
            Level::Warning,
            "Ton épargne réelle est sous ton budget".into(),
            detail
        );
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
                    "{} au-delà de ta cible de précaution pourraient être investis.",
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
                    "Endettement {} : tu pourrais encore emprunter environ {} sur 25 ans (taux {}).",
                    pct(r),
                    euros(cap),
                    format!("{:.1} %", debt.assumed_rate * 100.0).replace('.', ",")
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
                format!(
                    "{} de l'objectif ({}). Épargner 100 € de plus par mois te ferait gagner {} mois.",
                    pct(p),
                    euros(fire.target_cents),
                    saved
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
                "{:.2} %/an, soit {} par an et environ {} de manque à gagner sur 20 ans.",
                f.fee * 100.0,
                euros(f.annual_cents),
                euros(f.cost_20y_cents)
            )
            .replace('.', ",")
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
                "Les nouveaux versements devront aller ailleurs (assurance vie, PEA…).".into()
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
                    if m.kind == AccountKind::AssuranceVie {
                        "Après 8 ans : abattement annuel de 4 600 € (9 200 € pour un couple) sur les gains retirés.".into()
                    } else {
                        "Après 5 ans : retraits possibles sans clôturer le PEA, gains soumis aux seuls prélèvements sociaux.".into()
                    },
                );
                src!(if m.kind == AccountKind::AssuranceVie {
                    "assurance_vie"
                } else {
                    "pea_impot"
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
                "{} de ton patrimoine net, sur un actif très volatil.",
                pct(cs)
            )
        );
    }
    for i in div.institutions.iter().filter(|i| i.over_guarantee) {
        push!(
            Level::Warning,
            format!("Plus de 100 000 € de dépôts chez {}", i.institution),
            "La garantie des dépôts couvre 100 000 € par personne et par banque.".into()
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

// ------------------------------------------------------------------ prévision

fn balance_forecast(inp: &Inputs, tracks: &[Track]) -> forecast::Forecast {
    let balances: HashMap<i64, (NaiveDate, Cents)> = tracks
        .iter()
        .filter(|t| t.account.kind == AccountKind::CompteCourant)
        .filter_map(|t| Some((t.account.id, *t.points.last()?)))
        .collect();
    let cats = categorize::Categorizer::new(&inp.profile.category_rules).categorize(inp.operations);
    forecast::forecast(
        inp.accounts,
        &balances,
        inp.operations,
        &cats,
        inp.weights,
        inp.standing,
        inp.today,
    )
}

/// Vrai disponible : le solde des comptes courants du solde prévu, moins ce qui y
/// est promis. Les enveloppes sans compte précis comptent sur les comptes courants.
fn available(inp: &Inputs, tracks: &[Track], fc: &forecast::Forecast) -> Available {
    let current = |id: i64| {
        tracks
            .iter()
            .find(|t| t.account.id == id && t.account.kind == AccountKind::CompteCourant)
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

// ------------------------------------------------------------------ assemblage

pub fn indicators(inp: &Inputs) -> Indicators {
    let tracks = tracks(inp);
    let budget = budget(inp, &tracks);
    let spending = categorize::spending(
        inp.operations,
        inp.weights,
        &inp.profile.category_rules,
        inp.today,
        12,
    );
    let measured = measured(&tracks, inp.today, budget.income_monthly_cents as f64);
    let wealth = wealth(&tracks, inp.today);

    let expenses = expense_basis(&budget, &spending);
    let savings = savings_rate(&budget, &measured, &spending);
    let monthly_expenses = expenses.monthly_cents;
    let target = c(monthly_expenses as f64 * inp.profile.emergency_target_months);
    // L'argent mis de côté pour un projet (voyage, apport…) n'est pas une réserve de précaution.
    // Ni l'enveloppe d'une dépense qui revient (taxe foncière…).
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
        .filter(|t| t.account.kind == AccountKind::CompteCourant)
        .map(|t| t.gross(inp.today).max(0.0))
        .sum::<f64>()
        - tracks
            .iter()
            .filter(|t| t.account.kind == AccountKind::CompteCourant)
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
    let debt = debt(&tracks, &budget, inp.today, inp.withholding_monthly_cents);
    let mut returns = returns(&tracks, inp.today, inp.profile.inflation, inp.msci_world);
    returns.livret_rates = tracks
        .iter()
        .filter(|t| t.account.kind.is_cash() && t.account.kind != AccountKind::CompteCourant)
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
    let diversification = diversification(&tracks, &wealth, inp.today);
    let runway = Runway {
        liquid_months: emergency.months,
        financial_months: ratio(
            wealth.financial_cents.max(0) as f64,
            expenses.essential_monthly_cents as f64,
        ),
    };
    // La médiane Insee porte sur des ménages : pas de comparaison pour une personne seule
    // d'un foyer qui en compte plusieurs.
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
    let ifi = ifi(&tracks, inp.today);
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
    if ifi.taxable_cents >= IFI_THRESHOLD_CENTS {
        insights.push(Insight {
            level: Level::Warning,
            title: format!("Impôt sur la fortune immobilière : environ {} par an", euros(ifi.duty_cents)),
            detail: format!(
                "Ton patrimoine immobilier net taxable est estimé à {} (résidence principale abattue de 30 %, crédits déduits), au-dessus du seuil de 1,3 M€. La déclaration se fait avec celle des revenus, d'après les valeurs au 1er janvier.",
                euros(ifi.taxable_cents)
            ),
            action: InsightAction::view("Voir mes biens", "patrimoine", Some("immobilier")),
            source: Some("ifi"),
        });
    } else if ifi.taxable_cents >= 1_100_000_00 {
        insights.push(Insight {
            level: Level::Info,
            title: "Proche du seuil de l'IFI".into(),
            detail: format!(
                "Ton patrimoine immobilier net taxable est estimé à {} : l'impôt sur la fortune immobilière s'applique à partir de 1,3 M€ au 1er janvier (résidence principale abattue de 30 %, crédits déduits).",
                euros(ifi.taxable_cents)
            ),
            action: None,
            source: Some("ifi"),
        });
    }
    let forecast = balance_forecast(inp, &tracks);
    let available = available(inp, &tracks, &forecast);
    // Le découvert prévu n'est pas un conseil mais une échéance : il vit dans
    // « À faire › Bientôt » (gaps.rs, point `overdraft:`), et nulle part ailleurs.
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
