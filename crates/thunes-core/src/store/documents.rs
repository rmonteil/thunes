//! Coffre de documents : contrats, actes, offres de prêt, avis d'impôt, testament…
//! gardés DANS la base chiffrée (le fichier n'existe nulle part ailleurs en clair).
//!
//! La table est créée par `CREATE TABLE IF NOT EXISTS` à l'ouverture du coffre
//! plutôt que par une migration numérotée : plusieurs chantiers ajoutent des
//! migrations en parallèle, et une table indépendante n'a pas besoin d'ordre.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Store;
use crate::error::{Error, Result};

/// Taille maximale d'un document (un scan de contrat fait quelques Mo).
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

/// Ce qu'est un document, pour le ranger et le retrouver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    /// Conditions générales, bulletin d'adhésion, avenant…
    Contrat,
    /// Relevé de compte ou de situation annuel.
    Releve,
    /// Offre de prêt, tableau d'amortissement, assurance emprunteur.
    Pret,
    /// Acte notarié : achat, donation, contrat de mariage, PACS.
    Acte,
    Testament,
    AvisImpot,
    /// Livret de famille, pièce d'identité, carte vitale.
    Identite,
    /// Contrat obsèques, prévoyance, assurance habitation.
    Assurance,
    Facture,
    #[default]
    Autre,
}

impl DocKind {
    pub const ALL: [Self; 10] = [
        Self::Contrat,
        Self::Releve,
        Self::Pret,
        Self::Acte,
        Self::Testament,
        Self::AvisImpot,
        Self::Identite,
        Self::Assurance,
        Self::Facture,
        Self::Autre,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contrat => "contrat",
            Self::Releve => "releve",
            Self::Pret => "pret",
            Self::Acte => "acte",
            Self::Testament => "testament",
            Self::AvisImpot => "avis_impot",
            Self::Identite => "identite",
            Self::Assurance => "assurance",
            Self::Facture => "facture",
            Self::Autre => "autre",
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
            Self::Contrat => "Contrat",
            Self::Releve => "Relevé",
            Self::Pret => "Prêt",
            Self::Acte => "Acte notarié",
            Self::Testament => "Testament",
            Self::AvisImpot => "Avis d'impôt",
            Self::Identite => "Papiers de famille",
            Self::Assurance => "Assurance",
            Self::Facture => "Facture",
            Self::Autre => "Autre",
        }
    }

    /// Devine la sorte d'après le nom du fichier (« offre_pret.pdf » → Prêt).
    pub fn guess(file_name: &str) -> Self {
        let n = file_name.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
        if has(&["testament"]) {
            Self::Testament
        } else if has(&["avis", "impot", "impôt"]) {
            Self::AvisImpot
        } else if has(&[
            "pret",
            "prêt",
            "amortissement",
            "emprunt",
            "credit",
            "crédit",
        ]) {
            Self::Pret
        } else if has(&["acte", "notaire", "notari", "donation", "mariage", "pacs"]) {
            Self::Acte
        } else if has(&["releve", "relevé", "situation"]) {
            Self::Releve
        } else if has(&[
            "contrat",
            "conditions",
            "adhesion",
            "adhésion",
            "avenant",
            "clause",
        ]) {
            Self::Contrat
        } else if has(&[
            "livret de famille",
            "livret_famille",
            "identite",
            "identité",
            "passeport",
            "cni",
        ]) {
            Self::Identite
        } else if has(&[
            "obseques",
            "obsèques",
            "prevoyance",
            "prévoyance",
            "assurance",
        ]) {
            Self::Assurance
        } else if has(&["facture"]) {
            Self::Facture
        } else {
            Self::Autre
        }
    }
}

/// Description d'un document (sans son contenu).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: i64,
    /// Compte ou bien auquel il se rattache ; aucun = document personnel (testament…).
    pub account_id: Option<i64>,
    pub title: String,
    pub kind: DocKind,
    pub file_name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    /// Date du document (signature, édition), si connue.
    pub doc_date: Option<String>,
    pub note: String,
    /// Joint au dossier pour mes proches.
    pub in_dossier: bool,
    pub created_at: String,
}

/// Ce que l'on peut changer d'un document.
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

/// Un nouveau document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewDocument {
    pub file_name: String,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Vide : le nom du fichier sans extension.
    #[serde(default)]
    pub title: String,
    /// Absent : deviné d'après le nom du fichier.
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

/// Type MIME d'après l'extension (pour rouvrir le fichier avec la bonne application).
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

/// Nom de fichier sûr : sans dossier ni caractère de contrôle.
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

    /// Range un fichier dans le coffre. Le même fichier (même empreinte) déjà
    /// rangé pour le même compte n'est pas dupliqué : on renvoie l'existant.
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

    /// Tous les documents (sans leur contenu), les plus récents d'abord.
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
            kind: AccountKind::AssuranceVie,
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
        assert_eq!(d.kind, DocKind::Pret);
        assert_eq!(d.mime, "application/pdf");
        assert!(d.in_dossier);
        assert_eq!(s.document_content(d.id).unwrap(), b"%PDF-1.4 bonjour");
        // Même fichier, même compte : pas de doublon.
        assert_eq!(s.add_document(&new, b"%PDF-1.4 bonjour").unwrap().id, d.id);
        assert_eq!(s.list_documents().unwrap().len(), 1);

        let e = s
            .update_document(
                d.id,
                &DocumentEdit {
                    account_id: None,
                    title: "Testament olographe".into(),
                    kind: DocKind::Testament,
                    doc_date: Some("2024-03-02".into()),
                    note: "Original chez Me Durand".into(),
                    in_dossier: false,
                },
            )
            .unwrap();
        assert_eq!(e.kind, DocKind::Testament);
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
                        kind: DocKind::Autre,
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
            "le document reste, détaché"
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
        assert_eq!(DocKind::guess("avis_impot_2025.pdf"), DocKind::AvisImpot);
        assert_eq!(DocKind::guess("Conditions générales.pdf"), DocKind::Contrat);
        assert_eq!(DocKind::guess("photo.jpg"), DocKind::Autre);
        assert_eq!(safe_file_name("/etc/../.passwd"), "passwd");
        assert_eq!(safe_file_name(""), "document");
    }
}
