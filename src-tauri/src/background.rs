//! Thunes in the background: system tray icon, regular
//! sync, reminders by notification and launch at login.
//!
//! The vault is encrypted, and its key only exists in memory once the
//! password has been entered. Hence two modes:
//! - **vault open** (Thunes unlocked, window shown or hidden in the
//!   system tray): sync of banks and platforms, detailed reminders
//!   computed by « Ce qu'il manque » (what's missing);
//! - **vault locked** (after a restart, or locked by hand): nothing
//!   is readable. Thunes only keeps the schedule of reminder days in plaintext
//!   (dates, with no subject or amount) and only says « un rappel t'attend » (a reminder is waiting).
//!
//! Plaintext settings, next to the vault (`arriere-plan.json`): they must be
//! read before unlocking and only contain toggles.
//! Discreet mode (`discret.json`) is stored separately: the UI changes it
//! on its own, without going through the background settings.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
#[cfg(desktop)]
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
#[cfg(desktop)]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, Window, WindowEvent};
#[cfg(desktop)]
use tauri_plugin_autostart::ManagerExt;
use thunes_core::model::LinkStatus;
use thunes_core::reminders::{self, Agenda, Family, Sent};
use thunes_core::{Error, Result};

use crate::AppState;

const PREFS_FILE: &str = "arriere-plan.json";
const AGENDA_FILE: &str = "rappels.json";
const DISCREET_FILE: &str = "discret.json";
/// Reminders already sent (in the vault, with the subjects).
const SENT_KEY: &str = "reminders_sent";
/// Argument passed by the launch at login: start hidden.
pub const MINIMIZED_ARG: &str = "--minimized";
#[cfg(desktop)]
const TRAY_ID: &str = "thunes";
/// Banks only accept 4 accesses per day without the user (PSD2).
const MIN_SYNC_HOURS: u32 = 6;
const TICK: Duration = Duration::from_secs(15 * 60);
/// No notifications at night.
const QUIET_BEFORE: u32 = 8;
const QUIET_AFTER: u32 = 21;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// System tray icon; closing the window keeps Thunes open.
    pub tray: bool,
    /// Reminder notifications.
    pub reminders: bool,
    /// Sync on its own, including with the window closed (the vault then stays open
    /// as long as Thunes runs). Without it, closing the window locks.
    pub background_sync: bool,
    /// Interval between two automatic syncs (at least 6 h).
    pub sync_hours: u32,
    /// The « Thunes continue dans la barre système » message has been shown.
    pub hint_shown: bool,
    /// Muted reminder families (deadlines, accounts, backup, work).
    pub muted: Vec<Family>,
    /// Check for a new version of Thunes at startup (nothing is
    /// installed without consent).
    pub check_updates: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            tray: true,
            reminders: true,
            background_sync: true,
            sync_hours: MIN_SYNC_HOURS,
            hint_shown: false,
            muted: vec![],
            check_updates: true,
        }
    }
}

pub struct Background {
    dir: PathBuf,
    prefs: Mutex<Prefs>,
    /// The icon could be created (otherwise, closing the window really quits).
    tray_ok: AtomicBool,
    /// « Quitter » (quit) requested: closing is no longer intercepted.
    quitting: AtomicBool,
    syncing: AtomicBool,
    last_auto_sync: Mutex<Option<DateTime<Local>>>,
    /// Upcoming reminder days and their families, computed with the vault open
    /// (never written in plaintext: the on-disk schedule only has the dates).
    days: Mutex<std::collections::BTreeMap<NaiveDate, std::collections::BTreeSet<Family>>>,
    /// Discreet mode: amounts hidden, including in notifications.
    discreet: AtomicBool,
}

