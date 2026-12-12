//! Financial indicator commands: profile (incomes, expenses, settings)
//! and computation of the indicators for a scope of people and assets.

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

/// Saves the budget and the assumptions. Categorization rules and
/// account info have their own commands: we keep the vault's ones,
/// so that a screen left open doesn't overwrite a rule created elsewhere.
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
        // A screen left open must not overwrite the salary maintained by the payslips.
        s.sync_salary_budget(Local::now().date_naive())
    })
}

/// Annual fees and opening date of an account (account page).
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

/// Annual fees used for an account: the single estimate (`finance::fee`),
/// the same as Mes comptes, « Ce qu'il manque » and the projections.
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

/// What an account's fees cost over 30 years, from its value and the single fee
/// estimate (account page, « Caractéristiques »).
#[tauri::command(async)]
pub fn fee_cost(
    kind: thunes_core::model::AccountKind,
    value_cents: i64,
    rate: f64,
) -> thunes_core::finance::fee::FeeCost {
    thunes_core::finance::fee::cost_over_time(kind, value_cents, rate, 30)
}

/// Estimated fees of an account being created (no lines or entries yet).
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

/// Deletes categorization rule number `index` (Réglages › Règles de classement).
/// `pattern` checks that it is indeed the displayed rule.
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

/// Savings projects behind their date: an alert that leads to the plan.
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
        .filter(|x| matches!(x.state, P::Late | P::Overdue))
    {
        let detail = match (st.state, st.needed_monthly_cents) {
            (P::Overdue, _) => format!(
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

/// From November 15 to December 31: reminder to pay into the PER before the end of
/// the year, only if the PER engine (salary::per) deems it worthwhile.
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

/// Indicators of a scope: shared with the Salaire screen, for identical figures.
pub(crate) fn indicators_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
    s.indicators(scope, today)
}

/// « Ce qui te concerne » (what applies to you; first launch, Préférences): what the person
/// owns or does. The menu and screens hide the rest. `None`: never asked.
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
