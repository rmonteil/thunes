//! Accès aux données : schéma, migrations et opérations CRUD.

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::dvf::{self, HousingType, Level, PriceStat};
use crate::error::{Error, Result};
use crate::model::{
    Account, AccountKind, Cents, Link, LinkStatus, NewAccount, Provider, Valuation,
};
use crate::realestate::{
    self, Acquisition, Anchor, Loan, MarketIndex, Property, PropertyReport, PropertyType, Usage,
};
use crate::vault::{self, VaultPaths};

mod bilan;
mod crypto;
mod custom;
mod deposits;
mod documents;
mod dossier;
mod drafts;
mod finance;
mod freelance;
mod fx;
mod history;
mod imports;
mod indicators;
mod joint;
mod life;
mod operations;
mod people;
mod projects;
mod reconcile;
mod retirement;
mod review;
mod salary;
mod securities;
mod standing;
pub use crypto::{CryptoSave, PlatformInfo};
pub use documents::{
    DOCUMENT_MAX_BYTES, DocKind, DocumentEdit, DocumentInfo, NewDocument, mime_for, safe_file_name,
};
pub use drafts::{DRAFT_MAX_BYTES, Draft, PendingWork};
pub use freelance::{InvoiceQueueAdd, QueuedInvoice};
pub use imports::{ImportCommit, ImportRecord, ImportSummary, MisreadImport, ValuationToWrite};
pub use operations::{BankOp, BankOpsResult, MATCH_DAYS, NativeAmount, OperationRow};
pub use reconcile::ReconcileInput;
pub use retirement::PersonRetirement;
pub use salary::{AutoSaved, QueueAdd, QueuedPayslip};
pub use securities::SecSave;
pub use standing::{StandingOverview, StandingRow};

