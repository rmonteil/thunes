//! Tauri layer: exposes the business core (`thunes-core`) to the UI.

mod assistant;
mod background;
mod bilan;
mod cloud;
#[cfg(test)]
mod consistency;
mod crypto;
mod declaration;
mod device_sync;
mod dossier;
mod drafts;
mod dragdrop;
mod finance;
mod freelance;
mod fx;
mod gaps;
mod import;
mod joint;
mod operations;
mod passive;
mod people;
#[cfg(test)]
mod perf_bench;
mod projections;
mod projects;
mod recap;
mod reconcile;
mod retirement;
mod salary;
mod securities;
mod standing;
mod sync;
mod update;

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{Datelike, Local, NaiveDate};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use thunes_core::analytics::Dashboard;
use thunes_core::dvf;
use thunes_core::loan::{Loan, LoanSummary};
use thunes_core::loan_table::ParsedTable;
use thunes_core::model::{Account, Cents, NewAccount, Valuation};
use thunes_core::people::Scope;
use thunes_core::realestate::{Property, PropertyReport};
use thunes_core::store::{Commune, MarketImport};
use thunes_core::vault::VaultPaths;
use thunes_core::vaults::{VaultEntry, Vaults};
use thunes_core::{Error, Result, Store};

pub(crate) struct AppState {
    vaults: Vaults,
    /// Open vault (or being opened); `None` as long as none is chosen.
    current: Mutex<Option<VaultEntry>>,
    store: Mutex<Option<Store>>,
    /// Read-only connections of the open vault, ready to be reused (see `with_reader`).
    readers: Mutex<Vec<(u64, Store)>>,
    /// Readers open right now (idle or in use).
    readers_open: std::sync::atomic::AtomicUsize,
    /// Changes on every open or close: a reader from an old vault is not reused.
    generation: std::sync::atomic::AtomicU64,
}

/// Maximum number of readers: enough to load a screen and its neighbors in parallel.
const MAX_READERS: usize = 3;

impl AppState {
    fn new(vaults: Vaults, current: Option<VaultEntry>, store: Option<Store>) -> Self {
        Self {
            vaults,
            current: Mutex::new(current),
            store: Mutex::new(store),
            readers: Mutex::new(Vec::new()),
            readers_open: Default::default(),
            generation: Default::default(),
        }
    }

    /// Opens (`Some`) or closes (`None`) the vault; the old one's readers are closed.
    pub(crate) fn set_store(&self, store: Option<Store>) {
        use std::sync::atomic::Ordering;
        let mut guard = self.store.lock().expect("poisoned lock");
        self.generation.fetch_add(1, Ordering::SeqCst);
        // The old vault's in-use readers close themselves when they come back.
        self.readers.lock().expect("poisoned lock").clear();
        self.readers_open.store(0, Ordering::SeqCst);
        *guard = store;
    }

