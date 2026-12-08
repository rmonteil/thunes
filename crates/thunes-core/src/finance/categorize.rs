//! Automatic categorization of bank transactions from their label.
//!
//! - The user's rules take precedence over the built-in rules.
//! - On a tie, the longest pattern wins ("UBER EATS" before "UBER").
//! - A debit and a credit of the same amount between two of OUR accounts, at
//!   most 3 days apart, are an internal transfer: neither income nor expense.
//! - The sign matters: a CPAM refund ("Santé" credit) reduces health
//!   expenses instead of being income.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::profile::{ExpenseKind, IncomeKind};
use crate::model::Cents;

/// Category of a transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", content = "kind", rename_all = "snake_case")]
pub enum OpCategory {
    Revenu(IncomeKind),
    Depense(ExpenseKind),
    /// Payment into an investment (savings account, PEA, assurance vie, crypto…).
    Epargne,
    /// Movement between two tracked accounts: neutral.
    Interne,
    /// Unknown: an unknown debit counts as an "Autre" (other) expense.
    Inconnu,
}

/// How to compare the label with a rule's pattern (ignoring accents and case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    #[default]
    Contient,
    CommencePar,
    FinitPar,
    Egal,
    /// Whole words: "CORA" does not match "DECORATION".
    MotEntier,
}

/// Transaction direction targeted by a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSens {
    Debit,
    Credit,
}

/// User rule: if the label (or the counterparty) matches the pattern, and the
/// optional conditions are met, then `category`.
///
/// Old rules (`pattern` + `category`) remain readable: "contient" (contains).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Pattern searched for; empty if the rule only targets the amount or the account.
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub kind: MatchKind,
    /// "Unless the label contains…"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub except: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sens: Option<RuleSens>,
    /// Bounds on the absolute value of the amount, in cents (inclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cents: Option<Cents>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cents: Option<Cents>,
    /// Only the transactions of this account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<i64>,
    /// Category, or category of the remainder when the rule splits the transaction.
    pub category: OpCategory,
    /// Custom category filed under `category` (see `finance::custom`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    /// Shares carved out before the remainder (percentage or fixed amount): the
    /// rule then splits each matched transaction across several categories.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shares: Vec<super::split::RuleShare>,
}

impl Rule {
    /// Simple "label containing …" rule (one-click creation from a transaction).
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

    /// A rule must target something: a pattern, an amount or an account.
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

    /// Same target (pattern, comparison, conditions): only one rule at a time.
    pub fn same_target(&self, other: &Rule) -> bool {
        normalize(&self.pattern) == normalize(&other.pattern)
            && self.kind == other.kind
            && self.except.as_deref().map(normalize) == other.except.as_deref().map(normalize)
            && self.sens == other.sens
            && self.min_cents == other.min_cents
            && self.max_cents == other.max_cents
            && self.account_id == other.account_id
    }

    /// Rule specificity: the most specific one wins when several apply.
    /// First the number of conditions, then the comparison type, then the pattern length.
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

/// Ready-to-use rule (patterns already normalized).
#[derive(Debug, Clone)]
struct Compiled {
    /// Position of the rule in the user's list.
    index: usize,
    pattern: String,
    kind: MatchKind,
    except: Option<String>,
    direction: Option<RuleSens>,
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
            direction: r.sens,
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

    /// Like `matches`, with label and counterparty already run through `normalize`:
    /// a transaction is normalized once, not once per rule.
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
        match self.direction {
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
        // The label alone, the counterparty alone, or both end to end.
        self.text_matches(label)
            || cp
                .is_some_and(|c| self.text_matches(c) || self.text_matches(&format!("{label} {c}")))
    }
}

/// Rule prepared once to be tried on many transactions
/// (`rule_matches` prepares it on every call).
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

/// Does a rule apply to this transaction (manual category ignored)?
pub fn rule_matches(rule: &Rule, op: &Operation) -> bool {
    Compiled::new(rule).matches(
        &op.label,
        op.counterparty.as_deref(),
        op.amount_cents,
        op.account_id,
    )
}

/// Transaction as stored, with its account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    /// Payee or payer, when the bank provides it separately.
    #[serde(default)]
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
    /// Category chosen by hand: takes precedence over all rules.
    #[serde(default)]
    pub category: Option<OpCategory>,
    /// Split entered by hand (empty otherwise). Read by `split::expand_splits`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<super::split::SplitPart>,
    /// Share of a split transaction (set by `split::expand_splits`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<super::split::SplitInfo>,
}

