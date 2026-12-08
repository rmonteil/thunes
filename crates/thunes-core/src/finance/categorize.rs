//! Catégorisation automatique des opérations bancaires à partir de leur libellé.
//!
//! - Les règles de l'utilisateur passent avant les règles intégrées.
//! - À égalité, le motif le plus long gagne (« UBER EATS » avant « UBER »).
//! - Un débit et un crédit de même montant entre deux de NOS comptes, à
//!   3 jours d'écart au plus, sont un virement interne : ni revenu ni dépense.
//! - Le signe compte : un remboursement CPAM (crédit « Santé ») réduit les
//!   dépenses de santé au lieu d'être un revenu.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::profile::{ExpenseKind, IncomeKind};
use crate::model::Cents;

/// Catégorie d'une opération.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", content = "kind", rename_all = "snake_case")]
pub enum OpCategory {
    Revenu(IncomeKind),
    Depense(ExpenseKind),
    /// Versement vers un placement (livret, PEA, assurance vie, crypto…).
    Epargne,
    /// Mouvement entre deux comptes suivis : neutre.
    Interne,
    /// Inconnu : un débit inconnu compte comme dépense « Autre ».
    Inconnu,
}

/// Façon de comparer le libellé au motif d'une règle (sans accents ni casse).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    #[default]
    Contient,
    CommencePar,
    FinitPar,
    Egal,
    /// Mots entiers : « CORA » ne trouve pas « DECORATION ».
    MotEntier,
}

/// Sens de l'opération visé par une règle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSens {
    Debit,
    Credit,
}

/// Règle utilisateur : si le libellé (ou le bénéficiaire) correspond au motif,
/// et que les conditions facultatives sont remplies, alors `category`.
///
/// Les anciennes règles (`pattern` + `category`) restent lisibles : « contient ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Motif cherché ; vide si la règle ne porte que sur le montant ou le compte.
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub kind: MatchKind,
    /// « Sauf si le libellé contient… »
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub except: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sens: Option<RuleSens>,
    /// Bornes sur la valeur absolue du montant, en centimes (incluses).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cents: Option<Cents>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cents: Option<Cents>,
    /// Seulement les opérations de ce compte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<i64>,
    /// Catégorie, ou catégorie du reste quand la règle ventile l'opération.
    pub category: OpCategory,
    /// Catégorie personnalisée rangée sous `category` (voir `finance::custom`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    /// Parts découpées avant le reste (pourcentage ou montant fixe) : la règle
    /// ventile alors chaque opération trouvée sur plusieurs catégories.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shares: Vec<super::split::RuleShare>,
}

impl Rule {
    /// Règle simple « libellé contenant … » (création en un clic depuis une opération).
    pub fn contains(pattern: &str, category: OpCategory) -> Self {
        Self {
            pattern: pattern.trim().to_owned(),
            kind: MatchKind::Contient,
            except: None,
            sens: None,
            min_cents: None,
            max_cents: None,
            account_id: None,
            category,
            custom: None,
            shares: vec![],
        }
    }

    fn has_conditions(&self) -> bool {
        self.sens.is_some()
            || self.min_cents.is_some()
            || self.max_cents.is_some()
            || self.account_id.is_some()
    }

    /// Une règle doit viser quelque chose : un motif, un montant ou un compte.
    pub fn validate(&self) -> crate::Result<()> {
        let bad = |m: &str| Err(crate::Error::Invalid(m.into()));
        let p = normalize(&self.pattern);
        if p.is_empty()
            && self.min_cents.is_none()
            && self.max_cents.is_none()
            && self.account_id.is_none()
        {
            return bad(
                "indique un texte à chercher dans le libellé, ou au moins un montant ou un compte",
            );
        }
        if !p.is_empty() && p.chars().count() < 2 && self.kind != MatchKind::Egal {
            return bad("le texte cherché doit faire au moins 2 caractères");
        }
        if self.min_cents.is_some_and(|v| v < 0) || self.max_cents.is_some_and(|v| v < 0) {
            return bad(
                "les montants d'une règle sont positifs : le sens (entrée ou sortie) se choisit à part",
            );
        }
        if let (Some(a), Some(b)) = (self.min_cents, self.max_cents)
            && a > b
        {
            return bad("le montant minimum dépasse le montant maximum");
        }
        super::split::validate_shares(&self.shares)
    }

    /// Même cible (motif, comparaison, conditions) : une seule règle à la fois.
    pub fn same_target(&self, other: &Rule) -> bool {
        normalize(&self.pattern) == normalize(&other.pattern)
            && self.kind == other.kind
            && self.except.as_deref().map(normalize) == other.except.as_deref().map(normalize)
            && self.sens == other.sens
            && self.min_cents == other.min_cents
            && self.max_cents == other.max_cents
            && self.account_id == other.account_id
    }

    /// Précision de la règle : la plus précise l'emporte quand plusieurs s'appliquent.
    /// D'abord le nombre de conditions, puis le type de comparaison, puis la longueur du motif.
    fn specificity(&self) -> (u8, u8, usize) {
        let conds = [
            self.sens.is_some(),
            self.min_cents.is_some() || self.max_cents.is_some(),
            self.account_id.is_some(),
            self.except.is_some(),
        ]
        .iter()
        .filter(|b| **b)
        .count() as u8;
        let p = normalize(&self.pattern);
        let kind = if p.is_empty() {
            0
        } else {
            match self.kind {
                MatchKind::Egal => 4,
                MatchKind::CommencePar | MatchKind::FinitPar => 3,
                MatchKind::MotEntier => 2,
                MatchKind::Contient => 1,
            }
        };
        (conds, kind, p.len())
    }
}

/// Règle prête à l'emploi (motifs déjà normalisés).
#[derive(Debug, Clone)]
struct Compiled {
    /// Place de la règle dans la liste de l'utilisateur.
    index: usize,
    pattern: String,
    kind: MatchKind,
    except: Option<String>,
    sens: Option<RuleSens>,
    min: Option<Cents>,
    max: Option<Cents>,
    account: Option<i64>,
    category: OpCategory,
    custom: Option<u32>,
    shares: Vec<super::split::RuleShare>,
}

impl Compiled {
    fn new(r: &Rule) -> Self {
        Self::at(r, 0)
    }

    fn at(r: &Rule, index: usize) -> Self {
        Self {
            index,
            pattern: normalize(&r.pattern),
            kind: r.kind,
            except: r.except.as_deref().map(normalize).filter(|e| !e.is_empty()),
            sens: r.sens,
            min: r.min_cents,
            max: r.max_cents,
            account: r.account_id,
            category: r.category,
            custom: r.custom,
            shares: r.shares.clone(),
        }
    }