    /// Opens the readers of the vault that was just opened and has them read
    /// the history (valuations, transactions) in the background: the first screens
    /// wait neither for the connections to open nor for this first read.
    pub(crate) fn warm_readers<R: tauri::Runtime>(app: &AppHandle<R>) {
        use std::sync::atomic::Ordering;
        let state = app.state::<AppState>();
        let generation = state.generation.load(Ordering::SeqCst);
        let fresh: Vec<Store> = {
            let guard = state.store.lock().expect("poisoned lock");
            let Some(main) = guard.as_ref() else { return };
            (0..MAX_READERS)
                .map_while(|_| main.reader().ok().flatten())
                .collect()
        };
        if fresh.is_empty() {
            return;
        }
        state.readers_open.fetch_add(fresh.len(), Ordering::SeqCst);
        let app = app.clone();
        std::thread::spawn(move || {
            let warmed: Vec<Store> = std::thread::scope(|scope| {
                let handles: Vec<_> = fresh
                    .into_iter()
                    .map(|r| {
                        scope.spawn(move || {
                            let _ = r.all_valuations_shared();
                            let _ = r.operation_rows_shared();
                            r
                        })
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            let state = app.state::<AppState>();
            let mut readers = state.readers.lock().expect("poisoned lock");
            if state.generation.load(Ordering::SeqCst) == generation {
                readers.extend(warmed.into_iter().map(|r| (generation, r)));
            }
        });
    }

    /// Read-only access in parallel with other commands: a free reader (or a
    /// new one, up to `MAX_READERS`), otherwise the main vault. Reserved for
    /// commands that write nothing (the reader rejects any write).
    pub(crate) fn with_reader<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        use std::sync::atomic::Ordering;
        let generation = self.generation.load(Ordering::SeqCst);
        let idle = {
            let mut readers = self.readers.lock().expect("poisoned lock");
            readers.retain(|(g, _)| *g == generation);
            readers.pop()
        };
        let reader = match idle {
            Some((_, r)) => Some(r),
            None if self.readers_open.fetch_add(1, Ordering::SeqCst) < MAX_READERS => {
                let opened = self
                    .store
                    .lock()
                    .expect("poisoned lock")
                    .as_ref()
                    .map(Store::reader)
                    .transpose()
                    .ok()
                    .flatten()
                    .flatten();
                if opened.is_none() {
                    self.readers_open.fetch_sub(1, Ordering::SeqCst);
                }
                opened
            }
            None => {
                self.readers_open.fetch_sub(1, Ordering::SeqCst);
                None
            }
        };
        let Some(reader) = reader else {
            return self.with_store(f);
        };
        let out = f(&reader);
        let mut readers = self.readers.lock().expect("poisoned lock");
        if self.generation.load(Ordering::SeqCst) == generation {
            readers.push((generation, reader));
        } else {
            drop(reader);
        }
        out
    }

    pub(crate) fn with_store<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let guard = self.store.lock().expect("poisoned lock");
        let store = guard
            .as_ref()
            .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
        f(store)
    }

    pub(crate) fn is_unlocked(&self) -> bool {
        self.store.lock().expect("poisoned lock").is_some()
    }

    pub(crate) fn vaults(&self) -> &Vaults {
        &self.vaults
    }

    /// Vault open right now.
    pub(crate) fn current(&self) -> Option<VaultEntry> {
        self.current.lock().expect("poisoned lock").clone()
    }

    /// Files of the open vault.
    pub(crate) fn open_paths(&self) -> Result<VaultPaths> {
        self.paths()
    }

    fn paths(&self) -> Result<VaultPaths> {
        self.current()
            .map(|e| self.vaults.paths(&e))
            .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))
    }

    /// Test state: an already open vault, stored at the root of its folder.
    #[cfg(test)]
    pub(crate) fn opened_for_test(paths: &VaultPaths, store: Store) -> Self {
        let dir = paths.db.parent().expect("vault folder");
        Self::new(
            Vaults::new(dir),
            Some(VaultEntry {
                id: thunes_core::vaults::MAIN_ID.into(),
                name: thunes_core::vaults::MAIN_NAME.into(),
                ..Default::default()
            }),
            Some(store),
        )
    }

    /// Folder of the open vault (reminder schedule, working files).
    pub(crate) fn vault_dir(&self) -> Option<PathBuf> {
        self.current().map(|e| self.vaults.dir(&e))
    }
}

#[derive(Serialize)]
struct VaultView {
    id: String,
    name: String,
    demo: bool,
    created: Option<String>,
    last_opened: Option<String>,
    locked_reminders: bool,
    /// Vault folder, for « Afficher le dossier » (show folder).
    location: PathBuf,
}

impl VaultView {
    fn of(vaults: &Vaults, e: &VaultEntry) -> Self {
        Self {
            id: e.id.clone(),
            name: e.name.clone(),
            demo: e.demo,
            created: e.created.clone(),
            last_opened: e.last_opened.clone(),
            locked_reminders: e.locked_reminders,
            location: vaults.dir(e),
        }
    }
}

#[derive(Serialize)]
struct VaultStatus {
    /// At least one vault exists on this computer.
    exists: bool,
    unlocked: bool,
    /// Open vault, otherwise the last opened one (offered first).
    vault: Option<VaultView>,
    vaults: Vec<VaultView>,
    demo_password: &'static str,
}

