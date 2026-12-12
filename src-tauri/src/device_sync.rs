//! Same vault on several devices through a synced copy (see
//! `thunes_core::vault_sync`): choosing the copy's location, exchanges at
//! opening, after changes and when closing, conflicts.
//!
//! On a computer the copy is a file chosen with the system dialog (in a
//! folder synced by Google Drive, Dropbox, Nextcloud, Syncthing…). On
//! Android it is a document chosen in the system picker, where cloud storage
//! apps appear; access is kept across restarts.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Local;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use thunes_core::vault::{self, VaultPaths};
#[cfg(target_os = "android")]
use thunes_core::vault_sync::Stamp;
use thunes_core::vault_sync::{self, FileRemote, Plan, Remote, SyncState};
use thunes_core::vaults::VaultEntry;
use thunes_core::{Error, Result, Store};

use crate::AppState;

/// Pause between two looks at the copy while the vault is open.
const TICK: Duration = Duration::from_secs(20);
/// Suggested file name for a new copy.
const FILE_NAME: &str = "thunes-coffre.thunes";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Not linked to a copy.
    #[default]
    Off,
    /// Copy and vault hold the same thing.
    UpToDate,
    /// Local changes waiting to be written to the copy.
    Pending,
    /// The copy cannot be reached right now: work goes on locally.
    Offline,
    /// Another device wrote a newer copy; this vault has no change of its own.
    RemoteNewer,
    /// Both changed: the user chooses.
    Conflict,
}

#[derive(Default)]
pub struct DeviceSync {
    /// Write count of the open vault at the last exchange (or at opening).
    baseline: Mutex<u64>,
    /// Write count at the previous look: changes are sent once they settle
    /// (no new write for one look), not after every keystroke.
    last_seen: Mutex<u64>,
    /// The other device's copy, waiting for the user (newer copy or conflict).
    waiting: Mutex<Option<Vec<u8>>>,
    phase: Mutex<Phase>,
    message: Mutex<Option<String>>,
    busy: AtomicBool,
}

#[derive(Clone, Serialize)]
pub struct SyncView {
    phase: Phase,
    /// Name of the copy's file.
    label: Option<String>,
    /// Where it is (path on a computer; empty on a phone, where the
    /// location is a system reference with no meaning to the user).
    location: Option<String>,
    last_sync: Option<String>,
    message: Option<String>,
    /// A phone (system picker) rather than a computer (file dialog).
    mobile: bool,
}

// ------------------------------------------------------------------ where the copy is

/// Android: a document of the storage access framework, stored as the
/// plugin's JSON reference.
#[cfg(target_os = "android")]
struct DocumentRemote<R: Runtime> {
    app: AppHandle<R>,
    uri: tauri_plugin_android_fs::FileUri,
}

#[cfg(target_os = "android")]
impl<R: Runtime> Remote for DocumentRemote<R> {
    fn stamp(&self) -> Result<Option<Stamp>> {
        use tauri_plugin_android_fs::{AndroidFsExt, Entry};
        match self
            .app
            .android_fs()
            .get_info(&self.uri)
            .map_err(android_err)?
        {
            Entry::File {
                len, last_modified, ..
            } => Ok(Some(Stamp {
                len,
                modified: last_modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_millis() as i64)
                    .filter(|s| *s > 0),
            })),
            _ => Err(Error::Invalid("ce n'est pas un fichier".into())),
        }
    }

    fn read(&self) -> Result<Vec<u8>> {
        use tauri_plugin_android_fs::AndroidFsExt;
        self.app.android_fs().read(&self.uri).map_err(android_err)
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        use tauri_plugin_android_fs::AndroidFsExt;
        self.app
            .android_fs()
            .write(&self.uri, bytes)
            .map_err(android_err)
    }
}

#[cfg(target_os = "android")]
fn android_err(e: impl std::fmt::Display) -> Error {
    Error::Invalid(e.to_string())
}

fn remote_for<R: Runtime>(app: &AppHandle<R>, st: &SyncState) -> Box<dyn Remote> {
    #[cfg(target_os = "android")]
    if let Ok(uri) = tauri_plugin_android_fs::FileUri::from_json_str(&st.target) {
        return Box::new(DocumentRemote {
            app: app.clone(),
            uri,
        });
    }
    let _ = app;
    Box::new(FileRemote(st.target.clone().into()))
}

