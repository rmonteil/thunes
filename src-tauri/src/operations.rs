//! Commandes de la page « Opérations » : vue filtrée avec statistiques,
//! catégories retouchées (avec règle facultative) et notes.

use tauri::State;
use thunes_core::finance::categorize::Rule;
use thunes_core::ledger::{self, Filter, Overview, RulePreview};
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
        let weights = s.owner_shares(&scope)?;
        Ok(ledger::overview(&rows, &rules, &weights, &filter))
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
            profile.category_rules = ledger::with_rule(&profile.category_rules, None, &Rule::contains(pattern, c));
            s.save_finance_profile(&profile)?;
        }
        s.set_operations_category(&ids, cat)
    })
}

#[tauri::command]
pub fn set_operation_note(state: State<'_, AppState>, id: i64, note: String) -> Result<()> {
    state.with_store(|s| s.set_operation_note(id, &note))
}

/// Aperçu d'une règle (nouvelle, ou modification de la règle n° `index`) :
/// opérations trouvées et catégories avant / après.
#[tauri::command]
pub fn preview_category_rule(
    state: State<'_, AppState>,
    rule: Rule,
    index: Option<usize>,
    reclassify: Option<bool>,
) -> Result<RulePreview> {
    state.with_store(|s| {
        let rows = s.all_operation_rows()?;
        let rules = s.finance_profile()?.category_rules;
        Ok(ledger::rule_preview(&rows, &rules, index, &rule, reclassify.unwrap_or(false)))
    })
}

/// Enregistre une règle (ajout, ou remplacement de la règle n° `index`).
/// Avec `reclassify`, les opérations visées classées à la main repassent sur la règle.
/// Rend le nombre d'opérations reclassées.
#[tauri::command]
pub fn save_category_rule(state: State<'_, AppState>, rule: Rule, index: Option<usize>, reclassify: Option<bool>) -> Result<usize> {
    rule.validate()?;
    let rule = Rule { pattern: rule.pattern.trim().to_owned(), except: rule.except.map(|e| e.trim().to_owned()).filter(|e| !e.is_empty()), ..rule };
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        if index.is_some_and(|i| i >= profile.category_rules.len()) {
            return Err(Error::Invalid("cette règle n'existe plus : rouvre la liste des règles".into()));
        }
        profile.category_rules = ledger::with_rule(&profile.category_rules, index, &rule);
        s.save_finance_profile(&profile)?;
        if reclassify.unwrap_or(false) {
            let ids = ledger::manual_ids_matching(&s.all_operation_rows()?, &rule);
            return s.set_operations_category(&ids, None);
        }
        Ok(0)
    })
}
