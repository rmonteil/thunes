//! Stockage des bulletins de paie et de l'épargne salariale, et mise à jour des
//! lignes « Salaire » du budget reliées aux bulletins.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::salary::pdf::PayslipDraft;
use crate::salary::{self, ExtraKind, PayExtra, Payslip, TaxNotice};

const TAX_NOTICE_KEY: &str = "tax_notice";
/// Bulletins importés pas encore validés : gardés dans le coffre (chiffré) pour
/// reprendre la vérification après une fermeture de l'application.
const PAYSLIP_QUEUE_KEY: &str = "payslip_queue";

/// Bulletin lu dans un fichier et en attente de vérification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedPayslip {
    /// Nom du fichier (et rang du bulletin quand un PDF en contient plusieurs).
    pub file: String,
    pub draft: PayslipDraft,
}

impl QueuedPayslip {
    /// Même personne, même mois, même employeur ; sans mois lu, même fichier.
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

/// Résultat de l'ajout de bulletins lus à la file « à vérifier ».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QueueAdd {
    /// File complète après l'ajout, dans l'ordre de vérification.
    pub queue: Vec<QueuedPayslip>,
    pub added: usize,
    /// Déjà dans la file : la version en attente (peut-être déjà corrigée) est gardée.
    pub already_queued: usize,
    /// Bulletins déjà enregistrés pour ce mois : pas remis dans la file, sauf
    /// demande explicite (ils remplaceraient les montants corrigés).
    pub already_saved: Vec<QueuedPayslip>,
    /// Bulletins complets enregistrés directement, sans passer par la vérification.
    pub saved: Vec<AutoSaved>,
}

