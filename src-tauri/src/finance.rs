//! Commandes des indicateurs financiers : profil (revenus, dépenses, réglages)
//! et calcul des indicateurs pour un périmètre de personnes et de patrimoine.

use chrono::{Local, Months, NaiveDate};
use tauri::State;
use thunes_core::{Result, Store};
use thunes_core::finance::{self, Indicators, Inputs};
use thunes_core::finance::profile::{AccountMeta, FinanceProfile};
use thunes_core::people::Scope;

use crate::AppState;

#[tauri::command]
pub fn finance_profile(state: State<'_, AppState>) -> Result<FinanceProfile> {
    state.with_store(|s| s.finance_profile())
}

/// Enregistre le budget et les hypothèses. Les règles de catégorisation et les
/// infos des comptes ont leurs propres commandes : on garde celles du coffre,
/// pour qu'un écran resté ouvert n'écrase pas une règle créée ailleurs.
#[tauri::command]
pub fn save_finance_profile(state: State<'_, AppState>, profile: FinanceProfile) -> Result<()> {
    state.with_store(|s| {
        let stored = s.finance_profile()?;
        let profile = FinanceProfile { category_rules: stored.category_rules, accounts: stored.accounts, ..profile };
        s.save_finance_profile(&profile)?;
        // Un écran resté ouvert ne doit pas écraser le salaire tenu par les bulletins.
        s.sync_salary_budget(Local::now().date_naive())
    })
}

/// Frais annuels et date d'ouverture d'un compte (fiche du compte).
#[tauri::command]
pub fn account_meta(state: State<'_, AppState>, id: i64) -> Result<AccountMeta> {
    state.with_store(|s| Ok(s.finance_profile()?.accounts.get(&id).cloned().unwrap_or_default()))
}

#[tauri::command]
pub fn set_account_meta(state: State<'_, AppState>, id: i64, meta: AccountMeta) -> Result<()> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        if meta == AccountMeta::default() {
            profile.accounts.remove(&id);
        } else {
            profile.accounts.insert(id, meta);
        }
        s.save_finance_profile(&profile)
    })
}

/// Supprime une règle de catégorisation (Réglages › Catégories).
#[tauri::command]
pub fn delete_category_rule(state: State<'_, AppState>, pattern: String) -> Result<()> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        profile.category_rules.retain(|r| r.pattern != pattern);
        s.save_finance_profile(&profile)
    })
}

#[tauri::command]
pub fn finance_indicators(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Indicators> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_store(|s| indicators_for(s, &scope, today))
}

/// Indicateurs d'un périmètre : partagé avec l'écran Salaire, pour des chiffres identiques.
pub(crate) fn indicators_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
    let accounts = s.list_accounts()?;
    let valuations = s.all_valuations()?;
    let properties = s.list_properties()?;
    let since = today.checked_sub_months(Months::new(14)).unwrap_or(today);
    let operations = s.operations_since(since)?;
    let profile = s.finance_profile()?;
    let weights = s.owner_shares(scope)?;
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let household: Vec<i64> = people.iter().filter(|p| p.in_household && !p.archived).map(|p| p.id).collect();
    // Âge de référence : la personne choisie si une seule, sinon « Moi ».
    let me = s.me()?;
    let reference = if persons.len() == 1 { persons[0] } else { me };
    let age = people.iter().find(|p| p.id == reference).and_then(|p| p.age_at(today));
    let salary_taxable = thunes_core::salary::taxable_by_person(&s.list_payslips()?, today);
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
        salary_taxable: &salary_taxable,
    }))
}
