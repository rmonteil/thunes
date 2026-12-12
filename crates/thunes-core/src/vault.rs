//! Encrypted vault: a SQLCipher database whose key is derived from the master
//! password with Argon2id. The password is never stored.
//!
//! Files in the data folder:
//! - `thunes.db`   : encrypted SQLite database (AES-256, SQLCipher 4)
//! - `thunes.salt` : random 16-byte salt for Argon2id (not secret)

use std::fs;
use std::path::{Path, PathBuf};

use argon2::{Algorithm, Argon2, Params, Version};
use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

pub const MIN_PASSWORD_LEN: usize = 8;
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;

/// Argon2id parameters: 64 MiB, 3 passes. ~0.3 s on a recent machine.
fn kdf() -> Argon2<'static> {
    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN)).expect("valid Argon2 parameters");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

#[derive(Debug, Clone)]
pub struct VaultPaths {
    pub db: PathBuf,
    pub salt: PathBuf,
}

impl VaultPaths {
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            db: dir.join("thunes.db"),
            salt: dir.join("thunes.salt"),
        }
    }

    pub fn exists(&self) -> bool {
        self.db.exists() && self.salt.exists()
    }
}

fn derive_key(password: &str, salt: &[u8]) -> Result<Zeroizing<String>> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    kdf()
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| Error::Crypto(e.to_string()))?;
    // SQLCipher "raw key" format: x'<64 hex>'
    Ok(Zeroizing::new(format!("x'{}'", hex::encode(key.as_ref()))))
}

fn apply_key(conn: &Connection, key: &str) -> Result<()> {
    // A wrong password is a normal case: no SQLCipher log on stderr.
    conn.pragma_update(None, "cipher_log_level", "NONE")?;
    conn.pragma_update(None, "key", key)?;
    Ok(())
}

/// Checks that the key actually opens the database (SQLCipher only tells on the first read).
fn check_key(conn: &Connection) -> Result<()> {
    match conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    }) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::NotADatabase =>
        {
            Err(Error::WrongPassword)
        }
        Err(e) => Err(e.into()),
    }
}

/// SQLCipher key derived from the password ("raw key" format), kept in memory
/// while the vault is open to open additional read connections
/// without redoing the Argon2id derivation. Wiped from memory on close.
pub type Key = Zeroizing<String>;

/// Creates a new empty vault protected by `password`.
pub fn create(paths: &VaultPaths, password: &str) -> Result<Connection> {
    create_keyed(paths, password).map(|(c, _)| c)
}

/// Like `create`, also returning the key.
pub fn create_keyed(paths: &VaultPaths, password: &str) -> Result<(Connection, Key)> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(Error::PasswordTooShort(MIN_PASSWORD_LEN));
    }
    if paths.db.exists() {
        return Err(Error::VaultExists);
    }
    if let Some(parent) = paths.db.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|e| Error::Crypto(e.to_string()))?;
    let key = derive_key(password, &salt)?;

    let conn = Connection::open(&paths.db)?;
    apply_key(&conn, &key)?;
    check_key(&conn)?;
    fs::write(&paths.salt, salt)?;
    restrict_permissions(&paths.db);
    restrict_permissions(&paths.salt);
    Ok((conn, key))
}

/// Opens an existing vault.
pub fn open(paths: &VaultPaths, password: &str) -> Result<Connection> {
    open_keyed(paths, password).map(|(c, _)| c)
}

/// Like `open`, also returning the key.
pub fn open_keyed(paths: &VaultPaths, password: &str) -> Result<(Connection, Key)> {
    if !paths.exists() {
        return Err(Error::VaultMissing);
    }
    let salt = fs::read(&paths.salt)?;
    if salt.len() != SALT_LEN {
        return Err(Error::Crypto("fichier de sel corrompu".into()));
    }
    let key = derive_key(password, &salt)?;
    let conn = Connection::open(&paths.db)?;
    apply_key(&conn, &key)?;
    check_key(&conn)?;
    Ok((conn, key))
}

