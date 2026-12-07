//! Commande du bilan du mois (Budget › Bilan du mois) : rassemble les chiffres
//! des moteurs existants (opérations, tableau de bord, indicateurs) et les
//! confie à `thunes_core::recap`.

use chrono::{Datelike, Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::people::Scope;
use thunes_core::recap::{self, Recap, Worth};
use thunes_core::{Error, Result, Store};

use crate::AppState;

#[derive(Debug, Serialize)]
pub struct RecapView {
    #[serde(flatten)]
    pub recap: Recap,
    /// Premier mois qui a des données (opérations ou valeurs), « 2025-03 ».
    pub first_month: Option<String>,
    /// Mois en cours, « 2026-12 » : on ne va pas au-delà.
    pub current_month: String,
}

/// Patrimoine net d'un périmètre à une date, s'il est connu à cette date.
fn worth_at(s: &Store, scope: &Scope, date: NaiveDate) -> Result<Option<Worth>> {
    let db = s.dashboard(scope, date)?;
    if db.history.first().is_none_or(|p| p.date > date) {
        return Ok(None);
    }
    Ok(Some(Worth {
        total_cents: db.total_cents,
        by_category: db
            .by_category
            .iter()
            .map(|x| (x.key, x.value_cents))
            .collect(),
    }))
}

pub(crate) fn recap_for(
    s: &Store,
    scope: &Scope,
    month: NaiveDate,
    today: NaiveDate,
) -> Result<RecapView> {
    let from = recap::first_day(month);
    let to = recap::last_day(month).min(today);
    let rows = s.all_operation_rows()?;
    let profile = s.finance_profile()?;
    let weights = s.owner_shares(scope)?;
    let ind = crate::finance::indicators_for(s, scope, today)?;
    let key = recap::month_key(from);
    // Épargne mesurée sur le patrimoine : seulement si tous les placements ont
    // un « total versé » (sinon versements et plus-values se confondent).
    let measured = ind
        .measured
        .months
        .iter()
        .find(|m| m.month == key && !m.unknown)
        .filter(|_| ind.measured.excluded_accounts.is_empty())
        .map(|m| m.savings_cents);
    let planned = if profile.expenses.is_empty() {
        vec![]
    } else {
        ind.budget.expenses_by_kind.clone()
    };
    let r = recap::recap(&recap::Inputs {
        month: from,
        today,
        rows: &rows,
        rules: &profile.category_rules,
        weights: &weights,
        worth_start: worth_at(s, scope, from.pred_opt().unwrap_or(from))?,
        worth_end: worth_at(s, scope, to)?,
        measured_savings_cents: measured,
        planned: &planned,
    });
    let first_op = rows
        .iter()
        .filter(|r| weights.get(&r.account_id).is_some_and(|w| *w > 0.0))
        .map(|r| r.date)
        .min();
    let first_val = s
        .all_valuations()?
        .iter()
        .filter(|v| weights.get(&v.account_id).is_some_and(|w| *w > 0.0))
        .map(|v| v.date)
        .min();
    let first = match (first_op, first_val) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    Ok(RecapView {
        recap: r,
        first_month: first.map(recap::month_key),
        current_month: recap::month_key(today),
    })
}

/// Bilan d'un mois (« 2026-11 ») ; par défaut le dernier mois terminé.
#[tauri::command(async)]
pub fn monthly_recap(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    month: Option<String>,
) -> Result<RecapView> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    let month = match month.as_deref() {
        Some(m) => {
            recap::parse_month(m).ok_or_else(|| Error::Invalid(format!("mois invalide : {m}")))?
        }
        None => recap::default_month(today),
    };
    if (month.year(), month.month()) > (today.year(), today.month()) {
        return Err(Error::Invalid("ce mois n'a pas encore commencé".into()));
    }
    state.with_reader(|s| recap_for(s, &scope, month, today))
}
