//! Storage of beneficiary clauses (assurance vie / life insurance, PER).

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use std::collections::HashMap;

use crate::life_insurance::{
    self, Beneficiary, Context, Contract, ContractInput, Estate, Exemption, InsuredEstimate,
    SuccessionEstimate, Union, Unwind,
};
use crate::model::Cents;
use crate::projection::Growth;
use crate::finance::profile::AccountMeta;
use crate::model::{Account, AccountKind, Valuation};
use crate::people::Right;
use crate::people::{Person, Relation, Scope};
use crate::realestate::Acquisition;
use crate::succession::{self, CoupleSetup, SpouseOption};
use crate::transmission::Kinship;

const UNION_KEY: &str = "couple_union";
/// "1" when a gift to the last survivor (married) or a will (PACS, cohabiting) exists.
const PROVISION_KEY: &str = "couple_provision";
/// The surviving spouse's option to simulate (`SpouseOption` value).
const SPOUSE_OPTION_KEY: &str = "spouse_option";

/// Accounts that carry a beneficiary clause. A PER held on a securities account
/// (« PER bancaire ») has none: it is part of the estate (service-public F34982).
pub fn has_clause(kind: AccountKind, meta: Option<&AccountMeta>) -> bool {
    match kind {
        AccountKind::LifeInsurance => true,
        AccountKind::Per => !meta.is_some_and(|m| m.securities_per),
        _ => false,
    }
}

impl Store {
    fn clause_account(&self, account: &Account) -> Result<()> {
        let meta = self.finance_profile()?.accounts;
        if has_clause(account.kind, meta.get(&account.id)) {
            return Ok(());
        }
        Err(Error::Invalid(
            "seuls l'assurance vie et le PER d'assurance ont une clause bénéficiaire".into(),
        ))
    }

    /// A contract's clause; an empty clause (insured = holder) if there is none yet.
    pub fn life_contract(&self, account_id: i64) -> Result<Contract> {
        let account = self.get_account(account_id)?;
        self.clause_account(&account)?;
        let row = self
            .conn
            .query_row(
                "SELECT insured_id, clause_text, premiums_before_70_cents, premiums_after_70_cents, reviewed_on,
                    co_insured_id, unwind, uc_share_bp, premiums_before_1998_cents
                 FROM life_contracts WHERE account_id = ?1",
                [account_id],
                |r| {
                    let reviewed: Option<String> = r.get(4)?;
                    let unwind: String = r.get(6)?;
                    Ok(Contract {
                        co_insured_id: r.get(5)?,
                        unwind: Unwind::parse(&unwind),
                        uc_share_bp: r.get(7)?,
                        account_id,
                        insured_id: r.get(0)?,
                        clause_text: r.get(1)?,
                        premiums_before_70_cents: r.get(2)?,
                        premiums_after_70_cents: r.get(3)?,
                        premiums_before_1998_cents: r.get(8)?,
                        reviewed_on: reviewed.map(|d| parse_date(4, &d)).transpose()?,
                        beneficiaries: vec![],
                    })
                },
            )
            .optional()?;
        let Some(mut c) = row else {
            // default insured: the first holder with full ownership
            let insured = self
                .account_owners(account_id)?
                .into_iter()
                .find(|o| o.right == Right::FullOwnership)
                .map_or(self.me()?, |o| o.person_id);
            return Ok(Contract {
                account_id,
                insured_id: insured,
                clause_text: String::new(),
                premiums_before_70_cents: None,
                premiums_after_70_cents: None,
                premiums_before_1998_cents: None,
                reviewed_on: None,
                beneficiaries: vec![],
                co_insured_id: None,
                unwind: Unwind::FirstDeath,
                uc_share_bp: None,
            });
        };
        let mut stmt = self.conn.prepare(
            "SELECT rank, person_id, label, kinship, share_bp, right, birth_date, accepted, exemption, disabled, represented
             FROM life_beneficiaries WHERE account_id = ?1 ORDER BY rank, id",
        )?;
        let rows = stmt.query_map([account_id], |r| {
            let kinship: String = r.get(3)?;
            let right: String = r.get(5)?;
            let birth: Option<String> = r.get(6)?;
            Ok(Beneficiary {
                rank: r.get(0)?,
                person_id: r.get(1)?,
                label: r.get(2)?,
                kinship: Kinship::parse(&kinship),
                share_bp: r.get(4)?,
                right: Right::parse(&right),
                birth_date: birth.map(|d| parse_date(6, &d)).transpose()?,
                accepted: r.get(7)?,
                exemption: Exemption::parse(&r.get::<_, String>(8)?),
                disabled: r.get(9)?,
                represented: r.get(10)?,
            })
        })?;
        c.beneficiaries = rows.collect::<std::result::Result<_, _>>()?;
        Ok(c)
    }

