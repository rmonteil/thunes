//! Travail en cours : brouillons chiffrés dans le coffre et liste « À reprendre ».

use tauri::State;
use thunes_core::Result;
use thunes_core::store::{Draft, PendingWork};

use crate::AppState;

/// Tout ce qui attend d'être repris (brouillons, bulletins à vérifier…).
#[tauri::command(async)]
pub fn pending_work(state: State<'_, AppState>) -> Result<Vec<PendingWork>> {
    state.with_reader(|s| s.pending_work())
}

#[tauri::command(async)]
pub fn get_draft(state: State<'_, AppState>, kind: String) -> Result<Option<Draft>> {
    state.with_reader(|s| s.get_draft(&kind))
}

/// Enregistre un brouillon ; renvoie l'heure d'enregistrement (affichée « Enregistré à … »).
#[tauri::command(async)]
pub fn save_draft(state: State<'_, AppState>, draft: Draft) -> Result<String> {
    state.with_store(|s| s.save_draft(&draft))
}

#[tauri::command(async)]
pub fn delete_draft(state: State<'_, AppState>, kind: String) -> Result<()> {
    state.with_store(|s| s.delete_draft(&kind))
}
