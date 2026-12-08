//! Commandes des projections : situation de départ, scénarios enregistrés, calcul.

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
    /// Inflation générale (réglée dans les Projections, vaut partout).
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

/// Scénarios enregistrés. L'inflation est une seule hypothèse, réglée dans les
/// Projections et appliquée partout : un scénario qui gardait la sienne
/// (`inflation_custom`, avant la v0.56) reprend l'hypothèse générale.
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

/// « Situation actuelle » enregistrée avant la v0.56 : toute l'épargne sur un
/// Livret A déjà plein (le moteur la redirigeait, mais l'écran affichait le
/// contraire). Ce cas précis, celui de l'ancien scénario de départ, passe sur
/// l'enveloppe de débordement ; un scénario modifié à la main n'est pas touché.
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

/// Scénario de départ : « si tu continues comme aujourd'hui ». L'épargne mesurée
/// par Thunes, moins le capital de crédit remboursé (déjà porté par le tableau
/// d'amortissement), remplit d'abord ce qui reste sous le plafond du Livret A
/// (étalé sur un an), puis va sur l'enveloppe de débordement (assurance vie par
/// défaut). Un Livret A déjà plein ne reçoit rien.
fn default_scenario(
    monthly_savings_cents: i64,
    livret_a_room_cents: i64,
    per_exit_tmi: f64,
) -> Scenario {
    let mut monthly = BTreeMap::new();
    let saved = (monthly_savings_cents.max(0) as f64 / 1_000.0).round() as i64 * 1_000;
    let overflow = AccountKind::AssuranceVie;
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

/// Patrimoine actuel du périmètre, compte par compte (comptes actifs, valeur non nulle).
fn positions(store: &thunes_core::Store, scope: &Scope) -> Result<Vec<Position>> {
    let today = Local::now().date_naive();
    let db = store.dashboard(scope, today)?;
    let profile = store.finance_profile()?;
    let properties = store.list_properties()?;
    let ownership = store.ownership()?;
    let persons = store.list_persons()?;
    let selected = scope.resolve_persons(&persons);
    let line_fees = store.line_fees(today)?;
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
            // Bien immobilier : valeur brute et capital restant dû, au prorata de la part détenue.
            let loan = properties
                .iter()
                .find(|p| p.account_id == a.account.id)
                .filter(|p| !p.loans.is_empty());
            let (value_cents, debt_by_year) = match loan {
                Some(prop) => {
                    // Tableau d'amortissement réel : différé, paliers, remboursements anticipés.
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
        // Tranche à la sortie du PER : même estimation que le conseil PER.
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

/// Couple marié ou pacsé (statut connu, conjoint présent dans le foyer) :
/// abattement de l'assurance vie doublé à la sortie.
fn married_couple(s: &thunes_core::Store) -> Result<bool> {
    use thunes_core::life_insurance::Union;
    use thunes_core::people::Relation;
    let spouse = s.list_persons()?.iter().any(|p| {
        p.relation == Relation::Conjoint && p.in_household && !p.archived && p.death_date.is_none()
    });
    Ok(spouse
        && s.couple_union()?
            .is_some_and(|u| u.married() || u == Union::Pacse))
}

/// Calcule plusieurs scénarios d'un coup (pour la comparaison), hors du thread principal.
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
        // Un scénario par cœur : les simulations sont indépendantes (voir l'audit de performances).
        std::thread::scope(|scope| {
            let handles: Vec<_> = scenarios
                .iter()
                .map(|s| scope.spawn(|| projection::project(&positions, s, PATHS)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("simulation interrompue"))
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
    fn livret_a_plein_tout_va_sur_l_assurance_vie() {
        let sc = default_scenario(1_630_00, -4_300_00, 0.11);
        assert_eq!(sc.monthly.get(&AccountKind::LivretA), None);
        assert_eq!(sc.monthly.get(&AccountKind::AssuranceVie), Some(&1_630_00));
        assert_eq!(sc.per_tmi, 0.11);
    }

    #[test]
    fn livret_a_rempli_sur_un_an_puis_le_reste() {
        // 6 000 € de place : 500 € par mois sur le Livret A, le reste ailleurs.
        let sc = default_scenario(800_00, 6_000_00, 0.11);
        assert_eq!(sc.monthly.get(&AccountKind::LivretA), Some(&500_00));
        assert_eq!(sc.monthly.get(&AccountKind::AssuranceVie), Some(&300_00));
        assert_eq!(sc.per_tmi, 0.11);
    }

    #[test]
    fn ancien_scenario_de_depart_sur_livret_plein() {
        let mut old = default_scenario(0, 0, 0.11);
        old.monthly.insert(AccountKind::LivretA, 1_630_00);
        let fixed = fix_full_livret(old.clone(), -4_300_00);
        assert_eq!(
            fixed.monthly.get(&AccountKind::AssuranceVie),
            Some(&1_630_00)
        );
        assert_eq!(fixed.monthly.get(&AccountKind::LivretA), None);
        // Livret A pas plein, ou scénario modifié : rien ne bouge.
        assert_eq!(fix_full_livret(old.clone(), 5_000_00).monthly, old.monthly);
        let mut custom = old.clone();
        custom.id = "x".into();
        assert_eq!(fix_full_livret(custom.clone(), -1).monthly, custom.monthly);
    }
}
