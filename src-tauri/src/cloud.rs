//! Launching the official programs of Claude (Claude Code) and ChatGPT
//! (Codex), installed and signed in by the user on their computer.
//!
//! Thunes never touches the credentials: it launches the program as is,
//! which uses the sign-in done by the user (`claude`, `codex login`).
//! Each launch is triggered by a question asked by the user.
//! All of these programs' tools are disabled: no file reading,
//! no commands, no internet, no connectors; nothing is kept on
//! disk (`--no-session-persistence`, `--ephemeral`).
//!
//! Options re-checked on 08/12/2026: code.claude.com/docs/en/cli-reference and
//! learn.chatgpt.com/docs/cli/reference (Codex 0.174).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use thunes_core::assistant::EngineKind;

/// Maximum time for an answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(240);
/// Timeout for the sign-in check.
const STATUS_TIMEOUT: Duration = Duration::from_secs(20);

fn home() -> PathBuf {
    thunes_core::system::home()
}

/// Folders in which to look for the programs: the PATH, plus the official
/// installers' folders (an app launched from the menu doesn't always have
/// `~/.local/bin` in its PATH).
fn search_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut dirs: Vec<PathBuf> = thunes_core::system::path_dirs();
    for d in [
        h.join(".local/bin"),
        h.join(".claude/local"),
        h.join(".codex/bin"),
        h.join(".npm-global/bin"),
        h.join(".bun/bin"),
        h.join(".volta/bin"),
        h.join("bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/snap/bin"),
    ] {
        dirs.push(d);
    }
    // npm on Windows (%APPDATA%\npm), Homebrew on macOS…
    dirs.extend(thunes_core::system::common_dirs());
    // Node installed with nvm: ~/.nvm/versions/node/<version>/bin
    if let Ok(rd) = std::fs::read_dir(h.join(".nvm/versions/node")) {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
        v.sort();
        dirs.extend(v.into_iter().rev());
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    dirs
}

fn program(kind: EngineKind) -> &'static str {
    match kind {
        EngineKind::Codex => "codex",
        _ => "claude",
    }
}

/// Path to the program, if installed.
pub fn find(kind: EngineKind) -> Option<PathBuf> {
    thunes_core::system::find_in(search_dirs(), program(kind))
}

/// Private working folder (mode 700): Codex's answer is written there just
/// long enough to read it. Not in shared /tmp, where another account on the computer
/// could read it or plant a link there. `$XDG_RUNTIME_DIR` (in memory, owned by
/// the user alone) otherwise `~/.cache`.
fn work_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| home().join(".cache"));
    let dir = base.join("thunes-assistant");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

/// Command ready to launch, in an empty folder and with a PATH containing
/// the program's folder (Codex installed via npm needs `node`).
fn command(path: &Path) -> Command {
    let mut dirs = vec![path.parent().map(Path::to_path_buf).unwrap_or_default()];
    dirs.extend(search_dirs());
    let mut c = Command::new(path);
    thunes_core::system::hide_console(&mut c);
    if let Ok(p) = std::env::join_paths(dirs) {
        c.env("PATH", p);
    }
    let work = work_dir();
    c.current_dir(work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

/// Launches the command, writes `input` to its stdin and waits for it to finish
/// (or time out). `question`: the question it answers, stopped as soon as the user
/// clicks « Arrêter » (see [`crate::assistant::stopped`]).
fn run(
    mut cmd: Command,
    input: &str,
    timeout: Duration,
    question: Option<u64>,
) -> Result<(bool, String, String), String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("lancement impossible : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_owned();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let mut out = child.stdout.take().expect("stdout");
    let mut err = child.stderr.take().expect("stderr");
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("pas de réponse à temps : réessaie dans un instant".into());
            }
            Ok(None) if question.is_some_and(crate::assistant::stopped) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::assistant::STOPPED.into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    Ok((status.success(), stdout, stderr))
}

/// An account's status, for the settings screen.
#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub kind: EngineKind,
    pub installed: bool,
    pub path: Option<String>,
    pub logged_in: bool,
    /// Sign-in method read from the program (« claude.ai », « ChatGPT », « api_key »…).
    pub method: Option<String>,
    /// Message to show if something is wrong.
    pub problem: Option<String>,
}