/// Location chosen by the user: (target as stored, name shown).
struct Picked {
    target: String,
    label: String,
}

/// Asks where to create the copy (file that does not exist yet, or to replace).
async fn pick_new(app: &AppHandle) -> Result<Option<Picked>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_android_fs::AndroidFsExt;
        let api = app.android_fs_async();
        let picker = api.file_picker();
        let Some(uri) = picker
            .save_file(None, FILE_NAME, Some("application/octet-stream"), false)
            .await
            .map_err(android_err)?
        else {
            return Ok(None);
        };
        let _ = picker.persist_uri_permission(&uri).await;
        let label = api
            .get_name(&uri)
            .await
            .unwrap_or_else(|_| FILE_NAME.into());
        Ok(Some(Picked {
            target: uri.to_json_string().map_err(android_err)?,
            label,
        }))
    }
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;
        let app = app.clone();
        let picked = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Où enregistrer la copie synchronisée de ton coffre ?")
                .add_filter("Coffre Thunes", &["thunes"])
                .set_file_name(FILE_NAME)
                .blocking_save_file()
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(picked.and_then(|p| p.into_path().ok()).map(|mut p| {
            if p.extension().is_none() {
                p.set_extension("thunes");
            }
            Picked {
                label: file_label(&p),
                target: p.to_string_lossy().into_owned(),
            }
        }))
    }
}

/// Asks for an existing copy (written by another device).
async fn pick_existing(app: &AppHandle) -> Result<Option<Picked>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_android_fs::AndroidFsExt;
        let api = app.android_fs_async();
        let picker = api.file_picker();
        let Some(uri) = picker
            .pick_file(None, &["*/*"], false)
            .await
            .map_err(android_err)?
        else {
            return Ok(None);
        };
        let _ = picker.persist_uri_permission(&uri).await;
        let label = api.get_name(&uri).await.unwrap_or_else(|_| "coffre".into());
        Ok(Some(Picked {
            target: uri.to_json_string().map_err(android_err)?,
            label,
        }))
    }
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;
        let app = app.clone();
        let picked = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Choisis la copie synchronisée de ton coffre")
                .add_filter("Coffre Thunes", &["thunes"])
                .blocking_pick_file()
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(picked.and_then(|p| p.into_path().ok()).map(|p| Picked {
            label: file_label(&p),
            target: p.to_string_lossy().into_owned(),
        }))
    }
}

