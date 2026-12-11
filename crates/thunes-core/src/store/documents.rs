//! Document vault: contracts, deeds, loan offers, tax notices (avis d'impôt), wills…
//! kept INSIDE the encrypted database (the file exists nowhere else in plaintext).
//!
//! The table is created with `CREATE TABLE IF NOT EXISTS` when the vault is opened
//! rather than through a numbered migration: several workstreams add
//! migrations in parallel, and an independent table needs no ordering.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Store;
use crate::error::{Error, Result};

/// Maximum document size (a contract scan is a few MB).
pub const DOCUMENT_MAX_BYTES: usize = 50 * 1024 * 1024;

pub(super) const SCHEMA: &str = r#"
    CREATE TABLE IF NOT EXISTS documents (
        id          INTEGER PRIMARY KEY,
        account_id  INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
        title       TEXT NOT NULL,
        kind        TEXT NOT NULL DEFAULT 'autre',
        file_name   TEXT NOT NULL,
        mime        TEXT NOT NULL DEFAULT 'application/octet-stream',
        size        INTEGER NOT NULL,
        sha256      TEXT NOT NULL,
        doc_date    TEXT,
        note        TEXT NOT NULL DEFAULT '',
        in_dossier  INTEGER NOT NULL DEFAULT 1,
        created_at  TEXT NOT NULL DEFAULT (datetime('now')),
        content     BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS documents_account ON documents(account_id);
"#;

/// What a document is, to file it and find it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    /// Terms and conditions, membership form, amendment…
    #[serde(rename = "contrat")]
    Contract,
    /// Account statement or annual statement of position.
    #[serde(rename = "releve")]
    Statement,
    /// Loan offer, amortization table, borrower insurance.
    #[serde(rename = "pret")]
    Loan,
    /// Notarial deed: purchase, donation, marriage contract, PACS.
    #[serde(rename = "acte")]
    Deed,
    #[serde(rename = "testament")]
    Will,
    #[serde(rename = "avis_impot")]
    TaxNotice,
    /// Family record book (livret de famille), ID document, carte vitale.
    #[serde(rename = "identite")]
    Identity,
    /// Funeral plan, provident insurance, home insurance.
    #[serde(rename = "assurance")]
    Insurance,
    #[serde(rename = "facture")]
    Invoice,
    #[default]
    #[serde(rename = "autre")]
    Other,
}

impl DocKind {
    pub const ALL: [Self; 10] = [
        Self::Contract,
        Self::Statement,
        Self::Loan,
        Self::Deed,
        Self::Will,
        Self::TaxNotice,
        Self::Identity,
        Self::Insurance,
        Self::Invoice,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contract => "contrat",
            Self::Statement => "releve",
            Self::Loan => "pret",
            Self::Deed => "acte",
            Self::Will => "testament",
            Self::TaxNotice => "avis_impot",
            Self::Identity => "identite",
            Self::Insurance => "assurance",
            Self::Invoice => "facture",
            Self::Other => "autre",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Contract => "Contrat",
            Self::Statement => "Relevé",
            Self::Loan => "Prêt",
            Self::Deed => "Acte notarié",
            Self::Will => "Testament",
            Self::TaxNotice => "Avis d'impôt",
            Self::Identity => "Papiers de famille",
            Self::Insurance => "Assurance",
            Self::Invoice => "Facture",
            Self::Other => "Autre",
        }
    }

    /// Guesses the kind from the file name (« offre_pret.pdf » → Prêt).
    pub fn guess(file_name: &str) -> Self {
        let n = file_name.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
        if has(&["testament"]) {
            Self::Will
        } else if has(&["avis", "impot", "impôt"]) {
            Self::TaxNotice
        } else if has(&[
            "pret",
            "prêt",
            "amortissement",
            "emprunt",
            "credit",
            "crédit",
        ]) {
            Self::Loan
        } else if has(&["acte", "notaire", "notari", "donation", "mariage", "pacs"]) {
            Self::Deed
        } else if has(&["releve", "relevé", "situation"]) {
            Self::Statement
        } else if has(&[
            "contrat",
            "conditions",
            "adhesion",
            "adhésion",
            "avenant",
            "clause",
        ]) {
            Self::Contract
        } else if has(&[
            "livret de famille",
            "livret_famille",
            "identite",
            "identité",
            "passeport",
            "cni",
        ]) {
            Self::Identity
        } else if has(&[
            "obseques",
            "obsèques",
            "prevoyance",
            "prévoyance",
            "assurance",
        ]) {
            Self::Insurance
        } else if has(&["facture"]) {
            Self::Invoice
        } else {
            Self::Other
        }
    }
}

