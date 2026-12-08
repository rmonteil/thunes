//! Glisser-déposer de fichiers depuis le bureau.
//!
//! Sous Linux (WebKitGTK), les événements HTML5 `drop` n'apportent pas les fichiers :
//! Tauri intercepte le dépôt et ne transmet que des chemins. On garde ici la liste
//! des chemins réellement glissés dans la fenêtre, et l'interface ne peut lire que
//! ceux-là : un dépôt ne donne pas accès au reste du disque.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{DragDropEvent, State, WindowEvent};

/// Taille maximale d'un fichier déposé (les relevés et bulletins font quelques Mo).
const MAX_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Dropped(Mutex<HashSet<PathBuf>>);

impl Dropped {
    fn allow(&self, paths: &[PathBuf]) {
        let mut set = self.0.lock().expect("verrou empoisonné");
        for p in paths {
            set.insert(p.clone());
        }
    }
    fn contains(&self, p: &Path) -> bool {
        self.0.lock().expect("verrou empoisonné").contains(p)
    }
}

/// Branché sur les événements de fenêtre : mémorise les chemins dès le survol.
pub(crate) fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    use tauri::Manager;
    if let WindowEvent::DragDrop(
        DragDropEvent::Enter { paths, .. } | DragDropEvent::Drop { paths, .. },
    ) = event
    {
        if let Some(state) = window.try_state::<Dropped>() {
            state.allow(paths);
        }
    }
}

/// Lit un fichier qui vient d'être déposé dans la fenêtre (octets bruts, sans passer par JSON).
#[tauri::command(async)]
pub(crate) fn read_dropped_file(
    path: String,
    dropped: State<'_, Dropped>,
) -> Result<tauri::ipc::Response, String> {
    let p = PathBuf::from(&path);
    if !dropped.contains(&p) {
        return Err("Ce fichier n'a pas été déposé dans Thunes.".into());
    }
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let meta = std::fs::metadata(&p).map_err(|e| format!("{name} : lecture impossible ({e})."))?;
    if meta.is_dir() {
        return Err(format!(
            "{name} est un dossier : dépose plutôt les fichiers qu'il contient."
        ));
    }
    if meta.len() > MAX_BYTES {
        return Err(format!(
            "{name} est trop volumineux ({} Mo).",
            meta.len() / 1_048_576
        ));
    }
    let bytes = std::fs::read(&p).map_err(|e| format!("{name} : lecture impossible ({e})."))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_les_chemins_deposes_sont_autorises() {
        let d = Dropped::default();
        let a = PathBuf::from("/tmp/releve.pdf");
        assert!(!d.contains(&a));
        d.allow(std::slice::from_ref(&a));
        assert!(d.contains(&a));
        assert!(!d.contains(Path::new("/etc/passwd")));
    }
}
