//! Commandes des personnes, titulaires de comptes et donations.

use chrono::Local;
use serde::Serialize;
use tauri::State;
use thunes_core::Result;
use thunes_core::life_insurance::{self, Beneficiary, Contract, InsuredEstimate, Union};
use thunes_core::model::Cents;
use thunes_core::people::{Dismemberment, NewPerson, Owner, Person};
use thunes_core::transmission::{
    self, AllowanceStatus, Donation, DonationKind, GiftDeed, GiftLine, GiftSimulation, Kinship,
};

use crate::AppState;

#[tauri::command(async)]
pub fn list_persons(state: State<'_, AppState>) -> Result<Vec<Person>> {
    state.with_reader(|s| s.list_persons())
}

#[tauri::command(async)]
pub fn create_person(state: State<'_, AppState>, input: NewPerson) -> Result<Person> {
    state.with_store(|s| s.create_person(&input))
}

#[tauri::command(async)]
pub fn update_person(state: State<'_, AppState>, id: i64, input: NewPerson) -> Result<Person> {
    state.with_store(|s| s.update_person(id, &input))
}

#[tauri::command(async)]
pub fn delete_person(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_person(id))
}

#[tauri::command(async)]
pub fn get_account_owners(state: State<'_, AppState>, account_id: i64) -> Result<Vec<Owner>> {
    state.with_store(|s| s.account_owners(account_id))
}

#[tauri::command(async)]
pub fn set_account_owners(
    state: State<'_, AppState>,
    account_id: i64,
    owners: Vec<Owner>,
) -> Result<Vec<Owner>> {
    state.with_store(|s| s.set_account_owners(account_id, &owners))
}

#[derive(Serialize)]
pub struct TransmissionReport {
    donations: Vec<Donation>,
    allowances: Vec<AllowanceStatus>,
}

#[tauri::command(async)]
pub fn transmission_report(state: State<'_, AppState>) -> Result<TransmissionReport> {
    state.with_reader(|s| {
        let donations = s.list_donations()?;
        let allowances =
            transmission::allowances(&donations, &s.list_persons()?, Local::now().date_naive());
        Ok(TransmissionReport {
            donations,
            allowances,
        })
    })
}

#[tauri::command(async)]
pub fn save_donation(state: State<'_, AppState>, donation: Donation) -> Result<Donation> {
    state.with_store(|s| s.save_donation(&donation))
}

#[tauri::command(async)]
pub fn delete_donation(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_donation(id))
}

#[derive(Serialize)]
pub struct GiftPlan {
    status: AllowanceStatus,
    simulation: GiftSimulation,
}

/// « Si je donne X à Y aujourd'hui » : abattement restant et droits estimés.
#[tauri::command(async)]
pub fn simulate_gift(
    state: State<'_, AppState>,
    donor_id: i64,
    donee_id: i64,
    kinship: Kinship,
    kind: DonationKind,
    value_cents: Cents,
) -> Result<GiftPlan> {
    state.with_store(|s| {
        let today = Local::now().date_naive();
        let donations = s.list_donations()?;
        let pair: Vec<&Donation> = donations
            .iter()
            .filter(|d| d.donor_id == donor_id && d.donee_id == donee_id)
            .collect();
        let persons = s.list_persons()?;
        let mut status = transmission::status(donor_id, donee_id, kinship, &pair, &persons, today);
        transmission::cap_housing_left(&mut status, &donations, &persons, today);
        Ok(GiftPlan {
            status,
            simulation: transmission::simulate(
                kinship,
                kind,
                &pair,
                value_cents,
                today,
                donor_id,
                donee_id,
                &persons,
            ),
        })
    })
}

#[derive(Serialize)]
pub struct LifeInsuranceReport {
    contracts: Vec<Contract>,
    estimates: Vec<InsuredEstimate>,
    /// Statut du couple ; `None` s'il n'a pas été précisé.
    couple_union: Option<Union>,
}

/// Clauses bénéficiaires et estimation « si le décès survenait aujourd'hui ».
/// `absent` : personnes supposées prédécédées ou qui renoncent.
#[tauri::command(async)]
pub fn life_insurance_report(
    state: State<'_, AppState>,
    absent: Vec<i64>,
) -> Result<LifeInsuranceReport> {
    state.with_store(|s| {
        Ok(LifeInsuranceReport {
            contracts: s.life_contracts()?,
            estimates: s.life_estimate(Local::now().date_naive(), &absent)?,
            couple_union: s.couple_union()?,
        })
    })
}

/// Droits de succession hors assurance vie de « Moi » et du conjoint, aujourd'hui.
#[tauri::command(async)]
pub fn succession_report(
    state: State<'_, AppState>,
) -> Result<Vec<thunes_core::life_insurance::SuccessionEstimate>> {
    state.with_store(|s| s.succession_estimates(Local::now().date_naive(), &[]))
}

#[tauri::command(async)]
pub fn couple_union(state: State<'_, AppState>) -> Result<Option<Union>> {
    state.with_store(|s| s.couple_union())
}

#[tauri::command(async)]
pub fn set_couple_union(state: State<'_, AppState>, union: Option<Union>) -> Result<()> {
    state.with_store(|s| s.set_couple_union(union))
}

#[tauri::command(async)]
pub fn save_life_contract(state: State<'_, AppState>, contract: Contract) -> Result<Contract> {
    state.with_store(|s| s.save_life_contract(&contract))
}

/// Clause type des assureurs (conjoint, à défaut enfants, à défaut héritiers).
#[tauri::command(async)]
pub fn standard_clause(state: State<'_, AppState>, insured_id: i64) -> Result<Vec<Beneficiary>> {
    state.with_store(|s| {
        let persons = s.list_persons()?;
        let insured = s.get_person(insured_id)?;
        Ok(life_insurance::standard_clause(&insured, &persons))
    })
}

/// Ce que chaque bénéficiaire reçoit et paierait, avant d'enregistrer une donation.
#[tauri::command(async)]
pub fn plan_gift(state: State<'_, AppState>, deed: GiftDeed) -> Result<Vec<GiftLine>> {
    state.with_store(|s| s.plan_gift(&deed))
}

/// Enregistre une donation (une ligne par bénéficiaire) et met à jour les titulaires du bien.
#[tauri::command(async)]
pub fn record_gift(state: State<'_, AppState>, deed: GiftDeed) -> Result<Vec<Donation>> {
    state.with_store(|s| s.record_gift(&deed))
}

/// Démembrement d'un compte ou d'un bien aujourd'hui, et ses prochaines étapes.
#[tauri::command(async)]
pub fn account_dismemberment(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<Option<Dismemberment>> {
    state.with_store(|s| {
        Ok(s.ownership()?
            .dismemberment(account_id, &s.list_persons()?, Local::now().date_naive()))
    })
}
