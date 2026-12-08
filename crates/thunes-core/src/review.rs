//! Classement qui apprend : boîte « À revoir » des nouvelles opérations, et
//! règles proposées quand on reclasse plusieurs fois le même libellé.
//!
//! - **À revoir** : opérations arrivées depuis la mise en service (synchro ou
//!   import), des 45 derniers jours, ni classées à la main ni validées. Un
//!   historique importé d'un coup n'y entre donc pas en entier.
//! - **Règle proposée** : dès 2 opérations au même début de libellé (ou au même
//!   bénéficiaire), de même sens, classées à la main dans la même catégorie, et
//!   que les règles actuelles ne classent pas ainsi. Une proposition refusée ne
//!   revient pas.

use std::collections::{BTreeMap, HashSet};

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{
    Categorizer, MatchKind, OpCategory, Rule, RuleMatcher, RuleSens, normalize,
};
use crate::ledger::{LedgerOp, category_key};
use crate::model::Cents;
use crate::store::OperationRow;

/// Âge maximal d'une opération « nouvelle ».
pub const REVIEW_DAYS: u64 = 45;
/// Reclassements identiques avant de proposer une règle.
pub const LEARN_AFTER: usize = 2;

/// État gardé dans le coffre (réglage `ops_review`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewState {
    /// Les opérations d'identifiant supérieur sont « nouvelles ».
    pub since_id: i64,
    /// Nouvelles opérations déjà validées.
    #[serde(default)]
    pub reviewed: Vec<i64>,
    /// Propositions de règle refusées (clé de [`RuleSuggestion`]).
    #[serde(default)]
    pub dismissed: Vec<String>,
}

/// Règle proposée d'après des reclassements à la main.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleSuggestion {
    /// Identifie la proposition (pour la refuser une fois pour toutes).
    pub key: String,
    pub rule: Rule,
    pub category_key: String,
    /// Opérations classées à la main ainsi.
    pub count: usize,
    /// Opérations que la règle classerait (toutes périodes).
    pub matching: usize,
    /// Exemples de libellés.
    pub examples: Vec<String>,
    /// Identifiants des opérations classées à la main (pour l'écran).
    pub ids: Vec<i64>,
}

/// Contenu de la boîte « À revoir ».
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Review {
    /// Nouvelles opérations à valider, non classées d'abord, puis les plus récentes.
    pub operations: Vec<LedgerOp>,
    pub total: usize,
    /// Dont sans catégorie reconnue.
    pub unknown: usize,
    pub suggestions: Vec<RuleSuggestion>,
}

/// Motif proposé pour une règle : les premiers mots avant le premier mot
/// contenant un chiffre (« PRLV FREE MOBILE » dans « PRLV FREE MOBILE 0612 »),
/// sinon le plus long groupe de mots sans chiffre. Même logique que l'écran.
pub fn suggest_pattern(label: &str) -> (String, MatchKind) {
    let upper = label.trim().to_uppercase();
    let mut runs: Vec<Vec<&str>> = vec![vec![]];
    for w in upper.split_whitespace() {
        if w.chars().any(|c| c.is_ascii_digit()) {
            runs.push(vec![]);
        } else if let Some(r) = runs.last_mut() {
            r.push(w);
        }
    }
    let join = |r: &Vec<&str>| r.iter().take(3).copied().collect::<Vec<_>>().join(" ");
    let lead = join(&runs[0]);
    if lead.chars().count() >= 3 {
        return (lead, MatchKind::CommencePar);
    }
    let best = runs
        .iter()
        .map(join)
        .max_by_key(|s| s.len())
        .unwrap_or_default();
    (
        if best.is_empty() { upper } else { best },
        MatchKind::Contient,
    )
}

/// Le texte dont on tire le motif : le bénéficiaire s'il est donné, sinon le libellé.
fn source_text(r: &OperationRow) -> &str {
    r.counterparty
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(&r.label)
}

fn sens_of(amount: Cents) -> RuleSens {
    if amount < 0 {
        RuleSens::Debit
    } else {
        RuleSens::Credit
    }
}

