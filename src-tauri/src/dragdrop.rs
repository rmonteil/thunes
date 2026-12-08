//! Drag and drop of files from the desktop.
//!
//! On Linux (WebKitGTK), HTML5 `drop` events don't carry the files:
//! Tauri intercepts the drop and only passes paths along. We keep here the list
//! of paths actually dragged into the window, and the UI can only read
//! those: a drop does not give access to the rest of the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{DragDropEvent, State, WindowEvent};

/// Maximum size of a dropped file (statements and payslips are a few MB).
const MAX_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Dropped(Mutex<HashSet<PathBuf>>);

impl Dropped {
    fn allow(&self, paths: &[PathBuf]) {
        let mut set = self.0.lock().expect("poisoned lock");
        for p in paths {
            set.insert(p.clone());
        }
    }
    fn contains(&self, p: &Path) -> bool {
        self.0.lock().expect("poisoned lock").contains(p)
    }
}

/// Hooked onto window events: remembers the paths as soon as they hover.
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

/// Reads a file that was just dropped into the window (raw bytes, without going through JSON).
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
    fn only_dropped_paths_are_allowed() {
        let d = Dropped::default();
        let a = PathBuf::from("/tmp/releve.pdf");
        assert!(!d.contains(&a));
        d.allow(std::slice::from_ref(&a));
        assert!(d.contains(&a));
        assert!(!d.contains(Path::new("/etc/passwd")));
    }
}
