//! Lancement des programmes officiels de Claude (Claude Code) et de ChatGPT
//! (Codex), installés et connectés par l'utilisateur sur son ordinateur.
//!
//! Thunes ne touche jamais aux identifiants : il lance le programme tel quel,
//! qui utilise la connexion faite par l'utilisateur (`claude`, `codex login`).
//! Chaque lancement est déclenché par une question posée par l'utilisateur.
//! Tous les outils de ces programmes sont coupés : pas de lecture de fichier,
//! pas de commande, pas d'internet, pas de connecteur ; rien n'est gardé sur
//! le disque (`--no-session-persistence`, `--ephemeral`).
//!
//! Options relues le 08/12/2026 : code.claude.com/docs/en/cli-reference et
//! learn.chatgpt.com/docs/cli/reference (Codex 0.174).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use thunes_core::assistant::EngineKind;

/// Délai maximal d'une réponse.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(240);
/// Délai de la vérification de connexion.
const STATUS_TIMEOUT: Duration = Duration::from_secs(20);

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Dossiers où chercher les programmes : le PATH, plus les dossiers des
/// installeurs officiels (une appli lancée depuis le menu n'a pas toujours
/// `~/.local/bin` dans son PATH).
fn search_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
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
    // Node installé avec nvm : ~/.nvm/versions/node/<version>/bin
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

/// Chemin du programme, s'il est installé.
pub fn find(kind: EngineKind) -> Option<PathBuf> {
    let name = program(kind);
    search_dirs()
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Dossier de travail privé (droits 700) : la réponse de Codex y est écrite le
/// temps de la lire. Pas dans /tmp partagé, où un autre compte de l'ordinateur
/// pourrait la lire ou y glisser un lien. `$XDG_RUNTIME_DIR` (en mémoire, à
/// l'utilisateur seul) sinon `~/.cache`.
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

/// Commande prête à lancer, dans un dossier vide et avec un PATH qui contient
/// le dossier du programme (Codex installé par npm a besoin de `node`).
fn command(path: &Path) -> Command {
    let mut dirs = vec![path.parent().map(Path::to_path_buf).unwrap_or_default()];
    dirs.extend(search_dirs());
    let mut c = Command::new(path);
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

/// Lance la commande, écrit `input` sur son entrée et attend la fin (ou le délai).
fn run(mut cmd: Command, input: &str, timeout: Duration) -> Result<(bool, String, String), String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("lancement impossible : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_owned();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let mut out = child.stdout.take().expect("sortie");
    let mut err = child.stderr.take().expect("erreurs");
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
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    Ok((status.success(), stdout, stderr))
}

/// État d'un compte, pour l'écran de réglage.
#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub kind: EngineKind,
    pub installed: bool,
    pub path: Option<String>,
    pub logged_in: bool,
    /// Mode de connexion lu dans le programme (« claude.ai », « ChatGPT », « api_key »…).
    pub method: Option<String>,
    /// Message à montrer si quelque chose ne va pas.
    pub problem: Option<String>,
}

/// Vérifie qu'un programme est installé et connecté (sans rien demander au modèle).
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
    match run(cmd, "", STATUS_TIMEOUT) {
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

/// Pose une question au modèle par le programme officiel, sans aucun outil.
/// `model` vide : le modèle par défaut du compte.
pub fn ask(kind: EngineKind, model: &str, system: &str, prompt: &str) -> Result<String, String> {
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
            // Codex n'a pas d'option de consignes : elles ouvrent le message.
            let input = format!("{system}\n\n---\n\n{prompt}");
            let (ok, stdout, stderr) = run(cmd, &input, ANSWER_TIMEOUT)?;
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
            // En dernier : la liste des refus prend tous les mots qui suivent.
            cmd.args(["--disallowedTools", "*"]);
            let (ok, stdout, stderr) = run(cmd, prompt, ANSWER_TIMEOUT)?;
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

/// Dernière ligne d'erreur parlante d'un programme.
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
    fn dossiers_de_recherche_sans_doublon() {
        let d = search_dirs();
        let set: std::collections::HashSet<_> = d.iter().collect();
        assert_eq!(set.len(), d.len());
        assert!(d.iter().any(|p| p.ends_with(".local/bin")));
    }

    #[test]
    #[cfg(unix)]
    fn dossier_de_travail_prive() {
        use std::os::unix::fs::PermissionsExt;
        let d = work_dir();
        assert!(!d.starts_with("/tmp"), "{d:?}");
        let mode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn derniere_erreur() {
        assert_eq!(
            last_error("ok\nERROR: unexpected status 401\nWARNING: x\n").as_deref(),
            Some("ERROR: unexpected status 401")
        );
        assert_eq!(last_error("  \n"), None);
    }
}
