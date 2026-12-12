//! Everything that depends on the operating system (Linux, macOS, Windows) in one place:
//! launching a program installed alongside Thunes (Tesseract, Poppler, Claude…) and
//! explaining how to install what is missing.
//!
//! - On Windows, a command launched by a GUI app opens a black console
//!   window: `command` hides it.
//! - An app opened from the Dock (macOS) or the Start menu (Windows) does not
//!   always have the common installers' folders in its PATH
//!   (Homebrew, Tesseract from Mannheim, winget…): `find_program` looks there too.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The computer's operating system, for help texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
    /// Phone: no programs installed alongside Thunes.
    Android,
}

/// "ce téléphone" or "cet ordinateur", for texts that say where the data lives.
pub const THIS_DEVICE: &str = if cfg!(target_os = "android") { "ce téléphone" } else { "cet ordinateur" };

pub const OS: Os = if cfg!(target_os = "android") {
    Os::Android
} else if cfg!(target_os = "macos") {
    Os::MacOs
} else if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

/// The user's home folder.
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Hides the console window that Windows would open for the command.
pub fn hide_console(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// `Command::new`, without a console window on Windows.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    hide_console(&mut c);
    c
}

/// Possible file names of a program: `tesseract`; on Windows
/// `tesseract.exe`, or `codex.cmd` for a program installed by npm.
pub fn executable_names(name: &str) -> Vec<String> {
    if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{name}.{ext}"))
            .collect()
    } else {
        vec![name.to_string()]
    }
}

/// First folder of `dirs` that contains the program `name`.
pub fn find_in(dirs: impl IntoIterator<Item = PathBuf>, name: &str) -> Option<PathBuf> {
    let names = executable_names(name);
    dirs.into_iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)).collect::<Vec<_>>())
        .find(|p| p.is_file())
}

/// PATH folders.
pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

fn env_dir(var: &str, rest: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(|v| Path::new(&v).join(rest))
}

/// Common installation folders, in addition to the PATH.
pub fn common_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match OS {
        Os::MacOs => {
            for d in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"] {
                dirs.push(PathBuf::from(d));
            }
        }
        Os::Windows => {
            // Tesseract from the University of Mannheim (recommended official installer).
            for (var, rest) in [
                ("ProgramFiles", "Tesseract-OCR"),
                ("ProgramFiles(x86)", "Tesseract-OCR"),
                ("LOCALAPPDATA", "Programs\\Tesseract-OCR"),
                ("LOCALAPPDATA", "Tesseract-OCR"),
                // Shortcuts of "portable" winget packages (Poppler…).
                ("LOCALAPPDATA", "Microsoft\\WinGet\\Links"),
                // npm (Codex), Scoop, Chocolatey.
                ("APPDATA", "npm"),
                ("USERPROFILE", "scoop\\shims"),
                ("ProgramData", "chocolatey\\bin"),
            ] {
                dirs.extend(env_dir(var, rest));
            }
            // Poppler unzipped by winget or by hand: …\poppler-xx\Library\bin
            let roots = [
                env_dir("LOCALAPPDATA", "Microsoft\\WinGet\\Packages"),
                std::env::var_os("ProgramFiles").map(PathBuf::from),
                Some(home()),
            ];
            for root in roots.into_iter().flatten() {
                dirs.extend(poppler_dirs(&root));
            }
        }
        Os::Android => {}
        Os::Linux => {
            for d in ["/usr/local/bin", "/usr/bin", "/snap/bin"] {
                dirs.push(PathBuf::from(d));
            }
        }
    }
    dirs
}

/// Poppler `bin` folders for Windows under `root` (two levels at most).
fn poppler_dirs(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(level1) = std::fs::read_dir(root) else {
        return found;
    };
    for e in level1.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if !name.contains("poppler") {
            continue;
        }
        let p = e.path();
        found.push(p.join("Library").join("bin"));
        found.push(p.join("bin"));
        if let Ok(level2) = std::fs::read_dir(&p) {
            for e2 in level2.flatten() {
                if e2
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains("poppler")
                {
                    found.push(e2.path().join("Library").join("bin"));
                    found.push(e2.path().join("bin"));
                }
            }
        }
    }
    found
}

/// Path of the program `name`: PATH, then common installation folders.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let mut dirs = path_dirs();
    dirs.extend(common_dirs());
    find_in(dirs, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names() {
        let n = executable_names("tesseract");
        if cfg!(windows) {
            assert_eq!(n[0], "tesseract.exe");
        } else {
            assert_eq!(n, vec!["tesseract".to_string()]);
        }
    }

    #[test]
    fn finds_in_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(&executable_names("outil-thunes")[0]);
        std::fs::write(&file, b"").unwrap();
        assert_eq!(
            find_in([dir.path().to_path_buf()], "outil-thunes"),
            Some(file)
        );
        assert_eq!(find_in([dir.path().to_path_buf()], "absent"), None);
    }

    #[test]
    fn poppler_unzipped() {
        let dir = tempfile::tempdir().unwrap();
        // winget : …\Packages\oschwartz10612.Poppler_xxx\poppler-25.07.0\Library\bin
        let bin = dir
            .path()
            .join("oschwartz10612.Poppler_x")
            .join("poppler-25.07.0")
            .join("Library")
            .join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let found = poppler_dirs(dir.path());
        assert!(
            found
                .iter()
                .any(|p| p.ends_with("poppler-25.07.0/Library/bin")),
            "{found:?}"
        );
    }
}
