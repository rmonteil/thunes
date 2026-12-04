//! Stockage des clauses bénéficiaires (assurance vie, PER).

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::life_insurance::{self, Beneficiary, Contract, ContractInput, InsuredEstimate};
use crate::model::{AccountKind, Valuation};
use crate::people::Right;
use crate::transmission::Kinship;

/// Comptes qui portent une clause bénéficiaire.
pub fn has_clause(kind: AccountKind) -> bool {
    matches!(kind, AccountKind::AssuranceVie | AccountKind::Per)
}

impl Store {
    /// Clause d'un contrat ; une clause vide (assuré = titulaire) s'il n'y en a pas encore.
    pub fn life_contract(&self, account_id: i64) -> Result<Contract> {
        let account = self.get_account(account_id)?;
        if !has_clause(account.kind) {
            return Err(Error::Invalid("seuls l'assurance vie et le PER ont une clause bénéficiaire".into()));
        }
        let row = self
            .conn
            .query_row(
                "SELECT insured_id, clause_text, premiums_before_70_cents, premiums_after_70_cents, reviewed_on
                 FROM life_contracts WHERE account_id = ?1",
                [account_id],
                |r| {
                    let reviewed: Option<String> = r.get(4)?;
                    Ok(Contract {
                        account_id,
                        insured_id: r.get(0)?,
                        clause_text: r.get(1)?,
                        premiums_before_70_cents: r.get(2)?,
                        premiums_after_70_cents: r.get(3)?,
                        reviewed_on: reviewed.map(|d| parse_date(4, &d)).transpose()?,
                        beneficiaries: vec![],
                    })
                },
            )
            .optional()?;
        let Some(mut c) = row else {
            // assuré par défaut : le premier titulaire en pleine propriété
            let insured = self
                .account_owners(account_id)?
                .into_iter()
                .find(|o| o.right == Right::PleinePropriete)
                .map_or(self.me()?, |o| o.person_id);
            return Ok(Contract {
                account_id,
                insured_id: insured,
                clause_text: String::new(),
                premiums_before_70_cents: None,
                premiums_after_70_cents: None,
                reviewed_on: None,
                beneficiaries: vec![],
            });
        };
        let mut stmt = self.conn.prepare(
            "SELECT rank, person_id, label, kinship, share_bp, right, birth_date, accepted
             FROM life_beneficiaries WHERE account_id = ?1 ORDER BY rank, id",
        )?;
        let rows = stmt.query_map([account_id], |r| {
            let kinship: String = r.get(3)?;
            let right: String = r.get(5)?;
            let birth: Option<String> = r.get(6)?;
            Ok(Beneficiary {
                rank: r.get(0)?,
                person_id: r.get(1)?,
                label: r.get(2)?,
                kinship: Kinship::parse(&kinship),
                share_bp: r.get(4)?,
                right: Right::parse(&right),
                birth_date: birth.map(|d| parse_date(6, &d)).transpose()?,
                accepted: r.get(7)?,
            })
        })?;
        c.beneficiaries = rows.collect::<std::result::Result<_, _>>()?;
        Ok(c)
    }

    /// Clauses de tous les contrats actifs (assurance vie et PER).
    pub fn life_contracts(&self) -> Result<Vec<Contract>> {
        self.list_accounts()?
            .into_iter()
            .filter(|a| !a.archived && has_clause(a.kind))
            .map(|a| self.life_contract(a.id))
            .collect()
    }

