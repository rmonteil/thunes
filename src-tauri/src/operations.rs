//! Commandes de la page « Opérations » : vue filtrée avec statistiques,
//! catégories retouchées (avec règle facultative) et notes.

use std::collections::HashSet;

use tauri::State;
use thunes_core::finance::categorize::Rule;
use thunes_core::ledger::{self, Filter, Overview};
use thunes_core::people::Scope;
use thunes_core::{Error, Result};

use crate::AppState;

#[tauri::command]
pub fn operations_overview(state: State<'_, AppState>, scope: Option<Scope>, filter: Option<Filter>) -> Result<Overview> {
    let scope = scope.unwrap_or_default();
    let filter = filter.unwrap_or_default();
    state.with_store(|s| {
        let rows = s.all_operation_rows()?;
        let rules = s.finance_profile()?.category_rules;
        let allowed: HashSet<i64> = s.owner_shares(&scope)?.into_iter().filter(|(_, w)| *w > 0.0).map(|(id, _)| id).collect();
        Ok(ledger::overview(&rows, &rules, &allowed, &filter))
    })
}

/// Change la catégorie d'opérations (`None` = revenir à l'automatique).
/// Avec `rule`, ajoute aussi la règle « libellé contenant … → catégorie »
/// pour les opérations à venir et passées.
#[tauri::command]
pub fn set_operations_category(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    category: Option<String>,
    rule: Option<String>,
) -> Result<usize> {
    let cat = match category.as_deref() {
        None | Some("") => None,
        Some(k) => Some(ledger::parse_category_key(k).ok_or_else(|| Error::Invalid(format!("catégorie inconnue : {k}")))?),
    };
    state.with_store(|s| {
        if let (Some(pattern), Some(c)) = (rule.as_deref().map(str::trim).filter(|p| p.len() >= 3), cat) {
            let mut profile = s.finance_profile()?;
            profile.category_rules.retain(|r| !r.pattern.eq_ignore_ascii_case(pattern));
            profile.category_rules.push(Rule { pattern: pattern.to_owned(), category: c });
            s.save_finance_profile(&profile)?;
        }
        s.set_operations_category(&ids, cat)
    })
}

#[tauri::command]
pub fn set_operation_note(state: State<'_, AppState>, id: i64, note: String) -> Result<()> {
    state.with_store(|s| s.set_operation_note(id, &note))
}
