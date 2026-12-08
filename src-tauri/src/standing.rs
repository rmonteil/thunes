//! Commandes des opérations permanentes (Budget › Opérations permanentes).

use chrono::Local;
use tauri::State;
use thunes_core::Result;
use thunes_core::standing::{self, StandingOrder};
use thunes_core::store::StandingOverview;

use crate::AppState;

#[tauri::command(async)]
pub fn standing_overview(state: State<'_, AppState>) -> Result<StandingOverview> {
    state.with_reader(|s| s.standing_overview(Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn list_standing_orders(state: State<'_, AppState>) -> Result<Vec<StandingOrder>> {
    state.with_store(|s| s.list_standing_orders())
}

#[tauri::command(async)]
pub fn save_standing_order(state: State<'_, AppState>, order: StandingOrder) -> Result<i64> {
    state.with_store(|s| s.save_standing_order(&order, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_standing_order(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_standing_order(id))
}

#[tauri::command(async)]
pub fn dismiss_standing_suggestion(state: State<'_, AppState>, key: String) -> Result<()> {
    state.with_store(|s| s.dismiss_standing_suggestion(&key))
}

/// Contrôles d'une opération en cours de saisie (jamais bloquants).
#[tauri::command(async)]
pub fn standing_checks(order: StandingOrder) -> Vec<String> {
    standing::checks(&order, Local::now().date_naive())
}