#[tauri::command(async)]
fn vault_status(state: State<'_, AppState>) -> VaultStatus {
    let reg = state.vaults.load();
    let unlocked = state.is_unlocked();
    let current = if unlocked { state.current() } else { None };
    let shown = current.or_else(|| reg.last.as_deref().and_then(|l| reg.get(l)).cloned());
    VaultStatus {
        exists: !reg.vaults.is_empty(),
        unlocked,
        vault: shown.map(|e| VaultView::of(&state.vaults, &e)),
        vaults: reg
            .vaults
            .iter()
            .map(|e| VaultView::of(&state.vaults, e))
            .collect(),
        demo_password: thunes_core::demo::PASSWORD,
    }
}

/// The vault is open: we remember it as the current vault.
fn opened(app: &AppHandle, state: &AppState, entry: &VaultEntry, store: Store) {
    // The previous vault is closed before the new one becomes current.
    state.set_store(None);
    // Official figures downloaded earlier, and what changed since last time.
    let _ = store.install_rules_feed();
    let _ = store.check_rule_changes(chrono::Local::now().date_naive());
    let entry = state
        .vaults
        .touch(&entry.id)
        .unwrap_or_else(|_| entry.clone());
    *state.current.lock().expect("poisoned lock") = Some(entry);
    state.set_store(Some(store));
    AppState::warm_readers(app);
    background::after_unlock(app);
}

/// Opens an existing vault. Key derivation (Argon2id) is deliberately
/// slow: we do it off the main thread.
#[tauri::command]
async fn unlock(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    password: String,
) -> Result<()> {
    let entry = state.vaults.get(&id)?;
    let paths = state.vaults.paths(&entry);
    let dir = state.vaults.dir(&entry);
    // The vault being left: its last changes go to its synced copy.
    device_sync::flush(&app);
    let app2 = app.clone();
    let (store, opening) = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        // The password is checked on the local vault first: a wrong one
        // never touches the synced copy. The vault is only really opened
        // (figures refreshed) once the copy has been looked at.
        let (conn, key) = thunes_core::vault::open_keyed(&paths, &password)?;
        drop(conn);
        let opening = device_sync::before_open(&app2, &paths, &dir, &password)?;
        // Taking the copy may have changed the salt (password changed elsewhere).
        let store = match Store::open_with_key(&paths, &key) {
            Err(Error::WrongPassword) => Store::open(&paths, &password)?,
            other => other?,
        };
        Ok::<_, Error>((store, opening))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    opened(&app, &state, &entry, store);
    device_sync::after_open(&app, opening);
    Ok(())
}

/// Creates a new empty vault (the first one goes to the root, as before), then opens it.
#[tauri::command]
async fn create_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    password: String,
) -> Result<()> {
    if password.chars().count() < thunes_core::vault::MIN_PASSWORD_LEN {
        return Err(Error::PasswordTooShort(
            thunes_core::vault::MIN_PASSWORD_LEN,
        ));
    }
    let entry = state.vaults.add_first(&name)?;
    let paths = state.vaults.paths(&entry);
    let created = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        Store::create(&paths, &password)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()));
    match created {
        Ok(Ok(store)) => {
            opened(&app, &state, &entry, store);
            Ok(())
        }
        Ok(Err(e)) | Err(e) => {
            state.vaults.forget(&entry.id);
            Err(e)
        }
    }
}

/// Creates a demo vault (fictional household, known password) and opens it.
#[tauri::command]
async fn create_demo_vault(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    let name = state.vaults.free_name("Démonstration");
    let entry = state.vaults.add(&name, true)?;
    let paths = state.vaults.paths(&entry);
    let created = tauri::async_runtime::spawn_blocking(move || {
        let store = Store::create(&paths, thunes_core::demo::PASSWORD)?;
        thunes_core::demo::populate(&store, Local::now().date_naive())?;
        Ok::<_, Error>(store)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()));
    match created {
        Ok(Ok(store)) => {
            opened(&app, &state, &entry, store);
            Ok(())
        }
        Ok(Err(e)) | Err(e) => {
            // Half-filled vault: we keep nothing of it.
            let _ = state.vaults.delete(&entry.id);
            state.vaults.forget(&entry.id);
            Err(e)
        }
    }
}

#[tauri::command(async)]
fn rename_vault(state: State<'_, AppState>, id: String, name: String) -> Result<()> {
    let e = state.vaults.rename(&id, &name)?;
    let mut cur = state.current.lock().expect("poisoned lock");
    if cur.as_ref().is_some_and(|c| c.id == id) {
        *cur = Some(e);
    }
    Ok(())
}