#[cfg(desktop)]
fn file_label(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ state

fn set_phase<R: Runtime>(app: &AppHandle<R>, phase: Phase, message: Option<String>) {
    let ds = app.state::<DeviceSync>();
    *ds.phase.lock().expect("poisoned lock") = phase;
    *ds.message.lock().expect("poisoned lock") = message;
    let _ = app.emit("device-sync", view(app));
}

fn view<R: Runtime>(app: &AppHandle<R>) -> SyncView {
    let state = app.state::<AppState>();
    let ds = app.state::<DeviceSync>();
    let st = state.vault_dir().and_then(|d| SyncState::load(&d));
    let phase = if st.is_some() {
        *ds.phase.lock().expect("poisoned lock")
    } else {
        Phase::Off
    };
    SyncView {
        phase,
        label: st.as_ref().map(|s| s.label.clone()),
        location: st
            .as_ref()
            .filter(|s| !s.target.starts_with('{'))
            .map(|s| s.target.clone()),
        last_sync: st.and_then(|s| s.last_sync),
        message: ds.message.lock().expect("poisoned lock").clone(),
        mobile: cfg!(mobile),
    }
}

/// The open vault as a backup, and its write count when read.
fn snapshot(state: &AppState) -> Result<(Vec<u8>, u64)> {
    let paths = state.open_paths()?;
    state.with_store(|s| {
        let count = s.write_count();
        Ok((s.backup_bytes(&paths)?, count))
    })
}

/// Keeps a version that the user did not choose as a separate vault:
/// nothing is ever lost in a conflict.
fn keep_copy<R: Runtime>(
    app: &AppHandle<R>,
    base: &str,
    what: &str,
    bytes: &[u8],
) -> Result<VaultEntry> {
    let state = app.state::<AppState>();
    let stamp = Local::now().format("%d/%m %Hh%M");
    let short: String = base.chars().take(14).collect();
    let name = state
        .vaults()
        .free_name(&format!("{short} ({what} {stamp})"));
    let entry = state.vaults().add(&name, false)?;
    if let Err(e) = vault::install_backup(&state.vaults().paths(&entry), bytes) {
        let _ = state.vaults().delete(&entry.id);
        state.vaults().forget(&entry.id);
        return Err(e);
    }
    Ok(entry)
}

// ------------------------------------------------------------------ opening

/// What was found before opening, to finish once the vault is open.
pub(crate) enum Opening {
    NotLinked,
    UpToDate,
    Push,
    Offline(String),
    Conflict(Vec<u8>),
}

/// Before opening a vault: takes the newer copy if another device wrote
/// one (checked with the password), notes a conflict otherwise.
pub(crate) fn before_open<R: Runtime>(
    app: &AppHandle<R>,
    paths: &VaultPaths,
    dir: &std::path::Path,
    password: &str,
) -> Result<Opening> {
    let Some(mut st) = SyncState::load(dir) else {
        return Ok(Opening::NotLinked);
    };
    let remote = remote_for(app, &st);
    let local = vault_sync::closed_local(paths)?;
    Ok(
        match vault_sync::plan(&st, remote.as_ref(), local.as_deref()) {
            Plan::UpToDate => Opening::UpToDate,
            Plan::Push => Opening::Push,
            Plan::Unreachable(why) => Opening::Offline(why),
            Plan::Conflict(bytes) => Opening::Conflict(bytes),
            Plan::Pull(bytes) => match vault::restore_backup(paths, &bytes, password) {
                Ok(()) => {
                    st.record(&bytes, remote.stamp().ok().flatten());
                    st.save(dir)?;
                    Opening::UpToDate
                }
                // The other device changed the password: this one is kept,
                // and the user chooses (the other version needs its own password).
                Err(Error::WrongPassword) => Opening::Conflict(bytes),
                Err(e) => return Err(e),
            },
        },
    )
}

/// Once the vault is open: what opening wrote (figures refreshed) is not a
/// change of the user's; then pending changes go to the copy.
pub(crate) fn after_open<R: Runtime>(app: &AppHandle<R>, opening: Opening) {
    let ds = app.state::<DeviceSync>();
    *ds.waiting.lock().expect("poisoned lock") = None;
    let state = app.state::<AppState>();
    let Some(dir) = state.vault_dir() else { return };
    let Some(mut st) = SyncState::load(&dir) else {
        set_phase(app, Phase::Off, None);
        return;
    };
    let Ok((bytes, count)) = snapshot(&state) else {
        return;
    };
    *ds.baseline.lock().expect("poisoned lock") = count;
    match opening {
        Opening::NotLinked => {}
        Opening::UpToDate => {
            st.local_hash = Some(vault_sync::hash(&bytes));
            let _ = st.save(&dir);
            set_phase(app, Phase::UpToDate, None);
        }
        Opening::Push => {
            set_phase(app, Phase::Pending, None);
            push_now(app, false);
        }
        Opening::Offline(why) => set_phase(app, Phase::Offline, Some(why)),
        Opening::Conflict(theirs) => {
            *ds.waiting.lock().expect("poisoned lock") = Some(theirs);
            set_phase(app, Phase::Conflict, None);
        }
    }
}

// ------------------------------------------------------------------ while open

/// Writes local changes to the copy (`force`: even over the other device's
/// work, the user chose so). Returns the phase reached.
fn push_now<R: Runtime>(app: &AppHandle<R>, force: bool) -> Phase {
    let state = app.state::<AppState>();
    let ds = app.state::<DeviceSync>();
    let Some(dir) = state.vault_dir() else {
        return Phase::Off;
    };
    let Some(mut st) = SyncState::load(&dir) else {
        return Phase::Off;
    };
    let Ok((bytes, count)) = snapshot(&state) else {
        return Phase::Off;
    };
    let remote = remote_for(app, &st);
    match vault_sync::push(&mut st, remote.as_ref(), &bytes, force) {
        Ok(None) => {
            let _ = st.save(&dir);
            *ds.baseline.lock().expect("poisoned lock") = count;
            set_phase(app, Phase::UpToDate, None);
            Phase::UpToDate
        }
        Ok(Some(theirs)) => {
            *ds.waiting.lock().expect("poisoned lock") = Some(theirs);
            set_phase(app, Phase::Conflict, None);
            Phase::Conflict
        }
        Err(e) => {
            set_phase(app, Phase::Offline, Some(e.to_string()));
            Phase::Offline
        }
    }
}

/// One look: local changes go out (`eager`: right away, otherwise once they
/// settle), a newer copy is announced.
pub(crate) fn check<R: Runtime>(app: &AppHandle<R>, eager: bool) {
    let state = app.state::<AppState>();
    let ds = app.state::<DeviceSync>();
    if !state.is_unlocked() || ds.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let phase = *ds.phase.lock().expect("poisoned lock");
    if matches!(phase, Phase::Conflict | Phase::RemoteNewer) {
        // Waiting for the user's choice: no writing in either direction.
        ds.busy.store(false, Ordering::SeqCst);
        return;
    }
    let Some(dir) = state.vault_dir() else {
        ds.busy.store(false, Ordering::SeqCst);
        return;
    };
    if let Some(st) = SyncState::load(&dir) {
        let count = state.with_store(|s| Ok(s.write_count())).unwrap_or(0);
        let changed = count != *ds.baseline.lock().expect("poisoned lock");
        let settled =
            std::mem::replace(&mut *ds.last_seen.lock().expect("poisoned lock"), count) == count;
        if changed && !eager && !settled {
            // Still being edited: sent at the next look.
            if phase != Phase::Pending {
                set_phase(app, Phase::Pending, None);
            }
        } else if changed || phase == Phase::Pending || phase == Phase::Offline {
            push_now(app, false);
        } else {
            let remote = remote_for(app, &st);
            // Nothing changed here: the local vault is what was last exchanged.
            match remote_change(&st, remote.as_ref()) {
                Ok(Some(theirs)) => {
                    *ds.waiting.lock().expect("poisoned lock") = Some(theirs);
                    set_phase(app, Phase::RemoteNewer, None);
                }
                Ok(None) => {}
                Err(e) => set_phase(app, Phase::Offline, Some(e.to_string())),
            }
        }
    }
    ds.busy.store(false, Ordering::SeqCst);
}

/// The copy holds something else than at the last exchange.
fn remote_change(st: &SyncState, remote: &dyn Remote) -> Result<Option<Vec<u8>>> {
    let Some(stamp) = remote.stamp()? else {
        return Ok(None);
    };
    if st.remote_stamp == Some(stamp) && stamp.modified.is_some() {
        return Ok(None);
    }
    let bytes = remote.read()?;
    let h = vault_sync::hash(&bytes);
    if st.remote_hash.as_deref() == Some(h.as_str()) || !vault::is_backup(&bytes) {
        return Ok(None);
    }
    Ok(Some(bytes))
}

/// Before closing the vault (lock, switch, quit): pending changes go out.
pub(crate) fn flush<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let ds = app.state::<DeviceSync>();
    if !state.is_unlocked() {
        return;
    }
    let count = state.with_store(|s| Ok(s.write_count())).unwrap_or(0);
    let phase = *ds.phase.lock().expect("poisoned lock");
    let changed = count != *ds.baseline.lock().expect("poisoned lock");
    if (changed || phase == Phase::Pending)
        && !matches!(phase, Phase::Conflict | Phase::RemoteNewer | Phase::Off)
    {
        push_now(app, false);
    }
}

