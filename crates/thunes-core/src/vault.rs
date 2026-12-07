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

/// Clé SQLCipher dérivée du mot de passe (format « clé brute »), gardée en mémoire
/// tant que le coffre est ouvert pour ouvrir des connexions de lecture en plus
/// sans refaire la dérivation Argon2id. Effacée de la mémoire à la fermeture.
pub type Key = Zeroizing<String>;

/// Crée un nouveau coffre vide protégé par `password`.
pub fn create(paths: &VaultPaths, password: &str) -> Result<Connection> {
    create_keyed(paths, password).map(|(c, _)| c)
}

/// Comme `create`, en rendant aussi la clé.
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

/// Ouvre un coffre existant.
pub fn open(paths: &VaultPaths, password: &str) -> Result<Connection> {
    open_keyed(paths, password).map(|(c, _)| c)
}

/// Comme `open`, en rendant aussi la clé.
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

/// Connexion de lecture en plus sur un coffre déjà ouvert (clé déjà dérivée) :
/// les écrans lisent en parallèle au lieu d'attendre chacun leur tour.
/// `query_only` interdit toute écriture par cette connexion.
pub fn open_reader(db: &Path, key: &str) -> Result<Connection> {
    let conn = Connection::open(db)?;
    apply_key(&conn, key)?;
    check_key(&conn)?;
    conn.execute_batch("PRAGMA query_only = ON;")?;
    Ok(conn)
}

/// En-tête d'un fichier de sauvegarde `.thunes` : sel puis base chiffrée.
const BACKUP_MAGIC: &[u8; 10] = b"THUNESBK1\n";

/// Copie chiffrée du coffre en un seul fichier : il s'ouvre avec le même mot de passe.
/// La base reste chiffrée de bout en bout ; seul le sel (non secret) l'accompagne.
pub fn backup_bytes(conn: &Connection, paths: &VaultPaths) -> Result<Vec<u8>> {
    // Tout ce qui est encore dans le journal WAL passe dans le fichier principal.
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    let salt = fs::read(&paths.salt)?;
    let db = fs::read(&paths.db)?;
    let mut out = Vec::with_capacity(BACKUP_MAGIC.len() + salt.len() + db.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&db);
    Ok(out)
}

/// Restaure une sauvegarde après avoir vérifié qu'elle s'ouvre avec `password`.
/// Un coffre existant est conservé à côté (`thunes.db.avant-restauration`).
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
    // Vérification : le mot de passe ouvre bien la sauvegarde.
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

/// Prépare le changement de mot de passe : vérifie l'ancien, puis écrit une copie
/// de la base chiffrée avec la nouvelle clé (`thunes.db.nouveau` + `thunes.salt.nouveau`).
/// La connexion doit ensuite être fermée avant `finish_rekey`.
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

/// Remplace le coffre par la copie re-chiffrée (connexion fermée).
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
