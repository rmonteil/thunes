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
    /// Mortgage principal repaid: part of the « crédit immobilier » payments,
    /// but it builds up net worth (savings), like the rest of the budget counts it.
    LoanPrincipal,
    /// Scope share of transfers between accounts held differently (from one's
    /// own account to a joint account, for instance): money the other holders
    /// put in (left) or that was put in for them (right).
    FromCoHolders,
    ToCoHolders,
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
    /// Part of the amount made of unclassified credits (« Autres revenus »).
    pub unclassified_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CashFlow {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Net amount moved to savings (negative: net withdrawals).
    pub savings_cents: Cents,
    /// The contributions shown are only the selected people's own money, coming
    /// from accounts Thunes does not follow.
    pub own_contributions: bool,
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

/// Flows of a scope between two dates (inclusive). `loan_principal_cents`:
/// mortgage principal repaid over the period (scope share), shown apart from
/// the « crédit immobilier » spending as savings.
pub fn cash_flow(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    from: NaiveDate,
    to: NaiveDate,
    loan_principal_cents: Cents,
) -> CashFlow {
    cash_flow_with(rows, rules, weights, from, to, loan_principal_cents, None)
}

/// [`cash_flow`], income counted for whoever earns it and household
/// members' contributions set apart (see [`ledger::Attribution`]).
pub fn cash_flow_with(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    from: NaiveDate,
    to: NaiveDate,
    loan_principal_cents: Cents,
    attribution: Option<&ledger::Attribution>,
) -> CashFlow {
    let ov = ledger::overview(
        rows,
        rules,
        weights,
        &Filter {
            from: Some(from),
            to: Some(to),
            limit: Some(0),
            attribution: attribution.cloned(),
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
    let unclassified = rest.max(0);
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
    let unclassified_of = |k: &str| if k == "revenu:autre" { unclassified } else { 0 };
    for (k, v) in top_in {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Category,
            unclassified_cents: unclassified_of(&k).min(v),
            keys: vec![k],
            amount_cents: v,
        });
    }
    if !rest_in.is_empty() {
        let amount: Cents = rest_in.iter().map(|x| x.1).sum();
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::OtherIncome,
            unclassified_cents: rest_in
                .iter()
                .map(|x| unclassified_of(&x.0))
                .sum::<Cents>()
                .min(amount),
            amount_cents: amount,
            keys: rest_in.into_iter().map(|x| x.0).collect(),
        });
    }
    // Transfers between accounts held differently: their scope shares don't
    // cancel out (from one's own account to a joint one, half of it now belongs
    // to the other holder).
    let co_holders = ov.co_holders_cents;
    if co_holders > 0 {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::FromCoHolders,
            keys: vec![ledger::CONTRIBUTION_KEY.into(), "interne".into()],
            amount_cents: co_holders,
            unclassified_cents: 0,
        });
    }
    let withdrawn = (-ov.savings_cents).max(0);
    if withdrawn > 0 {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Withdrawn,
            keys: vec!["epargne".into()],
            amount_cents: withdrawn,
            unclassified_cents: 0,
        });
    }

    // Mortgage principal: savings, not spending (at most what was paid).
    let mut expenses = expenses;
    let mut principal = 0;
    if let Some(e) = expenses.iter_mut().find(|e| e.0 == "depense:credit_immo") {
        principal = loan_principal_cents.clamp(0, e.1);
        e.1 -= principal;
    }
    let expenses: Vec<(String, Cents)> = expenses.into_iter().filter(|(_, v)| *v > 0).collect();
    let (top_out, rest_out) = top_with_rest(expenses, MAX_EXPENSE_NODES);
    let spent: Cents = top_out.iter().chain(&rest_out).map(|x| x.1).sum();
    for (k, v) in top_out {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Category,
            keys: vec![k],
            amount_cents: v,
            unclassified_cents: 0,
        });
    }
    if !rest_out.is_empty() {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::OtherExpenses,
            amount_cents: rest_out.iter().map(|x| x.1).sum(),
            keys: rest_out.into_iter().map(|x| x.0).collect(),
            unclassified_cents: 0,
        });
    }
    if principal > 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::LoanPrincipal,
            keys: vec!["depense:credit_immo".into()],
            amount_cents: principal,
            unclassified_cents: 0,
        });
    }
    if co_holders < 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::ToCoHolders,
            keys: vec!["interne".into()],
            amount_cents: -co_holders,
            unclassified_cents: 0,
        });
    }
    let placed = ov.savings_cents.max(0);
    if placed > 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Savings,
            keys: vec!["epargne".into()],
            amount_cents: placed,
            unclassified_cents: 0,
        });
    }

    // Balance both sides: what is left on the accounts, or what was missing.
    let sources: Cents = nodes
        .iter()
        .filter(|n| n.side == Side::In)
        .map(|n| n.amount_cents)
        .sum();
    let balance = sources - spent - principal - (-co_holders).max(0) - placed;
    if balance > 0 && sources > 0 {
        nodes.push(Node {
            side: Side::Out,
            kind: NodeKind::Left,
            keys: vec![],
            amount_cents: balance,
            unclassified_cents: 0,
        });
    } else if balance < 0 {
        nodes.push(Node {
            side: Side::In,
            kind: NodeKind::Deficit,
            keys: vec![],
            amount_cents: -balance,
            unclassified_cents: 0,
        });
    }

    // Base of the sentence: income, plus what the co-holders brought in.
    let per_hundred = per_hundred(ov.income_cents + co_holders.max(0), co_holders > 0, &nodes);
    CashFlow {
        from,
        to,
        income_cents: ov.income_cents,
        expense_cents: ov.expense_cents,
        savings_cents: ov.savings_cents,
        own_contributions: co_holders > 0 && ov.from_untracked_cents >= co_holders,
        nodes,
        per_hundred,
    }
}

