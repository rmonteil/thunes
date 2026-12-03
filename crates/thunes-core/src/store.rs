//! Accès aux données : schéma, migrations et opérations CRUD.

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::{Error, Result};
use crate::model::{Account, AccountKind, Cents, Link, LinkStatus, NewAccount, Provider, Valuation};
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
"#, r#"
    -- Connexions automatiques (Coinbase, banques). `config` contient les clés
    -- d'API : il n'est lisible qu'une fois le coffre déverrouillé.
    CREATE TABLE links (
        id            INTEGER PRIMARY KEY,
        provider      TEXT    NOT NULL,
        label         TEXT    NOT NULL,
        config        TEXT    NOT NULL DEFAULT '{}',
        status        TEXT    NOT NULL DEFAULT 'active',
        last_sync_at  TEXT,
        last_error    TEXT,
        expires_at    TEXT,
        created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    ALTER TABLE accounts ADD COLUMN link_id INTEGER REFERENCES links(id) ON DELETE SET NULL;
    ALTER TABLE accounts ADD COLUMN external_id TEXT;
    CREATE UNIQUE INDEX accounts_by_external_id ON accounts(link_id, external_id)
        WHERE link_id IS NOT NULL;
"#, r#"
    -- Cumul des versements à la date de la valorisation (facultatif) :
    -- permet de calculer la plus-value latente (valeur - versé).
    ALTER TABLE valuations ADD COLUMN invested_cents INTEGER;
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
            "SELECT id, name, institution, kind, currency, archived, created_at, link_id
             FROM accounts ORDER BY archived, name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], account_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_account(&self, id: i64) -> Result<Account> {
        self.conn
            .query_row(
                "SELECT id, name, institution, kind, currency, archived, created_at, link_id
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
    /// pour ce couple (compte, date) mais conserve le montant versé déjà saisi.
    pub fn set_valuation(
        &self,
        account_id: i64,
        date: NaiveDate,
        value_cents: Cents,
        source: &str,
    ) -> Result<Valuation> {
        self.upsert_valuation(account_id, date, value_cents, None, source)
    }

    /// Comme `set_valuation`, en fixant aussi le cumul des versements
    /// (`None` l'efface).
    pub fn set_valuation_with_invested(
        &self,
        account_id: i64,
        date: NaiveDate,
        value_cents: Cents,
        invested_cents: Option<Cents>,
        source: &str,
    ) -> Result<Valuation> {
        self.upsert_valuation(account_id, date, value_cents, Some(invested_cents), source)
    }

    fn upsert_valuation(
        &self,
        account_id: i64,
        date: NaiveDate,
        value_cents: Cents,
        invested: Option<Option<Cents>>,
        source: &str,
    ) -> Result<Valuation> {
        self.get_account(account_id)?;
        let replace_invested = invested.is_some();
        self.conn.execute(
            "INSERT INTO valuations (account_id, date, value_cents, invested_cents, source)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (account_id, date)
             DO UPDATE SET value_cents = excluded.value_cents,
                           source = excluded.source,
                           invested_cents = CASE WHEN ?6 THEN excluded.invested_cents
                                                 ELSE valuations.invested_cents END",
            params![account_id, date.to_string(), value_cents, invested.flatten(), source, replace_invested],
        )?;
        self.conn
            .query_row(
                &format!("{VALUATION_SELECT} WHERE account_id = ?1 AND date = ?2"),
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
            &format!("{VALUATION_SELECT} WHERE account_id = ?1 ORDER BY date DESC"),
        )?;
        let rows = stmt.query_map([account_id], valuation_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ---------------------------------------------------------- connexions

    pub fn list_links(&self) -> Result<Vec<Link>> {
        let mut stmt = self.conn.prepare(&format!("{LINK_SELECT} ORDER BY id"))?;
        let rows = stmt.query_map([], link_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_link(&self, id: i64) -> Result<Link> {
        self.conn
            .query_row(&format!("{LINK_SELECT} WHERE id = ?1"), [id], link_from_row)
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn create_link(&self, provider: Provider, label: &str, config: &str) -> Result<Link> {
        self.conn.execute(
            "INSERT INTO links (provider, label, config) VALUES (?1, ?2, ?3)",
            params![provider.as_str(), label.trim(), config],
        )?;
        self.get_link(self.conn.last_insert_rowid())
    }

    /// Configuration brute (JSON, contient des secrets) d'une connexion.
    pub fn link_config(&self, id: i64) -> Result<String> {
        self.conn
            .query_row("SELECT config FROM links WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn set_link_config(&self, id: i64, config: &str, expires_at: Option<&str>) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE links SET config = ?2, expires_at = ?3, status = 'active', last_error = NULL
             WHERE id = ?1",
            params![id, config, expires_at],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Enregistre l'issue d'une synchronisation.
    pub fn record_sync(&self, id: i64, status: LinkStatus, error: Option<&str>) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE links SET status = ?2, last_error = ?3,
                 last_sync_at = CASE WHEN ?2 = 'active'
                     THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now') ELSE last_sync_at END
             WHERE id = ?1",
            params![id, status.as_str(), error],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Supprime une connexion. Les comptes liés sont conservés (et deviennent manuels).
    pub fn delete_link(&self, id: i64) -> Result<()> {
        let n = self.conn.execute("DELETE FROM links WHERE id = ?1", [id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Retrouve le compte Thunes associé à un compte distant, ou le crée.
    /// Un compte existant n'est pas renommé : l'utilisateur garde la main.
    pub fn upsert_linked_account(
        &self,
        link_id: i64,
        external_id: &str,
        new: &NewAccount,
    ) -> Result<Account> {
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM accounts WHERE link_id = ?1 AND external_id = ?2",
                params![link_id, external_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return self.get_account(id);
        }
        let account = self.create_account(new)?;
        self.conn.execute(
            "UPDATE accounts SET link_id = ?2, external_id = ?3 WHERE id = ?1",
            params![account.id, link_id, external_id],
        )?;
        self.get_account(account.id)
    }

    /// Toutes les valorisations, triées par date croissante.
    pub fn all_valuations(&self) -> Result<Vec<Valuation>> {
        let mut stmt = self.conn.prepare(
            &format!("{VALUATION_SELECT} ORDER BY date, account_id"),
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
        link_id: r.get(7)?,
    })
}

const LINK_SELECT: &str = "SELECT id, provider, label, status, last_sync_at, last_error, expires_at, created_at FROM links";

fn link_from_row(r: &Row<'_>) -> rusqlite::Result<Link> {
    let provider: String = r.get(1)?;
    let status: String = r.get(3)?;
    Ok(Link {
        id: r.get(0)?,
        provider: Provider::parse(&provider).unwrap_or(Provider::Coinbase),
        label: r.get(2)?,
        status: LinkStatus::parse(&status),
        last_sync_at: r.get(4)?,
        last_error: r.get(5)?,
        expires_at: r.get(6)?,
        created_at: r.get(7)?,
    })
}

const VALUATION_SELECT: &str =
    "SELECT id, account_id, date, value_cents, source, invested_cents FROM valuations";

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
        invested_cents: r.get(5)?,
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

        // montant versé : conservé par une synchro, remplacé par une saisie manuelle
        s.set_valuation_with_invested(a.id, d("2026-03-01"), 1_300_00, Some(1_000_00), "manual").unwrap();
        let v = s.set_valuation(a.id, d("2026-03-01"), 1_310_00, "banque").unwrap();
        assert_eq!((v.value_cents, v.invested_cents), (1_310_00, Some(1_000_00)));
        let v = s.set_valuation_with_invested(a.id, d("2026-03-01"), 1_310_00, None, "manual").unwrap();
        assert_eq!(v.invested_cents, None);

        s.delete_account(a.id).unwrap();
        assert!(s.all_valuations().unwrap().is_empty());
    }

    #[test]
    fn links_and_linked_accounts() {
        let s = Store::in_memory().unwrap();
        let link = s.create_link(Provider::Coinbase, "Coinbase", r#"{"key":"secret"}"#).unwrap();
        assert_eq!(link.status, LinkStatus::Active);
        assert!(link.last_sync_at.is_none());
        assert_eq!(s.link_config(link.id).unwrap(), r#"{"key":"secret"}"#);

        let a1 = s
            .upsert_linked_account(link.id, "wallet", &new("Coinbase", AccountKind::Crypto))
            .unwrap();
        s.update_account(a1.id, &new("Mes cryptos", AccountKind::Crypto), false).unwrap();
        let a2 = s
            .upsert_linked_account(link.id, "wallet", &new("Coinbase", AccountKind::Crypto))
            .unwrap();
        assert_eq!(a1.id, a2.id);
        assert_eq!(a2.name, "Mes cryptos", "un compte existant n'est pas renommé");
        assert_eq!(a2.link_id, Some(link.id));

        s.record_sync(link.id, LinkStatus::Active, None).unwrap();
        assert!(s.get_link(link.id).unwrap().last_sync_at.is_some());
        s.record_sync(link.id, LinkStatus::Error, Some("boom")).unwrap();
        let l = s.get_link(link.id).unwrap();
        assert_eq!(l.status, LinkStatus::Error);
        assert_eq!(l.last_error.as_deref(), Some("boom"));

        s.delete_link(link.id).unwrap();
        let a = s.get_account(a1.id).unwrap();
        assert_eq!(a.link_id, None, "le compte reste, sans lien");
    }

    #[test]
    fn upgrades_a_version_1_database() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (name, kind) VALUES ('PEA', 'pea');
             INSERT INTO valuations (account_id, date, value_cents) VALUES (1, '2026-01-01', 100);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        let v = &s.all_valuations().unwrap()[0];
        assert_eq!((v.value_cents, v.invested_cents), (100, None));
        assert_eq!(s.list_accounts().unwrap()[0].link_id, None);
        assert!(s.list_links().unwrap().is_empty());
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
