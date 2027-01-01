//! Projection commands: starting position, saved scenarios, computation.

use std::collections::BTreeMap;

use chrono::Local;
use serde::Serialize;
use tauri::State;
use thunes_core::model::AccountKind;
use thunes_core::people::Scope;
use thunes_core::projection::{self, Assumption, Position, Projection, Scenario};
use thunes_core::store::projections::SCENARIOS_KEY;
use thunes_core::{Error, Result};

use crate::AppState;

/// Simulated paths: enough for stable percentiles, computation < 100 ms.
const PATHS: u32 = 3_000;

#[derive(Serialize)]
pub struct ProjectionContext {
    positions: Vec<Position>,
    defaults: BTreeMap<AccountKind, Assumption>,
    scenarios: Vec<Scenario>,
    /// Deposit ceilings per account type.
    ceilings: BTreeMap<AccountKind, i64>,
    /// Date of the regulated rates used by default.
    rates_as_of: &'static str,
    /// General inflation (set in Projections, applies everywhere).
    reference_inflation: f64,
    /// Household's current marginal tax bracket (from the avis d'impôt or an estimate) and its source.
    current_tmi: Option<f64>,
    current_tmi_from_notice: bool,
    /// Planned retirements in the scope (Retraite screen: single source).
    retirement: Vec<RetirementMarker>,
}

/// A person's retirement, marked on the projections curve.
#[derive(Serialize)]
pub struct RetirementMarker {
    person_id: i64,
    name: String,
    date: chrono::NaiveDate,
    age_months: u32,
    /// Estimated net monthly pension, in today's euros.
    monthly_net_cents: i64,
    confidence: thunes_core::retirement::Confidence,
}

fn retirement_markers(s: &thunes_core::Store, scope: &Scope) -> Result<Vec<RetirementMarker>> {
    let today = Local::now().date_naive();
    let persons = scope.resolve_persons(&s.list_persons()?);
    let plans = s.pension_plans(&persons, today)?;
    let names = s.list_persons()?;
    Ok(plans
        .into_iter()
        .filter(|p| p.planned.start >= today)
        .map(|p| RetirementMarker {
            person_id: p.person_id,
            name: names
                .iter()
                .find(|x| x.id == p.person_id)
                .map(|x| x.name.clone())
                .unwrap_or_default(),
            date: p.planned.start,
            age_months: p.planned.age_months,
            monthly_net_cents: p.planned.monthly_net_cents,
            confidence: p.planned.confidence,
        })
        .collect())
}

/// Saved scenarios. Inflation is a single assumption, set in
/// Projections and applied everywhere: a scenario that kept its own
/// (`inflation_custom`, before v0.56) takes the general assumption again.
fn load_scenarios(s: &thunes_core::Store, reference: f64) -> Result<Vec<Scenario>> {
    Ok(s.scenarios()?
        .into_iter()
        .map(|sc| with_reference(sc, reference))
        .collect())
}

fn with_reference(mut sc: Scenario, reference: f64) -> Scenario {
    sc.inflation = reference;
    sc.inflation_custom = false;
    sc
}

/// « Situation actuelle » (current situation) saved before v0.56: all savings into an
/// already full Livret A (the engine redirected it, but the screen showed the
/// opposite). This exact case, that of the old starting scenario, moves to
/// the overflow account; a scenario edited by hand is left untouched.
fn fix_full_livret(mut sc: Scenario, livret_a_room_cents: i64) -> Scenario {
    let only_livret = sc.monthly.len() == 1 && sc.monthly.contains_key(&AccountKind::LivretA);
    if sc.id == "actuel"
        && only_livret
        && livret_a_room_cents <= 0
        && sc.overflow_kind != AccountKind::LivretA
    {
        let amount = sc.monthly.remove(&AccountKind::LivretA).unwrap_or(0);
        sc.monthly.insert(sc.overflow_kind, amount);
    }
    sc
}

/// Starting scenario: « if you carry on as today ». The savings measured
/// by Thunes, minus the repaid loan principal (already carried by the amortization
/// schedule), first fill what remains under the Livret A ceiling
/// (spread over a year), then go to the overflow account (life insurance by
/// default). An already full Livret A receives nothing.
pub(crate) fn default_scenario(
    monthly_savings_cents: i64,
    livret_a_room_cents: i64,
    per_exit_tmi: f64,
) -> Scenario {
    let mut monthly = BTreeMap::new();
    let saved = (monthly_savings_cents.max(0) as f64 / 1_000.0).round() as i64 * 1_000;
    let overflow = AccountKind::LifeInsurance;
    if saved > 0 {
        let to_livret = ((livret_a_room_cents.max(0) / 12) / 1_000 * 1_000).min(saved);
        if to_livret > 0 {
            monthly.insert(AccountKind::LivretA, to_livret);
        }
        if saved > to_livret {
            monthly.insert(overflow, saved - to_livret);
        }
    }
    Scenario {
        id: "actuel".into(),
        name: "Situation actuelle".into(),
        horizon_years: 20,
        inflation: 0.02,
        inflation_custom: false,
        monthly,
        contribution_growth: 0.0,
        assumptions: BTreeMap::new(),
        goal_cents: None,
        per_tmi: per_exit_tmi,
        per_deducted: true,
        couple: false,
        overflow_kind: overflow,
        usufruct_end_age: projection::DEFAULT_USUFRUCT_END_AGE,
    }
}