impl Background {
    pub fn load(dir: &Path) -> Self {
        let prefs = std::fs::read_to_string(dir.join(PREFS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            dir: dir.to_path_buf(),
            prefs: Mutex::new(prefs),
            tray_ok: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            syncing: AtomicBool::new(false),
            last_auto_sync: Mutex::new(None),
            days: Mutex::new(Default::default()),
            discreet: AtomicBool::new(
                std::fs::read_to_string(dir.join(DISCREET_FILE))
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| v.get("discreet").and_then(|d| d.as_bool()))
                    .unwrap_or(false),
            ),
        }
    }

    /// Discreet mode (amounts hidden): nothing is sent to Claude or ChatGPT.
    pub(crate) fn is_discreet(&self) -> bool {
        self.discreet.load(Ordering::SeqCst)
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().expect("poisoned lock").clone()
    }

    fn save(&self, prefs: Prefs) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(
            &self.dir.join(PREFS_FILE),
            &serde_json::to_vec_pretty(&prefs).expect("JSON"),
        )?;
        *self.prefs.lock().expect("poisoned lock") = prefs;
        Ok(())
    }
}

/// Schedule of a vault's reminder days, stored in its folder: each
/// vault has its own.
fn agenda_in(dir: &Path) -> Agenda {
    std::fs::read_to_string(dir.join(AGENDA_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_agenda_in(dir: &Path, a: &Agenda) {
    let _ = std::fs::create_dir_all(dir);
    let _ = write_atomic(
        &dir.join(AGENDA_FILE),
        &serde_json::to_vec(a).expect("JSON"),
    );
}

/// Folder of the open vault, otherwise of the last opened one.
fn current_dir(app: &AppHandle) -> Option<PathBuf> {
    let state = app.state::<AppState>();
    state.vault_dir().or_else(|| {
        let reg = state.vaults().load();
        let last = reg.last.as_deref()?;
        reg.get(last).map(|e| state.vaults().dir(e))
    })
}

impl Background {
    /// New vault opened: the reminders computed for the other one no longer apply.
    pub fn forget_days(&self) {
        self.days.lock().expect("poisoned lock").clear();
    }

    fn tray_active(&self) -> bool {
        self.tray_ok.load(Ordering::SeqCst) && self.prefs().tray
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

// ------------------------------------------------------------------ window

pub fn show_window(app: &AppHandle) {
    #[cfg(desktop)]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    #[cfg(mobile)]
    let _ = app;
}

/// Closing the window: with the icon, Thunes keeps running in the background.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    let bg = app.state::<Background>();
    if bg.quitting.load(Ordering::SeqCst) || !bg.tray_active() {
        return;
    }
    api.prevent_close();
    let _ = window.hide();
    let prefs = bg.prefs();
    if !prefs.background_sync {
        // Nothing runs with the window closed: no need to keep the key in memory.
        lock_vault(app);
    }
    if !prefs.hint_shown {
        let _ = bg.save(Prefs {
            hint_shown: true,
            ..prefs.clone()
        });
        let body = if prefs.background_sync {
            "Thunes reste dans la barre système pour synchroniser tes comptes et te rappeler les échéances. Pour le quitter : clic sur l'icône, « Quitter Thunes »."
        } else {
            "Thunes reste dans la barre système pour les rappels, coffre verrouillé. Pour le quitter : clic sur l'icône, « Quitter Thunes »."
        };
        notify(app, "Thunes continue en arrière-plan", body, false);
    }
}

fn lock_vault(app: &AppHandle) {
    crate::device_sync::flush(app);
    app.state::<AppState>().set_store(None);
    let _ = app.emit("vault-locked", ());
}

// ------------------------------------------------------------------ icon

#[cfg(desktop)]
fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }
    let open = MenuItem::with_id(app, "open", "Ouvrir Thunes", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync", "Synchroniser maintenant", true, None::<&str>)?;
    let lock = MenuItem::with_id(app, "lock", "Verrouiller le coffre", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter Thunes", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep1, &sync, &lock, &sep2, &quit])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Thunes")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_window(app),
            "sync" => {
                if app.state::<AppState>().is_unlocked() {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move { sync_now(&app, true).await });
                } else {
                    // Vault locked: the password is needed.
                    show_window(app);
                }
            }
            "lock" => lock_vault(app),
            "quit" => {
                app.state::<Background>()
                    .quitting
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Creates or removes the icon according to the settings. On Linux, the icon goes through
/// the AppIndicator library; if it is missing, Thunes behaves as
/// before (closing the window quits).
#[cfg(desktop)]
fn apply_tray(app: &AppHandle) {
    let bg = app.state::<Background>();
    if bg.prefs().tray {
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build_tray(app)))
            .map_err(|_| "AppIndicator library missing".to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
        if let Err(e) = &ok {
            eprintln!("Thunes: system tray icon unavailable ({e})");
        }
        bg.tray_ok.store(ok.is_ok(), Ordering::SeqCst);
    } else {
        let _ = app.remove_tray_by_id(TRAY_ID);
        bg.tray_ok.store(false, Ordering::SeqCst);
    }
}

#[cfg(desktop)]
fn set_tooltip(app: &AppHandle, text: &str) {
    if let Some(t) = app.tray_by_id(TRAY_ID) {
        let _ = t.set_tooltip(Some(text));
    }
}

/// Phones have no system tray: the app lives in the recent apps list.
#[cfg(mobile)]
fn apply_tray(app: &AppHandle) {
    app.state::<Background>()
        .tray_ok
        .store(false, Ordering::SeqCst);
}

#[cfg(mobile)]
fn set_tooltip(_app: &AppHandle, _text: &str) {}

// ------------------------------------------------------------------ notifications

/// Desktop notification. Clicking it reopens Thunes (and, with the vault open, the
/// « Ce qu'il manque » panel where the details are).
#[cfg(desktop)]
fn notify(app: &AppHandle, title: &str, body: &str, open_gaps: bool) {
    let app = app.clone();
    let (title, body) = if app.state::<Background>().discreet.load(Ordering::SeqCst) {
        (
            reminders::mask_amounts(title),
            reminders::mask_amounts(body),
        )
    } else {
        (title.to_string(), body.to_string())
    };
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Thunes").summary(&title).body(&body);
        // Linux: clicking the notification reopens Thunes.
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            n.icon("thunes")
                .action("default", "Ouvrir Thunes")
                .hint(notify_rust::Hint::DesktopEntry("Thunes".into()));
            match n.show() {
                Ok(handle) => handle.wait_for_action(|action| {
                    if action == "default" {
                        show_window(&app);
                        if open_gaps {
                            let _ = app.emit("open-gaps", ());
                        }
                    }
                }),
                Err(e) => eprintln!("Thunes: notification failed ({e})"),
            }
        }
        // macOS and Windows: the notification carries Thunes's name and icon
        // (app identifier); clicking opens Thunes without going further.
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = open_gaps;
            #[cfg(target_os = "macos")]
            {
                static APP: std::sync::Once = std::sync::Once::new();
                let id = app.config().identifier.clone();
                APP.call_once(|| {
                    if !cfg!(debug_assertions) {
                        let _ = notify_rust::set_application(&id);
                    }
                });
            }
            #[cfg(windows)]
            n.app_id(&app.config().identifier);
            if let Err(e) = n.show() {
                eprintln!("Thunes: notification failed ({e})");
            }
        }
    });
}

