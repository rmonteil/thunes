//! Accès aux données : schéma, migrations et opérations CRUD.

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::{Error, Result};
use crate::model::{Account, AccountKind, Cents, NewAccount, Valuation};
use crate::vault::{self, VaultPaths};

/// Migrations appliquées dans l'ordre ; l'index + 1 est stocké dans `user_version`.
const MIGRATIONS: &[&str] = &[r#"
    CREATE TABLE accounts (
        id           INTEGER PRIMARY KEY,
        name         TEXT    NOT NULL,
        institution  TEXT    NOT NULL DEFAULT '',
        kind         TEXT    NOT NULL,
        currency     TEXT    NOT NULL DEFAULT 'EUR',
        archived     INTEGER NOT NULL DEFAULT 0,
        created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE TABLE valuations (
        id           INTEGER PRIMARY KEY,
        account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        date         TEXT    NOT NULL,
        value_cents  INTEGER NOT NULL,
        source       TEXT    NOT NULL DEFAULT 'manual',
        UNIQUE (account_id, date)
    );
    CREATE INDEX valuations_by_date ON valuations(date);
"#];

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Crée un nouveau coffre chiffré.
    pub fn create(paths: &VaultPaths, password: &str) -> Result<Self> {
        Self::init(vault::create(paths, password)?)
    }

    /// Ouvre un coffre chiffré existant.
    pub fn open(paths: &VaultPaths, password: &str) -> Result<Self> {
        Self::init(vault::open(paths, password)?)
    }

    /// Base non chiffrée en mémoire, pour les tests.
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: usize = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?
            as usize;
        let tx = self.conn.transaction()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---------------------------------------------------------------- comptes

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, institution, kind, currency, archived, created_at
             FROM accounts ORDER BY archived, name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], account_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_account(&self, id: i64) -> Result<Account> {
        self.conn
            .query_row(
                "SELECT id, name, institution, kind, currency, archived, created_at
                 FROM accounts WHERE id = ?1",
                [id],
                account_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn create_account(&self, new: &NewAccount) -> Result<Account> {
        let name = new.name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("le nom du compte est obligatoire".into()));
        }
        self.conn.execute(
            "INSERT INTO accounts (name, institution, kind) VALUES (?1, ?2, ?3)",
            params![name, new.institution.trim(), new.kind.as_str()],
        )?;
        self.get_account(self.conn.last_insert_rowid())
    }

    pub fn update_account(&self, id: i64, new: &NewAccount, archived: bool) -> Result<Account> {
        let name = new.name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("le nom du compte est obligatoire".into()));
        }
        let n = self.conn.execute(
            "UPDATE accounts SET name = ?2, institution = ?3, kind = ?4, archived = ?5 WHERE id = ?1",
            params![id, name, new.institution.trim(), new.kind.as_str(), archived],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        self.get_account(id)
    }

    pub fn delete_account(&self, id: i64) -> Result<()> {
        let n = self.conn.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    // ----------------------------------------------------------- valorisations

    /// Enregistre la valeur d'un compte à une date. Remplace la valeur existante
    /// pour ce couple (compte, date).
    pub fn set_valuation(
        &self,
        account_id: i64,
        date: NaiveDate,
        value_cents: Cents,
        source: &str,
    ) -> Result<Valuation> {
        self.get_account(account_id)?;
        self.conn.execute(
            "INSERT INTO valuations (account_id, date, value_cents, source)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (account_id, date)
             DO UPDATE SET value_cents = excluded.value_cents, source = excluded.source",
            params![account_id, date.to_string(), value_cents, source],
        )?;
        self.conn
            .query_row(
                "SELECT id, account_id, date, value_cents, source FROM valuations
                 WHERE account_id = ?1 AND date = ?2",
                params![account_id, date.to_string()],
                valuation_from_row,
            )
            .map_err(Into::into)
    }

    pub fn delete_valuation(&self, id: i64) -> Result<()> {
        let n = self.conn.execute("DELETE FROM valuations WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Valorisations d'un compte, de la plus récente à la plus ancienne.
    pub fn list_valuations(&self, account_id: i64) -> Result<Vec<Valuation>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, value_cents, source FROM valuations
             WHERE account_id = ?1 ORDER BY date DESC",
        )?;
        let rows = stmt.query_map([account_id], valuation_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Toutes les valorisations, triées par date croissante.
    pub fn all_valuations(&self) -> Result<Vec<Valuation>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, date, value_cents, source FROM valuations ORDER BY date, account_id",
        )?;
        let rows = stmt.query_map([], valuation_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

fn account_from_row(r: &Row<'_>) -> rusqlite::Result<Account> {
    let kind: String = r.get(3)?;
    Ok(Account {
        id: r.get(0)?,
        name: r.get(1)?,
        institution: r.get(2)?,
        kind: AccountKind::parse(&kind).unwrap_or(AccountKind::Autre),
        currency: r.get(4)?,
        archived: r.get(5)?,
        created_at: r.get(6)?,
    })
}

fn valuation_from_row(r: &Row<'_>) -> rusqlite::Result<Valuation> {
    let date: String = r.get(2)?;
    let date = NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Valuation {
        id: r.get(0)?,
        account_id: r.get(1)?,
        date,
        value_cents: r.get(3)?,
        source: r.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn new(name: &str, kind: AccountKind) -> NewAccount {
        NewAccount { name: name.into(), institution: "BoursoBank".into(), kind }
    }

    #[test]
    fn account_crud() {
        let s = Store::in_memory().unwrap();
        let a = s.create_account(&new("  PEA  ", AccountKind::Pea)).unwrap();
        assert_eq!(a.name, "PEA");
        assert_eq!(a.kind, AccountKind::Pea);

        let a = s.update_account(a.id, &new("PEA Bourso", AccountKind::Pea), true).unwrap();
        assert_eq!(a.name, "PEA Bourso");
        assert!(a.archived);

        assert!(matches!(s.create_account(&new(" ", AccountKind::Pea)), Err(Error::Invalid(_))));
        s.delete_account(a.id).unwrap();
        assert!(s.list_accounts().unwrap().is_empty());
        assert!(matches!(s.delete_account(a.id), Err(Error::NotFound)));
    }

    #[test]
    fn valuation_upsert_and_cascade() {
        let s = Store::in_memory().unwrap();
        let a = s.create_account(&new("Livret A", AccountKind::LivretA)).unwrap();
        s.set_valuation(a.id, d("2026-01-01"), 1_000_00, "manual").unwrap();
        s.set_valuation(a.id, d("2026-02-01"), 1_200_00, "manual").unwrap();
        // même date : remplace
        s.set_valuation(a.id, d("2026-02-01"), 1_250_00, "manual").unwrap();

        let v = s.list_valuations(a.id).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].date, d("2026-02-01"));
        assert_eq!(v[0].value_cents, 1_250_00);

        assert!(matches!(
            s.set_valuation(999, d("2026-01-01"), 1, "manual"),
            Err(Error::NotFound)
        ));

        s.delete_account(a.id).unwrap();
        assert!(s.all_valuations().unwrap().is_empty());
    }

    #[test]
    fn encrypted_store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        {
            let s = Store::create(&paths, "mot de passe solide").unwrap();
            let a = s.create_account(&new("CTO", AccountKind::Cto)).unwrap();
            s.set_valuation(a.id, d("2026-03-01"), 5_000_00, "manual").unwrap();
        }
        let s = Store::open(&paths, "mot de passe solide").unwrap();
        assert_eq!(s.list_accounts().unwrap().len(), 1);
        assert_eq!(s.all_valuations().unwrap()[0].value_cents, 5_000_00);
    }
}