#[tauri::command(async)]
fn set_vault_reminders(state: State<'_, AppState>, id: String, on: bool) -> Result<()> {
    let e = state.vaults.set_locked_reminders(&id, on)?;
    let mut cur = state.current.lock().expect("poisoned lock");
    if cur.as_ref().is_some_and(|c| c.id == id) {
        *cur = Some(e);
    }
    Ok(())
}

/// Deletes a closed vault. Safeguard: its name retyped exactly.
#[tauri::command(async)]
fn delete_vault(state: State<'_, AppState>, id: String, confirm: String) -> Result<()> {
    let entry = state.vaults.get(&id)?;
    if state.is_unlocked() && state.current().is_some_and(|c| c.id == id) {
        return Err(Error::Invalid(
            "Ce coffre est ouvert : verrouille-le d'abord.".into(),
        ));
    }
    if confirm.trim().to_lowercase() != entry.name.to_lowercase() {
        return Err(Error::Invalid(format!(
            "Pour confirmer, retape exactement le nom du coffre : « {} ».",
            entry.name
        )));
    }
    state.vaults.delete(&id)
}

/// Writes an encrypted backup to the Documents folder and returns its path.
#[tauri::command(async)]
fn export_backup(app: AppHandle, state: State<'_, AppState>) -> Result<PathBuf> {
    let paths = state.paths()?;
    let bytes = state.with_store(|s| s.backup_bytes(&paths))?;
    let dir = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    std::fs::create_dir_all(&dir)?;
    // Several vaults: the vault's name goes into the file's name.
    let label = match state.current() {
        Some(e) if state.vaults.load().vaults.len() > 1 => {
            format!("-{}", thunes_core::vaults::slug(&e.name))
        }
        _ => String::new(),
    };
    let path = dir.join(format!(
        "thunes-sauvegarde{label}-{}.thunes",
        Local::now().format("%Y-%m-%d")
    ));
    std::fs::write(&path, bytes)?;
    state.with_store(|s| s.set_setting("last_backup", &Local::now().date_naive().to_string()))?;
    Ok(path)
}

#[tauri::command(async)]
fn last_backup(state: State<'_, AppState>) -> Result<Option<String>> {
    state.with_reader(|s| s.get_setting("last_backup"))
}

/// Restores a backup (verified with its password) into a new
/// vault, then opens it. No existing vault is touched.
#[tauri::command]
async fn restore_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    password: String,
    name: String,
) -> Result<()> {
    let entry = state.vaults.add_first(&name)?;
    let paths = state.vaults.paths(&entry);
    let restored = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        thunes_core::vault::restore_backup(&paths, &bytes, &password)?;
        Store::open(&paths, &password)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()));
    match restored {
        Ok(Ok(store)) => {
            opened(&app, &state, &entry, store);
            Ok(())
        }
        Ok(Err(e)) | Err(e) => {
            state.vaults.forget(&entry.id);
            Err(e)
        }
    }
}

/// Changes the vault's password: re-encrypted copy, replacement, reopening.
#[tauri::command]
async fn change_password(state: State<'_, AppState>, old: String, new: String) -> Result<()> {
    let old = zeroize::Zeroizing::new(old);
    let new = zeroize::Zeroizing::new(new);
    let paths = state.paths()?;
    state.with_store(|s| s.prepare_rekey(&paths, &old, &new))?;
    // The vault must be closed to replace its files.
    state.set_store(None);
    let store = tauri::async_runtime::spawn_blocking(move || {
        thunes_core::vault::finish_rekey(&paths)?;
        Store::open(&paths, &new)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    state.set_store(Some(store));
    Ok(())
}

/// Phone: leaving Thunes with the "back" button (the last changes go to
/// the synced copy on the way out).
#[tauri::command(async)]
fn quit_app(app: AppHandle) {
    device_sync::flush(&app);
    app.exit(0);
}

#[tauri::command(async)]
fn lock(app: AppHandle, state: State<'_, AppState>) {
    device_sync::flush(&app);
    state.set_store(None);
    dossier::wipe_open_files(&app);
}

#[tauri::command(async)]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>> {
    state.with_reader(|s| s.list_accounts())
}

#[tauri::command(async)]
fn create_account(state: State<'_, AppState>, input: NewAccount) -> Result<Account> {
    state.with_store(|s| s.create_account(&input))
}

#[tauri::command(async)]
fn update_account(
    state: State<'_, AppState>,
    id: i64,
    input: NewAccount,
    archived: bool,
) -> Result<Account> {
    state.with_store(|s| s.update_account(id, &input, archived))
}

#[tauri::command(async)]
fn delete_account(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| sync::delete_account(s, id))
}