#[tauri::command(async)]
pub fn projection_context(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<ProjectionContext> {
    let scope = scope.unwrap_or_default();
    state.with_reader(|s| {
        let reference = s.finance_profile()?.inflation;
        let scenarios = load_scenarios(s, reference)?;
        let today = Local::now().date_naive();
        let ht = crate::salary::household_tax(s, &scope, today)?;
        // Tax bracket at PER exit: same estimate as the PER advice.
        let per_exit_tmi = crate::salary::per_exit(s, &ht, today).tmi;
        let tax = ht.estimate;
        let savings = if scenarios.is_empty() {
            crate::finance::indicators_for(s, &scope, today)
                .map(|i| i.savings.monthly_cents - i.savings.loan_principal_cents)
                .unwrap_or(0)
        } else {
            0
        };
        let positions = s.projection_positions(&scope, today)?;
        // Each Livret A has its own ceiling.
        let livrets: Vec<i64> = positions
            .iter()
            .filter(|p| p.kind == AccountKind::LivretA)
            .filter_map(|p| p.room_cents)
            .collect();
        let room = if livrets.is_empty() {
            projection::deposit_ceiling_cents(AccountKind::LivretA).unwrap_or(0)
        } else {
            livrets.iter().sum()
        };
        let current_tmi = tax.as_ref().map(|t| t.marginal_rate);
        let scenarios: Vec<Scenario> = scenarios
            .into_iter()
            .map(|sc| fix_full_livret(sc, room))
            .collect();
        Ok(ProjectionContext {
            current_tmi,
            current_tmi_from_notice: tax.as_ref().is_some_and(|t| t.from_notice),
            positions,
            defaults: AccountKind::ALL
                .iter()
                .map(|k| (*k, projection::default_assumption(*k)))
                .collect(),
            scenarios: if scenarios.is_empty() {
                vec![with_reference(
                    default_scenario(savings, room, per_exit_tmi),
                    reference,
                )]
            } else {
                scenarios
            },
            ceilings: AccountKind::ALL
                .iter()
                .filter_map(|k| projection::deposit_ceiling_cents(*k).map(|c| (*k, c)))
                .collect(),
            rates_as_of: projection::RATES_AS_OF,
            reference_inflation: reference,
            retirement: retirement_markers(s, &scope)?,
        })
    })
}

#[tauri::command(async)]
pub fn save_scenarios(state: State<'_, AppState>, scenarios: Vec<Scenario>) -> Result<()> {
    let json = serde_json::to_string(&scenarios).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.set_setting(SCENARIOS_KEY, &json))
}

/// Married or PACS couple (known status, spouse present in the household):
/// life insurance allowance doubled at withdrawal.
fn married_couple(s: &thunes_core::Store) -> Result<bool> {
    use thunes_core::life_insurance::Union;
    use thunes_core::people::Relation;
    let spouse = s.list_persons()?.iter().any(|p| {
        p.relation == Relation::Spouse && p.in_household && !p.archived && p.death_date.is_none()
    });
    Ok(spouse
        && s.couple_union()?
            .is_some_and(|u| u.married() || u == Union::CivilPartnership))
}

/// Computes several scenarios at once (for comparison), off the main thread.
#[tauri::command]
pub async fn run_projections(
    state: State<'_, AppState>,
    scenarios: Vec<Scenario>,
    scope: Option<Scope>,
) -> Result<Vec<Projection>> {
    let scope = scope.unwrap_or_default();
    let (positions, reference, couple) = state.with_store(|s| {
        Ok((
            s.projection_positions(&scope, Local::now().date_naive())?,
            s.finance_profile()?.inflation,
            married_couple(s)?,
        ))
    })?;
    let scenarios: Vec<Scenario> = scenarios
        .into_iter()
        .map(|sc| Scenario {
            couple,
            ..with_reference(sc, reference)
        })
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        // One scenario per core: the simulations are independent (see the performance audit).
        std::thread::scope(|scope| {
            let handles: Vec<_> = scenarios
                .iter()
                .map(|s| scope.spawn(|| projection::project(&positions, s, PATHS)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("simulation interrupted"))
                .collect()
        })
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_livret_a_everything_goes_to_life_insurance() {
        let sc = default_scenario(1_630_00, -4_300_00, 0.11);
        assert_eq!(sc.monthly.get(&AccountKind::LivretA), None);
        assert_eq!(sc.monthly.get(&AccountKind::LifeInsurance), Some(&1_630_00));
        assert_eq!(sc.per_tmi, 0.11);
    }

    #[test]
    fn livret_a_filled_over_a_year_then_the_rest() {
        // €6,000 of room: €500 per month into the Livret A, the rest elsewhere.
        let sc = default_scenario(800_00, 6_000_00, 0.11);
        assert_eq!(sc.monthly.get(&AccountKind::LivretA), Some(&500_00));
        assert_eq!(sc.monthly.get(&AccountKind::LifeInsurance), Some(&300_00));
        assert_eq!(sc.per_tmi, 0.11);
    }

    #[test]
    fn old_starting_scenario_on_full_livret() {
        let mut old = default_scenario(0, 0, 0.11);
        old.monthly.insert(AccountKind::LivretA, 1_630_00);
        let fixed = fix_full_livret(old.clone(), -4_300_00);
        assert_eq!(
            fixed.monthly.get(&AccountKind::LifeInsurance),
            Some(&1_630_00)
        );
        assert_eq!(fixed.monthly.get(&AccountKind::LivretA), None);
        // Livret A not full, or edited scenario: nothing changes.
        assert_eq!(fix_full_livret(old.clone(), 5_000_00).monthly, old.monthly);
        let mut custom = old.clone();
        custom.id = "x".into();
        assert_eq!(fix_full_livret(custom.clone(), -1).monthly, custom.monthly);
    }
}
