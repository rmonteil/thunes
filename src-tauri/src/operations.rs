//! Commandes de la page « Opérations » : vue filtrée avec statistiques,
//! catégories retouchées (avec règle facultative) et notes.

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
    let filter = filter.unwrap_or_default();
    state.with_reader(|s| {
        let rows = s.all_operation_rows()?;
        let rules = s.finance_profile()?.category_rules;
        let weights = s.owner_shares(&scope)?;
        let quiet = s.quiet_months()?;
        Ok(ledger::overview(&rows, &rules, &weights, &filter).with_quiet_months(&quiet))
    })
}

/// Note des mois « sans relevé » pour un compte (aucun mouvement ce mois-là),
/// ou les fait revenir (`quiet` = false). Sans `months` : tous les mois
/// actuellement signalés pour ce compte. Renvoie les mois changés.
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

/// Change la catégorie d'opérations (`None` = revenir à l'automatique).
/// Avec `rule`, ajoute aussi la règle « libellé contenant … → catégorie »
/// pour les opérations à venir et passées.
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

/// Part saisie sur la page : catégorie sous forme de clé (« depense:loisirs »).
#[derive(serde::Deserialize)]
pub struct PartInput {
    pub amount_cents: i64,
    pub category: String,
    #[serde(default)]
    pub note: String,
}

/// Ventile une opération sur plusieurs catégories (`parts` absent : annule la ventilation).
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

/// Ajoute et retire des étiquettes sur des opérations.
#[tauri::command(async)]
pub fn edit_operations_tags(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<usize> {
    state.with_store(|s| s.edit_operations_tags(&ids, &add, &remove))
}

/// Renomme une étiquette partout (`to` vide : la supprime de toutes les opérations).
#[tauri::command(async)]
pub fn rename_tag(state: State<'_, AppState>, from: String, to: String) -> Result<usize> {
    state.with_store(|s| s.rename_tag(&from, &to))
}

#[tauri::command(async)]
pub fn set_operation_note(state: State<'_, AppState>, id: i64, note: String) -> Result<()> {
    state.with_store(|s| s.set_operation_note(id, &note))
}

/// Aperçu d'une règle (nouvelle, ou modification de la règle n° `index`) :
/// opérations trouvées et catégories avant / après.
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

/// Enregistre une règle (ajout, ou remplacement de la règle n° `index`).
/// Avec `reclassify`, les opérations visées classées à la main repassent sur la règle.
/// Rend le nombre d'opérations reclassées.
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

/// Boîte « À revoir » : nouvelles opérations à valider et règles proposées
/// d'après les reclassements à la main.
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

/// Valide des nouvelles opérations : leur catégorie automatique est la bonne.
#[tauri::command(async)]
pub fn mark_operations_reviewed(state: State<'_, AppState>, ids: Vec<i64>) -> Result<()> {
    let today = chrono::Local::now().date_naive();
    state.with_store(|s| s.mark_operations_reviewed(&ids, today))
}

/// « Non merci » sur une règle proposée : elle ne revient pas.
#[tauri::command(async)]
pub fn dismiss_rule_suggestion(state: State<'_, AppState>, key: String) -> Result<()> {
    state.with_store(|s| s.dismiss_rule_suggestion(&key))
}

/// Catégorie personnalisée et nombre d'opérations qui la portent.
#[derive(serde::Serialize)]
pub struct CustomCategoryInfo {
    #[serde(flatten)]
    pub category: CustomCategory,
    pub count: usize,
}

/// Catégories personnalisées (Réglages › Catégories et listes de catégories).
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

/// Crée (`id` absent) ou modifie une catégorie personnalisée ; `parent` est la
/// clé de sa catégorie de rattachement (« depense:enfants »).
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

/// Supprime une catégorie personnalisée : ses opérations reviennent dans la
/// catégorie parente. Rend le nombre d'opérations concernées.
#[tauri::command(async)]
pub fn delete_custom_category(state: State<'_, AppState>, id: u32) -> Result<usize> {
    state.with_store(|s| s.delete_custom_category(id))
}
