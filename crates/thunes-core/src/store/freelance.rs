//! Storage of self-employment activities and issued invoices, queue of
//! imported invoices to review, and the « Revenu d'indépendant » budget line
//! linked to the invoices.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::finance::profile::{Frequency, IncomeKind, IncomeLine};
use crate::freelance::pdf::InvoiceDraft;
use crate::freelance::{self, Activity, Invoice, Regime};

/// Imported invoices not yet validated: kept in the (encrypted) vault
/// to resume the review after the app is closed.
const INVOICE_QUEUE_KEY: &str = "invoice_queue";

/// Invoice read from a file and awaiting review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedInvoice {
    pub file: String,
    pub draft: InvoiceDraft,
}

impl QueuedInvoice {
    /// Same activity and same number; without a number, same file.
    fn key(&self) -> (i64, String) {
        let i = &self.draft.invoice;
        let n = i.number.trim().to_lowercase();
        (
            i.activity_id,
            if n.is_empty() {
                format!("?{}", self.file)
            } else {
                n
            },
        )
    }
}

/// Result of adding parsed invoices to the « à vérifier » (to review) queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InvoiceQueueAdd {
    pub queue: Vec<QueuedInvoice>,
    pub added: usize,
    pub already_queued: usize,
    /// Invoices already saved (same number): set aside unless requested.
    pub already_saved: Vec<QueuedInvoice>,
    /// Complete invoices saved directly, without going through review.
    pub saved: Vec<super::AutoSaved>,
}

const ACTIVITY_COLS: &str = "id, person_id, name, regime, artisan, liberatoire, vat_liable, quarterly, started_on, rate_override, expense_rate, archived, ended_on, siret, acre, madelin_health_cents, madelin_job_loss_cents";
const INVOICE_COLS: &str = "id, activity_id, number, client, issued_on, due_on, amount_ht_cents, vat_cents, paid_on, note, source";

fn opt_date(idx: usize, v: Option<String>) -> rusqlite::Result<Option<NaiveDate>> {
    v.map(|s| parse_date(idx, &s)).transpose()
}

fn activity_from_row(r: &Row<'_>) -> rusqlite::Result<Activity> {
    let regime: String = r.get(3)?;
    Ok(Activity {
        id: r.get(0)?,
        person_id: r.get(1)?,
        name: r.get(2)?,
        regime: Regime::parse(&regime).unwrap_or_default(),
        artisan: r.get(4)?,
        liberatoire: r.get(5)?,
        vat_liable: r.get(6)?,
        quarterly: r.get(7)?,
        started_on: opt_date(8, r.get(8)?)?,
        rate_override: r.get(9)?,
        expense_rate: r.get(10)?,
        archived: r.get(11)?,
        ended_on: opt_date(12, r.get(12)?)?,
        siret: r.get(13)?,
        acre: r.get(14)?,
        madelin_health_cents: r.get(15)?,
        madelin_job_loss_cents: r.get(16)?,
    })
}

fn invoice_from_row(r: &Row<'_>) -> rusqlite::Result<Invoice> {
    Ok(Invoice {
        id: r.get(0)?,
        activity_id: r.get(1)?,
        number: r.get(2)?,
        client: r.get(3)?,
        issued_on: Some(parse_date(4, &r.get::<_, String>(4)?)?),
        due_on: opt_date(5, r.get(5)?)?,
        amount_ht_cents: r.get(6)?,
        vat_cents: r.get(7)?,
        paid_on: opt_date(8, r.get(8)?)?,
        note: r.get(9)?,
        source: r.get(10)?,
    })
}

fn ymd(d: Option<NaiveDate>) -> Option<String> {
    d.map(|d| d.format("%Y-%m-%d").to_string())
}

