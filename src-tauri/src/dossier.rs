//! Coffre de documents et « Dossier pour mes proches ».
//!
//! Les documents vivent dans la base chiffrée. Pour en ouvrir un, on l'écrit
//! dans un dossier temporaire privé (droits 700), vidé au verrouillage et au
//! lancement de l'application : le fichier ne reste pas en clair sur le disque.

use std::path::PathBuf;

use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use thunes_core::dossier::{Dossier, DossierInput, render_html};
use thunes_core::store::{DocumentEdit, DocumentInfo, NewDocument, safe_file_name};
use thunes_core::{Error, Result};

use crate::AppState;

/// Dossier temporaire des fichiers ouverts (sous le cache de l'application).
fn open_dir(app: &AppHandle) -> Result<PathBuf> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| Error::Invalid(e.to_string()))?
        .join("ouverts");
    Ok(dir)
}

/// Supprime les copies en clair des documents ouverts.
pub(crate) fn wipe_open_files(app: &AppHandle) {
    if let Ok(dir) = open_dir(app) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn write_private(app: &AppHandle, name: &str, bytes: &[u8]) -> Result<PathBuf> {
    let dir = open_dir(app)?;
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    // Un sous-dossier par ouverture : deux documents de même nom ne s'écrasent pas.
    let sub = dir.join(format!(
        "{}",
        Local::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    std::fs::create_dir_all(&sub)?;
    let path = sub.join(safe_file_name(name));
    std::fs::write(&path, bytes)?;
    Ok(path)
}

pub(crate) fn open(app: &AppHandle, path: &std::path::Path) -> Result<()> {
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| Error::Invalid(format!("impossible d'ouvrir le fichier : {e}")))
}

/// Décode les « %XX » d'un en-tête (les en-têtes HTTP n'acceptent que l'ASCII).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command(async)]
pub fn documents_list(state: State<'_, AppState>) -> Result<Vec<DocumentInfo>> {
    state.with_store(|s| s.list_documents())
}

/// Range un fichier dans le coffre. Corps brut = le fichier ; en-tête `x-doc` =
/// `NewDocument` en JSON, encodé pour URL (évite de passer les octets en JSON).
#[tauri::command(async)]
pub fn document_add(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<DocumentInfo> {
    let bytes = body_bytes(request.body())?;
    let meta = request
        .headers()
        .get("x-doc")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| Error::Invalid("description du document manquante".into()))?;
    let new: NewDocument =
        serde_json::from_str(&percent_decode(meta)).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.add_document(&new, &bytes))
}

/// Octets du fichier envoyé par l'interface.
///
/// Normalement le corps arrive brut. Mais sous Linux (WebKitGTK), quand le
/// canal rapide de Tauri échoue une fois, Tauri bascule pour toute la session
/// sur un canal de secours qui transforme les octets en tableau JSON de
/// nombres : il faut accepter les deux formes.
fn body_bytes(body: &tauri::ipc::InvokeBody) -> Result<std::borrow::Cow<'_, [u8]>> {
    use std::borrow::Cow;
    match body {
        tauri::ipc::InvokeBody::Raw(b) => Ok(Cow::Borrowed(b.as_slice())),
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(items)) => items
            .iter()
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<Vec<u8>>>()
            .map(Cow::Owned)
            .ok_or_else(|| Error::Invalid("contenu du fichier illisible".into())),
        _ => Err(Error::Invalid("fichier attendu".into())),
    }
}

#[tauri::command(async)]
pub fn document_update(
    state: State<'_, AppState>,
    id: i64,
    edit: DocumentEdit,
) -> Result<DocumentInfo> {
    state.with_store(|s| s.update_document(id, &edit))
}

#[tauri::command(async)]
pub fn document_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_document(id))
}

/// Ouvre le document avec l'application habituelle (visionneuse PDF, images…).
#[tauri::command(async)]
pub fn document_open(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    let (info, bytes) = state.with_store(|s| Ok((s.get_document(id)?, s.document_content(id)?)))?;
    let path = write_private(&app, &info.file_name, &bytes)?;
    open(&app, &path)
}

