//! Storage of statement imports: context for the preview, saving
//! what was validated, history and undo.

use std::collections::HashSet;

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::import::{ExistingValuation, ParsedOp, fingerprints, text::normalize};
use crate::model::{AccountKind, Cents, NewAccount};

/// Value validated in the preview, to be saved.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ValuationToWrite {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
}

/// What the user validated on the review screen.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportCommit {
    pub file_name: String,
    pub file_hash: String,
    pub format: String,
    pub account_hint: Option<String>,
    /// Existing account, or `new_account` to create.
    pub account_id: Option<i64>,
    pub new_account: Option<NewAccount>,
    pub operations: Vec<ParsedOp>,
    pub valuations: Vec<ValuationToWrite>,
    /// Fingerprints computed over the whole file (one per transaction), so
    /// that dismissing a transaction in the preview does not shift the others'.
    #[serde(default)]
    pub fingerprints: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub import_id: i64,
    pub account_id: i64,
    pub operations_added: usize,
    pub valuations_written: usize,
}

/// A past import, for the history.
#[derive(Debug, Clone, Serialize)]
pub struct ImportRecord {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub file_name: String,
    pub format: String,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    pub operations: i64,
    pub valuations: i64,
    pub imported_at: String,
    /// Misread by an older version (see [`Store::misread_imports`]):
    /// to be undone and redone.
    pub misread: bool,
}

/// Import to remove and redo: see [`Store::misread_imports`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MisreadImport {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub file_name: String,
    pub imported_at: String,
    pub operations: i64,
}

