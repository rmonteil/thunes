//! Commandes des indicateurs financiers : profil (revenus, dépenses, réglages)
//! et calcul des indicateurs pour un périmètre de personnes et de patrimoine.

use chrono::{Local, NaiveDate};
use tauri::State;
use thunes_core::finance::profile::{AccountMeta, FinanceProfile};
use thunes_core::finance::{self, Indicators, Insight, InsightAction, Level};
use thunes_core::people::Scope;
use thunes_core::{Result, Store};

use crate::AppState;

#[tauri::command(async)]
pub fn finance_profile(state: State<'_, AppState>) -> Result<FinanceProfile> {
    state.with_reader(|s| s.finance_profile())
}

/// Enregistre le budget et les hypothèses. Les règles de catégorisation et les
/// infos des comptes ont leurs propres commandes : on garde celles du coffre,
/// pour qu'un écran resté ouvert n'écrase pas une règle créée ailleurs.
#[tauri::command(async)]
pub fn save_finance_profile(state: State<'_, AppState>, profile: FinanceProfile) -> Result<()> {
    state.with_store(|s| {
        let stored = s.finance_profile()?;
        let profile = FinanceProfile {
            category_rules: stored.category_rules,
            accounts: stored.accounts,
            ..profile
        };
        s.save_finance_profile(&profile)?;
        // Un écran resté ouvert ne doit pas écraser le salaire tenu par les bulletins.
        s.sync_salary_budget(Local::now().date_naive())
    })
}

/// Frais annuels et date d'ouverture d'un compte (fiche du compte).
#[tauri::command(async)]
pub fn account_meta(state: State<'_, AppState>, id: i64) -> Result<AccountMeta> {
    state.with_store(|s| {
        Ok(s.finance_profile()?
            .accounts
            .get(&id)
            .cloned()
            .unwrap_or_default())
    })
}

/// Frais annuels retenus pour un compte : l'estimation unique (`finance::fee`),
/// la même que Mes comptes, « Ce qu'il manque » et les projections.
#[tauri::command(async)]
pub fn fee_estimate(
    state: State<'_, AppState>,
    id: i64,
) -> Result<thunes_core::finance::fee::FeeEstimate> {
    state.with_store(|s| {
        let account = s.get_account(id)?;
        let profile = s.finance_profile()?;
        let lines = s.line_fees(Local::now().date_naive())?;
        Ok(thunes_core::finance::fee::for_account(
            &account, &profile, &lines,
        ))
    })
}

/// Frais estimés d'un compte en cours de création (pas encore de lignes ni de saisie).
#[tauri::command(async)]
pub fn typical_fee(
    institution: String,
    kind: thunes_core::model::AccountKind,
) -> thunes_core::finance::fee::FeeEstimate {
    thunes_core::finance::fee::estimate(kind, &institution, None, None)
}

#[tauri::command(async)]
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

/// Supprime la règle de catégorisation n° `index` (Réglages › Règles de classement).
/// `pattern` vérifie qu'il s'agit bien de la règle affichée.
#[tauri::command(async)]
pub fn delete_category_rule(
    state: State<'_, AppState>,
    index: usize,
    pattern: String,
) -> Result<()> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        match profile.category_rules.get(index) {
            Some(r) if r.pattern == pattern => {
                profile.category_rules.remove(index);
            }
            _ => {
                return Err(thunes_core::Error::Invalid(
                    "cette règle a déjà changé : rouvre la liste des règles".into(),
                ));
            }
        }
        s.save_finance_profile(&profile)
    })
}

#[tauri::command(async)]
pub fn finance_indicators(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Indicators> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_reader(|s| {
        let mut ind = indicators_for(s, &scope, today)?;
        per_year_end(s, &scope, today, &mut ind)?;
        late_projects(s, &scope, today, &mut ind)?;
        Ok(ind)
    })
}