impl Operation {
    /// Label followed by the counterparty: what the built-in rules read.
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

/// Uppercase without accents, single spaces.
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

/// Health mutual insurers: what they pay out reimburses medical care.
const HEALTH_INSURERS: &[&str] = &[
    "MUTUELLE",
    "HARMONIE",
    "MGEN",
    "ALAN ",
    "COMPLEMENTAIRE SANTE",
];

/// Built-in rules (labels of French banks, uppercase without accents).
const BUILTIN: &[(&str, OpCategory)] = &[
    // Income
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
    // Housing
    ("LOYER", D(E::Logement)),
    ("FONCIA", D(E::Logement)),
    ("NEXITY", D(E::Logement)),
    ("CITYA", D(E::Logement)),
    ("SYNDIC", D(E::Logement)),
    ("COPROPRIETE", D(E::Logement)),
    // Loans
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
    // Self-employed contributions (before "IMPOT": an URSSAF label is not a tax)
    ("URSSAF", D(E::Urssaf)),
    // Taxes
    ("DGFIP", D(E::Impots)),
    ("IMPOT", D(E::Impots)),
    ("TRESOR PUBLIC", D(E::Impots)),
    ("TAXE FONCIERE", D(E::Impots)),
    ("PRELEVEMENT A LA SOURCE", D(E::Impots)),
    // Insurance and health mutuals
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
    // Energy, water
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
    // Telecoms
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
    // Groceries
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
    // Subscriptions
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
    // Health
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
    // Children
    ("CRECHE", D(E::Enfants)),
    ("PAJEMPLOI", D(E::Enfants)),
    ("NOUNOU", D(E::Enfants)),
    ("CANTINE", D(E::Enfants)),
    ("PERISCOLAIRE", D(E::Enfants)),
    ("CENTRE DE LOISIRS", D(E::Enfants)),
    // Leisure
    ("CINEMA", D(E::Loisirs)),
    ("PATHE", D(E::Loisirs)),
    ("UGC", D(E::Loisirs)),
    ("TICKETMASTER", D(E::Loisirs)),
    ("STEAM*", D(E::Loisirs)),
    ("PLAYSTATION", D(E::Loisirs)),
    ("NINTENDO", D(E::Loisirs)),
    ("CULTURA", D(E::Loisirs)),
    // Holidays
    ("AIRBNB", D(E::Vacances)),
    ("BOOKING", D(E::Vacances)),
    ("HOTEL", D(E::Vacances)),
    ("AIR FRANCE", D(E::Vacances)),
    ("EASYJET", D(E::Vacances)),
    ("RYANAIR", D(E::Vacances)),
    ("TRANSAVIA", D(E::Vacances)),
    ("VOLOTEA", D(E::Vacances)),
    ("CLUB MED", D(E::Vacances)),
    // Donations
    ("CROIX ROUGE", D(E::Dons)),
    ("RESTOS DU COEUR", D(E::Dons)),
    ("UNICEF", D(E::Dons)),
    ("MEDECINS SANS FRONTIERES", D(E::Dons)),
    // Cash: we don't know what is bought
    ("RETRAIT DAB", D(E::Autre)),
    ("RETRAIT", D(E::Autre)),
    // Savings and investments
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
    // Transfers between one's own accounts
    ("VIR INTERNE", Interne),
    ("VIREMENT INTERNE", Interne),
    ("VIR CPTE A CPTE", Interne),
    ("VIREMENT ENTRE COMPTES", Interne),
    ("VIREMENT DE COMPTE A COMPTE", Interne),
];

/// Looks for a built-in pattern in a normalized label, on whole words:
/// "CORA" must not match "DECORATION", nor "PRIME" "IMPRIMERIE".
/// A trailing "S" is tolerated (plurals); a pattern ending with `*` is a prefix
/// ("PIZZ*" matches "PIZZERIA").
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

/// Categorization engine: user rules, then built-in ones.
pub struct Categorizer {
    user: Vec<Compiled>,
}

/// Built-in rules compiled once and for all: an automaton (Aho-Corasick)
/// finds in a single pass every pattern present in a label, instead of
/// searching the ~250 patterns one by one (60 % of the app's compute time
/// on a multi-year history, see the performance audit).
struct BuiltinIndex {
    /// Patterns sorted from longest to shortest: (pattern without `*`, prefix?, category).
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
            .expect("valid built-in patterns");
        BuiltinIndex { rules, automaton }
    })
}

