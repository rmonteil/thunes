//! Commandes des projections : situation de départ, scénarios enregistrés, calcul.

use std::collections::BTreeMap;

use chrono::{Local, Months};
use serde::Serialize;
use tauri::State;
use thunes_core::finance::profile::default_fee;
use thunes_core::model::AccountKind;
use thunes_core::projection::{self, Assumption, Position, Projection, Scenario};
use thunes_core::people::Scope;
use thunes_core::{Error, Result};

use crate::AppState;

const SCENARIOS_KEY: &str = "projection.scenarios";
/// Trajectoires simulées : assez pour des percentiles stables, calcul < 100 ms.
const PATHS: u32 = 3_000;

#[derive(Serialize)]
pub struct ProjectionContext {
    positions: Vec<Position>,
    defaults: BTreeMap<AccountKind, Assumption>,
    scenarios: Vec<Scenario>,
    /// Plafonds de versement par enveloppe.
    ceilings: BTreeMap<AccountKind, i64>,
    /// Date des taux réglementés utilisés par défaut.
    rates_as_of: &'static str,
}

fn default_scenario() -> Scenario {
    Scenario {
        id: "actuel".into(),
        name: "Situation actuelle".into(),
        horizon_years: 20,
        inflation: 0.02,
        monthly: BTreeMap::new(),
        contribution_growth: 0.0,
        assumptions: BTreeMap::new(),
        goal_cents: None,
        per_tmi: 0.11,
        per_deducted: true,
        overflow_kind: AccountKind::AssuranceVie,
    }
}

/// Patrimoine actuel du périmètre, compte par compte (comptes actifs, valeur non nulle).
fn positions(store: &thunes_core::Store, scope: &Scope) -> Result<Vec<Position>> {
    let today = Local::now().date_naive();
    let db = store.dashboard(scope, today)?;
    let profile = store.finance_profile()?;
    let properties = store.list_properties()?;
    Ok(db
        .accounts
        .iter()
        .filter(|a| !a.account.archived && a.value_cents != 0)
        .map(|a| {
            let meta = profile.accounts.get(&a.account.id);
            let age_years = meta
                .and_then(|m| m.opened_on)
                .map(|o| (today - o).num_days().max(0) as f64 / 365.25);
            let annual_fee = meta.and_then(|m| m.annual_fee).unwrap_or_else(|| default_fee(a.account.kind));
            // Bien immobilier : valeur brute et capital restant dû, au prorata de la part détenue.
            let loan = properties.iter().find(|p| p.account_id == a.account.id).and_then(|p| p.loan.as_ref());
            let (value_cents, debt_by_year) = match loan {
                Some(loan) => {
                    let debt_at = |y: u32| {
                        let d = today.checked_add_months(Months::new(12 * y)).unwrap_or(today);
                        (loan.remaining_cents(d) as f64 * a.weight).round() as i64
                    };
                    let debts: Vec<i64> = (0..=60).map(debt_at).collect();
                    (a.value_cents + debts[0], debts)
                }
                None => (a.value_cents, vec![]),
            };
            Position {
                kind: a.account.kind,
                value_cents,
                // Base fiscale : le versé quand il est connu, sinon la valeur actuelle.
                invested_cents: a.invested_cents,
                age_years,
                annual_fee,
                debt_by_year,
            }
        })
        .collect())
}

#[tauri::command]
pub fn projection_context(state: State<'_, AppState>, scope: Option<Scope>) -> Result<ProjectionContext> {
    let scope = scope.unwrap_or_default();
    state.with_store(|s| {
        let scenarios = match s.get_setting(SCENARIOS_KEY)? {
            Some(json) => serde_json::from_str::<Vec<Scenario>>(&json).unwrap_or_default(),
            None => vec![],
        };
        Ok(ProjectionContext {
            positions: positions(s, &scope)?,
            defaults: AccountKind::ALL.iter().map(|k| (*k, projection::default_assumption(*k))).collect(),
            scenarios: if scenarios.is_empty() { vec![default_scenario()] } else { scenarios },
            ceilings: AccountKind::ALL
                .iter()
                .filter_map(|k| projection::deposit_ceiling_cents(*k).map(|c| (*k, c)))
                .collect(),
            rates_as_of: projection::RATES_AS_OF,
        })
    })
}

#[tauri::command]
pub fn save_scenarios(state: State<'_, AppState>, scenarios: Vec<Scenario>) -> Result<()> {
    let json = serde_json::to_string(&scenarios).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.set_setting(SCENARIOS_KEY, &json))
}

/// Calcule plusieurs scénarios d'un coup (pour la comparaison), hors du thread principal.
#[tauri::command]
pub async fn run_projections(
    state: State<'_, AppState>,
    scenarios: Vec<Scenario>,
    scope: Option<Scope>,
) -> Result<Vec<Projection>> {
    let scope = scope.unwrap_or_default();
    let positions = state.with_store(|s| positions(s, &scope))?;
    tauri::async_runtime::spawn_blocking(move || {
        scenarios.iter().map(|s| projection::project(&positions, s, PATHS)).collect()
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}
