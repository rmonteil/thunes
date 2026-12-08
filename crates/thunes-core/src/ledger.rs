//! Page « Opérations » : filtres, statistiques et séries pour les graphiques.
//! Fonction pure : reçoit toutes les opérations et rend la vue filtrée.
//!
//! Conventions (les mêmes que les indicateurs) :
//! - un crédit « revenu » est un revenu, un débit « dépense » une dépense ;
//! - un remboursement (crédit d'une catégorie de dépense) réduit la dépense ;
//! - un débit inconnu compte en dépense « Autre », un crédit inconnu en revenu ;
//! - les versements vers des placements sont de l'épargne, pas une dépense ;
//! - les virements entre ses propres comptes sont neutres (masqués par défaut).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{
    Categorizer, OpCategory, Operation, Rule, label_stem, normalize, rule_matches,
};
use crate::finance::custom::custom_key;
use crate::finance::profile::{ExpenseKind, IncomeKind};
use crate::finance::split::expand_splits;
use crate::model::Cents;
use crate::store::OperationRow;

/// Clé texte stable d'une catégorie : « depense:alimentation », « epargne »…
pub fn category_key(c: &OpCategory) -> String {
    let kind = |v: serde_json::Value| v.as_str().unwrap_or("autre").to_owned();
    match c {
        OpCategory::Revenu(k) => format!(
            "revenu:{}",
            kind(serde_json::to_value(k).unwrap_or_default())
        ),
        OpCategory::Depense(k) => format!(
            "depense:{}",
            kind(serde_json::to_value(k).unwrap_or_default())
        ),
        OpCategory::Epargne => "epargne".into(),
        OpCategory::Interne => "interne".into(),
        OpCategory::Inconnu => "inconnu".into(),
    }
}