/// Description of a document (without its content).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: i64,
    /// Account or property it is attached to; none = personal document (will…).
    pub account_id: Option<i64>,
    pub title: String,
    pub kind: DocKind,
    pub file_name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    /// Document date (signature, issue), if known.
    pub doc_date: Option<String>,
    pub note: String,
    /// Attached to the "for my loved ones" file.
    pub in_dossier: bool,
    pub created_at: String,
}

/// What can be changed on a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentEdit {
    pub account_id: Option<i64>,
    pub title: String,
    pub kind: DocKind,
    #[serde(default)]
    pub doc_date: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default = "yes")]
    pub in_dossier: bool,
}

fn yes() -> bool {
    true
}

/// A new document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewDocument {
    pub file_name: String,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Empty: the file name without extension.
    #[serde(default)]
    pub title: String,
    /// Absent: guessed from the file name.
    #[serde(default)]
    pub kind: Option<DocKind>,
}

const COLS: &str = "id, account_id, title, kind, file_name, mime, size, sha256, doc_date, note, in_dossier, created_at";

fn info_from_row(r: &Row) -> rusqlite::Result<DocumentInfo> {
    Ok(DocumentInfo {
        id: r.get(0)?,
        account_id: r.get(1)?,
        title: r.get(2)?,
        kind: DocKind::parse(&r.get::<_, String>(3)?),
        file_name: r.get(4)?,
        mime: r.get(5)?,
        size: r.get(6)?,
        sha256: r.get(7)?,
        doc_date: r.get(8)?,
        note: r.get(9)?,
        in_dossier: r.get::<_, i64>(10)? != 0,
        created_at: r.get(11)?,
    })
}

/// MIME type from the extension (to reopen the file with the right application).
pub fn mime_for(file_name: &str) -> &'static str {
    let ext = file_name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" => "image/heic",
        "tif" | "tiff" => "image/tiff",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "odt" => "application/vnd.oasis.opendocument.text",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        _ => "application/octet-stream",
    }
}

/// Safe file name: no directory and no control characters.
pub fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let clean: String = base.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim_start_matches('.').trim();
    if clean.is_empty() {
        "document".into()
    } else {
        clean.chars().take(160).collect()
    }
}

fn title_from(file_name: &str) -> String {
    let stem = match file_name.rfind('.') {
        Some(i) if i > 0 => &file_name[..i],
        _ => file_name,
    };
    let t = stem.replace(['_', '-'], " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Document".into(),
    }
}

impl Store {
    pub(super) fn ensure_documents(&self) -> Result<()> {
        self.conn.execute_batch(SCHEMA)?;
        Ok(())
    }

    /// Stores a file in the vault. The same file (same fingerprint) already
    /// stored for the same account is not duplicated: the existing one is returned.
    pub fn add_document(&self, new: &NewDocument, bytes: &[u8]) -> Result<DocumentInfo> {
        if bytes.is_empty() {
            return Err(Error::Invalid("le fichier est vide".into()));
        }
        if bytes.len() > DOCUMENT_MAX_BYTES {
            return Err(Error::Invalid(format!(
                "fichier trop lourd ({} Mo) : la limite est de {} Mo par document",
                bytes.len() / (1024 * 1024),
                DOCUMENT_MAX_BYTES / (1024 * 1024)
            )));
        }
        if let Some(a) = new.account_id {
            self.get_account(a)?;
        }
        let file_name = safe_file_name(&new.file_name);
        let sha = hex::encode(Sha256::digest(bytes));
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM documents WHERE sha256 = ?1 AND account_id IS ?2",
                params![sha, new.account_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return self.get_document(id);
        }
        let title = if new.title.trim().is_empty() {
            title_from(&file_name)
        } else {
            new.title.trim().to_string()
        };
        let kind = new.kind.unwrap_or_else(|| DocKind::guess(&file_name));
        let mime = new
            .mime
            .as_deref()
            .filter(|m| !m.trim().is_empty() && *m != "application/octet-stream")
            .map(str::to_string)
            .unwrap_or_else(|| mime_for(&file_name).to_string());
        self.conn.execute(
            "INSERT INTO documents (account_id, title, kind, file_name, mime, size, sha256, content)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![new.account_id, title, kind.as_str(), file_name, mime, bytes.len() as i64, sha, bytes],
        )?;
        self.get_document(self.conn.last_insert_rowid())
    }

