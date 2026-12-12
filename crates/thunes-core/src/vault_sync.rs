//! Synced copy of a vault, to use the same vault on several devices
//! (computer, phone) without any Thunes server.
//!
//! The user chooses where the copy lives: a file in a folder that their
//! own service synchronizes (Google Drive, Dropbox, Nextcloud, Syncthing…).
//! The copy is a regular encrypted backup (`.thunes`): it never leaves the
//! device unencrypted and opens with the vault's password.
//!
//! Each device keeps working on its own local vault and exchanges whole
//! copies with the shared file:
//! - at opening, a newer copy (written by another device) replaces the
//!   local vault ("pull");
//! - after local changes, the local vault is written to the copy ("push");
//! - if both changed since the last exchange, nothing is overwritten: the
//!   user chooses which version continues, and the other one is kept as a
//!   separate vault ("conflict").
//!
//! To tell who changed what, each device remembers, in `synchro.json` next to
//! the vault (plaintext: no figures, only fingerprints and the file's
//! location), the SHA-256 of the copy and of its own vault at the last
//! exchange. The copy's size and date are kept too: reading the whole
//! copy is only needed when they move.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::vault::{self, VaultPaths};

/// Sync settings and fingerprints, in the vault's folder.
pub const STATE_FILE: &str = "synchro.json";

/// Size and modification date of the copy: a cheap way to see it moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub len: u64,
    /// Milliseconds since 1970 (`None` when the storage does not say): two
    /// writes in the same second, with the same size, are still told apart.
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// Where the copy is: a file path (computer) or a document URI (phone).
    pub target: String,
    /// Name shown to the user (file name).
    pub label: String,
    /// SHA-256 of the copy at the last exchange.
    pub remote_hash: Option<String>,
    pub remote_stamp: Option<Stamp>,
    /// SHA-256 of the local vault (as a backup) at the last exchange.
    pub local_hash: Option<String>,
    /// Last successful exchange (local time, `YYYY-MM-DD HH:MM`).
    pub last_sync: Option<String>,
}

