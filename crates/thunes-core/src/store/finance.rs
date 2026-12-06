//! Stockage du profil financier et lecture des opérations pour les indicateurs.

use chrono::NaiveDate;
use rusqlite::params;

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::finance::categorize::Operation;
use crate::finance::profile::{FinanceProfile, PROFILE_KEY};
use crate::model::Cents;

impl Store {
    /// Profil financier (vide par défaut).
    pub fn finance_profile(&self) -> Result<FinanceProfile> {
        match self.get_setting(PROFILE_KEY)? {
            Some(json) => serde_json::from_str(&json)
                .map_err(|e| Error::Invalid(format!("profil financier illisible : {e}"))),
            None => Ok(FinanceProfile::default()),
        }
    }

    pub fn save_finance_profile(&self, profile: &FinanceProfile) -> Result<()> {
        profile.validate()?;
        let json = serde_json::to_string(profile).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(PROFILE_KEY, &json)
    }

    /// Opérations de tous les comptes depuis une date, les plus anciennes d'abord.
    ///
    /// Une opération ventilée (à la main ou par une règle à parts) est rendue
    /// en autant d'opérations que de parts, chacune avec sa catégorie : tous
    /// les indicateurs comptent ainsi les parts sans traitement particulier.
    ///
    /// En euros : celles d'un compte en devise au taux BCE de leur date.
    pub fn operations_since(&self, since: NaiveDate) -> Result<Vec<Operation>> {
        let ops: Vec<Operation> = self
            .raw_operations_since(since)?
            .into_iter()
            .map(|(_, o)| o)
            .collect();
        let rules = self.finance_profile()?.category_rules;
        Ok(crate::finance::split::expand_splits(ops, &rules))
    }

    /// Comme `operations_since`, avec l'identifiant de chaque opération (les
    /// parts d'une opération ventilée portent l'identifiant de l'opération).
    pub fn operations_with_ids_since(&self, since: NaiveDate) -> Result<Vec<(i64, Operation)>> {
        let rules = self.finance_profile()?.category_rules;
        Ok(self
            .raw_operations_since(since)?
            .into_iter()
            .flat_map(|(id, o)| {
                crate::finance::split::expand_splits(vec![o], &rules)
                    .into_iter()
                    .map(move |p| (id, p))
            })
            .collect())
    }

    fn raw_operations_since(&self, since: NaiveDate) -> Result<Vec<(i64, Operation)>> {
        let mut stmt = self.conn.prepare(
            // Libellé et contrepartie, comme la page Opérations : une opération a la
            // même catégorie sur tous les écrans.
            "SELECT account_id, date, label, counterparty, amount_cents, category, splits, id
             FROM operations WHERE date >= ?1 ORDER BY date, id",
        )?;
        let conv = self.op_converter()?;
        let rows = stmt.query_map(params![since.format("%Y-%m-%d").to_string()], |r| {
            let (account_id, date, amount): (i64, NaiveDate, Cents) = (
                r.get(0)?,
                parse_date(1, &r.get::<_, String>(1)?)?,
                r.get(4)?,
            );
            let eur = conv(account_id, amount, date).map_or(amount, |c| c.0);
            let mut splits = super::operations::parse_splits(r.get(6)?);
            super::fx::scale_parts(&mut splits, amount, eur);
            Ok((
                r.get(7)?,
                Operation {
                    account_id,
                    date,
                    label: r.get(2)?,
                    counterparty: r.get(3)?,
                    amount_cents: eur,
                    category: super::operations::parse_category(r.get(5)?),
                    splits,
                    split: None,
                },
            ))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::profile::{Frequency, IncomeKind, IncomeLine};

    #[test]
    fn profile_roundtrip() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.finance_profile().unwrap(), FinanceProfile::default());
        let mut p = FinanceProfile::default();
        p.incomes.push(IncomeLine {
            id: "a".into(),
            person_id: Some(1),
            label: "Salaire".into(),
            kind: IncomeKind::Salaire,
            amount_cents: 3_000_00,
            frequency: Frequency::Mensuel,
            from_payslips: false,
            from_invoices: false,
        });
        s.save_finance_profile(&p).unwrap();
        assert_eq!(s.finance_profile().unwrap(), p);
        p.withdrawal_rate = 2.0;
        assert!(s.save_finance_profile(&p).is_err());
        assert!(
            s.operations_since(NaiveDate::from_ymd_opt(2020, 1, 1).unwrap())
                .unwrap()
                .is_empty()
        );
    }
}