/// Background loop: one look every 20 seconds while a linked vault is open.
pub fn setup(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            check(&app, false);
        }
    });
}

/// Replaces the open vault with `bytes` (the other device's version) and
/// reopens it. Same password (same salt): reopened with the key in memory;
/// otherwise the vault is locked and the other password is asked.
fn replace_open_vault<R: Runtime>(app: &AppHandle<R>, bytes: &[u8]) -> Result<bool> {
    let state = app.state::<AppState>();
    let paths = state.open_paths()?;
    let dir = state
        .vault_dir()
        .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
    let key = state.with_store(|s| Ok(s.key()))?;
    let same_salt = std::fs::read(&paths.salt)
        .ok()
        .is_some_and(|salt| vault::backup_salt(bytes) == Some(salt.as_slice()));
    state.set_store(None);
    vault::install_backup(&paths, bytes)?;
    if let Some(mut st) = SyncState::load(&dir) {
        let remote = remote_for(app, &st);
        st.record(bytes, remote.stamp().ok().flatten());
        st.save(&dir)?;
    }
    *app.state::<DeviceSync>()
        .waiting
        .lock()
        .expect("poisoned lock") = None;
    match key.filter(|_| same_salt) {
        Some(key) => {
            let store = Store::open_with_key(&paths, &key)?;
            state.set_store(Some(store));
            AppState::warm_readers(app);
            after_open(app, Opening::UpToDate);
            Ok(true)
        }
        None => {
            set_phase(app, Phase::Off, None);
            let _ = app.emit("vault-locked", ());
            Ok(false)
        }
    }
}

