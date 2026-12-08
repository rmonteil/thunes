//! Where the money goes: income → spending and savings over a period, shaped
//! for a sankey diagram (Budget › Bilan du mois).
//!
//! No new computation: amounts come from the operations engine
//! (`ledger::overview`), the same figures as Budget › Vue d'ensemble and the
//! monthly recap. This module only groups them into a few readable flows and
//! balances the diagram (what is left over, or what was drawn from savings).

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::Serialize;

use crate::finance::categorize::Rule;
use crate::ledger::{self, Filter};
use crate::model::Cents;
use crate::recap::key_label;
use crate::store::OperationRow;

/// Expense categories shown one by one; the rest goes to "Autres dépenses".
pub const MAX_EXPENSE_NODES: usize = 7;
/// Income categories shown one by one; the rest goes to "Autres revenus".
pub const MAX_INCOME_NODES: usize = 4;
/// Destinations quoted in the "sur 100 € gagnés" sentence.
pub const SENTENCE_ITEMS: usize = 3;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Where the money comes from (left).
    In,
    /// Where it goes (right).
    Out,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// A single category (`keys` holds its key).
    Category,
    /// Smaller income categories grouped together.
    OtherIncome,
    /// Smaller expense categories grouped together.
    OtherExpenses,
    /// Money moved to savings and investments (net of withdrawals).
    Savings,
    /// Money taken back from savings and investments (net).
    Withdrawn,
    /// Income left over on the current accounts.
    Left,
    /// Spending beyond income, paid from the current accounts' balance.
    Deficit,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Node {
    pub side: Side,
    pub kind: NodeKind,
    /// Category keys behind the node ("depense:alimentation"), for the
    /// transactions list. Empty for left-over / deficit.
    pub keys: Vec<String>,
    /// Positive amount (scope share).
    pub amount_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CashFlow {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Net amount moved to savings (negative: net withdrawals).
    pub savings_cents: Cents,
    /// Sources first (largest first), then destinations (largest first;
    /// grouped buckets, savings and left-over last).
    pub nodes: Vec<Node>,
    /// « Sur 100 € gagnés : 32 € en loyer et charges, 18 € placés… », when
    /// there was income.
    pub per_hundred: Option<String>,
}

impl CashFlow {
    /// Nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Keeps the `max` largest entries and groups the rest (if more than one).
fn top_with_rest(
    mut v: Vec<(String, Cents)>,
    max: usize,
) -> (Vec<(String, Cents)>, Vec<(String, Cents)>) {
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if v.len() <= max + 1 {
        return (v, vec![]);
    }
    let rest = v.split_off(max);
    (v, rest)
}

/// Flows of a scope between two dates (inclusive).
pub fn cash_flow(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    from: NaiveDate,
    to: NaiveDate,
) -> CashFlow {
    let ov = ledger::overview(
        rows,
        rules,
        weights,
        &Filter {
            from: Some(from),
            to: Some(to),
            limit: Some(0),
            ..Default::default()
        },
    );

    // Income per category; uncategorized credits count as "autres revenus",
    // exactly like the recap.
    let mut incomes: BTreeMap<String, Cents> = ov
        .categories
        .iter()
        .filter(|c| c.key.starts_with("revenu:"))
        .map(|c| (c.key.clone(), c.total_cents))
        .collect();
    let rest = ov.income_cents - incomes.values().sum::<Cents>();
    if rest != 0 {
        *incomes.entry("revenu:autre".into()).or_default() += rest;
    }
    let incomes: Vec<(String, Cents)> = incomes.into_iter().filter(|(_, v)| *v > 0).collect();

    // Expenses per category (refunds already deducted).
    let mut expenses: BTreeMap<String, Cents> = BTreeMap::new();
    for m in &ov.months {
        for (k, v) in &m.by_category {
            *expenses.entry(k.clone()).or_default() += v;
        }
    }
    let expenses: Vec<(String, Cents)> = expenses.into_iter().filter(|(_, v)| *v > 0).collect();

    let mut nodes = vec![];
    let (top_in, rest_in) = top_with_rest(incomes, MAX_INCOME_NODES);
    for (k, v) in top_in {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Category,
            keys: vec![k],
            amount_cents: v,
        });
    }
    if !rest_in.is_empty() {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::OtherIncome,
            amount_cents: rest_in.iter().map(|x| x.1).sum(),
            keys: rest_in.into_iter().map(|x| x.0).collect(),
        });
    }
    let withdrawn = (-ov.savings_cents).max(0);
    if withdrawn > 0 {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Withdrawn,
            keys: vec!["epargne".into()],
            amount_cents: withdrawn,
        });
    }

    let (top_out, rest_out) = top_with_rest(expenses, MAX_EXPENSE_NODES);
    let spent: Cents = top_out.iter().chain(&rest_out).map(|x| x.1).sum();
    for (k, v) in top_out {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Category,
            keys: vec![k],
            amount_cents: v,
        });
    }
    if !rest_out.is_empty() {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::OtherExpenses,
            amount_cents: rest_out.iter().map(|x| x.1).sum(),
            keys: rest_out.into_iter().map(|x| x.0).collect(),
        });
    }
    let placed = ov.savings_cents.max(0);
    if placed > 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Savings,
            keys: vec!["epargne".into()],
            amount_cents: placed,
        });
    }

    // Balance both sides: what is left on the accounts, or what was missing.
    let sources: Cents = nodes
        .iter()
        .filter(|n| n.side == Side::In)
        .map(|n| n.amount_cents)
        .sum();
    let balance = sources - spent - placed;
    if balance > 0 && sources > 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Left,
            keys: vec![],
            amount_cents: balance,
        });
    } else if balance < 0 {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Deficit,
            keys: vec![],
            amount_cents: -balance,
        });
    }

    let per_hundred = per_hundred(ov.income_cents, &nodes);
    CashFlow {
        from,
        to,
        income_cents: ov.income_cents,
        expense_cents: ov.expense_cents,
        savings_cents: ov.savings_cents,
        nodes,
        per_hundred,
    }
}