    pub fn save_life_contract(&self, c: &Contract) -> Result<Contract> {
        c.validate()?;
        let account = self.get_account(c.account_id)?;
        if !has_clause(account.kind) {
            return Err(Error::Invalid("seuls l'assurance vie et le PER ont une clause bénéficiaire".into()));
        }
        self.get_person(c.insured_id)?;
        for b in &c.beneficiaries {
            if let Some(id) = b.person_id {
                self.get_person(id)?;
            }
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO life_contracts (account_id, insured_id, clause_text, premiums_before_70_cents,
                premiums_after_70_cents, reviewed_on) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id) DO UPDATE SET insured_id = ?2, clause_text = ?3,
                premiums_before_70_cents = ?4, premiums_after_70_cents = ?5, reviewed_on = ?6",
            params![
                c.account_id,
                c.insured_id,
                c.clause_text.trim(),
                c.premiums_before_70_cents,
                c.premiums_after_70_cents,
                c.reviewed_on.map(|d| d.to_string())
            ],
        )?;
        tx.execute("DELETE FROM life_beneficiaries WHERE account_id = ?1", [c.account_id])?;
        for b in &c.beneficiaries {
            tx.execute(
                "INSERT INTO life_beneficiaries (account_id, rank, person_id, label, kinship, share_bp, right,
                    birth_date, accepted) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    c.account_id,
                    b.rank,
                    b.person_id,
                    if b.person_id.is_some() { "" } else { b.label.trim() },
                    b.kinship.as_str(),
                    b.share_bp,
                    b.right.as_str(),
                    b.birth_date.map(|d| d.to_string()),
                    b.accepted
                ],
            )?;
        }
        tx.commit()?;
        self.life_contract(c.account_id)
    }

    /// Estimation au décès de chaque assuré, à une date (valeur des contrats à cette date).
    pub fn life_estimate(&self, date: NaiveDate, absent: &[i64]) -> Result<Vec<InsuredEstimate>> {
        let contracts = self.life_contracts()?;
        let accounts = self.list_accounts()?;
        let meta = self.finance_profile()?.accounts;
        let valuations: Vec<Vec<Valuation>> =
            contracts.iter().map(|c| self.list_valuations(c.account_id)).collect::<Result<_>>()?;
        let inputs: Vec<ContractInput<'_>> = contracts
            .iter()
            .zip(&valuations)
            .filter_map(|(c, vals)| {
                let a = accounts.iter().find(|a| a.id == c.account_id)?;
                // valorisations triées de la plus récente à la plus ancienne
                let value = vals.iter().find(|v| v.date <= date).map_or(0, |v| v.value_cents);
                Some(ContractInput {
                    contract: c,
                    name: a.name.clone(),
                    kind: a.kind,
                    value_cents: value,
                    valuations: vals,
                    opened_on: meta.get(&c.account_id).and_then(|m| m.opened_on),
                })
            })
            .collect();
        Ok(life_insurance::estimate(&inputs, &self.list_persons()?, &self.list_donations()?, date, absent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewAccount;
    use crate::people::{NewPerson, Relation};

    #[test]
    fn round_trip_and_estimate() {
        let s = Store::in_memory().unwrap();
        let kid = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Enfant,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
            })
            .unwrap();
        let av = s
            .create_account(&NewAccount { name: "AV".into(), institution: "Yomoni".into(), kind: AccountKind::AssuranceVie })
            .unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        s.set_valuation(av.id, d, 200_000_00, "manuel").unwrap();
        let mut c = s.life_contract(av.id).unwrap();
        assert_eq!(c.insured_id, s.me().unwrap());
        assert!(c.beneficiaries.is_empty());
        c.beneficiaries.push(Beneficiary {
            rank: 1,
            person_id: Some(kid.id),
            label: String::new(),
            kinship: Kinship::LigneDirecte,
            share_bp: 10_000,
            right: Right::PleinePropriete,
            birth_date: None,
            accepted: true,
        });
        let saved = s.save_life_contract(&c).unwrap();
        assert_eq!(saved.beneficiaries.len(), 1);
        assert!(saved.beneficiaries[0].accepted);
        let est = s.life_estimate(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &[]).unwrap();
        assert_eq!(est[0].beneficiaries[0].duties_990i_cents, 9_500_00);
        // une personne désignée ne peut pas être supprimée
        assert!(s.delete_person(kid.id).is_err());
        // un compte courant n'a pas de clause
        let cc = s
            .create_account(&NewAccount { name: "CC".into(), institution: String::new(), kind: AccountKind::CompteCourant })
            .unwrap();
        assert!(s.life_contract(cc.id).is_err());
    }
}
