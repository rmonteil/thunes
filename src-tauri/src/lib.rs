//! Couche Tauri : expose le cœur métier (`thunes-core`) à l'interface.

mod sync;

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::{Manager, State};
use thunes_core::analytics::{self, Dashboard};
use thunes_core::model::{Account, Cents, NewAccount, Valuation};
use thunes_core::vault::VaultPaths;
use thunes_core::{Error, Result, Store};

pub(crate) struct AppState {
    paths: VaultPaths,
    store: Mutex<Option<Store>>,
}

impl AppState {
    pub(crate) fn with_store<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let guard = self.store.lock().expect("verrou empoisonné");
        let store = guard.as_ref().ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
        f(store)
    }
}

#[derive(Serialize)]
struct VaultStatus {
    exists: bool,
    unlocked: bool,
    location: PathBuf,
}

#[tauri::command]
fn vault_status(state: State<'_, AppState>) -> VaultStatus {
    VaultStatus {
        exists: state.paths.exists(),
        unlocked: state.store.lock().expect("verrou empoisonné").is_some(),
        location: state.paths.db.clone(),
    }
}

/// Crée ou ouvre le coffre. La dérivation de clé (Argon2id) est volontairement
/// lente : on la fait hors du thread principal.
#[tauri::command]
async fn unlock(state: State<'_, AppState>, password: String, create: bool) -> Result<()> {
    let paths = state.paths.clone();
    let store = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        if create { Store::create(&paths, &password) } else { Store::open(&paths, &password) }
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    *state.store.lock().expect("verrou empoisonné") = Some(store);
    Ok(())
}

#[tauri::command]
fn lock(state: State<'_, AppState>) {
    *state.store.lock().expect("verrou empoisonné") = None;
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>> {
    state.with_store(|s| s.list_accounts())
}

#[tauri::command]
fn create_account(state: State<'_, AppState>, input: NewAccount) -> Result<Account> {
    state.with_store(|s| s.create_account(&input))
}

#[tauri::command]
fn update_account(
    state: State<'_, AppState>,
    id: i64,
    input: NewAccount,
    archived: bool,
) -> Result<Account> {
    state.with_store(|s| s.update_account(id, &input, archived))
}

#[tauri::command]
fn delete_account(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_account(id))
}

#[tauri::command]
fn list_valuations(state: State<'_, AppState>, account_id: i64) -> Result<Vec<Valuation>> {
    state.with_store(|s| s.list_valuations(account_id))
}

#[tauri::command]
fn set_valuation(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    value_cents: Cents,
    invested_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| {
        s.set_valuation_with_invested(account_id, date, value_cents, invested_cents, "manual")
    })
}

#[tauri::command]
fn delete_valuation(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_valuation(id))
}

#[tauri::command]
fn get_dashboard(state: State<'_, AppState>) -> Result<Dashboard> {
    state.with_store(|s| {
        let accounts = s.list_accounts()?;
        let valuations = s.all_valuations()?;
        Ok(analytics::dashboard(&accounts, &valuations, Local::now().date_naive()))
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // ~/.local/share/fr.thunes.app sous Ubuntu
            let dir = app.path().app_data_dir()?;
            app.manage(AppState { paths: VaultPaths::in_dir(&dir), store: Mutex::new(None) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_status,
            unlock,
            lock,
            list_accounts,
            create_account,
            update_account,
            delete_account,
            list_valuations,
            set_valuation,
            delete_valuation,
            get_dashboard,
            sync::list_links,
            sync::delete_link,
            sync::add_coinbase,
            sync::bank_setup,
            sync::bank_authorize,
            sync::bank_complete,
            sync::sync_link,
            sync::sync_all,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Thunes");
}
