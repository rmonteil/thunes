//! Monthly bank reconciliation of an account (account page › Historique ›
//! Solde mois par mois). The computation lives in `thunes_core::reconcile`.

use chrono::Local;
use tauri::State;
use thunes_core::reconcile::{MonthView, Overview};
use thunes_core::store::ReconcileInput;

use thunes_core::Result;

use crate::AppState;

fn today() -> chrono::NaiveDate {
    Local::now().date_naive()
}

#[tauri::command(async)]
pub fn reconcile_overview(state: State<'_, AppState>, account_id: i64) -> Result<Overview> {
    state.with_reader(|s| s.reconcile_overview(account_id, today()))
}

#[tauri::command(async)]
pub fn reconcile_month(
    state: State<'_, AppState>,
    account_id: i64,
    month: String,
) -> Result<MonthView> {
    state.with_store(|s| s.reconcile_month(account_id, &month, today()))
}

#[tauri::command(async)]
pub fn reconcile_update(
    state: State<'_, AppState>,
    account_id: i64,
    month: String,
    input: ReconcileInput,
) -> Result<MonthView> {
    state.with_store(|s| s.reconcile_update(account_id, &month, &input, today()))
}

#[tauri::command(async)]
pub fn reconcile_validate(
    state: State<'_, AppState>,
    account_id: i64,
    month: String,
) -> Result<MonthView> {
    state.with_store(|s| s.reconcile_validate(account_id, &month, today()))
}

#[tauri::command(async)]
pub fn reconcile_reopen(
    state: State<'_, AppState>,
    account_id: i64,
    month: String,
) -> Result<MonthView> {
    state.with_store(|s| s.reconcile_reopen(account_id, &month, today()))
}
