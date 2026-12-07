//! Revenus passifs (Revenus et impôt › Revenus du patrimoine) : intérêts des livrets, loyers et
//! dividendes du périmètre, rapprochés des dépenses et de l'indépendance financière.

use chrono::{Datelike, Local, NaiveDate};
use tauri::State;
use thunes_core::finance::categorize::Categorizer;
use thunes_core::passive::{self, Report};
use thunes_core::people::Scope;
use thunes_core::{Result, Store};

use crate::AppState;

#[tauri::command(async)]
pub fn passive_income(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Report> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_reader(|s| report_for(s, &scope, today))
}

pub(crate) fn report_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Report> {
    // Mêmes dépenses et même objectif FIRE que le reste de l'application.
    let ind = crate::finance::indicators_for(s, scope, today)?;
    let accounts = s.list_accounts()?;
    let valuations = s.all_valuations()?;
    let since = NaiveDate::from_ymd_opt(today.year() - passive::YEARS_SHOWN, 1, 1).unwrap_or(today);
    let operations = s.operations_since(since)?;
    let profile = s.finance_profile()?;
    let categories = Categorizer::new(&profile.category_rules).categorize(&operations);
    let properties = s.list_properties()?;
    let sec_txs = s.list_sec_txs(None)?;
    let weights = s.owner_shares(scope)?;
    let persons = scope.resolve_persons(&s.list_persons()?);
    Ok(passive::report(&passive::Inputs {
        accounts: &accounts,
        valuations: &valuations,
        operations: &operations,
        categories: &categories,
        properties: &properties,
        sec_txs: &sec_txs,
        profile: &profile,
        weights: &weights,
        persons: &persons,
        today,
        expenses_monthly_cents: ind.expenses.monthly_cents,
        fire_possible_monthly_cents: ind.fire.passive_income_monthly_cents,
        fire_target_cents: ind.fire.target_cents,
        fire_progress: ind.fire.progress,
        tmi: crate::salary::household_tax(s, scope, today)?
            .estimate
            .map_or(0.0, |t| t.marginal_rate),
    }))
}