/// Document importé enregistré directement (tous ses champs indispensables lus
/// et cohérents) : montré dans le récapitulatif de fin d'import.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AutoSaved {
    pub id: i64,
    pub file: String,
    /// Mois du bulletin, numéro de la facture.
    pub key: String,
    /// Employeur, client.
    pub party: String,
    /// Net payé, montant hors taxes.
    pub amount_cents: i64,
    /// Détails facultatifs absents, à compléter plus tard.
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
    /// Chiffres de l'avis d'impôt saisis par l'utilisateur.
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

    /// Bulletins importés qui attendent d'être vérifiés.
    pub fn payslip_queue(&self) -> Result<Vec<QueuedPayslip>> {
        Ok(self
            .get_setting(PAYSLIP_QUEUE_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// Remplace la file (bulletin validé ou ignoré, correction en cours).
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

    /// Ajoute des bulletins lus à la file, sans doublon : un bulletin déjà en
    /// attente garde sa version (et ses corrections) ; un bulletin déjà
    /// enregistré n'est repris que si `include_saved`.
    pub fn enqueue_payslips(
        &self,
        items: Vec<QueuedPayslip>,
        include_saved: bool,
    ) -> Result<QueueAdd> {
        self.import_payslips(items, include_saved, None)
    }

    /// Range des bulletins lus : avec `save_complete`, ceux dont tous les champs
    /// indispensables sont lus et cohérents sont enregistrés directement ; les
    /// autres (et tous ceux qu'on demande à revoir) vont dans la file « à
    /// vérifier », avec la raison en tête de leurs notes. Sans doublon.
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
        // Bulletin attribué par défaut à « Moi » alors qu'une autre personne a
        // déjà des bulletins : on le fait confirmer.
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
                // La raison d'abord ; les contrôles de cohérence s'affichent déjà en direct.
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

    /// Tous les bulletins, du plus ancien au plus récent.
    pub fn list_payslips(&self) -> Result<Vec<Payslip>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {PAYSLIP_COLS} FROM payslips ORDER BY month, person_id, id"
        ))?;
        let rows = stmt.query_map([], payslip_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Bulletin déjà enregistré pour la même personne, le même mois et le même employeur.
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

    /// Crée ou met à jour un bulletin (un bulletin du même mois et du même
    /// employeur est remplacé) ; renvoie son identifiant.
    pub fn save_payslip(&self, p: &Payslip, today: NaiveDate) -> Result<i64> {
        let id = self.write_payslip(p, today)?;
        self.sync_salary_budget(today)?;
        Ok(id)
    }

    /// Écrit le bulletin sans remettre à jour le budget (import par lot).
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
            .prepare("SELECT id, person_id, date, kind, amount_cents, placed, label FROM pay_extras ORDER BY date, id")?;
        let rows = stmt.query_map([], |r| {
            let kind: String = r.get(3)?;
            Ok(PayExtra {
                id: r.get(0)?,
                person_id: r.get(1)?,
                date: parse_date(2, &r.get::<_, String>(2)?)?,
                kind: ExtraKind::parse(&kind).unwrap_or(ExtraKind::Prime),
                amount_cents: r.get(4)?,
                placed: r.get(5)?,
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
                "UPDATE pay_extras SET person_id = ?1, date = ?2, kind = ?3, amount_cents = ?4, placed = ?5, label = ?6 WHERE id = ?7",
                params![e.person_id, date, e.kind.as_str(), e.amount_cents, e.placed, e.label, e.id],
            )?;
            if n == 0 {
                return Err(Error::NotFound);
            }
            return Ok(e.id);
        }
        self.conn.execute(
            "INSERT INTO pay_extras (person_id, date, kind, amount_cents, placed, label) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![e.person_id, date, e.kind.as_str(), e.amount_cents, e.placed, e.label],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn delete_pay_extra(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM pay_extras WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Relie la ligne « Salaire » du budget d'une personne à ses bulletins (la crée
    /// au besoin), ou défait ce lien.
    pub fn link_salary_budget(&self, person_id: i64, linked: bool, today: NaiveDate) -> Result<()> {
        use crate::finance::profile::{Frequency, IncomeKind, IncomeLine};
        let mut profile = self.finance_profile()?;
        let person = self.get_person(person_id)?;
        let mut found = false;
        for l in profile
            .incomes
            .iter_mut()
            .filter(|l| l.person_id == Some(person_id) && l.kind == IncomeKind::Salaire)
        {
            // Une seule ligne suit les bulletins : les autres restent manuelles.
            l.from_payslips = linked && !found;
            found = true;
        }
        if !found && linked {
            profile.incomes.push(IncomeLine {
                id: format!("salaire-{person_id}"),
                person_id: Some(person_id),
                label: format!("Salaire de {}", person.name),
                kind: IncomeKind::Salaire,
                amount_cents: 0,
                frequency: Frequency::Mensuel,
                from_payslips: true,
                from_invoices: false,
            });
        }
        self.save_finance_profile(&profile)?;
        self.sync_salary_budget(today)
    }

    /// Recalcule le montant des lignes « Salaire » du budget reliées aux
    /// bulletins : net versé mensuel moyen des 12 derniers mois.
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
                    || l.frequency != crate::finance::profile::Frequency::Mensuel)
            {
                l.amount_cents = m;
                l.frequency = crate::finance::profile::Frequency::Mensuel;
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
    fn bulletins_et_budget_relie() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let mut profile = s.finance_profile().unwrap();
        profile.incomes.push(IncomeLine {
            id: "sal".into(),
            person_id: Some(me),
            label: "Salaire".into(),
            kind: IncomeKind::Salaire,
            amount_cents: 2_000_00,
            frequency: Frequency::Mensuel,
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
        // la ligne de budget suit la moyenne des bulletins
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            2_900_00
        );
        // même mois, même employeur : remplacé, pas dupliqué
        p.net_paid_cents = 3_100_00;
        s.save_payslip(&p, today).unwrap();
        assert_eq!(s.list_payslips().unwrap().len(), 2);
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            2_950_00
        );
        // modifier un bulletin vers un mois déjà pris est refusé
        let mut first = s.list_payslips().unwrap()[0].clone();
        assert_eq!(first.id, id);
        first.month = "2026-03".into();
        assert!(s.save_payslip(&first, today).is_err());
        s.delete_payslip(id, today).unwrap();
        assert_eq!(
            s.finance_profile().unwrap().incomes[0].amount_cents,
            3_100_00
        );
        // délier, puis relier : la ligne existante est reprise, pas dupliquée
        s.link_salary_budget(me, false, today).unwrap();
        assert!(!s.finance_profile().unwrap().incomes[0].from_payslips);
        s.link_salary_budget(me, true, today).unwrap();
        let incomes = s.finance_profile().unwrap().incomes;
        assert_eq!(incomes.len(), 1);
        assert!(incomes[0].from_payslips);
        // futur refusé
        p.month = "2026-06".into();
        assert!(s.save_payslip(&p, today).is_err());
    }

    #[test]
    fn file_a_verifier_persistante_et_sans_doublon() {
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
        // triés par mois, et retrouvés après « fermeture »
        let q = s.payslip_queue().unwrap();
        assert_eq!(
            q.iter().map(|x| x.file.as_str()).collect::<Vec<_>>(),
            ["b", "c"]
        );
        // correction en cours gardée ; un réimport ne l'écrase pas et ne double rien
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
        // un bulletin déjà enregistré n'est repris que sur demande
        let r = s
            .enqueue_payslips(vec![item("2026-01", "a")], true)
            .unwrap();
        assert_eq!(r.added, 1);
        s.set_payslip_queue(&[]).unwrap();
        assert!(s.payslip_queue().unwrap().is_empty());
    }

    #[test]
    fn import_enregistre_les_bulletins_complets() {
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
        // Complet ; complet sans mutuelle (facultatif) ; sans impôt (indispensable
        // depuis 2019) ; 2015 sans impôt ni net avant impôt (n'existaient pas) ;
        // incohérent (net payé ≠ net avant impôt − impôt).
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
        // Le budget suit les bulletins enregistrés d'un coup (une seule mise à jour)
        // et un réimport ne double rien.
        let r = s
            .import_payslips(vec![item(full("2026-01"), "a")], false, Some(today))
            .unwrap();
        assert_eq!((r.saved.len(), r.already_saved.len()), (0, 1));
        // « Les vérifier quand même » : jamais enregistré sans vérification.
        let r = s
            .import_payslips(vec![item(full("2026-01"), "a")], true, Some(today))
            .unwrap();
        assert_eq!((r.saved.len(), r.added), (0, 1));
    }

    #[test]
    fn import_fait_confirmer_la_personne() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = d("2026-04-15");
        let lea = s
            .create_person(&crate::people::NewPerson {
                name: "Léa".into(),
                relation: crate::people::Relation::Conjoint,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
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
    fn epargne_salariale() {
        let s = Store::in_memory().unwrap();
        let lea = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Conjoint,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
            })
            .unwrap();
        let e = PayExtra {
            id: 0,
            person_id: lea.id,
            date: d("2026-05-02"),
            kind: ExtraKind::Interessement,
            amount_cents: 1_500_00,
            placed: true,
            label: "Intéressement 2025".into(),
        };
        let id = s.save_pay_extra(&e, d("2026-06-01")).unwrap();
        let all = s.list_pay_extras().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].kind, ExtraKind::Interessement);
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