// ------------------------------------------------------------------ commands

#[tauri::command(async)]
pub fn device_sync_status(app: AppHandle) -> SyncView {
    view(&app)
}

/// Links the open vault to a new copy chosen by the user, and writes it.
/// A Thunes copy already at that place (another vault, or an older
/// version) is kept as a separate vault before being replaced.
#[tauri::command]
pub async fn device_sync_link(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<SyncView>> {
    let Some(picked) = pick_new(&app).await? else {
        return Ok(None);
    };
    let dir = state
        .vault_dir()
        .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
    let name = state.current().map(|e| e.name).unwrap_or_default();
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        let mut st = SyncState {
            target: picked.target,
            label: picked.label,
            ..Default::default()
        };
        let remote = remote_for(&app2, &st);
        if let Ok(old) = remote.read() {
            if vault::is_backup(&old) {
                keep_copy(&app2, &name, "copie remplacée", &old)?;
            }
        }
        let (bytes, count) = snapshot(&app2.state::<AppState>())?;
        vault_sync::push(&mut st, remote.as_ref(), &bytes, true)?;
        st.save(&dir)?;
        *app2
            .state::<DeviceSync>()
            .baseline
            .lock()
            .expect("poisoned lock") = count;
        set_phase(&app2, Phase::UpToDate, None);
        Ok(())
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    Ok(Some(view(&app)))
}

/// Stops syncing this vault (the copy stays where it is, untouched).
#[tauri::command(async)]
pub fn device_sync_unlink(app: AppHandle, state: State<'_, AppState>) -> Result<SyncView> {
    let dir = state
        .vault_dir()
        .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
    SyncState::remove(&dir);
    *app.state::<DeviceSync>()
        .waiting
        .lock()
        .expect("poisoned lock") = None;
    set_phase(&app, Phase::Off, None);
    Ok(view(&app))
}

/// « Synchroniser maintenant », and when the app goes to the background.
#[tauri::command(async)]
pub fn device_sync_now(app: AppHandle) -> SyncView {
    check(&app, true);
    view(&app)
}

/// Takes the newer copy written by another device (no local change).
/// `true`: reopened; `false`: locked, the other password is needed.
#[tauri::command(async)]
pub fn device_sync_update(app: AppHandle) -> Result<bool> {
    take_newer(&app)
}

fn take_newer<R: Runtime>(app: &AppHandle<R>) -> Result<bool> {
    let app = app.clone();
    let theirs = app
        .state::<DeviceSync>()
        .waiting
        .lock()
        .expect("poisoned lock")
        .clone()
        .ok_or_else(|| Error::Invalid("Aucune nouvelle version en attente.".into()))?;
    // Changes made here meanwhile: this is now a conflict, the user chooses.
    let state = app.state::<AppState>();
    let count = state.with_store(|s| Ok(s.write_count()))?;
    if count
        != *app
            .state::<DeviceSync>()
            .baseline
            .lock()
            .expect("poisoned lock")
    {
        set_phase(&app, Phase::Conflict, None);
        return Err(Error::Invalid(
            "Tu as modifié ce coffre entre-temps : choisis quelle version garder.".into(),
        ));
    }
    replace_open_vault(&app, &theirs)
}

/// Conflict: `keep` = "this" (this device's version continues, the other
/// is kept as a separate vault) or "other" (the reverse).
/// `true`: vault reopened; `false`: locked, the other password is needed.
#[tauri::command(async)]
pub fn device_sync_resolve(app: AppHandle, keep: String) -> Result<bool> {
    resolve(&app, &keep)
}

fn resolve<R: Runtime>(app: &AppHandle<R>, keep: &str) -> Result<bool> {
    let app = app.clone();
    let ds = app.state::<DeviceSync>();
    let theirs = ds
        .waiting
        .lock()
        .expect("poisoned lock")
        .clone()
        .ok_or_else(|| Error::Invalid("Aucun conflit en attente.".into()))?;
    let state = app.state::<AppState>();
    let name = state.current().map(|e| e.name).unwrap_or_default();
    match keep {
        "this" => {
            keep_copy(&app, &name, "autre appareil", &theirs)?;
            *ds.waiting.lock().expect("poisoned lock") = None;
            *ds.phase.lock().expect("poisoned lock") = Phase::Pending;
            match push_now(&app, true) {
                Phase::UpToDate => Ok(true),
                _ => Err(Error::Invalid(
                    ds.message
                        .lock()
                        .expect("poisoned lock")
                        .clone()
                        .unwrap_or_else(|| "La copie n'a pas pu être écrite.".into()),
                )),
            }
        }
        "other" => {
            let (mine, _) = snapshot(&state)?;
            keep_copy(&app, &name, "cet appareil", &mine)?;
            replace_open_vault(&app, &theirs)
        }
        _ => Err(Error::Invalid("choix inconnu".into())),
    }
}

/// Opening screen: chooses a copy written by another device. Nothing is
/// read yet (the password comes next).
#[tauri::command]
pub async fn device_sync_pick_existing(app: AppHandle) -> Result<Option<PickedView>> {
    Ok(pick_existing(&app).await?.map(|p| PickedView {
        target: p.target,
        label: p.label,
    }))
}

#[derive(Serialize)]
pub struct PickedView {
    target: String,
    label: String,
}

/// Opening screen: adds the chosen copy as a vault of this device (checked
/// with its password), then opens it. `link`: it stays synced with the copy;
/// otherwise it is a one-off restore of a backup.
#[tauri::command]
pub async fn open_synced_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    label: String,
    name: String,
    password: String,
    link: bool,
) -> Result<()> {
    let st = SyncState {
        target,
        label,
        ..Default::default()
    };
    let app2 = app.clone();
    let st2 = st.clone();
    let (bytes, stamp) = tauri::async_runtime::spawn_blocking(move || {
        let remote = remote_for(&app2, &st2);
        let bytes = remote
            .read()
            .map_err(|e| vault_sync::unreachable(&e.to_string()))?;
        Ok::<_, Error>((bytes, remote.stamp().ok().flatten()))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    if !vault::is_backup(&bytes) {
        return Err(Error::Invalid(
            "Ce fichier n'est pas un coffre Thunes : choisis le fichier .thunes enregistré par ton autre appareil.".into(),
        ));
    }
    let entry = state.vaults().add_first(&name)?;
    let paths = state.vaults().paths(&entry);
    let dir = state.vaults().dir(&entry);
    let opened = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        vault::restore_backup(&paths, &bytes, &password)?;
        if link {
            let mut st = st;
            st.record(&bytes, stamp);
            st.save(&dir)?;
        }
        Store::open(&paths, &password)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()));
    match opened {
        Ok(Ok(store)) => {
            crate::opened(&app, &state, &entry, store);
            after_open(&app, Opening::UpToDate);
            Ok(())
        }
        Ok(Err(e)) | Err(e) => {
            let _ = state.vaults().delete(&entry.id);
            state.vaults().forget(&entry.id);
            Err(e)
        }
    }
}