/// Phone notification (Android asks for permission the first time).
#[cfg(mobile)]
fn notify(app: &AppHandle, title: &str, body: &str, _open_gaps: bool) {
    use tauri_plugin_notification::{NotificationExt, PermissionState};
    let (title, body) = if app.state::<Background>().discreet.load(Ordering::SeqCst) {
        (
            reminders::mask_amounts(title),
            reminders::mask_amounts(body),
        )
    } else {
        (title.to_string(), body.to_string())
    };
    let n = app.notification();
    let granted = match n.permission_state() {
        Ok(PermissionState::Granted) => true,
        Ok(_) => matches!(n.request_permission(), Ok(PermissionState::Granted)),
        Err(_) => false,
    };
    if granted {
        if let Err(e) = n.builder().title(title).body(body).show() {
            eprintln!("Thunes: notification failed ({e})");
        }
    }
}

fn quiet(now: DateTime<Local>) -> bool {
    !(QUIET_BEFORE..QUIET_AFTER).contains(&now.hour())
}

/// Vault open: detailed reminders, then the schedule for the locked vault.
fn reminders_unlocked(app: &AppHandle, now: DateTime<Local>, silent: bool) -> Result<()> {
    let today = now.date_naive();
    let state = app.state::<AppState>();
    let muted = app.state::<Background>().prefs().muted;
    let (message, days) = state.with_store(|s| {
        let report = crate::gaps::report(s, today)?;
        let mut sent: Sent = s
            .get_setting(SENT_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let due = if silent {
            vec![]
        } else {
            reminders::due(&report, &sent, today, &muted)
        };
        let message = reminders::message(&due);
        reminders::mark_sent(&mut sent, &report, &due, today);
        s.set_setting(SENT_KEY, &serde_json::to_string(&sent).expect("JSON"))?;
        let days = crate::gaps::with_inputs(s, today, |base| {
            reminders::agenda_by_family(
                |day| {
                    thunes_core::gaps::report(&thunes_core::gaps::Inputs {
                        today: day,
                        ..*base
                    })
                },
                &sent,
                today,
            )
        })?;
        Ok((message, days))
    })?;
    let bg = app.state::<Background>();
    let dir = state
        .vault_dir()
        .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
    let mut agenda = agenda_in(&dir);
    agenda.dates = reminders::agenda_dates(&days, &muted);
    *bg.days.lock().expect("poisoned lock") = days;
    // What was just said in detail doesn't need repeating with the vault locked.
    agenda
        .notified
        .retain(|d| (today - *d).num_days() <= reminders::HORIZON_DAYS);
    agenda.notified.insert(today);
    save_agenda_in(&dir, &agenda);
    if let Some((title, body)) = message {
        notify(app, &title, &body, true);
    }
    Ok(())
}

/// Vault locked: only « un rappel t'attend » (a reminder is waiting), based on the schedule of
/// each vault that asks for it (not demo vaults). With
/// several vaults, the notification says which one to open (its name is not
/// secret: the opening screen already shows it).
/// With a vault open, the other closed vaults keep this mode (`except`).
fn reminders_locked(app: &AppHandle, today: NaiveDate, except: Option<&str>) {
    let state = app.state::<AppState>();
    let reg = state.vaults().load();
    let several = reg.vaults.len() > 1;
    let mut due: Vec<String> = vec![];
    for e in reg
        .vaults
        .iter()
        .filter(|e| e.locked_reminders && Some(e.id.as_str()) != except)
    {
        let dir = state.vaults().dir(e);
        let mut agenda = agenda_in(&dir);
        if let Some(day) = agenda.locked_due(today) {
            agenda.notified.insert(day);
            save_agenda_in(&dir, &agenda);
            due.push(e.name.clone());
        }
    }
    if due.is_empty() {
        return;
    }
    let title = if !several {
        "Thunes : un rappel t'attend".to_string()
    } else if due.len() == 1 {
        format!("Thunes : un rappel t'attend dans « {} »", due[0])
    } else {
        format!(
            "Thunes : des rappels t'attendent dans {}",
            due.iter()
                .map(|n| format!("« {n} »"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    notify(
        app,
        &title,
        "Ouvre Thunes pour le voir. Tes données restent chiffrées tant que le coffre est verrouillé : le sujet ne s'affiche qu'après le mot de passe.",
        false,
    );
}

// ------------------------------------------------------------------ sync

/// A connection has been waiting for a sync for more than `hours` hours.
fn sync_due(app: &AppHandle, hours: u32) -> bool {
    let links = app
        .state::<AppState>()
        .with_store(|s| s.list_links())
        .unwrap_or_default();
    let limit = chrono::Duration::hours(i64::from(hours.max(MIN_SYNC_HOURS)));
    links
        .iter()
        .filter(|l| l.status != LinkStatus::Expired)
        .any(|l| {
            l.last_sync_at
                .as_deref()
                .and_then(|t| {
                    DateTime::parse_from_rfc3339(t)
                        .ok()
                        .map(|d| d.with_timezone(&Utc))
                        .or_else(|| {
                            chrono::NaiveDateTime::parse_from_str(t.get(..19)?, "%Y-%m-%d %H:%M:%S")
                                .ok()
                                .map(|n| n.and_utc())
                        })
                })
                .is_none_or(|d| Utc::now() - d > limit)
        })
}

#[derive(Clone, Serialize)]
struct Synced {
    ok: usize,
    failed: Vec<String>,
}

/// Syncs all connections; notifies the UI so that it reloads.
async fn sync_now(app: &AppHandle, manual: bool) {
    let bg = app.state::<Background>();
    if bg.syncing.swap(true, Ordering::SeqCst) {
        return;
    }
    set_tooltip(app, "Thunes · synchronisation…");
    let result = crate::sync::sync_all(app.state::<AppState>()).await;
    bg.syncing.store(false, Ordering::SeqCst);
    *bg.last_auto_sync.lock().expect("poisoned lock") = Some(Local::now());
    let tooltip = format!("Thunes · synchronisé à {}", Local::now().format("%H:%M"));
    set_tooltip(app, &tooltip);
    if let Ok(reports) = result {
        let failed: Vec<String> = reports
            .iter()
            .filter(|r| !r.ok)
            .map(|r| r.label.clone())
            .collect();
        let ok = reports.len() - failed.len();
        if manual
            && !app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false))
        {
            let body = if failed.is_empty() {
                format!("{ok} connexion(s) à jour.")
            } else {
                format!("En erreur : {}.", failed.join(", "))
            };
            notify(app, "Synchronisation terminée", &body, !failed.is_empty());
        }
        let _ = app.emit("background-synced", Synced { ok, failed });
    }
}

// ------------------------------------------------------------------ loop

fn tick(app: &AppHandle) {
    let prefs = app.state::<Background>().prefs();
    let now = Local::now();
    if app.state::<AppState>().is_unlocked() {
        // Sync first: the reminders then see up-to-date connections.
        if prefs.background_sync && sync_due(app, prefs.sync_hours) {
            tauri::async_runtime::block_on(sync_now(app, false));
        }
        if let Err(e) = reminders_unlocked(app, now, !prefs.reminders || quiet(now)) {
            eprintln!("Thunes: reminders not computed ({e})");
        }
        if prefs.reminders && !quiet(now) {
            let open = app.state::<AppState>().current().map(|e| e.id);
            reminders_locked(app, now.date_naive(), open.as_deref());
        }
    } else if prefs.reminders && !quiet(now) {
        reminders_locked(app, now.date_naive(), None);
    }
}

/// Setup at startup: icon, window hidden if launched at
/// login, background loop.
pub fn setup(app: &AppHandle) {
    apply_tray(app);
    let minimized = std::env::args().any(|a| a == MINIMIZED_ARG);
    if !(minimized && app.state::<Background>().tray_active()) {
        show_window(app);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Let the UI start (and the user unlock) first.
        std::thread::sleep(Duration::from_secs(45));
        loop {
            tick(&app);
            std::thread::sleep(TICK);
        }
    });
}

/// After unlocking: today's reminders without waiting for the next pass.
pub fn after_unlock(app: &AppHandle) {
    app.state::<Background>().forget_days();
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        let prefs = app.state::<Background>().prefs();
        let now = Local::now();
        let _ = reminders_unlocked(&app, now, !prefs.reminders || quiet(now));
    });
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct BackgroundView {
    prefs: Prefs,
    autostart: bool,
    tray_available: bool,
    last_auto_sync: Option<String>,
    /// Next day a reminder will fall on (according to the schedule).
    next_reminder: Option<NaiveDate>,
    /// Next reminder of each family (known once the vault is open).
    next_by_family: std::collections::BTreeMap<Family, NaiveDate>,
}

#[tauri::command(async)]
pub fn background_settings(app: AppHandle, bg: State<'_, Background>) -> BackgroundView {
    let today = Local::now().date_naive();
    BackgroundView {
        prefs: bg.prefs(),
        autostart: autostart_enabled(&app),
        tray_available: bg.tray_ok.load(Ordering::SeqCst),
        last_auto_sync: bg
            .last_auto_sync
            .lock()
            .expect("poisoned lock")
            .map(|d| d.to_rfc3339()),
        next_reminder: current_dir(&app)
            .map(|d| agenda_in(&d))
            .and_then(|a| a.dates.range(today..).next().copied()),
        next_by_family: reminders::next_by_family(&bg.days.lock().expect("poisoned lock")),
    }
}

#[tauri::command(async)]
pub fn set_background_settings(
    app: AppHandle,
    bg: State<'_, Background>,
    prefs: Prefs,
) -> Result<BackgroundView> {
    let hint_shown = bg.prefs().hint_shown;
    let muted = prefs.muted.clone();
    bg.save(Prefs {
        sync_hours: prefs.sync_hours.clamp(MIN_SYNC_HOURS, 48),
        hint_shown,
        ..prefs
    })?;
    // Families muted or restored: the locked vault's schedule follows immediately.
    let days = bg.days.lock().expect("poisoned lock").clone();
    if let (false, Some(dir)) = (days.is_empty(), app.state::<AppState>().vault_dir()) {
        let mut agenda = agenda_in(&dir);
        agenda.dates = reminders::agenda_dates(&days, &muted);
        save_agenda_in(&dir, &agenda);
    }
    apply_tray(&app);
    Ok(background_settings(app.clone(), bg))
}

#[cfg(desktop)]
fn autostart_enabled(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[cfg(mobile)]
fn autostart_enabled(_app: &AppHandle) -> bool {
    false
}

#[tauri::command(async)]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool> {
    #[cfg(desktop)]
    {
        let al = app.autolaunch();
        let r = if enabled { al.enable() } else { al.disable() };
        r.map_err(|e| Error::Invalid(format!("Lancement au démarrage impossible à régler : {e}")))?;
        Ok(al.is_enabled().unwrap_or(enabled))
    }
    #[cfg(mobile)]
    {
        let _ = (app, enabled);
        Err(Error::Invalid(
            "Le lancement au démarrage n'existe que sur ordinateur.".into(),
        ))
    }
}

/// Remembered discreet mode (read before the password: nothing secret).
#[tauri::command(async)]
pub fn discreet_mode(bg: State<'_, Background>) -> bool {
    bg.discreet.load(Ordering::SeqCst)
}

#[tauri::command(async)]
pub fn set_discreet_mode(bg: State<'_, Background>, on: bool) -> Result<()> {
    bg.discreet.store(on, Ordering::SeqCst);
    std::fs::create_dir_all(&bg.dir)?;
    write_atomic(
        &bg.dir.join(DISCREET_FILE),
        serde_json::json!({ "discreet": on }).to_string().as_bytes(),
    )?;
    Ok(())
}

/// Test notification, to check that the desktop shows them.
#[tauri::command(async)]
pub fn test_reminder(app: AppHandle) {
    notify(
        &app,
        "Les rappels de Thunes fonctionnent",
        "C'est ici qu'apparaîtront tes échéances : versement PER, déclaration, sauvegarde, accord bancaire à renouveler…",
        false,
    );
}
