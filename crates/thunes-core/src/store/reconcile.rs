//! Rapprochement bancaire mensuel, gardé dans le coffre (réglage
//! `reconciliation`, sans migration). Le calcul est dans [`crate::reconcile`].

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Deserialize;

use super::Store;
use crate::error::{Error, Result};
use crate::model::Cents;
use crate::reconcile::{self, AccountState, MonthView, Overview, ReconcileDue};

const KEY: &str = "reconciliation";

/// Ce que l'écran envoie pour un mois en cours de rapprochement.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReconcileInput {
    pub opening_cents: Option<Cents>,
    pub closing_cents: Option<Cents>,
    pub statement_date: Option<NaiveDate>,
    /// Absent = garder les cases déjà cochées (ou la proposition de Thunes).
    pub pointed: Option<Vec<i64>>,
}

type All = BTreeMap<i64, AccountState>;

impl Store {
    fn reconcile_all(&self) -> Result<All> {
        Ok(self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    fn save_reconcile_all(&self, all: &All) -> Result<()> {
        self.set_setting(KEY, &serde_json::to_string(all).expect("JSON"))
    }

    pub fn reconcile_state(&self, account_id: i64) -> Result<AccountState> {
        Ok(self
            .reconcile_all()?
            .remove(&account_id)
            .unwrap_or_default())
    }

    fn reconcile_parts(
        &self,
        account_id: i64,
        today: NaiveDate,
    ) -> Result<(
        Vec<crate::history::Op>,
        Vec<crate::history::Point>,
        Vec<crate::model::Valuation>,
    )> {
        let account = self.get_account(account_id)?;
        let vals = self.list_valuations(account_id)?;
        let ops = self.account_ops(account_id)?;
        let points = crate::history::build(account.kind, &vals, &ops, today).points;
        Ok((ops, points, vals))
    }

    /// Un mois à rapprocher (AAAA-MM).
    pub fn reconcile_month(
        &self,
        account_id: i64,
        month: &str,
        today: NaiveDate,
    ) -> Result<MonthView> {
        let (ops, points, vals) = self.reconcile_parts(account_id, today)?;
        let state = self.reconcile_state(account_id)?;
        reconcile::month_view(month, &ops, &points, &vals, &state)
            .ok_or_else(|| Error::Invalid(format!("Mois invalide : {month}")))
    }

    pub fn reconcile_overview(&self, account_id: i64, today: NaiveDate) -> Result<Overview> {
        let (ops, points, vals) = self.reconcile_parts(account_id, today)?;
        let state = self.reconcile_state(account_id)?;
        Ok(reconcile::overview(&ops, &points, &vals, &state, today))
    }

    /// Enregistre ce qui est saisi d'un mois pas encore validé.
    pub fn reconcile_update(
        &self,
        account_id: i64,
        month: &str,
        input: &ReconcileInput,
        today: NaiveDate,
    ) -> Result<MonthView> {
        reconcile::month_start(month)
            .ok_or_else(|| Error::Invalid(format!("Mois invalide : {month}")))?;
        let mut all = self.reconcile_all()?;
        let state = all.entry(account_id).or_default();
        let s = state.entry(month.to_string()).or_default();
        if s.validated_on.is_some() {
            return Err(Error::Invalid(
                "Ce mois est rapproché : rouvre-le pour le modifier.".into(),
            ));
        }
        s.opening_cents = input.opening_cents;
        s.closing_cents = input.closing_cents;
        s.statement_date = input.statement_date;
        if let Some(p) = &input.pointed {
            s.pointed = Some(p.clone());
        }
        if *s == reconcile::MonthState::default() {
            state.remove(month);
        }
        self.save_reconcile_all(&all)?;
        self.reconcile_month(account_id, month, today)
    }

    /// Valide un mois sans écart : il devient rapproché et verrouillé.
    pub fn reconcile_validate(
        &self,
        account_id: i64,
        month: &str,
        today: NaiveDate,
    ) -> Result<MonthView> {
        let view = self.reconcile_month(account_id, month, today)?;
        let mut all = self.reconcile_all()?;
        let s = all
            .entry(account_id)
            .or_default()
            .entry(month.to_string())
            .or_default();
        reconcile::validate(&view, s, today).map_err(Error::Invalid)?;
        self.save_reconcile_all(&all)?;
        self.reconcile_month(account_id, month, today)
    }

    /// Rouvre un mois rapproché (les saisies sont gardées).
    pub fn reconcile_reopen(
        &self,
        account_id: i64,
        month: &str,
        today: NaiveDate,
    ) -> Result<MonthView> {
        let mut all = self.reconcile_all()?;
        if let Some(s) = all.get_mut(&account_id).and_then(|a| a.get_mut(month)) {
            s.validated_on = None;
            s.seen.clear();
        }
        self.save_reconcile_all(&all)?;
        self.reconcile_month(account_id, month, today)
    }

    /// Comptes suivis qui attendent un rapprochement ou une vérification.
    pub fn reconcile_dues(&self, today: NaiveDate) -> Result<Vec<ReconcileDue>> {
        let all = self.reconcile_all()?;
        let mut out = Vec::new();
        for (id, state) in &all {
            if !state.values().any(|s| s.validated_on.is_some()) {
                continue;
            }
            let Ok(account) = self.get_account(*id) else {
                continue;
            };
            if account.archived {
                continue;
            }
            let o = self.reconcile_overview(*id, today)?;
            if o.next.is_none() && o.to_review.is_empty() {
                continue;
            }
            out.push(ReconcileDue {
                account_id: *id,
                account_name: account.name.clone(),
                late: o
                    .next
                    .as_deref()
                    .map(|n| reconcile::late_after(n, today))
                    .unwrap_or(0),
                next: o.next,
                to_review: o.to_review,
            });
        }
        Ok(out)
    }

    /// Refuse de retirer un relevé dont des opérations sont cochées dans un
    /// mois rapproché.
    pub(crate) fn check_import_unlocked(&self, import_id: i64) -> Result<()> {
        let all = self.reconcile_all()?;
        if all.is_empty() {
            return Ok(());
        }
        let mut stmt = self.conn.prepare(
            "SELECT account_id, id FROM operations WHERE import_id = ?1 AND external_id IS NULL",
        )?;
        let rows: Vec<(i64, i64)> = stmt
            .query_map([import_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (acc, id) in rows {
            if let Some(state) = all.get(&acc)
                && reconcile::locked_ops(state).contains(&id)
            {
                return Err(Error::Invalid(
                    "Ce relevé contient des opérations d'un mois rapproché : rouvre d'abord ce mois dans la fiche du compte (Historique › Solde mois par mois).".into(),
                ));
            }
        }
        Ok(())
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
    fn validate_lock_and_reopen() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Compte courant".into(),
                institution: "La Banque Postale".into(),
                kind: AccountKind::CompteCourant,
            })
            .unwrap();
        let file = "Date;Libellé;Montant\n05/11/2026;LOYER;-800,00\n25/11/2026;SALAIRE;2000,00\n";
        let parsed = crate::import::parse("cc.csv", file.as_bytes()).unwrap();
        let sum = s
            .commit_import(&ImportCommit {
                account_id: Some(acc.id),
                new_account: None,
                file_name: "cc.csv".into(),
                file_hash: "h".into(),
                format: parsed.format.clone(),
                account_hint: None,
                operations: parsed.operations.clone(),
                fingerprints: None,
                valuations: vec![],
            })
            .unwrap();
        s.set_valuation(acc.id, d("2026-12-05"), 1_700_00, "banque")
            .unwrap();
        let today = d("2026-12-06");
        let v = s.reconcile_month(acc.id, "2026-11", today).unwrap();
        assert_eq!(v.opening_cents, Some(500_00));
        assert_eq!(v.thunes_closing_cents, Some(1_700_00));
        assert!(s.reconcile_validate(acc.id, "2026-11", today).is_err());
        let v = s
            .reconcile_update(
                acc.id,
                "2026-11",
                &ReconcileInput {
                    closing_cents: Some(1_700_00),
                    ..Default::default()
                },
                today,
            )
            .unwrap();
        assert!(v.can_validate);
        let v = s.reconcile_validate(acc.id, "2026-11", today).unwrap();
        assert_eq!(v.status, reconcile::Status::Rapproche);
        // Verrouillé : pas de modification, pas de retrait du relevé.
        assert!(
            s.reconcile_update(acc.id, "2026-11", &ReconcileInput::default(), today)
                .is_err()
        );
        let import_id = s.list_imports().unwrap()[0].id;
        let _ = sum;
        assert!(s.undo_import(import_id).is_err());
        // Rappel : décembre une fois terminé.
        assert!(s.reconcile_dues(today).unwrap().is_empty());
        let dues = s.reconcile_dues(d("2027-01-05")).unwrap();
        assert_eq!(dues[0].next.as_deref(), Some("2026-12"));
        s.reconcile_reopen(acc.id, "2026-11", today).unwrap();
        assert!(s.undo_import(import_id).is_ok());
    }
}