    fn text_matches(&self, text: &str) -> bool {
        let p = self.pattern.as_str();
        match self.kind {
            MatchKind::Contient => text.contains(p),
            MatchKind::CommencePar => text.starts_with(p),
            MatchKind::FinitPar => text.ends_with(p),
            MatchKind::Egal => text == p,
            MatchKind::MotEntier => matches_words(text, p),
        }
    }

    fn matches(
        &self,
        label: &str,
        counterparty: Option<&str>,
        amount: Cents,
        account: i64,
    ) -> bool {
        let label = normalize(label);
        let cp = counterparty.map(normalize).filter(|c| !c.is_empty());
        self.matches_normalized(&label, cp.as_deref(), amount, account)
    }

    /// Comme `matches`, libellé et bénéficiaire déjà passés par `normalize` :
    /// une opération est normalisée une fois, pas une fois par règle.
    fn matches_normalized(
        &self,
        label: &str,
        cp: Option<&str>,
        amount: Cents,
        account: i64,
    ) -> bool {
        if self.account.is_some_and(|a| a != account) {
            return false;
        }
        match self.sens {
            Some(RuleSens::Debit) if amount >= 0 => return false,
            Some(RuleSens::Credit) if amount <= 0 => return false,
            _ => {}
        }
        let abs = amount.abs();
        if self.min.is_some_and(|m| abs < m) || self.max.is_some_and(|m| abs > m) {
            return false;
        }
        if let Some(e) = &self.except
            && (label.contains(e.as_str()) || cp.is_some_and(|c| c.contains(e.as_str())))
        {
            return false;
        }
        if self.pattern.is_empty() {
            return true;
        }
        // Le libellé seul, le bénéficiaire seul, ou les deux bout à bout.
        self.text_matches(label)
            || cp
                .is_some_and(|c| self.text_matches(c) || self.text_matches(&format!("{label} {c}")))
    }
}

/// Règle préparée une fois pour être essayée sur beaucoup d'opérations
/// (`rule_matches` la prépare à chaque appel).
pub struct RuleMatcher(Compiled);

impl RuleMatcher {
    pub fn new(rule: &Rule) -> Self {
        Self(Compiled::new(rule))
    }

    pub fn matches(
        &self,
        label: &str,
        counterparty: Option<&str>,
        amount_cents: Cents,
        account_id: i64,
    ) -> bool {
        self.0
            .matches(label, counterparty, amount_cents, account_id)
    }
}

/// Une règle s'applique-t-elle à cette opération (catégorie manuelle ignorée) ?
pub fn rule_matches(rule: &Rule, op: &Operation) -> bool {
    Compiled::new(rule).matches(
        &op.label,
        op.counterparty.as_deref(),
        op.amount_cents,
        op.account_id,
    )
}

/// Opération telle que stockée, avec son compte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    /// Bénéficiaire ou émetteur, quand la banque le donne à part.
    #[serde(default)]
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
    /// Catégorie choisie à la main : prioritaire sur toutes les règles.
    #[serde(default)]
    pub category: Option<OpCategory>,
    /// Ventilation saisie à la main (vide sinon). Lue par `split::expand_splits`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<super::split::SplitPart>,
    /// Part d'une opération ventilée (posé par `split::expand_splits`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<super::split::SplitInfo>,
}

impl Operation {
    /// Libellé suivi du bénéficiaire : ce que lisent les règles intégrées.
    pub fn full_label(&self) -> String {
        match self
            .counterparty
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some(c) => format!("{} {c}", self.label.trim()),
            None => self.label.trim().to_owned(),
        }
    }
}

