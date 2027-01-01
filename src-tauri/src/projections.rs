//! Projection commands: starting position, saved scenarios, computation.

use std::collections::BTreeMap;

use chrono::{Local, Months};
use serde::Serialize;
use tauri::State;
use thunes_core::model::AccountKind;
use thunes_core::people::Scope;
use thunes_core::projection::{self, Assumption, Position, Projection, Scenario};
use thunes_core::{Error, Result};

use crate::AppState;

const SCENARIOS_KEY: &str = "projection.scenarios";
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
    rates_as_of: chrono::NaiveDate,
    /// Livret A rate in force.
    livret_a_rate: f64,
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
    let Some(json) = s.get_setting(SCENARIOS_KEY)? else {
        return Ok(vec![]);
    };
    let raw: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Scenario>(v).ok())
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
fn default_scenario(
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

/// Current net worth of the scope, account by account (active accounts, non-zero value).
fn positions(store: &thunes_core::Store, scope: &Scope) -> Result<Vec<Position>> {
    let today = Local::now().date_naive();
    let db = store.dashboard(scope, today)?;
    let profile = store.finance_profile()?;
    let properties = store.list_properties()?;
    let ownership = store.ownership()?;
    let persons = store.list_persons()?;
    let selected = scope.resolve_persons(&persons);
    let line_fees = store.line_fees(today)?;
    // Life insurance: premiums known to be paid in before 27/09/2017.
    let last_old_day = chrono::NaiveDate::from_ymd_opt(2017, 9, 26).expect("date");
    let mut before_2017: std::collections::HashMap<i64, i64> = Default::default();
    for v in store.all_valuations_shared()?.iter().filter(|v| v.date <= last_old_day) {
        if let Some(invested) = v.invested_cents {
            before_2017.insert(v.account_id, invested);
        }
    }
    Ok(db
        .accounts
        .iter()
        .filter(|a| !a.account.archived && a.value_cents != 0)
        .map(|a| {
            let meta = profile.accounts.get(&a.account.id);
            let age_years = meta
                .and_then(|m| m.opened_on)
                .map(|o| (today - o).num_days().max(0) as f64 / 365.25);
            let annual_fee =
                thunes_core::finance::fee::for_account(&a.account, &profile, &line_fees).rate;
            // Real estate: gross value and outstanding principal, prorated to the share owned.
            let loan = properties
                .iter()
                .find(|p| p.account_id == a.account.id)
                .filter(|p| !p.loans.is_empty());
            let (value_cents, debt_by_year) = match loan {
                Some(prop) => {
                    // Actual amortization schedule: deferral, tiers, early repayments.
                    let debt_at = |y: u32| {
                        let d = today
                            .checked_add_months(Months::new(12 * y))
                            .unwrap_or(today);
                        (prop.loan_remaining_cents(d) as f64 * a.weight).round() as i64
                    };
                    let debts: Vec<i64> = (0..=60).map(debt_at).collect();
                    (a.value_cents + debts[0], debts)
                }
                None => (a.value_cents, vec![]),
            };
            Position {
                kind: a.account.kind,
                value_cents,
                // Tax basis: the amount paid in when known, otherwise the current value.
                invested_cents: a.invested_cents,
                invested_before_2017_cents: if a.account.kind == AccountKind::LifeInsurance {
                    (before_2017.get(&a.account.id).copied().unwrap_or(0) as f64 * a.weight).round()
                        as i64
                } else {
                    0
                },
                age_years,
                annual_fee,
                debt_by_year,
                fixed_rate: projection::account_rate(a.account.kind, meta, today),
                // Dismembered asset: the nue-propriété (bare ownership) grows with the usufructuary's age.
                share_outlook: ownership.share_outlook(
                    a.account.id,
                    &selected,
                    &persons,
                    today,
                    60,
                ),
            }
        })
        .collect())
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
        let positions = positions(s, &scope)?;
        let livret_a: i64 = positions
            .iter()
            .filter(|p| p.kind == AccountKind::LivretA)
            .map(|p| p.value_cents)
            .sum();
        let room =
            projection::deposit_ceiling_cents(AccountKind::LivretA).map_or(0, |c| c - livret_a);
        let current_tmi = tax.as_ref().map(|t| t.marginal_rate);
        let scenarios: Vec<Scenario> = scenarios
            .into_iter()
            .map(|sc| fix_full_livret(sc, room))
            .collect();
        let (livret_a_since, livret_a_rate) =
            thunes_core::securities::perf::livret_a_in_force(today);
        Ok(ProjectionContext {
            current_tmi,
            current_tmi_from_notice: tax.as_ref().is_some_and(|t| t.from_notice),
            positions,
            defaults: AccountKind::ALL
                .iter()
                .map(|k| (*k, projection::default_assumption(*k, today)))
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
            rates_as_of: livret_a_since,
            livret_a_rate,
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
            positions(s, &scope)?,
            s.finance_profile()?.inflation,
            s.joint_taxation()?,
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