/// « Sur 100 € gagnés : 32 € en loyer et charges, 18 € placés, 12 € en courses. »
/// Proportions, not amounts: the sentence stays readable in discreet mode.
fn per_hundred(income: Cents, nodes: &[Node]) -> Option<String> {
    if income <= 0 {
        return None;
    }
    let mut outs: Vec<&Node> = nodes.iter().filter(|n| n.side == Side::Out).collect();
    outs.sort_by_key(|n| std::cmp::Reverse(n.amount_cents));
    let items: Vec<String> = outs
        .iter()
        .filter_map(|n| {
            let per = (n.amount_cents as f64 * 100.0 / income as f64).round() as i64;
            if per <= 0 {
                return None;
            }
            Some(match n.kind {
                NodeKind::Category => format!("{per} € en {}", key_label(&n.keys[0])),
                NodeKind::OtherExpenses => format!("{per} € en autres dépenses"),
                NodeKind::Savings => format!("{per} € placés"),
                NodeKind::Left => format!("{per} € restés sur tes comptes"),
                _ => return None,
            })
        })
        .take(SENTENCE_ITEMS)
        .collect();
    if items.is_empty() {
        return None;
    }
    let total_out: Cents = outs.iter().map(|n| n.amount_cents).sum();
    let more = if outs.len() > items.len() { "…" } else { "." };
    let over = if total_out > income + income / 100 {
        format!(
            " Tu as utilisé {} € pour 100 € gagnés : le reste vient de ton épargne ou de tes comptes.",
            (total_out as f64 * 100.0 / income as f64).round() as i64
        )
    } else {
        String::new()
    };
    Some(format!(
        "Sur 100 € gagnés : {}{more}{over}",
        items.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::categorize::OpCategory;
    use crate::finance::profile::{ExpenseKind, IncomeKind};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn row(id: i64, date: &str, amount: Cents, cat: OpCategory) -> OperationRow {
        OperationRow {
            id,
            account_id: 1,
            date: d(date),
            value_date: None,
            label: format!("OP {id}"),
            counterparty: None,
            amount_cents: amount,
            source: "banque".into(),
            category: Some(cat),
            custom: None,
            note: String::new(),
            splits: vec![],
            tags: vec![],
            native: None,
        }
    }

    fn run(rows: &[OperationRow], w: f64) -> CashFlow {
        cash_flow(
            rows,
            &[],
            &HashMap::from([(1, w)]),
            d("2026-11-01"),
            d("2026-11-30"),
        )
    }

    fn sum(cf: &CashFlow, side: Side) -> Cents {
        cf.nodes
            .iter()
            .filter(|n| n.side == side)
            .map(|n| n.amount_cents)
            .sum()
    }

    const EXP: fn(ExpenseKind) -> OpCategory = OpCategory::Expense;

    #[test]
    fn balances_income_spending_savings_and_left_over() {
        let rows = vec![
            row(
                1,
                "2026-11-01",
                3000_00,
                OpCategory::Income(IncomeKind::Salary),
            ),
            row(2, "2026-11-03", -960_00, EXP(ExpenseKind::Housing)),
            row(3, "2026-11-10", -400_00, EXP(ExpenseKind::Groceries)),
            row(4, "2026-11-12", -500_00, OpCategory::Savings),
            row(5, "2026-10-12", -999_00, EXP(ExpenseKind::Groceries)),
        ];
        let cf = run(&rows, 1.0);
        assert_eq!(sum(&cf, Side::In), 3000_00);
        assert_eq!(sum(&cf, Side::Out), 3000_00);
        let left = cf.nodes.iter().find(|n| n.kind == NodeKind::Left).unwrap();
        assert_eq!(left.amount_cents, 1140_00);
        let sav = cf
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Savings)
            .unwrap();
        assert_eq!(sav.amount_cents, 500_00);
        assert_eq!(
            cf.per_hundred.as_deref(),
            Some(
                "Sur 100 € gagnés : 38 € restés sur tes comptes, 32 € en loyer et charges, 17 € placés…"
            )
        );
        // Joint account at 50%: every flow halves.
        let half = run(&rows, 0.5);
        assert_eq!(sum(&half, Side::In), 1500_00);
        assert_eq!(sum(&half, Side::Out), 1500_00);
    }

    #[test]
    fn spending_beyond_income_comes_from_savings_and_accounts() {
        let rows = vec![
            row(
                1,
                "2026-11-01",
                1000_00,
                OpCategory::Income(IncomeKind::Salary),
            ),
            row(2, "2026-11-02", 300_00, OpCategory::Savings),
            row(3, "2026-11-03", -1500_00, EXP(ExpenseKind::Holidays)),
        ];
        let cf = run(&rows, 1.0);
        assert_eq!(sum(&cf, Side::In), sum(&cf, Side::Out));
        let w = cf
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Withdrawn)
            .unwrap();
        assert_eq!(w.amount_cents, 300_00);
        let def = cf
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Deficit)
            .unwrap();
        assert_eq!(def.amount_cents, 200_00);
        assert!(
            cf.per_hundred
                .unwrap()
                .contains("Tu as utilisé 150 € pour 100 € gagnés")
        );
    }

    #[test]
    fn groups_small_categories_into_buckets() {
        let kinds = [
            ExpenseKind::Housing,
            ExpenseKind::Groceries,
            ExpenseKind::Transport,
            ExpenseKind::Energy,
            ExpenseKind::Telecom,
            ExpenseKind::Health,
            ExpenseKind::Restaurants,
            ExpenseKind::Leisure,
            ExpenseKind::Shopping,
            ExpenseKind::Donations,
        ];
        let mut rows = vec![row(
            0,
            "2026-11-01",
            6000_00,
            OpCategory::Income(IncomeKind::Salary),
        )];
        for (i, k) in kinds.iter().enumerate() {
            rows.push(row(
                i as i64 + 1,
                "2026-11-05",
                -(100_00 * (10 - i as Cents)),
                EXP(*k),
            ));
        }
        let cf = run(&rows, 1.0);
        let outs: Vec<&Node> = cf.nodes.iter().filter(|n| n.side == Side::Out).collect();
        // 7 categories + "autres dépenses" + left-over.
        assert_eq!(outs.len(), 9);
        let other = outs
            .iter()
            .find(|n| n.kind == NodeKind::OtherExpenses)
            .unwrap();
        assert_eq!(other.keys.len(), 3);
        assert_eq!(other.amount_cents, 300_00 + 200_00 + 100_00);
        assert_eq!(sum(&cf, Side::In), sum(&cf, Side::Out));
    }

    #[test]
    fn empty_period() {
        let cf = run(&[], 1.0);
        assert!(cf.is_empty());
        assert!(cf.per_hundred.is_none());
    }
}
