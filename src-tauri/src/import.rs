//! Commandes d'import de relevés : aperçu (sans écriture), puis enregistrement
//! de ce qui a été validé, historique et annulation.

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::import::{self, analyze::Analysis};
use thunes_core::model::Cents;
use thunes_core::store::{ImportCommit, ImportRecord, ImportSummary};
use thunes_core::{Error, Result};

use crate::AppState;

#[derive(Serialize)]
pub struct ImportPreview {
    file_name: String,
    file_hash: String,
    format: String,
    institution: Option<String>,
    account_hint: Option<String>,
    /// Compte retenu pour l'analyse (choisi, ou deviné).
    account_id: Option<i64>,
    suggested: bool,
    analysis: Analysis,
}

/// Lit le fichier et construit l'aperçu. N'enregistre rien.
#[tauri::command]
pub async fn import_preview(
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
    account_id: Option<i64>,
    closing_date: Option<NaiveDate>,
    closing_cents: Option<Cents>,
) -> Result<ImportPreview> {
    let name = file_name.clone();
    let (parsed, hash) = tauri::async_runtime::spawn_blocking(move || {
        let hash = import::file_hash(&bytes);
        import::parse(&name, &bytes).map(|p| (p, hash))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;

    state.with_store(|s| {
        let (account_id, suggested) = match account_id {
            Some(id) => (Some(id), false),
            None => {
                let g = s.suggest_import_account(parsed.account_hint.as_deref(), parsed.institution.as_deref())?;
                (g, g.is_some())
            }
        };
        let (known, existing) = match account_id {
            Some(id) => (s.operation_fingerprints(id)?, s.existing_valuations(id)?),
            None => Default::default(),
        };
        let previous = s.previous_import_of(&hash)?;
        let closing = closing_date.zip(closing_cents);
        let analysis =
            import::analyze(&parsed, &known, &existing, closing, previous.as_deref(), Local::now().date_naive());
        Ok(ImportPreview {
            file_name,
            file_hash: hash,
            format: parsed.format,
            institution: parsed.institution,
            account_hint: parsed.account_hint,
            account_id,
            suggested,
            analysis,
        })
    })
}

#[tauri::command]
pub fn import_commit(state: State<'_, AppState>, input: ImportCommit) -> Result<ImportSummary> {
    state.with_store(|s| s.commit_import(&input))
}

#[tauri::command]
pub fn list_imports(state: State<'_, AppState>) -> Result<Vec<ImportRecord>> {
    state.with_store(|s| s.list_imports())
}

#[tauri::command]
pub fn undo_import(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.undo_import(id))
}

#[tauri::command]
pub fn list_operations(state: State<'_, AppState>, account_id: i64) -> Result<Vec<import::ParsedOp>> {
    state.with_store(|s| s.list_operations(account_id, 200))
}
