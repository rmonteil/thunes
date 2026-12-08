//! Deposits without a known value and corrections to an account's history.
//! The estimate calculation lives in [`crate::deposits`].

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};

use super::{Store, VALUATION_SELECT, valuation_from_row};
use crate::deposits::{self, Row, SOURCE};
use crate::error::{Error, Result};
use crate::model::{Cents, Valuation};

impl Store {
    /// Recomputes the estimates of all accounts (when the vault is opened,
    /// so existing vaults benefit from a change of method).
    pub(crate) fn refresh_all_deposit_estimates(&self) -> Result<()> {
        let ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT account_id FROM valuations WHERE source = ?1")?;
            stmt.query_map([SOURCE], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        for id in ids {
            self.refresh_deposit_estimates(id)?;
        }
        Ok(())
    }

    /// Amount of a deposit entered as such (`versement` row): its cumulative total
    /// minus the previous row's cumulative total. `None` for any other row.
    pub(crate) fn deposit_amount(
        &self,
        account_id: i64,
        id: i64,
    ) -> Result<Option<(NaiveDate, Cents)>> {
        let rows = self.list_valuations(account_id)?; // most recent first
        let Some(pos) = rows.iter().position(|v| v.id == id) else {
            return Ok(None);
        };
        let row = &rows[pos];
        if row.source != SOURCE {
            return Ok(None);
        }
        let Some(total) = row.invested_cents else {
            return Ok(None);
        };
        let before = rows[pos + 1..]
            .iter()
            .find_map(|v| v.invested_cents)
            .unwrap_or(0);
        Ok((total > before).then_some((row.date, total - before)))
    }

    /// Recomputes the estimated value of deposits entered without a value.
    pub fn refresh_deposit_estimates(&self, account_id: i64) -> Result<()> {
        let mut rows = self.list_valuations(account_id)?;
        if !rows.iter().any(|v| v.source == SOURCE) {
            return Ok(());
        }
        rows.reverse();
        let input: Vec<Row> = rows
            .iter()
            .map(|v| Row {
                date: v.date,
                value_cents: v.value_cents,
                invested_cents: v.invested_cents,
                estimated: v.source == SOURCE,
            })
            .collect();
        let tx = self.conn.unchecked_transaction()?;
        for (v, est) in rows.iter().zip(deposits::estimate(&input)) {
            if let Some(value) = est.filter(|e| *e != v.value_cents) {
                tx.execute(
                    "UPDATE valuations SET value_cents = ?1 WHERE id = ?2",
                    params![value, v.id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Records a deposit: the total deposited on that day is the previous one
    /// plus `amount_cents`, and the totals of the following rows increase
    /// by the same amount. Without a known value, Thunes estimates it.
    pub fn add_deposit(
        &self,
        account_id: i64,
        date: NaiveDate,
        amount_cents: Cents,
        value_cents: Option<Cents>,
    ) -> Result<Valuation> {
        self.get_account(account_id)?;
        if amount_cents <= 0 {
            return Err(Error::Invalid(
                "Le montant du versement doit être positif.".into(),
            ));
        }
        let rows = self.list_valuations(account_id)?; // most recent first
        let base = rows
            .iter()
            .filter(|v| v.date <= date)
            .find_map(|v| v.invested_cents)
            .unwrap_or(0);
        let existing = rows.iter().find(|v| v.date == date);
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE valuations SET invested_cents = invested_cents + ?1
             WHERE account_id = ?2 AND date > ?3 AND invested_cents IS NOT NULL",
            params![amount_cents, account_id, date.to_string()],
        )?;
        let invested = base + amount_cents;
        match (existing, value_cents) {
            (_, Some(v)) => {
                tx.execute(
                    "INSERT INTO valuations (account_id, date, value_cents, invested_cents, source) VALUES (?1, ?2, ?3, ?4, 'manual')
                     ON CONFLICT (account_id, date) DO UPDATE SET value_cents = excluded.value_cents,
                         invested_cents = excluded.invested_cents, source = 'manual', import_id = NULL",
                    params![account_id, date.to_string(), v, invested],
                )?;
            }
            // Value already known on that day: keep it.
            (Some(e), None) => {
                tx.execute(
                    "UPDATE valuations SET invested_cents = ?1 WHERE id = ?2",
                    params![invested, e.id],
                )?;
            }
            (None, None) => {
                tx.execute(
                    "INSERT INTO valuations (account_id, date, value_cents, invested_cents, source) VALUES (?1, ?2, ?3, ?3, ?4)",
                    params![account_id, date.to_string(), invested, SOURCE],
                )?;
            }
        }
        tx.commit()?;
        self.refresh_deposit_estimates(account_id)?;
        self.valuation_on(account_id, date)
    }

    /// Row whose total deposited is known but not its value (estimated).
    pub fn set_unknown_value(
        &self,
        account_id: i64,
        date: NaiveDate,
        invested_cents: Cents,
    ) -> Result<Valuation> {
        self.get_account(account_id)?;
        self.conn.execute(
            "INSERT INTO valuations (account_id, date, value_cents, invested_cents, source) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT (account_id, date) DO UPDATE SET invested_cents = excluded.invested_cents,
                 value_cents = excluded.value_cents, source = excluded.source, import_id = NULL",
            params![account_id, date.to_string(), invested_cents, SOURCE],
        )?;
        self.refresh_deposit_estimates(account_id)?;
        self.valuation_on(account_id, date)
    }

    /// Edits a history row (date, value, total deposited). Without a
    /// value, it becomes estimated; the total deposited is then required.
    pub fn update_valuation(
        &self,
        id: i64,
        date: NaiveDate,
        value_cents: Option<Cents>,
        invested_cents: Option<Cents>,
    ) -> Result<Valuation> {
        let account_id: i64 = self
            .conn
            .query_row(
                "SELECT account_id FROM valuations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        if value_cents.is_none() && invested_cents.is_none() {
            return Err(Error::Invalid(
                "Sans la valeur, indique au moins le total versé à cette date.".into(),
            ));
        }
        let taken: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM valuations WHERE account_id = ?1 AND date = ?2 AND id != ?3",
                params![account_id, date.to_string(), id],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Err(Error::Invalid(
                "Une autre ligne existe déjà à cette date : modifie-la, ou supprime-la d'abord."
                    .into(),
            ));
        }
        let (value, source) = match value_cents {
            Some(v) => (v, "manual"),
            None => (invested_cents.unwrap_or(0), SOURCE),
        };
        // Correcting a deposit's amount (same date) also corrects the later cumulative totals.
        let old: (String, Option<Cents>, String) = self.conn.query_row(
            "SELECT date, invested_cents, source FROM valuations WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let tx = self.conn.unchecked_transaction()?;
        if old.2 == SOURCE
            && old.0 == date.to_string()
            && let (Some(before), Some(after)) = (old.1, invested_cents)
            && before != after
        {
            tx.execute(
                "UPDATE valuations SET invested_cents = MAX(0, invested_cents + ?1)
                 WHERE account_id = ?2 AND date > ?3 AND invested_cents IS NOT NULL",
                params![after - before, account_id, date.to_string()],
            )?;
        }
        tx.execute(
            "UPDATE valuations SET date = ?1, value_cents = ?2, invested_cents = ?3, source = ?4, import_id = NULL WHERE id = ?5",
            params![date.to_string(), value, invested_cents, source, id],
        )?;
        tx.commit()?;
        self.refresh_estimates(account_id)?;
        self.refresh_deposit_estimates(account_id)?;
        self.valuation_on(account_id, date)
    }

    /// Repairs a history where each « total versé » is that day's
    /// deposit: each row receives the cumulative total since the first one.
    pub fn cumulate_invested(&self, account_id: i64) -> Result<()> {
        let mut rows = self.list_valuations(account_id)?;
        rows.reverse();
        let sums = deposits::cumulate(&rows.iter().map(|v| v.invested_cents).collect::<Vec<_>>());
        let tx = self.conn.unchecked_transaction()?;
        for (v, s) in rows.iter().zip(sums) {
            tx.execute(
                "UPDATE valuations SET invested_cents = ?1 WHERE id = ?2",
                params![s, v.id],
            )?;
        }
        tx.commit()?;
        self.refresh_deposit_estimates(account_id)
    }

    fn valuation_on(&self, account_id: i64, date: NaiveDate) -> Result<Valuation> {
        self.conn
            .query_row(
                &format!("{VALUATION_SELECT} WHERE account_id = ?1 AND date = ?2"),
                params![account_id, date.to_string()],
                valuation_from_row,
            )
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn pea(s: &Store) -> i64 {
        s.create_account(&NewAccount {
            name: "PEA".into(),
            institution: "BoursoBank".into(),
            kind: AccountKind::Pea,
        })
        .unwrap()
        .id
    }

    fn history(s: &Store, id: i64) -> Vec<(NaiveDate, Cents, Option<Cents>, String)> {
        let mut v: Vec<_> = s
            .list_valuations(id)
            .unwrap()
            .into_iter()
            .map(|v| (v.date, v.value_cents, v.invested_cents, v.source))
            .collect();
        v.reverse();
        v
    }

    #[test]
    fn deposits_accumulate_and_values_are_estimated() {
        let s = Store::in_memory().unwrap();
        let id = pea(&s);
        s.add_deposit(id, d("2024-01-10"), 1_000_00, None).unwrap();
        s.add_deposit(id, d("2024-03-10"), 500_00, None).unwrap();
        let h = history(&s, id);
        assert_eq!((h[0].1, h[0].2), (1_000_00, Some(1_000_00)));
        assert_eq!(
            (h[1].1, h[1].2, h[1].3.as_str()),
            (1_500_00, Some(1_500_00), SOURCE)
        );

        // A statement gives today's value: the estimates follow.
        s.set_valuation_with_invested(id, d("2024-05-10"), 1_800_00, Some(1_500_00), "manual")
            .unwrap();
        let h = history(&s, id);
        assert_eq!(h[0].1, 1_000_00, "first deposit: value = deposited");
        assert!(h[1].1 > 1_500_00 && h[1].1 < 1_800_00, "{}", h[1].1);

        // Forgotten deposit in between: the later cumulative totals increase.
        s.add_deposit(id, d("2024-02-01"), 200_00, None).unwrap();
        let inv: Vec<_> = history(&s, id).iter().map(|r| r.2).collect();
        assert_eq!(
            inv,
            vec![
                Some(1_000_00),
                Some(1_200_00),
                Some(1_700_00),
                Some(1_700_00)
            ]
        );

        // An entered value replaces the estimate.
        s.add_deposit(id, d("2024-06-01"), 100_00, Some(2_000_00))
            .unwrap();
        let last = history(&s, id).pop().unwrap();
        assert_eq!(
            (last.1, last.2, last.3.as_str()),
            (2_000_00, Some(1_800_00), "manual")
        );
    }

    #[test]
    fn edit_and_repair_history() {
        let s = Store::in_memory().unwrap();
        let id = pea(&s);
        // Robin's entry: that day's deposit instead of the cumulative total.
        s.set_valuation_with_invested(id, d("2024-01-01"), 1_000_00, Some(1_000_00), "manual")
            .unwrap();
        s.set_valuation_with_invested(id, d("2024-02-01"), 1_520_00, Some(500_00), "manual")
            .unwrap();
        s.set_valuation_with_invested(id, d("2024-03-01"), 1_800_00, Some(300_00), "manual")
            .unwrap();
        s.cumulate_invested(id).unwrap();
        let inv: Vec<_> = history(&s, id).iter().map(|r| r.2).collect();
        assert_eq!(inv, vec![Some(1_000_00), Some(1_500_00), Some(1_800_00)]);

        // Editing a row: unknown value → estimated.
        let feb = s.list_valuations(id).unwrap()[1].id;
        let v = s
            .update_valuation(feb, d("2024-02-05"), None, Some(1_500_00))
            .unwrap();
        assert_eq!((v.date, v.source.as_str()), (d("2024-02-05"), SOURCE));
        assert!(v.value_cents >= 1_500_00);
        // Date already taken: rejected.
        assert!(matches!(
            s.update_valuation(feb, d("2024-03-01"), Some(1), None),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            s.update_valuation(feb, d("2024-02-05"), None, None),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn deleting_or_fixing_a_deposit_updates_later_totals() {
        let s = Store::in_memory().unwrap();
        let id = pea(&s);
        s.add_deposit(id, d("2024-01-10"), 1_000_00, None).unwrap();
        s.add_deposit(id, d("2024-03-10"), 500_00, None).unwrap();
        s.add_deposit(id, d("2024-05-10"), 200_00, None).unwrap();
        // The March deposit goes from €500 to €300: May follows.
        let march = s
            .list_valuations(id)
            .unwrap()
            .into_iter()
            .find(|v| v.date == d("2024-03-10"))
            .unwrap();
        s.update_valuation(march.id, march.date, None, Some(1_300_00))
            .unwrap();
        assert_eq!(history(&s, id)[2].2, Some(1_500_00));
        // Deleting January (entered by mistake) removes €1,000 from the later cumulative totals.
        let jan = s
            .list_valuations(id)
            .unwrap()
            .into_iter()
            .find(|v| v.date == d("2024-01-10"))
            .unwrap();
        s.delete_valuation(jan.id).unwrap();
        let h = history(&s, id);
        assert_eq!(
            h.iter().map(|r| r.2).collect::<Vec<_>>(),
            vec![Some(300_00), Some(500_00)]
        );
    }
}