impl SyncState {
    pub fn load(dir: &Path) -> Option<Self> {
        fs::read_to_string(dir.join(STATE_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .filter(|s: &SyncState| !s.target.is_empty())
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join(STATE_FILE);
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).expect("JSON"))?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn remove(dir: &Path) {
        let _ = fs::remove_file(dir.join(STATE_FILE));
    }

    /// Records an exchange: the copy and the local vault hold `bytes`.
    pub fn record(&mut self, bytes: &[u8], stamp: Option<Stamp>) {
        let h = hash(bytes);
        self.remote_hash = Some(h.clone());
        self.local_hash = Some(h);
        self.remote_stamp = stamp;
        self.last_sync = Some(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string());
    }
}

/// Where the copy is stored. On a computer, a plain file
/// ([`FileRemote`]); on Android, a document of the storage access framework
/// (implemented in the app, which has access to the system).
pub trait Remote {
    /// `None`: the file does not exist (anymore).
    fn stamp(&self) -> Result<Option<Stamp>>;
    fn read(&self) -> Result<Vec<u8>>;
    fn write(&self, bytes: &[u8]) -> Result<()>;
}

/// Copy stored in a file of a synced folder.
pub struct FileRemote(pub PathBuf);

impl Remote for FileRemote {
    fn stamp(&self) -> Result<Option<Stamp>> {
        match fs::metadata(&self.0) {
            Ok(m) => Ok(Some(Stamp {
                len: m.len(),
                modified: m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn read(&self) -> Result<Vec<u8>> {
        Ok(fs::read(&self.0)?)
    }

    /// Written next to it then renamed: the sync service never sees half a file.
    fn write(&self, bytes: &[u8]) -> Result<()> {
        let name = self
            .0
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "thunes".into());
        let tmp = self.0.with_file_name(format!(".{name}.ecriture"));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &self.0)?;
        Ok(())
    }
}

pub fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// What to do after comparing the copy and the local vault.
#[derive(Debug)]
pub enum Plan {
    /// Nothing changed on either side.
    UpToDate,
    /// The copy is newer: it replaces the local vault.
    Pull(Vec<u8>),
    /// The local vault is newer (or the copy is missing): it is written to the copy.
    Push,
    /// Both changed since the last exchange: the user chooses.
    Conflict(Vec<u8>),
    /// The copy cannot be reached (offline, access withdrawn…): work goes on locally.
    Unreachable(String),
}

/// Compares the copy with the local vault. `local` is the local vault as a
/// backup (`vault::backup_bytes` when open, `vault::closed_backup_bytes` when
/// closed), `None` when it is known to have changed without reading it.
pub fn plan(state: &SyncState, remote: &dyn Remote, local: Option<&[u8]>) -> Plan {
    let local_hash = local.map(hash);
    let local_changed = local_hash.is_none() || local_hash != state.local_hash;
    let stamp = match remote.stamp() {
        Ok(Some(s)) => s,
        Ok(None) => return Plan::Push,
        Err(e) => return Plan::Unreachable(e.to_string()),
    };
    // Same size and date as at the last exchange: the copy has not moved.
    if state.remote_hash.is_some() && state.remote_stamp == Some(stamp) && stamp.modified.is_some()
    {
        return if local_changed {
            Plan::Push
        } else {
            Plan::UpToDate
        };
    }
    let bytes = match remote.read() {
        Ok(b) => b,
        Err(e) => return Plan::Unreachable(e.to_string()),
    };
    let remote_hash = hash(&bytes);
    if local_hash.as_deref() == Some(remote_hash.as_str()) {
        // Both hold the same thing (e.g. the copy was just written by this device).
        return Plan::UpToDate;
    }
    if !vault::is_backup(&bytes) {
        return Plan::Unreachable(
            "le fichier synchronisé n'est pas (ou plus) une sauvegarde Thunes".into(),
        );
    }
    let remote_changed = state.remote_hash.as_deref() != Some(remote_hash.as_str());
    match (remote_changed, local_changed) {
        (false, false) => Plan::UpToDate,
        (false, true) => Plan::Push,
        (true, false) => Plan::Pull(bytes),
        (true, true) => Plan::Conflict(bytes),
    }
}

/// Writes the local vault to the copy, unless the copy changed since the
/// last exchange (another device wrote it): then nothing is overwritten and
/// the copy's content is returned (conflict). `force` overwrites anyway
/// (the user chose this device's version).
pub fn push(
    state: &mut SyncState,
    remote: &dyn Remote,
    local: &[u8],
    force: bool,
) -> Result<Option<Vec<u8>>> {
    if !force {
        if let Some(stamp) = remote.stamp()? {
            let moved = state.remote_stamp != Some(stamp) || stamp.modified.is_none();
            if moved {
                let bytes = remote.read()?;
                let h = hash(&bytes);
                if state.remote_hash.as_deref() != Some(h.as_str()) && h != hash(local) {
                    return Ok(Some(bytes));
                }
            }
        }
    }
    remote.write(local)?;
    let stamp = remote.stamp().ok().flatten();
    state.record(local, stamp);
    Ok(None)
}

/// The local vault's fingerprint when closed, `None` if its files are not
/// enough to describe it (journal left by an abrupt stop: treated as changed).
pub fn closed_local(paths: &VaultPaths) -> Result<Option<Vec<u8>>> {
    if vault::has_pending_journal(paths) {
        return Ok(None);
    }
    vault::closed_backup_bytes(paths).map(Some)
}

/// Error shown when the copy cannot be used.
pub fn unreachable(reason: &str) -> Error {
    Error::Invalid(format!("Fichier synchronisé inaccessible : {reason}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// In-memory copy whose date moves on every write, like a real file.
    #[derive(Default)]
    struct Memory {
        bytes: RefCell<Option<Vec<u8>>>,
        writes: RefCell<i64>,
        offline: bool,
    }

    impl Remote for Memory {
        fn stamp(&self) -> Result<Option<Stamp>> {
            if self.offline {
                return Err(Error::Invalid("hors ligne".into()));
            }
            Ok(self.bytes.borrow().as_ref().map(|b| Stamp {
                len: b.len() as u64,
                modified: Some(*self.writes.borrow()),
            }))
        }
        fn read(&self) -> Result<Vec<u8>> {
            self.bytes.borrow().clone().ok_or(Error::NotFound)
        }
        fn write(&self, bytes: &[u8]) -> Result<()> {
            *self.bytes.borrow_mut() = Some(bytes.to_vec());
            *self.writes.borrow_mut() += 1;
            Ok(())
        }
    }

    fn backup(tag: &str) -> Vec<u8> {
        let mut b = b"THUNESBK1\n".to_vec();
        b.extend_from_slice(&[7u8; 16]);
        b.extend_from_slice(tag.as_bytes());
        b
    }

    fn linked(remote: &Memory, local: &[u8]) -> SyncState {
        let mut st = SyncState {
            target: "x".into(),
            ..Default::default()
        };
        assert!(push(&mut st, remote, local, false).unwrap().is_none());
        st
    }

    #[test]
    fn nothing_changed_means_up_to_date() {
        let remote = Memory::default();
        let v1 = backup("v1");
        let st = linked(&remote, &v1);
        assert!(matches!(plan(&st, &remote, Some(&v1)), Plan::UpToDate));
    }

    #[test]
    fn newer_copy_is_pulled_and_local_change_is_pushed() {
        let remote = Memory::default();
        let v1 = backup("v1");
        let st = linked(&remote, &v1);
        // Another device writes v2.
        remote.write(&backup("v2")).unwrap();
        match plan(&st, &remote, Some(&v1)) {
            Plan::Pull(b) => assert_eq!(b, backup("v2")),
            p => panic!("{p:?}"),
        }
        // Only this device changed.
        let remote = Memory::default();
        let st = linked(&remote, &v1);
        assert!(matches!(
            plan(&st, &remote, Some(&backup("v1-local"))),
            Plan::Push
        ));
        // Journal left behind: the local vault counts as changed.
        assert!(matches!(plan(&st, &remote, None), Plan::Push));
    }

    #[test]
    fn both_changed_is_a_conflict_and_push_refuses_to_overwrite() {
        let remote = Memory::default();
        let v1 = backup("v1");
        let mut st = linked(&remote, &v1);
        remote.write(&backup("phone")).unwrap();
        let mine = backup("computer");
        assert!(matches!(plan(&st, &remote, Some(&mine)), Plan::Conflict(_)));
        // A plain push does not overwrite the other device's work…
        let theirs = push(&mut st, &remote, &mine, false).unwrap();
        assert_eq!(theirs, Some(backup("phone")));
        assert_eq!(remote.read().unwrap(), backup("phone"));
        // …a forced one does (the user chose this version).
        assert!(push(&mut st, &remote, &mine, true).unwrap().is_none());
        assert_eq!(remote.read().unwrap(), mine);
        assert!(matches!(plan(&st, &remote, Some(&mine)), Plan::UpToDate));
    }

    #[test]
    fn missing_copy_is_recreated_and_offline_copy_is_reported() {
        let remote = Memory::default();
        let st = SyncState::default();
        assert!(matches!(plan(&st, &remote, Some(&backup("a"))), Plan::Push));
        let offline = Memory {
            offline: true,
            ..Default::default()
        };
        assert!(matches!(
            plan(&st, &offline, Some(&backup("a"))),
            Plan::Unreachable(_)
        ));
    }

    #[test]
    fn identical_content_is_up_to_date_even_if_the_date_moved() {
        let remote = Memory::default();
        let v1 = backup("v1");
        let st = linked(&remote, &v1);
        // The sync service rewrote the same bytes (new date).
        remote.write(&v1).unwrap();
        assert!(matches!(plan(&st, &remote, Some(&v1)), Plan::UpToDate));
    }

    #[test]
    fn a_file_that_is_not_a_backup_is_never_pulled() {
        let remote = Memory::default();
        let v1 = backup("v1");
        let st = linked(&remote, &v1);
        remote.write(b"not a vault").unwrap();
        assert!(matches!(
            plan(&st, &remote, Some(&v1)),
            Plan::Unreachable(_)
        ));
    }

    #[test]
    fn file_remote_writes_atomically_and_state_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let remote = FileRemote(dir.path().join("coffre.thunes"));
        assert_eq!(remote.stamp().unwrap(), None);
        let v1 = backup("v1");
        let mut st = SyncState {
            target: remote.0.to_string_lossy().into_owned(),
            label: "coffre.thunes".into(),
            ..Default::default()
        };
        assert!(push(&mut st, &remote, &v1, false).unwrap().is_none());
        assert_eq!(fs::read(&remote.0).unwrap(), v1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        st.save(dir.path()).unwrap();
        assert_eq!(SyncState::load(dir.path()), Some(st));
        SyncState::remove(dir.path());
        assert_eq!(SyncState::load(dir.path()), None);
    }

    #[test]
    fn real_vault_round_trip_through_the_copy() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let shared = tempfile::tempdir().unwrap();
        let remote = FileRemote(shared.path().join("coffre.thunes"));
        let pa = VaultPaths::in_dir(a.path());
        let pb = VaultPaths::in_dir(b.path());
        // Computer: a vault with one value, linked to the copy.
        let mut sa = SyncState {
            target: "x".into(),
            ..Default::default()
        };
        {
            let conn = vault::create(&pa, "mot de passe").unwrap();
            conn.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);")
                .unwrap();
            let bytes = vault::backup_bytes(&conn, &pa).unwrap();
            push(&mut sa, &remote, &bytes, false).unwrap();
        }
        // Phone: opens the copy with the password.
        vault::restore_backup(&pb, &remote.read().unwrap(), "mot de passe").unwrap();
        let mut sb = SyncState {
            target: "x".into(),
            ..Default::default()
        };
        sb.record(&remote.read().unwrap(), remote.stamp().unwrap());
        {
            let (conn, key) = vault::open_keyed(&pb, "mot de passe").unwrap();
            conn.execute_batch("INSERT INTO t VALUES (2);").unwrap();
            let bytes = vault::backup_bytes(&conn, &pb).unwrap();
            assert!(push(&mut sb, &remote, &bytes, false).unwrap().is_none());
            drop(conn);
            // The phone can reopen with the key it already has.
            assert!(vault::open_with_key(&pb, &key).is_ok());
        }
        // Computer, closed: the copy moved, the local vault did not → pull.
        let local = closed_local(&pa).unwrap();
        match plan(&sa, &remote, local.as_deref()) {
            Plan::Pull(bytes) => vault::install_backup(&pa, &bytes).unwrap(),
            p => panic!("{p:?}"),
        }
        let conn = vault::open(&pa, "mot de passe").unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
    }
}
