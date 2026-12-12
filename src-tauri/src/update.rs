//! Built-in updates (official `tauri-plugin-updater` module).
//!
//! CI publishes every signed release on GitHub Releases with a `latest.json`.
//! At startup (vault unlocked, a few seconds later), the UI calls
//! `update_check`; if a newer version exists, it says so
//! discreetly. Nothing is downloaded or installed until the user
//! clicks « Mettre à jour et redémarrer » (`update_install`).
//!
//! On Ubuntu, the .deb package is installed by `dpkg -i` via `pkexec`: Ubuntu
//! asks for the session password. On Windows, the NSIS installer (per-user,
//! no administrator rights) runs in "passive"
//! mode and relaunches Thunes. On macOS, the app (.app) is replaced in place. The signature (minisign) is verified
//! before any installation with the public key from `tauri.conf.json`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
#[cfg(desktop)]
use tauri_plugin_updater::{Update, UpdaterExt};
use thunes_core::{Error, Result};

use crate::background::Background;

#[derive(Default)]
pub struct Updates {
    /// Version found at the last check, ready to install.
    #[cfg(desktop)]
    pending: Mutex<Option<Update>>,
    #[cfg(mobile)]
    pending: Mutex<Option<String>>,
    installing: AtomicBool,
}

#[derive(Serialize)]
pub struct Available {
    version: String,
    /// Release notes published with the version (plain text).
    notes: Option<String>,
    date: Option<String>,
}

#[derive(Serialize)]
pub struct UpdateCheck {
    current: String,
    available: Option<Available>,
    /// Automatic check turned off in Preferences (nothing was requested).
    disabled: bool,
}

#[derive(Clone, Serialize)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("Mise à jour impossible : {e}"))
}

/// Looks for a new version. `manual`: requested from Preferences
/// (ignores the « vérifier au démarrage » toggle).
#[cfg(desktop)]
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    updates: State<'_, Updates>,
    bg: State<'_, Background>,
    manual: bool,
) -> Result<UpdateCheck> {
    let current = app.package_info().version.to_string();
    if !manual && !bg.prefs().check_updates {
        return Ok(UpdateCheck {
            current,
            available: None,
            disabled: true,
        });
    }
    let found = app
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(err)?
        .check()
        .await;
    let found = match found {
        Ok(f) => f,
        // Offline at startup: stay silent; requested manually: report it.
        Err(e) if manual => return Err(err(e)),
        Err(_) => None,
    };
    let available = found.as_ref().map(|u| Available {
        version: u.version.clone(),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
        date: u.date.map(|d| d.to_string()),
    });
    *updates.pending.lock().expect("poisoned lock") = found;
    Ok(UpdateCheck {
        current,
        available,
        disabled: false,
    })
}

/// Downloads, verifies the signature, installs, then restarts Thunes.
#[cfg(desktop)]
/// Progress: `update-progress` event { downloaded, total }.
#[tauri::command]
pub async fn update_install(app: AppHandle, updates: State<'_, Updates>) -> Result<()> {
    let update = updates
        .pending
        .lock()
        .expect("poisoned lock")
        .clone()
        .ok_or_else(|| {
            Error::Invalid("Aucune mise à jour en attente : vérifie à nouveau.".into())
        })?;
    if updates.installing.swap(true, Ordering::SeqCst) {
        return Err(Error::Invalid("La mise à jour est déjà en cours.".into()));
    }
    let mut downloaded = 0u64;
    let emitter = app.clone();
    let result = update
        .download_and_install(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = emitter.emit("update-progress", Progress { downloaded, total });
            },
            || {},
        )
        .await;
    updates.installing.store(false, Ordering::SeqCst);
    result.map_err(|e| match e {
        tauri_plugin_updater::Error::PackageInstallFailed => Error::Invalid(
            if cfg!(target_os = "linux") {
                "L'installation n'a pas abouti (mot de passe refusé ou fenêtre fermée). Ta version actuelle est intacte : tu peux réessayer."
            } else {
                "L'installation n'a pas abouti. Ta version actuelle est intacte : tu peux réessayer."
            }
            .into(),
        ),
        e => err(e),
    })?;
    app.restart()
}

/// Where the published versions are listed (same file as the desktop updater).
#[cfg(mobile)]
const LATEST_JSON: &str = "https://github.com/rmonteil/thunes/releases/latest/download/latest.json";
/// Page of the latest version, where the Android package can be downloaded.
#[cfg(mobile)]
const LATEST_PAGE: &str = "https://github.com/rmonteil/thunes/releases/latest";

/// Phones: Android only installs a package with the user's consent, through
/// the system installer. Thunes says a new version exists and opens its
/// download page; nothing is installed behind the user's back.
#[cfg(mobile)]
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    updates: State<'_, Updates>,
    bg: State<'_, Background>,
    manual: bool,
) -> Result<UpdateCheck> {
    let current = app.package_info().version.to_string();
    if !manual && !bg.prefs().check_updates {
        return Ok(UpdateCheck {
            current,
            available: None,
            disabled: true,
        });
    }
    let fetched = async {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()?
            .get(LATEST_JSON)
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await
    }
    .await;
    let json = match fetched {
        Ok(j) => j,
        Err(e) if manual => return Err(err(e)),
        Err(_) => serde_json::Value::Null,
    };
    let version = json
        .get("version")
        .and_then(|v| v.as_str())
        .map(|v| v.trim_start_matches('v').to_string());
    let available = version
        .filter(|v| newer(v, &current))
        .map(|version| Available {
            version,
            notes: json
                .get("notes")
                .and_then(|n| n.as_str())
                .map(str::to_string)
                .filter(|n| !n.trim().is_empty()),
            date: json
                .get("pub_date")
                .and_then(|d| d.as_str())
                .map(str::to_string),
        });
    *updates.pending.lock().expect("poisoned lock") = available.as_ref().map(|a| a.version.clone());
    Ok(UpdateCheck {
        current,
        available,
        disabled: false,
    })
}

/// Opens the download page of the new version (the Android installer takes over).
#[cfg(mobile)]
#[tauri::command]
pub async fn update_install(app: AppHandle, updates: State<'_, Updates>) -> Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let _ = updates.installing.load(Ordering::SeqCst);
    if updates.pending.lock().expect("poisoned lock").is_none() {
        return Err(Error::Invalid(
            "Aucune mise à jour en attente : vérifie à nouveau.".into(),
        ));
    }
    let _ = app.emit(
        "update-progress",
        Progress {
            downloaded: 0,
            total: None,
        },
    );
    app.opener()
        .open_url(LATEST_PAGE, None::<&str>)
        .map_err(err)
}

/// `a` is a strictly higher version than `b` (x.y.z numbers).
#[cfg_attr(desktop, allow(dead_code))]
fn newer(a: &str, b: &str) -> bool {
    let parse =
        |v: &str| -> Vec<u64> { v.split(['.', '-']).map_while(|p| p.parse().ok()).collect() };
    parse(a) > parse(b)
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn compares_versions_as_numbers() {
        assert!(newer("0.105.0", "0.104.0"));
        assert!(newer("1.0.0", "0.999.9"));
        assert!(!newer("0.104.0", "0.104.0"));
        assert!(!newer("0.99.0", "0.104.0"));
    }
}