/// Majuscules sans accents, espaces simples.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_uppercase) {
        let c = match c {
            'À' | 'Â' | 'Ä' | 'Á' => 'A',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'Î' | 'Ï' | 'Í' => 'I',
            'Ô' | 'Ö' | 'Ó' => 'O',
            'Ù' | 'Û' | 'Ü' | 'Ú' => 'U',
            'Ç' => 'C',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

use ExpenseKind as E;
use IncomeKind as I;
use OpCategory::{Depense as D, Epargne, Interne, Revenu as R};

/// Mutuelles santé : ce qu'elles versent rembourse des soins.
const HEALTH_INSURERS: &[&str] = &[
    "MUTUELLE",
    "HARMONIE",
    "MGEN",
    "ALAN ",
    "COMPLEMENTAIRE SANTE",
];

/// Règles intégrées (libellés des banques françaises, en majuscules sans accents).
const BUILTIN: &[(&str, OpCategory)] = &[
    // Revenus
    ("SALAIRE", R(I::Salaire)),
    ("PAIE ", R(I::Salaire)),
    ("REMUNERATION", R(I::Salaire)),
    ("PRIME", R(I::Prime)),
    ("INTERESSEMENT", R(I::Interessement)),
    ("PARTICIPATION", R(I::Interessement)),
    ("CAF ", R(I::Allocations)),
    ("ALLOCATIONS FAMILIALES", R(I::Allocations)),
    ("FRANCE TRAVAIL", R(I::Allocations)),
    ("POLE EMPLOI", R(I::Allocations)),
    ("CARSAT", R(I::Pension)),
    ("AGIRC", R(I::Pension)),
    ("PENSION", R(I::Pension)),
    ("RETRAITE", R(I::Pension)),
    ("PENSION ALIMENTAIRE", D(E::Enfants)),
    ("DIVIDENDE", R(I::Dividendes)),
    // Logement
    ("LOYER", D(E::Logement)),
    ("FONCIA", D(E::Logement)),
    ("NEXITY", D(E::Logement)),
    ("CITYA", D(E::Logement)),
    ("SYNDIC", D(E::Logement)),
    ("COPROPRIETE", D(E::Logement)),
    // Crédits
    ("ECHEANCE PRET", D(E::CreditImmo)),
    ("ECH PRET", D(E::CreditImmo)),
    ("ECHEANCE CREDIT", D(E::CreditImmo)),
    ("PRET IMMO", D(E::CreditImmo)),
    ("REMBOURSEMENT PRET", D(E::CreditImmo)),
    ("CETELEM", D(E::CreditConso)),
    ("COFIDIS", D(E::CreditConso)),
    ("SOFINCO", D(E::CreditConso)),
    ("FLOA", D(E::CreditConso)),
    ("ONEY", D(E::CreditConso)),
    ("FRANFINANCE", D(E::CreditConso)),
    // Cotisations d'indépendant (avant « IMPOT » : un libellé URSSAF n'est pas un impôt)
    ("URSSAF", D(E::Urssaf)),
    // Impôts
    ("DGFIP", D(E::Impots)),
    ("IMPOT", D(E::Impots)),
    ("TRESOR PUBLIC", D(E::Impots)),
    ("TAXE FONCIERE", D(E::Impots)),
    ("PRELEVEMENT A LA SOURCE", D(E::Impots)),
    // Assurances et mutuelles
    ("ASSURANCE", D(E::Assurances)),
    ("MAIF", D(E::Assurances)),
    ("MACIF", D(E::Assurances)),
    ("MATMUT", D(E::Assurances)),
    ("MAAF", D(E::Assurances)),
    ("GMF", D(E::Assurances)),
    ("AXA", D(E::Assurances)),
    ("ALLIANZ", D(E::Assurances)),
    ("MUTUELLE", D(E::Assurances)),
    ("HARMONIE", D(E::Assurances)),
    ("MGEN", D(E::Assurances)),
    ("ALAN ", D(E::Assurances)),
    // Énergie, eau
    ("EDF", D(E::Energie)),
    ("ENGIE", D(E::Energie)),
    ("TOTALENERGIES", D(E::Energie)),
    ("TOTAL ENERGIES", D(E::Energie)),
    ("GRDF", D(E::Energie)),
    ("EKWATEUR", D(E::Energie)),
    ("OHM ENERGIE", D(E::Energie)),
    ("VEOLIA", D(E::Energie)),
    ("SUEZ", D(E::Energie)),
    ("SAUR", D(E::Energie)),
    // Télécoms
    ("ORANGE", D(E::Telecom)),
    ("SOSH", D(E::Telecom)),
    ("SFR", D(E::Telecom)),
    ("BOUYGUES TEL", D(E::Telecom)),
    ("FREE MOBILE", D(E::Telecom)),
    ("FREE TELECOM", D(E::Telecom)),
    ("FREEBOX", D(E::Telecom)),
    // Transport
    ("SNCF", D(E::Transport)),
    ("RATP", D(E::Transport)),
    ("NAVIGO", D(E::Transport)),
    ("UBER", D(E::Transport)),
    ("BOLT", D(E::Transport)),
    ("BLABLACAR", D(E::Transport)),
    ("ESSO", D(E::Transport)),
    ("SHELL", D(E::Transport)),
    ("AVIA ", D(E::Transport)),
    ("STATION", D(E::Transport)),
    ("CARBURANT", D(E::Transport)),
    ("PEAGE", D(E::Transport)),
    ("APRR", D(E::Transport)),
    ("SANEF", D(E::Transport)),
    ("VINCI AUTOROUTES", D(E::Transport)),
    ("AUTOROUTE", D(E::Transport)),
    ("ASF", D(E::Transport)),
    ("COFIROUTE", D(E::Transport)),
    ("ESCOTA", D(E::Transport)),
    ("ATMB", D(E::Transport)),
    ("SFTRF", D(E::Transport)),
    ("BIP GO", D(E::Transport)),
    ("ULYS", D(E::Transport)),
    ("ALIENOR", D(E::Transport)),
    ("PARKING", D(E::Transport)),
    ("INDIGO", D(E::Transport)),
    // Alimentation
    ("CARREFOUR", D(E::Alimentation)),
    ("LECLERC", D(E::Alimentation)),
    ("AUCHAN", D(E::Alimentation)),
    ("INTERMARCHE", D(E::Alimentation)),
    ("LIDL", D(E::Alimentation)),
    ("ALDI", D(E::Alimentation)),
    ("MONOPRIX", D(E::Alimentation)),
    ("FRANPRIX", D(E::Alimentation)),
    ("CASINO", D(E::Alimentation)),
    ("SUPER U", D(E::Alimentation)),
    ("HYPER U", D(E::Alimentation)),
    ("SYSTEME U", D(E::Alimentation)),
    ("PICARD", D(E::Alimentation)),
    ("GRAND FRAIS", D(E::Alimentation)),
    ("BIOCOOP", D(E::Alimentation)),
    ("NATURALIA", D(E::Alimentation)),
    ("NETTO", D(E::Alimentation)),
    ("CORA", D(E::Alimentation)),
    ("BOULANGERIE", D(E::Alimentation)),
    ("PATISSERIE", D(E::Alimentation)),
    ("MARCHE ", D(E::Alimentation)),
    // Restaurants
    ("RESTAURANT", D(E::Restaurants)),
    ("MCDONALD", D(E::Restaurants)),
    ("MC DONALD", D(E::Restaurants)),
    ("BURGER KING", D(E::Restaurants)),
    ("KFC", D(E::Restaurants)),
    ("DELIVEROO", D(E::Restaurants)),
    ("UBER EATS", D(E::Restaurants)),
    ("UBER *EATS", D(E::Restaurants)),
    ("JUST EAT", D(E::Restaurants)),
    ("STARBUCKS", D(E::Restaurants)),
    ("BRASSERIE", D(E::Restaurants)),
    ("BISTROT", D(E::Restaurants)),
    ("BISTRO ", D(E::Restaurants)),
    ("TRAITEUR", D(E::Restaurants)),
    ("PIZZ*", D(E::Restaurants)),
    ("SUSHI", D(E::Restaurants)),
    // Abonnements
    ("NETFLIX", D(E::Abonnements)),
    ("SPOTIFY", D(E::Abonnements)),
    ("DEEZER", D(E::Abonnements)),
    ("DISNEY PLUS", D(E::Abonnements)),
    ("DISNEYPLUS", D(E::Abonnements)),
    ("CANAL+", D(E::Abonnements)),
    ("AMAZON PRIME", D(E::Abonnements)),
    ("PRIME VIDEO", D(E::Abonnements)),
    ("APPLE.COM", D(E::Abonnements)),
    ("ICLOUD*", D(E::Abonnements)),
    ("GOOGLE STORAGE", D(E::Abonnements)),
    ("YOUTUBE*", D(E::Abonnements)),
    ("DROPBOX", D(E::Abonnements)),
    ("BASIC FIT", D(E::Abonnements)),
    ("BASIC-FIT", D(E::Abonnements)),
    ("FITNESS PARK", D(E::Abonnements)),
    ("ADOBE", D(E::Abonnements)),
    ("MICROSOFT*", D(E::Abonnements)),
    ("OPENAI", D(E::Abonnements)),
    ("ANTHROPIC", D(E::Abonnements)),
    // Shopping
    ("AMAZON", D(E::Shopping)),
    ("AMZN", D(E::Shopping)),
    ("FNAC", D(E::Shopping)),
    ("DARTY", D(E::Shopping)),
    ("BOULANGER", D(E::Shopping)),
    ("DECATHLON", D(E::Shopping)),
    ("IKEA", D(E::Shopping)),
    ("LEROY MERLIN", D(E::Shopping)),
    ("CASTORAMA", D(E::Shopping)),
    ("ZARA", D(E::Shopping)),
    ("KIABI", D(E::Shopping)),
    ("CDISCOUNT", D(E::Shopping)),
    ("VINTED", D(E::Shopping)),
    ("ALIEXPRESS", D(E::Shopping)),
    ("PRIMARK", D(E::Shopping)),
    // Santé
    ("PHARMA*", D(E::Sante)),
    ("DOCTOLIB", D(E::Sante)),
    ("MEDECIN", D(E::Sante)),
    ("DENTISTE", D(E::Sante)),
    ("OPTIC*", D(E::Sante)),
    ("LABORATOIRE", D(E::Sante)),
    ("CPAM", D(E::Sante)),
    ("AMELI", D(E::Sante)),
    ("HOPITAL", D(E::Sante)),
    ("KINE*", D(E::Sante)),
    // Enfants
    ("CRECHE", D(E::Enfants)),
    ("PAJEMPLOI", D(E::Enfants)),
    ("NOUNOU", D(E::Enfants)),
    ("CANTINE", D(E::Enfants)),
    ("PERISCOLAIRE", D(E::Enfants)),
    ("CENTRE DE LOISIRS", D(E::Enfants)),
    // Loisirs
    ("CINEMA", D(E::Loisirs)),
    ("PATHE", D(E::Loisirs)),
    ("UGC", D(E::Loisirs)),
    ("TICKETMASTER", D(E::Loisirs)),
    ("STEAM*", D(E::Loisirs)),
    ("PLAYSTATION", D(E::Loisirs)),
    ("NINTENDO", D(E::Loisirs)),
    ("CULTURA", D(E::Loisirs)),
    // Vacances
    ("AIRBNB", D(E::Vacances)),
    ("BOOKING", D(E::Vacances)),
    ("HOTEL", D(E::Vacances)),
    ("AIR FRANCE", D(E::Vacances)),
    ("EASYJET", D(E::Vacances)),
    ("RYANAIR", D(E::Vacances)),
    ("TRANSAVIA", D(E::Vacances)),
    ("VOLOTEA", D(E::Vacances)),
    ("CLUB MED", D(E::Vacances)),
    // Dons
    ("CROIX ROUGE", D(E::Dons)),
    ("RESTOS DU COEUR", D(E::Dons)),
    ("UNICEF", D(E::Dons)),
    ("MEDECINS SANS FRONTIERES", D(E::Dons)),
    // Espèces : on ne sait pas ce qui est acheté
    ("RETRAIT DAB", D(E::Autre)),
    ("RETRAIT", D(E::Autre)),
    // Épargne et placements
    ("ASSURANCE VIE", Epargne),
    ("LIVRET", Epargne),
    ("LDDS", Epargne),
    ("YOMONI", Epargne),
    ("COINBASE", Epargne),
    ("BINANCE", Epargne),
    ("TRADE REPUBLIC", Epargne),
    ("EPARGNE", Epargne),
    ("CAISSE D EPARGNE", OpCategory::Inconnu),
    ("CAISSE D'EPARGNE", OpCategory::Inconnu),
    // Virements entre ses propres comptes
    ("VIR INTERNE", Interne),
    ("VIREMENT INTERNE", Interne),
    ("VIR CPTE A CPTE", Interne),
    ("VIREMENT ENTRE COMPTES", Interne),
    ("VIREMENT DE COMPTE A COMPTE", Interne),
];

/// Cherche un motif intégré dans un libellé normalisé, sur des mots entiers :
/// « CORA » ne doit pas trouver « DECORATION », ni « PRIME » « IMPRIMERIE ».
/// Un « S » final est toléré (pluriels) ; un motif terminé par `*` est un préfixe
/// (« PIZZ* » trouve « PIZZERIA »).
pub fn matches_words(label: &str, pattern: &str) -> bool {
    let (pat, prefix) = match pattern.strip_suffix('*') {
        Some(p) => (p.trim_end(), true),
        None => (pattern.trim_end(), false),
    };
    if pat.is_empty() {
        return false;
    }
    let bytes = label.as_bytes();
    let word = |i: usize| {
        bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b >= 0x80)
    };
    let mut from = 0;
    while let Some(pos) = label[from..].find(pat) {
        let start = from + pos;
        let end = start + pat.len();
        let starts_word = start == 0 || !word(start - 1);
        let ends_word = prefix || !word(end) || (bytes.get(end) == Some(&b'S') && !word(end + 1));
        if starts_word && ends_word {
            return true;
        }
        from = start + label[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Moteur de catégorisation : règles utilisateur puis intégrées.
pub struct Categorizer {
    user: Vec<Compiled>,
}

/// Règles intégrées compilées une fois pour toutes : un automate (Aho-Corasick)
/// trouve en une seule passe tous les motifs présents dans un libellé, au lieu
/// de chercher les ~250 motifs un par un (60 % du temps de calcul de l'app
/// sur un historique de plusieurs années, voir l'audit de performances).
struct BuiltinIndex {
    /// Motifs triés du plus long au plus court : (motif sans `*`, préfixe ?, catégorie).
    rules: Vec<(&'static str, bool, OpCategory)>,
    automaton: aho_corasick::AhoCorasick,
}

fn builtin_index() -> &'static BuiltinIndex {
    static INDEX: std::sync::OnceLock<BuiltinIndex> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut sorted = BUILTIN.to_vec();
        sorted.sort_by_key(|(p, _)| std::cmp::Reverse(p.trim_end_matches('*').trim_end().len()));
        let rules: Vec<(&'static str, bool, OpCategory)> = sorted
            .into_iter()
            .map(|(p, c)| match p.strip_suffix('*') {
                Some(x) => (x.trim_end(), true, c),
                None => (p.trim_end(), false, c),
            })
            .filter(|(p, _, _)| !p.is_empty())
            .collect();
        let automaton = aho_corasick::AhoCorasick::new(rules.iter().map(|(p, _, _)| *p))
            .expect("motifs intégrés valides");
        BuiltinIndex { rules, automaton }
    })
}

/// Première règle intégrée (dans l'ordre de `builtin_index`) trouvée sur des mots
/// entiers dans `l` (libellé normalisé suivi d'une espace) : même résultat que
/// d'essayer `matches_words` sur chaque motif dans l'ordre.
fn first_builtin(l: &str) -> Option<OpCategory> {
    let index = builtin_index();
    let bytes = l.as_bytes();
    let word = |i: usize| {
        bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b >= 0x80)
    };
    let mut best: Option<usize> = None;
    for m in index.automaton.find_overlapping_iter(l) {
        let i = m.pattern().as_usize();
        if best.is_some_and(|b| b <= i) {
            continue;
        }
        let (_, prefix, _) = index.rules[i];
        let (start, end) = (m.start(), m.end());
        let starts_word = start == 0 || !word(start - 1);
        let ends_word = prefix || !word(end) || (bytes.get(end) == Some(&b'S') && !word(end + 1));
        if starts_word && ends_word {
            best = Some(i);
        }
    }
    best.map(|i| index.rules[i].2)
}

impl Categorizer {
    pub fn new(user_rules: &[Rule]) -> Self {
        let mut rules: Vec<(usize, &Rule)> = user_rules
            .iter()
            .enumerate()
            .filter(|(_, r)| !normalize(&r.pattern).is_empty() || r.has_conditions())
            .collect();
        // La plus précise d'abord ; à précision égale, la plus récente.
        rules.reverse();
        rules.sort_by_key(|(_, r)| std::cmp::Reverse(r.specificity()));
        let user = rules.into_iter().map(|(i, r)| Compiled::at(r, i)).collect();
        Self { user }
    }

    /// Catégorie d'après le libellé seul (sans détection des virements internes).
    pub fn by_label(&self, label: &str) -> OpCategory {
        self.by_builtin(label)
    }

    fn by_builtin(&self, label: &str) -> OpCategory {
        // Les règles intégrées ne changent jamais : un libellé déjà vu garde sa
        // catégorie (les mêmes opérations sont classées par chaque écran).
        thread_local! {
            static SEEN: std::cell::RefCell<HashMap<String, OpCategory>> =
                std::cell::RefCell::new(HashMap::new());
        }
        if let Some(c) = SEEN.with(|m| m.borrow().get(label).copied()) {
            return c;
        }
        let c = first_builtin(&format!("{} ", normalize(label))).unwrap_or(OpCategory::Inconnu);
        SEEN.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 200_000 {
                m.clear();
            }
            m.insert(label.to_owned(), c);
        });
        c
    }

    /// Règle de l'utilisateur qui classe l'opération (libellé normalisé une seule fois).
    fn user_rule(&self, o: &Operation) -> Option<&Compiled> {
        if self.user.is_empty() {
            return None;
        }
        let label = normalize(&o.label);
        let cp = o
            .counterparty
            .as_deref()
            .map(normalize)
            .filter(|c| !c.is_empty());
        self.user
            .iter()
            .find(|r| r.matches_normalized(&label, cp.as_deref(), o.amount_cents, o.account_id))
    }

    /// Place (dans la liste de l'utilisateur) et catégorie de la règle qui
    /// classe l'opération, catégorie manuelle ignorée.
    pub fn rule_index(&self, o: &Operation) -> Option<(usize, OpCategory)> {
        self.user_rule(o).map(|r| (r.index, r.category))
    }

    /// Catégorie d'une opération : règles de l'utilisateur, puis règles intégrées.
    pub fn by_operation(&self, o: &Operation) -> OpCategory {
        if let Some(r) = self.user_rule(o) {
            return r.category;
        }
        let label = o.full_label();
        let c = self.by_builtin(&label);
        // Argent reçu d'une mutuelle santé : c'est un remboursement de soins
        // (il réduit la Santé), pas une cotisation d'assurance qui rentre.
        if o.amount_cents > 0 && c == OpCategory::Depense(ExpenseKind::Assurances) {
            let l = format!("{} ", normalize(&label));
            if HEALTH_INSURERS.iter().any(|p| matches_words(&l, p)) {
                return OpCategory::Depense(ExpenseKind::Sante);
            }
        }
        c
    }

    /// Catégories (et catégories personnalisées) que la règle de l'utilisateur
    /// qui classe l'opération donne à ses parts, dans l'ordre de la ventilation
    /// (une seule part si elle ne ventile pas). `None` sans règle.
    pub fn rule_refs(&self, o: &Operation) -> Option<Vec<(OpCategory, Option<u32>)>> {
        let r = self.user_rule(o)?;
        if r.shares.is_empty() || o.amount_cents == 0 {
            return Some(vec![(r.category, r.custom)]);
        }
        Some(
            super::split::share_amounts_custom(o.amount_cents, &r.shares, (r.category, r.custom))
                .into_iter()
                .map(|(_, c, cu)| (c, cu))
                .collect(),
        )
    }

    /// Parts de l'opération si la règle qui la classe la ventile.
    pub fn rule_split(&self, o: &Operation) -> Option<Vec<(Cents, OpCategory)>> {
        let r = self.user_rule(o)?;
        if r.shares.is_empty() || o.amount_cents == 0 {
            return None;
        }
        Some(super::split::share_amounts(
            o.amount_cents,
            &r.shares,
            r.category,
        ))
    }

    /// Catégorise des opérations de plusieurs comptes ; détecte les virements internes.
    pub fn categorize(&self, ops: &[Operation]) -> Vec<OpCategory> {
        let mut cats: Vec<OpCategory> = ops
            .iter()
            .map(|o| o.category.unwrap_or_else(|| self.by_operation(o)))
            .collect();
        // Appariement débit/crédit : même montant absolu, comptes différents, ±3 jours.
        let mut credits: HashMap<Cents, Vec<usize>> = HashMap::new();
        for (i, o) in ops.iter().enumerate() {
            if o.amount_cents > 0 && o.category.is_none() {
                credits.entry(o.amount_cents).or_default().push(i);
            }
        }
        let mut used = HashSet::new();
        for (i, o) in ops.iter().enumerate() {
            if o.amount_cents >= 0 || o.category.is_some() {
                continue;
            }
            let Some(cands) = credits.get(&-o.amount_cents) else {
                continue;
            };
            if let Some(&j) = cands.iter().find(|&&j| {
                !used.contains(&j)
                    && ops[j].account_id != o.account_id
                    && (ops[j].date - o.date).num_days().abs() <= 3
            }) {
                used.insert(j);
                cats[i] = OpCategory::Interne;
                cats[j] = OpCategory::Interne;
            }
        }
        cats
    }
}

