//! Commandes des projections : situation de départ, scénarios enregistrés, calcul.

use std::collections::BTreeMap;

use chrono::Local;
use serde::Serialize;
use tauri::State;
use thunes_core::model::AccountKind;
use thunes_core::projection::{self, Assumption, Position, Projection, Scenario};
use thunes_core::{Error, Result, analytics};

use crate::AppState;

const SCENARIOS_KEY: &str = "projection.scenarios";
/// Trajectoires simulées : assez pour des percentiles stables, calcul < 100 ms.
const PATHS: u32 = 3_000;

#[derive(Serialize)]
pub struct ProjectionContext {
    positions: Vec<Position>,
    defaults: BTreeMap<AccountKind, Assumption>,
    scenarios: Vec<Scenario>,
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
    }
}

/// Patrimoine actuel regroupé par type d'enveloppe (comptes actifs, valeur > 0).
fn positions(store: &thunes_core::Store) -> Result<Vec<Position>> {
    let db = analytics::dashboard(
        &store.list_accounts()?,
        &store.all_valuations()?,
        &store.list_properties()?,
        Local::now().date_naive(),
    );
    // Base fiscale : le versé quand il est connu, sinon la valeur actuelle.
    let mut by_kind: BTreeMap<AccountKind, (i64, i64)> = BTreeMap::new();
    for a in db.accounts.iter().filter(|a| !a.account.archived && a.value_cents > 0) {
        let e = by_kind.entry(a.account.kind).or_insert((0, 0));
        e.0 += a.value_cents;
        e.1 += a.invested_cents.unwrap_or(a.value_cents);
    }
    Ok(by_kind
        .into_iter()
        .map(|(kind, (value, invested))| Position { kind, value_cents: value, invested_cents: Some(invested) })
        .collect())
}

#[tauri::command]
pub fn projection_context(state: State<'_, AppState>) -> Result<ProjectionContext> {
    state.with_store(|s| {
        let scenarios = match s.get_setting(SCENARIOS_KEY)? {
            Some(json) => serde_json::from_str::<Vec<Scenario>>(&json).unwrap_or_default(),
            None => vec![],
        };
        Ok(ProjectionContext {
            positions: positions(s)?,
            defaults: AccountKind::ALL.iter().map(|k| (*k, projection::default_assumption(*k))).collect(),
            scenarios: if scenarios.is_empty() { vec![default_scenario()] } else { scenarios },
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
) -> Result<Vec<Projection>> {
    let positions = state.with_store(positions)?;
    tauri::async_runtime::spawn_blocking(move || {
        scenarios.iter().map(|s| projection::project(&positions, s, PATHS)).collect()
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}
