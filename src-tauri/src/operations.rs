//! Commands for the « Opérations » page: filtered view with statistics,
//! edited categories (with an optional rule) and notes.

use tauri::State;
use thunes_core::finance::categorize::Rule;
use thunes_core::finance::custom::{CustomCategory, resolve_key};
use thunes_core::finance::split::SplitPart;
use thunes_core::ledger::{self, Filter, Overview, RulePreview};
use thunes_core::people::Scope;
use thunes_core::{Error, Result};

use crate::AppState;

#[tauri::command(async)]
pub fn operations_overview(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    filter: Option<Filter>,
) -> Result<Overview> {
    let scope = scope.unwrap_or_default();
    let today = chrono::Local::now().date_naive();
    state.with_reader(|s| overview_for(s, &scope, filter.unwrap_or_default(), today))
}

pub(crate) fn overview_for(
    s: &thunes_core::Store,
    scope: &Scope,
    mut filter: Filter,
    today: chrono::NaiveDate,
) -> Result<Overview> {
    let rows = s.all_operation_rows()?;
    let rules = s.finance_profile()?.category_rules;
    let (weights, attribution) = s.flows(scope)?;
    filter.attribution = Some(attribution);
    filter.today = Some(today);
    let quiet = s.quiet_months()?;
    let mut o = ledger::overview(&rows, &rules, &weights, &filter).with_quiet_months(&quiet);
    // Only the Budget screen asks for averages over full months.
    if filter.full_months {
        o.saved = Some(s.period_saved(scope, &o, today)?);
    }
    Ok(o)
}

/// Marks months as « sans relevé » (no statement) for an account (no activity that month),
/// or brings them back (`quiet` = false). Without `months`: all months
/// currently flagged for this account. Returns the changed months.
#[tauri::command(async)]
pub fn set_months_without_statement(
    state: State<'_, AppState>,
    account_id: i64,
    months: Option<Vec<String>>,
    quiet: bool,
) -> Result<Vec<String>> {
    state.with_store(|s| {
        let months = match months {
            Some(m) => m,
            None => {
                let cov = s.operations_coverage()?;
                match cov.get(&account_id) {
                    Some(c) => match (c.first, c.last) {
                        (Some(f), Some(l)) if quiet => {
                            thunes_core::gaps::statement_holes(
                                f,
                                l,
                                |m| c.months.contains(m),
                                Some(&c.quiet),
                            )
                            .0
                        }
                        _ if !quiet => c.quiet.iter().cloned().collect(),
                        _ => Vec::new(),
                    },
                    None => Vec::new(),
                }
            }
        };
        s.set_quiet_months(account_id, &months, quiet)
    })
}

/// Changes the category of transactions (`None` = back to automatic).
/// With `rule`, also adds the rule « libellé contenant … → catégorie » (label containing … → category)
/// for future and past transactions.
#[tauri::command(async)]
pub fn set_operations_category(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    category: Option<String>,
    rule: Option<String>,
) -> Result<usize> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        let (cat, custom) = match category.as_deref() {
            None | Some("") => (None, None),
            Some(k) => {
                let (c, cu) = resolve_key(k, &profile.custom_categories)
                    .ok_or_else(|| Error::Invalid(format!("catégorie inconnue : {k}")))?;
                (Some(c), cu)
            }
        };
        if let (Some(pattern), Some(c)) =
            (rule.as_deref().map(str::trim).filter(|p| p.len() >= 3), cat)
        {
            let rule = Rule {
                custom,
                ..Rule::contains(pattern, c)
            };
            profile.category_rules = ledger::with_rule(&profile.category_rules, None, &rule);
            s.save_finance_profile(&profile)?;
        }
        s.set_operations_category_custom(&ids, cat, custom)
    })
}

/// Part entered on the page: category as a key (« depense:loisirs »).
#[derive(serde::Deserialize)]
pub struct PartInput {
    pub amount_cents: i64,
    pub category: String,
    #[serde(default)]
    pub note: String,
}