/// Montant agrégé par poste.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KindAmount<K> {
    pub kind: K,
    pub amount_cents: Cents,
}

/// Bilan d'un mois d'après les opérations bancaires.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthFlows {
    /// « 2026-11 »
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Versements vers des placements repérés par libellé.
    pub savings_cents: Cents,
    pub by_expense: Vec<KindAmount<ExpenseKind>>,
}

/// Libellé fréquent non reconnu, pour proposer une règle.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Unknown {
    pub label: String,
    pub count: u32,
    pub total_cents: Cents,
}

/// Abonnement probable : même libellé, montant stable, chaque mois.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Recurring {
    pub label: String,
    pub category: OpCategory,
    pub monthly_cents: Cents,
    pub months: u32,
    pub last_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Spending {
    /// Mois couverts, du plus ancien au plus récent (mois en cours exclu).
    pub months: Vec<MonthFlows>,
    /// Moyennes mensuelles sur les mois couverts.
    pub avg_income_cents: Cents,
    pub avg_expense_cents: Cents,
    pub avg_by_expense: Vec<KindAmount<ExpenseKind>>,
    pub avg_by_income: Vec<KindAmount<IncomeKind>>,
    /// Part des dépenses (en montant) non catégorisées.
    pub unknown_share: f64,
    pub top_unknown: Vec<Unknown>,
    pub recurring: Vec<Recurring>,
    pub operations: u32,
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// Coupe un libellé de ses numéros (dates, références) pour regrouper les répétitions.
pub(crate) fn label_stem(label: &str) -> String {
    normalize(label)
        .split(' ')
        .filter(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Analyse des flux des comptes courants sur les `months` derniers mois complets.
/// `weights` : quote-part de chaque compte dans le périmètre (absent = 0).
pub fn spending(
    ops: &[Operation],
    weights: &HashMap<i64, f64>,
    rules: &[Rule],
    today: NaiveDate,
    months: u32,
) -> Spending {
    let first_of_month = today.with_day(1).unwrap_or(today);
    let start = first_of_month
        .checked_sub_months(chrono::Months::new(months))
        .unwrap_or(first_of_month);
    let ops: Vec<&Operation> = ops
        .iter()
        .filter(|o| o.date >= start && o.date < first_of_month)
        .collect();
    let owned: Vec<Operation> = ops.iter().map(|o| (*o).clone()).collect();
    let cat = Categorizer::new(rules).categorize(&owned);

    let mut by_month: BTreeMap<String, (f64, f64, f64, BTreeMap<ExpenseKind, f64>)> =
        BTreeMap::new();
    let mut by_income: BTreeMap<IncomeKind, f64> = BTreeMap::new();
    let mut unknown: HashMap<String, Unknown> = HashMap::new();
    let mut unknown_total = 0.0;
    let mut count = 0;

    // Mois couverts : du premier mois avec des opérations jusqu'au mois dernier.
    let mut m = ops
        .iter()
        .map(|o| o.date)
        .min()
        .map(|d| d.with_day(1).unwrap_or(d));
    while let Some(d) = m.filter(|d| *d < first_of_month) {
        by_month.entry(month_key(d)).or_default();
        m = d.checked_add_months(chrono::Months::new(1));
    }

    for (o, c) in owned.iter().zip(&cat) {
        let w = weights.get(&o.account_id).copied().unwrap_or(0.0);
        if w <= 0.0 {
            continue;
        }
        count += 1;
        let amount = o.amount_cents as f64 * w;
        let entry = by_month.entry(month_key(o.date)).or_default();
        match *c {
            OpCategory::Interne => {}
            OpCategory::Epargne => entry.2 -= amount,
            OpCategory::Revenu(k) if amount > 0.0 => {
                entry.0 += amount;
                *by_income.entry(k).or_default() += amount;
            }
            // Un débit étiqueté « revenu » (ex. reprise de prime) le réduit.
            OpCategory::Revenu(k) => {
                entry.0 += amount;
                *by_income.entry(k).or_default() += amount;
            }
            OpCategory::Depense(k) => {
                entry.1 -= amount;
                *entry.3.entry(k).or_default() -= amount;
            }
            OpCategory::Inconnu => {
                if amount < 0.0 {
                    entry.1 -= amount;
                    *entry.3.entry(ExpenseKind::Autre).or_default() -= amount;
                    unknown_total -= amount;
                    let stem = label_stem(&o.full_label());
                    let u = unknown.entry(stem.clone()).or_insert(Unknown {
                        label: stem,
                        count: 0,
                        total_cents: 0,
                    });
                    u.count += 1;
                    u.total_cents -= amount.round() as Cents;
                } else {
                    // Crédit inconnu (remboursement, virement d'un tiers…) : revenu « Autre ».
                    entry.0 += amount;
                    *by_income.entry(IncomeKind::Autre).or_default() += amount;
                }
            }
        }
    }

    let n = by_month.len().max(1) as f64;
    let mut avg_expense_by: BTreeMap<ExpenseKind, f64> = BTreeMap::new();
    let months: Vec<MonthFlows> = by_month
        .into_iter()
        .map(|(month, (inc, exp, sav, by))| {
            for (k, v) in &by {
                *avg_expense_by.entry(*k).or_default() += v / n;
            }
            let mut by_expense: Vec<_> = by
                .into_iter()
                .map(|(kind, v)| KindAmount {
                    kind,
                    amount_cents: v.round() as Cents,
                })
                .filter(|k| k.amount_cents != 0)
                .collect();
            by_expense.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
            MonthFlows {
                month,
                income_cents: inc.round() as Cents,
                expense_cents: exp.round() as Cents,
                savings_cents: sav.round() as Cents,
                by_expense,
            }
        })
        .collect();
    let total_exp: f64 = months.iter().map(|m| m.expense_cents as f64).sum();
    let mut avg_by_expense: Vec<_> = avg_expense_by
        .into_iter()
        .map(|(kind, v)| KindAmount {
            kind,
            amount_cents: v.round() as Cents,
        })
        .filter(|k| k.amount_cents != 0)
        .collect();
    avg_by_expense.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
    let mut avg_by_income: Vec<_> = by_income
        .into_iter()
        .map(|(kind, v)| KindAmount {
            kind,
            amount_cents: (v / n).round() as Cents,
        })
        .filter(|k| k.amount_cents != 0)
        .collect();
    avg_by_income.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
    let mut top_unknown: Vec<_> = unknown.into_values().collect();
    top_unknown.sort_by_key(|u| std::cmp::Reverse(u.total_cents));
    top_unknown.truncate(15);

    // Abonnements : le détecteur unique des opérations mensuelles (celui de la
    // prévision de solde), sorties hors épargne et virements internes.
    let in_scope: Vec<usize> = (0..owned.len())
        .filter(|&i| weights.get(&owned[i].account_id).copied().unwrap_or(0.0) > 0.0)
        .collect();
    let scoped_ops: Vec<Operation> = in_scope.iter().map(|&i| owned[i].clone()).collect();
    let scoped_cats: Vec<OpCategory> = in_scope.iter().map(|&i| cat[i]).collect();
    let reference = first_of_month.pred_opt().unwrap_or(first_of_month);
    let mut rec: Vec<Recurring> =
        super::forecast::recurring_series(&scoped_ops, &scoped_cats, reference)
            .into_iter()
            .filter(|s| {
                s.amount_cents < 0
                    && !matches!(s.category, OpCategory::Interne | OpCategory::Epargne)
            })
            .map(|s| Recurring {
                label: s.label,
                category: s.category,
                monthly_cents: -s.amount_cents,
                months: s.months,
                last_date: s.last_date,
            })
            .collect();
    rec.sort_by_key(|r| std::cmp::Reverse(r.monthly_cents));

    Spending {
        avg_income_cents: (months.iter().map(|m| m.income_cents as f64).sum::<f64>() / n).round()
            as Cents,
        avg_expense_cents: (total_exp / n).round() as Cents,
        months,
        avg_by_expense,
        avg_by_income,
        unknown_share: if total_exp > 0.0 {
            unknown_total / total_exp
        } else {
            0.0
        },
        top_unknown,
        recurring: rec,
        operations: count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn op(account_id: i64, date: &str, label: &str, amount_cents: Cents) -> Operation {
        Operation {
            account_id,
            date: d(date),
            label: label.into(),
            counterparty: None,
            amount_cents,
            category: None,
            splits: vec![],
            split: None,
        }
    }

    #[test]
    fn longest_pattern_wins_and_accents_are_ignored() {
        let c = Categorizer::new(&[]);
        assert_eq!(
            c.by_label("CB UBER EATS 12/11"),
            OpCategory::Depense(ExpenseKind::Restaurants)
        );
        assert_eq!(
            c.by_label("CB UBER TRIP"),
            OpCategory::Depense(ExpenseKind::Transport)
        );
        assert_eq!(
            c.by_label("Prlv Échéance prêt 123"),
            OpCategory::Depense(ExpenseKind::CreditImmo)
        );
        assert_eq!(c.by_label("VIR ASSURANCE VIE YOMONI"), OpCategory::Epargne);
        assert_eq!(c.by_label("CB TRUC INCONNU"), OpCategory::Inconnu);
    }

    #[test]
    fn builtin_rules_match_whole_words() {
        let c = Categorizer::new(&[]);
        let d = |k| OpCategory::Depense(k);
        // Retraite, pas retrait d'espèces.
        assert_eq!(
            c.by_label("VIR CNAV RETRAITE NOV"),
            OpCategory::Revenu(IncomeKind::Pension)
        );
        assert_eq!(
            c.by_label("VIR AGIRC ARRCO RETRAITE"),
            OpCategory::Revenu(IncomeKind::Pension)
        );
        assert_eq!(c.by_label("RETRAIT DAB 12/11"), d(ExpenseKind::Autre));
        // La Caisse d'Épargne n'est pas un placement.
        assert_eq!(c.by_label("CB CAISSE D'EPARGNE FRAIS"), OpCategory::Inconnu);
        assert_eq!(c.by_label("PRLV CAISSE D EPARGNE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("VIR EPARGNE PROJET"), OpCategory::Epargne);
        // Sous-chaînes trompeuses.
        assert_eq!(c.by_label("CB MAISON DECORATION"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB IMPRIMERIE DU CENTRE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB CORA MASSY"), d(ExpenseKind::Alimentation));
        assert_eq!(
            c.by_label("VIR PRIME ANNUELLE"),
            OpCategory::Revenu(IncomeKind::Prime)
        );
        // Pluriels et préfixes.
        assert_eq!(c.by_label("PRLV IMPOTS.GOUV"), d(ExpenseKind::Impots));
        assert_eq!(
            c.by_label("CB PIZZERIA NAPOLI"),
            d(ExpenseKind::Restaurants)
        );
        assert_eq!(c.by_label("CB PHARMACIE DU PARC"), d(ExpenseKind::Sante));
        assert_eq!(
            c.by_label("VIR PENSION ALIMENTAIRE"),
            d(ExpenseKind::Enfants)
        );
    }

    #[test]
    fn user_rules_take_precedence() {
        let rules = [Rule::contains(
            "carrefour",
            OpCategory::Depense(ExpenseKind::Loisirs),
        )];
        let c = Categorizer::new(&rules);
        let o = op(1, "2026-10-05", "CB CARREFOUR CITY", -2_000);
        assert_eq!(
            c.by_operation(&o),
            OpCategory::Depense(ExpenseKind::Loisirs)
        );
    }

    fn rule(pattern: &str, kind: MatchKind, cat: OpCategory) -> Rule {
        Rule {
            kind,
            ..Rule::contains(pattern, cat)
        }
    }

    #[test]
    fn rule_kinds_compare_without_accents_or_case() {
        let loisirs = OpCategory::Depense(ExpenseKind::Loisirs);
        let o = op(1, "2026-10-05", "Prlv Spotify Abonnement Été", -1_099);
        assert!(rule_matches(
            &rule("prlv spot", MatchKind::CommencePar, loisirs),
            &o
        ));
        assert!(!rule_matches(
            &rule("spotify", MatchKind::CommencePar, loisirs),
            &o
        ));
        assert!(rule_matches(
            &rule("ABONNEMENT ETE", MatchKind::FinitPar, loisirs),
            &o
        ));
        assert!(!rule_matches(
            &rule("spotify", MatchKind::FinitPar, loisirs),
            &o
        ));
        assert!(rule_matches(
            &rule("spotify", MatchKind::Contient, loisirs),
            &o
        ));
        assert!(rule_matches(
            &rule("  prlv  spotify abonnement ete ", MatchKind::Egal, loisirs),
            &o
        ));
        assert!(!rule_matches(
            &rule("prlv spotify", MatchKind::Egal, loisirs),
            &o
        ));
        assert!(rule_matches(
            &rule("spotify", MatchKind::MotEntier, loisirs),
            &o
        ));
        assert!(!rule_matches(
            &rule("spot", MatchKind::MotEntier, loisirs),
            &o
        ));
    }

    #[test]
    fn rule_conditions_and_counterparty() {
        let cat = OpCategory::Revenu(IncomeKind::Autre);
        let mut o = op(2, "2026-10-05", "VIR SEPA RECU", 85_000);
        o.counterparty = Some("Mme Durand".into());
        // Le bénéficiaire compte comme le libellé.
        assert!(rule_matches(&rule("durand", MatchKind::FinitPar, cat), &o));
        assert!(rule_matches(
            &rule("mme dur", MatchKind::CommencePar, cat),
            &o
        ));
        // Sens, montant, compte, exception.
        let base = rule("vir sepa", MatchKind::CommencePar, cat);
        assert!(!rule_matches(
            &Rule {
                sens: Some(RuleSens::Debit),
                ..base.clone()
            },
            &o
        ));
        assert!(rule_matches(
            &Rule {
                sens: Some(RuleSens::Credit),
                ..base.clone()
            },
            &o
        ));
        assert!(rule_matches(
            &Rule {
                min_cents: Some(85_000),
                max_cents: Some(85_000),
                ..base.clone()
            },
            &o
        ));
        assert!(!rule_matches(
            &Rule {
                min_cents: Some(90_000),
                ..base.clone()
            },
            &o
        ));
        assert!(!rule_matches(
            &Rule {
                account_id: Some(1),
                ..base.clone()
            },
            &o
        ));
        assert!(!rule_matches(
            &Rule {
                except: Some("durand".into()),
                ..base.clone()
            },
            &o
        ));
        // Règle sans texte : montant seul.
        let amount_only = Rule {
            min_cents: Some(85_000),
            max_cents: Some(85_000),
            ..Rule::contains("", cat)
        };
        assert!(amount_only.validate().is_ok());
        assert!(rule_matches(&amount_only, &o));
        assert!(Rule::contains("", cat).validate().is_err());
        assert!(
            Rule {
                min_cents: Some(5),
                max_cents: Some(1),
                ..base
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn most_precise_rule_wins() {
        let achats = OpCategory::Depense(ExpenseKind::Shopping);
        let abo = OpCategory::Depense(ExpenseKind::Loisirs);
        let rules = [
            Rule::contains("amazon", achats),
            Rule {
                min_cents: Some(699),
                max_cents: Some(699),
                ..Rule::contains("amazon", abo)
            },
        ];
        let c = Categorizer::new(&rules);
        assert_eq!(
            c.by_operation(&op(1, "2026-10-05", "CB AMAZON PAYMENTS", -4_250)),
            achats
        );
        assert_eq!(
            c.by_operation(&op(1, "2026-10-05", "CB AMAZON PRIME", -699)),
            abo
        );
        // Anciennes règles enregistrées : { pattern, category } = « contient ».
        let old: Rule = serde_json::from_str(
            r#"{"pattern":"netflix","category":{"type":"depense","kind":"loisirs"}}"#,
        )
        .unwrap();
        assert_eq!(old.kind, MatchKind::Contient);
        assert!(rule_matches(
            &old,
            &op(1, "2026-10-05", "PRLV NETFLIX.COM", -1_399)
        ));
    }

    #[test]
    fn internal_transfers_are_paired() {
        let ops = [
            op(1, "2026-10-05", "VIR M DUPONT", -50_000),
            op(2, "2026-10-06", "VIR RECU", 50_000),
            op(1, "2026-10-07", "CB LIDL", -50_000),
        ];
        let cats = Categorizer::new(&[]).categorize(&ops);
        assert_eq!(
            cats,
            vec![
                OpCategory::Interne,
                OpCategory::Interne,
                OpCategory::Depense(ExpenseKind::Alimentation)
            ]
        );
    }

    #[test]
    fn spending_averages_and_recurring() {
        let mut ops = vec![];
        for m in ["2026-08", "2026-09", "2026-10", "2026-11"] {
            ops.push(op(1, &format!("{m}-01"), "VIR SALAIRE ACME", 300_000));
            ops.push(op(1, &format!("{m}-03"), "PRLV NETFLIX 4821", -1_399));
            ops.push(op(1, &format!("{m}-10"), "CB CARREFOUR", -40_000));
            ops.push(op(1, &format!("{m}-12"), "CPAM REMBT", 2_500));
            ops.push(op(1, &format!("{m}-15"), "VIR LIVRET A", -50_000));
        }
        ops.push(op(1, "2026-12-01", "CB CARREFOUR", -99_999)); // mois en cours : ignoré
        let w = HashMap::from([(1, 1.0)]);
        let s = spending(&ops, &w, &[], d("2026-12-03"), 12);
        assert_eq!(s.months.len(), 4);
        assert_eq!(s.avg_income_cents, 300_000);
        // 13,99 + 400 - 25 de remboursement santé
        assert_eq!(s.avg_expense_cents, 38_899);
        assert_eq!(s.months[0].savings_cents, 50_000);
        assert!(
            s.recurring
                .iter()
                .any(|r| r.label == "PRLV NETFLIX" && r.monthly_cents == 1_399)
        );
        assert_eq!(s.unknown_share, 0.0);
    }

    /// L'automate donne exactement le même classement que l'ancienne recherche
    /// motif par motif (du plus long au plus court, sur des mots entiers).
    #[test]
    fn automate_identique_a_la_recherche_motif_par_motif() {
        let mut sorted = BUILTIN.to_vec();
        sorted.sort_by_key(|(p, _)| std::cmp::Reverse(p.trim_end_matches('*').trim_end().len()));
        let naive = |label: &str| {
            let l = format!("{} ", normalize(label));
            sorted
                .iter()
                .find(|(p, _)| matches_words(&l, p))
                .map_or(OpCategory::Inconnu, |(_, c)| *c)
        };
        let mut labels: Vec<String> = vec![
            "CARTE MAISON DECORATION".into(),
            "PRLV SEPA IMPRIMERIE DU CENTRE".into(),
            "CARTE CORA 12/03".into(),
            "VIR SEPA EXEMPLE SAS SALAIRE".into(),
            "CARTE PIZZERIA NAPOLI".into(),
            "PRLV MUTUELLE GENERALE remboursement".into(),
            "CB* ÉLECTRICITÉ édf".into(),
            String::new(),
        ];
        for (p, _) in BUILTIN {
            let p = p.trim_end_matches('*');
            labels.push(p.to_string());
            labels.push(format!("CARTE {p} 12/03"));
            labels.push(format!("X{p}"));
            labels.push(format!("{p}S PARIS"));
            labels.push(format!("{p}ERIA"));
        }
        let c = Categorizer::new(&[]);
        for l in &labels {
            assert_eq!(c.by_label(l), naive(l), "{l}");
        }
    }
}
