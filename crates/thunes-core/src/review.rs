//! Categorisation that learns: "À revoir" (to review) inbox of new transactions,
//! and rules suggested when the same label is recategorised several times.
//!
//! - **À revoir**: transactions that arrived since the feature was enabled (sync
//!   or import), from the last 45 days, neither categorised by hand nor
//!   validated. A history imported in one go therefore doesn't land there whole.
//! - **Suggested rule**: as soon as 2 transactions with the same label prefix
//!   (or the same payee), in the same direction, are categorised by hand into
//!   the same category, and the current rules don't categorise them that way.
//!   A dismissed suggestion doesn't come back.

use std::collections::{BTreeMap, HashSet};

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{
    Categorizer, MatchKind, OpCategory, Rule, RuleDirection, RuleMatcher, normalize,
};
use crate::ledger::{LedgerOp, category_key};
use crate::model::Cents;
use crate::store::OperationRow;

/// Maximum age of a "new" transaction.
pub const REVIEW_DAYS: u64 = 45;
/// Identical recategorisations before suggesting a rule.
pub const LEARN_AFTER: usize = 2;

/// State kept in the vault (`ops_review` setting).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewState {
    /// Transactions with a higher identifier are "new".
    pub since_id: i64,
    /// New transactions already validated.
    #[serde(default)]
    pub reviewed: Vec<i64>,
    /// Dismissed rule suggestions (key of [`RuleSuggestion`]).
    #[serde(default)]
    pub dismissed: Vec<String>,
}

/// Rule suggested from manual recategorisations.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleSuggestion {
    /// Identifies the suggestion (to dismiss it once and for all).
    pub key: String,
    pub rule: Rule,
    pub category_key: String,
    /// Transactions categorised this way by hand.
    pub count: usize,
    /// Transactions the rule would categorise (all periods).
    pub matching: usize,
    /// Example labels.
    pub examples: Vec<String>,
    /// Identifiers of the transactions categorised by hand (for the screen).
    pub ids: Vec<i64>,
}

/// Contents of the "À revoir" inbox.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Review {
    /// New transactions to validate, uncategorised first, then most recent.
    pub operations: Vec<LedgerOp>,
    pub total: usize,
    /// Of which without a recognised category.
    pub unknown: usize,
    pub suggestions: Vec<RuleSuggestion>,
}

/// Pattern suggested for a rule: the first words before the first word
/// containing a digit ("PRLV FREE MOBILE" in "PRLV FREE MOBILE 0612"),
/// otherwise the longest run of words without digits. Same logic as the screen.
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
        return (lead, MatchKind::StartsWith);
    }
    let best = runs
        .iter()
        .map(join)
        .max_by_key(|s| s.len())
        .unwrap_or_default();
    (
        if best.is_empty() { upper } else { best },
        MatchKind::Contains,
    )
}

/// The text the pattern is taken from: the payee if given, otherwise the label.
fn source_text(r: &OperationRow) -> &str {
    r.counterparty
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(&r.label)
}

fn direction_of(amount: Cents) -> RuleDirection {
    if amount < 0 {
        RuleDirection::Debit
    } else {
        RuleDirection::Credit
    }
}

/// Rules to suggest from the categories chosen by hand.
pub fn rule_suggestions(
    rows: &[OperationRow],
    rules: &[Rule],
    dismissed: &[String],
) -> Vec<RuleSuggestion> {
    let dismissed: HashSet<&str> = dismissed.iter().map(String::as_str).collect();
    let categorizer = Categorizer::new(rules);
    // (normalised pattern, direction) → category → transactions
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
        // A clear majority category, chosen at least twice.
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
            direction: Some(direction_of(ops[0].amount_cents)),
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
        // Already covered: the current rules categorise these transactions that way.
        let covered = ops.iter().all(|r| {
            let mut o = as_op(r);
            o.category = None;
            categorizer.by_operation(&o) == category
        });
        if covered {
            continue;
        }
        // The pattern must match the recategorised transactions.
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
        exceptional: false,
    }
}

/// Start of the new-transactions window.
pub fn cutoff(today: NaiveDate) -> NaiveDate {
    today - Days::new(REVIEW_DAYS)
}

/// The "À revoir" inbox: `cats` = category of each row (same order as `rows`),
/// `allowed` = accounts in scope.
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
                && **c != OpCategory::Internal
                && !reviewed.contains(&r.id)
                && allowed.contains(&r.account_id)
        })
        .collect();
    pending.sort_by(|a, b| {
        (*b.1 == OpCategory::Unknown)
            .cmp(&(*a.1 == OpCategory::Unknown))
            .then(b.0.date.cmp(&a.0.date))
            .then(b.0.id.cmp(&a.0.id))
    });
    Review {
        total: pending.len(),
        unknown: pending
            .iter()
            .filter(|(_, c)| **c == OpCategory::Unknown)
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
                refund: r.amount_cents > 0 && matches!(c, OpCategory::Expense(_)),
                contribution_from: None,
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
            exceptional: false,
        }
    }

    #[test]
    fn pattern_is_the_leading_words() {
        assert_eq!(
            suggest_pattern("PRLV FREE MOBILE 0612345"),
            ("PRLV FREE MOBILE".into(), MatchKind::StartsWith)
        );
        assert_eq!(
            suggest_pattern("CB 12/11 BOULANGERIE PAUL"),
            ("BOULANGERIE PAUL".into(), MatchKind::Contains)
        );
    }

    #[test]
    fn suggests_a_rule_after_two_identical_reclassifications() {
        let phone = Some(OpCategory::Expense(ExpenseKind::Subscriptions));
        let mut rows = vec![
            row(1, "2026-10-04", "PRLV FREE MOBILE 1026", -1_999, phone),
            row(2, "2026-11-04", "PRLV FREE MOBILE 1126", -1_999, None),
        ];
        // Only once: nothing yet.
        assert!(rule_suggestions(&rows, &[], &[]).is_empty());
        rows[1].category = phone;
        rows.push(row(3, "2026-12-04", "PRLV FREE MOBILE 1226", -1_999, None));
        let s = rule_suggestions(&rows, &[], &[]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].rule.pattern, "PRLV FREE MOBILE");
        assert_eq!(s[0].rule.kind, MatchKind::StartsWith);
        assert_eq!(s[0].rule.direction, Some(RuleDirection::Debit));
        assert_eq!((s[0].count, s[0].matching), (2, 3));
        // Dismissed: doesn't come back. Already covered by a rule: neither.
        assert!(rule_suggestions(&rows, &[], &[s[0].key.clone()]).is_empty());
        assert!(rule_suggestions(&rows, &[s[0].rule.clone()], &[]).is_empty());
    }

    #[test]
    fn no_suggestion_when_choices_disagree() {
        let a = Some(OpCategory::Expense(ExpenseKind::Shopping));
        let b = Some(OpCategory::Expense(ExpenseKind::Leisure));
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
                Some(OpCategory::Expense(ExpenseKind::Groceries)),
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
        // Uncategorised first; not categorised by hand, not old, not from before, not validated.
        assert_eq!(ids, vec![5, 6]);
        assert_eq!((r.total, r.unknown), (2, 1));
    }
}