/// Enregistre une copie en clair du document dans Téléchargements ; renvoie son chemin.
#[tauri::command(async)]
pub fn document_save_copy(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<PathBuf> {
    let (info, bytes) = state.with_store(|s| Ok((s.get_document(id)?, s.document_content(id)?)))?;
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    std::fs::create_dir_all(&dir)?;
    let name = safe_file_name(&info.file_name);
    let mut path = dir.join(&name);
    let mut n = 2;
    while path.exists() {
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (&name[..i], &name[i..]),
            _ => (name.as_str(), ""),
        };
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    std::fs::write(&path, bytes)?;
    Ok(path)
}

#[derive(Serialize)]
pub struct DossierView {
    input: DossierInput,
    dossier: Dossier,
    /// La page telle que les proches la verront (aperçu dans l'application).
    html: String,
}

#[tauri::command(async)]
pub fn dossier_view(state: State<'_, AppState>) -> Result<DossierView> {
    state.with_reader(|s| {
        let dossier = s.dossier(Local::now().date_naive())?;
        Ok(DossierView {
            input: s.dossier_input()?,
            html: render_html(&dossier, false),
            dossier,
        })
    })
}

#[tauri::command(async)]
pub fn dossier_save(state: State<'_, AppState>, input: DossierInput) -> Result<DossierInput> {
    state.with_store(|s| s.save_dossier_input(&input))
}

/// Ouvre la version imprimable dans le navigateur (copie temporaire, effacée au verrouillage).
#[tauri::command(async)]
pub fn dossier_print(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    let html =
        state.with_store(|s| Ok(render_html(&s.dossier(Local::now().date_naive())?, false)))?;
    let html = html.replace("</body>", "<script>window.addEventListener('load',function(){setTimeout(function(){window.print()},300)})</script></body>");
    let path = write_private(&app, "dossier-pour-mes-proches.html", html.as_bytes())?;
    open(&app, &path)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealRequest {
    password: String,
    with_documents: bool,
}

#[derive(Serialize)]
pub struct Sealed {
    path: PathBuf,
    documents: usize,
    bytes: usize,
}

/// Crée le fichier chiffré pour les proches dans le dossier Documents.
#[tauri::command]
pub async fn dossier_seal(app: AppHandle, request: SealRequest) -> Result<Sealed> {
    let password = zeroize::Zeroizing::new(request.password);
    let app2 = app.clone();
    let (file, documents) = tauri::async_runtime::spawn_blocking(move || {
        let state = app2.state::<AppState>();
        state.with_store(|s| {
            s.seal_dossier(Local::now().date_naive(), &password, request.with_documents)
        })
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    let dir = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "dossier-pour-mes-proches-{}.html",
        Local::now().format("%Y-%m-%d")
    ));
    std::fs::write(&path, file.as_bytes())?;
    Ok(Sealed {
        path,
        documents,
        bytes: file.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::{body_bytes, percent_decode};
    use tauri::ipc::InvokeBody;

    #[test]
    fn accepts_raw_and_json_array_bodies() {
        let pdf = b"%PDF-1.7\n\xe9".to_vec();
        assert_eq!(
            &*body_bytes(&InvokeBody::Raw(pdf.clone())).unwrap(),
            pdf.as_slice()
        );
        // Canal de secours de Tauri sous Linux : Uint8Array -> tableau JSON.
        let json = serde_json::json!(pdf.iter().map(|&b| b as u64).collect::<Vec<_>>());
        assert_eq!(
            &*body_bytes(&InvokeBody::Json(json)).unwrap(),
            pdf.as_slice()
        );
        assert!(body_bytes(&InvokeBody::Json(serde_json::json!([1, 256]))).is_err());
        assert!(body_bytes(&InvokeBody::Json(serde_json::json!({"a": 1}))).is_err());
    }

    #[test]
    fn decodes_percent_encoded_json() {
        assert_eq!(
            percent_decode("%7B%22a%22%3A%22%C3%A9%22%7D"),
            r#"{"a":"é"}"#
        );
        assert_eq!(percent_decode("abc%2"), "abc%2");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