/// Migrations appliquées dans l'ordre ; l'index + 1 est stocké dans `user_version`.
const MIGRATIONS: &[&str] = &[
    r#"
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
"#,
    r#"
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
"#,
    r#"
    -- Cumul des versements à la date de la valorisation (facultatif) :
    -- permet de calculer la plus-value latente (valeur - versé).
    ALTER TABLE valuations ADD COLUMN invested_cents INTEGER;
"#,
    r#"
    -- Immobilier : fiche des biens et prix du marché (DVF) agrégés.
    CREATE TABLE properties (
        account_id            INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        property_type         TEXT    NOT NULL,
        usage                 TEXT    NOT NULL,
        address               TEXT    NOT NULL DEFAULT '',
        commune_code          TEXT    NOT NULL DEFAULT '',
        commune_name          TEXT    NOT NULL DEFAULT '',
        surface_m2            REAL,
        purchase_date         TEXT    NOT NULL,
        purchase_price_cents  INTEGER NOT NULL,
        notary_fees_cents     INTEGER NOT NULL DEFAULT 0,
        agency_fees_cents     INTEGER NOT NULL DEFAULT 0,
        works_cents           INTEGER NOT NULL DEFAULT 0,
        share_pct             REAL    NOT NULL DEFAULT 100,
        loan_amount_cents     INTEGER,
        loan_rate_pct         REAL,
        loan_months           INTEGER,
        loan_start_date       TEXT
    );
    CREATE TABLE market_prices (
        level        TEXT    NOT NULL,
        code         TEXT    NOT NULL,
        name         TEXT    NOT NULL,
        housing      TEXT    NOT NULL,
        year         INTEGER NOT NULL,
        sales        INTEGER NOT NULL,
        median_m2    REAL    NOT NULL,
        q1_m2        REAL    NOT NULL,
        q3_m2        REAL    NOT NULL,
        departement  TEXT    NOT NULL,
        PRIMARY KEY (level, code, housing, year)
    );
    CREATE INDEX market_prices_by_dep ON market_prices(departement);
    CREATE TABLE market_imports (
        departement  TEXT PRIMARY KEY,
        years        TEXT NOT NULL,
        imported_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
"#,
    r#"
    -- Réglages et scénarios de projection (JSON), partagé avec le chantier projections.
    CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#,
    r#"
    -- Import vérifié de relevés : fichiers importés et opérations qu'ils contenaient.
    CREATE TABLE import_files (
        id            INTEGER PRIMARY KEY,
        account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        file_name     TEXT    NOT NULL,
        file_hash     TEXT    NOT NULL,
        format        TEXT    NOT NULL,
        account_hint  TEXT,
        period_start  TEXT,
        period_end    TEXT,
        operations    INTEGER NOT NULL DEFAULT 0,
        valuations    INTEGER NOT NULL DEFAULT 0,
        imported_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE INDEX import_files_by_hash ON import_files(file_hash);
    CREATE TABLE operations (
        id           INTEGER PRIMARY KEY,
        account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        import_id    INTEGER REFERENCES import_files(id) ON DELETE CASCADE,
        date         TEXT    NOT NULL,
        label        TEXT    NOT NULL DEFAULT '',
        amount_cents INTEGER NOT NULL,
        fingerprint  TEXT    NOT NULL,
        UNIQUE (account_id, fingerprint)
    );
    CREATE INDEX operations_by_account_date ON operations(account_id, date);
    -- Valorisation écrite par un import (pour pouvoir l'annuler).
    ALTER TABLE valuations ADD COLUMN import_id INTEGER REFERENCES import_files(id) ON DELETE SET NULL;
"#,
    r#"
    -- 7 : personnes et titulaires (comptes joints, comptes des enfants…)
    CREATE TABLE persons (
        id           INTEGER PRIMARY KEY,
        name         TEXT    NOT NULL,
        relation     TEXT    NOT NULL DEFAULT 'autre',
        birth_date   TEXT,
        color        TEXT,
        in_household INTEGER NOT NULL DEFAULT 1,
        archived     INTEGER NOT NULL DEFAULT 0,
        sort_order   INTEGER NOT NULL DEFAULT 0,
        created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    INSERT INTO persons (id, name, relation) VALUES (1, 'Moi', 'moi');
    CREATE TABLE account_owners (
        account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        person_id  INTEGER NOT NULL REFERENCES persons(id) ON DELETE CASCADE,
        share_bp   INTEGER NOT NULL CHECK (share_bp > 0 AND share_bp <= 10000),
        -- pleine_propriete | usufruit | nue_propriete
        right      TEXT    NOT NULL DEFAULT 'pleine_propriete',
        PRIMARY KEY (account_id, person_id, right)
    );
    CREATE INDEX account_owners_by_person ON account_owners(person_id);
    -- donations (donation-partage, dons manuels…) pour suivre les abattements
    CREATE TABLE donations (
        id                INTEGER PRIMARY KEY,
        date              TEXT    NOT NULL,
        donor_id          INTEGER NOT NULL REFERENCES persons(id),
        donee_id          INTEGER NOT NULL REFERENCES persons(id),
        kind              TEXT    NOT NULL,
        kinship           TEXT    NOT NULL,
        value_cents       INTEGER NOT NULL,
        right             TEXT    NOT NULL DEFAULT 'pleine_propriete',
        account_id        INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
        duties_paid_cents INTEGER,
        note              TEXT    NOT NULL DEFAULT ''
    );
    -- tout l'existant revient à « Moi » ; un bien garde sa quote-part
    INSERT INTO account_owners (account_id, person_id, share_bp)
        SELECT a.id, 1, COALESCE(MAX(1, MIN(10000, CAST(ROUND(p.share_pct * 100) AS INTEGER))), 10000)
        FROM accounts a LEFT JOIN properties p ON p.account_id = a.id;
"#,
    r#"
    -- compte commun : un plan par mois, un virement par personne
    CREATE TABLE joint_months (
        month              TEXT    PRIMARY KEY,
        account_id         INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
        budget_cents       INTEGER NOT NULL,
        mode               TEXT    NOT NULL,
        deduct_balance     INTEGER NOT NULL DEFAULT 0,
        cushion_cents      INTEGER NOT NULL DEFAULT 0,
        rounding_cents     INTEGER NOT NULL DEFAULT 100,
        balance_cents      INTEGER,
        balance_used_cents INTEGER NOT NULL DEFAULT 0,
        to_transfer_cents  INTEGER NOT NULL,
        recommended_cents  INTEGER,
        note               TEXT    NOT NULL DEFAULT '',
        updated_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    CREATE TABLE joint_contributions (
        month         TEXT    NOT NULL REFERENCES joint_months(month) ON DELETE CASCADE,
        person_id     INTEGER NOT NULL REFERENCES persons(id) ON DELETE CASCADE,
        income_cents  INTEGER NOT NULL,
        share_bp      INTEGER,
        amount_cents  INTEGER NOT NULL,
        paid          INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (month, person_id)
    );
"#,
    r#"
    -- 9 : opérations synchronisées avec la banque, catégories et notes retouchées à la main.
    -- source : import (fichier) | banque (synchro DSP2)
    ALTER TABLE operations ADD COLUMN source TEXT NOT NULL DEFAULT 'import';
    -- identifiant fourni par la banque (ou calculé), pour ne jamais compter deux fois
    ALTER TABLE operations ADD COLUMN external_id TEXT;
    ALTER TABLE operations ADD COLUMN value_date TEXT;
    ALTER TABLE operations ADD COLUMN counterparty TEXT;
    -- catégorie choisie à la main (JSON), prioritaire sur les règles
    ALTER TABLE operations ADD COLUMN category TEXT;
    ALTER TABLE operations ADD COLUMN note TEXT NOT NULL DEFAULT '';
    CREATE UNIQUE INDEX operations_by_external ON operations(account_id, external_id) WHERE external_id IS NOT NULL;
    CREATE INDEX operations_by_date ON operations(date);
"#,
    r#"
    -- 10 : assurance vie et PER, clause bénéficiaire
    CREATE TABLE life_contracts (
        account_id               INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        insured_id               INTEGER NOT NULL REFERENCES persons(id),
        clause_text              TEXT    NOT NULL DEFAULT '',
        premiums_before_70_cents INTEGER,
        premiums_after_70_cents  INTEGER,
        reviewed_on              TEXT
    );
    CREATE TABLE life_beneficiaries (
        id          INTEGER PRIMARY KEY,
        account_id  INTEGER NOT NULL REFERENCES life_contracts(account_id) ON DELETE CASCADE,
        rank        INTEGER NOT NULL,
        person_id   INTEGER REFERENCES persons(id),
        label       TEXT    NOT NULL DEFAULT '',
        kinship     TEXT    NOT NULL,
        share_bp    INTEGER NOT NULL,
        right       TEXT    NOT NULL DEFAULT 'pleine_propriete',
        birth_date  TEXT,
        accepted    INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX life_beneficiaries_by_account ON life_beneficiaries(account_id);
"#,
    r#"
    -- 11 : date de décès (extinction de l'usufruit) et mode d'acquisition d'un bien.
    ALTER TABLE persons ADD COLUMN death_date TEXT;
    -- achat | donation | succession
    ALTER TABLE properties ADD COLUMN acquisition TEXT NOT NULL DEFAULT 'achat';
"#,
    r#"
    -- 12 : exonérations et handicap des bénéficiaires, co-souscription, part en unités de compte.
    ALTER TABLE life_beneficiaries ADD COLUMN exemption TEXT NOT NULL DEFAULT 'aucune';
    ALTER TABLE life_beneficiaries ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE life_contracts ADD COLUMN co_insured_id INTEGER REFERENCES persons(id);
    ALTER TABLE life_contracts ADD COLUMN unwind TEXT NOT NULL DEFAULT 'premier_deces';
    ALTER TABLE life_contracts ADD COLUMN uc_share_bp INTEGER;
"#,
    r#"
    -- 13 : prêts complets d'un bien (JSON : assurance, différé, paliers, PTZ,
    -- remboursements anticipés, tableau de la banque). Les anciennes colonnes
    -- loan_* restent lues tant que `loans` est vide.
    ALTER TABLE properties ADD COLUMN loans TEXT;
"#,
    r#"
    -- 14 : cryptos, historique des opérations de toutes les plateformes et cours en euros.
    CREATE TABLE crypto_txs (
        id              INTEGER PRIMARY KEY,
        platform        TEXT    NOT NULL,
        -- api | csv
        source          TEXT    NOT NULL,
        external_id     TEXT    NOT NULL,
        -- empreinte (plateforme, seconde, quantités) pour reconnaître un doublon
        fp              TEXT    NOT NULL,
        ts              TEXT    NOT NULL,
        kind            TEXT    NOT NULL,
        legs            TEXT    NOT NULL,
        eur_cents       INTEGER,
        label           TEXT    NOT NULL DEFAULT '',
        -- choix de l'utilisateur pour un envoi ou une réception non reliés
        class           TEXT    NOT NULL DEFAULT 'auto',
        acq_cents       INTEGER,
        portfolio_cents INTEGER,
        note            TEXT    NOT NULL DEFAULT '',
        UNIQUE (platform, external_id)
    );
    CREATE INDEX crypto_txs_by_fp ON crypto_txs(fp);
    CREATE INDEX crypto_txs_by_ts ON crypto_txs(ts);
    -- source : marche | operation | manuel
    CREATE TABLE crypto_prices (
        asset  TEXT NOT NULL,
        date   TEXT NOT NULL,
        eur    REAL NOT NULL,
        source TEXT NOT NULL,
        PRIMARY KEY (asset, date)
    );
"#,
    r#"
    -- 15 : bulletins de paie et épargne salariale (suivi du salaire)
    CREATE TABLE payslips (
        id                    INTEGER PRIMARY KEY,
        person_id             INTEGER NOT NULL REFERENCES persons(id) ON DELETE CASCADE,
        month                 TEXT    NOT NULL,
        employer              TEXT    NOT NULL DEFAULT '',
        gross_cents           INTEGER,
        net_before_tax_cents  INTEGER,
        net_taxable_cents     INTEGER,
        tax_cents             INTEGER,
        tax_rate              REAL,
        net_paid_cents        INTEGER NOT NULL,
        bonus_cents           INTEGER,
        health_cents          INTEGER,
        provident_cents       INTEGER,
        meal_employee_cents   INTEGER,
        meal_employer_cents   INTEGER,
        employer_cost_cents   INTEGER,
        note                  TEXT    NOT NULL DEFAULT '',
        source                TEXT    NOT NULL DEFAULT 'saisie'
    );
    CREATE UNIQUE INDEX payslips_by_month ON payslips(person_id, month, employer);
    CREATE TABLE pay_extras (
        id           INTEGER PRIMARY KEY,
        person_id    INTEGER NOT NULL REFERENCES persons(id) ON DELETE CASCADE,
        date         TEXT    NOT NULL,
        kind         TEXT    NOT NULL,
        amount_cents INTEGER NOT NULL,
        placed       INTEGER NOT NULL DEFAULT 0,
        label        TEXT    NOT NULL DEFAULT ''
    );
"#,
    r#"
    -- Lignes de bourse (PEA, PEA-PME, CTO) : titres, lignes, opérations et cours.
    CREATE TABLE securities (
        isin        TEXT PRIMARY KEY,
        name        TEXT NOT NULL,
        symbol      TEXT,
        currency    TEXT NOT NULL DEFAULT 'EUR',
        -- etf | action | fonds | obligation | autre
        kind        TEXT NOT NULL DEFAULT 'autre',
        index_code  TEXT,
        country     TEXT,
        sector      TEXT,
        ter         REAL,
        pea         INTEGER,
        -- l'utilisateur a corrigé la fiche : la recherche de cours ne la remplace plus
        edited      INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE positions (
        id          INTEGER PRIMARY KEY,
        account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        isin        TEXT    NOT NULL,
        quantity    REAL    NOT NULL,
        -- prix de revient unitaire en euros, frais compris
        pru         REAL,
        -- saisie | operations | import
        source      TEXT    NOT NULL DEFAULT 'saisie',
        UNIQUE (account_id, isin)
    );
    -- Achats, ventes et dividendes (revenus passifs).
    CREATE TABLE security_txs (
        id           INTEGER PRIMARY KEY,
        account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        isin         TEXT    NOT NULL,
        name         TEXT    NOT NULL DEFAULT '',
        date         TEXT    NOT NULL,
        -- achat | vente | dividende
        kind         TEXT    NOT NULL,
        quantity     REAL    NOT NULL DEFAULT 0,
        unit_price   REAL,
        gross_cents  INTEGER,
        fees_cents   INTEGER NOT NULL DEFAULT 0,
        tax_cents    INTEGER NOT NULL DEFAULT 0,
        net_cents    INTEGER NOT NULL,
        reference    TEXT    NOT NULL,
        source       TEXT    NOT NULL,
        UNIQUE (account_id, reference)
    );
    CREATE INDEX security_txs_by_date ON security_txs(date);
    -- Cours en euros. source : marche | operation | releve | manuel
    CREATE TABLE security_prices (
        isin    TEXT NOT NULL,
        date    TEXT NOT NULL,
        price   REAL NOT NULL,
        source  TEXT NOT NULL,
        PRIMARY KEY (isin, date)
    );
"#,
    r#"
    -- 17 : revenus d'indépendant (activités et factures émises)
    CREATE TABLE freelance_activities (
        id            INTEGER PRIMARY KEY,
        person_id     INTEGER NOT NULL REFERENCES persons(id) ON DELETE CASCADE,
        name          TEXT    NOT NULL,
        regime        TEXT    NOT NULL,
        artisan       INTEGER NOT NULL DEFAULT 0,
        liberatoire   INTEGER NOT NULL DEFAULT 0,
        vat_liable    INTEGER NOT NULL DEFAULT 0,
        quarterly     INTEGER NOT NULL DEFAULT 0,
        started_on    TEXT,
        rate_override REAL,
        expense_rate  REAL,
        archived      INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE invoices (
        id              INTEGER PRIMARY KEY,
        activity_id     INTEGER NOT NULL REFERENCES freelance_activities(id) ON DELETE CASCADE,
        number          TEXT    NOT NULL DEFAULT '',
        client          TEXT    NOT NULL DEFAULT '',
        issued_on       TEXT    NOT NULL,
        due_on          TEXT,
        amount_ht_cents INTEGER NOT NULL,
        vat_cents       INTEGER NOT NULL DEFAULT 0,
        paid_on         TEXT,
        note            TEXT    NOT NULL DEFAULT '',
        source          TEXT    NOT NULL DEFAULT 'saisie'
    );
    CREATE INDEX invoices_by_activity ON invoices(activity_id, issued_on);
"#,
    r#"
    -- 18 : opérations ventilées sur plusieurs catégories et étiquettes libres
    -- splits : JSON [{amount_cents, category, note}] ; tags : JSON ["Vacances 2026", …]
    ALTER TABLE operations ADD COLUMN splits TEXT;
    ALTER TABLE operations ADD COLUMN tags TEXT;
"#,
    r#"
    -- 19 : taux de change de référence de la BCE, en unités de devise pour 1 €.
    -- Un compte en devise (accounts.currency) garde ses montants dans sa devise.
    -- source : bce | manuel
    CREATE TABLE fx_rates (
        currency TEXT NOT NULL,
        date     TEXT NOT NULL,
        rate     REAL NOT NULL,
        source   TEXT NOT NULL DEFAULT 'bce',
        PRIMARY KEY (currency, date)
    );
"#,
];

pub struct Store {
    conn: Connection,
    /// Clé du coffre, pour ouvrir des lecteurs (`reader`) ; `None` en mémoire.
    key: Option<vault::Key>,
    /// Lectures complètes gardées tant que la base n'a pas changé (voir `cached`).
    cache: std::cell::RefCell<ReadCache>,
}

/// Historique complet (valeurs, opérations) lu une fois et resservi tant que rien
/// n'a été écrit : un écran en demandait la lecture jusqu'à 6 fois (indicateurs,
/// projets, plafonds…), soit près de la moitié de son temps de calcul (voir
/// l'audit de performances). Vidé dès que la base change, par cette connexion
/// (`total_changes`) ou par une autre (`data_version`).
#[derive(Default)]
struct ReadCache {
    stamp: (i64, u64),
    valuations: Option<std::sync::Arc<Vec<Valuation>>>,
    operations: Option<std::sync::Arc<Vec<OperationRow>>>,
}

impl Store {
    /// Crée un nouveau coffre chiffré.
    pub fn create(paths: &VaultPaths, password: &str) -> Result<Self> {
        let (conn, key) = vault::create_keyed(paths, password)?;
        let mut store = Self::init(conn)?;
        store.key = Some(key);
        Ok(store)
    }

    /// Ouvre un coffre chiffré existant.
    pub fn open(paths: &VaultPaths, password: &str) -> Result<Self> {
        let (conn, key) = vault::open_keyed(paths, password)?;
        let mut store = Self::init(conn)?;
        store.key = Some(key);
        Ok(store)
    }

    /// Sauvegarde chiffrée du coffre (voir `vault::backup_bytes`).
    pub fn backup_bytes(&self, paths: &VaultPaths) -> Result<Vec<u8>> {
        vault::backup_bytes(&self.conn, paths)
    }

    /// Prépare le changement de mot de passe ; à terminer par `vault::finish_rekey`
    /// une fois ce `Store` fermé.
    pub fn prepare_rekey(&self, paths: &VaultPaths, old: &str, new: &str) -> Result<()> {
        vault::prepare_rekey(&self.conn, paths, old, new)
    }

    /// Connexion brute, pour les bancs de mesure (comptages, plans de requêtes).
    #[doc(hidden)]
    pub fn conn_for_bench(&self) -> &Connection {
        &self.conn
    }

    /// Base non chiffrée en mémoire, pour les tests.
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        Self::tune(&conn)?;
        let mut store = Self {
            conn,
            key: None,
            cache: Default::default(),
        };
        store.migrate()?;
        store.ensure_documents()?;
        store.refresh_all_deposit_estimates()?;
        Ok(store)
    }

    /// Réglages SQLite communs à toutes les connexions (voir l'audit de performances) :
    /// attente plutôt qu'erreur si une autre connexion écrit, tables temporaires
    /// en mémoire, cache de pages de 16 Mio (pages déchiffrées gardées en mémoire).
    fn tune(conn: &Connection) -> Result<()> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch("PRAGMA temp_store = MEMORY; PRAGMA cache_size = -16384;")?;
        Ok(())
    }

    /// Connexion de lecture seule en plus sur le même coffre, pour lire en
    /// parallèle (voir `vault::open_reader`). `None` pour un coffre en mémoire.
    pub fn reader(&self) -> Result<Option<Store>> {
        let (Some(key), Some(path)) = (&self.key, self.conn.path()) else {
            return Ok(None);
        };
        if path.is_empty() {
            return Ok(None);
        }
        let conn = vault::open_reader(std::path::Path::new(path), key)?;
        Self::tune(&conn)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Some(Self {
            conn,
            key: None,
            cache: Default::default(),
        }))
    }

    /// Empreinte de l'état de la base : change à chaque écriture, d'où qu'elle vienne.
    fn stamp(&self) -> Result<(i64, u64)> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?;
        Ok((version, self.conn.total_changes()))
    }

    /// Cache de lecture valable pour l'état actuel de la base (vidé sinon).
    fn fresh_cache(&self) -> Result<std::cell::RefMut<'_, ReadCache>> {
        let stamp = self.stamp()?;
        let mut cache = self.cache.borrow_mut();
        if cache.stamp != stamp {
            *cache = ReadCache {
                stamp,
                ..Default::default()
            };
        }
        Ok(cache)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: usize =
            self.conn
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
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
        let n = self
            .conn
            .execute("DELETE FROM accounts WHERE id = ?1", [id])?;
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
                           import_id = NULL,
                           invested_cents = CASE WHEN ?6 THEN excluded.invested_cents
                                                 ELSE valuations.invested_cents END",
            params![
                account_id,
                date.to_string(),
                value_cents,
                invested.flatten(),
                source,
                replace_invested
            ],
        )?;
        // Bien immobilier : une valeur saisie sert de nouveau point de départ aux estimations.
        self.refresh_estimates(account_id)?;
        self.refresh_deposit_estimates(account_id)?;
        self.conn
            .query_row(
                &format!("{VALUATION_SELECT} WHERE account_id = ?1 AND date = ?2"),
                params![account_id, date.to_string()],
                valuation_from_row,
            )
            .map_err(Into::into)
    }

    pub fn delete_valuation(&self, id: i64) -> Result<()> {
        let account_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT account_id FROM valuations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(account_id) = account_id else {
            return Err(Error::NotFound);
        };
        // Un versement retiré de l'historique sort aussi des cumuls suivants.
        let deposit = self.deposit_amount(account_id, id)?;
        let tx = self.conn.unchecked_transaction()?;
        if let Some((date, amount)) = deposit {
            tx.execute(
                "UPDATE valuations SET invested_cents = MAX(0, invested_cents - ?1)
                 WHERE account_id = ?2 AND date > ?3 AND invested_cents IS NOT NULL",
                params![amount, account_id, date.to_string()],
            )?;
        }
        tx.execute("DELETE FROM valuations WHERE id = ?1", [id])?;
        tx.commit()?;
        self.refresh_estimates(account_id)?;
        self.refresh_deposit_estimates(account_id)?;
        Ok(())
    }

    /// Valorisations d'un compte, de la plus récente à la plus ancienne.
    pub fn list_valuations(&self, account_id: i64) -> Result<Vec<Valuation>> {
        let mut stmt = self.conn.prepare(&format!(
            "{VALUATION_SELECT} WHERE account_id = ?1 ORDER BY date DESC"
        ))?;
        let rows = stmt.query_map([account_id], valuation_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ---------------------------------------------------------- connexions

    // ------------------------------------------------------------- réglages

    /// Valeur d'un réglage (JSON libre), si présent.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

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

    /// Compte Thunes déjà associé à un compte distant, s'il existe.
    pub fn find_linked_account(&self, link_id: i64, external_id: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM accounts WHERE link_id = ?1 AND external_id = ?2",
                params![link_id, external_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Connexion et identifiant distant d'un compte synchronisé.
    pub fn account_remote(&self, id: i64) -> Result<Option<(i64, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT link_id, external_id FROM accounts
                 WHERE id = ?1 AND link_id IS NOT NULL AND external_id IS NOT NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Retrouve le compte Thunes associé à un compte distant, ou le crée.
    /// Un compte existant n'est pas renommé : l'utilisateur garde la main.
    pub fn upsert_linked_account(
        &self,
        link_id: i64,
        external_id: &str,
        new: &NewAccount,
    ) -> Result<Account> {
        if let Some(id) = self.find_linked_account(link_id, external_id)? {
            return self.get_account(id);
        }
        let account = self.create_account(new)?;
        self.conn.execute(
            "UPDATE accounts SET link_id = ?2, external_id = ?3 WHERE id = ?1",
            params![account.id, link_id, external_id],
        )?;
        self.get_account(account.id)
    }

    /// Toutes les valorisations, triées par date croissante, en euros : celles
    /// des comptes en devise sont converties (voir `fx::valuations_in_eur`).
    pub fn all_valuations(&self) -> Result<Vec<Valuation>> {
        Ok(self.all_valuations_shared()?.as_ref().clone())
    }

    /// Comme `all_valuations`, sans copie (lecture gardée tant que rien ne change).
    pub fn all_valuations_shared(&self) -> Result<std::sync::Arc<Vec<Valuation>>> {
        if let Some(v) = &self.fresh_cache()?.valuations {
            return Ok(v.clone());
        }
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{VALUATION_SELECT} ORDER BY date, account_id"))?;
        let rows = stmt.query_map([], valuation_from_row)?;
        let rows: Vec<Valuation> = rows.collect::<std::result::Result<_, _>>()?;
        let rows = std::sync::Arc::new(self.valuations_in_eur(rows)?);
        self.fresh_cache()?.valuations = Some(rows.clone());
        Ok(rows)
    }

    // ------------------------------------------------------------- immobilier

    /// Crée un bien : un compte « Immobilier » et sa fiche, puis calcule les estimations.
    pub fn create_property(&self, name: &str, institution: &str, p: &Property) -> Result<Property> {
        p.validate()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("le nom du bien est obligatoire".into()));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO accounts (name, institution, kind) VALUES (?1, ?2, ?3)",
            params![name, institution.trim(), AccountKind::Immobilier.as_str()],
        )?;
        let id = tx.last_insert_rowid();
        upsert_property(&tx, id, p)?;
        // titulaire par défaut : « Moi », à la quote-part de la fiche
        tx.execute(
            "INSERT INTO account_owners (account_id, person_id, share_bp) VALUES (?1, ?2, ?3)",
            params![
                id,
                self.me()?,
                ((p.share_pct * 100.0).round() as i64).clamp(1, 10_000)
            ],
        )?;
        tx.commit()?;
        self.refresh_estimates(id)?;
        self.get_property(id)?.ok_or(Error::NotFound)
    }

    /// Met à jour le nom et la fiche d'un bien (ou transforme un compte Immobilier existant en bien).
    pub fn update_property(
        &self,
        account_id: i64,
        name: &str,
        institution: &str,
        archived: bool,
        p: &Property,
    ) -> Result<Property> {
        p.validate()?;
        self.update_account(
            account_id,
            &NewAccount {
                name: name.into(),
                institution: institution.into(),
                kind: AccountKind::Immobilier,
            },
            archived,
        )?;
        upsert_property(&self.conn, account_id, p)?;
        self.refresh_estimates(account_id)?;
        self.get_property(account_id)?.ok_or(Error::NotFound)
    }

    pub fn get_property(&self, account_id: i64) -> Result<Option<Property>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {PROPERTY_COLUMNS} FROM properties WHERE account_id = ?1"),
                [account_id],
                property_from_row,
            )
            .optional()?)
    }

    pub fn list_properties(&self) -> Result<Vec<Property>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {PROPERTY_COLUMNS} FROM properties"))?;
        let rows = stmt.query_map([], property_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Remplace les prix du marché d'un département par de nouvelles statistiques.
    pub fn replace_market_prices(
        &self,
        departement: &str,
        years: &[i32],
        stats: &[PriceStat],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM market_prices WHERE departement = ?1",
            [departement],
        )?;
        {
            let mut ins = tx.prepare(
                "INSERT OR REPLACE INTO market_prices
                 (level, code, name, housing, year, sales, median_m2, q1_m2, q3_m2, departement)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for s in stats {
                ins.execute(params![
                    s.level.as_str(),
                    s.code,
                    s.name,
                    s.housing.as_str(),
                    s.year,
                    s.sales,
                    s.median_m2,
                    s.q1_m2,
                    s.q3_m2,
                    departement
                ])?;
            }
        }
        let years = years
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        tx.execute(
            "INSERT INTO market_imports (departement, years) VALUES (?1, ?2)
             ON CONFLICT (departement) DO UPDATE SET years = excluded.years,
             imported_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
            params![departement, years],
        )?;
        tx.commit()?;
        for p in self.list_properties()? {
            self.refresh_estimates(p.account_id)?;
        }
        Ok(())
    }

    /// Départements déjà téléchargés : (code, années, date d'import).
    pub fn market_imports(&self) -> Result<Vec<MarketImport>> {
        let mut stmt = self.conn.prepare(
            "SELECT departement, years, imported_at FROM market_imports ORDER BY departement",
        )?;
        let rows = stmt.query_map([], |r| {
            let years: String = r.get(1)?;
            Ok(MarketImport {
                departement: r.get(0)?,
                years: years.split(',').filter_map(|y| y.parse().ok()).collect(),
                imported_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Communes connues d'un département (celles où il y a eu des ventes).
    pub fn market_communes(&self, departement: &str) -> Result<Vec<Commune>> {
        let mut stmt = self.conn.prepare(
            "SELECT code, name, SUM(sales) FROM market_prices
             WHERE level = 'commune' AND departement = ?1
             GROUP BY code ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([departement], |r| {
            Ok(Commune {
                code: r.get(0)?,
                name: r.get(1)?,
                sales: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Statistiques utiles pour une commune : la sienne et celles de son département.
    pub fn market_prices_for(
        &self,
        commune_code: &str,
        housing: HousingType,
    ) -> Result<Vec<PriceStat>> {
        let Some(dep) = dvf::departement_of(commune_code) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT level, code, name, housing, year, sales, median_m2, q1_m2, q3_m2 FROM market_prices
             WHERE housing = ?1 AND ((level = 'commune' AND code = ?2) OR (level = 'departement' AND code = ?3))
             ORDER BY year",
        )?;
        let rows = stmt.query_map(params![housing.as_str(), commune_code, dep], |r| {
            let level: String = r.get(0)?;
            let housing: String = r.get(3)?;
            Ok(PriceStat {
                level: Level::parse(&level).unwrap_or(Level::Departement),
                code: r.get(1)?,
                name: r.get(2)?,
                housing: HousingType::parse(&housing).unwrap_or(HousingType::Appartement),
                year: r.get(4)?,
                sales: r.get(5)?,
                median_m2: r.get(6)?,
                q1_m2: r.get(7)?,
                q3_m2: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn market_index(&self, p: &Property) -> Result<Option<MarketIndex>> {
        let Some(housing) = p.property_type.housing() else {
            return Ok(None);
        };
        if p.commune_code.is_empty() {
            return Ok(None);
        }
        let stats = self.market_prices_for(&p.commune_code, housing)?;
        Ok(MarketIndex::select(&stats, &p.commune_code, housing))
    }

    /// Recalcule les valeurs automatiques d'un bien : le point « achat » et les
    /// estimations de marché. Les valeurs saisies à la main ne sont jamais touchées.
    pub fn refresh_estimates(&self, account_id: i64) -> Result<()> {
        let Some(p) = self.get_property(account_id)? else {
            return Ok(());
        };
        let today = chrono::Local::now().date_naive();
        let index = self.market_index(&p)?;

        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM valuations WHERE account_id = ?1 AND source IN ('achat', 'estimation')",
            [account_id],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO valuations (account_id, date, value_cents, source) VALUES (?1, ?2, ?3, 'achat')",
            params![account_id, p.purchase_date.to_string(), p.purchase_price_cents],
        )?;
        if let Some(index) = index {
            let mut anchors: Vec<Anchor> = {
                let mut stmt = tx.prepare(
                    "SELECT date, value_cents FROM valuations WHERE account_id = ?1 AND date >= ?2 ORDER BY date",
                )?;
                let rows =
                    stmt.query_map(params![account_id, p.purchase_date.to_string()], |r| {
                        let date: String = r.get(0)?;
                        Ok((date, r.get::<_, Cents>(1)?))
                    })?;
                rows.filter_map(|r| r.ok())
                    .filter_map(|(d, v)| {
                        NaiveDate::parse_from_str(&d, "%Y-%m-%d")
                            .ok()
                            .map(|date| Anchor {
                                date,
                                value_cents: v,
                            })
                    })
                    .collect()
            };
            anchors.sort_by_key(|a| a.date);
            for (date, value) in realestate::estimate_points(&anchors, &index, today) {
                tx.execute(
                    "INSERT OR IGNORE INTO valuations (account_id, date, value_cents, source)
                     VALUES (?1, ?2, ?3, 'estimation')",
                    params![account_id, date.to_string(), value],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Tout ce qu'il faut pour l'écran d'un bien.
    pub fn property_report(&self, account_id: i64, today: NaiveDate) -> Result<PropertyReport> {
        let p = self.get_property(account_id)?.ok_or(Error::NotFound)?;
        let index = self.market_index(&p)?;
        let mut history: Vec<_> = self
            .list_valuations(account_id)?
            .into_iter()
            .map(|v| (v.date, v.value_cents, v.source))
            .collect();
        history.reverse();
        let mut report = realestate::report(&p, history, index, today);
        report.owner_gains = self.dismembered_gains(&p, report.market_value_cents, today)?;
        Ok(report)
    }

    /// Vente d'un bien dont l'usufruit court encore : chaque nu-propriétaire
    /// (et plein propriétaire) suivi a sa propre plus-value, prix de vente et
    /// prix d'acquisition étant ventilés selon le barème de l'art. 669.
    fn dismembered_gains(
        &self,
        p: &Property,
        market_value_cents: crate::model::Cents,
        today: NaiveDate,
    ) -> Result<Vec<realestate::OwnerGain>> {
        use crate::people::{FULL_SHARE, Right};
        let ownership = self.ownership()?;
        let persons = self.list_persons()?;
        let owners = ownership.owners_of(p.account_id);
        if owners.iter().all(|o| o.right == Right::PleinePropriete) {
            return Ok(vec![]);
        }
        let us_now = ownership.usufruct_at(p.account_id, &persons, today);
        if us_now.alive_fraction == 0.0 {
            return Ok(vec![]); // usufruit éteint : pleine propriété, calcul ordinaire
        }
        let us_then = ownership.usufruct_at(p.account_id, &persons, p.purchase_date);
        let bare = |st: crate::people::UsufructState| 1.0 - st.rate * st.alive_fraction;
        Ok(owners
            .iter()
            .filter(|o| o.right != Right::Usufruit)
            .map(|o| {
                let share = f64::from(o.share_bp) / f64::from(FULL_SHARE);
                let (sale, price) = match o.right {
                    Right::NuePropriete => (share * bare(us_now), share * bare(us_then)),
                    _ => (share, share),
                };
                let gain =
                    realestate::capital_gain_part(p, market_value_cents, today, sale, price, share);
                realestate::OwnerGain {
                    person_id: o.person_id,
                    right: o.right,
                    sale_fraction: sale,
                    gain,
                }
            })
            .collect())
    }
}

/// Un département dont les prix du marché sont dans le coffre.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MarketImport {
    pub departement: String,
    pub years: Vec<i32>,
    pub imported_at: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Commune {
    pub code: String,
    pub name: String,
    pub sales: i64,
}

const PROPERTY_COLUMNS: &str = "account_id, property_type, usage, address, commune_code, commune_name, \
    surface_m2, purchase_date, purchase_price_cents, notary_fees_cents, agency_fees_cents, works_cents, \
    share_pct, loan_amount_cents, loan_rate_pct, loan_months, loan_start_date, acquisition, loans";

fn upsert_property(conn: &Connection, account_id: i64, p: &Property) -> Result<()> {
    // Anciennes colonnes : le premier prêt, pour une lecture par une version antérieure.
    let loan = p.loans.first();
    let loans = serde_json::to_string(&p.loans).map_err(|e| Error::Invalid(e.to_string()))?;
    conn.execute(
        "INSERT INTO properties (account_id, property_type, usage, address, commune_code, commune_name,
            surface_m2, purchase_date, purchase_price_cents, notary_fees_cents, agency_fees_cents, works_cents,
            share_pct, loan_amount_cents, loan_rate_pct, loan_months, loan_start_date, acquisition, loans)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
         ON CONFLICT (account_id) DO UPDATE SET
            property_type = excluded.property_type, usage = excluded.usage, address = excluded.address,
            commune_code = excluded.commune_code, commune_name = excluded.commune_name,
            surface_m2 = excluded.surface_m2, purchase_date = excluded.purchase_date,
            purchase_price_cents = excluded.purchase_price_cents, notary_fees_cents = excluded.notary_fees_cents,
            agency_fees_cents = excluded.agency_fees_cents, works_cents = excluded.works_cents,
            share_pct = excluded.share_pct, loan_amount_cents = excluded.loan_amount_cents,
            loan_rate_pct = excluded.loan_rate_pct, loan_months = excluded.loan_months,
            loan_start_date = excluded.loan_start_date, acquisition = excluded.acquisition,
            loans = excluded.loans",
        params![
            account_id,
            p.property_type.as_str(),
            p.usage.as_str(),
            p.address.trim(),
            p.commune_code.trim(),
            p.commune_name.trim(),
            p.surface_m2,
            p.purchase_date.to_string(),
            p.purchase_price_cents,
            p.notary_fees_cents,
            p.agency_fees_cents,
            p.works_cents,
            p.share_pct,
            loan.map(|l| l.amount_cents),
            loan.map(|l| l.rate_pct),
            loan.map(|l| l.months),
            loan.map(|l| l.start_date.to_string()),
            p.acquisition.as_str(),
            loans,
        ],
    )?;
    Ok(())
}

fn parse_date(idx: usize, s: &str) -> rusqlite::Result<NaiveDate> {
    if let Some(d) = fast_ymd(s) {
        return Ok(d);
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// « AAAA-MM-JJ » lu directement : `parse_from_str` (format générique) prenait
/// 10 % du temps des écrans qui lisent tout l'historique.
pub(crate) fn fast_ymd(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| {
        b[r].iter().try_fold(0u32, |acc, c| {
            c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
        })
    };
    NaiveDate::from_ymd_opt(num(0..4)? as i32, num(5..7)?, num(8..10)?)
}

fn property_from_row(r: &Row<'_>) -> rusqlite::Result<Property> {
    let ptype: String = r.get(1)?;
    let usage: String = r.get(2)?;
    let purchase: String = r.get(7)?;
    let loan_amount: Option<Cents> = r.get(13)?;
    let loan_start: Option<String> = r.get(16)?;
    let json: Option<String> = r.get(18)?;
    let loans = match (json, loan_amount, loan_start) {
        (Some(j), _, _) => serde_json::from_str(&j).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(18, rusqlite::types::Type::Text, Box::new(e))
        })?,
        (None, Some(amount_cents), Some(start)) => vec![Loan::simple(
            amount_cents,
            r.get::<_, Option<f64>>(14)?.unwrap_or(0.0),
            r.get::<_, Option<u32>>(15)?.unwrap_or(0),
            parse_date(16, &start)?,
        )],
        _ => vec![],
    };
    Ok(Property {
        account_id: r.get(0)?,
        property_type: PropertyType::parse(&ptype).unwrap_or(PropertyType::Autre),
        usage: Usage::parse(&usage).unwrap_or(Usage::ResidenceSecondaire),
        address: r.get(3)?,
        commune_code: r.get(4)?,
        commune_name: r.get(5)?,
        surface_m2: r.get(6)?,
        purchase_date: parse_date(7, &purchase)?,
        purchase_price_cents: r.get(8)?,
        notary_fees_cents: r.get(9)?,
        agency_fees_cents: r.get(10)?,
        works_cents: r.get(11)?,
        share_pct: r.get(12)?,
        loans,
        acquisition: Acquisition::parse(&r.get::<_, String>(17)?),
    })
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
    let date = parse_date(2, r.get_ref(2)?.as_str()?)?;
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
        NewAccount {
            name: name.into(),
            institution: "BoursoBank".into(),
            kind,
        }
    }

    #[test]
    fn account_crud() {
        let s = Store::in_memory().unwrap();
        let a = s.create_account(&new("  PEA  ", AccountKind::Pea)).unwrap();
        assert_eq!(a.name, "PEA");
        assert_eq!(a.kind, AccountKind::Pea);

        let a = s
            .update_account(a.id, &new("PEA Bourso", AccountKind::Pea), true)
            .unwrap();
        assert_eq!(a.name, "PEA Bourso");
        assert!(a.archived);

        assert!(matches!(
            s.create_account(&new(" ", AccountKind::Pea)),
            Err(Error::Invalid(_))
        ));
        s.delete_account(a.id).unwrap();
        assert!(s.list_accounts().unwrap().is_empty());
        assert!(matches!(s.delete_account(a.id), Err(Error::NotFound)));
    }

    #[test]
    fn valuation_upsert_and_cascade() {
        let s = Store::in_memory().unwrap();
        let a = s
            .create_account(&new("Livret A", AccountKind::LivretA))
            .unwrap();
        s.set_valuation(a.id, d("2026-01-01"), 1_000_00, "manual")
            .unwrap();
        s.set_valuation(a.id, d("2026-02-01"), 1_200_00, "manual")
            .unwrap();
        // même date : remplace
        s.set_valuation(a.id, d("2026-02-01"), 1_250_00, "manual")
            .unwrap();

        let v = s.list_valuations(a.id).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].date, d("2026-02-01"));
        assert_eq!(v[0].value_cents, 1_250_00);

        assert!(matches!(
            s.set_valuation(999, d("2026-01-01"), 1, "manual"),
            Err(Error::NotFound)
        ));

        // montant versé : conservé par une synchro, remplacé par une saisie manuelle
        s.set_valuation_with_invested(a.id, d("2026-03-01"), 1_300_00, Some(1_000_00), "manual")
            .unwrap();
        let v = s
            .set_valuation(a.id, d("2026-03-01"), 1_310_00, "banque")
            .unwrap();
        assert_eq!(
            (v.value_cents, v.invested_cents),
            (1_310_00, Some(1_000_00))
        );
        let v = s
            .set_valuation_with_invested(a.id, d("2026-03-01"), 1_310_00, None, "manual")
            .unwrap();
        assert_eq!(v.invested_cents, None);

        s.delete_account(a.id).unwrap();
        assert!(s.all_valuations().unwrap().is_empty());
    }

    #[test]
    fn links_and_linked_accounts() {
        let s = Store::in_memory().unwrap();
        let link = s
            .create_link(Provider::Coinbase, "Coinbase", r#"{"key":"secret"}"#)
            .unwrap();
        assert_eq!(link.status, LinkStatus::Active);
        assert!(link.last_sync_at.is_none());
        assert_eq!(s.link_config(link.id).unwrap(), r#"{"key":"secret"}"#);

        let a1 = s
            .upsert_linked_account(link.id, "wallet", &new("Coinbase", AccountKind::Crypto))
            .unwrap();
        s.update_account(a1.id, &new("Mes cryptos", AccountKind::Crypto), false)
            .unwrap();
        let a2 = s
            .upsert_linked_account(link.id, "wallet", &new("Coinbase", AccountKind::Crypto))
            .unwrap();
        assert_eq!(a1.id, a2.id);
        assert_eq!(
            a2.name, "Mes cryptos",
            "un compte existant n'est pas renommé"
        );
        assert_eq!(a2.link_id, Some(link.id));
        assert_eq!(
            s.find_linked_account(link.id, "wallet").unwrap(),
            Some(a1.id)
        );
        assert_eq!(s.find_linked_account(link.id, "autre").unwrap(), None);
        assert_eq!(
            s.account_remote(a1.id).unwrap(),
            Some((link.id, "wallet".to_string()))
        );

        s.record_sync(link.id, LinkStatus::Active, None).unwrap();
        assert!(s.get_link(link.id).unwrap().last_sync_at.is_some());
        s.record_sync(link.id, LinkStatus::Error, Some("boom"))
            .unwrap();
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
    fn settings_roundtrip() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.get_setting("k").unwrap(), None);
        s.set_setting("k", "1").unwrap();
        s.set_setting("k", "2").unwrap();
        assert_eq!(s.get_setting("k").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn quiet_months_roundtrip() {
        let s = Store::in_memory().unwrap();
        let m = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            s.set_quiet_months(4, &m(&["2021-03", "2021-05"]), true)
                .unwrap(),
            m(&["2021-03", "2021-05"])
        );
        // Déjà noté : rien ne change.
        assert!(
            s.set_quiet_months(4, &m(&["2021-03"]), true)
                .unwrap()
                .is_empty()
        );
        assert_eq!(s.quiet_months().unwrap()[&4].len(), 2);
        assert_eq!(
            s.set_quiet_months(4, &m(&["2021-03", "2021-05"]), false)
                .unwrap()
                .len(),
            2
        );
        assert!(s.quiet_months().unwrap().is_empty());
        assert!(s.set_quiet_months(4, &m(&["mars"]), true).is_err());
    }

    #[test]
    fn encrypted_store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        {
            let s = Store::create(&paths, "mot de passe solide").unwrap();
            let a = s.create_account(&new("CTO", AccountKind::Cto)).unwrap();
            s.set_valuation(a.id, d("2026-03-01"), 5_000_00, "manual")
                .unwrap();
        }
        let s = Store::open(&paths, "mot de passe solide").unwrap();
        assert_eq!(s.list_accounts().unwrap().len(), 1);
        assert_eq!(s.all_valuations().unwrap()[0].value_cents, 5_000_00);
    }

    #[test]
    fn property_estimates_from_market_prices() {
        use crate::realestate::{Loan, PropertyType, Usage};
        let s = Store::in_memory().unwrap();
        let p = Property {
            account_id: 0,
            property_type: PropertyType::Appartement,
            usage: Usage::Locatif,
            address: "1 rue de la Paix".into(),
            commune_code: "35238".into(),
            commune_name: "Rennes".into(),
            surface_m2: Some(50.0),
            purchase_date: d("2021-03-01"),
            purchase_price_cents: 150_000_00,
            notary_fees_cents: 11_000_00,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 50.0,
            loans: vec![Loan::simple(120_000_00, 1.2, 240, d("2021-03-01"))],
            acquisition: Default::default(),
        };
        let created = s.create_property("T2 Rennes", "", &p).unwrap();
        assert_eq!(
            s.get_account(created.account_id).unwrap().kind,
            AccountKind::Immobilier
        );
        assert_eq!(created.loans, p.loans);
        // sans prix du marché : seul le point d'achat
        let v = s.list_valuations(created.account_id).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].source, "achat");

        let stat = |year, median| PriceStat {
            level: Level::Commune,
            code: "35238".into(),
            name: "Rennes".into(),
            housing: HousingType::Appartement,
            year,
            sales: 500,
            median_m2: median,
            q1_m2: median * 0.8,
            q3_m2: median * 1.2,
        };
        s.replace_market_prices(
            "35",
            &[2021, 2022, 2023],
            &[
                stat(2021, 3_000.0),
                stat(2022, 3_300.0),
                stat(2023, 3_150.0),
            ],
        )
        .unwrap();
        assert_eq!(s.market_communes("35").unwrap()[0].name, "Rennes");
        assert_eq!(s.market_imports().unwrap()[0].years, vec![2021, 2022, 2023]);

        let v = s.list_valuations(created.account_id).unwrap();
        let sources: Vec<_> = v.iter().map(|v| v.source.as_str()).collect();
        assert_eq!(sources, ["estimation", "estimation", "estimation", "achat"]);

        // une valeur manuelle devient le nouveau point de départ
        s.set_valuation(created.account_id, d("2022-07-01"), 200_000_00, "manual")
            .unwrap();
        let v = s.list_valuations(created.account_id).unwrap();
        let last = &v[0];
        assert_eq!(last.date, d("2023-07-01"));
        assert_eq!(
            last.value_cents,
            (200_000_00f64 * 3_150.0 / 3_300.0).round() as i64
        );

        let r = s
            .property_report(created.account_id, d("2024-01-01"))
            .unwrap();
        assert_eq!(r.market_value_cents, last.value_cents);
        assert!(r.index.is_some());
        assert!(r.net_value_cents < r.market_value_cents / 2);

        // supprimer le compte supprime la fiche
        s.delete_account(created.account_id).unwrap();
        assert!(s.list_properties().unwrap().is_empty());
    }

    /// Lecteurs et cache de lecture (audit de performances) : un lecteur voit
    /// les écritures du coffre principal, le cache se vide à chaque écriture,
    /// et un lecteur refuse d'écrire.
    #[test]
    fn lecteur_et_cache_suivent_les_ecritures() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        let s = Store::create(&paths, "motdepasse").unwrap();
        let r = s.reader().unwrap().expect("lecteur");
        let a = s
            .create_account(&NewAccount {
                name: "Livret A".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        assert!(s.all_valuations().unwrap().is_empty());
        assert!(r.all_valuations().unwrap().is_empty());
        s.set_valuation(a.id, d("2026-01-01"), 100_00, "manual")
            .unwrap();
        // Même connexion : `total_changes` ; autre connexion : `data_version`.
        assert_eq!(s.all_valuations().unwrap().len(), 1);
        assert_eq!(r.all_valuations().unwrap().len(), 1);
        s.set_valuation(a.id, d("2026-02-01"), 120_00, "manual")
            .unwrap();
        assert_eq!(r.all_valuations_shared().unwrap().len(), 2);
        assert!(r.set_valuation(a.id, d("2026-03-01"), 1, "manual").is_err());
        assert!(Store::in_memory().unwrap().reader().unwrap().is_none());
    }

    #[test]
    fn lecture_rapide_des_dates() {
        assert_eq!(fast_ymd("2026-12-07"), Some(d("2026-12-07")));
        assert_eq!(fast_ymd("2026-02-30"), None);
        assert_eq!(fast_ymd("2026-1-07"), None);
        assert_eq!(fast_ymd("2026-12-07T10:00"), None);
        assert_eq!(fast_ymd("abcd-ef-gh"), None);
    }
}
