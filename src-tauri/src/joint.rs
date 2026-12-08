//! Commandes du compte commun : réglages, calcul des virements du mois,
//! recommandation du budget et historique.

use std::collections::HashMap;

use chrono::{Local, Months, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::finance::profile::Frequency;
use thunes_core::joint::{
    self, JointSettings, MonthActivity, MonthReview, Participant, Plan, PlanInput, Recommendation,
};
use thunes_core::model::{Account, Cents};
use thunes_core::{Result, Store};

use crate::AppState;

#[derive(Serialize)]
pub struct Balance {
    date: NaiveDate,
    cents: Cents,
}

#[derive(Serialize)]
pub struct JointOverview {
    month: String,
    settings: JointSettings,
    account: Option<Account>,
    balance: Option<Balance>,
    /// Plan enregistré pour le mois, s'il existe.
    plan: Option<Plan>,
    /// Saisie pré-remplie (le plan enregistré, ou une proposition).
    draft: PlanInput,
    recommendation: Option<Recommendation>,
    /// Activité mensuelle du compte commun (24 derniers mois).
    activity: Vec<MonthActivity>,
    /// Budget contre dépenses, du plus récent au plus ancien.
    reviews: Vec<MonthReview>,
    /// Plans enregistrés, du plus récent au plus ancien.
    plans: Vec<Plan>,
    /// Revenus mensuels réguliers déclarés dans le profil, par personne.
    profile_incomes: HashMap<i64, Cents>,
}

/// Revenus mensuels réguliers de chaque personne, d'après le profil financier.
fn profile_incomes(s: &Store) -> Result<HashMap<i64, Cents>> {
    let profile = s.finance_profile()?;
    let mut out: HashMap<i64, f64> = HashMap::new();
    for line in profile.incomes.iter().filter(|l| l.kind.is_recurring()) {
        if let Some(p) = line.person_id {
            let monthly = match line.frequency {
                Frequency::Mensuel => line.amount_cents as f64,
                f => f.monthly(line.amount_cents),
            };
            *out.entry(p).or_default() += monthly;
        }
    }
    Ok(out
        .into_iter()
        .map(|(k, v)| (k, v.round() as Cents))
        .collect())
}

/// Tout ce qu'il faut pour l'écran, calculé en une fois.
fn overview(s: &Store, month: Option<String>) -> Result<JointOverview> {
    let today = Local::now().date_naive();
    let month = month.unwrap_or_else(|| joint::default_month(today));
    joint::month_start(&month)?;
    let settings = s.joint_settings()?;
    let account = match settings.account_id {
        Some(id) => s.get_account(id).ok(),
        None => None,
    };
    let balance = match &account {
        Some(a) => s
            .latest_value(a.id)?
            .map(|(date, cents)| Balance { date, cents }),
        None => None,
    };
    let rules = s.finance_profile()?.category_rules;
    let since = today.checked_sub_months(Months::new(25)).unwrap_or(today);
    let ops = s.operations_since(since)?;
    let activity = account
        .as_ref()
        .map(|a| joint::activity(a.id, &ops, &rules, today))
        .unwrap_or_default();

    let mut plans = s.joint_plans()?;
    if let Some(a) = &account {
        for p in &mut plans {
            joint::match_received(p, a.id, &ops);
        }
    }
    let reviews = joint::reviews(&plans, &activity);
    let recommendation = joint::recommend(&month, &activity, &reviews, today);
    let plan = plans.iter().find(|p| p.month == month).cloned();
    let incomes = profile_incomes(s)?;

    let draft = match &plan {
        Some(p) => PlanInput {
            month: p.month.clone(),
            budget_cents: p.budget_cents,
            mode: p.mode,
            deduct_balance: p.deduct_balance,
            cushion_cents: p.cushion_cents,
            rounding_cents: p.rounding_cents,
            participants: p
                .contributions
                .iter()
                .map(|c| Participant {
                    person_id: c.person_id,
                    income_cents: c.income_cents,
                    share_bp: c.share_bp,
                    paid: c.paid,
                })
                .collect(),
            note: p.note.clone(),
        },
        None => {
            // Le dernier plan avant ce mois sert de modèle (parts, budget).
            let previous = plans.iter().rev().find(|p| p.month < month);
            let participants = settings
                .persons
                .iter()
                .map(|id| {
                    let prev =
                        previous.and_then(|p| p.contributions.iter().find(|c| c.person_id == *id));
                    Participant {
                        person_id: *id,
                        // Les revenus du budget (Budget › Vue d'ensemble, « Mon budget ») font foi : un
                        // changement de salaire y est saisi une fois et repris ici.
                        income_cents: incomes
                            .get(id)
                            .copied()
                            .or_else(|| prev.map(|c| c.income_cents))
                            .unwrap_or(0),
                        share_bp: prev.and_then(|c| c.share_bp),
                        paid: false,
                    }
                })
                .collect();
            PlanInput {
                month: month.clone(),
                budget_cents: recommendation
                    .as_ref()
                    .map(|r| r.budget_cents)
                    .or(previous.map(|p| p.budget_cents))
                    .unwrap_or(0),
                mode: settings.mode,
                deduct_balance: settings.deduct_balance,
                cushion_cents: settings.cushion_cents,
                rounding_cents: settings.rounding_cents,
                participants,
                note: String::new(),
            }
        }
    };

    let keep_from = joint::month_key(today.checked_sub_months(Months::new(23)).unwrap_or(today));
    Ok(JointOverview {
        month,
        settings,
        account,
        balance,
        plan,
        draft,
        recommendation,
        activity: activity
            .into_iter()
            .filter(|m| m.month >= keep_from)
            .collect(),
        reviews: reviews.into_iter().rev().collect(),
        plans: plans.into_iter().rev().collect(),
        profile_incomes: incomes,
    })
}

fn current_balance(s: &Store) -> Result<Option<Cents>> {
    Ok(match s.joint_settings()?.account_id {
        Some(id) => s.latest_value(id)?.map(|(_, c)| c),
        None => None,
    })
}

#[tauri::command(async)]
pub fn joint_overview(state: State<'_, AppState>, month: Option<String>) -> Result<JointOverview> {
    state.with_reader(|s| overview(s, month))
}

#[tauri::command(async)]
pub fn save_joint_settings(state: State<'_, AppState>, settings: JointSettings) -> Result<()> {
    state.with_store(|s| s.save_joint_settings(&settings))
}

/// Calcule les virements sans rien enregistrer (aperçu en direct).
#[tauri::command(async)]
pub fn joint_preview(state: State<'_, AppState>, input: PlanInput) -> Result<Plan> {
    state.with_store(|s| joint::compute(&input, current_balance(s)?))
}

#[tauri::command(async)]
pub fn save_joint_plan(
    state: State<'_, AppState>,
    input: PlanInput,
    recommended_cents: Option<Cents>,
) -> Result<JointOverview> {
    state.with_store(|s| {
        let mut plan = joint::compute(&input, current_balance(s)?)?;
        plan.recommended_cents = recommended_cents;
        s.save_joint_plan(&plan, s.joint_settings()?.account_id)?;
        overview(s, Some(input.month.clone()))
    })
}

#[tauri::command(async)]
pub fn delete_joint_plan(state: State<'_, AppState>, month: String) -> Result<JointOverview> {
    state.with_store(|s| {
        s.delete_joint_plan(&month)?;
        overview(s, Some(month))
    })
}

#[tauri::command(async)]
pub fn set_joint_paid(
    state: State<'_, AppState>,
    month: String,
    person_id: i64,
    paid: bool,
) -> Result<()> {
    state.with_store(|s| s.set_joint_paid(&month, person_id, paid))
}
