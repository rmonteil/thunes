//! Joint account commands: settings, computation of the month's transfers,
//! budget recommendation and history.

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
    /// Plan saved for the month, if any.
    plan: Option<Plan>,
    /// Pre-filled input (the saved plan, or a proposal).
    draft: PlanInput,
    recommendation: Option<Recommendation>,
    /// Recent expenses of the joint account that look exceptional (to mark,
    /// so that they leave the recommendation).
    exceptional: Vec<thunes_core::exceptional::Suggestion>,
    /// Monthly activity of the joint account (last 24 months).
    activity: Vec<MonthActivity>,
    /// Budget versus expenses, most recent first.
    reviews: Vec<MonthReview>,
    /// Saved plans, most recent first.
    plans: Vec<Plan>,
    /// Regular monthly incomes declared in the profile, per person.
    profile_incomes: HashMap<i64, Cents>,
    /// Usual transfer day of each person, used by the balance forecast.
    transfer_days: Vec<thunes_core::finance::joint_transfers::TransferDay>,
}

/// Regular monthly incomes of each person, according to the financial profile.
fn profile_incomes(s: &Store) -> Result<HashMap<i64, Cents>> {
    let profile = s.finance_profile()?;
    let mut out: HashMap<i64, f64> = HashMap::new();
    for line in profile.incomes.iter().filter(|l| l.kind.is_recurring()) {
        if let Some(p) = line.person_id {
            let monthly = match line.frequency {
                Frequency::Monthly => line.amount_cents as f64,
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

/// Everything the screen needs, computed in one go.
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
    let exceptional = match &account {
        Some(a) => s.exceptional_suggestions(&Default::default(), Some(a.id), today)?,
        None => vec![],
    };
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
            // The last plan before this month serves as a template (shares, budget).
            let previous = plans.iter().rev().find(|p| p.month < month);
            let participants = settings
                .persons
                .iter()
                .map(|id| {
                    let prev =
                        previous.and_then(|p| p.contributions.iter().find(|c| c.person_id == *id));
                    Participant {
                        person_id: *id,
                        // The budget's incomes (Budget › Vue d'ensemble, « Mon budget ») are authoritative: a
                        // salary change is entered there once and picked up here.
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
        exceptional,
        activity: activity
            .into_iter()
            .filter(|m| m.month >= keep_from)
            .collect(),
        reviews: reviews.into_iter().rev().collect(),
        plans: plans.into_iter().rev().collect(),
        profile_incomes: incomes,
        transfer_days: s.joint_transfer_days(today)?,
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

/// Computes the transfers without saving anything (live preview).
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