impl Store {
    /// Fingerprints of the transactions already imported for an account.
    pub fn operation_fingerprints(&self, account_id: i64) -> Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT fingerprint FROM operations WHERE account_id = ?1")?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn existing_valuations(&self, account_id: i64) -> Result<Vec<ExistingValuation>> {
        Ok(self
            .list_valuations(account_id)?
            .into_iter()
            .map(|v| ExistingValuation {
                date: v.date,
                value_cents: v.value_cents,
                invested_cents: v.invested_cents,
                source: v.source,
            })
            .collect())
    }

    /// Date (and account) of a previous import of the same file.
    pub fn previous_import_of(&self, file_hash: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT f.imported_at, a.name FROM import_files f JOIN accounts a ON a.id = f.account_id
                 WHERE f.file_hash = ?1 ORDER BY f.id DESC LIMIT 1",
                [file_hash],
                |r| Ok(format!("{} (compte « {} »)", &r.get::<_, String>(0)?[..10], r.get::<_, String>(1)?)),
            )
            .optional()?)
    }

    /// Likely target account: the one from a previous import with the same
    /// account number, otherwise the account of the recognized institution. When the
    /// contract type is known (PER, assurance vie…), only an account of that
    /// type is suggested: the history of a Yomoni assurance vie must not
    /// end up in the Yomoni PER. No account of the right type: new account.
    pub fn suggest_import_account(
        &self,
        hint: Option<&str>,
        institution: Option<&str>,
        kind: Option<AccountKind>,
    ) -> Result<Option<i64>> {
        if let Some(hint) = hint.filter(|h| !h.trim().is_empty()) {
            let found: Option<i64> = self
                .conn
                .query_row(
                    "SELECT f.account_id FROM import_files f JOIN accounts a ON a.id = f.account_id
                     WHERE f.account_hint = ?1 AND a.archived = 0 ORDER BY f.id DESC LIMIT 1",
                    [hint.trim()],
                    |r| r.get(0),
                )
                .optional()?;
            if found.is_some() {
                return Ok(found);
            }
        }
        if let Some(inst) = institution {
            let inst = normalize(inst);
            let matching: Vec<_> = self
                .list_accounts()?
                .into_iter()
                .filter(|a| !a.archived && a.kind != AccountKind::RealEstate)
                .filter(|a| {
                    let ai = normalize(&a.institution);
                    !ai.is_empty() && (ai.contains(&inst) || inst.contains(&ai))
                })
                .filter(|a| kind.is_none_or(|k| a.kind == k))
                .map(|a| a.id)
                .collect();
            if matching.len() == 1 {
                return Ok(Some(matching[0]));
            }
        }
        Ok(None)
    }

    /// Saves what was validated, in a single transaction: all or nothing.
    pub fn commit_import(&self, c: &ImportCommit) -> Result<ImportSummary> {
        if c.operations.is_empty() && c.valuations.is_empty() {
            return Err(Error::Invalid(
                "rien à enregistrer : aucune opération ni valeur cochée".into(),
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        let account_id = match (c.account_id, &c.new_account) {
            (Some(id), _) => self.get_account(id)?.id,
            (None, Some(new)) => self.create_account(new)?.id,
            (None, None) => return Err(Error::Invalid("choisis le compte à alimenter".into())),
        };
        let dates = c
            .operations
            .iter()
            .map(|o| o.date)
            .chain(c.valuations.iter().map(|v| v.date));
        let (start, end) = (dates.clone().min(), dates.max());
        tx.execute(
            "INSERT INTO import_files (account_id, file_name, file_hash, format, account_hint, period_start, period_end)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                account_id,
                c.file_name,
                c.file_hash,
                c.format,
                c.account_hint.as_deref().map(str::trim),
                start.map(|d| d.to_string()),
                end.map(|d| d.to_string()),
            ],
        )?;
        let import_id = tx.last_insert_rowid();

        let mut operations_added = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO operations (account_id, import_id, date, label, amount_cents, fingerprint)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let fps = match &c.fingerprints {
                Some(f) if f.len() == c.operations.len() => f.clone(),
                Some(_) => {
                    return Err(Error::Invalid(
                        "empreintes incohérentes avec les opérations".into(),
                    ));
                }
                None => fingerprints(&c.operations),
            };
            for (op, fp) in c.operations.iter().zip(fps) {
                operations_added += stmt.execute(params![
                    account_id,
                    import_id,
                    op.date.to_string(),
                    op.label.trim(),
                    op.amount_cents,
                    fp
                ])?;
            }
            let mut stmt = tx.prepare(
                "INSERT INTO valuations (account_id, date, value_cents, invested_cents, source, import_id)
                 VALUES (?1, ?2, ?3, ?4, 'import', ?5)
                 ON CONFLICT (account_id, date) DO UPDATE SET
                    value_cents = excluded.value_cents,
                    invested_cents = COALESCE(excluded.invested_cents, valuations.invested_cents),
                    source = 'import',
                    import_id = excluded.import_id",
            )?;
            for v in &c.valuations {
                stmt.execute(params![
                    account_id,
                    v.date.to_string(),
                    v.value_cents,
                    v.invested_cents,
                    import_id
                ])?;
            }
        }
        tx.execute(
            "UPDATE import_files SET operations = ?2, valuations = ?3 WHERE id = ?1",
            params![
                import_id,
                operations_added as i64,
                c.valuations.len() as i64
            ],
        )?;
        tx.commit()?;
        Ok(ImportSummary {
            import_id,
            account_id,
            operations_added,
            valuations_written: c.valuations.len(),
        })
    }

    /// Import history, most recent first.
    pub fn list_imports(&self) -> Result<Vec<ImportRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.account_id, a.name, f.file_name, f.format, f.period_start, f.period_end,
                    f.operations, f.valuations, f.imported_at
             FROM import_files f JOIN accounts a ON a.id = f.account_id ORDER BY f.id DESC",
        )?;
        let opt_date = |r: &rusqlite::Row<'_>, i: usize| -> rusqlite::Result<Option<NaiveDate>> {
            r.get::<_, Option<String>>(i)?
                .map(|s| parse_date(i, &s))
                .transpose()
        };
        let rows = stmt.query_map([], |r| {
            Ok(ImportRecord {
                id: r.get(0)?,
                account_id: r.get(1)?,
                account_name: r.get(2)?,
                file_name: r.get(3)?,
                format: r.get(4)?,
                period_start: opt_date(r, 5)?,
                period_end: opt_date(r, 6)?,
                operations: r.get(7)?,
                valuations: r.get(8)?,
                imported_at: r.get(9)?,
                misread: false,
            })
        })?;
        let mut out: Vec<ImportRecord> = rows.collect::<std::result::Result<_, _>>()?;
        let misread: HashSet<i64> = self.misread_imports()?.into_iter().map(|m| m.id).collect();
        for r in &mut out {
            r.misread = misread.contains(&r.id);
        }
        Ok(out)
    }

    /// Undoes an import: removes its transactions and the values it wrote
    /// (except those edited by hand since).
    ///
    /// A transaction the bank has sent since (attached to the import,
    /// same amount) stays: it becomes a bank transaction again.
    pub fn undo_import(&self, import_id: i64) -> Result<()> {
        self.check_import_unlocked(import_id)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE operations SET import_id = NULL, source = 'banque' WHERE import_id = ?1 AND external_id IS NOT NULL",
            [import_id],
        )?;
        tx.execute("DELETE FROM valuations WHERE import_id = ?1", [import_id])?;
        let n = tx.execute("DELETE FROM import_files WHERE id = ?1", [import_id])?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        tx.commit()?;
        Ok(())
    }

    /// Imports misread by an older version: a French BoursoBank CSV export
    /// (two « Solde » columns) mistaken for a statement that only gives
    /// the balance after each transaction. The amounts had been inferred
    /// from one row to the next, hence wrong, and the account name stuck to each
    /// label (« CHQ. N.123 · Chq. N.123 · CPT COURANT … »). They are
    /// recognized by this format and by their labels made of several columns.
    pub fn misread_imports(&self) -> Result<Vec<MisreadImport>> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.account_id, a.name, f.file_name, f.imported_at,
                    COUNT(o.id), COALESCE(SUM(o.label LIKE '% · %'), 0)
             FROM import_files f
             JOIN accounts a ON a.id = f.account_id
             LEFT JOIN operations o ON o.import_id = f.id
             WHERE f.format LIKE '%soldes après chaque opération%'
             GROUP BY f.id ORDER BY f.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                MisreadImport {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    account_name: r.get(2)?,
                    file_name: r.get(3)?,
                    imported_at: r.get(4)?,
                    operations: r.get(5)?,
                },
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (m, joined) = row?;
            if m.operations > 0 && joined * 2 >= m.operations {
                out.push(m);
            }
        }
        Ok(out)
    }

    /// Imported transactions of an account, most recent first.
    pub fn list_operations(&self, account_id: i64, limit: usize) -> Result<Vec<ParsedOp>> {
        let mut stmt = self.conn.prepare(
            "SELECT date, label, amount_cents FROM operations WHERE account_id = ?1 ORDER BY date DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![account_id, limit as i64], |r| {
            Ok(ParsedOp {
                date: parse_date(0, &r.get::<_, String>(0)?)?,
                label: r.get(1)?,
                amount_cents: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn misread_boursobank_import_is_found_and_undone() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Compte courant perso".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        let commit = |format: &str, hash: &str, ops: Vec<ParsedOp>| ImportCommit {
            file_name: "export-operations.csv".into(),
            file_hash: hash.into(),
            format: format.into(),
            account_hint: None,
            account_id: Some(acc.id),
            new_account: None,
            operations: ops,
            valuations: vec![ValuationToWrite {
                date: d("2026-11-30"),
                value_cents: -355652,
                invested_cents: None,
            }],
            fingerprints: None,
        };
        // what the old parser had saved (wrong amounts, account name in the label)
        let bad = s
            .commit_import(&commit(
                "CSV (soldes après chaque opération)",
                "bad",
                vec![
                    ParsedOp {
                        date: d("2026-11-30"),
                        label: "CHQ. N.1000001 · Chq. N.1000001 · CPT COURANT CAMILLE".into(),
                        amount_cents: -355652,
                    },
                    ParsedOp {
                        date: d("2026-11-28"),
                        label: "VIR SEPA ACME · Acme · CPT COURANT CAMILLE".into(),
                        amount_cents: 77100,
                    },
                ],
            ))
            .unwrap();
        // a genuine « balance only » statement (a single label column) is not affected
        let mut ok = commit(
            "CSV (soldes après chaque opération)",
            "ok",
            vec![ParsedOp {
                date: d("2026-10-02"),
                label: "VERSEMENT".into(),
                amount_cents: 10000,
            }],
        );
        ok.valuations.clear();
        s.commit_import(&ok).unwrap();
        let found = s.misread_imports().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].id,
                found[0].operations,
                found[0].account_name.as_str()
            ),
            (bad.import_id, 2, "Compte courant perso")
        );

        // the bank has since sent a transaction attached to this import: it stays
        let r = s
            .save_bank_operations(
                acc.id,
                &[crate::store::BankOp {
                    external_id: Some("B1".into()),
                    date: d("2026-11-28"),
                    value_date: None,
                    label: "VIR SEPA ACME".into(),
                    counterparty: None,
                    amount_cents: 77100,
                }],
            )
            .unwrap();
        assert_eq!(r.linked, 1);

        s.undo_import(bad.import_id).unwrap();
        assert!(s.misread_imports().unwrap().is_empty());
        let left: Vec<(String, i64, String)> = s
            .conn
            .prepare("SELECT label, amount_cents, source FROM operations WHERE account_id = ?1 ORDER BY date")
            .unwrap()
            .query_map([acc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(
            left.iter()
                .any(|(_, a, src)| *a == 77100 && src == "banque")
        );
        assert!(
            !left.iter().any(|(_, a, _)| *a == -355652),
            "the phantom cheque is removed"
        );
        assert!(
            !s.list_valuations(acc.id)
                .unwrap()
                .iter()
                .any(|v| v.value_cents == -355652)
        );
    }

    #[test]
    fn commit_dedup_and_undo() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Courant".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        let ops = vec![
            ParsedOp {
                date: d("2026-11-02"),
                label: "A".into(),
                amount_cents: -500,
            },
            ParsedOp {
                date: d("2026-11-02"),
                label: "B".into(),
                amount_cents: -500,
            },
        ];
        let commit = ImportCommit {
            file_name: "releve.csv".into(),
            file_hash: "abc".into(),
            format: "CSV".into(),
            account_hint: Some("00040123".into()),
            account_id: Some(acc.id),
            new_account: None,
            operations: ops.clone(),
            valuations: vec![ValuationToWrite {
                date: d("2026-11-30"),
                value_cents: 10000,
                invested_cents: None,
            }],
            fingerprints: None,
        };
        let r = s.commit_import(&commit).unwrap();
        assert_eq!((r.operations_added, r.valuations_written), (2, 1));

        // Re-importing the same file: the transactions are recognized as duplicates.
        assert_eq!(s.operation_fingerprints(acc.id).unwrap().len(), 2);
        let r2 = s.commit_import(&commit).unwrap();
        assert_eq!(r2.operations_added, 0);
        assert!(s.previous_import_of("abc").unwrap().is_some());
        assert_eq!(
            s.suggest_import_account(Some("00040123"), None, None)
                .unwrap(),
            Some(acc.id)
        );
        assert_eq!(
            s.suggest_import_account(None, Some("Boursobank"), None)
                .unwrap(),
            Some(acc.id)
        );
        // Known contract type: only an account of that type fits.
        assert_eq!(
            s.suggest_import_account(None, Some("Boursobank"), Some(AccountKind::Pea))
                .unwrap(),
            None
        );
        assert_eq!(s.list_imports().unwrap().len(), 2);

        // A value edited by hand is no longer attached to the import.
        s.undo_import(r2.import_id).unwrap();
        assert!(s.list_valuations(acc.id).unwrap().is_empty());
        s.undo_import(r.import_id).unwrap();
        assert!(s.operation_fingerprints(acc.id).unwrap().is_empty());

        let r3 = s.commit_import(&commit).unwrap();
        s.set_valuation(acc.id, d("2026-11-30"), 12000, "manual")
            .unwrap();
        s.undo_import(r3.import_id).unwrap();
        assert_eq!(s.list_valuations(acc.id).unwrap()[0].value_cents, 12000);
        assert!(s.undo_import(999).is_err());
    }

    #[test]
    fn commit_can_create_the_account() {
        let s = Store::in_memory().unwrap();
        let parsed = import::parse(
            "valeurs.csv",
            "date;valeur\n31/10/2026;1 000,00\n".as_bytes(),
        )
        .unwrap();
        let commit = ImportCommit {
            file_name: "valeurs.csv".into(),
            file_hash: "h".into(),
            format: parsed.format.clone(),
            account_hint: None,
            account_id: None,
            new_account: Some(NewAccount {
                name: "Yomoni".into(),
                institution: "Yomoni".into(),
                kind: AccountKind::LifeInsurance,
            }),
            operations: vec![],
            valuations: vec![ValuationToWrite {
                date: d("2026-10-31"),
                value_cents: 100000,
                invested_cents: Some(90000),
            }],
            fingerprints: None,
        };
        let r = s.commit_import(&commit).unwrap();
        let v = s.list_valuations(r.account_id).unwrap();
        assert_eq!(
            (v[0].value_cents, v[0].invested_cents, v[0].source.as_str()),
            (100000, Some(90000), "import")
        );
    }

    #[test]
    fn suggestion_follows_contract_kind() {
        let s = Store::in_memory().unwrap();
        let new = |name: &str, kind| {
            s.create_account(&NewAccount {
                name: name.into(),
                institution: "Yomoni".into(),
                kind,
            })
            .unwrap()
            .id
        };
        let per = new("PER", AccountKind::Per);
        // A single Yomoni account: an assurance vie file must not go there.
        assert_eq!(
            s.suggest_import_account(None, Some("Yomoni"), Some(AccountKind::LifeInsurance))
                .unwrap(),
            None
        );
        assert_eq!(
            s.suggest_import_account(None, Some("Yomoni"), Some(AccountKind::Per))
                .unwrap(),
            Some(per)
        );
        let av = new("Assurance vie Immo", AccountKind::LifeInsurance);
        assert_eq!(
            s.suggest_import_account(None, Some("Yomoni"), Some(AccountKind::LifeInsurance))
                .unwrap(),
            Some(av)
        );
        assert_eq!(
            s.suggest_import_account(None, Some("Yomoni"), Some(AccountKind::Per))
                .unwrap(),
            Some(per)
        );
        // Unknown type and two accounts: let the user choose.
        assert_eq!(
            s.suggest_import_account(None, Some("Yomoni"), None)
                .unwrap(),
            None
        );
    }
}