/// Inverse de [`category_key`].
pub fn parse_category_key(key: &str) -> Option<OpCategory> {
    let quoted = |s: &str| serde_json::Value::String(s.to_owned());
    match key.split_once(':') {
        Some(("revenu", k)) => serde_json::from_value::<IncomeKind>(quoted(k))
            .ok()
            .map(OpCategory::Revenu),
        Some(("depense", k)) => serde_json::from_value::<ExpenseKind>(quoted(k))
            .ok()
            .map(OpCategory::Depense),
        _ => match key {
            "epargne" => Some(OpCategory::Epargne),
            "interne" => Some(OpCategory::Interne),
            "inconnu" => Some(OpCategory::Inconnu),
            _ => None,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Tout,
    Credits,
    Debits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    DateDesc,
    DateAsc,
    MontantAsc,
    MontantDesc,
}

/// Filtres de la page. Tout est facultatif.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// Comptes retenus (vide = tous ceux du périmètre).
    pub accounts: Vec<i64>,
    /// Clés de catégories retenues (vide = toutes).
    pub categories: Vec<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    /// Bornes sur la valeur absolue, en centimes.
    pub min_cents: Option<Cents>,
    pub max_cents: Option<Cents>,
    /// Recherche dans le libellé, la contrepartie et la note (sans accents).
    pub text: String,
    pub direction: Direction,
    /// Affiche aussi les virements entre ses comptes.
    pub include_internal: bool,
    /// Seulement les opérations sans catégorie reconnue.
    pub uncategorized: bool,
    /// Seulement les opérations portant toutes ces étiquettes.
    pub tags: Vec<String>,
    pub sort: Sort,
    pub offset: usize,
    /// Nombre de lignes renvoyées (défaut 200).
    pub limit: Option<usize>,
}

/// Clé d'une opération ventilée sur plusieurs catégories.
pub const SPLIT_KEY: &str = "ventilee";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerOp {
    #[serde(flatten)]
    pub row: OperationRow,
    /// Catégorie retenue (manuelle, règle ou détection) ; « ventilee » si
    /// l'opération est répartie sur plusieurs catégories.
    pub category_key: String,
    /// Choisie à la main (catégorie ou ventilation).
    pub manual: bool,
    /// Parts d'une opération ventilée (vide sinon), dans l'ordre.
    pub parts: Vec<LedgerPart>,
    /// Ventilée par une règle (et non à la main).
    pub split_by_rule: bool,
    /// Place, dans la liste des règles, de la règle qui donne sa catégorie à
    /// l'opération (None : classée à la main, par Thunes ou à classer).
    pub rule_index: Option<usize>,
    /// Remboursement : argent reçu classé dans une catégorie de dépense, qu'il
    /// réduit (en tout ou pour une part).
    pub refund: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerPart {
    pub amount_cents: Cents,
    pub category_key: String,
    pub note: String,
}

/// Total des opérations d'une étiquette (dans les filtres en cours, hors filtre d'étiquette).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TagStat {
    pub tag: String,
    pub count: usize,
    /// Somme signée, virements entre ses comptes exclus.
    pub total_cents: Cents,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub first: NaiveDate,
    pub last: NaiveDate,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MonthStat {
    /// « 2026-11 »
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub savings_cents: Cents,
    /// Dépenses par catégorie (clé → montant positif).
    pub by_category: BTreeMap<String, Cents>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CategoryStat {
    pub key: String,
    /// Somme signée des opérations.
    pub total_cents: Cents,
    pub count: usize,
    /// Moyenne par mois couvert (positive pour une dépense).
    pub monthly_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CounterpartyStat {
    pub label: String,
    pub total_cents: Cents,
    pub count: usize,
}

/// Couverture de l'historique d'un compte.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    pub account_id: i64,
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub count: usize,
    pub from_bank: usize,
    pub from_import: usize,
    /// Mois sans aucune opération entre la première et la dernière (trous probables).
    pub gaps: Vec<String>,
    /// Mois sans opération que l'utilisateur a notés « sans relevé » : plus signalés.
    pub quiet: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Overview {
    /// La page demandée.
    pub operations: Vec<LedgerOp>,
    /// Nombre total d'opérations correspondant aux filtres.
    pub total: usize,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub savings_cents: Cents,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    pub months: Vec<MonthStat>,
    pub avg_income_cents: Cents,
    pub avg_expense_cents: Cents,
    pub categories: Vec<CategoryStat>,
    pub top_counterparties: Vec<CounterpartyStat>,
    pub largest_expenses: Vec<LedgerOp>,
    pub coverage: Vec<Coverage>,
    /// Part des dépenses (en montant) sans catégorie reconnue.
    pub unknown_share: f64,
    /// Totaux par étiquette, selon les filtres (sauf celui des étiquettes).
    pub tag_stats: Vec<TagStat>,
    /// Toutes les étiquettes du périmètre, les plus utilisées d'abord (pour l'autocomplétion).
    pub all_tags: Vec<String>,
    /// Détail par catégorie personnalisée (« perso:7 ») : ces montants sont
    /// aussi comptés dans la catégorie parente de `categories`.
    pub subcategories: Vec<CategoryStat>,
    /// Remboursements déjà déduits des dépenses (crédits classés en dépense), en positif.
    pub refunds_cents: Cents,
    /// Argent reçu non classé, compté en revenu faute de mieux : souvent des
    /// remboursements (Sécu, achat retourné, part d'un ami) à classer.
    pub unknown_income_cents: Cents,
    /// Nombre d'opérations derrière `unknown_income_cents`.
    pub unknown_income_count: usize,
}

impl Overview {
    /// Retire des trous les mois notés « sans relevé » (même moteur que « À faire »).
    pub fn with_quiet_months(mut self, quiet: &crate::gaps::QuietMonths) -> Self {
        for c in &mut self.coverage {
            if let Some(q) = quiet.get(&c.account_id) {
                let (gaps, marked): (Vec<String>, Vec<String>) = std::mem::take(&mut c.gaps)
                    .into_iter()
                    .partition(|m| !q.contains(m));
                c.gaps = gaps;
                c.quiet = marked;
            }
        }
        self
    }
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn months_between(a: NaiveDate, b: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut m = NaiveDate::from_ymd_opt(a.year(), a.month(), 1).expect("date valide");
    while m <= b {
        out.push(month_key(m));
        m = m
            .checked_add_months(chrono::Months::new(1))
            .expect("date valide");
    }
    out
}

/// Flux d'une opération : (revenu, dépense, épargne), en centimes.
fn flows(c: &OpCategory, amount: Cents) -> (Cents, Cents, Cents) {
    match c {
        OpCategory::Interne => (0, 0, 0),
        OpCategory::Epargne => (0, 0, -amount),
        OpCategory::Revenu(_) => (amount, 0, 0),
        OpCategory::Depense(_) => (0, -amount, 0),
        OpCategory::Inconnu if amount < 0 => (0, -amount, 0),
        OpCategory::Inconnu => (amount, 0, 0),
    }
}

/// Parts de chaque opération, catégorisées : une seule part pour une
/// opération ordinaire, plusieurs pour une opération ventilée (à la main ou
/// par une règle à parts). Les virements internes sont détectés au passage.
pub fn categorize_pieces(rows: &[OperationRow], rules: &[Rule]) -> Vec<Vec<(Cents, OpCategory)>> {
    let ops: Vec<Operation> = rows.iter().map(as_operation).collect();
    let expanded = expand_splits(ops, rules);
    let cats = Categorizer::new(rules).categorize(&expanded);
    let mut out: Vec<Vec<(Cents, OpCategory)>> = Vec::with_capacity(rows.len());
    for (o, c) in expanded.iter().zip(cats) {
        match o.split {
            Some(s) if s.index > 0 => {
                if let Some(last) = out.last_mut() {
                    last.push((o.amount_cents, c));
                }
            }
            _ => out.push(vec![(o.amount_cents, c)]),
        }
    }
    out
}

/// Catégorie de chaque opération (la plus grosse part pour une opération ventilée).
pub fn categorize_all(rows: &[OperationRow], rules: &[Rule]) -> Vec<OpCategory> {
    categorize_pieces(rows, rules)
        .into_iter()
        .map(|p| {
            p.iter()
                .max_by_key(|(a, _)| a.abs())
                .map_or(OpCategory::Inconnu, |(_, c)| *c)
        })
        .collect()
}

/// Part d'une opération : montant, catégorie et catégorie personnalisée.
pub type Piece = (Cents, OpCategory, Option<u32>);

/// Clé d'une part : « perso:7 » pour une catégorie personnalisée, sinon celle de la catégorie.
fn piece_key(p: &Piece) -> String {
    match p.2 {
        Some(id) => custom_key(id),
        None => category_key(&p.1),
    }
}

/// Comme [`categorize_pieces`], avec la catégorie personnalisée de chaque part :
/// celle choisie à la main (opération ou part de ventilation), sinon celle de
/// la règle qui la classe. Elle n'est gardée que si la part a bien la
/// catégorie parente (un virement interne détecté l'emporte, par exemple).
pub fn categorize_pieces_custom(rows: &[OperationRow], rules: &[Rule]) -> Vec<Vec<Piece>> {
    let pieces = categorize_pieces(rows, rules);
    let has_custom = rows
        .iter()
        .any(|r| r.custom.is_some() || r.splits.iter().any(|p| p.custom.is_some()))
        || rules
            .iter()
            .any(|r| r.custom.is_some() || r.shares.iter().any(|s| s.custom.is_some()));
    if !has_custom {
        return pieces
            .into_iter()
            .map(|ps| ps.into_iter().map(|(a, c)| (a, c, None)).collect())
            .collect();
    }
    let cat = Categorizer::new(rules);
    rows.iter()
        .zip(pieces)
        .map(|(r, ps)| {
            let refs: Vec<(OpCategory, Option<u32>)> = if ps.len() > 1 && !r.splits.is_empty() {
                r.splits.iter().map(|p| (p.category, p.custom)).collect()
            } else if let Some(c) = r.category {
                vec![(c, r.custom)]
            } else {
                cat.rule_refs(&as_operation(r)).unwrap_or_default()
            };
            let same = refs.len() == ps.len();
            ps.into_iter()
                .enumerate()
                .map(|(i, (a, c))| {
                    let cu = same
                        .then(|| refs[i])
                        .filter(|(rc, _)| *rc == c)
                        .and_then(|(_, cu)| cu);
                    (a, c, cu)
                })
                .collect()
        })
        .collect()
}

fn pieces_key(pieces: &[Piece]) -> String {
    match pieces {
        [one] => piece_key(one),
        [] => category_key(&OpCategory::Inconnu),
        _ => SPLIT_KEY.into(),
    }
}

/// Construit la vue filtrée.
///
/// `weights` : comptes du périmètre choisi (personnes, catégories d'actifs) et
/// part de chacun. La liste montre les opérations entières ; les totaux, moyennes
/// et catégories sont comptés à hauteur de la quote-part (compte joint à 50 %
/// pour une personne), comme les indicateurs.
///
/// Une opération ventilée compte part par part : filtrer une catégorie montre
/// l'opération, mais seuls les montants des parts de cette catégorie entrent
/// dans les totaux.
pub fn overview(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    f: &Filter,
) -> Overview {
    let allowed: HashSet<i64> = weights
        .iter()
        .filter(|(_, w)| **w > 0.0)
        .map(|(id, _)| *id)
        .collect();
    let part = |r: &OperationRow, cents: Cents| -> Cents {
        let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
        if w >= 1.0 {
            cents
        } else {
            (cents as f64 * w).round() as Cents
        }
    };
    let pieces = categorize_pieces_custom(rows, rules);
    let text = normalize(f.text.trim());
    let wanted: HashSet<&str> = f.categories.iter().map(String::as_str).collect();
    let accounts: HashSet<i64> = f.accounts.iter().copied().collect();
    let wanted_tags: Vec<String> = f
        .tags
        .iter()
        .map(|t| normalize(t))
        .filter(|t| !t.is_empty())
        .collect();

    // Couverture : sur tout l'historique du périmètre, indépendamment des autres filtres.
    let mut cov: BTreeMap<i64, (NaiveDate, NaiveDate, usize, usize, HashSet<String>)> =
        BTreeMap::new();
    let mut tag_use: HashMap<String, (String, usize)> = HashMap::new();
    for r in rows.iter().filter(|r| allowed.contains(&r.account_id)) {
        let e = cov
            .entry(r.account_id)
            .or_insert((r.date, r.date, 0, 0, HashSet::new()));
        e.0 = e.0.min(r.date);
        e.1 = e.1.max(r.date);
        if r.source == "banque" {
            e.2 += 1;
        } else {
            e.3 += 1;
        }
        e.4.insert(month_key(r.date));
        for t in &r.tags {
            tag_use
                .entry(normalize(t))
                .or_insert_with(|| (t.clone(), 0))
                .1 += 1;
        }
    }
    let coverage = cov
        .into_iter()
        .map(
            |(account_id, (first, last, from_bank, from_import, months))| Coverage {
                account_id,
                first,
                last,
                count: from_bank + from_import,
                from_bank,
                from_import,
                gaps: crate::gaps::statement_holes(first, last, |m| months.contains(m), None).0,
                quiet: Vec::new(),
            },
        )
        .collect();
    let mut all_tags: Vec<(String, usize)> = tag_use.into_values().collect();
    all_tags.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| normalize(&a.0).cmp(&normalize(&b.0)))
    });

    // Parts comptées d'une opération retenue : celles des catégories demandées.
    let counted = |ps: &[Piece]| -> Vec<Piece> {
        ps.iter()
            .filter(|(_, c, cu)| {
                (wanted.is_empty()
                    || wanted.contains(category_key(c).as_str())
                    || cu.is_some_and(|id| wanted.contains(custom_key(id).as_str())))
                    && (!f.uncategorized || *c == OpCategory::Inconnu)
                    && (f.include_internal
                        || *c != OpCategory::Interne
                        || wanted.contains("interne"))
            })
            .copied()
            .collect()
    };

    let base: Vec<(&OperationRow, &Vec<Piece>)> = rows
        .iter()
        .zip(&pieces)
        .filter(|(r, ps)| {
            allowed.contains(&r.account_id)
                && (accounts.is_empty() || accounts.contains(&r.account_id))
                && !counted(ps).is_empty()
                && f.from.is_none_or(|d| r.date >= d)
                && f.to.is_none_or(|d| r.date <= d)
                && f.min_cents.is_none_or(|m| r.amount_cents.abs() >= m)
                && f.max_cents.is_none_or(|m| r.amount_cents.abs() <= m)
                && match f.direction {
                    Direction::Tout => true,
                    Direction::Credits => r.amount_cents > 0,
                    Direction::Debits => r.amount_cents < 0,
                }
                && (text.is_empty()
                    || normalize(&r.label).contains(&text)
                    || r.counterparty
                        .as_deref()
                        .is_some_and(|c| normalize(c).contains(&text))
                    || normalize(&r.note).contains(&text)
                    || r.splits.iter().any(|p| normalize(&p.note).contains(&text))
                    || r.tags.iter().any(|t| normalize(t).contains(&text)))
        })
        .collect();

    // Totaux par étiquette, avant le filtre d'étiquettes : la liste des
    // étiquettes sert aussi à choisir celle à filtrer.
    let mut by_tag: HashMap<String, TagStat> = HashMap::new();
    for (r, ps) in &base {
        if r.tags.is_empty() {
            continue;
        }
        let (mut inc, mut exp, mut tot) = (0, 0, 0);
        for (a, c, _) in counted(ps) {
            let (i, e, _) = flows(&c, part(r, a));
            inc += i;
            exp += e;
            if c != OpCategory::Interne {
                tot += part(r, a);
            }
        }
        for t in &r.tags {
            let s = by_tag.entry(normalize(t)).or_insert_with(|| TagStat {
                tag: t.clone(),
                count: 0,
                total_cents: 0,
                income_cents: 0,
                expense_cents: 0,
                first: r.date,
                last: r.date,
            });
            s.count += 1;
            s.total_cents += tot;
            s.income_cents += inc;
            s.expense_cents += exp;
            s.first = s.first.min(r.date);
            s.last = s.last.max(r.date);
        }
    }
    let mut tag_stats: Vec<TagStat> = by_tag.into_values().collect();
    tag_stats.sort_by(|a, b| {
        b.expense_cents
            .cmp(&a.expense_cents)
            .then(b.count.cmp(&a.count))
            .then_with(|| a.tag.cmp(&b.tag))
    });

    let mut selected: Vec<(&OperationRow, &Vec<Piece>)> = base
        .into_iter()
        .filter(|(r, _)| {
            wanted_tags
                .iter()
                .all(|w| r.tags.iter().any(|t| normalize(t) == *w))
        })
        .collect();

    let mut o = Overview {
        coverage,
        tag_stats,
        all_tags: all_tags.into_iter().map(|(t, _)| t).collect(),
        ..Default::default()
    };
    o.total = selected.len();
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    let mut by_cat: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut by_custom: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut by_cp: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut unknown_expense: Cents = 0;
    for (r, ps) in &selected {
        let mut cp_amount: Cents = 0;
        let mut unknown_income = false;
        for (a, c, cu) in counted(ps) {
            let (inc, exp, sav) = flows(&c, part(r, a));
            o.income_cents += inc;
            o.expense_cents += exp;
            o.savings_cents += sav;
            if matches!(c, OpCategory::Inconnu) {
                unknown_expense += exp;
                if inc > 0 {
                    o.unknown_income_cents += inc;
                    unknown_income = true;
                }
            }
            if matches!(c, OpCategory::Depense(_)) && exp < 0 {
                o.refunds_cents -= exp;
            }
            let m = months
                .entry(month_key(r.date))
                .or_insert_with(|| MonthStat {
                    month: month_key(r.date),
                    ..Default::default()
                });
            m.income_cents += inc;
            m.expense_cents += exp;
            m.savings_cents += sav;
            let key = category_key(&c);
            if exp != 0 {
                *m.by_category.entry(key.clone()).or_default() += exp;
            }
            let e = by_cat.entry(key).or_default();
            e.0 += part(r, a);
            e.1 += 1;
            if let Some(id) = cu {
                let e = by_custom.entry(custom_key(id)).or_default();
                e.0 += part(r, a);
                e.1 += 1;
            }
            if a < 0 && !matches!(c, OpCategory::Interne) {
                cp_amount += part(r, a);
            }
        }
        if unknown_income {
            o.unknown_income_count += 1;
        }
        if cp_amount != 0 {
            let name = r
                .counterparty
                .clone()
                .filter(|c| !c.trim().is_empty())
                .map(|c| normalize(&c))
                .unwrap_or_else(|| label_stem(&r.label));
            if !name.is_empty() {
                let e = by_cp.entry(name).or_default();
                e.0 += cp_amount;
                e.1 += 1;
            }
        }
    }
    o.first = selected.iter().map(|(r, _)| r.date).min();
    o.last = selected.iter().map(|(r, _)| r.date).max();
    // Mois sans opération affichés à zéro pour que les graphiques ne mentent pas.
    if let (Some(a), Some(b)) = (o.first, o.last) {
        for m in months_between(a, b) {
            months.entry(m.clone()).or_insert_with(|| MonthStat {
                month: m,
                ..Default::default()
            });
        }
    }
    let n = months.len().max(1) as i64;
    o.avg_income_cents = o.income_cents / n;
    o.avg_expense_cents = o.expense_cents / n;
    o.months = months.into_values().collect();
    o.unknown_share = if o.expense_cents > 0 {
        unknown_expense as f64 / o.expense_cents as f64
    } else {
        0.0
    };

    let mut categories: Vec<CategoryStat> = by_cat
        .into_iter()
        .map(|(key, (total, count))| CategoryStat {
            key,
            total_cents: total,
            count,
            monthly_cents: -total / n,
        })
        .collect();
    categories.sort_by_key(|c| (c.total_cents, c.key.clone()));
    o.categories = categories;
    let mut subs: Vec<CategoryStat> = by_custom
        .into_iter()
        .map(|(key, (total, count))| CategoryStat {
            key,
            total_cents: total,
            count,
            monthly_cents: -total / n,
        })
        .collect();
    subs.sort_by_key(|c| (c.total_cents, c.key.clone()));
    o.subcategories = subs;
    let mut cps: Vec<CounterpartyStat> = by_cp
        .into_iter()
        .map(|(label, (total, count))| CounterpartyStat {
            label,
            total_cents: total,
            count,
        })
        .collect();
    cps.sort_by_key(|c| (c.total_cents, c.label.clone()));
    cps.truncate(10);
    o.top_counterparties = cps;

    let cat = Categorizer::new(rules);
    let to_op = |(r, ps): &(&OperationRow, &Vec<Piece>)| ledger_op(r, ps, &cat);
    let mut largest: Vec<&(&OperationRow, &Vec<Piece>)> = selected
        .iter()
        .filter(|(r, ps)| {
            r.amount_cents < 0
                && ps
                    .iter()
                    .any(|(_, c, _)| !matches!(c, OpCategory::Interne | OpCategory::Epargne))
        })
        .collect();
    largest.sort_by_key(|(r, _)| r.amount_cents);
    o.largest_expenses = largest.into_iter().take(5).map(to_op).collect();

    match f.sort {
        Sort::DateDesc => {
            selected.sort_by(|a, b| b.0.date.cmp(&a.0.date).then(b.0.id.cmp(&a.0.id)))
        }
        Sort::DateAsc => selected.sort_by(|a, b| a.0.date.cmp(&b.0.date).then(a.0.id.cmp(&b.0.id))),
        Sort::MontantAsc => selected.sort_by_key(|(r, _)| (r.amount_cents, r.id)),
        Sort::MontantDesc => {
            selected.sort_by_key(|(r, _)| (std::cmp::Reverse(r.amount_cents), r.id))
        }
    }
    let limit = f.limit.unwrap_or(200).min(5_000);
    o.operations = selected
        .iter()
        .skip(f.offset)
        .take(limit)
        .map(to_op)
        .collect();
    o
}

fn ledger_op(r: &OperationRow, ps: &[Piece], cat: &Categorizer) -> LedgerOp {
    let manual = r.category.is_some() || !r.splits.is_empty();
    // La règle ne compte que si sa catégorie est bien celle retenue (un
    // virement entre ses comptes détecté l'emporte, par exemple).
    let rule_index = if manual {
        None
    } else {
        cat.rule_index(&as_operation(r))
            .filter(|(_, c)| ps.len() > 1 || ps.first().is_some_and(|p| p.1 == *c))
            .map(|(i, _)| i)
    };
    let parts: Vec<LedgerPart> = if ps.len() > 1 {
        ps.iter()
            .enumerate()
            .map(|(i, p)| LedgerPart {
                amount_cents: p.0,
                category_key: piece_key(p),
                note: r.splits.get(i).map(|p| p.note.clone()).unwrap_or_default(),
            })
            .collect()
    } else {
        vec![]
    };
    LedgerOp {
        row: r.clone(),
        category_key: pieces_key(ps),
        manual,
        rule_index,
        split_by_rule: ps.len() > 1 && r.splits.is_empty(),
        refund: ps
            .iter()
            .any(|(a, c, _)| *a > 0 && matches!(c, OpCategory::Depense(_))),
        parts,
    }
}

/// Opération touchée par une règle, pour l'aperçu.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleSample {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
    /// Catégorie actuelle et catégorie une fois la règle enregistrée.
    pub before_key: String,
    pub after_key: String,
    /// Classée à la main : la règle ne la change pas (sauf « reclasser aussi »).
    pub manual: bool,
}

/// Aperçu d'une règle avant de l'enregistrer.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RulePreview {
    /// Opérations dont le libellé et les conditions correspondent.
    pub matched: usize,
    /// Dont la catégorie va changer.
    pub changed: usize,
    /// Dont classées à la main (gardent leur catégorie).
    pub manual: usize,
    /// Dont prises par une autre règle, plus précise.
    pub other_rule: usize,
    /// Somme signée des opérations trouvées.
    pub total_cents: Cents,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    /// Les plus récentes d'abord (au plus `SAMPLES`).
    pub samples: Vec<RuleSample>,
}

