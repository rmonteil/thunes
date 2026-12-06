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

use crate::finance::categorize::{Categorizer, OpCategory, Operation, Rule, label_stem, normalize, rule_matches};
use crate::finance::profile::{ExpenseKind, IncomeKind};
use crate::model::Cents;
use crate::store::OperationRow;

/// Clé texte stable d'une catégorie : « depense:alimentation », « epargne »…
pub fn category_key(c: &OpCategory) -> String {
    let kind = |v: serde_json::Value| v.as_str().unwrap_or("autre").to_owned();
    match c {
        OpCategory::Revenu(k) => format!("revenu:{}", kind(serde_json::to_value(k).unwrap_or_default())),
        OpCategory::Depense(k) => format!("depense:{}", kind(serde_json::to_value(k).unwrap_or_default())),
        OpCategory::Epargne => "epargne".into(),
        OpCategory::Interne => "interne".into(),
        OpCategory::Inconnu => "inconnu".into(),
    }
}

/// Inverse de [`category_key`].
pub fn parse_category_key(key: &str) -> Option<OpCategory> {
    let quoted = |s: &str| serde_json::Value::String(s.to_owned());
    match key.split_once(':') {
        Some(("revenu", k)) => serde_json::from_value::<IncomeKind>(quoted(k)).ok().map(OpCategory::Revenu),
        Some(("depense", k)) => serde_json::from_value::<ExpenseKind>(quoted(k)).ok().map(OpCategory::Depense),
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
    pub sort: Sort,
    pub offset: usize,
    /// Nombre de lignes renvoyées (défaut 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerOp {
    #[serde(flatten)]
    pub row: OperationRow,
    /// Catégorie retenue (manuelle, règle ou détection).
    pub category_key: String,
    /// Choisie à la main.
    pub manual: bool,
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
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn months_between(a: NaiveDate, b: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut m = NaiveDate::from_ymd_opt(a.year(), a.month(), 1).expect("date valide");
    while m <= b {
        out.push(month_key(m));
        m = m.checked_add_months(chrono::Months::new(1)).expect("date valide");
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

/// Catégorise toutes les opérations (règles, catégories manuelles, virements
/// internes détectés entre les comptes) : une catégorie par ligne.
pub fn categorize_all(rows: &[OperationRow], rules: &[Rule]) -> Vec<OpCategory> {
    let ops: Vec<Operation> = rows.iter().map(as_operation).collect();
    Categorizer::new(rules).categorize(&ops)
}

/// Construit la vue filtrée.
///
/// `weights` : comptes du périmètre choisi (personnes, catégories d'actifs) et
/// part de chacun. La liste montre les opérations entières ; les totaux, moyennes
/// et catégories sont comptés à hauteur de la quote-part (compte joint à 50 %
/// pour une personne), comme les indicateurs.
pub fn overview(rows: &[OperationRow], rules: &[Rule], weights: &HashMap<i64, f64>, f: &Filter) -> Overview {
    let allowed: HashSet<i64> = weights.iter().filter(|(_, w)| **w > 0.0).map(|(id, _)| *id).collect();
    let part = |r: &OperationRow, cents: Cents| -> Cents {
        let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
        if w >= 1.0 { cents } else { (cents as f64 * w).round() as Cents }
    };
    let cats = categorize_all(rows, rules);
    let text = normalize(f.text.trim());
    let wanted: HashSet<&str> = f.categories.iter().map(String::as_str).collect();
    let accounts: HashSet<i64> = f.accounts.iter().copied().collect();

    // Couverture : sur tout l'historique du périmètre, indépendamment des autres filtres.
    let mut cov: BTreeMap<i64, (NaiveDate, NaiveDate, usize, usize, HashSet<String>)> = BTreeMap::new();
    for r in rows.iter().filter(|r| allowed.contains(&r.account_id)) {
        let e = cov.entry(r.account_id).or_insert((r.date, r.date, 0, 0, HashSet::new()));
        e.0 = e.0.min(r.date);
        e.1 = e.1.max(r.date);
        if r.source == "banque" {
            e.2 += 1;
        } else {
            e.3 += 1;
        }
        e.4.insert(month_key(r.date));
    }
    let coverage = cov
        .into_iter()
        .map(|(account_id, (first, last, from_bank, from_import, months))| Coverage {
            account_id,
            first,
            last,
            count: from_bank + from_import,
            from_bank,
            from_import,
            gaps: months_between(first, last).into_iter().filter(|m| !months.contains(m)).collect(),
        })
        .collect();

    let mut selected: Vec<(&OperationRow, &OpCategory)> = rows
        .iter()
        .zip(&cats)
        .filter(|(r, c)| {
            allowed.contains(&r.account_id)
                && (accounts.is_empty() || accounts.contains(&r.account_id))
                && (f.include_internal || **c != OpCategory::Interne || wanted.contains("interne"))
                && (wanted.is_empty() || wanted.contains(category_key(c).as_str()))
                && (!f.uncategorized || **c == OpCategory::Inconnu)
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
                    || r.counterparty.as_deref().is_some_and(|c| normalize(c).contains(&text))
                    || normalize(&r.note).contains(&text))
        })
        .collect();

    let mut o = Overview { coverage, ..Default::default() };
    o.total = selected.len();
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    let mut by_cat: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut by_cp: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut unknown_expense: Cents = 0;
    for (r, c) in &selected {
        let (inc, exp, sav) = flows(c, part(r, r.amount_cents));
        o.income_cents += inc;
        o.expense_cents += exp;
        o.savings_cents += sav;
        if matches!(c, OpCategory::Inconnu) {
            unknown_expense += exp;
        }
        let m = months.entry(month_key(r.date)).or_insert_with(|| MonthStat { month: month_key(r.date), ..Default::default() });
        m.income_cents += inc;
        m.expense_cents += exp;
        m.savings_cents += sav;
        let key = category_key(c);
        if exp != 0 {
            *m.by_category.entry(key.clone()).or_default() += exp;
        }
        let e = by_cat.entry(key).or_default();
        e.0 += part(r, r.amount_cents);
        e.1 += 1;
        if r.amount_cents < 0 && !matches!(c, OpCategory::Interne) {
            let name = r
                .counterparty
                .clone()
                .filter(|c| !c.trim().is_empty())
                .map(|c| normalize(&c))
                .unwrap_or_else(|| label_stem(&r.label));
            if !name.is_empty() {
                let e = by_cp.entry(name).or_default();
                e.0 += part(r, r.amount_cents);
                e.1 += 1;
            }
        }
    }
    o.first = selected.iter().map(|(r, _)| r.date).min();
    o.last = selected.iter().map(|(r, _)| r.date).max();
    // Mois sans opération affichés à zéro pour que les graphiques ne mentent pas.
    if let (Some(a), Some(b)) = (o.first, o.last) {
        for m in months_between(a, b) {
            months.entry(m.clone()).or_insert_with(|| MonthStat { month: m, ..Default::default() });
        }
    }
    let n = months.len().max(1) as i64;
    o.avg_income_cents = o.income_cents / n;
    o.avg_expense_cents = o.expense_cents / n;
    o.months = months.into_values().collect();
    o.unknown_share = if o.expense_cents > 0 { unknown_expense as f64 / o.expense_cents as f64 } else { 0.0 };

    let mut categories: Vec<CategoryStat> = by_cat
        .into_iter()
        .map(|(key, (total, count))| CategoryStat { key, total_cents: total, count, monthly_cents: -total / n })
        .collect();
    categories.sort_by_key(|c| (c.total_cents, c.key.clone()));
    o.categories = categories;
    let mut cps: Vec<CounterpartyStat> = by_cp
        .into_iter()
        .map(|(label, (total, count))| CounterpartyStat { label, total_cents: total, count })
        .collect();
    cps.sort_by_key(|c| (c.total_cents, c.label.clone()));
    cps.truncate(10);
    o.top_counterparties = cps;

    let to_op = |(r, c): &(&OperationRow, &OpCategory)| LedgerOp {
        row: (*r).clone(),
        category_key: category_key(c),
        manual: r.category.is_some(),
    };
    let mut largest: Vec<&(&OperationRow, &OpCategory)> = selected
        .iter()
        .filter(|(r, c)| r.amount_cents < 0 && !matches!(c, OpCategory::Interne | OpCategory::Epargne))
        .collect();
    largest.sort_by_key(|(r, _)| r.amount_cents);
    o.largest_expenses = largest.into_iter().take(5).map(to_op).collect();

    match f.sort {
        Sort::DateDesc => selected.sort_by(|a, b| b.0.date.cmp(&a.0.date).then(b.0.id.cmp(&a.0.id))),
        Sort::DateAsc => selected.sort_by(|a, b| a.0.date.cmp(&b.0.date).then(a.0.id.cmp(&b.0.id))),
        Sort::MontantAsc => selected.sort_by_key(|(r, _)| (r.amount_cents, r.id)),
        Sort::MontantDesc => selected.sort_by_key(|(r, _)| (std::cmp::Reverse(r.amount_cents), r.id)),
    }
    let limit = f.limit.unwrap_or(200).min(5_000);
    o.operations = selected.iter().skip(f.offset).take(limit).map(to_op).collect();
    o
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
    }
}

/// Identifiants des opérations classées à la main que la règle viserait.
pub fn manual_ids_matching(rows: &[OperationRow], rule: &Rule) -> Vec<i64> {
    rows.iter()
        .filter(|r| r.category.is_some() && rule_matches(rule, &as_operation(r)))
        .map(|r| r.id)
        .collect()
}

/// Ce que changerait la règle `rule` (nouvelle, ou à la place de celle d'indice `index`).
/// `reclassify` : les opérations classées à la main repassent aussi sur la règle.
pub fn rule_preview(rows: &[OperationRow], rules: &[Rule], index: Option<usize>, rule: &Rule, reclassify: bool) -> RulePreview {
    let before = categorize_all(rows, rules);
    let next = with_rule(rules, index, rule);
    let after_rows: Vec<OperationRow>;
    let rows_after: &[OperationRow] = if reclassify {
        after_rows = rows
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if rule_matches(rule, &as_operation(&r)) {
                    r.category = None;
                }
                r
            })
            .collect();
        &after_rows
    } else {
        rows
    };
    let after = categorize_all(rows_after, &next);
    let mut p = RulePreview::default();
    let mut idx: Vec<usize> = (0..rows.len()).filter(|&i| rule_matches(rule, &as_operation(&rows[i]))).collect();
    idx.sort_by(|&a, &b| rows[b].date.cmp(&rows[a].date).then(rows[b].id.cmp(&rows[a].id)));
    for &i in &idx {
        let r = &rows[i];
        let manual = r.category.is_some() && !reclassify;
        p.matched += 1;
        p.total_cents += r.amount_cents;
        p.first = Some(p.first.map_or(r.date, |d| d.min(r.date)));
        p.last = Some(p.last.map_or(r.date, |d| d.max(r.date)));
        if before[i] != after[i] {
            p.changed += 1;
        }
        if manual {
            p.manual += 1;
        } else if after[i] != rule.category && after[i] != OpCategory::Interne {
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
                before_key: category_key(&before[i]),
                after_key: category_key(&after[i]),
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
            note: String::new(),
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
        assert_eq!(category_key(&OpCategory::Depense(ExpenseKind::CreditImmo)), "depense:credit_immo");
        assert_eq!(parse_category_key("depense:nimporte"), None);
    }

    #[test]
    fn stats_filters_and_pages() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rows(), &[], &allowed, &Filter::default());
        // Le virement entre comptes 1 et 2 est neutre et masqué ; le compte 3 est hors périmètre.
        assert_eq!(all.total, 4);
        assert_eq!(all.income_cents, 300000);
        assert_eq!(all.expense_cents, 90000 + 12050 + 2000);
        assert_eq!(all.months.iter().map(|m| m.month.as_str()).collect::<Vec<_>>(), ["2026-09", "2026-10", "2026-11", "2026-12"]);
        assert_eq!(all.avg_expense_cents, (90000 + 12050 + 2000) / 4);
        assert_eq!(all.coverage.len(), 2);
        assert_eq!(all.coverage[0].gaps, ["2026-11"]);
        assert_eq!(all.largest_expenses[0].row.id, 2);
        assert!((all.unknown_share - 2000.0 / 104050.0).abs() < 1e-9);

        let f = Filter { include_internal: true, ..Default::default() };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 6);

        let f = Filter { text: "carréfour".into(), ..Default::default() };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!(r.total, 1);
        assert_eq!(r.operations[0].category_key, "depense:alimentation");

        let f = Filter { categories: vec!["inconnu".into()], ..Default::default() };
        assert_eq!(overview(&rows(), &[], &allowed, &f).operations[0].row.id, 6);

        let f = Filter { min_cents: Some(50000), direction: Direction::Debits, ..Default::default() };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 1);

        let f = Filter { from: Some(d("2026-10-01")), to: Some(d("2026-10-31")), sort: Sort::MontantAsc, limit: Some(1), offset: 1, ..Default::default() };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!((r.total, r.operations[0].row.id), (2, 3));
    }

    #[test]
    fn manual_category_wins() {
        let mut rs = rows();
        rs[5].category = Some(OpCategory::Depense(ExpenseKind::Loisirs));
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let r = overview(&rs, &[], &allowed, &Filter { categories: vec!["depense:loisirs".into()], ..Default::default() });
        assert_eq!(r.total, 1);
        assert!(r.operations[0].manual);
        assert_eq!(r.unknown_share, 0.0);
    }

    #[test]
    fn rule_preview_counts_changes_and_manual_ops() {
        use crate::finance::categorize::MatchKind;
        let mut rs = rows();
        rs[2].category = Some(OpCategory::Depense(ExpenseKind::Loisirs)); // CB CARREFOUR à la main
        rs.push(row(8, 1, "2026-11-03", "CB CARREFOUR MARKET", -3000));
        rs.push(row(9, 1, "2026-11-04", "CB MARCHE CARREFOUR", -1000));
        let r = Rule { kind: MatchKind::CommencePar, ..Rule::contains("cb carrefour", OpCategory::Depense(ExpenseKind::Alimentation)) };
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
        let rules = with_rule(&[r.clone()], None, &Rule { category: OpCategory::Epargne, ..r.clone() });
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].category, OpCategory::Epargne);
    }
}
