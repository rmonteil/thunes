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
    /// Inflation de l'hypothèse générale (Réglages › Préférences).
    reference_inflation: f64,
    /// Tranche marginale actuelle du foyer (avis d'impôt ou estimation) et sa source.
    current_tmi: Option<f64>,
    current_tmi_from_notice: bool,
    /// Départs à la retraite prévus du périmètre (écran Retraite : source unique).
    retirement: Vec<RetirementMarker>,
}

/// Départ à la retraite d'une personne, repéré sur la courbe des projections.
#[derive(Serialize)]
pub struct RetirementMarker {
    person_id: i64,
    name: String,
    date: chrono::NaiveDate,
    age_months: u32,
    /// Pension nette mensuelle estimée, euros d'aujourd'hui.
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
            name: names.iter().find(|x| x.id == p.person_id).map(|x| x.name.clone()).unwrap_or_default(),
            date: p.planned.start,
            age_months: p.planned.age_months,
            monthly_net_cents: p.planned.monthly_net_cents,
            confidence: p.planned.confidence,
        })
        .collect())
}

/// Scénarios enregistrés. Ceux d'avant la v0.10 n'ont pas `inflation_custom` :
/// une inflation différente de l'hypothèse générale avait été choisie exprès.
fn load_scenarios(s: &thunes_core::Store, reference: f64) -> Result<Vec<Scenario>> {
    let Some(json) = s.get_setting(SCENARIOS_KEY)? else { return Ok(vec![]) };
    let raw: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();
    Ok(raw
        .into_iter()
        .filter_map(|v| {
            let legacy = v.get("inflation_custom").is_none();
            let mut sc: Scenario = serde_json::from_value(v).ok()?;
            if legacy {
                sc.inflation_custom = (sc.inflation - reference).abs() > 1e-9;
            }
            Some(with_reference(sc, reference))
        })
        .collect())
}

fn with_reference(mut sc: Scenario, reference: f64) -> Scenario {
    if !sc.inflation_custom {
        sc.inflation = reference;
    }
    sc
}

fn default_scenario() -> Scenario {
    Scenario {
        id: "actuel".into(),
        name: "Situation actuelle".into(),
        horizon_years: 20,
        inflation: 0.02,
        inflation_custom: false,
        monthly: BTreeMap::new(),
        contribution_growth: 0.0,
        assumptions: BTreeMap::new(),
        goal_cents: None,
        per_tmi: 0.11,
        per_deducted: true,
        couple: false,
        overflow_kind: AccountKind::AssuranceVie,
            usufruct_end_age: projection::DEFAULT_USUFRUCT_END_AGE,
    }
}

/// Patrimoine actuel du périmètre, compte par compte (comptes actifs, valeur non nulle).
fn positions(store: &thunes_core::Store, scope: &Scope) -> Result<Vec<Position>> {
    let today = Local::now().date_naive();
    let db = store.dashboard(scope, today)?;
    let profile = store.finance_profile()?;
    let properties = store.list_properties()?;
    let ownership = store.ownership()?;
    let persons = store.list_persons()?;
    let selected = scope.resolve_persons(&persons);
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
            let loan = properties.iter().find(|p| p.account_id == a.account.id).filter(|p| !p.loans.is_empty());
            let (value_cents, debt_by_year) = match loan {
                Some(prop) => {
                    // Tableau d'amortissement réel : différé, paliers, remboursements anticipés.
                    let debt_at = |y: u32| {
                        let d = today.checked_add_months(Months::new(12 * y)).unwrap_or(today);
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
                // Base fiscale : le versé quand il est connu, sinon la valeur actuelle.
                invested_cents: a.invested_cents,
                age_years,
                annual_fee,
                debt_by_year,
                fixed_rate: match (a.account.kind, meta.and_then(|m| m.opened_on)) {
                    (AccountKind::Pel, Some(o)) => Some(projection::pel_rate(o)),
                    _ => None,
                },
                // Bien démembré : la nue-propriété grandit avec l'âge de l'usufruitier.
                share_outlook: ownership.share_outlook(a.account.id, &selected, &persons, today, 60),
            }
        })
        .collect())
}

#[tauri::command]
pub fn projection_context(state: State<'_, AppState>, scope: Option<Scope>) -> Result<ProjectionContext> {
    let scope = scope.unwrap_or_default();
    state.with_store(|s| {
        let reference = s.finance_profile()?.inflation;
        let scenarios = load_scenarios(s, reference)?;
        let tax = crate::salary::household_tax(s, &scope, Local::now().date_naive())?.estimate;
        Ok(ProjectionContext {
            current_tmi: tax.as_ref().map(|t| t.marginal_rate),
            current_tmi_from_notice: tax.as_ref().is_some_and(|t| t.from_notice),
            positions: positions(s, &scope)?,
            defaults: AccountKind::ALL.iter().map(|k| (*k, projection::default_assumption(*k))).collect(),
            scenarios: if scenarios.is_empty() { vec![with_reference(default_scenario(), reference)] } else { scenarios },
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

#[tauri::command]
pub fn save_scenarios(state: State<'_, AppState>, scenarios: Vec<Scenario>) -> Result<()> {
    let json = serde_json::to_string(&scenarios).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.set_setting(SCENARIOS_KEY, &json))
}

/// Couple marié ou pacsé (statut connu, conjoint présent dans le foyer) :
/// abattement de l'assurance vie doublé à la sortie.
fn married_couple(s: &thunes_core::Store) -> Result<bool> {
    use thunes_core::life_insurance::Union;
    use thunes_core::people::Relation;
    let spouse = s.list_persons()?.iter().any(|p| p.relation == Relation::Conjoint && p.in_household && !p.archived && p.death_date.is_none());
    Ok(spouse && s.couple_union()?.is_some_and(|u| u.married() || u == Union::Pacse))
}

/// Calcule plusieurs scénarios d'un coup (pour la comparaison), hors du thread principal.
#[tauri::command]
pub async fn run_projections(
    state: State<'_, AppState>,
    scenarios: Vec<Scenario>,
    scope: Option<Scope>,
) -> Result<Vec<Projection>> {
    let scope = scope.unwrap_or_default();
    let (positions, reference, couple) = state.with_store(|s| Ok((positions(s, &scope)?, s.finance_profile()?.inflation, married_couple(s)?)))?;
    let scenarios: Vec<Scenario> = scenarios.into_iter().map(|sc| Scenario { couple, ..with_reference(sc, reference) }).collect();
    tauri::async_runtime::spawn_blocking(move || {
        scenarios.iter().map(|s| projection::project(&positions, s, PATHS)).collect()
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}
