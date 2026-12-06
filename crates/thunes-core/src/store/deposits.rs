//! Versements sans valeur connue et corrections de l'historique d'un compte.
//! Le calcul des estimations est dans [`crate::deposits`].

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};

use super::{Store, VALUATION_SELECT, valuation_from_row};
use crate::deposits::{self, Row, SOURCE};
use crate::error::{Error, Result};
use crate::model::{Cents, Valuation};

impl Store {
    /// Recalcule les estimations de tous les comptes (à l'ouverture du coffre,
    /// pour que les coffres existants profitent d'un changement de méthode).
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

    /// Montant d'un versement saisi comme tel (ligne `versement`) : son cumul
    /// moins le cumul de la ligne précédente. `None` pour une autre ligne.
    pub(crate) fn deposit_amount(
        &self,
        account_id: i64,
        id: i64,
    ) -> Result<Option<(NaiveDate, Cents)>> {
        let rows = self.list_valuations(account_id)?; // du plus récent au plus ancien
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

    /// Recalcule la valeur estimée des versements saisis sans valeur.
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

    /// Enregistre un versement : le total versé de ce jour-là est le précédent
    /// plus `amount_cents`, et les totaux des lignes suivantes augmentent
    /// d'autant. Sans valeur connue, Thunes l'estime.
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
        let rows = self.list_valuations(account_id)?; // du plus récent au plus ancien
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
            // Valeur déjà connue ce jour-là : on la garde.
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

    /// Ligne dont on connaît le total versé mais pas la valeur (estimée).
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

    /// Modifie une ligne de l'historique (date, valeur, total versé). Sans
    /// valeur, elle devient estimée ; il faut alors le total versé.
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
        // Corriger le montant d'un versement (même date) corrige aussi les cumuls suivants.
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

    /// Répare un historique où chaque « total versé » est le versement du
    /// jour : chaque ligne reçoit le cumul depuis la première.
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

        // Un relevé donne la valeur d'aujourd'hui : les estimations suivent.
        s.set_valuation_with_invested(id, d("2024-05-10"), 1_800_00, Some(1_500_00), "manual")
            .unwrap();
        let h = history(&s, id);
        assert_eq!(h[0].1, 1_000_00, "premier versement : valeur = versé");
        assert!(h[1].1 > 1_500_00 && h[1].1 < 1_800_00, "{}", h[1].1);

        // Versement oublié entre les deux : les cumuls suivants augmentent.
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

        // Une valeur saisie remplace l'estimation.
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
        // Saisie de Robin : versement du jour à la place du cumul.
        s.set_valuation_with_invested(id, d("2024-01-01"), 1_000_00, Some(1_000_00), "manual")
            .unwrap();
        s.set_valuation_with_invested(id, d("2024-02-01"), 1_520_00, Some(500_00), "manual")
            .unwrap();
        s.set_valuation_with_invested(id, d("2024-03-01"), 1_800_00, Some(300_00), "manual")
            .unwrap();
        s.cumulate_invested(id).unwrap();
        let inv: Vec<_> = history(&s, id).iter().map(|r| r.2).collect();
        assert_eq!(inv, vec![Some(1_000_00), Some(1_500_00), Some(1_800_00)]);

        // Modifier une ligne : valeur inconnue → estimée.
        let feb = s.list_valuations(id).unwrap()[1].id;
        let v = s
            .update_valuation(feb, d("2024-02-05"), None, Some(1_500_00))
            .unwrap();
        assert_eq!((v.date, v.source.as_str()), (d("2024-02-05"), SOURCE));
        assert!(v.value_cents >= 1_500_00);
        // Date déjà prise : refus.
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
        // Le versement de mars passe de 500 € à 300 € : mai suit.
        let march = s
            .list_valuations(id)
            .unwrap()
            .into_iter()
            .find(|v| v.date == d("2024-03-10"))
            .unwrap();
        s.update_valuation(march.id, march.date, None, Some(1_300_00))
            .unwrap();
        assert_eq!(history(&s, id)[2].2, Some(1_500_00));
        // Supprimer janvier (saisi par erreur) retire 1 000 € des cumuls suivants.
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