/// Additional read connection on an already open vault (key already derived):
/// screens read in parallel instead of each waiting their turn.
/// `query_only` forbids any write through this connection.
pub fn open_reader(db: &Path, key: &str) -> Result<Connection> {
    let conn = Connection::open(db)?;
    apply_key(&conn, key)?;
    check_key(&conn)?;
    conn.execute_batch("PRAGMA query_only = ON;")?;
    Ok(conn)
}

/// Opens an existing vault with a key already derived (same salt): used to
/// reopen a vault whose files were just replaced by a synced copy, without
/// asking for the password again.
pub fn open_with_key(paths: &VaultPaths, key: &str) -> Result<(Connection, Key)> {
    if !paths.exists() {
        return Err(Error::VaultMissing);
    }
    let conn = Connection::open(&paths.db)?;
    apply_key(&conn, key)?;
    check_key(&conn)?;
    Ok((conn, Zeroizing::new(key.to_string())))
}

/// Salt of a backup file (`None` if it is not one).
pub fn backup_salt(bytes: &[u8]) -> Option<&[u8]> {
    let body = bytes.strip_prefix(BACKUP_MAGIC.as_slice())?;
    (body.len() > SALT_LEN).then(|| &body[..SALT_LEN])
}

/// The file is a Thunes backup (header and minimal size).
pub fn is_backup(bytes: &[u8]) -> bool {
    backup_salt(bytes).is_some()
}

/// The closed vault's files laid out as a backup file (no checkpoint: the
/// vault must be closed, otherwise use `backup_bytes`).
pub fn closed_backup_bytes(paths: &VaultPaths) -> Result<Vec<u8>> {
    let salt = fs::read(&paths.salt)?;
    let db = fs::read(&paths.db)?;
    let mut out = Vec::with_capacity(BACKUP_MAGIC.len() + salt.len() + db.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&db);
    Ok(out)
}

/// The closed vault still has a non-empty write-ahead journal (Thunes was
/// stopped abruptly): its files alone do not hold every change.
pub fn has_pending_journal(paths: &VaultPaths) -> bool {
    fs::metadata(paths.db.with_extension("db-wal")).is_ok_and(|m| m.len() > 0)
}

/// Replaces a closed vault's files with a backup, without checking the
/// password (the caller opens it right after). The previous files are kept
/// until the new ones are in place.
pub fn install_backup(paths: &VaultPaths, bytes: &[u8]) -> Result<()> {
    let body = bytes
        .strip_prefix(BACKUP_MAGIC.as_slice())
        .ok_or_else(|| Error::Invalid("Ce fichier n'est pas une sauvegarde Thunes.".into()))?;
    if body.len() <= SALT_LEN {
        return Err(Error::Invalid("Sauvegarde vide ou abîmée.".into()));
    }
    let (salt, db) = body.split_at(SALT_LEN);
    let dir = paths.db.parent().map(Path::to_path_buf).unwrap_or_default();
    fs::create_dir_all(&dir)?;
    let staged_db = dir.join("thunes.db.reception");
    let staged_salt = dir.join("thunes.salt.reception");
    fs::write(&staged_db, db)?;
    fs::write(&staged_salt, salt)?;
    for ext in ["db-wal", "db-shm"] {
        let _ = fs::remove_file(paths.db.with_extension(ext));
    }
    fs::rename(&staged_db, &paths.db)?;
    fs::rename(&staged_salt, &paths.salt)?;
    restrict_permissions(&paths.db);
    restrict_permissions(&paths.salt);
    Ok(())
}

/// Header of a `.thunes` backup file: salt, then encrypted database.
const BACKUP_MAGIC: &[u8; 10] = b"THUNESBK1\n";

