//! Commandes des projets d'épargne (Objectifs › Mon plan d'épargne).

use chrono::{Local, NaiveDate};
use tauri::State;
use thunes_core::people::Scope;
use thunes_core::projects::{self, Project, Summary};
use thunes_core::{Result, Store};

use crate::AppState;

/// État des projets du périmètre.
pub(crate) fn summary_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Summary> {
    s.projects_summary(scope, today)
}

#[tauri::command(async)]
pub fn projects_overview(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Summary> {
    state.with_reader(|s| summary_for(s, &scope.unwrap_or_default(), Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn save_project(state: State<'_, AppState>, project: Project) -> Result<i64> {
    state.with_store(|s| s.save_project(&project, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_project(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_project(id))
}

#[tauri::command(async)]
pub fn add_to_project(state: State<'_, AppState>, id: i64, amount_cents: i64) -> Result<Project> {
    state.with_store(|s| s.add_to_project(id, amount_cents))
}

#[tauri::command(async)]
pub fn set_project_done(state: State<'_, AppState>, id: i64, done: bool) -> Result<()> {
    state.with_store(|s| s.set_project_done(id, done.then(|| Local::now().date_naive())))
}

/// Contrôles d'un projet en cours de saisie (jamais bloquants).
#[tauri::command(async)]
pub fn project_checks(project: Project) -> Vec<String> {
    projects::checks(&project, Local::now().date_naive())
}

/// Aperçu d'une dépense qui revient pendant la saisie : enveloppe du jour, effort
/// par mois, prochaine échéance (le même calcul que la liste).
#[tauri::command(async)]
pub fn provision_preview(state: State<'_, AppState>, project: Project) -> Result<projects::Status> {
    let today = Local::now().date_naive();
    state.with_store(|s| {
        Ok(projects::provision_status(
            &project,
            &s.list_accounts()?,
            &s.provision_schedules(today)?,
            today,
        ))
    })
}