/// « Sur 100 € gagnés : 32 € en loyer et charges, 18 € placés, 12 € en courses. »
/// Proportions, not amounts: the sentence stays readable in discreet mode.
fn per_hundred(income: Cents, with_contributions: bool, nodes: &[Node]) -> Option<String> {
    if income <= 0 {
        return None;
    }
    // With contributions, the base is not only what was earned.
    let base = if with_contributions {
        "reçus"
    } else {
        "gagnés"
    };
    let split_loan = nodes.iter().any(|n| n.kind == NodeKind::LoanPrincipal);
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
                NodeKind::Category if split_loan && n.keys[0] == "depense:credit_immo" => {
                    format!("{per} € en intérêts et assurance du crédit")
                }
                NodeKind::Category => format!("{per} € en {}", key_label(&n.keys[0])),
                NodeKind::OtherExpenses => format!("{per} € en autres dépenses"),
                NodeKind::Savings => format!("{per} € placés"),
                NodeKind::LoanPrincipal => format!("{per} € de capital de crédit remboursé"),
                NodeKind::ToCoHolders => format!("{per} € pour les co-titulaires"),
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
            " Tu as utilisé {} € pour 100 € {base} : le reste vient de ton épargne ou de tes comptes.",
            (total_out as f64 * 100.0 / income as f64).round() as i64
        )
    } else {
        String::new()
    };
    Some(format!(
        "Sur 100 € {base} : {}{more}{over}",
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
            exceptional: false,
        }
    }

    fn run(rows: &[OperationRow], w: f64) -> CashFlow {
        cash_flow(
            rows,
            &[],
            &HashMap::from([(1, w)]),
            d("2026-11-01"),
            d("2026-11-30"),
            0,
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
    fn mortgage_principal_is_savings_not_spending() {
        let rows = vec![
            row(
                1,
                "2026-11-01",
                3000_00,
                OpCategory::Income(IncomeKind::Salary),
            ),
            row(2, "2026-11-05", -1100_00, EXP(ExpenseKind::Mortgage)),
        ];
        let cf = cash_flow(
            &rows,
            &[],
            &HashMap::from([(1, 1.0)]),
            d("2026-11-01"),
            d("2026-11-30"),
            480_00,
        );
        let loan = cf
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Category && n.keys[0] == "depense:credit_immo")
            .unwrap();
        assert_eq!(loan.amount_cents, 620_00);
        let principal = cf
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::LoanPrincipal)
            .unwrap();
        assert_eq!(principal.amount_cents, 480_00);
        assert_eq!(sum(&cf, Side::In), sum(&cf, Side::Out));
        assert_eq!(cf.expense_cents, 1100_00, "the recap total stays the same");
    }

    #[test]
    fn transfer_to_a_joint_account_moves_half_to_the_other_holder() {
        // Account 1: mine; account 2: joint (half mine). 1000 € moved from 1 to 2,
        // then 600 € of groceries paid from the joint account.
        let mut rows = vec![
            row(
                1,
                "2026-11-01",
                3000_00,
                OpCategory::Income(IncomeKind::Salary),
            ),
            row(2, "2026-11-02", -1000_00, OpCategory::Internal),
            row(3, "2026-11-02", 1000_00, OpCategory::Internal),
            row(4, "2026-11-10", -600_00, EXP(ExpenseKind::Groceries)),
        ];
        rows[2].account_id = 2;
        rows[3].account_id = 2;
        let mine = cash_flow(
            &rows,
            &[],
            &HashMap::from([(1, 1.0), (2, 0.5)]),
            d("2026-11-01"),
            d("2026-11-30"),
            0,
        );
        let to = mine
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::ToCoHolders)
            .unwrap();
        assert_eq!(to.amount_cents, 500_00);
        assert_eq!(sum(&mine, Side::In), sum(&mine, Side::Out));
        // The other holder: half of the transfer comes in, half of the groceries go out.
        let theirs = cash_flow(
            &rows,
            &[],
            &HashMap::from([(2, 0.5)]),
            d("2026-11-01"),
            d("2026-11-30"),
            0,
        );
        let from = theirs
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::FromCoHolders)
            .unwrap();
        assert_eq!(from.amount_cents, 500_00);
        assert!(!theirs.nodes.iter().any(|n| n.kind == NodeKind::Deficit));
        // Their sentence counts the contribution as money in: no « used more than earned ».
        assert!(!theirs.per_hundred.unwrap().contains("Tu as utilisé"));
        // The whole household: nothing changes hands.
        let both = cash_flow(
            &rows,
            &[],
            &HashMap::from([(1, 1.0), (2, 1.0)]),
            d("2026-11-01"),
            d("2026-11-30"),
            0,
        );
        assert!(
            !both
                .nodes
                .iter()
                .any(|n| matches!(n.kind, NodeKind::FromCoHolders | NodeKind::ToCoHolders))
        );
    }

    #[test]
    fn unclassified_credits_are_flagged_in_other_income() {
        let rows = vec![
            row(
                1,
                "2026-11-01",
                2000_00,
                OpCategory::Income(IncomeKind::Salary),
            ),
            row(2, "2026-11-04", 300_00, OpCategory::Unknown),
        ];
        let cf = run(&rows, 1.0);
        let other = cf
            .nodes
            .iter()
            .find(|n| n.keys.first().is_some_and(|k| k == "revenu:autre"))
            .unwrap();
        assert_eq!(other.unclassified_cents, 300_00);
    }

    #[test]
    fn empty_period() {
        let cf = run(&[], 1.0);
        assert!(cf.is_empty());
        assert!(cf.per_hundred.is_none());
    }
}
