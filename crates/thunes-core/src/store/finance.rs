//! Storage of the financial profile and reading of transactions for the indicators.

use super::Store;
use crate::error::{Error, Result};
use crate::finance::categorize::Operation;
use crate::finance::profile::{FinanceProfile, PROFILE_KEY};
use chrono::NaiveDate;

impl Store {
    /// Financial profile (empty by default).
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

    /// Transactions of all accounts since a date, oldest first.
    ///
    /// A split transaction (by hand or by a rule with parts) is returned
    /// as as many transactions as it has parts, each with its category: all
    /// indicators thus count the parts without special handling.
    ///
    /// In euros: those of a foreign-currency account at the ECB rate of their date.
    pub fn operations_since(&self, since: NaiveDate) -> Result<Vec<Operation>> {
        let ops: Vec<Operation> = self
            .raw_operations_since(since)?
            .into_iter()
            .map(|(_, o)| o)
            .collect();
        let rules = self.finance_profile()?.category_rules;
        Ok(crate::finance::split::expand_splits(ops, &rules))
    }

    /// Like `operations_since`, with the identifier of each transaction (the
    /// parts of a split transaction carry the transaction's identifier).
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
        // Taken from the already-read history (see `operation_rows_shared`) rather than
        // read again from the database for each indicator. Label and counterparty, like the
        // Opérations page: a transaction has the same category on every screen.
        let rows = self.operation_rows_shared()?;
        // The history is sorted most recent first (date, then id).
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
                        exceptional: r.exceptional,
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
            kind: IncomeKind::Salary,
            amount_cents: 3_000_00,
            frequency: Frequency::Monthly,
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
