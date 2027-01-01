//! Commands for people, account holders and donations.

use chrono::Local;
use serde::Serialize;
use tauri::State;
use thunes_core::Result;
use thunes_core::death_cover::{CoverView, DeathCover};
use thunes_core::life_insurance::{self, Beneficiary, Contract, InsuredEstimate, Union};
use thunes_core::model::Cents;
use thunes_core::people::{Dismemberment, NewPerson, Owner, Person};
use thunes_core::store::PersonPhoto;
use thunes_core::transmission::{
    Bequest,
    self, AllowanceStatus, Donation, DonationKind, GiftDeed, GiftLine, GiftSimulation, Kinship,
};

use crate::AppState;

#[tauri::command(async)]
pub fn list_persons(state: State<'_, AppState>) -> Result<Vec<Person>> {
    state.with_reader(|s| s.list_persons())
}

/// Kinship of every pair of people: `(from, to, kinship)`.
#[tauri::command(async)]
pub fn person_kinships(state: State<'_, AppState>) -> Result<Vec<(i64, i64, Kinship)>> {
    state.with_reader(|s| Ok(transmission::kinship_matrix(&s.list_persons()?)))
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
    reversion: Option<bool>,
    since: Option<chrono::NaiveDate>,
) -> Result<Vec<Owner>> {
    state.with_store(|s| {
        let saved = match since {
            Some(d) => s.set_account_owners_since(account_id, &owners, d)?,
            None => s.set_account_owners(account_id, &owners)?,
        };
        if let Some(r) = reversion {
            s.set_usufruct_reversion(account_id, r)?;
        }
        Ok(saved)
    })
}

#[derive(Serialize)]
pub struct OwnerPeriod {
    until: chrono::NaiveDate,
    owners: Vec<Owner>,
}

/// Earlier holders of an account, oldest first.
#[tauri::command(async)]
pub fn get_owner_periods(state: State<'_, AppState>, account_id: i64) -> Result<Vec<OwnerPeriod>> {
    state.with_reader(|s| {
        Ok(s.owner_periods(account_id)?
            .into_iter()
            .map(|(until, owners)| OwnerPeriod { until, owners })
            .collect())
    })
}

#[tauri::command(async)]
pub fn delete_owner_period(
    state: State<'_, AppState>,
    account_id: i64,
    until: chrono::NaiveDate,
) -> Result<()> {
    state.with_store(|s| s.delete_owner_period(account_id, until))
}

/// Whether a dismembered account carries a reversion-of-usufruct clause.
#[tauri::command(async)]
pub fn get_usufruct_reversion(state: State<'_, AppState>, account_id: i64) -> Result<bool> {
    state.with_reader(|s| s.usufruct_reversion(account_id))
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
        let allowances = transmission::household_pairs(
            &donations,
            &s.list_persons()?,
            s.couple_union()?,
            Local::now().date_naive(),
        );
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
pub fn list_bequests(state: State<'_, AppState>) -> Result<Vec<Bequest>> {
    state.with_reader(|s| s.list_bequests())
}

#[tauri::command(async)]
pub fn save_bequest(state: State<'_, AppState>, bequest: Bequest) -> Result<Bequest> {
    state.with_store(|s| s.save_bequest(&bequest))
}

#[tauri::command(async)]
pub fn delete_bequest(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_bequest(id))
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

/// « If I give X to Y today »: remaining allowance and estimated duties.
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
        let room = transmission::cash_room(&donations, donor_id, donee_id, &persons, today);
        let mut status =
            transmission::status(donor_id, donee_id, kinship, &pair, &persons, today, room);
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
                room,
            ),
        })
    })
}

#[derive(Serialize)]
pub struct LifeInsuranceReport {
    contracts: Vec<Contract>,
    estimates: Vec<InsuredEstimate>,
    /// The couple's status; `None` if it hasn't been specified.
    couple_union: Option<Union>,
}

/// Beneficiary clauses and estimate « if death occurred today ».
/// `absent`: people assumed to have predeceased or who waive their share.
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