/// Encrypted copy of the vault in a single file: it opens with the same password.
/// The database stays encrypted end to end; only the (non-secret) salt goes with it.
pub fn backup_bytes(conn: &Connection, paths: &VaultPaths) -> Result<Vec<u8>> {
    // Everything still in the WAL journal goes into the main file.
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    let salt = fs::read(&paths.salt)?;
    let db = fs::read(&paths.db)?;
    let mut out = Vec::with_capacity(BACKUP_MAGIC.len() + salt.len() + db.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&db);
    Ok(out)
}

/// Restores a backup after checking that it opens with `password`.
/// An existing vault is kept alongside (`thunes.db.avant-restauration`).
pub fn restore_backup(paths: &VaultPaths, bytes: &[u8], password: &str) -> Result<()> {
    let body = bytes
        .strip_prefix(BACKUP_MAGIC.as_slice())
        .ok_or_else(|| Error::Invalid("Ce fichier n'est pas une sauvegarde Thunes.".into()))?;
    if body.len() <= SALT_LEN {
        return Err(Error::Invalid("Sauvegarde vide ou abîmée.".into()));
    }
    let (salt, db) = body.split_at(SALT_LEN);
    let dir = paths.db.parent().map(Path::to_path_buf).unwrap_or_default();
    fs::create_dir_all(&dir)?;
    let staging = VaultPaths {
        db: dir.join("thunes.db.restauration"),
        salt: dir.join("thunes.salt.restauration"),
    };
    fs::write(&staging.db, db)?;
    fs::write(&staging.salt, salt)?;
    // Check: the password does open the backup.
    if let Err(e) = open(&staging, password) {
        let _ = fs::remove_file(&staging.db);
        let _ = fs::remove_file(&staging.salt);
        return Err(e);
    }
    if paths.db.exists() {
        fs::rename(&paths.db, dir.join("thunes.db.avant-restauration"))?;
        if paths.salt.exists() {
            fs::rename(&paths.salt, dir.join("thunes.salt.avant-restauration"))?;
        }
    }
    for ext in ["db-wal", "db-shm"] {
        let _ = fs::remove_file(paths.db.with_extension(ext));
    }
    fs::rename(&staging.db, &paths.db)?;
    fs::rename(&staging.salt, &paths.salt)?;
    restrict_permissions(&paths.db);
    restrict_permissions(&paths.salt);
    Ok(())
}

/// Prepares the password change: checks the old one, then writes a copy
/// of the database encrypted with the new key (`thunes.db.nouveau` + `thunes.salt.nouveau`).
/// The connection must then be closed before `finish_rekey`.
pub fn prepare_rekey(conn: &Connection, paths: &VaultPaths, old: &str, new: &str) -> Result<()> {
    if new.chars().count() < MIN_PASSWORD_LEN {
        return Err(Error::PasswordTooShort(MIN_PASSWORD_LEN));
    }
    drop(open(paths, old)?);
    let staged = rekey_paths(paths);
    let _ = fs::remove_file(&staged.db);
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|e| Error::Crypto(e.to_string()))?;
    let key = derive_key(new, &salt)?;
    let target = staged.db.to_string_lossy().into_owned();
    conn.execute(
        "ATTACH DATABASE ?1 AS rekeyed KEY ?2",
        rusqlite::params![target, key.as_str()],
    )?;
    let res = (|| -> Result<()> {
        conn.query_row("SELECT sqlcipher_export('rekeyed')", [], |_| Ok(()))?;
        let version: i64 = conn.query_row("PRAGMA main.user_version", [], |r| r.get(0))?;
        conn.execute_batch(&format!("PRAGMA rekeyed.user_version = {version};"))?;
        Ok(())
    })();
    conn.execute_batch("DETACH DATABASE rekeyed;")?;
    res?;
    fs::write(&staged.salt, salt)?;
    Ok(())
}

