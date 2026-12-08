//! Account history for its detail page: outstanding balance, monthly balances, movements.
//! The calculation lives in [`crate::history`].

use chrono::NaiveDate;

use super::{Store, parse_date};
use crate::error::Result;
use crate::history::{self, AccountHistory, Op};

impl Store {
    /// Transactions of an account, in chronological order.
    pub fn account_ops(&self, account_id: i64) -> Result<Vec<Op>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, date, label, amount_cents FROM operations WHERE account_id = ?1 ORDER BY date, id")?;
        let rows = stmt.query_map([account_id], |r| {
            Ok(Op {
                id: r.get(0)?,
                date: parse_date(1, &r.get::<_, String>(1)?)?,
                label: r.get(2)?,
                amount_cents: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn account_history(&self, account_id: i64, today: NaiveDate) -> Result<AccountHistory> {
        let account = self.get_account(account_id)?;
        let vals = self.list_valuations(account_id)?;
        let ops = self.account_ops(account_id)?;
        Ok(history::build(account.kind, &vals, &ops, today))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};
    use crate::store::ImportCommit;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn history_of_an_imported_livret() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Livret A".into(),
                institution: "La Banque Postale".into(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        let file =
            "Date;Libellé;Montant\n10/10/2026;VIREMENT;1000,00\n15/11/2026;VIREMENT;300,00\n";
        let parsed = crate::import::parse("livret.csv", file.as_bytes()).unwrap();
        s.commit_import(&ImportCommit {
            account_id: Some(acc.id),
            new_account: None,
            file_name: "livret.csv".into(),
            file_hash: "h".into(),
            format: parsed.format.clone(),
            account_hint: None,
            operations: parsed.operations.clone(),
            fingerprints: None,
            valuations: vec![],
        })
        .unwrap();
        s.set_valuation(acc.id, d("2026-12-05"), 1_300_00, "banque")
            .unwrap();
        let h = s.account_history(acc.id, d("2026-12-05")).unwrap();
        assert!(h.from_operations);
        assert_eq!(h.movements.len(), 2);
        assert_eq!(
            h.months.iter().map(|m| m.value_cents).collect::<Vec<_>>(),
            vec![1_300_00, 1_300_00, 1_000_00]
        );
    }
}
