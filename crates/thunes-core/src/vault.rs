//! Coffre chiffré : une base SQLCipher dont la clé est dérivée du mot de passe
//! maître par Argon2id. Le mot de passe n'est jamais stocké.
//!
//! Fichiers dans le dossier de données :
//! - `thunes.db`   : base SQLite chiffrée (AES-256, SQLCipher 4)
//! - `thunes.salt` : sel aléatoire de 16 octets pour Argon2id (non secret)

use std::fs;
use std::path::{Path, PathBuf};

use argon2::{Algorithm, Argon2, Params, Version};
use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

pub const MIN_PASSWORD_LEN: usize = 8;
const SALT_LEN: usize = 16;
const KEY_LEN: usize = 32;

/// Paramètres Argon2id : 64 Mio, 3 passes. ~0,3 s sur une machine récente.
fn kdf() -> Argon2<'static> {
    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN)).expect("paramètres Argon2 valides");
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
    // Format « clé brute » de SQLCipher : x'<64 hex>'
    Ok(Zeroizing::new(format!("x'{}'", hex::encode(key.as_ref()))))
}

fn apply_key(conn: &Connection, key: &str) -> Result<()> {
    // Un mauvais mot de passe est un cas normal : pas de log SQLCipher sur stderr.
    conn.pragma_update(None, "cipher_log_level", "NONE")?;
    conn.pragma_update(None, "key", key)?;
    Ok(())
}

/// Vérifie que la clé ouvre bien la base (SQLCipher ne le dit qu'à la première lecture).
fn check_key(conn: &Connection) -> Result<()> {
    match conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::NotADatabase =>
        {
            Err(Error::WrongPassword)
        }
        Err(e) => Err(e.into()),
    }
}

/// Crée un nouveau coffre vide protégé par `password`.
pub fn create(paths: &VaultPaths, password: &str) -> Result<Connection> {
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
    Ok(conn)
}

/// Ouvre un coffre existant.
pub fn open(paths: &VaultPaths, password: &str) -> Result<Connection> {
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
    Ok(conn)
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

        assert!(matches!(open(&paths, "wrong password"), Err(Error::WrongPassword)));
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
    fn rejects_short_password_and_double_creation() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        assert!(matches!(create(&paths, "court"), Err(Error::PasswordTooShort(_))));
        create(&paths, "correct horse").unwrap();
        assert!(matches!(create(&paths, "correct horse"), Err(Error::VaultExists)));
    }
}
