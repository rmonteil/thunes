//! Stockage du profil financier et lecture des opérations pour les indicateurs.

use super::Store;
use crate::error::{Error, Result};
use crate::finance::categorize::Operation;
use crate::finance::profile::{FinanceProfile, PROFILE_KEY};
use chrono::NaiveDate;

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
        // Tirées de l'historique déjà lu (voir `operation_rows_shared`) plutôt que
        // relues en base à chaque indicateur. Libellé et contrepartie, comme la
        // page Opérations : une opération a la même catégorie sur tous les écrans.
        let rows = self.operation_rows_shared()?;
        // L'historique est rangé du plus récent au plus ancien (date, puis id).
        Ok(rows
            .iter()
            .rev()
            .filter(|r| r.date >= since)
            .map(|r| {
                (
                    r.id,
                    Operation {
                        account_id: r.account_id,
                        date: r.date,
                        label: r.label.clone(),
                        counterparty: r.counterparty.clone(),
                        amount_cents: r.amount_cents,
                        category: r.category,
                        splits: r.splits.clone(),
                        split: None,
                    },
                )
            })
            .collect())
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
