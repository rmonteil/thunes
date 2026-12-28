//! Exceptional expenses marked by the user (`exceptional_ops` setting, no
//! migration). See [`crate::exceptional`].

use std::collections::HashSet;

use chrono::NaiveDate;

use super::Store;
use crate::error::Result;
use crate::exceptional::{self, State, Suggestion};
use crate::people::Scope;

const KEY: &str = "exceptional_ops";
/// Dismissed suggestions kept at most (the oldest are forgotten).
const MAX_DISMISSED: usize = 1000;

impl Store {
    /// Marked operations and dismissed suggestions.
    pub fn exceptional_state(&self) -> Result<State> {
        Ok(self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// Identifiers of the operations marked exceptional.
    pub(crate) fn exceptional_ids(&self) -> Result<HashSet<i64>> {
        Ok(self.exceptional_state()?.ids.into_iter().collect())
    }

    fn save_exceptional_state(&self, s: &State) -> Result<()> {
        self.set_setting(KEY, &serde_json::to_string(s).expect("JSON"))
    }

    /// Marks (or unmarks) operations as exceptional. Marking also answers the
    /// suggestion; unmarking dismisses it (the user said it is a normal expense).
    pub fn set_operations_exceptional(&self, ids: &[i64], exceptional: bool) -> Result<()> {
        let mut s = self.exceptional_state()?;
        if exceptional {
            s.ids.extend_from_slice(ids);
        } else {
            s.ids.retain(|id| !ids.contains(id));
            s.dismissed.extend_from_slice(ids);
        }
        // Operations deleted since are forgotten: the state stays small.
        let live: HashSet<i64> = self.operation_rows_shared()?.iter().map(|r| r.id).collect();
        for v in [&mut s.ids, &mut s.dismissed] {
            v.retain(|id| live.contains(id));
            v.sort_unstable();
            v.dedup();
        }
        if exceptional {
            s.dismissed.retain(|id| !ids.contains(id));
        }
        if s.dismissed.len() > MAX_DISMISSED {
            s.dismissed.drain(..s.dismissed.len() - MAX_DISMISSED);
        }
        self.save_exceptional_state(&s)
    }

    /// Recent expenses of the scope that look exceptional (see
    /// [`exceptional::suggestions`]). `account`: only those of one account.
    pub fn exceptional_suggestions(
        &self,
        scope: &Scope,
        account: Option<i64>,
        today: NaiveDate,
    ) -> Result<Vec<Suggestion>> {
        let rows = self.operation_rows_shared()?;
        let rules = self.finance_profile()?.category_rules;
        let (mut weights, attribution) = self.flows(scope)?;
        if let Some(a) = account {
            weights.retain(|id, _| *id == a);
        }
        let state = self.exceptional_state()?;
        let orders = self.list_standing_orders()?;
        Ok(exceptional::suggestions(
            &rows,
            &rules,
            &weights,
            Some(&attribution),
            &orders,
            &state,
            today,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};
    use crate::store::BankOp;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn marks_survive_reads_and_unmarking_dismisses() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Courant".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap()
            .id;
        let op = |date: &str, label: &str, amount| BankOp {
            external_id: None,
            date: d(date),
            value_date: None,
            label: String::from(label),
            counterparty: None,
            amount_cents: amount,
        };
        let mut ops = vec![];
        for m in ["08", "09", "10"] {
            ops.push(op(&format!("2026-{m}-10"), "CB CARREFOUR", -800_00));
        }
        ops.push(op("2026-11-08", "CB DARTY LAVE-LINGE", -1_200_00));
        s.save_bank_operations(acc, &ops).unwrap();
        let today = d("2026-12-03");
        let scope = Scope::default();
        let darty = s
            .all_operation_rows()
            .unwrap()
            .into_iter()
            .find(|r| r.label.contains("DARTY"))
            .unwrap()
            .id;
        let sug = s.exceptional_suggestions(&scope, None, today).unwrap();
        assert_eq!(sug.iter().map(|x| x.id).collect::<Vec<_>>(), vec![darty]);

        s.set_operations_exceptional(&[darty, 999], true).unwrap();
        assert_eq!(s.exceptional_state().unwrap().ids, vec![darty]);
        let rows = s.all_operation_rows().unwrap();
        assert!(rows.iter().find(|r| r.id == darty).unwrap().exceptional);
        assert!(
            s.operations_since(d("2026-01-01"))
                .unwrap()
                .iter()
                .any(|o| o.exceptional)
        );
        assert!(
            s.exceptional_suggestions(&scope, None, today)
                .unwrap()
                .is_empty()
        );

        s.set_operations_exceptional(&[darty], false).unwrap();
        let st = s.exceptional_state().unwrap();
        assert!(st.ids.is_empty());
        assert_eq!(st.dismissed, vec![darty]);
        assert!(
            !s.all_operation_rows()
                .unwrap()
                .iter()
                .any(|r| r.exceptional)
        );
        assert!(
            s.exceptional_suggestions(&scope, None, today)
                .unwrap()
                .is_empty()
        );
    }
}

#[cfg(test)]
mod demo {
    use super::*;

    /// The demo vault shows a suggestion: last month's washing machine, not the
    /// taxe foncière (a standing order, set aside as an envelope).
    #[test]
    fn demo_suggests_the_washing_machine() {
        let s = Store::in_memory().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        crate::demo::populate(&s, today).unwrap();
        let sug = s
            .exceptional_suggestions(&Scope::default(), None, today)
            .unwrap();
        let labels: Vec<&str> = sug.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, vec!["CARTE DARTY LAVE-LINGE"]);
    }
}
