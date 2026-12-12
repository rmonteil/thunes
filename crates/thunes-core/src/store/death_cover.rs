//! Storage of death covers (prévoyance) and what they would pay.

use chrono::NaiveDate;
use rusqlite::params;

use super::{Store, parse_date};
use crate::death_cover::{self, CapitalMode, CoverKind, CoverView, DeathCover};
use crate::error::{Error, Result};
use crate::life_insurance::{Contract, ContractInput};
use crate::model::AccountKind;
use crate::transmission::Kinship;

const COLUMNS: &str = "id, insured_id, insurer, kind, capital_mode, capital_cents, salary_share_bp,
    child_share_bp, salary_cents, dependents, annual_premium_cents, ends_on, spouse_annuity_cents,
    education_annuity_cents, education_until_age, notes, reviewed_on";

impl Store {
    pub fn list_death_covers(&self) -> Result<Vec<DeathCover>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM death_covers ORDER BY insured_id, id"
        ))?;
        let mut covers: Vec<DeathCover> = stmt
            .query_map([], |r| {
                let date = |i: usize| -> rusqlite::Result<Option<NaiveDate>> {
                    r.get::<_, Option<String>>(i)?
                        .map(|d| parse_date(i, &d))
                        .transpose()
                };
                Ok(DeathCover {
                    id: r.get(0)?,
                    insured_id: r.get(1)?,
                    insurer: r.get(2)?,
                    kind: CoverKind::parse(&r.get::<_, String>(3)?),
                    capital_mode: CapitalMode::parse(&r.get::<_, String>(4)?),
                    capital_cents: r.get(5)?,
                    salary_share_bp: r.get(6)?,
                    child_share_bp: r.get(7)?,
                    salary_cents: r.get(8)?,
                    dependents: r.get(9)?,
                    annual_premium_cents: r.get(10)?,
                    ends_on: date(11)?,
                    spouse_annuity_cents: r.get(12)?,
                    education_annuity_cents: r.get(13)?,
                    education_until_age: r.get(14)?,
                    notes: r.get(15)?,
                    reviewed_on: date(16)?,
                    beneficiaries: vec![],
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT cover_id, rank, person_id, label, kinship, share_bp
             FROM death_cover_beneficiaries ORDER BY cover_id, rank, id",
        )?;
        let rows = stmt.query_map([], |r| {
            let b = death_cover::beneficiary(
                r.get(1)?,
                r.get(2)?,
                &r.get::<_, String>(3)?,
                Kinship::parse(&r.get::<_, String>(4)?),
                r.get(5)?,
            );
            Ok((r.get::<_, i64>(0)?, b))
        })?;
        for row in rows {
            let (id, b) = row?;
            if let Some(c) = covers.iter_mut().find(|c| c.id == id) {
                c.beneficiaries.push(b);
            }
        }
        Ok(covers)
    }

    /// Creates (id = 0) or updates a death cover and its clause.
    pub fn save_death_cover(&self, c: &DeathCover) -> Result<i64> {
        c.validate()?;
        self.get_person(c.insured_id)?;
        for b in &c.beneficiaries {
            if let Some(id) = b.person_id {
                self.get_person(id)?;
            }
        }
        let day = |d: Option<NaiveDate>| d.map(|d| d.format("%Y-%m-%d").to_string());
        let fixed = c.capital_mode == CapitalMode::Fixed;
        let tx = self.conn.unchecked_transaction()?;
        if c.id != 0 {
            let found: i64 = tx.query_row(
                "SELECT COUNT(*) FROM death_covers WHERE id = ?1",
                [c.id],
                |r| r.get(0),
            )?;
            if found == 0 {
                return Err(Error::NotFound);
            }
        }
        tx.execute(
            "INSERT INTO death_covers (id, insured_id, insurer, kind, capital_mode, capital_cents,
                salary_share_bp, child_share_bp, salary_cents, dependents, annual_premium_cents,
                ends_on, spouse_annuity_cents, education_annuity_cents, education_until_age,
                notes, reviewed_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(id) DO UPDATE SET insured_id = ?2, insurer = ?3, kind = ?4,
                capital_mode = ?5, capital_cents = ?6, salary_share_bp = ?7, child_share_bp = ?8,
                salary_cents = ?9, dependents = ?10, annual_premium_cents = ?11, ends_on = ?12,
                spouse_annuity_cents = ?13, education_annuity_cents = ?14,
                education_until_age = ?15, notes = ?16, reviewed_on = ?17",
            params![
                (c.id != 0).then_some(c.id),
                c.insured_id,
                c.insurer.trim(),
                c.kind.as_str(),
                c.capital_mode.as_str(),
                if fixed { c.capital_cents } else { None },
                if fixed { None } else { c.salary_share_bp },
                if fixed { None } else { c.child_share_bp },
                c.salary_cents,
                c.dependents,
                c.annual_premium_cents,
                day(c.ends_on),
                c.spouse_annuity_cents,
                c.education_annuity_cents,
                c.education_until_age,
                c.notes.trim(),
                day(c.reviewed_on),
            ],
        )?;
        let id = if c.id == 0 {
            tx.last_insert_rowid()
        } else {
            c.id
        };
        tx.execute(
            "DELETE FROM death_cover_beneficiaries WHERE cover_id = ?1",
            [id],
        )?;
        for b in &c.beneficiaries {
            tx.execute(
                "INSERT INTO death_cover_beneficiaries (cover_id, rank, person_id, label, kinship, share_bp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    b.rank,
                    b.person_id,
                    if b.person_id.is_some() { "" } else { b.label.trim() },
                    b.kinship.as_str(),
                    b.share_bp
                ],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn delete_death_cover(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM death_covers WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Every cover with its capital, annuities and the clause applied, at a date.
    pub fn death_cover_views(&self, date: NaiveDate) -> Result<Vec<CoverView>> {
        let covers = self.list_death_covers()?;
        if covers.is_empty() {
            return Ok(vec![]);
        }
        let persons = self.list_persons()?;
        let payslips = self.list_payslips()?;
        Ok(covers
            .into_iter()
            .filter_map(|cover| {
                let insured = persons.iter().find(|p| p.id == cover.insured_id)?;
                let kids = death_cover::minor_children(insured, &persons, date).len() as u32;
                let capital = death_cover::capital(
                    &cover,
                    death_cover::payslip_gross(&payslips, cover.insured_id, date),
                    kids,
                );
                let annuities = death_cover::annuities(&cover, insured, &persons, date);
                let default_clause = cover.beneficiaries.is_empty();
                let clause = if default_clause {
                    death_cover::default_clause(insured, &persons)
                } else {
                    cover.beneficiaries.clone()
                };
                let mut warnings = Vec::new();
                if cover.capital_mode == CapitalMode::SalaryShare && capital.salary_cents.is_none() {
                    warnings.push("Salaire de référence inconnu : saisis-le, ou ajoute tes bulletins de paie dans Revenus et impôt.".to_string());
                }
                Some(CoverView {
                    active: cover.active_at(date),
                    cover,
                    capital,
                    annuities,
                    clause,
                    default_clause,
                    warnings,
                })
            })
            .collect())
    }

    /// People whose payslips of the last twelve months show an employee prévoyance
    /// contribution: `(person, yearly amount)`. A hint that a cover exists.
    pub fn provident_contributions(
        &self,
        date: NaiveDate,
    ) -> Result<Vec<(i64, crate::model::Cents)>> {
        let from = (date - chrono::Months::new(12)).format("%Y-%m").to_string();
        let to = date.format("%Y-%m").to_string();
        let mut by: std::collections::BTreeMap<i64, crate::model::Cents> = Default::default();
        for p in self.list_payslips()? {
            if p.month.as_str() > from.as_str()
                && p.month.as_str() <= to.as_str()
                && let Some(c) = p.provident_cents.filter(|c| *c > 0)
            {
                *by.entry(p.person_id).or_default() += c;
            }
        }
        Ok(by.into_iter().collect())
    }

    /// The covers in force at `date`, as contracts for the life-insurance estimate:
    /// `(contract, capital, tax, name)`.
    pub(super) fn death_cover_contracts(
        &self,
        date: NaiveDate,
    ) -> Result<
        Vec<(
            Contract,
            crate::model::Cents,
            crate::life_insurance::CoverTax,
            String,
        )>,
    > {
        Ok(self
            .death_cover_views(date)?
            .into_iter()
            .filter(|v| v.active && v.capital.capital_cents > 0)
            .map(|v| {
                let insurer = v.cover.insurer.trim();
                let name = if insurer.is_empty() {
                    "Prévoyance".to_string()
                } else if insurer.to_lowercase().contains("prévoyance") {
                    insurer.to_string()
                } else {
                    format!("Prévoyance {insurer}")
                };
                (
                    v.cover.as_contract(v.clause),
                    v.capital.capital_cents,
                    v.cover.tax(),
                    name,
                )
            })
            .collect())
    }
}

/// Inputs of the life-insurance estimate for the death covers.
pub(super) fn cover_inputs(
    covers: &[(
        Contract,
        crate::model::Cents,
        crate::life_insurance::CoverTax,
        String,
    )],
) -> Vec<ContractInput<'_>> {
    covers
        .iter()
        .map(|(contract, capital, tax, name)| ContractInput {
            contract,
            name: name.clone(),
            kind: AccountKind::LifeInsurance,
            value_cents: *capital,
            valuations: &[],
            opened_on: None,
            cover: Some(*tax),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::death_cover::beneficiary;
    use crate::people::{NewPerson, Relation};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn round_trip_and_estimate() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let kid = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Child,
                birth_date: Some(d("2015-03-01")),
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
        let mut c = DeathCover {
            id: 0,
            insured_id: me,
            insurer: " Malakoff Humanis ".into(),
            kind: CoverKind::Group,
            capital_mode: CapitalMode::Fixed,
            capital_cents: Some(200_000_00),
            salary_share_bp: Some(30_000),
            child_share_bp: None,
            salary_cents: None,
            dependents: None,
            annual_premium_cents: None,
            ends_on: None,
            spouse_annuity_cents: None,
            education_annuity_cents: Some(2_000_00),
            education_until_age: Some(18),
            notes: String::new(),
            reviewed_on: Some(d("2026-12-12")),
            beneficiaries: vec![beneficiary(
                1,
                Some(kid.id),
                "",
                Kinship::DirectLine,
                10_000,
            )],
        };
        c.id = s.save_death_cover(&c).unwrap();
        let list = s.list_death_covers().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].insurer, "Malakoff Humanis");
        // the percentage is dropped for a fixed capital
        assert_eq!(list[0].salary_share_bp, None);
        assert_eq!(list[0].beneficiaries.len(), 1);
        assert_eq!(list[0].reviewed_on, Some(d("2026-12-12")));

        let views = s.death_cover_views(d("2026-12-12")).unwrap();
        assert_eq!(views[0].capital.capital_cents, 200_000_00);
        assert_eq!(views[0].annuities.education[0].years, Some(7));

        // the capital shows in the life-insurance estimate, without duties
        let est = s.life_estimate(d("2026-12-12"), &[]).unwrap();
        let mine = est.iter().find(|e| e.insured_id == me).unwrap();
        assert_eq!(mine.value_cents, 200_000_00);
        assert_eq!(mine.duties_cents, 0);
        assert!(mine.contracts[0].cover);
        assert_eq!(mine.contracts[0].name, "Prévoyance Malakoff Humanis");

        // a beneficiary of a cover can't be deleted
        assert!(s.delete_person(kid.id).is_err());

        // ended cover: nothing paid any more
        c.ends_on = Some(d("2026-01-01"));
        s.save_death_cover(&c).unwrap();
        let est = s.life_estimate(d("2026-12-12"), &[]).unwrap();
        assert!(est.iter().all(|e| e.contracts.is_empty()));

        s.delete_death_cover(c.id).unwrap();
        assert!(s.list_death_covers().unwrap().is_empty());
        s.delete_person(kid.id).unwrap();
    }
}
