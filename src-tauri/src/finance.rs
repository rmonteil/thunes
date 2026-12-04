//! Commandes des indicateurs financiers : profil (revenus, dépenses, réglages)
//! et calcul des indicateurs pour un périmètre de personnes et de patrimoine.

use chrono::{Local, Months};
use tauri::State;
use thunes_core::Result;
use thunes_core::finance::{self, Indicators, Inputs};
use thunes_core::finance::profile::FinanceProfile;
use thunes_core::people::Scope;

use crate::AppState;

#[tauri::command]
pub fn finance_profile(state: State<'_, AppState>) -> Result<FinanceProfile> {
    state.with_store(|s| s.finance_profile())
}

#[tauri::command]
pub fn save_finance_profile(state: State<'_, AppState>, profile: FinanceProfile) -> Result<()> {
    state.with_store(|s| s.save_finance_profile(&profile))
}

#[tauri::command]
pub fn finance_indicators(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Indicators> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let accounts = s.list_accounts()?;
        let valuations = s.all_valuations()?;
        let properties = s.list_properties()?;
        let since = today.checked_sub_months(Months::new(14)).unwrap_or(today);
        let operations = s.operations_since(since)?;
        let profile = s.finance_profile()?;
        let weights = s.owner_shares(&scope)?;
        let people = s.list_persons()?;
        let persons = scope.resolve_persons(&people);
        let household: Vec<i64> = people.iter().filter(|p| p.in_household && !p.archived).map(|p| p.id).collect();
        // Âge de référence : la personne choisie si une seule, sinon « Moi ».
        let me = s.me()?;
        let reference = if persons.len() == 1 { persons[0] } else { me };
        let age = people.iter().find(|p| p.id == reference).and_then(|p| p.age_at(today));
        Ok(finance::indicators(&Inputs {
            accounts: &accounts,
            valuations: &valuations,
            properties: &properties,
            operations: &operations,
            profile: &profile,
            weights: &weights,
            persons: &persons,
            household: &household,
            age,
            today,
        }))
    })
}