/// Replaces the vault with the re-encrypted copy (connection closed).
pub fn finish_rekey(paths: &VaultPaths) -> Result<()> {
    let staged = rekey_paths(paths);
    if !staged.db.exists() || !staged.salt.exists() {
        return Err(Error::Invalid(
            "changement de mot de passe non préparé".into(),
        ));
    }
    let dir = paths.db.parent().map(Path::to_path_buf).unwrap_or_default();
    let old = VaultPaths {
        db: dir.join("thunes.db.ancien"),
        salt: dir.join("thunes.salt.ancien"),
    };
    for ext in ["db-wal", "db-shm"] {
        let _ = fs::remove_file(paths.db.with_extension(ext));
    }
    fs::rename(&paths.db, &old.db)?;
    fs::rename(&paths.salt, &old.salt)?;
    fs::rename(&staged.db, &paths.db)?;
    fs::rename(&staged.salt, &paths.salt)?;
    restrict_permissions(&paths.db);
    restrict_permissions(&paths.salt);
    let _ = fs::remove_file(&old.db);
    let _ = fs::remove_file(&old.salt);
    Ok(())
}

fn rekey_paths(paths: &VaultPaths) -> VaultPaths {
    let dir = paths.db.parent().map(Path::to_path_buf).unwrap_or_default();
    VaultPaths {
        db: dir.join("thunes.db.nouveau"),
        salt: dir.join("thunes.salt.nouveau"),
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_then_open_and_reject_wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        {
            let conn = create(&paths, "correct horse").unwrap();
            conn.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (42);")
                .unwrap();
        }
        let conn = open(&paths, "correct horse").unwrap();
        let x: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 42);

        assert!(matches!(
            open(&paths, "wrong password"),
            Err(Error::WrongPassword)
        ));
    }

    #[test]
    fn database_file_is_not_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        {
            let conn = create(&paths, "correct horse").unwrap();
            conn.execute_batch("CREATE TABLE secret(x); INSERT INTO secret VALUES ('BoursoBank');")
                .unwrap();
        }
        let bytes = fs::read(&paths.db).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"));
        assert!(!bytes.windows(10).any(|w| w == b"BoursoBank"));
    }

    #[test]
    fn backup_restores_with_same_password() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        let bytes = {
            let conn = create(&paths, "correct horse").unwrap();
            conn.execute_batch(
                "PRAGMA journal_mode = WAL; CREATE TABLE t(x); INSERT INTO t VALUES (7);",
            )
            .unwrap();
            backup_bytes(&conn, &paths).unwrap()
        };
        let other = tempfile::tempdir().unwrap();
        let target = VaultPaths::in_dir(other.path());
        assert!(matches!(
            restore_backup(&target, &bytes, "wrong password"),
            Err(Error::WrongPassword)
        ));
        assert!(!target.db.exists());
        restore_backup(&target, &bytes, "correct horse").unwrap();
        let conn = open(&target, "correct horse").unwrap();
        let x: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 7);
        assert!(restore_backup(&target, b"pas une sauvegarde", "correct horse").is_err());
    }

    #[test]
    fn change_password() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        {
            let conn = create(&paths, "correct horse").unwrap();
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA user_version = 9; CREATE TABLE t(x); INSERT INTO t VALUES (42);").unwrap();
            assert!(matches!(
                prepare_rekey(&conn, &paths, "mauvais mot", "nouveau secret"),
                Err(Error::WrongPassword)
            ));
            prepare_rekey(&conn, &paths, "correct horse", "nouveau secret").unwrap();
        }
        finish_rekey(&paths).unwrap();
        assert!(matches!(
            open(&paths, "correct horse"),
            Err(Error::WrongPassword)
        ));
        let conn = open(&paths, "nouveau secret").unwrap();
        let x: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!((x, v), (42, 9));
    }

    #[test]
    fn rejects_short_password_and_double_creation() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        assert!(matches!(
            create(&paths, "court"),
            Err(Error::PasswordTooShort(_))
        ));
        create(&paths, "correct horse").unwrap();
        assert!(matches!(
            create(&paths, "correct horse"),
            Err(Error::VaultExists)
        ));
    }
}
