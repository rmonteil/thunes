//! Mandatory pension commands: career statement, data entry,
//! pension estimate by retirement age.

use chrono::Local;
use serde::Serialize;
use tauri::State;
use thunes_core::people::Scope;
use thunes_core::retirement::pdf::{self, StatementDraft};
use thunes_core::retirement::{self, Estimate, Record, rules};
use thunes_core::store::PersonRetirement;
use thunes_core::{Error, Result};

use crate::AppState;

#[derive(Serialize)]
pub struct RetirementOverview {
    pub persons: Vec<PersonRetirement>,
    /// Date of the parameters (point value, legal ages).
    pub rules_as_of: &'static str,
    pub point_value: f64,
}

#[tauri::command(async)]
pub fn retirement_overview(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<RetirementOverview> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_reader(|s| {
        let persons = scope.resolve_persons(&s.list_persons()?);
        Ok(RetirementOverview {
            persons: s.retirement_overview(&persons, today)?,
            rules_as_of: rules::RULES_AS_OF,
            point_value: rules::AGIRC_ARRCO_POINT_VALUE,
        })
    })
}

/// Estimate for an entry not yet saved (preview while typing).
#[tauri::command(async)]
pub fn retirement_preview(state: State<'_, AppState>, record: Record) -> Result<Option<Estimate>> {
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let person = s
            .list_persons()?
            .into_iter()
            .find(|p| p.id == record.person_id)
            .ok_or_else(|| Error::Invalid("personne inconnue".into()))?;
        let ctx = s.retirement_context(&person, today)?;
        Ok(retirement::estimate(&record, &ctx))
    })
}

#[tauri::command(async)]
pub fn save_retirement_record(state: State<'_, AppState>, record: Record) -> Result<()> {
    state.with_store(|s| s.save_retirement_record(&record))
}

/// Reads a career statement or an estimate (PDF, scan, photo), without saving anything.
#[tauri::command]
pub async fn retirement_read(bytes: Vec<u8>) -> Result<StatementDraft> {
    let today = Local::now().date_naive();
    tauri::async_runtime::spawn_blocking(move || pdf::parse(&bytes, today))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Net monthly pension of a retiree, entered in their budget (single source).
#[tauri::command(async)]
pub fn set_budget_pension(
    state: State<'_, AppState>,
    person_id: i64,
    monthly_cents: i64,
) -> Result<()> {
    state.with_store(|s| s.set_budget_pension(person_id, monthly_cents))
}
