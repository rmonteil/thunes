//! Mise à jour intégrée (module officiel `tauri-plugin-updater`).
//!
//! La CI publie chaque version signée sur GitHub Releases avec un `latest.json`.
//! Au démarrage (coffre ouvert, quelques secondes après), l'interface demande
//! `update_check` ; si une version plus récente existe, elle le dit
//! discrètement. Rien n'est téléchargé ni installé sans le clic de
//! l'utilisateur sur « Mettre à jour et redémarrer » (`update_install`).
//!
//! Sous Ubuntu, le paquet .deb est installé par `dpkg -i` via `pkexec` : Ubuntu
//! demande le mot de passe de session. Sous Windows, l'installeur NSIS (pour
//! l'utilisateur seul, sans droits d'administrateur) se lance en mode
//! « passif » et relance Thunes. Sous macOS, l'app (.app) est remplacée sur place. La signature (minisign) est vérifiée
//! avant toute installation avec la clé publique de `tauri.conf.json`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use thunes_core::{Error, Result};

use crate::background::Background;

#[derive(Default)]
pub struct Updates {
    /// Version trouvée au dernier contrôle, prête à installer.
    pending: Mutex<Option<Update>>,
    installing: AtomicBool,
}

#[derive(Serialize)]
pub struct Available {
    version: String,
    /// Nouveautés publiées avec la version (texte brut).
    notes: Option<String>,
    date: Option<String>,
}

#[derive(Serialize)]
pub struct UpdateCheck {
    current: String,
    available: Option<Available>,
    /// Contrôle automatique coupé dans les Préférences (rien n'a été demandé).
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

/// Cherche une nouvelle version. `manual` : demandé depuis les Préférences
/// (ignore l'interrupteur « vérifier au démarrage »).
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
        // Hors ligne au démarrage : silence ; demandé à la main : on le dit.
        Err(e) if manual => return Err(err(e)),
        Err(_) => None,
    };
    let available = found.as_ref().map(|u| Available {
        version: u.version.clone(),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
        date: u.date.map(|d| d.to_string()),
    });
    *updates.pending.lock().expect("verrou empoisonné") = found;
    Ok(UpdateCheck {
        current,
        available,
        disabled: false,
    })
}

/// Télécharge, vérifie la signature, installe puis redémarre Thunes.
/// Progression : évènement `update-progress` { downloaded, total }.
#[tauri::command]
pub async fn update_install(app: AppHandle, updates: State<'_, Updates>) -> Result<()> {
    let update = updates
        .pending
        .lock()
        .expect("verrou empoisonné")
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