const SAMPLES: usize = 50;

/// Liste de règles après ajout (`index` = None) ou remplacement de `rule`.
/// Une règle de même cible déjà présente est remplacée (pas de doublon).
pub fn with_rule(rules: &[Rule], index: Option<usize>, rule: &Rule) -> Vec<Rule> {
    let mut out: Vec<Rule> = rules
        .iter()
        .enumerate()
        .filter(|(i, r)| Some(*i) != index && !r.same_target(rule))
        .map(|(_, r)| r.clone())
        .collect();
    match index {
        Some(i) if i <= out.len() => out.insert(i, rule.clone()),
        _ => out.push(rule.clone()),
    }
    out
}

fn as_operation(r: &OperationRow) -> Operation {
    Operation {
        account_id: r.account_id,
        date: r.date,
        label: r.label.clone(),
        counterparty: r.counterparty.clone(),
        amount_cents: r.amount_cents,
        category: r.category,
        splits: r.splits.clone(),
        split: None,
    }
}

/// Identifiants des opérations classées à la main que la règle viserait.
pub fn manual_ids_matching(rows: &[OperationRow], rule: &Rule) -> Vec<i64> {
    rows.iter()
        .filter(|r| {
            (r.category.is_some() || !r.splits.is_empty()) && rule_matches(rule, &as_operation(r))
        })
        .map(|r| r.id)
        .collect()
}