/// Projets d'épargne en retard sur leur date : une alerte qui mène au plan.
fn late_projects(
    s: &thunes_core::Store,
    scope: &Scope,
    today: NaiveDate,
    ind: &mut Indicators,
) -> Result<()> {
    use thunes_core::projects::State as P;
    let sum = crate::projects::summary_for(s, scope, today)?;
    for st in sum
        .projects
        .iter()
        .filter(|x| matches!(x.state, P::EnRetard | P::Depasse))
    {
        let detail = match (st.state, st.needed_monthly_cents) {
            (P::Depasse, _) => format!(
                "La date est passée et il manque {}.",
                finance::euros(st.remaining_cents)
            ),
            (_, Some(n)) => format!(
                "Il manque {} : il faudrait {} par mois pour tenir la date.",
                finance::euros(st.remaining_cents),
                finance::euros(n)
            ),
            _ => String::new(),
        };
        ind.insights.push(Insight {
            level: Level::Warning,
            title: format!("Projet « {} » en retard", st.project.name),
            detail,
            action: Some(InsightAction {
                label: "Voir mes projets".into(),
                view: Some("objectifs".into()),
                tab: Some("plan".into()),
                ..Default::default()
            }),
            source: None,
        });
    }
    Ok(())
}

/// Du 15 novembre au 31 décembre : rappel de verser sur le PER avant la fin de
/// l'année, seulement si le moteur PER (salary::per) le juge intéressant.
fn per_year_end(
    s: &thunes_core::Store,
    scope: &Scope,
    today: NaiveDate,
    ind: &mut Indicators,
) -> Result<()> {
    use chrono::Datelike;
    if !(today.month() == 12 || (today.month() == 11 && today.day() >= 15)) {
        return Ok(());
    }
    let Some(p) = crate::salary::per_advice(s, scope, today, ind)? else {
        return Ok(());
    };
    if !p.worth_it() {
        return Ok(());
    }
    ind.insights.insert(
        0,
        Insight {
            level: Level::Info,
            title: format!("Avant le 31 décembre : {} sur un PER, environ {} d'impôt en moins", finance::euros(p.amount_cents), finance::euros(p.saving_cents)),
            detail: format!(
                "Un versement encaissé avant le 31 décembre réduit ton impôt {} d'environ {} ({} % du versement){}. Compte 3 à 5 jours ouvrés pour que le versement arrive. L'argent reste bloqué jusqu'à la retraite (sauf achat de la résidence principale ou accident de la vie) et sera imposé à la sortie : le détail est dans ton plan d'épargne.",
                today.year() + 1,
                finance::euros(p.saving_cents),
                (p.saving_rate * 100.0).round(),
                if p.ceiling_from_notice { " (plafond de ton avis d'impôt)" } else { " (plafond estimé : le montant exact est sur ton avis d'impôt)" }
            ),
            action: Some(InsightAction { label: "Voir mon plan d'épargne".into(), view: Some("objectifs".into()), tab: Some("plan".into()), ..Default::default() }),
            source: Some("per"),
        },
    );
    Ok(())
}

/// Indicateurs d'un périmètre : partagé avec l'écran Salaire, pour des chiffres identiques.
pub(crate) fn indicators_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
    s.indicators(scope, today)
}

/// « Ce qui te concerne » (premier lancement, Préférences) : ce que la personne
/// possède ou fait. Le menu et les écrans masquent le reste. `None` : jamais demandé.
const USAGES_KEY: &str = "usages";
const USAGES: [&str; 9] = [
    "placements",
    "immobilier",
    "location",
    "crypto",
    "salarie",
    "independant",
    "retraite",
    "couple",
    "enfants",
];

#[tauri::command(async)]
pub fn usages(state: State<'_, AppState>) -> Result<Option<Vec<String>>> {
    state.with_reader(|s| {
        Ok(s.get_setting(USAGES_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok()))
    })
}

#[tauri::command(async)]
pub fn set_usages(state: State<'_, AppState>, usages: Vec<String>) -> Result<()> {
    let mut list: Vec<String> = usages
        .into_iter()
        .filter(|u| USAGES.contains(&u.as_str()))
        .collect();
    list.sort();
    list.dedup();
    state.with_store(|s| s.set_setting(USAGES_KEY, &serde_json::to_string(&list).expect("JSON")))
}