/// First built-in rule (in `builtin_index` order) found on whole words in `l`
/// (normalized label followed by a space): same result as trying
/// `matches_words` on each pattern in order.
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
        // Most specific first; at equal specificity, the most recent.
        rules.reverse();
        rules.sort_by_key(|(_, r)| std::cmp::Reverse(r.specificity()));
        let user = rules.into_iter().map(|(i, r)| Compiled::at(r, i)).collect();
        Self { user }
    }

    /// Category from the label alone (without internal transfer detection).
    pub fn by_label(&self, label: &str) -> OpCategory {
        self.by_builtin(label)
    }

    fn by_builtin(&self, label: &str) -> OpCategory {
        // Built-in rules never change: a label already seen keeps its category
        // (the same transactions are categorized by every screen).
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

    /// User rule that categorizes the transaction (label normalized only once).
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

    /// Position (in the user's list) and category of the rule that categorizes
    /// the transaction, manual category ignored.
    pub fn rule_index(&self, o: &Operation) -> Option<(usize, OpCategory)> {
        self.user_rule(o).map(|r| (r.index, r.category))
    }

    /// Category of a transaction: user rules, then built-in rules.
    pub fn by_operation(&self, o: &Operation) -> OpCategory {
        if let Some(r) = self.user_rule(o) {
            return r.category;
        }
        let label = o.full_label();
        let c = self.by_builtin(&label);
        // Money received from a health mutual: it's a medical-care refund
        // (it reduces Health), not an incoming insurance premium.
        if o.amount_cents > 0 && c == OpCategory::Depense(ExpenseKind::Assurances) {
            let l = format!("{} ", normalize(&label));
            if HEALTH_INSURERS.iter().any(|p| matches_words(&l, p)) {
                return OpCategory::Depense(ExpenseKind::Sante);
            }
        }
        c
    }

    /// Categories (and custom categories) that the user rule categorizing the
    /// transaction gives to its shares, in split order (a single share if it
    /// does not split). `None` without a rule.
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

    /// Shares of the transaction if the rule that categorizes it splits it.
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

    /// Categorizes transactions from several accounts; detects internal transfers.
    pub fn categorize(&self, ops: &[Operation]) -> Vec<OpCategory> {
        let mut cats: Vec<OpCategory> = ops
            .iter()
            .map(|o| o.category.unwrap_or_else(|| self.by_operation(o)))
            .collect();
        // Debit/credit pairing: same absolute amount, different accounts, ±3 days.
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

/// Amount aggregated per item.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KindAmount<K> {
    pub kind: K,
    pub amount_cents: Cents,
}

/// Summary of a month from the bank transactions.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthFlows {
    /// "2026-11"
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Payments into investments detected by label.
    pub savings_cents: Cents,
    pub by_expense: Vec<KindAmount<ExpenseKind>>,
}

/// Frequent unrecognized label, to suggest a rule.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Unknown {
    pub label: String,
    pub count: u32,
    pub total_cents: Cents,
}

