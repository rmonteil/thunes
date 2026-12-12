//! Storage of payslips and employee savings, and updating of the
//! budget's "Salaire" (salary) lines linked to payslips.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::salary::pdf::PayslipDraft;
use crate::salary::{self, ExtraKind, PayExtra, Payslip, TaxNotice};

const TAX_NOTICE_KEY: &str = "tax_notice";
/// Imported payslips not yet validated: kept in the (encrypted) vault to
/// resume the review after the application is closed.
const PAYSLIP_QUEUE_KEY: &str = "payslip_queue";

/// Payslip read from a file and awaiting review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedPayslip {
    /// File name (and rank of the payslip when a PDF contains several).
    pub file: String,
    pub draft: PayslipDraft,
}

impl QueuedPayslip {
    /// Same person, same month, same employer; with no month read, same file.
    fn key(&self) -> (i64, String, String) {
        let p = &self.draft.payslip;
        let month = if p.month.is_empty() {
            format!("?{}", self.file)
        } else {
            p.month.clone()
        };
        (p.person_id, month, p.employer.trim().to_lowercase())
    }
}

/// Result of adding read payslips to the "à vérifier" (to review) queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QueueAdd {
    /// Full queue after the addition, in review order.
    pub queue: Vec<QueuedPayslip>,
    pub added: usize,
    /// Already in the queue: the pending version (possibly already corrected) is kept.
    pub already_queued: usize,
    /// Payslips already saved for this month: not put back in the queue, unless
    /// explicitly requested (they would replace the corrected amounts).
    pub already_saved: Vec<QueuedPayslip>,
    /// Complete payslips saved directly, without going through review.
    pub saved: Vec<AutoSaved>,
}

/// Imported document saved directly (all its required fields read
/// and consistent): shown in the end-of-import summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AutoSaved {
    pub id: i64,
    pub file: String,
    /// Payslip month, invoice number.
    pub key: String,
    /// Employer, client.
    pub party: String,
    /// Net paid, amount excluding tax.
    pub amount_cents: i64,
    /// Missing optional details, to be completed later.
    pub missing: Vec<String>,
}

const PAYSLIP_COLS: &str = "id, person_id, month, employer, gross_cents, net_before_tax_cents, net_taxable_cents,
    tax_cents, tax_rate, net_paid_cents, bonus_cents, health_cents, provident_cents, meal_employee_cents,
    meal_employer_cents, employer_cost_cents, note, source";

fn payslip_from_row(r: &Row<'_>) -> rusqlite::Result<Payslip> {
    Ok(Payslip {
        id: r.get(0)?,
        person_id: r.get(1)?,
        month: r.get(2)?,
        employer: r.get(3)?,
        gross_cents: r.get(4)?,
        net_before_tax_cents: r.get(5)?,
        net_taxable_cents: r.get(6)?,
        tax_cents: r.get(7)?,
        tax_rate: r.get(8)?,
        net_paid_cents: r.get(9)?,
        bonus_cents: r.get(10)?,
        health_cents: r.get(11)?,
        provident_cents: r.get(12)?,
        meal_employee_cents: r.get(13)?,
        meal_employer_cents: r.get(14)?,
        employer_cost_cents: r.get(15)?,
        note: r.get(16)?,
        source: r.get(17)?,
    })
}

impl Store {
    /// Figures from the avis d'impôt (tax notice) entered by the user.
    pub fn tax_notice(&self) -> Result<Option<TaxNotice>> {
        Ok(self
            .get_setting(TAX_NOTICE_KEY)?
            .and_then(|v| serde_json::from_str::<TaxNotice>(&v).ok())
            .filter(|n| !n.is_empty()))
    }

    pub fn set_tax_notice(&self, notice: &TaxNotice) -> Result<()> {
        if let Some(p) = notice.parts
            && !(1.0..=20.0).contains(&p)
        {
            return Err(Error::Invalid(
                "Nombre de parts invalide : entre 1 et 20.".into(),
            ));
        }
        if let Some(r) = notice.withholding_rate
            && !(0.0..=0.5).contains(&r)
        {
            return Err(Error::Invalid(
                "Taux de prélèvement invalide : entre 0 et 50 %.".into(),
            ));
        }
        let v = serde_json::to_string(notice).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(TAX_NOTICE_KEY, &v)
    }