#[tauri::command(async)]
fn list_valuations(state: State<'_, AppState>, account_id: i64) -> Result<Vec<Valuation>> {
    state.with_reader(|s| s.list_valuations(account_id))
}

/// An account's page: recomputed balance, monthly balances, movements separately.
#[tauri::command(async)]
fn account_history(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<thunes_core::history::AccountHistory> {
    state.with_reader(|s| s.account_history(account_id, chrono::Local::now().date_naive()))
}

#[tauri::command(async)]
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

#[tauri::command(async)]
fn delete_valuation(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_valuation(id))
}

/// Today's contribution: the total paid in accumulates on its own; without a known
/// value, Thunes estimates it.
#[tauri::command(async)]
fn add_deposit(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    amount_cents: Cents,
    value_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| s.add_deposit(account_id, date, amount_cents, value_cents))
}

/// Line whose value is unknown (« je ne sais pas », "I don't know"): it will be estimated.
#[tauri::command(async)]
fn set_unknown_value(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    invested_cents: Cents,
) -> Result<Valuation> {
    state.with_store(|s| s.set_unknown_value(account_id, date, invested_cents))
}

#[tauri::command(async)]
fn update_valuation(
    state: State<'_, AppState>,
    id: i64,
    date: NaiveDate,
    value_cents: Option<Cents>,
    invested_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| s.update_valuation(id, date, value_cents, invested_cents))
}

/// Turns « versements du jour » (today's contributions) entered by mistake into a running total.
#[tauri::command(async)]
fn cumulate_invested(state: State<'_, AppState>, account_id: i64) -> Result<()> {
    state.with_store(|s| s.cumulate_invested(account_id))
}

