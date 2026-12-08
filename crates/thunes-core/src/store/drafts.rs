//! Work in progress: drafts kept in the (encrypted) vault to resume
//! a multi-step action later (bulk import, reviewed import,
//! entering a property and its loans, categorization rule, clause…).
//!
//! One draft per "kind" (`kind`, for example `import-batch` or
//! `property:12`), stored in the `settings` table under the key `draft:<kind>`.
//! Its content (`data`) is specific to the screen that wrote it: the core only
//! keeps it. [`Store::pending_work`] gathers these drafts and the specialized
//! queues (imported payslips to review…): this is the single
//! « À reprendre » (to resume) list shown by the app.

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::error::{Error, Result};

const PREFIX: &str = "draft:";
/// Beyond this, a draft is rejected (a huge file kept in the vault
/// would slow down every opening): the screen reports it and offers to finish.
pub const DRAFT_MAX_BYTES: usize = 40 * 1024 * 1024;

/// Draft of an action in progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    /// Kind of work, and the object concerned: `import`, `import-batch`, `property:new`, `rule`…
    pub kind: String,
    /// What it is, in plain words: « Import de 12 relevés ».
    pub title: String,
    /// Progress so far: « 3 relevés vérifiés sur 12 ».
    #[serde(default)]
    pub summary: String,
    /// Last save (RFC 3339, set by the vault).
    #[serde(default)]
    pub updated_at: String,
    /// Screen state, specific to each kind.
    #[serde(default)]
    pub data: serde_json::Value,
}

/// A piece of work to resume, as shown in the « À reprendre » list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PendingWork {
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub updated_at: String,
    /// Number of pending items (0 for a draft).
    pub count: u32,
}

fn key(kind: &str) -> Result<String> {
    let k = kind.trim();
    if k.is_empty() || k.len() > 80 || k.chars().any(|c| c.is_control()) {
        return Err(Error::Invalid("brouillon : sorte invalide".into()));
    }
    Ok(format!("{PREFIX}{k}"))
}

impl Store {
    /// Saves (or replaces) a draft; returns the save time.
    pub fn save_draft(&self, draft: &Draft) -> Result<String> {
        let k = key(&draft.kind)?;
        let mut d = draft.clone();
        d.kind = d.kind.trim().to_string();
        d.updated_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
        let json = serde_json::to_string(&d).map_err(|e| Error::Invalid(e.to_string()))?;
        if json.len() > DRAFT_MAX_BYTES {
            return Err(Error::Invalid(
                "trop volumineux pour être gardé en brouillon : termine-le maintenant".into(),
            ));
        }
        self.set_setting(&k, &json)?;
        Ok(d.updated_at)
    }

    pub fn get_draft(&self, kind: &str) -> Result<Option<Draft>> {
        Ok(self
            .get_setting(&key(kind)?)?
            .and_then(|v| serde_json::from_str(&v).ok()))
    }

    /// Deletes a draft (action finished or abandoned). No effect if it does not exist.
    pub fn delete_draft(&self, kind: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", [key(kind)?])?;
        Ok(())
    }