/// Saves a backup where the user chooses (system dialog: on a phone, the
/// place can be a cloud storage app). Returns the file's name.
#[tauri::command]
pub async fn save_backup_as(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>> {
    let Some(picked) = pick_backup_place(&app).await? else {
        return Ok(None);
    };
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        let st = SyncState {
            target: picked.target,
            ..Default::default()
        };
        let (bytes, _) = snapshot(&app2.state::<AppState>())?;
        remote_for(&app2, &st).write(&bytes)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    state.with_store(|s| s.set_setting("last_backup", &Local::now().date_naive().to_string()))?;
    Ok(Some(picked.label))
}

async fn pick_backup_place(app: &AppHandle) -> Result<Option<Picked>> {
    let name = format!(
        "thunes-sauvegarde-{}.thunes",
        Local::now().format("%Y-%m-%d")
    );
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_android_fs::AndroidFsExt;
        let api = app.android_fs_async();
        let Some(uri) = api
            .file_picker()
            .save_file(None, &name, Some("application/octet-stream"), false)
            .await
            .map_err(android_err)?
        else {
            return Ok(None);
        };
        let label = api.get_name(&uri).await.unwrap_or(name);
        Ok(Some(Picked {
            target: uri.to_json_string().map_err(android_err)?,
            label,
        }))
    }
    #[cfg(desktop)]
    {
        use tauri_plugin_dialog::DialogExt;
        let app = app.clone();
        let picked = tauri::async_runtime::spawn_blocking(move || {
            app.dialog()
                .file()
                .set_title("Où enregistrer la sauvegarde ?")
                .add_filter("Sauvegarde Thunes", &["thunes"])
                .set_file_name(name)
                .blocking_save_file()
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(picked.and_then(|p| p.into_path().ok()).map(|p| Picked {
            label: file_label(&p),
            target: p.to_string_lossy().into_owned(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tauri::test::MockRuntime;
    use thunes_core::model::{AccountKind, NewAccount};

    use super::*;

    /// One device: its own vault folder, linked to the shared copy.
    fn device(dir: &Path, store: Store) -> tauri::App<MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(AppState::opened_for_test(&VaultPaths::in_dir(dir), store));
        app.manage(DeviceSync::default());
        app
    }

    fn add_account(app: &tauri::App<MockRuntime>, name: &str) {
        app.state::<AppState>()
            .with_store(|s| {
                s.create_account(&NewAccount {
                    name: name.into(),
                    institution: "BoursoBank".into(),
                    kind: AccountKind::LivretA,
                })
            })
            .unwrap();
    }

    fn accounts(app: &tauri::App<MockRuntime>) -> Vec<String> {
        let mut names: Vec<String> = app
            .state::<AppState>()
            .with_store(|s| s.list_accounts())
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        names.sort();
        names
    }

    fn phase(app: &tauri::App<MockRuntime>) -> Phase {
        *app.state::<DeviceSync>().phase.lock().unwrap()
    }

    fn vault_names(app: &tauri::App<MockRuntime>) -> Vec<String> {
        app.state::<AppState>()
            .vaults()
            .load()
            .vaults
            .into_iter()
            .map(|v| v.name)
            .collect()
    }

    const PW: &str = "mot de passe";

    /// Computer A creates the copy; phone B opens it with the password.
    fn two_devices() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        tempfile::TempDir,
        tauri::App<MockRuntime>,
        tauri::App<MockRuntime>,
    ) {
        let (da, db, shared) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        let copy = shared.path().join("thunes-coffre.thunes");
        let a = device(
            da.path(),
            Store::create(&VaultPaths::in_dir(da.path()), PW).unwrap(),
        );
        add_account(&a, "Livret A");
        SyncState {
            target: copy.to_string_lossy().into_owned(),
            label: "thunes-coffre.thunes".into(),
            ..Default::default()
        }
        .save(da.path())
        .unwrap();
        after_open(a.handle(), Opening::Push);
        assert_eq!(phase(&a), Phase::UpToDate);
        assert!(copy.exists());

        // Phone: same steps as `open_synced_vault`.
        let pb = VaultPaths::in_dir(db.path());
        let bytes = std::fs::read(&copy).unwrap();
        vault::restore_backup(&pb, &bytes, PW).unwrap();
        let mut st = SyncState {
            target: copy.to_string_lossy().into_owned(),
            ..Default::default()
        };
        st.record(&bytes, FileRemote(copy.clone()).stamp().unwrap());
        st.save(db.path()).unwrap();
        let b = device(db.path(), Store::open(&pb, PW).unwrap());
        after_open(b.handle(), Opening::UpToDate);
        assert_eq!(accounts(&b), ["Livret A"]);
        (da, db, shared, a, b)
    }

    /// Two writes of the copy are told apart by their date (milliseconds).
    fn later() {
        std::thread::sleep(Duration::from_millis(20));
    }

    #[test]
    fn a_change_on_one_device_reaches_the_other() {
        let (_da, _db, _s, a, b) = two_devices();
        // Opening alone (figures refreshed) is not a change to send.
        check(b.handle(), true);
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::UpToDate);

        later();
        add_account(&b, "LDDS");
        check(b.handle(), true);
        assert_eq!(phase(&b), Phase::UpToDate);

        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::RemoteNewer);
        assert!(
            take_newer(a.handle()).unwrap(),
            "same password: reopened with the key"
        );
        assert_eq!(accounts(&a), ["LDDS", "Livret A"]);
        assert_eq!(phase(&a), Phase::UpToDate);
        // Taking the new version is not a change to send back.
        check(a.handle(), true);
        check(b.handle(), true);
        assert_eq!((phase(&a), phase(&b)), (Phase::UpToDate, Phase::UpToDate));
    }

    #[test]
    fn a_conflict_keeps_both_versions() {
        let (_da, _db, _s, a, b) = two_devices();
        later();
        add_account(&b, "Sur le téléphone");
        check(b.handle(), true);
        add_account(&a, "Sur l'ordinateur");
        // A's change cannot overwrite B's copy.
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::Conflict);
        // Waiting for the choice: nothing moves in either direction.
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::Conflict);

        // A keeps its version; B's is kept as a separate vault on A.
        assert!(resolve(a.handle(), "this").unwrap());
        assert_eq!(accounts(&a), ["Livret A", "Sur l'ordinateur"]);
        let names = vault_names(&a);
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names[1].contains("autre appareil"), "{names:?}");

        // B, which changed nothing since, is offered A's version.
        later();
        check(b.handle(), true);
        assert_eq!(phase(&b), Phase::RemoteNewer);
        assert!(take_newer(b.handle()).unwrap());
        assert_eq!(accounts(&b), ["Livret A", "Sur l'ordinateur"]);
    }

    #[test]
    fn taking_the_other_version_keeps_this_one_aside() {
        let (_da, _db, _s, a, b) = two_devices();
        later();
        add_account(&b, "Sur le téléphone");
        check(b.handle(), true);
        add_account(&a, "Sur l'ordinateur");
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::Conflict);
        assert!(resolve(a.handle(), "other").unwrap());
        assert_eq!(accounts(&a), ["Livret A", "Sur le téléphone"]);
        assert!(vault_names(&a).iter().any(|n| n.contains("cet appareil")));
        // Nothing to send: A now holds exactly the copy.
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::UpToDate);
    }

    #[test]
    fn changes_go_out_once_they_settle() {
        let (_da, _db, _s, a, b) = two_devices();
        later();
        add_account(&b, "LDDS");
        check(b.handle(), false);
        assert_eq!(phase(&b), Phase::Pending, "still being edited");
        check(a.handle(), false);
        assert_eq!(phase(&a), Phase::UpToDate, "nothing sent yet");
        check(b.handle(), false);
        assert_eq!(phase(&b), Phase::UpToDate, "no new write since: sent");
        check(a.handle(), false);
        assert_eq!(phase(&a), Phase::RemoteNewer);
    }

    #[test]
    fn a_closed_vault_takes_the_newer_copy_at_opening() {
        let (da, _db, _s, a, b) = two_devices();
        // A closes (its last changes go out first), B works meanwhile.
        add_account(&a, "Avant de fermer");
        flush(a.handle());
        a.state::<AppState>().set_store(None);
        later();
        check(b.handle(), true);
        assert_eq!(phase(&b), Phase::RemoteNewer);
        assert!(take_newer(b.handle()).unwrap());
        add_account(&b, "Pendant ce temps");
        check(b.handle(), true);

        let pa = VaultPaths::in_dir(da.path());
        let opening = before_open(a.handle(), &pa, da.path(), PW).unwrap();
        assert!(matches!(opening, Opening::UpToDate));
        a.state::<AppState>()
            .set_store(Some(Store::open(&pa, PW).unwrap()));
        after_open(a.handle(), opening);
        assert_eq!(
            accounts(&a),
            ["Avant de fermer", "Livret A", "Pendant ce temps"]
        );
        check(a.handle(), true);
        assert_eq!(phase(&a), Phase::UpToDate);
    }

    #[test]
    fn a_missing_copy_is_rewritten_and_a_foreign_file_never_taken() {
        let (da, _db, shared, a, _b) = two_devices();
        a.state::<AppState>().set_store(None);
        let pa = VaultPaths::in_dir(da.path());
        // The copy disappears (folder not synced yet, drive unplugged…).
        let copy = shared.path().join("thunes-coffre.thunes");
        let saved = std::fs::read(&copy).unwrap();
        std::fs::remove_file(&copy).unwrap();
        let opening = before_open(a.handle(), &pa, da.path(), PW).unwrap();
        assert!(matches!(opening, Opening::Push));
        std::fs::write(&copy, &saved).unwrap();
        // A copy that is not a Thunes vault is never taken.
        std::fs::write(&copy, b"pas un coffre").unwrap();
        let opening = before_open(a.handle(), &pa, da.path(), PW).unwrap();
        assert!(matches!(opening, Opening::Offline(_)));
    }
}