/// Probable subscription: same label, stable amount, every month.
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
    /// Covered months, from oldest to most recent (current month excluded).
    pub months: Vec<MonthFlows>,
    /// Monthly averages over the covered months.
    pub avg_income_cents: Cents,
    pub avg_expense_cents: Cents,
    pub avg_by_expense: Vec<KindAmount<ExpenseKind>>,
    pub avg_by_income: Vec<KindAmount<IncomeKind>>,
    /// Share of expenses (by amount) not categorized.
    pub unknown_share: f64,
    pub top_unknown: Vec<Unknown>,
    pub recurring: Vec<Recurring>,
    pub operations: u32,
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// Strips numbers (dates, references) from a label to group repetitions.
pub(crate) fn label_stem(label: &str) -> String {
    normalize(label)
        .split(' ')
        .filter(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Analysis of current-account flows over the last `months` full months.
/// `weights`: share of each account within the scope (absent = 0).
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

    // Covered months: from the first month with transactions to last month.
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
            // A debit labelled "income" (e.g. a bonus clawback) reduces it.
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
                    // Unknown credit (refund, transfer from a third party…): "Autre" (other) income.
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

    // Subscriptions: the single detector of monthly transactions (the one used by
    // the balance forecast), outflows excluding savings and internal transfers.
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
        // Pension ("retraite"), not a cash withdrawal ("retrait").
        assert_eq!(
            c.by_label("VIR CNAV RETRAITE NOV"),
            OpCategory::Revenu(IncomeKind::Pension)
        );
        assert_eq!(
            c.by_label("VIR AGIRC ARRCO RETRAITE"),
            OpCategory::Revenu(IncomeKind::Pension)
        );
        assert_eq!(c.by_label("RETRAIT DAB 12/11"), d(ExpenseKind::Autre));
        // The Caisse d'Épargne (a bank) is not an investment.
        assert_eq!(c.by_label("CB CAISSE D'EPARGNE FRAIS"), OpCategory::Inconnu);
        assert_eq!(c.by_label("PRLV CAISSE D EPARGNE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("VIR EPARGNE PROJET"), OpCategory::Epargne);
        // Misleading substrings.
        assert_eq!(c.by_label("CB MAISON DECORATION"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB IMPRIMERIE DU CENTRE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB CORA MASSY"), d(ExpenseKind::Alimentation));
        assert_eq!(
            c.by_label("VIR PRIME ANNUELLE"),
            OpCategory::Revenu(IncomeKind::Prime)
        );
        // Plurals and prefixes.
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
        let leisure = OpCategory::Depense(ExpenseKind::Loisirs);
        let o = op(1, "2026-10-05", "Prlv Spotify Abonnement Été", -1_099);
        assert!(rule_matches(
            &rule("prlv spot", MatchKind::CommencePar, leisure),
            &o
        ));
        assert!(!rule_matches(
            &rule("spotify", MatchKind::CommencePar, leisure),
            &o
        ));
        assert!(rule_matches(
            &rule("ABONNEMENT ETE", MatchKind::FinitPar, leisure),
            &o
        ));
        assert!(!rule_matches(
            &rule("spotify", MatchKind::FinitPar, leisure),
            &o
        ));
        assert!(rule_matches(
            &rule("spotify", MatchKind::Contient, leisure),
            &o
        ));
        assert!(rule_matches(
            &rule("  prlv  spotify abonnement ete ", MatchKind::Egal, leisure),
            &o
        ));
        assert!(!rule_matches(
            &rule("prlv spotify", MatchKind::Egal, leisure),
            &o
        ));
        assert!(rule_matches(
            &rule("spotify", MatchKind::MotEntier, leisure),
            &o
        ));
        assert!(!rule_matches(
            &rule("spot", MatchKind::MotEntier, leisure),
            &o
        ));
    }

    #[test]
    fn rule_conditions_and_counterparty() {
        let cat = OpCategory::Revenu(IncomeKind::Autre);
        let mut o = op(2, "2026-10-05", "VIR SEPA RECU", 85_000);
        o.counterparty = Some("Mme Durand".into());
        // The counterparty counts like the label.
        assert!(rule_matches(&rule("durand", MatchKind::FinitPar, cat), &o));
        assert!(rule_matches(
            &rule("mme dur", MatchKind::CommencePar, cat),
            &o
        ));
        // Direction, amount, account, exception.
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
        // Rule without text: amount only.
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
        let purchases = OpCategory::Depense(ExpenseKind::Shopping);
        let subscription = OpCategory::Depense(ExpenseKind::Loisirs);
        let rules = [
            Rule::contains("amazon", purchases),
            Rule {
                min_cents: Some(699),
                max_cents: Some(699),
                ..Rule::contains("amazon", subscription)
            },
        ];
        let c = Categorizer::new(&rules);
        assert_eq!(
            c.by_operation(&op(1, "2026-10-05", "CB AMAZON PAYMENTS", -4_250)),
            purchases
        );
        assert_eq!(
            c.by_operation(&op(1, "2026-10-05", "CB AMAZON PRIME", -699)),
            subscription
        );
        // Old saved rules: { pattern, category } = "contient".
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
        ops.push(op(1, "2026-12-01", "CB CARREFOUR", -99_999)); // current month: ignored
        let w = HashMap::from([(1, 1.0)]);
        let s = spending(&ops, &w, &[], d("2026-12-03"), 12);
        assert_eq!(s.months.len(), 4);
        assert_eq!(s.avg_income_cents, 300_000);
        // 13.99 + 400 - 25 of health refund
        assert_eq!(s.avg_expense_cents, 38_899);
        assert_eq!(s.months[0].savings_cents, 50_000);
        assert!(
            s.recurring
                .iter()
                .any(|r| r.label == "PRLV NETFLIX" && r.monthly_cents == 1_399)
        );
        assert_eq!(s.unknown_share, 0.0);
    }

    /// The automaton gives exactly the same categorization as the old
    /// pattern-by-pattern search (longest to shortest, on whole words).
    #[test]
    fn automaton_matches_pattern_by_pattern_search() {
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