    /// Imported payslips waiting to be reviewed.
    pub fn payslip_queue(&self) -> Result<Vec<QueuedPayslip>> {
        Ok(self
            .get_setting(PAYSLIP_QUEUE_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// Replaces the queue (payslip validated or ignored, correction in progress).
    pub fn set_payslip_queue(&self, queue: &[QueuedPayslip]) -> Result<()> {
        if queue.is_empty() {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", [PAYSLIP_QUEUE_KEY])?;
            return Ok(());
        }
        self.set_setting(
            PAYSLIP_QUEUE_KEY,
            &serde_json::to_string(queue).map_err(|e| Error::Invalid(e.to_string()))?,
        )
    }

    /// Adds read payslips to the queue, without duplicates: a payslip already
    /// pending keeps its version (and its corrections); an already saved
    /// payslip is only taken again if `include_saved`.
    pub fn enqueue_payslips(
        &self,
        items: Vec<QueuedPayslip>,
        include_saved: bool,
    ) -> Result<QueueAdd> {
        self.import_payslips(items, include_saved, None)
    }

    /// Files read payslips: with `save_complete`, those whose required fields
    /// are all read and consistent are saved directly; the
    /// others (and all those we are asked to review) go to the "à
    /// vérifier" queue, with the reason at the top of their notes. No duplicates.
    pub fn import_payslips(
        &self,
        items: Vec<QueuedPayslip>,
        include_saved: bool,
        save_complete: Option<NaiveDate>,
    ) -> Result<QueueAdd> {
        let mut queue = self.payslip_queue()?;
        let mut added = vec![];
        let mut already_queued = 0;
        let mut already_saved = vec![];
        let mut saved = vec![];
        // Payslip assigned by default to "Moi" (me) while another person already
        // has payslips: have it confirmed.
        let me = self.me()?;
        let others_paid = self.list_payslips()?.iter().any(|p| p.person_id != me);
        for mut it in items {
            if queue
                .iter()
                .chain(added.iter())
                .any(|q: &QueuedPayslip| q.key() == it.key())
            {
                already_queued += 1;
                continue;
            }
            let p = &it.draft.payslip;
            if !include_saved
                && !p.month.is_empty()
                && self
                    .find_payslip(p.person_id, &p.month, &p.employer)?
                    .is_some()
            {
                already_saved.push(it);
                continue;
            }
            if let Some(today) = save_complete.filter(|_| !include_saved) {
                let mut why = p.to_check(today);
                if others_paid && !it.draft.person_guessed && p.person_id == me {
                    why.push("Nom du salarié pas reconnu : vérifie à qui est ce bulletin.".into());
                }
                if why.is_empty() {
                    let id = self.write_payslip(p, today)?;
                    saved.push(AutoSaved {
                        id,
                        file: it.file,
                        key: p.month.clone(),
                        party: p.employer.trim().to_string(),
                        amount_cents: p.net_paid_cents,
                        missing: p.missing_details().into_iter().map(String::from).collect(),
                    });
                    continue;
                }
                // The reason first; consistency checks are already shown live.
                let missing = p.missing_required();
                if !missing.is_empty() {
                    it.draft.notes.insert(
                        0,
                        format!(
                            "À vérifier : {} pas lu sur le bulletin.",
                            salary::join_fr(&missing)
                        ),
                    );
                }
                if why.iter().any(|w| w.starts_with("Nom du salarié")) {
                    it.draft.notes.insert(
                        0,
                        "À vérifier : nom du salarié pas reconnu, choisis à qui est ce bulletin."
                            .into(),
                    );
                }
            }
            added.push(it);
        }
        if !saved.is_empty()
            && let Some(today) = save_complete
        {
            self.sync_salary_budget(today)?;
        }
        added.sort_by(|a, b| a.draft.payslip.month.cmp(&b.draft.payslip.month));
        saved.sort_by(|a, b| a.key.cmp(&b.key));
        let n = added.len();
        queue.extend(added);
        self.set_payslip_queue(&queue)?;
        Ok(QueueAdd {
            queue,
            added: n,
            already_queued,
            already_saved,
            saved,
        })
    }

    /// All payslips, from oldest to most recent.
    pub fn list_payslips(&self) -> Result<Vec<Payslip>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {PAYSLIP_COLS} FROM payslips ORDER BY month, person_id, id"
        ))?;
        let rows = stmt.query_map([], payslip_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Payslip already saved for the same person, the same month and the same employer.
    pub fn find_payslip(
        &self,
        person_id: i64,
        month: &str,
        employer: &str,
    ) -> Result<Option<Payslip>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {PAYSLIP_COLS} FROM payslips WHERE person_id = ?1 AND month = ?2 AND employer = ?3"),
                params![person_id, month, employer.trim()],
                payslip_from_row,
            )
            .optional()?)
    }

    /// Creates or updates a payslip (a payslip for the same month and the same
    /// employer is replaced); returns its identifier.
    pub fn save_payslip(&self, p: &Payslip, today: NaiveDate) -> Result<i64> {
        let id = self.write_payslip(p, today)?;
        self.sync_salary_budget(today)?;
        Ok(id)
    }

    /// Writes the payslip without updating the budget (batch import).
    fn write_payslip(&self, p: &Payslip, today: NaiveDate) -> Result<i64> {
        p.validate(today)?;
        self.get_person(p.person_id)?;
        let employer = p.employer.trim();
        let existing = self
            .find_payslip(p.person_id, &p.month, employer)?
            .map(|x| x.id);
        let id = if p.id > 0 { Some(p.id) } else { existing };
        if let (Some(e), Some(i)) = (existing, id)
            && e != i
        {
            return Err(Error::Invalid(format!(
                "un bulletin de {} existe déjà pour ce mois et cet employeur",
                p.month
            )));
        }
        let values = params![
            p.person_id,
            p.month,
            employer,
            p.gross_cents,
            p.net_before_tax_cents,
            p.net_taxable_cents,
            p.tax_cents,
            p.tax_rate,
            p.net_paid_cents,
            p.bonus_cents,
            p.health_cents,
            p.provident_cents,
            p.meal_employee_cents,
            p.meal_employer_cents,
            p.employer_cost_cents,
            p.note,
            if p.source.is_empty() {
                "saisie"
            } else {
                p.source.as_str()
            },
        ];
        let id = match id {
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE payslips SET person_id = ?1, month = ?2, employer = ?3, gross_cents = ?4, net_before_tax_cents = ?5,
                        net_taxable_cents = ?6, tax_cents = ?7, tax_rate = ?8, net_paid_cents = ?9, bonus_cents = ?10,
                        health_cents = ?11, provident_cents = ?12, meal_employee_cents = ?13, meal_employer_cents = ?14,
                        employer_cost_cents = ?15, note = ?16, source = ?17 WHERE id = ?18",
                    rusqlite::params_from_iter(values.iter().copied().chain(std::iter::once(&id as &dyn rusqlite::ToSql))),
                )?;
                if n == 0 {
                    return Err(Error::NotFound);
                }
                id
            }
            None => {
                self.conn.execute(
                    "INSERT INTO payslips (person_id, month, employer, gross_cents, net_before_tax_cents, net_taxable_cents,
                        tax_cents, tax_rate, net_paid_cents, bonus_cents, health_cents, provident_cents, meal_employee_cents,
                        meal_employer_cents, employer_cost_cents, note, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                    values,
                )?;
                self.conn.last_insert_rowid()
            }
        };
        Ok(id)
    }

    pub fn delete_payslip(&self, id: i64, today: NaiveDate) -> Result<()> {
        self.conn
            .execute("DELETE FROM payslips WHERE id = ?1", [id])?;
        self.sync_salary_budget(today)
    }

    pub fn list_pay_extras(&self) -> Result<Vec<PayExtra>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, person_id, date, kind, amount_cents, placed, label, to_per FROM pay_extras ORDER BY date, id")?;
        let rows = stmt.query_map([], |r| {
            let kind: String = r.get(3)?;
            Ok(PayExtra {
                id: r.get(0)?,
                person_id: r.get(1)?,
                date: parse_date(2, &r.get::<_, String>(2)?)?,
                kind: ExtraKind::parse(&kind).unwrap_or(ExtraKind::Bonus),
                amount_cents: r.get(4)?,
                placed: r.get(5)?,
                to_per: r.get(7)?,
                label: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn save_pay_extra(&self, e: &PayExtra, today: NaiveDate) -> Result<i64> {
        e.validate(today)?;
        self.get_person(e.person_id)?;
        let date = e.date.format("%Y-%m-%d").to_string();
        if e.id > 0 {
            let n = self.conn.execute(
                "UPDATE pay_extras SET person_id = ?1, date = ?2, kind = ?3, amount_cents = ?4, placed = ?5, label = ?6, to_per = ?8 WHERE id = ?7",
                params![e.person_id, date, e.kind.as_str(), e.amount_cents, e.placed, e.label, e.id, e.to_per],
            )?;
            if n == 0 {
                return Err(Error::NotFound);
            }
            return Ok(e.id);
        }
        self.conn.execute(
            "INSERT INTO pay_extras (person_id, date, kind, amount_cents, placed, label, to_per) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![e.person_id, date, e.kind.as_str(), e.amount_cents, e.placed, e.label, e.to_per],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn delete_pay_extra(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM pay_extras WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Links a person's budget "Salaire" line to their payslips (creating it
    /// if needed), or removes that link.
    pub fn link_salary_budget(&self, person_id: i64, linked: bool, today: NaiveDate) -> Result<()> {
        use crate::finance::profile::{Frequency, IncomeKind, IncomeLine};
        let mut profile = self.finance_profile()?;
        let person = self.get_person(person_id)?;
        let mut found = false;
        for l in profile
            .incomes
            .iter_mut()
            .filter(|l| l.person_id == Some(person_id) && l.kind == IncomeKind::Salary)
        {
            // Only one line follows the payslips: the others stay manual.
            l.from_payslips = linked && !found;
            found = true;
        }
        if !found && linked {
            profile.incomes.push(IncomeLine {
                id: format!("salaire-{person_id}"),
                person_id: Some(person_id),
                label: format!("Salaire de {}", person.name),
                kind: IncomeKind::Salary,
                amount_cents: 0,
                frequency: Frequency::Monthly,
                from_payslips: true,
                from_invoices: false,
            });
        }
        self.save_finance_profile(&profile)?;
        self.sync_salary_budget(today)
    }

    /// Recomputes the amount of the budget's "Salaire" lines linked to
    /// payslips: average monthly net paid over the last 12 months.
    pub fn sync_salary_budget(&self, today: NaiveDate) -> Result<()> {
        let mut profile = self.finance_profile()?;
        if !profile.incomes.iter().any(|l| l.from_payslips) {
            return Ok(());
        }
        let slips = self.list_payslips()?;
        let mut changed = false;
        for l in profile.incomes.iter_mut().filter(|l| l.from_payslips) {
            let Some(pid) = l.person_id else { continue };
            if let Some(m) = salary::linked_monthly(&slips, pid, today)
                && (l.amount_cents != m
                    || l.frequency != crate::finance::profile::Frequency::Monthly)
            {
                l.amount_cents = m;
                l.frequency = crate::finance::profile::Frequency::Monthly;
                changed = true;
            }
        }
        if changed {
            self.save_finance_profile(&profile)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::profile::{Frequency, IncomeKind, IncomeLine};
    use crate::people::{NewPerson, Relation};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn payslips_and_linked_budget() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let mut profile = s.finance_profile().unwrap();
        profile.incomes.push(IncomeLine {
            id: "sal".into(),
            person_id: Some(me),
            label: "Salaire".into(),
            kind: IncomeKind::Salary,
            amount_cents: 2_000_00,
            frequency: Frequency::Monthly,
            from_payslips: true,
            from_invoices: false,
        });
        s.save_finance_profile(&profile).unwrap();
        let mut p = Payslip {
            person_id: me,
            month: "2026-02".into(),
            employer: "ACME".into(),
            net_paid_cents: 2_800_00,
            ..Default::default()
        };
        let id = s.save_payslip(&p, today).unwrap();
        p.month = "2026-03".into();
        p.net_paid_cents = 3_000_00;
        s.save_payslip(&p, today).unwrap();
        assert_eq!(s.list_payslips().unwrap().len(), 2);
        // the budget line follows the payslips' average
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            2_900_00
        );
        // same month, same employer: replaced, not duplicated
        p.net_paid_cents = 3_100_00;
        s.save_payslip(&p, today).unwrap();
        assert_eq!(s.list_payslips().unwrap().len(), 2);
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            2_950_00
        );
        // moving a payslip to a month already taken is refused
        let mut first = s.list_payslips().unwrap()[0].clone();
        assert_eq!(first.id, id);
        first.month = "2026-03".into();
        assert!(s.save_payslip(&first, today).is_err());
        s.delete_payslip(id, today).unwrap();
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            3_100_00
        );
        // unlink, then relink: the existing line is reused, not duplicated
        s.link_salary_budget(me, false, today).unwrap();
        assert!(!s.finance_profile().unwrap().incomes[0].from_payslips);
        s.link_salary_budget(me, true, today).unwrap();
        let incomes = s.finance_profile().unwrap().incomes;
        assert_eq!(incomes.len(), 1);
        assert!(incomes[0].from_payslips);
        // future refused
        p.month = "2026-06".into();
        assert!(s.save_payslip(&p, today).is_err());
    }

    #[test]
    fn review_queue_persists_without_duplicates() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let item = |month: &str, file: &str| QueuedPayslip {
            file: file.into(),
            draft: PayslipDraft {
                payslip: Payslip {
                    person_id: me,
                    month: month.into(),
                    employer: "ACME".into(),
                    net_paid_cents: 2_000_00,
                    ..Default::default()
                },
                evidence: Default::default(),
                notes: vec![],
                person_guessed: false,
                ocr: true,
                found: 3,
            },
        };
        assert!(s.payslip_queue().unwrap().is_empty());
        s.save_payslip(&item("2026-01", "a").draft.payslip, today)
            .unwrap();
        let r = s
            .enqueue_payslips(
                vec![
                    item("2026-03", "c"),
                    item("2026-01", "a"),
                    item("2026-02", "b"),
                ],
                false,
            )
            .unwrap();
        assert_eq!(
            (r.added, r.already_queued, r.already_saved.len()),
            (2, 0, 1)
        );
        // sorted by month, and found again after "closing"
        let q = s.payslip_queue().unwrap();
        assert_eq!(
            q.iter().map(|x| x.file.as_str()).collect::<Vec<_>>(),
            ["b", "c"]
        );
        // correction in progress kept; a re-import neither overwrites it nor duplicates anything
        let mut q2 = q.clone();
        q2[0].draft.payslip.net_paid_cents = 2_100_00;
        s.set_payslip_queue(&q2).unwrap();
        let r = s
            .enqueue_payslips(
                vec![
                    item("2026-02", "b"),
                    item("2026-03", "c"),
                    item("", "illisible"),
                ],
                false,
            )
            .unwrap();
        assert_eq!((r.added, r.already_queued), (1, 2));
        assert_eq!(r.queue[0].draft.payslip.net_paid_cents, 2_100_00);
        // an already saved payslip is only taken again on request
        let r = s
            .enqueue_payslips(vec![item("2026-01", "a")], true)
            .unwrap();
        assert_eq!(r.added, 1);
        s.set_payslip_queue(&[]).unwrap();
        assert!(s.payslip_queue().unwrap().is_empty());
    }

    #[test]
    fn import_saves_complete_payslips() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let full = |month: &str| Payslip {
            person_id: me,
            month: month.into(),
            employer: "ACME".into(),
            source: "pdf".into(),
            gross_cents: Some(3_000_00),
            net_before_tax_cents: Some(2_350_00),
            net_taxable_cents: Some(2_450_00),
            tax_cents: Some(100_00),
            tax_rate: Some(0.041),
            net_paid_cents: 2_250_00,
            health_cents: Some(40_00),
            employer_cost_cents: Some(4_200_00),
            ..Default::default()
        };
        let item = |p: Payslip, file: &str| QueuedPayslip {
            file: file.into(),
            draft: PayslipDraft {
                payslip: p,
                evidence: Default::default(),
                notes: vec![],
                person_guessed: true,
                ocr: true,
                found: 5,
            },
        };
        // Complete; complete without mutuelle/health insurance (optional); without tax (required
        // since 2019); 2015 without tax or net before tax (they did not exist);
        // inconsistent (net paid ≠ net before tax − tax).
        let no_health = Payslip {
            health_cents: None,
            ..full("2026-02")
        };
        let no_tax = Payslip {
            tax_cents: None,
            tax_rate: None,
            ..full("2026-03")
        };
        let old = Payslip {
            month: "2015-06".into(),
            net_before_tax_cents: None,
            tax_cents: None,
            tax_rate: None,
            net_paid_cents: 2_350_00,
            health_cents: None,
            employer_cost_cents: None,
            ..full("2015-06")
        };
        let odd = Payslip {
            net_paid_cents: 1_900_00,
            ..full("2025-12")
        };
        let r = s
            .import_payslips(
                vec![
                    item(full("2026-01"), "a"),
                    item(no_health, "b"),
                    item(no_tax, "c"),
                    item(old, "d"),
                    item(odd, "e"),
                ],
                false,
                Some(today),
            )
            .unwrap();
        assert_eq!(
            r.saved.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(),
            ["2015-06", "2026-01", "2026-02"]
        );
        assert_eq!(r.saved[2].missing, ["la mutuelle"]);
        assert!(
            r.saved[0].missing.is_empty(),
            "pas de mutuelle obligatoire ni de coût employeur en 2015"
        );
        assert_eq!(
            r.queue.iter().map(|x| x.file.as_str()).collect::<Vec<_>>(),
            ["e", "c"]
        );
        assert!(r.queue[1].draft.notes[0].contains("l'impôt prélevé à la source"));
        assert_eq!(s.list_payslips().unwrap().len(), 3);
        // The budget follows payslips saved in one go (a single update)
        // and a re-import duplicates nothing.
        let r = s
            .import_payslips(vec![item(full("2026-01"), "a")], false, Some(today))
            .unwrap();
        assert_eq!((r.saved.len(), r.already_saved.len()), (0, 1));
        // "Les vérifier quand même" (review them anyway): never saved without review.
        let r = s
            .import_payslips(vec![item(full("2026-01"), "a")], true, Some(today))
            .unwrap();
        assert_eq!((r.saved.len(), r.added), (0, 1));
    }

    #[test]
    fn import_asks_to_confirm_the_person() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let lea = s
            .create_person(&crate::people::NewPerson {
                name: "Léa".into(),
                relation: crate::people::Relation::Spouse,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            })
            .unwrap();
        let p = |person_id: i64, month: &str| Payslip {
            person_id,
            month: month.into(),
            employer: "ACME".into(),
            gross_cents: Some(3_000_00),
            net_before_tax_cents: Some(2_350_00),
            net_taxable_cents: Some(2_450_00),
            tax_cents: Some(0),
            net_paid_cents: 2_350_00,
            ..Default::default()
        };
        s.save_payslip(&p(lea.id, "2026-01"), today).unwrap();
        let item = QueuedPayslip {
            file: "x".into(),
            draft: PayslipDraft {
                payslip: p(me, "2026-02"),
                evidence: Default::default(),
                notes: vec![],
                person_guessed: false,
                ocr: false,
                found: 5,
            },
        };
        let r = s.import_payslips(vec![item], false, Some(today)).unwrap();
        assert!(r.saved.is_empty());
        assert!(r.queue[0].draft.notes[0].contains("nom du salarié"));
    }

    #[test]
    fn employee_savings() {
        let s = Store::in_memory().unwrap();
        let lea = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Spouse,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            })
            .unwrap();
        let e = PayExtra {
            id: 0,
            person_id: lea.id,
            date: d("2026-05-02"),
            kind: ExtraKind::ProfitSharing,
            amount_cents: 1_500_00,
            placed: true,
            to_per: false,
            label: "Intéressement 2025".into(),
        };
        let id = s.save_pay_extra(&e, d("2026-06-01")).unwrap();
        let all = s.list_pay_extras().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].kind, ExtraKind::ProfitSharing);
        assert!(all[0].placed);
        s.save_pay_extra(
            &PayExtra {
                id,
                amount_cents: 1_600_00,
                ..e.clone()
            },
            d("2026-06-01"),
        )
        .unwrap();
        assert_eq!(s.list_pay_extras().unwrap()[0].amount_cents, 1_600_00);
        s.delete_pay_extra(id).unwrap();
        assert!(s.list_pay_extras().unwrap().is_empty());
    }
}