/// Checks that a program is installed and signed in (without asking the model anything).
pub fn account(kind: EngineKind) -> Account {
    let mut a = Account {
        kind,
        installed: false,
        path: None,
        logged_in: false,
        method: None,
        problem: None,
    };
    let Some(path) = find(kind) else {
        return a;
    };
    a.installed = true;
    a.path = Some(path.to_string_lossy().into_owned());
    let mut cmd = command(&path);
    match kind {
        EngineKind::Codex => {
            cmd.args(["login", "status"]);
        }
        _ => {
            cmd.args(["auth", "status"]);
        }
    }
    match run(cmd, "", STATUS_TIMEOUT, None) {
        Ok((ok, out, err)) => {
            a.logged_in = ok;
            a.method = match kind {
                EngineKind::Codex => {
                    let text = format!("{out}\n{err}");
                    let line = text
                        .lines()
                        .map(str::trim)
                        .find(|l| l.to_ascii_lowercase().starts_with("logged in"))
                        .map(str::to_owned);
                    line.map(|l| {
                        if l.to_ascii_lowercase().contains("chatgpt") {
                            "ChatGPT".into()
                        } else if l.to_ascii_lowercase().contains("api key") {
                            "api_key".into()
                        } else {
                            l
                        }
                    })
                }
                _ => serde_json::from_str::<Value>(out.trim())
                    .ok()
                    .and_then(|v| {
                        v.get("authMethod")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .filter(|m| m != "none"),
            };
            if !ok {
                a.problem = Some(match kind {
                    EngineKind::Codex => "Codex est installé mais pas connecté : dans un terminal, lance « codex login » et choisis « Sign in with ChatGPT ».".into(),
                    _ => "Claude Code est installé mais pas connecté : dans un terminal, lance « claude » et connecte-toi avec ton compte Claude.".into(),
                });
            }
        }
        Err(e) => a.problem = Some(e),
    }
    a
}

/// Asks the model a question through the official program, without any tools.
/// Empty `model`: the account's default model. `question`: number given by
/// [`crate::assistant::question_started`], to stop it.
pub fn ask(
    kind: EngineKind,
    model: &str,
    system: &str,
    prompt: &str,
    question: u64,
) -> Result<String, String> {
    let path = find(kind).ok_or_else(|| match kind {
        EngineKind::Codex => "Codex n'est plus trouvé sur cet ordinateur.".to_string(),
        _ => "Claude Code n'est plus trouvé sur cet ordinateur.".to_string(),
    })?;
    let mut cmd = command(&path);
    let model = model.trim();
    match kind {
        EngineKind::Codex => {
            let out = work_dir().join(format!("reponse-{}.txt", std::process::id()));
            let _ = std::fs::remove_file(&out);
            cmd.args([
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--ignore-rules",
                "--sandbox",
                "read-only",
                "--color",
                "never",
                "-c",
                "approval_policy=\"never\"",
                "-c",
                "web_search=\"disabled\"",
            ]);
            for f in [
                "shell_tool",
                "unified_exec",
                "apps",
                "plugins",
                "browser_use",
                "in_app_browser",
                "computer_use",
                "image_generation",
                "view_image",
                "hooks",
            ] {
                cmd.args(["--disable", f]);
            }
            if !model.is_empty() {
                cmd.args(["-m", model]);
            }
            cmd.arg("-o").arg(&out).arg("-");
            // Codex has no option for instructions: they open the message.
            let input = format!("{system}\n\n---\n\n{prompt}");
            let (ok, stdout, stderr) = run(cmd, &input, ANSWER_TIMEOUT, Some(question))?;
            let text = std::fs::read_to_string(&out).unwrap_or_default();
            let _ = std::fs::remove_file(&out);
            if ok && !text.trim().is_empty() {
                Ok(text)
            } else if ok && !stdout.trim().is_empty() {
                Ok(stdout)
            } else {
                Err(last_error(&stderr).unwrap_or_else(|| "Codex n'a pas répondu.".into()))
            }
        }
        _ => {
            cmd.args([
                "-p",
                "--output-format",
                "json",
                "--no-session-persistence",
                "--max-turns",
                "1",
                "--tools",
                "",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--system-prompt",
                system,
            ]);
            if !model.is_empty() {
                cmd.args(["--model", model]);
            }
            // Last: the deny list takes all the words that follow.
            cmd.args(["--disallowedTools", "*"]);
            let (ok, stdout, stderr) = run(cmd, prompt, ANSWER_TIMEOUT, Some(question))?;
            match serde_json::from_str::<Value>(stdout.trim()) {
                Ok(v) => {
                    let text = v
                        .get("result")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if v.get("is_error").and_then(Value::as_bool).unwrap_or(!ok) {
                        Err(if text.is_empty() {
                            "Claude a renvoyé une erreur.".into()
                        } else {
                            text
                        })
                    } else {
                        Ok(text)
                    }
                }
                Err(_) if ok && !stdout.trim().is_empty() => Ok(stdout),
                Err(_) => Err(last_error(&stderr)
                    .or_else(|| last_error(&stdout))
                    .unwrap_or_else(|| "Claude n'a pas répondu.".into())),
            }
        }
    }
}

/// A program's last meaningful error line.
fn last_error(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .rev()
        .find(|l| !l.is_empty() && !l.starts_with("WARNING"))
        .map(|l| l.chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_dirs_have_no_duplicates() {
        let d = search_dirs();
        let set: std::collections::HashSet<_> = d.iter().collect();
        assert_eq!(set.len(), d.len());
        assert!(d.iter().any(|p| p.ends_with(".local/bin")));
    }

    #[test]
    #[cfg(unix)]
    fn work_dir_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = work_dir();
        assert!(!d.starts_with("/tmp"), "{d:?}");
        let mode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn last_error_line() {
        assert_eq!(
            last_error("ok\nERROR: unexpected status 401\nWARNING: x\n").as_deref(),
            Some("ERROR: unexpected status 401")
        );
        assert_eq!(last_error("  \n"), None);
    }
}
