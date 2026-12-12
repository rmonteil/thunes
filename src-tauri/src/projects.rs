//! Savings project commands (Objectifs › Mon plan d'épargne).

use chrono::{Local, NaiveDate};
use tauri::State;
use thunes_core::people::Scope;
use thunes_core::projects::{self, Project, Summary};
use thunes_core::{Result, Store};

use crate::AppState;

/// Status of the projects in the scope.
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
    state.with_store(|s| s.add_to_project(id, amount_cents, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn set_project_done(state: State<'_, AppState>, id: i64, done: bool) -> Result<()> {
    state.with_store(|s| s.set_project_done(id, done.then(|| Local::now().date_naive())))
}

/// Checks on a project being entered (never blocking).
#[tauri::command(async)]
pub fn project_checks(project: Project) -> Vec<String> {
    projects::checks(&project, Local::now().date_naive())
}

/// Preview of a recurring expense while it is being entered: today's envelope, monthly
/// effort, next due date (the same computation as the list).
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