/// Splits a transaction across several categories (`parts` absent: cancels the split).
#[tauri::command(async)]
pub fn set_operation_splits(
    state: State<'_, AppState>,
    id: i64,
    parts: Option<Vec<PartInput>>,
) -> Result<()> {
    state.with_store(|s| {
        let customs = s.custom_categories()?;
        let parts = parts
            .map(|ps| {
                ps.into_iter()
                    .map(|p| {
                        let (category, custom) =
                            resolve_key(&p.category, &customs).ok_or_else(|| {
                                Error::Invalid("choisis une catégorie pour chaque part".into())
                            })?;
                        Ok(SplitPart {
                            amount_cents: p.amount_cents,
                            category,
                            custom,
                            note: p.note,
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?;
        s.set_operation_splits(id, parts.as_deref())
    })
}

/// Adds and removes tags on transactions.
#[tauri::command(async)]
pub fn edit_operations_tags(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<usize> {
    state.with_store(|s| s.edit_operations_tags(&ids, &add, &remove))
}

/// Renames a tag everywhere (empty `to`: removes it from all transactions).
#[tauri::command(async)]
pub fn rename_tag(state: State<'_, AppState>, from: String, to: String) -> Result<usize> {
    state.with_store(|s| s.rename_tag(&from, &to))
}

/// Marks operations as exceptional expenses (or not: `exceptional` false also
/// answers « non, c'est normal » to the suggestion).
#[tauri::command(async)]
pub fn set_operations_exceptional(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    exceptional: bool,
) -> Result<()> {
    state.with_store(|s| s.set_operations_exceptional(&ids, exceptional))
}

/// Recent expenses that look exceptional (`account_id`: of one account only).
#[tauri::command(async)]
pub fn exceptional_suggestions(
    state: State<'_, AppState>,
    scope: Option<Scope>,
    account_id: Option<i64>,
) -> Result<Vec<thunes_core::exceptional::Suggestion>> {
    let scope = scope.unwrap_or_default();
    let today = chrono::Local::now().date_naive();
    state.with_reader(|s| s.exceptional_suggestions(&scope, account_id, today))
}

#[tauri::command(async)]
pub fn set_operation_note(state: State<'_, AppState>, id: i64, note: String) -> Result<()> {
    state.with_store(|s| s.set_operation_note(id, &note))
}

/// Preview of a rule (new, or an edit of rule number `index`):
/// matched transactions and categories before / after.
#[tauri::command(async)]
pub fn preview_category_rule(
    state: State<'_, AppState>,
    rule: Rule,
    index: Option<usize>,
    reclassify: Option<bool>,
) -> Result<RulePreview> {
    state.with_store(|s| {
        let rows = s.all_operation_rows()?;
        let rules = s.finance_profile()?.category_rules;
        Ok(ledger::rule_preview(
            &rows,
            &rules,
            index,
            &rule,
            reclassify.unwrap_or(false),
        ))
    })
}

/// Saves a rule (addition, or replacement of rule number `index`).
/// With `reclassify`, the matched transactions categorized by hand go back to the rule.
/// Returns the number of reclassified transactions.
#[tauri::command(async)]
pub fn save_category_rule(
    state: State<'_, AppState>,
    rule: Rule,
    index: Option<usize>,
    reclassify: Option<bool>,
) -> Result<usize> {
    rule.validate()?;
    let rule = Rule {
        pattern: rule.pattern.trim().to_owned(),
        except: rule
            .except
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty()),
        ..rule
    };
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        if index.is_some_and(|i| i >= profile.category_rules.len()) {
            return Err(Error::Invalid(
                "cette règle n'existe plus : rouvre la liste des règles".into(),
            ));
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

/// « À revoir » (to review) box: new transactions to approve and rules suggested
/// from manual recategorizations.
#[tauri::command(async)]
pub fn operations_review(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<thunes_core::review::Review> {
    let scope = scope.unwrap_or_default();
    let today = chrono::Local::now().date_naive();
    state.with_reader(|s| {
        let rows = s.all_operation_rows()?;
        let rules = s.finance_profile()?.category_rules;
        let cats = ledger::categorize_all(&rows, &rules);
        let allowed = s
            .owner_shares(&scope)?
            .into_iter()
            .filter(|(_, w)| *w > 0.0)
            .map(|(id, _)| id)
            .collect();
        let st = s.review_state()?;
        Ok(thunes_core::review::review(
            &rows, &cats, &rules, &st, &allowed, today, 200,
        ))
    })
}

/// Approves new transactions: their automatic category is correct.
#[tauri::command(async)]
pub fn mark_operations_reviewed(state: State<'_, AppState>, ids: Vec<i64>) -> Result<()> {
    let today = chrono::Local::now().date_naive();
    state.with_store(|s| s.mark_operations_reviewed(&ids, today))
}

/// « Non merci » (no thanks) on a suggested rule: it doesn't come back.
#[tauri::command(async)]
pub fn dismiss_rule_suggestion(state: State<'_, AppState>, key: String) -> Result<()> {
    state.with_store(|s| s.dismiss_rule_suggestion(&key))
}

/// Custom category and the number of transactions that carry it.
#[derive(serde::Serialize)]
pub struct CustomCategoryInfo {
    #[serde(flatten)]
    pub category: CustomCategory,
    pub count: usize,
}

/// Custom categories (Réglages › Catégories et listes de catégories).
#[tauri::command(async)]
pub fn custom_categories(state: State<'_, AppState>) -> Result<Vec<CustomCategoryInfo>> {
    state.with_reader(|s| {
        let counts = s.custom_category_counts()?;
        Ok(s.custom_categories()?
            .into_iter()
            .map(|c| CustomCategoryInfo {
                count: counts.get(&c.id).copied().unwrap_or(0),
                category: c,
            })
            .collect())
    })
}

/// Creates (`id` absent) or edits a custom category; `parent` is the
/// key of its parent category (« depense:enfants »).
#[tauri::command(async)]
pub fn save_custom_category(
    state: State<'_, AppState>,
    id: Option<u32>,
    name: String,
    parent: String,
) -> Result<CustomCategory> {
    let parent = ledger::parse_category_key(&parent)
        .ok_or_else(|| Error::Invalid("choisis où ranger ta catégorie".into()))?;
    state.with_store(|s| s.save_custom_category(id, &name, parent))
}

/// Deletes a custom category: its transactions go back to the
/// parent category. Returns the number of affected transactions.
#[tauri::command(async)]
pub fn delete_custom_category(state: State<'_, AppState>, id: u32) -> Result<usize> {
    state.with_store(|s| s.delete_custom_category(id))
}