    /// All drafts, most recent first.
    pub fn list_drafts(&self) -> Result<Vec<Draft>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key LIKE 'draft:%'")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out: Vec<Draft> = vec![];
        for v in rows {
            if let Ok(d) = serde_json::from_str::<Draft>(&v?) {
                out.push(d);
            }
        }
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(out)
    }

    /// Everything waiting to be resumed: drafts and queues to review.
    pub fn pending_work(&self) -> Result<Vec<PendingWork>> {
        let mut out: Vec<PendingWork> = self
            .list_drafts()?
            .into_iter()
            .map(|d| PendingWork {
                kind: d.kind,
                title: d.title,
                summary: d.summary,
                updated_at: d.updated_at,
                count: 0,
            })
            .collect();
        let slips = self.payslip_queue()?;
        if !slips.is_empty() {
            let n = slips.len();
            out.push(PendingWork {
                kind: "payslips".into(),
                title: if n > 1 {
                    format!("{n} bulletins importés à vérifier")
                } else {
                    "1 bulletin importé à vérifier".into()
                },
                summary: "Vérification gardée là où tu t'es arrêté.".into(),
                updated_at: String::new(),
                count: n as u32,
            });
        }
        let today = chrono::Local::now().date_naive();
        // Transactions to review are not work in progress: the UI
        // shows them as a counter on the « Opérations » menu entry.
        let n = self.review_count(today)?;
        if n > 0 {
            out.push(PendingWork {
                kind: "ops-review".into(),
                title: if n > 1 {
                    format!("{n} nouvelles opérations à revoir")
                } else {
                    "1 nouvelle opération à revoir".into()
                },
                summary:
                    "Vérifie leur catégorie en un clic : l'application apprend de tes corrections."
                        .into(),
                updated_at: String::new(),
                count: n as u32,
            });
        }
        let invoices = self.invoice_queue()?;
        if !invoices.is_empty() {
            let n = invoices.len();
            out.push(PendingWork {
                kind: "invoices".into(),
                title: if n > 1 {
                    format!("{n} factures importées à vérifier")
                } else {
                    "1 facture importée à vérifier".into()
                },
                summary: "Vérification gardée là où tu t'es arrêté.".into(),
                updated_at: String::new(),
                count: n as u32,
            });
        }
        // Add the other « à vérifier » (to review) queues here.
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn drafts_kept_listed_and_deleted() {
        let s = Store::in_memory().unwrap();
        assert!(s.pending_work().unwrap().is_empty());
        let d = Draft {
            kind: "import-batch".into(),
            title: "Import de 3 relevés".into(),
            summary: "rien d'enregistré".into(),
            updated_at: String::new(),
            data: json!({ "items": [1, 2, 3] }),
        };
        let at = s.save_draft(&d).unwrap();
        assert!(!at.is_empty());
        let back = s.get_draft("import-batch").unwrap().unwrap();
        assert_eq!(back.data, d.data);
        assert_eq!(back.updated_at, at);
        // replaced, not duplicated
        s.save_draft(&Draft {
            summary: "1 sur 3".into(),
            ..d.clone()
        })
        .unwrap();
        s.save_draft(&Draft {
            kind: "property:new".into(),
            ..d.clone()
        })
        .unwrap();
        let list = s.pending_work().unwrap();
        assert_eq!(list.len(), 2);
        assert!(
            list.iter()
                .any(|w| w.kind == "import-batch" && w.summary == "1 sur 3")
        );
        // other settings are not drafts
        s.set_setting("draftish", "x").unwrap();
        assert_eq!(s.list_drafts().unwrap().len(), 2);
        s.delete_draft("import-batch").unwrap();
        s.delete_draft("import-batch").unwrap();
        assert!(s.get_draft("import-batch").unwrap().is_none());
        assert!(
            s.save_draft(&Draft {
                kind: " ".into(),
                ..d
            })
            .is_err()
        );
    }

    #[test]
    fn payslip_queue_in_the_list() {
        use super::super::QueuedPayslip;
        use crate::salary::Payslip;
        use crate::salary::pdf::PayslipDraft;
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let q = QueuedPayslip {
            file: "a.pdf".into(),
            draft: PayslipDraft {
                payslip: Payslip {
                    person_id: me,
                    month: "2026-01".into(),
                    employer: "ACME".into(),
                    ..Default::default()
                },
                evidence: Default::default(),
                notes: vec![],
                person_guessed: false,
                ocr: false,
                found: 1,
            },
        };
        s.set_payslip_queue(&[
            q.clone(),
            QueuedPayslip {
                file: "b.pdf".into(),
                ..q
            },
        ])
        .unwrap();
        let w = s.pending_work().unwrap();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].kind, "payslips");
        assert!(w[0].title.starts_with("2 bulletins"));
    }
}
