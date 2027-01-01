//! Monthly recap command (Budget › Bilan du mois): gathers the figures
//! from the existing engines (transactions, dashboard, indicators) and
//! hands them to `thunes_core::recap`.

use chrono::{Datelike, Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::earners;
use thunes_core::ledger;
use thunes_core::people::Scope;
use thunes_core::recap::{self, Recap, Worth};
use thunes_core::{Error, Result, Store};

use crate::AppState;

#[derive(Debug, Serialize)]
pub struct RecapView {
    #[serde(flatten)]
    pub recap: Recap,
    /// Each income of the household that month and who earns it.
    pub income_sources: Vec<earners::Source>,
    /// Accounts in one name that receive someone else's income.
    pub maybe_joint: Vec<earners::MaybeJoint>,
    /// First month with data (transactions or valuations), « 2025-03 ».
    pub first_month: Option<String>,
    /// Current month, « 2026-12 »: we don't go beyond it.
    pub current_month: String,
}

/// Net worth of a scope at a date, if known at that date.
fn worth_at(s: &Store, scope: &Scope, date: NaiveDate) -> Result<Option<Worth>> {
    let db = s.dashboard(scope, date)?;
    if db.history.first().is_none_or(|p| p.date > date) {
        return Ok(None);
    }
    Ok(Some(Worth {
        total_cents: db.total_cents,
        by_category: db
            .by_category
            .iter()
            .map(|x| (x.key, x.value_cents))
            .collect(),
    }))
}

/// Mortgage principal repaid between two dates, scope share: savings, not spending.
fn principal_between(s: &Store, scope: &Scope, from: NaiveDate, to: NaiveDate) -> Result<i64> {
    let owned = s.owner_shares(scope)?;
    let total: f64 = s
        .list_properties()?
        .iter()
        .map(|p| {
            let w = owned.get(&p.account_id).copied().unwrap_or(0.0);
            (p.loan_remaining_cents(from) - p.loan_remaining_cents(to)).max(0) as f64 * w
        })
        .sum();
    Ok(total.round() as i64)
}

pub(crate) fn recap_for(
    s: &Store,
    scope: &Scope,
    month: NaiveDate,
    today: NaiveDate,
) -> Result<RecapView> {
    let from = recap::first_day(month);
    let to = recap::last_day(month).min(today);
    let rows = s.all_operation_rows()?;
    let profile = s.finance_profile()?;
    let (weights, attribution) = s.flows(scope)?;
    let ind = crate::finance::indicators_for(s, scope, today)?;
    let key = recap::month_key(from);
    // Savings measured from net worth: only if every investment has
    // a « total versé » (total paid in) (otherwise contributions and gains get mixed up).
    let month_moves = ind.measured.months.iter().find(|m| m.month == key);
    let received = month_moves.map_or(0, |m| m.received_cents);
    let measured = ind
        .measured
        .months
        .iter()
        .find(|m| m.month == key && !m.unknown)
        .filter(|_| ind.measured.excluded_accounts.is_empty())
        .map(|m| m.savings_cents);
    let planned = if profile.expenses.is_empty() {
        vec![]
    } else {
        ind.budget.expenses_by_kind.clone()
    };
    let r = recap::recap(&recap::Inputs {
        month: from,
        today,
        rows: &rows,
        rules: &profile.category_rules,
        weights: &weights,
        worth_start: worth_at(s, scope, from.pred_opt().unwrap_or(from))?,
        worth_end: worth_at(s, scope, to)?,
        measured_savings_cents: measured,
        received_cents: received,
        principal_cents: principal_between(s, scope, from.pred_opt().unwrap_or(from), to)?,
        planned: &planned,
        attribution: Some(&attribution),
    });
    let pieces = ledger::categorize_pieces(&rows, &profile.category_rules);
    let income_sources = earners::sources(&rows, &pieces, &attribution, from, to);
    let maybe_joint = earners::maybe_joint(&rows, &pieces, &attribution, from, to);
    let first_op = rows
        .iter()
        .filter(|r| weights.get(&r.account_id).is_some_and(|w| *w > 0.0))
        .map(|r| r.date)
        .min();
    let first_val = s
        .all_valuations()?
        .iter()
        .filter(|v| weights.get(&v.account_id).is_some_and(|w| *w > 0.0))
        .map(|v| v.date)
        .min();
    let first = match (first_op, first_val) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    Ok(RecapView {
        recap: r,
        income_sources,
        maybe_joint,
        first_month: first.map(recap::month_key),
        current_month: recap::month_key(today),
    })
}

/// Recap of a month (« 2026-11 »); defaults to the last completed month.
#[tauri::command(async)]
pub fn monthly_recap(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    month: Option<String>,
) -> Result<RecapView> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    let month = match month.as_deref() {
        Some(m) => {
            recap::parse_month(m).ok_or_else(|| Error::Invalid(format!("mois invalide : {m}")))?
        }
        None => recap::default_month(today),
    };
    if (month.year(), month.month()) > (today.year(), today.month()) {
        return Err(Error::Invalid("ce mois n'a pas encore commencé".into()));
    }
    state.with_reader(|s| recap_for(s, &scope, month, today))
}

/// Says who earns the incomes carrying this label on this account (`None`: back
/// to what Thunes finds by itself), for every month.
#[tauri::command(async)]
pub fn set_income_earner(
    state: State<'_, AppState>,
    account_id: i64,
    label: String,
    person_id: Option<i64>,
) -> Result<()> {
    state.with_store(|s| s.set_income_earner(account_id, &label, person_id))
}

/// Where the money went (sankey of Budget › Bilan du mois), over the month
/// (« 2026-11 ») or, with `year`, over that month's calendar year, up to today.
#[tauri::command(async)]
pub fn cash_flow(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    month: String,
    year: bool,
) -> Result<thunes_core::cash_flow::CashFlow> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    let m = recap::parse_month(&month)
        .ok_or_else(|| Error::Invalid(format!("mois invalide : {month}")))?;
    let (from, to) = if year {
        let first = NaiveDate::from_ymd_opt(m.year(), 1, 1).unwrap_or(m);
        let last = NaiveDate::from_ymd_opt(m.year(), 12, 31).unwrap_or(m);
        (first, last.min(today))
    } else {
        (recap::first_day(m), recap::last_day(m).min(today))
    };
    state.with_reader(|s| {
        let rows = s.operation_rows_shared()?;
        let profile = s.finance_profile()?;
        let (weights, attribution) = s.flows(&scope)?;
        let principal = principal_between(s, &scope, from.pred_opt().unwrap_or(from), to)?;
        Ok(thunes_core::cash_flow::cash_flow_with(
            &rows,
            &profile.category_rules,
            &weights,
            from,
            to,
            principal,
            Some(&attribution),
        ))
    })
}

/// Spending pace of the current month next to last month's (Budget › Vue d'ensemble).
#[tauri::command(async)]
pub fn spending_pace(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    budgeted: Option<Vec<thunes_core::finance::profile::ExpenseKind>>,
) -> Result<thunes_core::pace::Pace> {
    let budgeted = budgeted.unwrap_or_default();
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_reader(|s| {
        let rows = s.operation_rows_shared()?;
        let profile = s.finance_profile()?;
        let (weights, attribution) = s.flows(&scope)?;
        Ok(thunes_core::pace::pace(
            &rows,
            &profile.category_rules,
            &weights,
            Some(&attribution),
            today,
            &budgeted,
        ))
    })
}