/// Dashboard of a scope (people, asset types); without a
/// scope, the whole household.
#[tauri::command(async)]
fn get_dashboard(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Dashboard> {
    state.with_reader(|s| s.dashboard(&scope.unwrap_or_default(), Local::now().date_naive()))
}

// ------------------------------------------------------------------ real estate

#[tauri::command(async)]
fn create_property(
    state: State<'_, AppState>,
    name: String,
    institution: String,
    property: Property,
) -> Result<Property> {
    state.with_store(|s| s.create_property(&name, &institution, &property))
}

#[tauri::command(async)]
fn update_property(
    state: State<'_, AppState>,
    account_id: i64,
    name: String,
    institution: String,
    archived: bool,
    property: Property,
) -> Result<Property> {
    state.with_store(|s| s.update_property(account_id, &name, &institution, archived, &property))
}

#[tauri::command(async)]
fn list_properties(state: State<'_, AppState>) -> Result<Vec<Property>> {
    state.with_reader(|s| s.list_properties())
}

#[tauri::command(async)]
fn get_property_report(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<Option<PropertyReport>> {
    state.with_store(|s| match s.get_property(account_id)? {
        Some(_) => s
            .property_report(account_id, Local::now().date_naive())
            .map(Some),
        None => Ok(None),
    })
}

/// « Et si je remboursais ? » (what if I repaid?): simulation of an early repayment, without saving anything.
#[tauri::command(async)]
fn loan_prepay_simulation(
    state: State<'_, AppState>,
    account_id: i64,
    index: usize,
    amount_cents: i64,
    keep_payment: bool,
) -> Result<thunes_core::loan::PrepaySimulation> {
    state.with_store(|s| {
        let p = s
            .get_property(account_id)?
            .ok_or_else(|| Error::Invalid("Bien introuvable.".into()))?;
        let loan = p
            .loans
            .get(index)
            .ok_or_else(|| Error::Invalid("Prêt introuvable.".into()))?;
        Ok(thunes_core::loan::simulate_prepayment(
            loan,
            Local::now().date_naive(),
            amount_cents,
            keep_payment,
        ))
    })
}

/// Preview of a loan while it is being entered (schedule, total cost, APR (TAEG)).
#[tauri::command(async)]
fn loan_preview(loan: Loan) -> Result<LoanSummary> {
    thunes_core::loan::validate(&loan)?;
    Ok(thunes_core::loan::summary(
        0,
        &loan,
        Local::now().date_naive(),
    ))
}

/// Reads the bank's amortization schedule, without saving anything.
#[tauri::command]
async fn loan_table_preview(
    file_name: String,
    bytes: Vec<u8>,
    first_due: NaiveDate,
) -> Result<ParsedTable> {
    tauri::async_runtime::spawn_blocking(move || {
        // pdf-extract may panic on a malformed PDF: error, not an app crash
        std::panic::catch_unwind(|| thunes_core::loan_table::parse(&file_name, &bytes, first_due))
            .unwrap_or_else(|_| Err(Error::Invalid("Ce PDF est illisible.".into())))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command(async)]
fn market_imports(state: State<'_, AppState>) -> Result<Vec<MarketImport>> {
    state.with_store(|s| s.market_imports())
}

#[tauri::command(async)]
fn market_communes(state: State<'_, AppState>, departement: String) -> Result<Vec<Commune>> {
    let dep = dvf::normalize_department(&departement)?;
    state.with_store(|s| s.market_communes(&dep))
}

#[derive(Clone, Serialize)]
struct MarketProgress {
    departement: String,
    year: i32,
    step: usize,
    steps: usize,
}

/// Downloads a département's sales (one file per year, on the order of
/// a few tens of MB), derives the median prices per m² and stores them in
/// the vault. Only the département code is sent to data.gouv.fr.
#[tauri::command]
async fn import_market_prices(
    app: AppHandle,
    state: State<'_, AppState>,
    departement: String,
) -> Result<MarketImport> {
    let dep = dvf::normalize_department(&departement)?;
    let this_year = Local::now().year();
    let years: Vec<i32> = (this_year - 6..=this_year).collect();

    let client = reqwest::Client::new();
    let mut files = Vec::new();
    for (i, year) in years.iter().enumerate() {
        let _ = app.emit(
            "market-progress",
            MarketProgress {
                departement: dep.clone(),
                year: *year,
                step: i + 1,
                steps: years.len(),
            },
        );
        let url = dvf::department_url(*year, &dep);
        let net =
            |e: reqwest::Error| Error::Invalid(format!("téléchargement impossible ({year}) : {e}"));
        let resp = client.get(&url).send().await.map_err(net)?;
        // year not (yet, or no longer) published
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let bytes = resp
            .error_for_status()
            .map_err(net)?
            .bytes()
            .await
            .map_err(net)?;
        files.push((*year, bytes));
    }

    // Decompression and aggregation off the main thread.
    let (stats, found) = tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let mut agg = dvf::Aggregator::new();
        let mut found = Vec::new();
        for (year, bytes) in files {
            let reader = flate2::read::MultiGzDecoder::new(&bytes[..]);
            agg.add_csv(std::io::BufReader::new(reader))?;
            found.push(year);
        }
        Ok((agg.finish(), found))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;

    if found.is_empty() {
        return Err(Error::Invalid(format!(
            "aucune donnée DVF disponible pour le département {dep}"
        )));
    }
    state.with_store(|s| {
        s.replace_market_prices(&dep, &found, &stats)?;
        s.market_imports()?
            .into_iter()
            .find(|m| m.departement == dep)
            .ok_or(Error::NotFound)
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![background::MINIMIZED_ARG]),
        ));
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(tauri_plugin_android_fs::init())
        .plugin(tauri_plugin_notification::init());
    builder
        .manage(update::Updates::default())
        .manage(dragdrop::Dropped::default())
        .on_window_event(|w, e| {
            dragdrop::on_window_event(w, e);
            background::on_window_event(w, e);
        })
        .setup(|app| {
            // ~/.local/share/fr.thunes.app on Ubuntu
            let dir = app.path().app_data_dir()?;
            app.manage(AppState::new(Vaults::new(&dir), None, None));
            // Plaintext copies of documents opened during a previous session.
            dossier::wipe_open_files(app.handle());
            app.manage(background::Background::load(&dir));
            app.manage(device_sync::DeviceSync::default());
            background::setup(app.handle());
            device_sync::setup(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_status,
            unlock,
            create_vault,
            create_demo_vault,
            rename_vault,
            set_vault_reminders,
            delete_vault,
            lock,
            export_backup,
            last_backup,
            restore_backup,
            change_password,
            list_accounts,
            create_account,
            update_account,
            delete_account,
            list_valuations,
            set_valuation,
            account_history,
            delete_valuation,
            add_deposit,
            set_unknown_value,
            update_valuation,
            cumulate_invested,
            get_dashboard,
            create_property,
            list_properties,
            update_property,
            get_property_report,
            loan_prepay_simulation,
            loan_preview,
            loan_table_preview,
            market_imports,
            market_communes,
            import_market_prices,
            import::import_preview,
            import::import_commit,
            import::list_imports,
            import::undo_import,
            import::misread_imports,
            import::list_operations,
            import::import_batch_read,
            import::import_batch_analyze,
            sync::list_links,
            sync::delete_link,
            sync::add_coinbase,
            sync::add_binance,
            securities::positions_view,
            securities::security_search,
            securities::position_save,
            securities::position_delete,
            securities::securities_set_cash,
            securities::security_update,
            securities::security_set_price,
            securities::quotes_refresh,
            fx::fx_currencies,
            fx::fx_summary,
            fx::fx_refresh,
            fx::set_account_currency,
            fx::set_fx_rate,
            securities::securities_import_preview,
            securities::securities_import_commit,
            securities::sec_txs,
            securities::sec_tx_delete,
            securities::portfolio_allocation,
            crypto::crypto_view,
            crypto::crypto_import_preview,
            crypto::crypto_import,
            crypto::crypto_refresh,
            crypto::crypto_set_price,
            crypto::crypto_review,
            crypto::crypto_set_platform,
            crypto::crypto_forget_platform,
            crypto::crypto_use_history,
            crypto::crypto_add_manual,
            crypto::crypto_delete_manual,
            sync::bank_setup,
            sync::bank_authorize,
            sync::bank_complete,
            sync::sync_link,
            sync::sync_all,
            sync::sync_selected,
            sync::sync_targets,
            sync::bank_fetch_history,
            sync::bank_accounts,
            sync::set_bank_account_followed,
            operations::operations_overview,
            operations::set_months_without_statement,
            operations::set_operations_category,
            operations::custom_categories,
            operations::save_custom_category,
            operations::delete_custom_category,
            operations::preview_category_rule,
            operations::save_category_rule,
            operations::set_operation_note,
            operations::set_operation_splits,
            operations::edit_operations_tags,
            operations::set_operations_exceptional,
            operations::exceptional_suggestions,
            operations::rename_tag,
            operations::operations_review,
            operations::mark_operations_reviewed,
            operations::dismiss_rule_suggestion,
            projections::projection_context,
            projections::save_scenarios,
            projections::run_projections,
            retirement::retirement_overview,
            retirement::retirement_preview,
            retirement::save_retirement_record,
            retirement::set_budget_pension,
            retirement::retirement_read,
            finance::finance_profile,
            finance::save_finance_profile,
            finance::usages,
            finance::set_usages,
            finance::account_meta,
            finance::set_account_meta,
            finance::fee_estimate,
            finance::typical_fee,
            finance::fee_cost,
            finance::delete_category_rule,
            finance::finance_indicators,
            recap::monthly_recap,
            recap::cash_flow,
            recap::set_income_earner,
            recap::spending_pace,
            reconcile::reconcile_overview,
            reconcile::reconcile_month,
            reconcile::reconcile_update,
            reconcile::reconcile_validate,
            reconcile::reconcile_reopen,
            gaps::data_gaps,
            gaps::dismiss_data_gap,
            people::list_persons,
            people::person_kinships,
            people::create_person,
            people::update_person,
            people::delete_person,
            people::person_photos,
            people::set_person_photo,
            people::delete_person_photo,
            people::get_account_owners,
            people::set_account_owners,
            people::get_usufruct_reversion,
            people::get_owner_periods,
            people::delete_owner_period,
            people::list_bequests,
            people::save_bequest,
            people::delete_bequest,
            people::transmission_report,
            people::save_donation,
            people::delete_donation,
            people::simulate_gift,
            people::life_insurance_report,
            people::death_cover_report,
            people::save_death_cover,
            people::delete_death_cover,
            people::succession_report,
            people::transmission_overview,
            people::set_couple_setup,
            people::save_life_contract,
            people::standard_clause,
            people::couple_union,
            people::set_couple_union,
            people::plan_gift,
            people::record_gift,
            people::account_dismemberment,
            joint::joint_overview,
            joint::save_joint_settings,
            joint::joint_preview,
            joint::save_joint_plan,
            joint::delete_joint_plan,
            joint::set_joint_paid,
            passive::passive_income,
            salary::salary_overview,
            projects::projects_overview,
            projects::save_project,
            projects::delete_project,
            projects::add_to_project,
            projects::set_project_done,
            projects::project_checks,
            projects::provision_preview,
            standing::standing_overview,
            standing::list_standing_orders,
            standing::save_standing_order,
            standing::delete_standing_order,
            standing::dismiss_standing_suggestion,
            standing::standing_checks,
            salary::save_payslip,
            salary::delete_payslip,
            salary::payslip_checks,
            salary::payslip_era,
            salary::save_pay_extra,
            salary::delete_pay_extra,
            salary::payslip_read,
            salary::payslip_queue,
            salary::enqueue_payslips,
            salary::set_payslip_queue,
            drafts::pending_work,
            drafts::get_draft,
            drafts::save_draft,
            drafts::delete_draft,
            salary::link_salary_budget,
            salary::tax_notice,
            salary::per_verdict,
            declaration::declaration_guide,
            declaration::declaration_check,
            declaration::declaration_set_op,
            salary::household_tax_estimate,
            salary::rules_info,
            salary::rules_refresh,
            salary::rule_changes,
            salary::set_tax_notice,
            salary::tax_notice_read,
            salary::is_tax_notice,
            freelance::freelance_overview,
            freelance::save_activity,
            freelance::delete_activity,
            freelance::save_invoice,
            freelance::delete_invoice,
            freelance::set_invoice_paid,
            freelance::invoice_checks,
            freelance::next_invoice_number,
            freelance::invoice_read,
            freelance::invoice_queue,
            freelance::enqueue_invoices,
            freelance::set_invoice_queue,
            freelance::link_freelance_budget,
            dragdrop::read_dropped_file,
            dossier::documents_list,
            dossier::document_add,
            dossier::document_update,
            dossier::document_delete,
            dossier::document_open,
            dossier::document_save_copy,
            dossier::dossier_view,
            dossier::dossier_save,
            dossier::dossier_print,
            dossier::dossier_seal,
            bilan::bilan_preview,
            bilan::bilan_export,
            bilan::bilan_open,
            background::background_settings,
            background::set_background_settings,
            background::discreet_mode,
            background::set_discreet_mode,
            background::set_autostart,
            background::test_reminder,
            update::update_check,
            update::update_install,
            assistant::assistant_settings,
            assistant::assistant_save,
            assistant::assistant_detect,
            assistant::assistant_ask,
            assistant::assistant_accounts,
            assistant::assistant_test,
            assistant::assistant_stop,
            drafts::assistant_conversations,
            drafts::assistant_conversation,
            drafts::assistant_save_conversation,
            drafts::assistant_rename_conversation,
            drafts::assistant_delete_conversation,
            drafts::assistant_clear_conversations,
            device_sync::device_sync_status,
            device_sync::device_sync_link,
            device_sync::device_sync_unlink,
            device_sync::device_sync_now,
            device_sync::device_sync_update,
            device_sync::device_sync_resolve,
            device_sync::device_sync_pick_existing,
            device_sync::open_synced_vault,
            device_sync::save_backup_as,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while launching Thunes")
        .run(|_app, _event| {
            // Quitting: the last changes go to the synced copy.
            if let tauri::RunEvent::ExitRequested { .. } = _event {
                device_sync::flush(_app);
            }
            // macOS: clicking the Dock icon reopens the hidden window
            // (closed with Thunes still running in the menu bar).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                background::show_window(_app);
            }
        });
}