/// Règles à proposer d'après les catégories choisies à la main.
pub fn rule_suggestions(
    rows: &[OperationRow],
    rules: &[Rule],
    dismissed: &[String],
) -> Vec<RuleSuggestion> {
    let dismissed: HashSet<&str> = dismissed.iter().map(String::as_str).collect();
    let categorizer = Categorizer::new(rules);
    // (motif normalisé, sens) → catégorie → opérations
    let mut groups: BTreeMap<(String, bool), BTreeMap<String, Vec<&OperationRow>>> =
        BTreeMap::new();
    let mut kinds: BTreeMap<(String, bool), (String, MatchKind)> = BTreeMap::new();
    for r in rows {
        let Some(c) = r.category else { continue };
        if r.amount_cents == 0 {
            continue;
        }
        let (pattern, kind) = suggest_pattern(source_text(r));
        let norm = normalize(&pattern);
        if norm.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            continue;
        }
        let k = (norm, r.amount_cents < 0);
        kinds.entry(k.clone()).or_insert((pattern, kind));
        groups
            .entry(k)
            .or_default()
            .entry(category_key(&c))
            .or_default()
            .push(r);
    }
    let mut out = vec![];
    for (k, by_cat) in groups {
        // Une catégorie nettement majoritaire, choisie au moins deux fois.
        let total: usize = by_cat.values().map(Vec::len).sum();
        let Some((cat_key, ops)) = by_cat.iter().max_by_key(|(_, v)| v.len()) else {
            continue;
        };
        if ops.len() < LEARN_AFTER || ops.len() * 2 <= total {
            continue;
        }
        let Some(category) = ops[0].category else {
            continue;
        };
        let (pattern, kind) = kinds[&k].clone();
        let rule = Rule {
            kind,
            sens: Some(sens_of(ops[0].amount_cents)),
            ..Rule::contains(&pattern, category)
        };
        let key = format!(
            "{}|{}|{}",
            if k.1 { "debit" } else { "credit" },
            k.0,
            cat_key
        );
        if dismissed.contains(key.as_str()) {
            continue;
        }
        // Déjà couvert : les règles actuelles classent ces opérations ainsi.
        let covered = ops.iter().all(|r| {
            let mut o = as_op(r);
            o.category = None;
            categorizer.by_operation(&o) == category
        });
        if covered {
            continue;
        }
        // Le motif doit retrouver les opérations reclassées.
        let matcher = RuleMatcher::new(&rule);
        let hits = |r: &OperationRow| {
            matcher.matches(
                &r.label,
                r.counterparty.as_deref(),
                r.amount_cents,
                r.account_id,
            )
        };
        if !ops.iter().all(|r| hits(r)) {
            continue;
        }
        let matching = rows.iter().filter(|r| hits(r)).count();
        let mut examples: Vec<String> = ops.iter().map(|r| r.label.trim().to_owned()).collect();
        examples.dedup();
        examples.truncate(3);
        out.push(RuleSuggestion {
            key,
            rule,
            category_key: cat_key.clone(),
            count: ops.len(),
            matching,
            examples,
            ids: ops.iter().map(|r| r.id).collect(),
        });
    }
    out.sort_by_key(|s| (std::cmp::Reverse(s.count), s.key.clone()));
    out
}

fn as_op(r: &OperationRow) -> crate::finance::categorize::Operation {
    crate::finance::categorize::Operation {
        account_id: r.account_id,
        date: r.date,
        label: r.label.clone(),
        counterparty: r.counterparty.clone(),
        amount_cents: r.amount_cents,
        category: r.category,
        splits: vec![],
        split: None,
    }
}

/// Début de la fenêtre des nouvelles opérations.
pub fn cutoff(today: NaiveDate) -> NaiveDate {
    today - Days::new(REVIEW_DAYS)
}

