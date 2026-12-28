//! Spending pace of the current month (Budget › Vue d'ensemble): how much has
//! been spent since the 1st, day by day, next to the same curve for last month.
//!
//! No new rule: the amounts come from [`ledger::daily_expenses`], the same
//! definition of spending as the rest of the budget (transfers excluded,
//! refunds deducted). When a budget covers only some items, the spending on
//! those items is measured apart (`budgeted`): comparing all the spending with
//! a budget of a few items would announce an overrun that is not one.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::finance::categorize::{OpCategory, Rule};
use crate::finance::profile::ExpenseKind;
use crate::ledger;
use crate::model::Cents;
use crate::store::OperationRow;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pace {
    /// "2026-12"
    pub month: String,
    pub days_in_month: u32,
    /// Day of the month the curve stops at (today).
    pub today_day: u32,
    /// Cumulative spending from the 1st, one value per day up to today.
    pub current: Vec<Cents>,
    /// "2026-11"
    pub previous_month: String,
    /// Cumulative spending of last month, one value per day of that month.
    pub previous: Vec<Cents>,
    /// Spent so far this month.
    pub spent_cents: Cents,
    /// Spent last month by the same day (capped at last month's last day).
    pub previous_same_day_cents: Cents,
    /// Spent over the whole of last month.
    pub previous_total_cents: Cents,
    /// No transaction at all last month: nothing to compare with.
    pub previous_empty: bool,
    /// Cumulative spending on the budgeted items only, up to today (empty
    /// without a budget).
    pub budgeted: Vec<Cents>,
    /// Spent so far this month on the budgeted items.
    pub budgeted_spent_cents: Cents,
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).expect("day 1 exists")
}

fn days_in(first: NaiveDate) -> u32 {
    let next = first
        .checked_add_months(chrono::Months::new(1))
        .expect("next month");
    (next - first).num_days() as u32
}

fn cumulative(
    daily: &std::collections::BTreeMap<NaiveDate, Cents>,
    first: NaiveDate,
    days: u32,
) -> Vec<Cents> {
    let mut acc = 0;
    (0..days)
        .map(|i| {
            let d = first + chrono::Days::new(i as u64);
            acc += daily.get(&d).copied().unwrap_or(0);
            acc
        })
        .collect()
}

/// Spending pace of the month containing `today`, scope share (`weights`).
/// `budgeted`: the expense items that have a planned amount (none: no budget).
pub fn pace(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    attribution: Option<&ledger::Attribution>,
    today: NaiveDate,
    budgeted: &[ExpenseKind],
) -> Pace {
    let first = first_of(today);
    let prev_first = first_of(first.pred_opt().expect("previous day"));
    let prev_days = days_in(prev_first);
    let daily = ledger::daily_expenses(rows, rules, weights, attribution, prev_first, today);
    let current = cumulative(&daily, first, today.day());
    let previous = cumulative(&daily, prev_first, prev_days);
    let same_day = (today.day().min(prev_days) as usize).saturating_sub(1);
    let previous_empty = !daily.keys().any(|d| *d < first);
    let budgeted: Vec<Cents> = if budgeted.is_empty() {
        vec![]
    } else {
        let only = ledger::daily_expenses_where(
            rows,
            rules,
            weights,
            attribution,
            first,
            today,
            |c| matches!(c, OpCategory::Expense(k) if budgeted.contains(k)),
        );
        cumulative(&only, first, today.day())
    };
    Pace {
        budgeted_spent_cents: budgeted.last().copied().unwrap_or(0),
        budgeted,
        month: first.format("%Y-%m").to_string(),
        days_in_month: days_in(first),
        today_day: today.day(),
        spent_cents: current.last().copied().unwrap_or(0),
        previous_same_day_cents: previous.get(same_day).copied().unwrap_or(0),
        previous_total_cents: previous.last().copied().unwrap_or(0),
        previous_month: prev_first.format("%Y-%m").to_string(),
        current,
        previous,
        previous_empty,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::categorize::OpCategory;
    use crate::finance::profile::{ExpenseKind, IncomeKind};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn op(id: i64, account_id: i64, date: &str, cents: Cents, cat: OpCategory) -> OperationRow {
        OperationRow {
            id,
            account_id,
            date: d(date),
            value_date: None,
            label: format!("OP {id}"),
            counterparty: None,
            amount_cents: cents,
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

    const FOOD: OpCategory = OpCategory::Expense(ExpenseKind::Groceries);

    #[test]
    fn cumulative_spending_this_month_and_last_month() {
        let rows = vec![
            op(1, 1, "2026-11-02", -10_000, FOOD),
            op(2, 1, "2026-11-20", -5_000, FOOD),
            op(
                3,
                1,
                "2026-11-25",
                200_000,
                OpCategory::Income(IncomeKind::Salary),
            ),
            op(4, 1, "2026-12-03", -2_000, FOOD),
            op(5, 1, "2026-12-05", 1_000, FOOD),
            op(6, 1, "2026-12-06", -4_000, FOOD),
        ];
        let w = HashMap::from([(1, 1.0)]);
        let p = pace(&rows, &[], &w, None, d("2026-12-08"), &[]);
        assert_eq!(p.month, "2026-12");
        assert_eq!(p.previous_month, "2026-11");
        assert_eq!((p.days_in_month, p.today_day), (31, 8));
        assert_eq!(p.current.len(), 8);
        assert_eq!(p.previous.len(), 30);
        // Income is not spending.
        assert_eq!(p.previous_total_cents, 15_000);
        assert_eq!(p.previous_same_day_cents, 10_000);
        assert_eq!(p.current[1], 0);
        assert_eq!(p.current[2], 2_000);
        // A refund is deducted from spending.
        assert_eq!(p.current[4], 1_000);
        assert_eq!(p.spent_cents, p.current[7]);
        assert!(!p.previous_empty);
        assert!(p.budgeted.is_empty());
    }

    #[test]
    fn budget_of_a_few_items_is_measured_on_those_items() {
        let rent = OpCategory::Expense(ExpenseKind::Housing);
        let rows = vec![
            op(1, 1, "2026-12-02", -80_000, rent),
            op(2, 1, "2026-12-03", -6_000, FOOD),
            op(3, 1, "2026-12-04", -2_000, OpCategory::Unknown),
        ];
        let w = HashMap::from([(1, 1.0)]);
        let p = pace(
            &rows,
            &[],
            &w,
            None,
            d("2026-12-05"),
            &[ExpenseKind::Groceries],
        );
        assert_eq!(p.spent_cents, 88_000);
        // Only groceries are budgeted: rent and unclassified debits are left out.
        assert_eq!(p.budgeted_spent_cents, 6_000);
        assert_eq!(p.budgeted, vec![0, 0, 6_000, 6_000, 6_000]);
    }

    #[test]
    fn scope_share_and_empty_previous_month() {
        let rows = vec![
            op(1, 1, "2026-03-02", -10_000, FOOD),
            op(2, 2, "2026-03-02", -7_000, FOOD),
        ];
        let w = HashMap::from([(1, 0.5)]);
        let p = pace(&rows, &[], &w, None, d("2026-03-31"), &[]);
        assert_eq!(p.spent_cents, 5_000);
        assert!(p.previous_empty);
        assert_eq!(p.previous.len(), 28);
        // 31 March: last month had only 28 days.
        assert_eq!(p.previous_same_day_cents, 0);
    }
}
