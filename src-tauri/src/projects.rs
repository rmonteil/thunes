//! Commandes des projets d'épargne (Objectifs › Mon plan d'épargne).

use chrono::{Local, NaiveDate};
use tauri::State;
use thunes_core::people::Scope;
use thunes_core::projects::{self, Project, Summary};
use thunes_core::{Result, Store};

use crate::AppState;

/// Projets visibles dans un périmètre : ceux du foyer, et ceux des personnes choisies.
pub(crate) fn in_scope(s: &Store, scope: &Scope) -> Result<Vec<Project>> {
    let persons = scope.resolve_persons(&s.list_persons()?);
    Ok(s.list_projects()?.into_iter().filter(|p| p.person_id.is_none_or(|id| persons.contains(&id))).collect())
}

/// État des projets du périmètre.
pub(crate) fn summary_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Summary> {
    Ok(projects::summarize(&in_scope(s, scope)?, &s.list_accounts()?, &s.all_valuations()?, today))
}

/// Argent réservé aux projets, par compte, tous projets confondus (épargne de précaution).
pub(crate) fn reserved_all(s: &Store, today: NaiveDate) -> Result<std::collections::BTreeMap<i64, thunes_core::model::Cents>> {
    Ok(projects::summarize(&s.list_projects()?, &s.list_accounts()?, &s.all_valuations()?, today).reserved_by_account)
}

#[tauri::command]
pub fn projects_overview(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Summary> {
    state.with_store(|s| summary_for(s, &scope.unwrap_or_default(), Local::now().date_naive()))
}

#[tauri::command]
pub fn save_project(state: State<'_, AppState>, project: Project) -> Result<i64> {
    state.with_store(|s| s.save_project(&project, Local::now().date_naive()))
}

#[tauri::command]
pub fn delete_project(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_project(id))
}

#[tauri::command]
pub fn add_to_project(state: State<'_, AppState>, id: i64, amount_cents: i64) -> Result<Project> {
    state.with_store(|s| s.add_to_project(id, amount_cents))
}

#[tauri::command]
pub fn set_project_done(state: State<'_, AppState>, id: i64, done: bool) -> Result<()> {
    state.with_store(|s| s.set_project_done(id, done.then(|| Local::now().date_naive())))
}

/// Contrôles d'un projet en cours de saisie (jamais bloquants).
#[tauri::command]
pub fn project_checks(project: Project) -> Vec<String> {
    projects::checks(&project, Local::now().date_naive())
}