/// Inheritance duties excluding life insurance for « Moi » (me) and the spouse, today.
#[tauri::command(async)]
pub fn succession_report(
    state: State<'_, AppState>,
) -> Result<Vec<thunes_core::life_insurance::SuccessionEstimate>> {
    state.with_store(|s| s.succession_estimates(Local::now().date_naive(), &[]))
}

/// Each death of the couple, then both: estate, marriage contract, life insurance,
/// lifetime gifts and duties for every person, with the spouse's options compared.
#[tauri::command(async)]
pub fn transmission_overview(
    state: State<'_, AppState>,
    years: Option<u32>,
    renounced: Option<Vec<i64>>,
) -> Result<thunes_core::store::TransmissionOverview> {
    state.with_reader(|s| {
        s.transmission_overview_in(
            Local::now().date_naive(),
            years.unwrap_or(0).min(50),
            &renounced.unwrap_or_default(),
        )
    })
}

/// Gift to the last survivor or will, and the spouse's option to simulate.
#[tauri::command(async)]
pub fn set_couple_setup(
    state: State<'_, AppState>,
    provision: bool,
    option: Option<thunes_core::succession::SpouseOption>,
) -> Result<()> {
    state.with_store(|s| {
        s.set_couple_provision(provision)?;
        s.set_spouse_option(option)
    })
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

/// Insurers' standard clause (spouse, failing that children, failing that heirs).
#[tauri::command(async)]
pub fn standard_clause(state: State<'_, AppState>, insured_id: i64) -> Result<Vec<Beneficiary>> {
    state.with_store(|s| {
        let persons = s.list_persons()?;
        let insured = s.get_person(insured_id)?;
        Ok(life_insurance::standard_clause(&insured, &persons))
    })
}

/// What each beneficiary receives and would pay, before recording a donation.
#[tauri::command(async)]
pub fn plan_gift(state: State<'_, AppState>, deed: GiftDeed) -> Result<Vec<GiftLine>> {
    state.with_store(|s| s.plan_gift(&deed))
}

/// Records a donation (one line per beneficiary) and updates the asset's owners.
#[tauri::command(async)]
pub fn record_gift(state: State<'_, AppState>, deed: GiftDeed) -> Result<Vec<Donation>> {
    state.with_store(|s| s.record_gift(&deed))
}

/// Démembrement (split ownership) of an account or asset today, and its next steps.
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

#[tauri::command(async)]
pub fn person_photos(state: State<'_, AppState>) -> Result<Vec<PersonPhoto>> {
    state.with_reader(|s| s.person_photos())
}

/// Sets a person's photo. The UI sends the picture it cropped as a `data:` URL
/// (or bare base64); the core re-crops, shrinks and re-encodes it anyway.
#[tauri::command(async)]
pub fn set_person_photo(
    state: State<'_, AppState>,
    person_id: i64,
    image: String,
) -> Result<PersonPhoto> {
    use base64::Engine;
    let b64 = image.split_once(',').map_or(image.as_str(), |(_, b)| b);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|_| thunes_core::Error::Invalid("photo illisible".into()))?;
    state.with_store(|s| s.set_person_photo(person_id, &bytes))
}

#[tauri::command(async)]
pub fn delete_person_photo(state: State<'_, AppState>, person_id: i64) -> Result<()> {
    state.with_store(|s| s.delete_person_photo(person_id))
}

#[derive(Serialize)]
pub struct DeathCoverReport {
    covers: Vec<CoverView>,
    /// `(person, yearly amount)`: employee prévoyance contributions on the payslips
    /// of the last twelve months.
    provident: Vec<(i64, Cents)>,
}

/// Death covers (prévoyance) with what they would pay today.
#[tauri::command(async)]
pub fn death_cover_report(state: State<'_, AppState>) -> Result<DeathCoverReport> {
    let today = Local::now().date_naive();
    state.with_reader(|s| {
        Ok(DeathCoverReport {
            covers: s.death_cover_views(today)?,
            provident: s.provident_contributions(today)?,
        })
    })
}

#[tauri::command(async)]
pub fn save_death_cover(state: State<'_, AppState>, cover: DeathCover) -> Result<i64> {
    state.with_store(|s| s.save_death_cover(&cover))
}

#[tauri::command(async)]
pub fn delete_death_cover(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_death_cover(id))
}