impl Store {
    pub fn list_activities(&self) -> Result<Vec<Activity>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ACTIVITY_COLS} FROM freelance_activities ORDER BY archived, id"
        ))?;
        let rows = stmt.query_map([], activity_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_activity(&self, id: i64) -> Result<Activity> {
        self.conn
            .query_row(
                &format!("SELECT {ACTIVITY_COLS} FROM freelance_activities WHERE id = ?1"),
                [id],
                activity_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// Creates or updates an activity. On creation, the person's « Revenu
    /// d'indépendant » budget line is linked to the invoices.
    pub fn save_activity(&self, a: &Activity, today: NaiveDate) -> Result<i64> {
        a.validate()?;
        self.get_person(a.person_id)?;
        let siret: String = a.siret.split_whitespace().collect();
        let values = params![
            a.person_id,
            a.name.trim(),
            a.regime.as_str(),
            a.artisan,
            a.liberatoire,
            a.vat_liable,
            a.quarterly,
            ymd(a.started_on),
            a.rate_override,
            a.expense_rate,
            a.archived,
            ymd(a.ended_on),
            siret,
            a.acre,
            a.madelin_health_cents,
            a.madelin_job_loss_cents,
        ];
        let id = if a.id > 0 {
            let n = self.conn.execute(
                "UPDATE freelance_activities SET person_id = ?1, name = ?2, regime = ?3, artisan = ?4, liberatoire = ?5, vat_liable = ?6,
                    quarterly = ?7, started_on = ?8, rate_override = ?9, expense_rate = ?10, archived = ?11,
                    ended_on = ?12, siret = ?13, acre = ?14, madelin_health_cents = ?15, madelin_job_loss_cents = ?16 WHERE id = ?17",
                rusqlite::params_from_iter(values.iter().copied().chain(std::iter::once(&a.id as &dyn rusqlite::ToSql))),
            )?;
            if n == 0 {
                return Err(Error::NotFound);
            }
            a.id
        } else {
            self.conn.execute(
                "INSERT INTO freelance_activities (person_id, name, regime, artisan, liberatoire, vat_liable, quarterly, started_on, rate_override, expense_rate, archived, ended_on, siret, acre,
                    madelin_health_cents, madelin_job_loss_cents)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                values,
            )?;
            let id = self.conn.last_insert_rowid();
            let profile = self.finance_profile()?;
            if !profile
                .incomes
                .iter()
                .any(|l| l.person_id == Some(a.person_id) && l.from_invoices)
            {
                self.link_freelance_budget(a.person_id, true, today)?;
            }
            id
        };
        self.sync_freelance_budget(today)?;
        Ok(id)
    }

    /// Deletes an activity and its invoices.
    pub fn delete_activity(&self, id: i64, today: NaiveDate) -> Result<()> {
        self.conn
            .execute("DELETE FROM invoices WHERE activity_id = ?1", [id])?;
        self.conn
            .execute("DELETE FROM freelance_activities WHERE id = ?1", [id])?;
        self.sync_freelance_budget(today)
    }

    /// All invoices, oldest first.
    pub fn list_invoices(&self) -> Result<Vec<Invoice>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {INVOICE_COLS} FROM invoices ORDER BY issued_on, id"
        ))?;
        let rows = stmt.query_map([], invoice_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Invoice already saved with this number for this activity.
    pub fn find_invoice(&self, activity_id: i64, number: &str) -> Result<Option<Invoice>> {
        let n = number.trim();
        if n.is_empty() {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {INVOICE_COLS} FROM invoices WHERE activity_id = ?1 AND lower(number) = lower(?2)"),
                params![activity_id, n],
                invoice_from_row,
            )
            .optional()?)
    }

    /// Creates or updates an invoice; two invoices of the same activity cannot
    /// have the same number.
    pub fn save_invoice(&self, i: &Invoice, today: NaiveDate) -> Result<i64> {
        let id = self.write_invoice(i, today)?;
        self.sync_freelance_budget(today)?;
        Ok(id)
    }

    /// Writes the invoice without updating the budget (batch import).
    fn write_invoice(&self, i: &Invoice, today: NaiveDate) -> Result<i64> {
        i.validate(today)?;
        self.get_activity(i.activity_id)?;
        if let Some(e) = self.find_invoice(i.activity_id, &i.number)?
            && e.id != i.id
        {
            return Err(Error::Invalid(format!(
                "La facture n° {} existe déjà pour cette activité.",
                i.number.trim()
            )));
        }
        let values = params![
            i.activity_id,
            i.number.trim(),
            i.client.trim(),
            ymd(i.issued_on),
            ymd(i.due_on),
            i.amount_ht_cents,
            i.vat_cents,
            ymd(i.paid_on),
            i.note,
            if i.source.is_empty() {
                "saisie"
            } else {
                i.source.as_str()
            },
        ];
        let id = if i.id > 0 {
            let n = self.conn.execute(
                "UPDATE invoices SET activity_id = ?1, number = ?2, client = ?3, issued_on = ?4, due_on = ?5, amount_ht_cents = ?6,
                    vat_cents = ?7, paid_on = ?8, note = ?9, source = ?10 WHERE id = ?11",
                rusqlite::params_from_iter(values.iter().copied().chain(std::iter::once(&i.id as &dyn rusqlite::ToSql))),
            )?;
            if n == 0 {
                return Err(Error::NotFound);
            }
            i.id
        } else {
            self.conn.execute(
                "INSERT INTO invoices (activity_id, number, client, issued_on, due_on, amount_ht_cents, vat_cents, paid_on, note, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                values,
            )?;
            self.conn.last_insert_rowid()
        };
        Ok(id)
    }

    /// Marks an invoice as paid (or unpaid with `None`).
    pub fn set_invoice_paid(
        &self,
        id: i64,
        paid_on: Option<NaiveDate>,
        today: NaiveDate,
    ) -> Result<()> {
        if paid_on.is_some_and(|p| p > today) {
            return Err(Error::Invalid(
                "La date d'encaissement est dans le futur.".into(),
            ));
        }
        let n = self.conn.execute(
            "UPDATE invoices SET paid_on = ?1 WHERE id = ?2",
            params![ymd(paid_on), id],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        self.sync_freelance_budget(today)
    }

    pub fn delete_invoice(&self, id: i64, today: NaiveDate) -> Result<()> {
        self.conn
            .execute("DELETE FROM invoices WHERE id = ?1", [id])?;
        self.sync_freelance_budget(today)
    }

    /// Next suggested invoice number: follows the activity's last number
    /// (« 2026-014 » → « 2026-015 »), otherwise « YYYY-001 ».
    pub fn next_invoice_number(&self, activity_id: i64, today: NaiveDate) -> Result<String> {
        let last: Option<String> = self
            .conn
            .query_row(
                "SELECT number FROM invoices WHERE activity_id = ?1 AND number <> '' ORDER BY issued_on DESC, id DESC LIMIT 1",
                [activity_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(last
            .and_then(|n| increment(&n))
            .unwrap_or_else(|| format!("{}-001", chrono::Datelike::year(&today))))
    }

    pub fn invoice_queue(&self) -> Result<Vec<QueuedInvoice>> {
        Ok(self
            .get_setting(INVOICE_QUEUE_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    pub fn set_invoice_queue(&self, queue: &[QueuedInvoice]) -> Result<()> {
        if queue.is_empty() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [INVOICE_QUEUE_KEY])?;
            return Ok(());
        }
        self.set_setting(
            INVOICE_QUEUE_KEY,
            &serde_json::to_string(queue).map_err(|e| Error::Invalid(e.to_string()))?,
        )
    }

    /// Adds parsed invoices to the queue, without duplicates.
    pub fn enqueue_invoices(
        &self,
        items: Vec<QueuedInvoice>,
        include_saved: bool,
    ) -> Result<InvoiceQueueAdd> {
        self.import_invoices(items, include_saved, None)
    }

    /// Files parsed invoices: with `save_complete`, those whose number,
    /// client, date and amount are read and consistent are saved
    /// directly; the others go to the « à vérifier » queue. Without duplicates.
    pub fn import_invoices(
        &self,
        items: Vec<QueuedInvoice>,
        include_saved: bool,
        save_complete: Option<NaiveDate>,
    ) -> Result<InvoiceQueueAdd> {
        let mut queue = self.invoice_queue()?;
        let mut added: Vec<QueuedInvoice> = vec![];
        let mut already_queued = 0;
        let mut already_saved = vec![];
        let mut saved = vec![];
        for mut it in items {
            if queue
                .iter()
                .chain(added.iter())
                .any(|q| q.key() == it.key())
            {
                already_queued += 1;
                continue;
            }
            let i = &it.draft.invoice;
            if !include_saved && self.find_invoice(i.activity_id, &i.number)?.is_some() {
                already_saved.push(it);
                continue;
            }
            if let Some(today) = save_complete.filter(|_| !include_saved) {
                let activity = self.get_activity(i.activity_id).ok();
                if activity.is_some() && i.to_check(activity.as_ref(), today).is_empty() {
                    let id = self.write_invoice(i, today)?;
                    saved.push(super::AutoSaved {
                        id,
                        file: it.file,
                        key: i.number.trim().to_string(),
                        party: i.client.trim().to_string(),
                        amount_cents: i.amount_ht_cents,
                        missing: vec![],
                    });
                    continue;
                }
                let missing = i.missing_required();
                if !missing.is_empty() {
                    it.draft.notes.insert(
                        0,
                        format!(
                            "À vérifier : {} pas lu sur la facture.",
                            crate::salary::join_fr(&missing)
                        ),
                    );
                }
            }
            added.push(it);
        }
        if !saved.is_empty()
            && let Some(today) = save_complete
        {
            self.sync_freelance_budget(today)?;
        }
        added.sort_by_key(|a| a.draft.invoice.issued_on);
        saved.sort_by(|a, b| a.key.cmp(&b.key));
        let n = added.len();
        queue.extend(added);
        self.set_invoice_queue(&queue)?;
        Ok(InvoiceQueueAdd {
            queue,
            added: n,
            already_queued,
            already_saved,
            saved,
        })
    }

    /// Links a person's « Revenu d'indépendant » budget line to their
    /// invoices (creating it if needed), or removes that link.
    pub fn link_freelance_budget(
        &self,
        person_id: i64,
        linked: bool,
        today: NaiveDate,
    ) -> Result<()> {
        let mut profile = self.finance_profile()?;
        let person = self.get_person(person_id)?;
        let mut found = false;
        for l in profile
            .incomes
            .iter_mut()
            .filter(|l| l.person_id == Some(person_id) && l.kind == IncomeKind::SelfEmployed)
        {
            l.from_invoices = linked && !found;
            found = true;
        }
        if !found && linked {
            profile.incomes.push(IncomeLine {
                id: format!("independant-{person_id}"),
                person_id: Some(person_id),
                label: format!("Revenu d'indépendant de {}", person.name),
                kind: IncomeKind::SelfEmployed,
                amount_cents: 0,
                frequency: Frequency::Monthly,
                from_payslips: false,
                from_invoices: true,
            });
        }
        self.save_finance_profile(&profile)?;
        self.sync_freelance_budget(today)
    }

    /// Recomputes the budget lines linked to invoices: average monthly net
    /// (after URSSAF and versement libératoire) over the last 12 months.
    pub fn sync_freelance_budget(&self, today: NaiveDate) -> Result<()> {
        let mut profile = self.finance_profile()?;
        if !profile.incomes.iter().any(|l| l.from_invoices) {
            return Ok(());
        }
        let acts = self.list_activities()?;
        let invoices = self.list_invoices()?;
        let mut changed = false;
        for l in profile.incomes.iter_mut().filter(|l| l.from_invoices) {
            let Some(pid) = l.person_id else { continue };
            if let Some(m) = freelance::linked_monthly(&acts, &invoices, pid, today)
                && (l.amount_cents != m || l.frequency != Frequency::Monthly)
            {
                l.amount_cents = m;
                l.frequency = Frequency::Monthly;
                changed = true;
            }
        }
        if changed {
            self.save_finance_profile(&profile)?;
        }
        Ok(())
    }
}

/// « 2026-014 » → « 2026-015 », « F42 » → « F43 »: increments the last
/// number, keeping its leading zeros.
fn increment(n: &str) -> Option<String> {
    let end = n.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = n[..end]
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |i| i + 1);
    let digits = &n[start..end];
    let next = digits.parse::<u64>().ok()? + 1;
    Some(format!(
        "{}{:0width$}{}",
        &n[..start],
        next,
        &n[end..],
        width = digits.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn activity(person_id: i64) -> Activity {
        Activity {
            id: 0,
            person_id,
            name: "Graphisme".into(),
            regime: Regime::MicroBnc,
            artisan: false,
            liberatoire: false,
            vat_liable: false,
            quarterly: false,
            started_on: Some(d("2025-01-01")),
            rate_override: None,
            expense_rate: None,
            archived: false,
            ..Default::default()
        }
    }

    #[test]
    fn numbering() {
        assert_eq!(increment("2026-014").as_deref(), Some("2026-015"));
        assert_eq!(increment("F099").as_deref(), Some("F100"));
        assert_eq!(increment("FA-9-B").as_deref(), Some("FA-10-B"));
        assert_eq!(increment("ABC"), None);
    }

    #[test]
    fn activity_invoices_and_linked_budget() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let id = s.save_activity(&activity(me), today).unwrap();
        // budget line created and linked
        let incomes = s.finance_profile().unwrap().incomes;
        assert_eq!(incomes.len(), 1);
        assert!(incomes[0].from_invoices && incomes[0].kind == IncomeKind::SelfEmployed);
        assert_eq!(s.next_invoice_number(id, today).unwrap(), "2026-001");
        let mut inv = Invoice {
            activity_id: id,
            number: "2026-001".into(),
            client: "ACME".into(),
            issued_on: Some(d("2026-03-01")),
            amount_ht_cents: 1_000_00,
            ..Default::default()
        };
        let iid = s.save_invoice(&inv, today).unwrap();
        assert_eq!(s.next_invoice_number(id, today).unwrap(), "2026-002");
        // not paid yet: the budget has nothing to track
        assert_eq!(s.finance_profile().unwrap().incomes[0].amount_cents, 0);
        s.set_invoice_paid(iid, Some(d("2026-03-20")), today)
            .unwrap();
        // €1,000 - 25.8 % over 2 months (activity from 2025: average from the month of the first receipt)
        let line = s.finance_profile().unwrap().incomes[0].amount_cents;
        assert!(line > 0);
        // same number rejected
        inv.id = 0;
        assert!(s.save_invoice(&inv, today).is_err());
        // read back as is
        let all = s.list_invoices().unwrap();
        assert_eq!(all[0].paid_on, Some(d("2026-03-20")));
        assert_eq!(s.list_activities().unwrap()[0].regime, Regime::MicroBnc);
        // deleting the activity: invoices deleted too
        s.delete_activity(id, today).unwrap();
        assert!(s.list_invoices().unwrap().is_empty());
    }

    #[test]
    fn invoice_review_queue() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let id = s.save_activity(&activity(me), today).unwrap();
        let q = |n: &str, f: &str| QueuedInvoice {
            file: f.into(),
            draft: InvoiceDraft {
                invoice: Invoice {
                    activity_id: id,
                    number: n.into(),
                    issued_on: Some(d("2026-02-01")),
                    amount_ht_cents: 100_00,
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        s.save_invoice(&q("F1", "a").draft.invoice, today).unwrap();
        let r = s
            .enqueue_invoices(vec![q("F1", "a"), q("F2", "b"), q("", "c")], false)
            .unwrap();
        assert_eq!(
            (r.added, r.already_queued, r.already_saved.len()),
            (2, 0, 1)
        );
        let r = s.enqueue_invoices(vec![q("f2", "b2")], false).unwrap();
        assert_eq!(r.already_queued, 1);
        assert_eq!(s.invoice_queue().unwrap().len(), 2);
        s.set_invoice_queue(&[]).unwrap();
        assert!(s.invoice_queue().unwrap().is_empty());
    }

    #[test]
    fn import_saves_complete_invoices() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let id = s.save_activity(&activity(me), today).unwrap();
        let q = |n: &str, client: &str, vat: i64| QueuedInvoice {
            file: format!("{n}.pdf"),
            draft: InvoiceDraft {
                invoice: Invoice {
                    activity_id: id,
                    number: n.into(),
                    client: client.into(),
                    issued_on: Some(d("2026-01-10")),
                    amount_ht_cents: 1_000_00,
                    vat_cents: vat,
                    source: "pdf".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        };
        // F1 complete (past due date, unpaid: just a reminder, not an error);
        // F2 without client; F3 with VAT under the franchise (VAT-exempt) scheme: to review.
        let r = s
            .import_invoices(
                vec![q("F1", "Acme", 0), q("F2", "", 0), q("F3", "Acme", 200_00)],
                false,
                Some(today),
            )
            .unwrap();
        assert_eq!(r.saved.len(), 1);
        assert_eq!(
            (r.saved[0].key.as_str(), r.saved[0].amount_cents),
            ("F1", 1_000_00)
        );
        assert_eq!(r.added, 2);
        assert!(
            r.queue
                .iter()
                .find(|x| x.draft.invoice.number == "F2")
                .unwrap()
                .draft
                .notes[0]
                .contains("le client")
        );
        assert_eq!(s.list_invoices().unwrap().len(), 1);
        // Reimport: F1 is a duplicate, F2 and F3 already pending
        let r = s
            .import_invoices(
                vec![q("F1", "Acme", 0), q("F2", "", 0), q("F3", "Acme", 200_00)],
                false,
                Some(today),
            )
            .unwrap();
        assert_eq!(
            (r.saved.len(), r.already_saved.len(), r.already_queued),
            (0, 1, 2)
        );
    }
}