/// Ce que changerait la règle `rule` (nouvelle, ou à la place de celle d'indice `index`).
/// `reclassify` : les opérations classées à la main repassent aussi sur la règle.
pub fn rule_preview(
    rows: &[OperationRow],
    rules: &[Rule],
    index: Option<usize>,
    rule: &Rule,
    reclassify: bool,
) -> RulePreview {
    let before: Vec<String> = categorize_pieces_custom(rows, rules)
        .iter()
        .map(|p| pieces_key(p))
        .collect();
    let next = with_rule(rules, index, rule);
    let after_rows: Vec<OperationRow>;
    let rows_after: &[OperationRow] = if reclassify {
        after_rows = rows
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if rule_matches(rule, &as_operation(&r)) {
                    r.category = None;
                    r.splits.clear();
                }
                r
            })
            .collect();
        &after_rows
    } else {
        rows
    };
    let after: Vec<String> = categorize_pieces_custom(rows_after, &next)
        .iter()
        .map(|p| pieces_key(p))
        .collect();
    let target = if rule.shares.is_empty() {
        piece_key(&(0, rule.category, rule.custom))
    } else {
        SPLIT_KEY.to_owned()
    };
    let mut p = RulePreview::default();
    let mut idx: Vec<usize> = (0..rows.len())
        .filter(|&i| rule_matches(rule, &as_operation(&rows[i])))
        .collect();
    idx.sort_by(|&a, &b| {
        rows[b]
            .date
            .cmp(&rows[a].date)
            .then(rows[b].id.cmp(&rows[a].id))
    });
    for &i in &idx {
        let r = &rows[i];
        let manual = (r.category.is_some() || !r.splits.is_empty()) && !reclassify;
        p.matched += 1;
        p.total_cents += r.amount_cents;
        p.first = Some(p.first.map_or(r.date, |d| d.min(r.date)));
        p.last = Some(p.last.map_or(r.date, |d| d.max(r.date)));
        if before[i] != after[i] {
            p.changed += 1;
        }
        if manual {
            p.manual += 1;
        } else if after[i] != target && after[i] != category_key(&OpCategory::Interne) {
            p.other_rule += 1;
        }
        if p.samples.len() < SAMPLES {
            p.samples.push(RuleSample {
                id: r.id,
                account_id: r.account_id,
                date: r.date,
                label: r.label.clone(),
                counterparty: r.counterparty.clone(),
                amount_cents: r.amount_cents,
                before_key: before[i].clone(),
                after_key: after[i].clone(),
                manual,
            });
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn row(id: i64, account_id: i64, date: &str, label: &str, amount: Cents) -> OperationRow {
        OperationRow {
            id,
            account_id,
            date: d(date),
            value_date: None,
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
            source: "banque".into(),
            category: None,
            custom: None,
            note: String::new(),
            splits: vec![],
            tags: vec![],
            native: None,
        }
    }

    fn rows() -> Vec<OperationRow> {
        vec![
            row(1, 1, "2026-09-28", "VIR SALAIRE ACME", 300000),
            row(2, 1, "2026-10-02", "PRLV LOYER", -90000),
            row(3, 1, "2026-10-03", "CB CARREFOUR", -12050),
            row(4, 1, "2026-10-05", "VIR VERS LIVRET", -50000),
            row(5, 2, "2026-10-05", "VIR DEPUIS COURANT", 50000),
            row(6, 1, "2026-12-01", "CB TRUC INCONNU", -2000),
            row(7, 3, "2026-12-01", "CB AUTRE PERSONNE", -999),
        ]
    }

    #[test]
    fn keys_roundtrip() {
        for c in [
            OpCategory::Depense(ExpenseKind::Alimentation),
            OpCategory::Revenu(IncomeKind::Salaire),
            OpCategory::Epargne,
            OpCategory::Interne,
            OpCategory::Inconnu,
        ] {
            assert_eq!(parse_category_key(&category_key(&c)), Some(c));
        }
        assert_eq!(
            category_key(&OpCategory::Depense(ExpenseKind::CreditImmo)),
            "depense:credit_immo"
        );
        assert_eq!(parse_category_key("depense:nimporte"), None);
    }

    #[test]
    fn each_operation_names_the_rule_that_classes_it() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let alim = OpCategory::Depense(ExpenseKind::Alimentation);
        let mut rs = rows();
        rs[2].category = None;
        rs.push(OperationRow {
            category: Some(OpCategory::Depense(ExpenseKind::Loisirs)),
            ..row(8, 1, "2026-12-02", "CB CARREFOUR CITY", -500)
        });
        let rules = vec![
            Rule::contains("LOYER", OpCategory::Depense(ExpenseKind::Logement)),
            Rule::contains("CARREFOUR", alim),
            // Les virements entre ses comptes l'emportent sur cette règle.
            Rule::contains("LIVRET", alim),
        ];
        let f = Filter {
            include_internal: true,
            ..Default::default()
        };
        let r = overview(&rs, &rules, &allowed, &f);
        let idx = |id| {
            r.operations
                .iter()
                .find(|o| o.row.id == id)
                .unwrap()
                .rule_index
        };
        assert_eq!(idx(2), Some(0));
        assert_eq!(idx(3), Some(1));
        assert_eq!(idx(8), None, "classée à la main");
        assert_eq!(idx(1), None, "classée par Thunes");
        assert_eq!(idx(4), None, "virement interne détecté");
    }

    #[test]
    fn quiet_months_leave_the_gaps() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rows(), &[], &allowed, &Filter::default());
        let before = all.coverage[0].gaps.clone();
        assert_eq!(before, ["2026-11"]);
        let quiet: crate::gaps::QuietMonths =
            [(all.coverage[0].account_id, ["2026-11".to_string()].into())].into();
        let after = all.with_quiet_months(&quiet);
        assert!(after.coverage[0].gaps.is_empty());
        assert_eq!(after.coverage[0].quiet, ["2026-11"]);
    }

    #[test]
    fn stats_filters_and_pages() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rows(), &[], &allowed, &Filter::default());
        // Le virement entre comptes 1 et 2 est neutre et masqué ; le compte 3 est hors périmètre.
        assert_eq!(all.total, 4);
        assert_eq!(all.income_cents, 300000);
        assert_eq!(all.expense_cents, 90000 + 12050 + 2000);
        assert_eq!(
            all.months
                .iter()
                .map(|m| m.month.as_str())
                .collect::<Vec<_>>(),
            ["2026-09", "2026-10", "2026-11", "2026-12"]
        );
        assert_eq!(all.avg_expense_cents, (90000 + 12050 + 2000) / 4);
        assert_eq!(all.coverage.len(), 2);
        assert_eq!(all.coverage[0].gaps, ["2026-11"]);
        assert_eq!(all.largest_expenses[0].row.id, 2);
        assert!((all.unknown_share - 2000.0 / 104050.0).abs() < 1e-9);

        let f = Filter {
            include_internal: true,
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 6);

        let f = Filter {
            text: "carréfour".into(),
            ..Default::default()
        };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!(r.total, 1);
        assert_eq!(r.operations[0].category_key, "depense:alimentation");

        let f = Filter {
            categories: vec!["inconnu".into()],
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).operations[0].row.id, 6);

        let f = Filter {
            min_cents: Some(50000),
            direction: Direction::Debits,
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 1);

        let f = Filter {
            from: Some(d("2026-10-01")),
            to: Some(d("2026-10-31")),
            sort: Sort::MontantAsc,
            limit: Some(1),
            offset: 1,
            ..Default::default()
        };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!((r.total, r.operations[0].row.id), (2, 3));
    }

    #[test]
    fn refunds_reduce_expenses_and_unknown_credits_are_flagged() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let mut rs = rows();
        rs.push(row(8, 1, "2026-10-10", "CB RESTO LE PETIT", -6000));
        // Un ami rend sa part : non classé, il compte en revenu et il est signalé.
        rs.push(row(9, 1, "2026-10-11", "VIR M DUPONT", 3000));
        // Remboursement de la mutuelle : reconnu en Santé, il réduit les dépenses.
        rs.push(row(
            10,
            1,
            "2026-10-12",
            "VIR MUTUELLE GENERALE PRESTATIONS",
            1500,
        ));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        assert_eq!(r.unknown_income_cents, 3000);
        assert_eq!(r.unknown_income_count, 1);
        assert_eq!(r.refunds_cents, 1500);
        assert_eq!(r.income_cents, 300000 + 3000);
        assert_eq!(r.expense_cents, 90000 + 12050 + 2000 + 6000 - 1500);
        let mutuelle = r.operations.iter().find(|o| o.row.id == 10).unwrap();
        assert_eq!(mutuelle.category_key, "depense:sante");
        assert!(mutuelle.refund);

        // Classé à la main dans Restaurants : il sort des revenus et réduit la dépense.
        rs[8].category = Some(OpCategory::Depense(ExpenseKind::Restaurants));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        assert_eq!(r.unknown_income_cents, 0);
        assert_eq!(r.refunds_cents, 4500);
        assert_eq!(r.income_cents, 300000);
        assert_eq!(r.expense_cents, 90000 + 12050 + 2000 + 6000 - 1500 - 3000);
        assert!(r.operations.iter().find(|o| o.row.id == 9).unwrap().refund);
        // Une cotisation de mutuelle (débit) reste une assurance.
        rs.push(row(11, 1, "2026-10-13", "PRLV MUTUELLE GENERALE", -4000));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        let cotis = r.operations.iter().find(|o| o.row.id == 11).unwrap();
        assert_eq!(cotis.category_key, "depense:assurances");
        assert!(!cotis.refund);
    }

    #[test]
    fn custom_categories_show_under_their_parent() {
        use crate::finance::split::{RuleShare, SplitPart};
        let enfants = OpCategory::Depense(ExpenseKind::Enfants);
        let alim = OpCategory::Depense(ExpenseKind::Alimentation);
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let mut rs = rows();
        rs.push(row(8, 1, "2026-10-10", "PRLV CANTINE", -8000));
        rs.push(row(9, 1, "2026-10-11", "CB GOUTER", -1000));
        rs.push(row(10, 1, "2026-10-12", "CB LECLERC", -6000));
        rs[7].category = Some(enfants);
        rs[7].custom = Some(1);
        rs[9].splits = vec![
            SplitPart {
                amount_cents: -4000,
                category: alim,
                custom: None,
                note: String::new(),
            },
            SplitPart {
                amount_cents: -2000,
                category: enfants,
                custom: Some(1),
                note: String::new(),
            },
        ];
        let rules = vec![
            Rule {
                custom: Some(1),
                ..Rule::contains("GOUTER", enfants)
            },
            // Règle à parts : 50 % en « Cantine », le reste en Courses.
            Rule {
                shares: vec![RuleShare {
                    category: enfants,
                    custom: Some(1),
                    percent: Some(50.0),
                    amount_cents: None,
                }],
                ..Rule::contains("CARREFOUR", alim)
            },
        ];
        let r = overview(&rs, &rules, &allowed, &Filter::default());
        let key = |id| r.operations.iter().find(|o| o.row.id == id).unwrap();
        assert_eq!(key(8).category_key, "perso:1");
        assert_eq!(key(9).category_key, "perso:1");
        assert_eq!(key(10).parts[1].category_key, "perso:1");
        assert_eq!(key(3).parts[0].category_key, "perso:1");
        // Les totaux par catégorie restent au niveau du parent, le détail à part.
        let enfants_total = r
            .categories
            .iter()
            .find(|c| c.key == "depense:enfants")
            .unwrap()
            .total_cents;
        assert_eq!(enfants_total, -8000 - 1000 - 2000 - 6025);
        assert_eq!(r.subcategories[0].key, "perso:1");
        assert_eq!(r.subcategories[0].total_cents, enfants_total);
        // Filtrer la catégorie perso ou son parent.
        for k in ["perso:1", "depense:enfants"] {
            let f = Filter {
                categories: vec![k.into()],
                ..Default::default()
            };
            let r = overview(&rs, &rules, &allowed, &f);
            assert_eq!(r.total, 4, "{k}");
            assert_eq!(r.expense_cents, -enfants_total, "{k}");
        }
        // Aperçu d'une règle vers la catégorie perso.
        let p = rule_preview(
            &rs,
            &[],
            None,
            &Rule {
                custom: Some(1),
                ..Rule::contains("GOUTER", enfants)
            },
            false,
        );
        assert_eq!(p.samples[0].after_key, "perso:1");
    }

    #[test]
    fn manual_category_wins() {
        let mut rs = rows();
        rs[5].category = Some(OpCategory::Depense(ExpenseKind::Loisirs));
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let r = overview(
            &rs,
            &[],
            &allowed,
            &Filter {
                categories: vec!["depense:loisirs".into()],
                ..Default::default()
            },
        );
        assert_eq!(r.total, 1);
        assert!(r.operations[0].manual);
        assert_eq!(r.unknown_share, 0.0);
    }

    #[test]
    fn split_operations_count_part_by_part_and_tags_total() {
        use crate::finance::split::{RuleShare, SplitPart};
        let alim = OpCategory::Depense(ExpenseKind::Alimentation);
        let loisirs = OpCategory::Depense(ExpenseKind::Loisirs);
        let mut rs = rows();
        // CB CARREFOUR 120,50 € : 100 € de courses, 20,50 € de loisirs, étiquetée « Vacances ».
        rs[2].splits = vec![
            SplitPart {
                amount_cents: -10000,
                category: alim,
                custom: None,
                note: String::new(),
            },
            SplitPart {
                amount_cents: -2050,
                category: loisirs,
                custom: None,
                note: "jeu de plage".into(),
            },
        ];
        rs[2].tags = vec!["Vacances".into()];
        rs[5].tags = vec!["vacances".into(), "Pro".into()];
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rs, &[], &allowed, &Filter::default());
        let op = all.operations.iter().find(|o| o.row.id == 3).unwrap();
        assert_eq!(
            (op.category_key.as_str(), op.manual, op.split_by_rule),
            (SPLIT_KEY, true, false)
        );
        assert_eq!(op.parts[1].note, "jeu de plage");
        assert_eq!(all.expense_cents, 90000 + 12050 + 2000);
        assert_eq!(
            all.categories
                .iter()
                .find(|c| c.key == "depense:loisirs")
                .unwrap()
                .total_cents,
            -2050
        );
        // Filtrer une catégorie montre l'opération, mais ne compte que sa part.
        let f = Filter {
            categories: vec!["depense:loisirs".into()],
            ..Default::default()
        };
        let r = overview(&rs, &[], &allowed, &f);
        assert_eq!((r.total, r.expense_cents), (1, 2050));
        // Étiquettes : graphies fusionnées, total et filtre.
        assert_eq!(
            all.all_tags,
            vec!["Vacances".to_string(), "Pro".to_string()]
        );
        let v = all.tag_stats.iter().find(|t| t.tag == "Vacances").unwrap();
        assert_eq!(
            (v.count, v.expense_cents, v.total_cents),
            (2, 14050, -14050)
        );
        let f = Filter {
            tags: vec!["VACANCES".into(), "pro".into()],
            ..Default::default()
        };
        let r = overview(&rs, &[], &allowed, &f);
        assert_eq!((r.total, r.operations[0].row.id), (1, 6));
        assert_eq!(
            r.tag_stats.len(),
            2,
            "les totaux ignorent le filtre d'étiquettes"
        );
        let f = Filter {
            text: "plage".into(),
            ..Default::default()
        };
        assert_eq!(overview(&rs, &[], &allowed, &f).total, 1);

        // Règle à parts : 25 % loisirs, le reste en courses.
        let mut rule = Rule::contains("CB TRUC", alim);
        rule.shares = vec![RuleShare {
            category: loisirs,
            custom: None,
            percent: Some(25.0),
            amount_cents: None,
        }];
        let r = overview(
            &rows(),
            std::slice::from_ref(&rule),
            &allowed,
            &Filter::default(),
        );
        let op = r.operations.iter().find(|o| o.row.id == 6).unwrap();
        assert!(op.split_by_rule && !op.manual);
        assert_eq!(
            op.parts.iter().map(|p| p.amount_cents).collect::<Vec<_>>(),
            vec![-500, -1500]
        );
        let p = rule_preview(&rows(), &[], None, &rule, false);
        assert_eq!(
            (p.matched, p.other_rule, p.samples[0].after_key.as_str()),
            (1, 0, SPLIT_KEY)
        );
    }

    #[test]
    fn rule_preview_counts_changes_and_manual_ops() {
        use crate::finance::categorize::MatchKind;
        let mut rs = rows();
        rs[2].category = Some(OpCategory::Depense(ExpenseKind::Loisirs)); // CB CARREFOUR à la main
        rs.push(row(8, 1, "2026-11-03", "CB CARREFOUR MARKET", -3000));
        rs.push(row(9, 1, "2026-11-04", "CB MARCHE CARREFOUR", -1000));
        let r = Rule {
            kind: MatchKind::CommencePar,
            ..Rule::contains(
                "cb carrefour",
                OpCategory::Depense(ExpenseKind::Alimentation),
            )
        };
        let p = rule_preview(&rs, &[], None, &r, false);
        assert_eq!(p.matched, 2);
        assert_eq!(p.manual, 1);
        assert_eq!(p.samples[0].id, 8);
        assert_eq!(p.samples[0].after_key, "depense:alimentation");
        assert_eq!(p.total_cents, -15050);
        let p = rule_preview(&rs, &[], None, &r, true);
        assert_eq!(p.manual, 0);
        assert_eq!(manual_ids_matching(&rs, &r), vec![3]);
        // Remplacement : pas de doublon de même cible.
        let rules = with_rule(
            &[r.clone()],
            None,
            &Rule {
                category: OpCategory::Epargne,
                ..r.clone()
            },
        );
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].category, OpCategory::Epargne);
    }
}
