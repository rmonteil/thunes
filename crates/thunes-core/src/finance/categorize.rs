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

/// Règle utilisateur : si le libellé contient `pattern`, alors `category`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub pattern: String,
    pub category: OpCategory,
}

/// Opération telle que stockée, avec son compte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
    /// Catégorie choisie à la main : prioritaire sur toutes les règles.
    #[serde(default)]
    pub category: Option<OpCategory>,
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
    let word = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b >= 0x80);
    let mut from = 0;
    while let Some(pos) = label[from..].find(pat) {
        let start = from + pos;
        let end = start + pat.len();
        let starts_word = start == 0 || !word(start - 1);
        let ends_word = prefix
            || !word(end)
            || (bytes.get(end) == Some(&b'S') && !word(end + 1));
        if starts_word && ends_word {
            return true;
        }
        from = start + label[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Moteur de catégorisation : règles utilisateur puis intégrées.
pub struct Categorizer {
    user: Vec<(String, OpCategory)>,
    builtin: Vec<(&'static str, OpCategory)>,
}

impl Categorizer {
    pub fn new(user_rules: &[Rule]) -> Self {
        let mut user: Vec<_> = user_rules
            .iter()
            .map(|r| (normalize(&r.pattern), r.category))
            .filter(|(p, _)| !p.is_empty())
            .collect();
        user.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        let mut builtin = BUILTIN.to_vec();
        builtin.sort_by_key(|(p, _)| std::cmp::Reverse(p.trim_end_matches('*').trim_end().len()));
        Self { user, builtin }
    }

    /// Catégorie d'après le libellé seul (sans détection des virements internes).
    pub fn by_label(&self, label: &str) -> OpCategory {
        let l = format!("{} ", normalize(label));
        if let Some((_, c)) = self.user.iter().find(|(p, _)| l.contains(p.as_str())) {
            return *c;
        }
        self.builtin
            .iter()
            .find(|(p, _)| matches_words(&l, p))
            .map_or(OpCategory::Inconnu, |(_, c)| *c)
    }

    /// Catégorise des opérations de plusieurs comptes ; détecte les virements internes.
    pub fn categorize(&self, ops: &[Operation]) -> Vec<OpCategory> {
        let mut cats: Vec<OpCategory> =
            ops.iter().map(|o| o.category.unwrap_or_else(|| self.by_label(&o.label))).collect();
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
            let Some(cands) = credits.get(&-o.amount_cents) else { continue };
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

    let mut by_month: BTreeMap<String, (f64, f64, f64, BTreeMap<ExpenseKind, f64>)> = BTreeMap::new();
    let mut by_income: BTreeMap<IncomeKind, f64> = BTreeMap::new();
    let mut unknown: HashMap<String, Unknown> = HashMap::new();
    let mut unknown_total = 0.0;
    let mut recurring: HashMap<String, Vec<(NaiveDate, Cents, OpCategory)>> = HashMap::new();
    let mut count = 0;

    // Mois couverts : du premier mois avec des opérations jusqu'au mois dernier.
    let mut m = ops.iter().map(|o| o.date).min().map(|d| d.with_day(1).unwrap_or(d));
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
                    let stem = label_stem(&o.label);
                    let u = unknown.entry(stem.clone()).or_insert(Unknown { label: stem, count: 0, total_cents: 0 });
                    u.count += 1;
                    u.total_cents -= amount.round() as Cents;
                } else {
                    // Crédit inconnu (remboursement, virement d'un tiers…) : revenu « Autre ».
                    entry.0 += amount;
                    *by_income.entry(IncomeKind::Autre).or_default() += amount;
                }
            }
        }
        if o.amount_cents < 0 && !matches!(c, OpCategory::Interne | OpCategory::Epargne) {
            recurring.entry(label_stem(&o.label)).or_default().push((o.date, o.amount_cents, *c));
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
                .map(|(kind, v)| KindAmount { kind, amount_cents: v.round() as Cents })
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
        .map(|(kind, v)| KindAmount { kind, amount_cents: v.round() as Cents })
        .filter(|k| k.amount_cents != 0)
        .collect();
    avg_by_expense.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
    let mut avg_by_income: Vec<_> = by_income
        .into_iter()
        .map(|(kind, v)| KindAmount { kind, amount_cents: (v / n).round() as Cents })
        .filter(|k| k.amount_cents != 0)
        .collect();
    avg_by_income.sort_by_key(|k| std::cmp::Reverse(k.amount_cents));
    let mut top_unknown: Vec<_> = unknown.into_values().collect();
    top_unknown.sort_by_key(|u| std::cmp::Reverse(u.total_cents));
    top_unknown.truncate(15);

    // Récurrents : au moins 3 mois distincts, montants à ±10 % de la médiane.
    let mut rec: Vec<Recurring> = recurring
        .into_iter()
        .filter_map(|(label, mut v)| {
            v.sort_by_key(|x| x.0);
            let months: HashSet<String> = v.iter().map(|x| month_key(x.0)).collect();
            if months.len() < 3 || v.len() > months.len() + 1 {
                return None;
            }
            let mut amounts: Vec<Cents> = v.iter().map(|x| -x.1).collect();
            amounts.sort_unstable();
            let median = amounts[amounts.len() / 2];
            if median <= 0 || amounts.iter().any(|a| (*a - median).abs() as f64 > median as f64 * 0.1) {
                return None;
            }
            let last = v.last()?;
            Some(Recurring {
                label,
                category: last.2,
                monthly_cents: median,
                months: months.len() as u32,
                last_date: last.0,
            })
        })
        .collect();
    rec.sort_by_key(|r| std::cmp::Reverse(r.monthly_cents));

    Spending {
        avg_income_cents: (months.iter().map(|m| m.income_cents as f64).sum::<f64>() / n).round() as Cents,
        avg_expense_cents: (total_exp / n).round() as Cents,
        months,
        avg_by_expense,
        avg_by_income,
        unknown_share: if total_exp > 0.0 { unknown_total / total_exp } else { 0.0 },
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
        Operation { account_id, date: d(date), label: label.into(), amount_cents, category: None }
    }

    #[test]
    fn longest_pattern_wins_and_accents_are_ignored() {
        let c = Categorizer::new(&[]);
        assert_eq!(c.by_label("CB UBER EATS 12/11"), OpCategory::Depense(ExpenseKind::Restaurants));
        assert_eq!(c.by_label("CB UBER TRIP"), OpCategory::Depense(ExpenseKind::Transport));
        assert_eq!(c.by_label("Prlv Échéance prêt 123"), OpCategory::Depense(ExpenseKind::CreditImmo));
        assert_eq!(c.by_label("VIR ASSURANCE VIE YOMONI"), OpCategory::Epargne);
        assert_eq!(c.by_label("CB TRUC INCONNU"), OpCategory::Inconnu);
    }

    #[test]
    fn builtin_rules_match_whole_words() {
        let c = Categorizer::new(&[]);
        let d = |k| OpCategory::Depense(k);
        // Retraite, pas retrait d'espèces.
        assert_eq!(c.by_label("VIR CNAV RETRAITE NOV"), OpCategory::Revenu(IncomeKind::Pension));
        assert_eq!(c.by_label("VIR AGIRC ARRCO RETRAITE"), OpCategory::Revenu(IncomeKind::Pension));
        assert_eq!(c.by_label("RETRAIT DAB 12/11"), d(ExpenseKind::Autre));
        // La Caisse d'Épargne n'est pas un placement.
        assert_eq!(c.by_label("CB CAISSE D'EPARGNE FRAIS"), OpCategory::Inconnu);
        assert_eq!(c.by_label("PRLV CAISSE D EPARGNE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("VIR EPARGNE PROJET"), OpCategory::Epargne);
        // Sous-chaînes trompeuses.
        assert_eq!(c.by_label("CB MAISON DECORATION"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB IMPRIMERIE DU CENTRE"), OpCategory::Inconnu);
        assert_eq!(c.by_label("CB CORA MASSY"), d(ExpenseKind::Alimentation));
        assert_eq!(c.by_label("VIR PRIME ANNUELLE"), OpCategory::Revenu(IncomeKind::Prime));
        // Pluriels et préfixes.
        assert_eq!(c.by_label("PRLV IMPOTS.GOUV"), d(ExpenseKind::Impots));
        assert_eq!(c.by_label("CB PIZZERIA NAPOLI"), d(ExpenseKind::Restaurants));
        assert_eq!(c.by_label("CB PHARMACIE DU PARC"), d(ExpenseKind::Sante));
        assert_eq!(c.by_label("VIR PENSION ALIMENTAIRE"), d(ExpenseKind::Enfants));
    }

    #[test]
    fn user_rules_take_precedence() {
        let rules = [Rule { pattern: "carrefour".into(), category: OpCategory::Depense(ExpenseKind::Loisirs) }];
        let c = Categorizer::new(&rules);
        assert_eq!(c.by_label("CB CARREFOUR CITY"), OpCategory::Depense(ExpenseKind::Loisirs));
    }

    #[test]
    fn internal_transfers_are_paired() {
        let ops = [
            op(1, "2026-10-05", "VIR M DUPONT", -50_000),
            op(2, "2026-10-06", "VIR RECU", 50_000),
            op(1, "2026-10-07", "CB LIDL", -50_000),
        ];
        let cats = Categorizer::new(&[]).categorize(&ops);
        assert_eq!(cats, vec![OpCategory::Interne, OpCategory::Interne, OpCategory::Depense(ExpenseKind::Alimentation)]);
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
        assert!(s.recurring.iter().any(|r| r.label == "PRLV NETFLIX" && r.monthly_cents == 1_399));
        assert_eq!(s.unknown_share, 0.0);
    }
}