    pub fn get_document(&self, id: i64) -> Result<DocumentInfo> {
        self.conn
            .query_row(
                &format!("SELECT {COLS} FROM documents WHERE id = ?1"),
                [id],
                info_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// All documents (without their content), most recent first.
    pub fn list_documents(&self) -> Result<Vec<DocumentInfo>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLS} FROM documents ORDER BY COALESCE(doc_date, created_at) DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], info_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn document_content(&self, id: i64) -> Result<Vec<u8>> {
        self.conn
            .query_row("SELECT content FROM documents WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn update_document(&self, id: i64, edit: &DocumentEdit) -> Result<DocumentInfo> {
        let title = edit.title.trim();
        if title.is_empty() {
            return Err(Error::Invalid("donne un nom au document".into()));
        }
        if let Some(a) = edit.account_id {
            self.get_account(a)?;
        }
        let date = match edit
            .doc_date
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
        {
            Some(d) => Some(
                chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
                    .map_err(|_| Error::Invalid("date du document invalide".into()))?
                    .to_string(),
            ),
            None => None,
        };
        let n = self.conn.execute(
            "UPDATE documents SET account_id = ?2, title = ?3, kind = ?4, doc_date = ?5, note = ?6, in_dossier = ?7 WHERE id = ?1",
            params![id, edit.account_id, title, edit.kind.as_str(), date, edit.note.trim(), edit.in_dossier as i64],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        self.get_document(id)
    }

    pub fn delete_document(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM documents WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};

    fn account(s: &Store) -> i64 {
        s.create_account(&NewAccount {
            name: "Contrat Linxea".into(),
            institution: "Spirica".into(),
            kind: AccountKind::LifeInsurance,
        })
        .unwrap()
        .id
    }

    #[test]
    fn documents_roundtrip_dedup_and_detach_on_account_delete() {
        let s = Store::in_memory().unwrap();
        let a = account(&s);
        let new = NewDocument {
            file_name: "../Offre_de_pret 2021.pdf".into(),
            mime: None,
            account_id: Some(a),
            title: String::new(),
            kind: None,
        };
        let d = s.add_document(&new, b"%PDF-1.4 bonjour").unwrap();
        assert_eq!(d.file_name, "Offre_de_pret 2021.pdf");
        assert_eq!(d.title, "Offre de pret 2021");
        assert_eq!(d.kind, DocKind::Loan);
        assert_eq!(d.mime, "application/pdf");
        assert!(d.in_dossier);
        assert_eq!(s.document_content(d.id).unwrap(), b"%PDF-1.4 bonjour");
        // Same file, same account: no duplicate.
        assert_eq!(s.add_document(&new, b"%PDF-1.4 bonjour").unwrap().id, d.id);
        assert_eq!(s.list_documents().unwrap().len(), 1);

        let e = s
            .update_document(
                d.id,
                &DocumentEdit {
                    account_id: None,
                    title: "Testament olographe".into(),
                    kind: DocKind::Will,
                    doc_date: Some("2024-03-02".into()),
                    note: "Original chez Me Durand".into(),
                    in_dossier: false,
                },
            )
            .unwrap();
        assert_eq!(e.kind, DocKind::Will);
        assert_eq!(e.doc_date.as_deref(), Some("2024-03-02"));
        assert!(!e.in_dossier);
        assert!(
            s.update_document(
                d.id,
                &DocumentEdit {
                    title: " ".into(),
                    ..DocumentEdit {
                        account_id: None,
                        title: String::new(),
                        kind: DocKind::Other,
                        doc_date: None,
                        note: String::new(),
                        in_dossier: true
                    }
                }
            )
            .is_err()
        );

        let d2 = s
            .add_document(
                &NewDocument {
                    account_id: Some(a),
                    ..new.clone()
                },
                b"autre",
            )
            .unwrap();
        s.delete_account(a).unwrap();
        assert_eq!(
            s.get_document(d2.id).unwrap().account_id,
            None,
            "the document remains, detached"
        );
        s.delete_document(d2.id).unwrap();
        assert!(matches!(s.get_document(d2.id), Err(Error::NotFound)));
    }

    #[test]
    fn rejects_empty_and_huge_files() {
        let s = Store::in_memory().unwrap();
        let n = NewDocument {
            file_name: "a.pdf".into(),
            mime: None,
            account_id: None,
            title: String::new(),
            kind: None,
        };
        assert!(s.add_document(&n, b"").is_err());
        assert!(
            s.add_document(&n, &vec![0u8; DOCUMENT_MAX_BYTES + 1])
                .is_err()
        );
    }

    #[test]
    fn guesses_kind_and_safe_names() {
        assert_eq!(DocKind::guess("avis_impot_2025.pdf"), DocKind::TaxNotice);
        assert_eq!(
            DocKind::guess("Conditions générales.pdf"),
            DocKind::Contract
        );
        assert_eq!(DocKind::guess("photo.jpg"), DocKind::Other);
        assert_eq!(safe_file_name("/etc/../.passwd"), "passwd");
        assert_eq!(safe_file_name(""), "document");
    }
}