    /// Clauses of all active contracts (assurance vie and PER).
    pub fn life_contracts(&self) -> Result<Vec<Contract>> {
        let meta = self.finance_profile()?.accounts;
        self.list_accounts()?
            .into_iter()
            .filter(|a| !a.archived && has_clause(a.kind, meta.get(&a.id)))
            .map(|a| self.life_contract(a.id))
            .collect()
    }

    pub fn save_life_contract(&self, c: &Contract) -> Result<Contract> {
        c.validate()?;
        let account = self.get_account(c.account_id)?;
        self.clause_account(&account)?;
        self.get_person(c.insured_id)?;
        if let Some(id) = c.co_insured_id {
            self.get_person(id)?;
        }
        for b in &c.beneficiaries {
            if let Some(id) = b.person_id {
                self.get_person(id)?;
            }
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO life_contracts (account_id, insured_id, clause_text, premiums_before_70_cents,
                premiums_after_70_cents, reviewed_on, co_insured_id, unwind, uc_share_bp, premiums_before_1998_cents)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(account_id) DO UPDATE SET insured_id = ?2, clause_text = ?3,
                premiums_before_70_cents = ?4, premiums_after_70_cents = ?5, reviewed_on = ?6,
                co_insured_id = ?7, unwind = ?8, uc_share_bp = ?9, premiums_before_1998_cents = ?10",
            params![
                c.account_id,
                c.insured_id,
                c.clause_text.trim(),
                c.premiums_before_70_cents,
                c.premiums_after_70_cents,
                c.reviewed_on.map(|d| d.to_string()),
                c.co_insured_id,
                if c.co_insured_id.is_some() { c.unwind.as_str() } else { Unwind::FirstDeath.as_str() },
                c.uc_share_bp,
                c.premiums_before_1998_cents
            ],
        )?;
        tx.execute(
            "DELETE FROM life_beneficiaries WHERE account_id = ?1",
            [c.account_id],
        )?;
        for b in &c.beneficiaries {
            tx.execute(
                "INSERT INTO life_beneficiaries (account_id, rank, person_id, label, kinship, share_bp, right,
                    birth_date, accepted, exemption, disabled, represented)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    c.account_id,
                    b.rank,
                    b.person_id,
                    if b.person_id.is_some() { "" } else { b.label.trim() },
                    b.kinship.as_str(),
                    b.share_bp,
                    b.right.as_str(),
                    b.birth_date.map(|d| d.to_string()),
                    b.accepted,
                    b.exemption.as_str(),
                    b.disabled,
                    b.represented
                ],
            )?;
        }
        tx.commit()?;
        self.life_contract(c.account_id)
    }

    /// Estimate on the death of each insured person, at a date (contract values at that date).
    pub fn life_estimate(&self, date: NaiveDate, absent: &[i64]) -> Result<Vec<InsuredEstimate>> {
        self.life_estimate_with(date, absent, None)
    }

    /// Same, with every account grown to the date (a death later on).
    pub(super) fn life_estimate_with(
        &self,
        date: NaiveDate,
        absent: &[i64],
        growth: Option<&Growth>,
    ) -> Result<Vec<InsuredEstimate>> {
        let contracts = self.life_contracts()?;
        let accounts = self.list_accounts()?;
        let meta = self.finance_profile()?.accounts;
        let valuations: Vec<Vec<Valuation>> = contracts
            .iter()
            .map(|c| self.list_valuations(c.account_id))
            .collect::<Result<_>>()?;
        let inputs: Vec<ContractInput<'_>> = contracts
            .iter()
            .zip(&valuations)
            .filter_map(|(c, vals)| {
                let a = accounts.iter().find(|a| a.id == c.account_id)?;
                // valuations sorted from most recent to oldest
                let value = vals
                    .iter()
                    .find(|v| v.date <= date)
                    .map_or(0, |v| v.value_cents);
                let value = growth.map_or(value, |g| {
                    (value as f64 * g.factor(c.account_id)).round() as Cents
                });
                Some(ContractInput {
                    contract: c,
                    name: a.name.clone(),
                    kind: a.kind,
                    value_cents: value,
                    valuations: vals,
                    opened_on: meta.get(&c.account_id).and_then(|m| m.opened_on),
                    cover: None,
                })
            })
            .collect();
        // death covers (prévoyance) in force at the date: paid like a life insurance
        let covers = self.death_cover_contracts(date)?;
        let mut inputs = inputs;
        inputs.extend(super::death_cover::cover_inputs(&covers));
        let persons = self.list_persons()?;
        let ctx = self.life_context(&contracts, &inputs, &persons, date, absent, growth)?;
        Ok(life_insurance::estimate(
            &inputs,
            &persons,
            &self.list_donations()?,
            date,
            absent,
            &ctx,
        ))
    }

    /// Growth of every account from `from` to `to`, at its expected return.
    pub fn growth(&self, from: NaiveDate, to: NaiveDate) -> Result<Growth> {
        let meta = self.finance_profile()?.accounts;
        Ok(Growth {
            years: (to - from).num_days().max(0) as f64 / 365.25,
            rates: self
                .list_accounts()?
                .iter()
                .map(|a| (a.id, crate::projection::expected_rate(a.kind, meta.get(&a.id), from)))
                .collect(),
        })
    }

    /// Is the couple taxed jointly? Married or PACS, spouse present in the household.
    pub fn joint_taxation(&self) -> Result<bool> {
        let spouse = self.list_persons()?.iter().any(|p| {
            p.relation == crate::people::Relation::Spouse
                && p.in_household
                && !p.archived
                && p.death_date.is_none()
        });
        Ok(spouse
            && self
                .couple_union()?
                .is_some_and(|u| u.married() || u == Union::CivilPartnership))
    }

    /// Union status of the "Moi" (me) / spouse couple, if it has been specified.
    pub fn couple_union(&self) -> Result<Option<Union>> {
        Ok(self.get_setting(UNION_KEY)?.and_then(|s| Union::parse(&s)))
    }

    pub fn set_couple_union(&self, union: Option<Union>) -> Result<()> {
        self.set_setting(UNION_KEY, union.map_or("", Union::as_str))
    }

    /// The couple's status, provision (gift to the last survivor or will) and the
    /// spouse's option: everything the devolution needs.
    pub fn couple_setup(&self) -> Result<CoupleSetup> {
        Ok(CoupleSetup {
            union: self.couple_union()?,
            provision: self.get_setting(PROVISION_KEY)?.as_deref() == Some("1"),
            option: self
                .get_setting(SPOUSE_OPTION_KEY)?
                .and_then(|s| SpouseOption::parse(&s)),
        })
    }

    pub fn set_couple_provision(&self, provision: bool) -> Result<()> {
        self.set_setting(PROVISION_KEY, if provision { "1" } else { "" })
    }

    pub fn set_spouse_option(&self, option: Option<SpouseOption>) -> Result<()> {
        self.set_setting(SPOUSE_OPTION_KEY, option.map_or("", SpouseOption::as_str))
    }

    /// Inheritance outside assurance vie for each insured person, and the couple's status.
    fn life_context(
        &self,
        contracts: &[Contract],
        inputs: &[ContractInput<'_>],
        persons: &[Person],
        date: NaiveDate,
        absent: &[i64],
        growth: Option<&Growth>,
    ) -> Result<Context> {
        let mut ids: Vec<i64> = contracts
            .iter()
            .flat_map(|c| std::iter::once(c.insured_id).chain(c.co_insured_id))
            .collect();
        // "Moi" and the spouse: their estate is estimated even without a contract
        ids.extend(
            persons
                .iter()
                .filter(|p| {
                    matches!(p.relation, Relation::Me | Relation::Spouse)
                        && !p.archived
                        && p.alive_at(date)
                })
                .map(|p| p.id),
        );
        ids.sort_unstable();
        ids.dedup();
        let setup = self.couple_setup()?;
        let estates = self.estates(&ids, inputs, persons, date, absent, &setup, growth)?;
        Ok(Context {
            union: setup.union,
            estates,
        })
    }

    /// Taxable net estate outside assurance vie for each person, if they died at the date.
    pub(super) fn estates(
        &self,
        ids: &[i64],
        inputs: &[ContractInput<'_>],
        persons: &[Person],
        date: NaiveDate,
        absent: &[i64],
        setup: &CoupleSetup,
        growth: Option<&Growth>,
    ) -> Result<HashMap<i64, Estate>> {
        let union = setup.union;
        // an absent (predeceased) person does not inherit (simplification: someone renouncing the clause would remain an heir)
        let present: Vec<Person> = persons
            .iter()
            .filter(|p| !absent.contains(&p.id))
            .cloned()
            .collect();
        let couple: Vec<i64> = persons
            .iter()
            .filter(|p| matches!(p.relation, Relation::Me | Relation::Spouse))
            .map(|p| p.id)
            .collect();
        // a spouse already dead (simulated): the community was dissolved on their death;
        // the survivor still owns their half, but nothing goes by the marriage contract
        let couple_alive = !couple.iter().any(|id| absent.contains(id));
        let meta = self.finance_profile()?.accounts;
        let ownership = self.ownership()?;
        let dashboard = self.dashboard(&Scope::default(), date)?;
        let properties = self.list_properties()?;
        let bequests = self.list_bequests()?;
        let mut estates = HashMap::new();
        // participation in acquests: the claim needs both spouses' estates
        let participation = union == Some(Union::MarriedParticipation)
            && couple_alive
            && couple.len() == 2
            && couple.iter().any(|c| ids.contains(c))
            && couple.iter().all(|c| {
                persons
                    .iter()
                    .find(|p| p.id == *c)
                    .is_some_and(|p| !p.archived && p.alive_at(date))
            });
        let mut all_ids: Vec<i64> = ids.to_vec();
        if participation {
            for c in &couple {
                if !all_ids.contains(c) {
                    all_ids.push(*c);
                }
            }
        }
        for &id in &all_ids {
            let Some(p) = persons.iter().find(|p| p.id == id) else {
                continue;
            };
            let devolution = succession::devolution(p, &present, setup, date);
            if devolution.heirs.is_empty() {
                continue;
            }
            // Who still lives in the main home after the death: spouse, partner, minor
            // child, or adult child protected or disabled (F14198).
            let survivor_at_home = present.iter().any(|q| {
                q.id != id
                    && !q.archived
                    && q.alive_at(date)
                    && q.in_household
                    && (matches!(q.relation, Relation::Me | Relation::Spouse)
                        && union != Some(Union::Cohabiting)
                        || q.relation == Relation::Child
                            && (q.disabled || q.age_at(date).is_some_and(|a| a < 18)))
            });
            // community property: the spouses' fully-owned assets are common, half each
            // (only acquired ones under the legal regime: a property received by gift or
            // inheritance stays its owner's own); with full attribution, the deceased's
            // half goes to the survivor through the marriage contract, outside the estate.
            let community =
                union.is_some_and(Union::community) && couple.contains(&id) && couple.len() == 2;
            let full_attribution =
                community && couple_alive && union == Some(Union::MarriedUniversalFull);
            let mut e = Estate {
                heirs: devolution
                    .heirs
                    .iter()
                    .map(|h| (h.person_id, h.value))
                    .collect(),
                complete: devolution.complete,
                devolution: Some(devolution),
                ..Default::default()
            };
            for a in dashboard
                .accounts
                .iter()
                .filter(|a| !a.account.archived && !has_clause(a.account.kind, meta.get(&a.account.id)))
            {
                // a death later on: the account grown at its expected return (a
                // property: its gross value, the loan following its own schedule)
                let g = growth.map_or(1.0, |g| g.factor(a.account.id));
                let full_value_cents = match properties.iter().find(|pr| pr.account_id == a.account.id) {
                    Some(pr) if g != 1.0 => {
                        let debt = pr.loan_remaining_cents(date);
                        ((a.full_value_cents + debt) as f64 * g).round() as Cents - debt
                    }
                    _ if g != 1.0 && a.full_value_cents > 0 => {
                        (a.full_value_cents as f64 * g).round() as Cents
                    }
                    _ => a.full_value_cents,
                };
                let us_rate = ownership.usufruct_rate_of(a.account.id, persons, date);
                let owners = ownership.owners_of(a.account.id);
                let property = properties.iter().find(|pr| pr.account_id == a.account.id);
                // legal community: own assets (received by gift or inheritance, held
                // before the marriage) are not shared
                let own_property = union == Some(Union::MarriedCommunity)
                    && (property.is_some_and(|pr| pr.acquisition != Acquisition::Purchase)
                        || meta.get(&a.account.id).is_some_and(|m| m.own_property));
                let pooled = community && !own_property;
                let mut factor = 0.0;
                if pooled {
                    let common: u32 = owners
                        .iter()
                        .filter(|o| {
                            couple.contains(&o.person_id) && o.right == Right::FullOwnership
                        })
                        .map(|o| o.share_bp)
                        .sum();
                    let half = f64::from(common) / f64::from(crate::people::FULL_SHARE) / 2.0;
                    if full_attribution {
                        let c = (full_value_cents as f64 * half).round() as Cents;
                        e.matrimonial_cents += c;
                        e.lines.push(life_insurance::EstateLine {
                            account_id: a.account.id,
                            name: a.account.name.clone(),
                            cents: c,
                            factor: half,
                            matrimonial: true,
                            own: false,
                        });
                    } else {
                        factor += half;
                    }
                }
                for o in owners
                    .iter()
                    .filter(|o| o.person_id == id && !(pooled && o.right == Right::FullOwnership))
                {
                    let share = f64::from(o.share_bp) / f64::from(crate::people::FULL_SHARE);
                    factor += share
                        * match o.right {
                            Right::FullOwnership => 1.0,
                            // the usufruit (usufruct) ends at death
                            Right::Usufruct => 0.0,
                            Right::BareOwnership => 1.0 - us_rate,
                        };
                }
                if factor <= 0.0 {
                    continue;
                }
                let before = e.gross_cents - e.debts_cents;
                match property {
                    Some(pr) => {
                        // `full_value_cents` is net of the loan: go back to the gross asset, then
                        // deduct only the debt that the borrower insurance does not repay.
                        let debt = pr.loan_remaining_cents(date);
                        let gross = (full_value_cents + debt) as f64;
                        let covered: f64 = pr
                            .loans
                            .iter()
                            .map(|l| {
                                let quota = l.insurance.as_ref().map_or(0.0, |i| {
                                    if i.borrowers.is_empty()
                                        || i.borrowers.iter().all(|b| b.person_id.is_none())
                                    {
                                        1.0
                                    } else {
                                        i.borrowers
                                            .iter()
                                            .filter(|b| b.person_id == Some(id))
                                            .map(|b| b.quota_pct / 100.0)
                                            .sum::<f64>()
                                            .min(1.0)
                                    }
                                });
                                l.remaining_cents(date) as f64 * quota
                            })
                            .sum();
                        let rp =
                            pr.usage == crate::realestate::Usage::MainResidence && survivor_at_home;
                        let allowance = if rp {
                            gross * life_insurance::MAIN_HOME_ALLOWANCE
                        } else {
                            0.0
                        };
                        e.gross_cents += (gross * factor).round() as Cents;
                        e.main_home_allowance_cents += (allowance * factor).round() as Cents;
                        e.insurance_repaid_cents += (covered * factor).round() as Cents;
                        e.debts_cents +=
                            ((debt as f64 - covered).max(0.0) * factor).round() as Cents;
                    }
                    None if full_value_cents < 0 => {
                        e.debts_cents += (-full_value_cents as f64 * factor).round() as Cents
                    }
                    None => e.gross_cents += (full_value_cents as f64 * factor).round() as Cents,
                }
                e.lines.push(life_insurance::EstateLine {
                    account_id: a.account.id,
                    name: a.account.name.clone(),
                    cents: e.gross_cents - e.debts_cents - before,
                    factor,
                    matrimonial: false,
                    own: property.is_some_and(|pr| pr.acquisition != Acquisition::Purchase)
                        || meta.get(&a.account.id).is_some_and(|m| m.own_property),
                });
            }
            let net = e.gross_cents - e.main_home_allowance_cents - e.debts_cents;
            e.funeral_cents = net.clamp(0, life_insurance::FUNERAL_ALLOWANCE_CENTS);
            e.value_cents = net - e.funeral_cents;
            // particular bequests: lapsed when the legatee is dead (art. 1039)
            e.bequests = bequests
                .iter()
                .filter(|b| b.testator_id == id)
                .filter(|b| present.iter().any(|q| q.id == b.beneficiary_id && q.alive_at(date)))
                .map(|b| match b.account_id {
                    Some(a) => life_insurance::BequestValue {
                        bequest_id: b.id,
                        beneficiary_id: b.beneficiary_id,
                        label: e
                            .lines
                            .iter()
                            .find(|l| l.account_id == a)
                            .map_or_else(|| "Compte légué".into(), |l| l.name.clone()),
                        cents: e
                            .lines
                            .iter()
                            .filter(|l| l.account_id == a && !l.matrimonial)
                            .map(|l| l.cents.max(0))
                            .sum::<Cents>()
                            * Cents::from(b.share_bp)
                            / Cents::from(crate::people::FULL_SHARE),
                    },
                    None => life_insurance::BequestValue {
                        bequest_id: b.id,
                        beneficiary_id: b.beneficiary_id,
                        label: "Somme d'argent".into(),
                        cents: b.amount_cents.unwrap_or(0),
                    },
                })
                .filter(|b| b.cents > 0)
                .collect();
            // unsettled contracts funded by the community (Praslicka): the spouse's ones,
            // and jointly subscribed contracts settled on the second death
            e.praslicka_cents = if community && !full_attribution {
                inputs
                    .iter()
                    .filter(|c| {
                        let ct = c.contract;
                        match ct.co_insured_id {
                            Some(co) => {
                                ct.unwind == Unwind::SecondDeath
                                    && (co == id || ct.insured_id == id)
                            }
                            None => ct.insured_id != id,
                        }
                    })
                    .filter(|c| {
                        c.contract.co_insured_id.is_some()
                            || persons
                                .iter()
                                .find(|q| q.id == c.contract.insured_id)
                                .is_some_and(|q| {
                                    matches!(
                                        (p.relation, q.relation),
                                        (Relation::Me, Relation::Spouse)
                                            | (Relation::Spouse, Relation::Me)
                                    )
                                })
                    })
                    .map(|c| c.value_cents.max(0) / 2)
                    .sum()
            } else {
                0
            };
            estates.insert(id, e);
        }
        if participation {
            // enrichment during the marriage: final estate minus own property (never
            // below zero); the one who enriched less is owed half the difference
            // (art. 1569 and 1575 of the Civil Code)
            let gain = |e: &Estate| -> Cents {
                let lines = e.lines.iter().filter(|l| !l.matrimonial);
                let total: Cents = lines.clone().map(|l| l.cents).sum();
                let own: Cents = lines.filter(|l| l.own).map(|l| l.cents).sum();
                (total - own).max(0)
            };
            if let [a, b] = couple[..] {
                let gains = (estates.get(&a).map(gain), estates.get(&b).map(gain));
                if let (Some(ga), Some(gb)) = gains {
                    for (id, other) in [(a, gb - ga), (b, ga - gb)] {
                        if let Some(e) = estates.get_mut(&id) {
                            let claim = other / 2;
                            e.participation_cents = claim;
                            if claim >= 0 {
                                e.gross_cents += claim;
                            } else {
                                e.debts_cents -= claim;
                            }
                            e.value_cents += claim;
                        }
                    }
                }
            }
            estates.retain(|id, _| ids.contains(id));
        }
        Ok(estates)
    }

    /// Inheritance duties outside assurance vie for "Moi" and the spouse.
    pub fn succession_estimates(
        &self,
        date: NaiveDate,
        absent: &[i64],
    ) -> Result<Vec<SuccessionEstimate>> {
        let persons = self.list_persons()?;
        let setup = self.couple_setup()?;
        let union = setup.union;
        let ids: Vec<i64> = persons
            .iter()
            .filter(|p| {
                matches!(p.relation, Relation::Me | Relation::Spouse)
                    && !p.archived
                    && p.alive_at(date)
                    && !absent.contains(&p.id)
            })
            .map(|p| p.id)
            .collect();
        let estates = self.estates(&ids, &[], &persons, date, absent, &setup, None)?;
        let donations = self.list_donations()?;
        Ok(ids
            .iter()
            .filter_map(|id| {
                let p = persons.iter().find(|p| p.id == *id)?;
                Some(life_insurance::succession_duties(
                    p,
                    estates.get(id)?,
                    &persons,
                    &donations,
                    union,
                    date,
                ))
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewAccount;
    use crate::people::{NewPerson, Relation};

    #[test]
    fn round_trip_and_estimate() {
        let s = Store::in_memory().unwrap();
        let kid = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Child,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            })
            .unwrap();
        let av = s
            .create_account(&NewAccount {
                name: "AV".into(),
                institution: "Yomoni".into(),
                kind: AccountKind::LifeInsurance,
            })
            .unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        s.set_valuation(av.id, d, 200_000_00, "manuel").unwrap();
        let mut c = s.life_contract(av.id).unwrap();
        assert_eq!(c.insured_id, s.me().unwrap());
        assert!(c.beneficiaries.is_empty());
        c.beneficiaries.push(Beneficiary {
            rank: 1,
            person_id: Some(kid.id),
            label: String::new(),
            kinship: Kinship::DirectLine,
            share_bp: 10_000,
            right: Right::FullOwnership,
            birth_date: None,
            accepted: true,
            exemption: Exemption::None,
            disabled: true,
            represented: false,
        });
        c.uc_share_bp = Some(6_000);
        let saved = s.save_life_contract(&c).unwrap();
        assert_eq!(saved.beneficiaries.len(), 1);
        assert!(saved.beneficiaries[0].accepted && saved.beneficiaries[0].disabled);
        assert_eq!(saved.uc_share_bp, Some(6_000));
        assert_eq!(s.couple_union().unwrap(), None);
        s.set_couple_union(Some(Union::CivilPartnership)).unwrap();
        assert_eq!(s.couple_union().unwrap(), Some(Union::CivilPartnership));
        let est = s
            .life_estimate(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &[])
            .unwrap();
        assert_eq!(est[0].beneficiaries[0].duties_990i_cents, 9_500_00);
        // a designated person cannot be deleted
        assert!(s.delete_person(kid.id).is_err());
        // a current account has no clause
        let cc = s
            .create_account(&NewAccount {
                name: "CC".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        assert!(s.life_contract(cc.id).is_err());
        // inheritance outside assurance vie is taken into account for article 757 B
        s.set_valuation(cc.id, d, 30_000_00, "manuel").unwrap();
        let est = s
            .life_estimate(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &[])
            .unwrap();
        let estate = est[0].estate.as_ref().unwrap();
        // €1,500 funeral allowance deducted
        assert_eq!(estate.gross_cents, 30_000_00);
        assert_eq!(estate.funeral_cents, 1_500_00);
        assert_eq!(estate.value_cents, 28_500_00);
        assert_eq!(est[0].beneficiaries[0].estate_share_cents, 28_500_00);
        // married under community property: only half enters the estate
        s.create_person(&NewPerson {
            name: "Alex".into(),
            relation: Relation::Spouse,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        })
        .unwrap();
        s.set_couple_union(Some(Union::MarriedCommunity)).unwrap();
        let est = s
            .life_estimate(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &[])
            .unwrap();
        let estate = est[0].estate.as_ref().unwrap();
        assert_eq!(estate.value_cents, 13_500_00);
        assert!(estate.complete);
        assert_eq!(estate.heirs.len(), 2);
        // estate outside assurance vie: child under the allowance, spouse exempt
        let succ = s
            .succession_estimates(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &[])
            .unwrap();
        assert_eq!(succ.len(), 2);
        assert_eq!(succ[0].duties_cents, 0);
        assert!(succ[0].heirs.iter().any(|h| h.exempt));
    }

    #[test]
    fn succession_main_home_with_borrower_insurance() {
        use crate::loan::{Borrower, Insurance, InsuranceBase, Loan};
        use crate::realestate::{Property, PropertyType, Usage};
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let person = |name: &str, relation| NewPerson {
            name: name.into(),
            relation,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        };
        let spouse = s.create_person(&person("Léa", Relation::Spouse)).unwrap();
        let k1 = s.create_person(&person("Emma", Relation::Child)).unwrap();
        s.create_person(&person("Hugo", Relation::Child)).unwrap();
        s.set_couple_union(Some(Union::MarriedSeparateProperty))
            .unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        // €150,000 savings account (livret) owned by me alone
        let cc = s
            .create_account(&NewAccount {
                name: "Livret".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        s.set_valuation(cc.id, d, 150_000_00, "manuel").unwrap();
        let mut loan = Loan::simple(
            250_000_00,
            3.0,
            300,
            NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        );
        loan.insurance = Some(Insurance {
            rate_pct: 0.3,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![
                Borrower {
                    person_id: Some(me),
                    quota_pct: 100.0,
                },
                Borrower {
                    person_id: Some(spouse.id),
                    quota_pct: 100.0,
                },
            ],
        });
        let p = Property {
            account_id: 0,
            property_type: PropertyType::Apartment,
            usage: Usage::MainResidence,
            address: String::new(),
            commune_code: String::new(),
            commune_name: String::new(),
            surface_m2: None,
            purchase_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            purchase_price_cents: 500_000_00,
            notary_fees_cents: 0,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 100.0,
            loans: vec![loan],
            acquisition: Default::default(),
        };
        let acc = s.create_property("Appartement", "", &p).unwrap();
        let owner = |person_id, share_bp| crate::people::Owner {
            person_id,
            share_bp,
            right: Right::FullOwnership,
        };
        s.set_account_owners(acc.account_id, &[owner(me, 5_000), owner(spouse.id, 5_000)])
            .unwrap();
        s.set_account_owners(cc.id, &[owner(me, 10_000)]).unwrap();
        // legal default: the usufruct of everything, the children taxed on bare ownership
        let succ = s.succession_estimates(d, &[]).unwrap();
        let mine = succ.iter().find(|x| x.deceased_id == me).unwrap();
        let emma = mine.heirs.iter().find(|h| h.person_id == k1.id).unwrap();
        assert_eq!((emma.full, emma.bare), (0.0, 0.5));
        assert!(emma.fraction < 0.5);
        s.set_spouse_option(Some(crate::succession::SpouseOption::Quarter))
            .unwrap();
        let succ = s.succession_estimates(d, &[]).unwrap();
        let mine = succ.iter().find(|x| x.deceased_id == me).unwrap();
        let e = &mine.estate;
        // the insurance pays off my share of the loan: no debt, 20% allowance on my half
        assert_eq!(e.debts_cents, 0);
        assert!(e.insurance_repaid_cents > 0);
        assert_eq!(
            e.main_home_allowance_cents,
            (e.gross_cents - 150_000_00) / 5
        );
        assert_eq!(
            e.value_cents,
            e.gross_cents - e.main_home_allowance_cents - 1_500_00
        );
        // spouse 1/4, children 3/8 each, €100,000 allowance
        let emma = mine.heirs.iter().find(|h| h.person_id == k1.id).unwrap();
        assert_eq!(emma.fraction, 0.375);
        assert!(emma.duties_cents > 0);
        assert!(mine.heirs.iter().any(|h| h.exempt && h.duties_cents == 0));
        // half of the savings account bequeathed to Emma, on top of her share
        let b = s
            .save_bequest(&crate::transmission::Bequest {
                id: 0,
                testator_id: me,
                beneficiary_id: k1.id,
                account_id: Some(cc.id),
                share_bp: 5_000,
                amount_cents: Some(1),
                note: String::new(),
            })
            .unwrap();
        assert_eq!(b.amount_cents, None);
        let succ = s.succession_estimates(d, &[]).unwrap();
        let mine = succ.iter().find(|x| x.deceased_id == me).unwrap();
        assert_eq!(mine.bequests[0].cents, 75_000_00);
        assert_eq!(mine.bequests[0].label, "Livret");
        let emma = mine.heirs.iter().find(|h| h.person_id == k1.id).unwrap();
        assert_eq!(emma.bequest_cents, 75_000_00);
        s.delete_bequest(b.id).unwrap();
        assert!(s.list_bequests().unwrap().is_empty());
    }

    #[test]
    fn participation_in_acquests_settles_the_enrichment() {
        let s = Store::in_memory().unwrap();
        let me = s.list_persons().unwrap()[0].id;
        let person = |name: &str, relation| NewPerson {
            name: name.into(),
            relation,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        };
        let spouse = s.create_person(&person("Léa", Relation::Spouse)).unwrap();
        s.create_person(&person("Emma", Relation::Child)).unwrap();
        s.set_couple_union(Some(Union::MarriedParticipation)).unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let account = |name: &str, owner: i64, cents: Cents| {
            let a = s
                .create_account(&NewAccount {
                    name: name.into(),
                    institution: String::new(),
                    kind: AccountKind::LivretA,
                })
                .unwrap();
            s.set_valuation(a.id, d, cents, "manuel").unwrap();
            s.set_account_owners(a.id, &[crate::people::Owner::full(owner, 10_000)])
                .unwrap();
            a.id
        };
        account("Mon épargne", me, 300_000_00);
        account("Son épargne", spouse.id, 100_000_00);
        let inherited = account("Héritage de Léa", spouse.id, 80_000_00);
        let mut profile = s.finance_profile().unwrap();
        profile.accounts.entry(inherited).or_default().own_property = true;
        s.save_finance_profile(&profile).unwrap();
        // gains: me 300 000 €, Léa 100 000 € (the inheritance is hers): I owe her 100 000 €
        let succ = s.succession_estimates(d, &[]).unwrap();
        let mine = succ.iter().find(|x| x.deceased_id == me).unwrap();
        assert_eq!(mine.estate.participation_cents, -100_000_00);
        assert_eq!(mine.estate.debts_cents, 100_000_00);
        let hers = succ.iter().find(|x| x.deceased_id == spouse.id).unwrap();
        assert_eq!(hers.estate.participation_cents, 100_000_00);
        assert_eq!(hers.estate.gross_cents, 280_000_00);
    }
}
