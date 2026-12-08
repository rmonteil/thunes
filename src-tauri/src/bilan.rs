//! Bilan patrimonial en PDF : aperçu des chiffres, puis fichier écrit dans le
//! dossier Documents (pour l'envoyer à un banquier, un notaire, un conseiller).

use std::path::PathBuf;

use chrono::Local;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use thunes_core::bilan::{Bilan, BilanOptions, render_pdf};
use thunes_core::people::Scope;
use thunes_core::{Error, Result};

use crate::AppState;

const PREFIX: &str = "bilan-patrimonial-";

fn build(state: &State<'_, AppState>, scope: &Scope, options: BilanOptions) -> Result<Bilan> {
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let ind = s.indicators(scope, today)?;
        s.bilan(scope, today, &ind, options)
    })
}

/// Le contenu du bilan, pour l'aperçu avant d'écrire le fichier.
#[tauri::command(async)]
pub fn bilan_preview(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    options: BilanOptions,
) -> Result<Bilan> {
    build(&state, &scope.unwrap_or_default(), options)
}

#[derive(Serialize)]
pub struct BilanFile {
    path: PathBuf,
    bytes: usize,
}

fn documents_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| Error::Invalid(e.to_string()))
}

/// Écrit le PDF dans ~/Documents (« bilan-patrimonial-AAAA-MM-JJ.pdf », suffixé
/// s'il existe déjà) et renvoie son chemin.
#[tauri::command(async)]
pub fn bilan_export(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Option<Scope>,
    options: BilanOptions,
) -> Result<BilanFile> {
    let bilan = build(&state, &scope.unwrap_or_default(), options)?;
    let pdf = render_pdf(&bilan);
    let dir = documents_dir(&app)?;
    std::fs::create_dir_all(&dir)?;
    let day = Local::now().format("%Y-%m-%d").to_string();
    let mut path = dir.join(format!("{PREFIX}{day}.pdf"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{PREFIX}{day}-{n}.pdf"));
        n += 1;
    }
    std::fs::write(&path, &pdf)?;
    Ok(BilanFile {
        path,
        bytes: pdf.len(),
    })
}

/// Ouvre un bilan déjà écrit (seulement un fichier créé par `bilan_export`).
#[tauri::command(async)]
pub fn bilan_open(app: AppHandle, path: PathBuf) -> Result<()> {
    let dir = documents_dir(&app)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if path.parent() != Some(dir.as_path())
        || !name.starts_with(PREFIX)
        || !name.ends_with(".pdf")
        || !path.is_file()
    {
        return Err(Error::Invalid("fichier introuvable".into()));
    }
    crate::dossier::open(&app, &path)
}