/// La boîte « À revoir » : `cats` = catégorie de chaque ligne (même ordre que `rows`),
/// `allowed` = comptes du périmètre.
pub fn review(
    rows: &[OperationRow],
    cats: &[OpCategory],
    rules: &[Rule],
    state: &ReviewState,
    allowed: &HashSet<i64>,
    today: NaiveDate,
    limit: usize,
) -> Review {
    let reviewed: HashSet<i64> = state.reviewed.iter().copied().collect();
    let from = cutoff(today);
    let mut pending: Vec<(&OperationRow, &OpCategory)> = rows
        .iter()
        .zip(cats)
        .filter(|(r, c)| {
            r.id > state.since_id
                && r.date >= from
                && r.category.is_none()
                && r.splits.is_empty()
                && **c != OpCategory::Interne
                && !reviewed.contains(&r.id)
                && allowed.contains(&r.account_id)
        })
        .collect();
    pending.sort_by(|a, b| {
        (*b.1 == OpCategory::Inconnu)
            .cmp(&(*a.1 == OpCategory::Inconnu))
            .then(b.0.date.cmp(&a.0.date))
            .then(b.0.id.cmp(&a.0.id))
    });
    Review {
        total: pending.len(),
        unknown: pending
            .iter()
            .filter(|(_, c)| **c == OpCategory::Inconnu)
            .count(),
        operations: pending
            .iter()
            .take(limit)
            .map(|(r, c)| LedgerOp {
                row: (*r).clone(),
                category_key: category_key(c),
                manual: false,
                parts: vec![],
                split_by_rule: false,
                rule_index: None,
                refund: r.amount_cents > 0 && matches!(c, OpCategory::Depense(_)),
            })
            .collect(),
        suggestions: rule_suggestions(rows, rules, &state.dismissed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::profile::ExpenseKind;

    fn row(
        id: i64,
        date: &str,
        label: &str,
        amount: Cents,
        cat: Option<OpCategory>,
    ) -> OperationRow {
        OperationRow {
            id,
            account_id: 1,
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            value_date: None,
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
            source: "banque".into(),
            category: cat,
            custom: None,
            note: String::new(),
            splits: vec![],
            tags: vec![],
            native: None,
        }
    }

    #[test]
    fn pattern_is_the_leading_words() {
        assert_eq!(
            suggest_pattern("PRLV FREE MOBILE 0612345"),
            ("PRLV FREE MOBILE".into(), MatchKind::CommencePar)
        );
        assert_eq!(
            suggest_pattern("CB 12/11 BOULANGERIE PAUL"),
            ("BOULANGERIE PAUL".into(), MatchKind::Contient)
        );
    }

    #[test]
    fn suggests_a_rule_after_two_identical_reclassifications() {
        let tel = Some(OpCategory::Depense(ExpenseKind::Abonnements));
        let mut rows = vec![
            row(1, "2026-10-04", "PRLV FREE MOBILE 1026", -1_999, tel),
            row(2, "2026-11-04", "PRLV FREE MOBILE 1126", -1_999, None),
        ];
        // Une seule fois : rien encore.
        assert!(rule_suggestions(&rows, &[], &[]).is_empty());
        rows[1].category = tel;
        rows.push(row(3, "2026-12-04", "PRLV FREE MOBILE 1226", -1_999, None));
        let s = rule_suggestions(&rows, &[], &[]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].rule.pattern, "PRLV FREE MOBILE");
        assert_eq!(s[0].rule.kind, MatchKind::CommencePar);
        assert_eq!(s[0].rule.sens, Some(RuleSens::Debit));
        assert_eq!((s[0].count, s[0].matching), (2, 3));
        // Refusée : ne revient pas. Déjà couverte par une règle : non plus.
        assert!(rule_suggestions(&rows, &[], &[s[0].key.clone()]).is_empty());
        assert!(rule_suggestions(&rows, &[s[0].rule.clone()], &[]).is_empty());
    }

    #[test]
    fn no_suggestion_when_choices_disagree() {
        let a = Some(OpCategory::Depense(ExpenseKind::Shopping));
        let b = Some(OpCategory::Depense(ExpenseKind::Loisirs));
        let rows = vec![
            row(1, "2026-10-04", "CB AMAZON 1", -1_000, a),
            row(2, "2026-10-05", "CB AMAZON 2", -1_000, b),
            row(3, "2026-10-06", "CB AMAZON 3", -1_000, a),
            row(4, "2026-10-07", "CB AMAZON 4", -1_000, b),
        ];
        assert!(rule_suggestions(&rows, &[], &[]).is_empty());
    }

    #[test]
    fn review_box_holds_recent_new_operations() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let rows = vec![
            row(5, "2026-12-04", "CB TRUC INCONNU", -1_000, None),
            row(6, "2026-12-03", "CB CARREFOUR", -5_000, None),
            row(
                7,
                "2026-12-02",
                "CB LIDL",
                -2_000,
                Some(OpCategory::Depense(ExpenseKind::Alimentation)),
            ),
            row(8, "2026-09-01", "CB LIDL", -2_000, None),
            row(3, "2026-12-01", "CB LIDL", -2_000, None),
            row(9, "2026-12-01", "CB MONOP", -2_000, None),
        ];
        let cats = crate::ledger::categorize_all(&rows, &[]);
        let state = ReviewState {
            since_id: 4,
            reviewed: vec![9],
            dismissed: vec![],
        };
        let r = review(&rows, &cats, &[], &state, &HashSet::from([1]), today, 50);
        let ids: Vec<i64> = r.operations.iter().map(|o| o.row.id).collect();
        // Non classée d'abord ; ni classée à la main, ni ancienne, ni d'avant, ni validée.
        assert_eq!(ids, vec![5, 6]);
        assert_eq!((r.total, r.unknown), (2, 1));
    }
}
