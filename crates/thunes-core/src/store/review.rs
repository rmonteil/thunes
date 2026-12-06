//! État de la boîte « À revoir » et des propositions de règle refusées,
//! gardé dans le coffre (réglage `ops_review`, sans migration).

use chrono::NaiveDate;
use rusqlite::params;

use super::Store;
use crate::error::Result;
use crate::review::{ReviewState, cutoff};

const KEY: &str = "ops_review";

impl Store {
    /// État de la boîte « À revoir ». À la première lecture, les opérations déjà
    /// présentes sont considérées comme vues : seules les suivantes y entrent.
    pub fn review_state(&self) -> Result<ReviewState> {
        if let Some(s) = self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
        {
            return Ok(s);
        }
        let max: i64 =
            self.conn
                .query_row("SELECT COALESCE(MAX(id), 0) FROM operations", [], |r| {
                    r.get(0)
                })?;
        let s = ReviewState {
            since_id: max,
            ..Default::default()
        };
        self.save_review_state(&s)?;
        Ok(s)
    }

    fn save_review_state(&self, s: &ReviewState) -> Result<()> {
        self.set_setting(KEY, &serde_json::to_string(s).expect("JSON"))
    }

    /// Valide des nouvelles opérations (elles quittent « À revoir »). Les
    /// validations sorties de la fenêtre sont oubliées : l'état reste petit.
    pub fn mark_operations_reviewed(&self, ids: &[i64], today: NaiveDate) -> Result<()> {
        let mut s = self.review_state()?;
        s.reviewed.extend_from_slice(ids);
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM operations WHERE id > ?1 AND date >= ?2")?;
        let live: std::collections::HashSet<i64> = stmt
            .query_map(
                params![s.since_id, cutoff(today).format("%Y-%m-%d").to_string()],
                |r| r.get(0),
            )?
            .collect::<std::result::Result<_, _>>()?;
        s.reviewed.retain(|id| live.contains(id));
        s.reviewed.sort_unstable();
        s.reviewed.dedup();
        self.save_review_state(&s)
    }

    /// Refuse une proposition de règle : elle ne reviendra pas.
    pub fn dismiss_rule_suggestion(&self, key: &str) -> Result<()> {
        let mut s = self.review_state()?;
        if !s.dismissed.iter().any(|k| k == key) {
            s.dismissed.push(key.to_owned());
        }
        if s.dismissed.len() > 500 {
            s.dismissed.drain(..s.dismissed.len() - 500);
        }
        self.save_review_state(&s)
    }

    /// Nombre de nouvelles opérations à revoir (tous comptes), pour « À reprendre ».
    pub fn review_count(&self, today: NaiveDate) -> Result<usize> {
        let rows = self.all_operation_rows()?;
        let rules = self.finance_profile()?.category_rules;
        let cats = crate::ledger::categorize_all(&rows, &rules);
        let state = self.review_state()?;
        let all: std::collections::HashSet<i64> = rows.iter().map(|r| r.account_id).collect();
        Ok(crate::review::review(&rows, &cats, &[], &state, &all, today, 0).total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_starts_after_existing_operations_and_forgets_old_validations() {
        let s = Store::in_memory().unwrap();
        let st = s.review_state().unwrap();
        assert_eq!(st.since_id, 0);
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        s.mark_operations_reviewed(&[42], today).unwrap();
        // L'opération 42 n'existe pas : rien n'est gardé.
        assert!(s.review_state().unwrap().reviewed.is_empty());
        s.dismiss_rule_suggestion("debit|X|y").unwrap();
        s.dismiss_rule_suggestion("debit|X|y").unwrap();
        assert_eq!(
            s.review_state().unwrap().dismissed,
            vec!["debit|X|y".to_string()]
        );
    }
}
