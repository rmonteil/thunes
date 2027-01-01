//! Transmission overview: on each death, what every person receives through the
//! estate, the marriage contract and life insurance, what they already received as
//! gifts, and the duties. One place that puts the three engines side by side
//! (succession, life insurance, donations); each tab keeps its own detail.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Serialize;

use super::Store;
use crate::error::Result;
use crate::life_insurance::{self, Estate, InsuredEstimate, SuccessionEstimate};
use crate::model::Cents;
use crate::people::{Person, Relation};
use crate::succession::{self, CoupleSetup, SpouseOption};
use crate::transmission::{self, AllowanceStatus, Kinship};

/// What one person receives on a death, all channels together.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recipient {
    pub person_id: Option<i64>,
    pub name: String,
    pub kinship: Kinship,
    /// Gifts already received from the deceased during their lifetime (all recorded).
    pub gifts_cents: Cents,
    /// Taxable value of the share of the estate.
    pub inheritance_cents: Cents,
    /// Rights in the estate, as fractions (full ownership, usufruct, bare ownership).
    pub full: f64,
    pub usufruct: f64,
    pub bare: f64,
    /// Universal community with full attribution: the survivor's part through the
    /// marriage contract (no duties).
    pub matrimonial_cents: Cents,
    /// Life insurance and PER, after social levies, before duties.
    pub insurance_cents: Cents,
    /// Part of `insurance_cents` paid by death covers (prévoyance).
    pub cover_cents: Cents,
    /// Second death: the usufruct held by the survivor ends and bare owners recover
    /// full ownership, without duties (art. 1133 of the CGI).
    pub recovered_cents: Cents,
    pub duties_cents: Cents,
    /// Received on this death, net of duties (gifts excluded).
    pub net_cents: Cents,
    pub exempt: bool,
    /// The surviving spouse or partner: what was already theirs and stays so (their
    /// half of the common assets, their own accounts), net of debts. Not received.
    pub keeps_cents: Cents,
    /// Usufructuary: the value of the assets they get the use of (not their taxable value).
    pub usufruct_base_cents: Cents,
    /// Grandchild representing a predeceased child (that child's id).
    pub represents: Option<i64>,
}

/// One death scenario.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeathEvent {
    pub deceased_id: i64,
    /// Second death: the spouse assumed to die first.
    pub after_id: Option<i64>,
    pub succession: Option<SuccessionEstimate>,
    /// Life insurance and PER paid on this death (after social levies).
    pub insurance_cents: Cents,
    /// Part of `insurance_cents` paid by death covers (prévoyance).
    pub cover_cents: Cents,
    /// Contracts without a beneficiary able to receive: their capital joins the estate.
    pub insurance_to_estate_cents: Cents,
    /// Jointly subscribed contracts that continue for the survivor.
    pub insurance_deferred_cents: Cents,
    pub recipients: Vec<Recipient>,
    pub duties_cents: Cents,
    pub net_cents: Cents,
    pub gifts_cents: Cents,
    /// Second death: what the survivor's estate includes from the first death.
    pub inherited_from_first_cents: Cents,
}

/// Outcome of one option of the surviving spouse, over both deaths (estate outside
/// life insurance only).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionOutcome {
    /// Married: the spouse's option. `None`: a PACS or cohabiting couple, compared
    /// with and without a will (`provision`).
    pub option: Option<SpouseOption>,
    pub provision: bool,
    /// The row that matches the household's situation (option chosen, will or not).
    pub current: bool,
    /// What the spouse receives on the first death (taxable value).
    pub spouse_cents: Cents,
    /// The spouse's duties (a cohabiting partner pays 60 %).
    pub spouse_duties_cents: Cents,
    /// The children's duties on the first death, then on the second.
    pub first_duties_cents: Cents,
    pub second_duties_cents: Cents,
    /// What the children receive over both deaths, net of duties.
    pub children_net_cents: Cents,
}

/// The survivor's choices when `first_id` dies first, over both deaths.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionSet {
    pub first_id: i64,
    pub survivor_id: i64,
    pub rows: Vec<OptionOutcome>,
}

/// Lifetime gifts, per donor of the household.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GiftSummary {
    pub donor_id: i64,
    /// Everything recorded as given.
    pub given_cents: Cents,
    /// Still transferable without duties today (allowances and cash gifts, all donees).
    pub tax_free_left_cents: Cents,
    /// The donees counted (recorded gifts and the household's natural pairs).
    pub donee_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TransmissionOverview {
    pub setup: CoupleSetup,
    /// For each first death of the couple: the survivor's options compared.
    pub options: Vec<OptionSet>,
    pub events: Vec<DeathEvent>,
    pub gifts: Vec<GiftSummary>,
    /// Date of the deaths simulated, and how many years from today.
    pub as_of: NaiveDate,
    pub years: u32,
}

/// The couple ("Moi" and the spouse) alive at the date, "Moi" first.
fn couple_of(persons: &[Person], date: NaiveDate) -> Vec<&Person> {
    let mut c: Vec<&Person> = persons
        .iter()
        .filter(|p| {
            matches!(p.relation, Relation::Me | Relation::Spouse) && !p.archived && p.alive_at(date)
        })
        .collect();
    c.sort_by_key(|p| p.relation != Relation::Me);
    c
}

/// Life insurance without a beneficiary able to receive joins the estate (art. L132-11
/// of the Insurance Code): it is inherited and taxed like the rest.
fn with_orphan_insurance(e: &Estate, ins: Option<&InsuredEstimate>) -> Estate {
    let extra = ins.map_or(0, |i| i.to_estate_cents.max(0));
    let mut e = e.clone();
    e.gross_cents += extra;
    e.value_cents += extra;
    e
}

fn with_devolution(base: &Estate, dv: succession::Devolution) -> Estate {
    Estate {
        heirs: dv.heirs.iter().map(|h| (h.person_id, h.value)).collect(),
        complete: dv.complete,
        devolution: Some(dv),
        ..base.clone()
    }
}

/// The estate's real value: the 20 % main-home allowance and the flat funeral costs
/// only lower the taxable base, they are not lost.
fn real_value(e: &Estate) -> Cents {
    (e.value_cents + e.main_home_allowance_cents + e.funeral_cents).max(0)
}

/// What a person owns outside the estate of the other: net of debts, plus what the
/// marriage contract would have given away on their own death.
fn keeps(e: &Estate) -> Cents {
    (e.gross_cents - e.debts_cents + e.matrimonial_cents).max(0)
}

/// What the survivor keeps from the first death: their full-ownership share of the
/// estate, the marriage-contract attribution and life insurance net of what they owe
/// back to bare owners (quasi-usufruct).
fn inherited_by(
    survivor: i64,
    first: &SuccessionEstimate,
    first_insurance: Option<&InsuredEstimate>,
) -> Cents {
    let share = first
        .heirs
        .iter()
        .find(|h| h.person_id == survivor)
        .map_or(0.0, |h| h.full);
    let estate = (real_value(&first.estate) as f64 * share).round() as Cents
        + first.estate.matrimonial_cents.max(0);
    estate + insurance_kept(survivor, first_insurance)
}

/// Life insurance the survivor received, minus the restitution owed to bare owners.
fn insurance_kept(survivor: i64, ins: Option<&InsuredEstimate>) -> Cents {
    ins.map_or(0, |e| {
        let mine = e
            .beneficiaries
            .iter()
            .filter(|b| b.key.person_id == Some(survivor))
            .map(|b| b.cash_cents - b.duties_cents)
            .sum::<Cents>();
        (mine - restitution_owed(survivor, Some(e))).max(0)
    })
}

/// Quasi-usufruct: what the survivor owes back to the bare owners of the capital.
fn restitution_owed(survivor: i64, ins: Option<&InsuredEstimate>) -> Cents {
    ins.map_or(0, |e| {
        let usufructuary = e
            .beneficiaries
            .iter()
            .any(|b| b.key.person_id == Some(survivor) && b.cash_cents > 0);
        if !usufructuary {
            return 0;
        }
        e.beneficiaries
            .iter()
            .filter(|b| b.key.person_id != Some(survivor))
            .map(|b| b.restitution_cents)
            .sum()
    })
}

/// What a bare owner recovers on the second death, without duties: the usufruct of
/// the estate ends (art. 1133 of the CGI) and the life-insurance restitution claim
/// is paid out of the survivor's estate.
fn recovered_by(
    person: i64,
    first: &SuccessionEstimate,
    first_insurance: Option<&InsuredEstimate>,
) -> Cents {
    let estate = first.estate.devolution.as_ref().map_or(0, |dv| {
        dv.usufruct_rate.map_or(0, |rate| {
            dv.heirs
                .iter()
                .find(|h| h.person_id == person)
                .map_or(0, |h| (real_value(&first.estate) as f64 * h.bare * rate).round() as Cents)
        })
    });
    let claim = first_insurance.map_or(0, |e| {
        e.beneficiaries
            .iter()
            .filter(|b| b.key.person_id == Some(person))
            .map(|b| b.restitution_cents)
            .sum()
    });
    estate + claim
}

/// Both deaths: what the survivor leaves once the first is dead.
struct Sequence {
    /// The survivor's own estate once the first is dead (their half, their accounts).
    alone: Option<Estate>,
    /// Life insurance on the survivor's death once the first is dead.
    insurance: Option<InsuredEstimate>,
}

impl Store {
    /// Transmission overview at a date: each death of the couple, then both deaths in
    /// each order.
    pub fn transmission_overview(&self, date: NaiveDate) -> Result<TransmissionOverview> {
        self.transmission_overview_in(date, 0, &[])
    }

    /// Same, for deaths `years` from now: every account grown at its expected return,
    /// loans repaid on schedule, ages and the 15-year gift recall at that date.
    /// `renounced`: heirs assumed to renounce the estate (simulation); their descendants
    /// take their place. Their life-insurance rights do not change (art. L132-8 of the
    /// Insurance Code).
    pub fn transmission_overview_in(
        &self,
        today: NaiveDate,
        years: u32,
        renounced: &[i64],
    ) -> Result<TransmissionOverview> {
        let date = today
            .checked_add_months(chrono::Months::new(12 * years))
            .unwrap_or(today);
        let growth = self.growth(today, date)?;
        let growth = (years > 0).then_some(&growth);
        let persons = self.list_persons()?;
        let donations = self.list_donations()?;
        let setup = self.couple_setup()?;
        let couple = couple_of(&persons, date);
        let ids: Vec<i64> = couple.iter().map(|p| p.id).collect();
        let insurance = self.life_estimate_with(date, &[], growth)?;
        let first_insurance = |id: i64| {
            insurance
                .iter()
                .find(|e| e.insured_id == id && e.second_death_of.is_none())
        };
        let heirs_view = succession::with_predeceased(&persons, renounced, date);
        let renouncing = |p: &Person, e: Estate, people: &[Person]| {
            if renounced.is_empty() {
                e
            } else {
                with_devolution(&e, succession::devolution(p, people, &setup, date))
            }
        };
        let mut estates: std::collections::HashMap<i64, Estate> = self
            .estates(&ids, &[], &persons, date, &[], &setup, growth)?
            .into_iter()
            .map(|(id, e)| (id, with_orphan_insurance(&e, first_insurance(id))))
            .collect();
        for p in &couple {
            if let Some(e) = estates.remove(&p.id) {
                estates.insert(p.id, renouncing(p, e, &heirs_view));
            }
        }
        let duties = |p: &Person, e: &Estate, people: &[Person]| {
            life_insurance::succession_duties(p, e, people, &donations, setup.union, date)
        };
        let partner_of = |id: i64| couple.iter().find(|p| p.id != id).copied();

        let mut events = Vec::new();
        let mut firsts: BTreeMap<i64, SuccessionEstimate> = BTreeMap::new();
        for p in &couple {
            let succ = estates.get(&p.id).map(|e| duties(p, e, &persons));
            let mut ev = event(p.id, None, succ.as_ref(), first_insurance(p.id), &persons, &donations, None);
            // the survivor keeps what was already theirs
            if let Some(partner) = partner_of(p.id) {
                let kept = estates.get(&partner.id).map_or(0, keeps);
                set_keeps(&mut ev, partner, kept);
            }
            events.push(ev);
            if let Some(s) = succ {
                firsts.insert(p.id, s);
            }
        }

        // Both deaths, in each order; and the survivor's options on each first death.
        let mut options = Vec::new();
        if let [a, b] = couple[..] {
            for (first, survivor) in [(a, b), (b, a)] {
                let absent = [first.id];
                let seq = Sequence {
                    alone: self
                        .estates(&[survivor.id], &[], &persons, date, &absent, &setup, growth)?
                        .remove(&survivor.id)
                        .map(|e| {
                            let left: Vec<Person> =
                                heirs_view.iter().filter(|p| p.id != first.id).cloned().collect();
                            renouncing(survivor, e, &left)
                        }),
                    insurance: self
                        .life_estimate_with(date, &absent, growth)?
                        .into_iter()
                        .find(|e| e.insured_id == survivor.id && e.second_death_of.is_none()),
                };
                let present: Vec<Person> =
                    persons.iter().filter(|p| p.id != first.id).cloned().collect();
                let second = |f: &SuccessionEstimate| -> Option<(SuccessionEstimate, Cents)> {
                    let base = with_orphan_insurance(seq.alone.as_ref()?, seq.insurance.as_ref());
                    let added = inherited_by(survivor.id, f, first_insurance(first.id));
                    // the quasi-usufruct restitution is a debt of the survivor's estate
                    let owed = restitution_owed(survivor.id, first_insurance(first.id));
                    // participation in acquests settled on the first death
                    let claim = -f.estate.participation_cents;
                    let mut e = base;
                    e.gross_cents += added + claim.max(0);
                    e.debts_cents += owed + (-claim).max(0);
                    e.value_cents += added - owed + claim;
                    Some((duties(survivor, &e, &present), added))
                };
                let (Some(first_succ), Some(base)) = (firsts.get(&first.id), estates.get(&first.id))
                else {
                    continue;
                };
                if let Some((s2, added)) = second(first_succ) {
                    events.push(event(
                        survivor.id,
                        Some(first.id),
                        Some(&s2),
                        seq.insurance.as_ref(),
                        &persons,
                        &donations,
                        Some((first_succ, added, first_insurance(first.id))),
                    ));
                }
                // the rows to compare: the married spouse's options, or with and
                // without a will for a PACS or cohabiting partner with children
                let dv = base.devolution.as_ref();
                let has_kids = dv.is_some_and(|d| d.heirs.iter().any(|h| h.person_id != survivor.id));
                let variants: Vec<CoupleSetup> = match dv {
                    Some(d) if !d.options.is_empty() => d
                        .options
                        .iter()
                        .map(|o| CoupleSetup { option: Some(*o), ..setup })
                        .collect(),
                    _ if !setup.married() && has_kids => [false, true]
                        .iter()
                        .map(|w| CoupleSetup { provision: *w, ..setup })
                        .collect(),
                    _ => vec![],
                };
                if variants.len() < 2 {
                    continue;
                }
                let kids = |id: i64| id != survivor.id;
                let mut rows = Vec::new();
                for v in variants {
                    let dv = succession::devolution(first, &heirs_view, &v, date);
                    let applied = dv.option;
                    let f = duties(first, &with_devolution(base, dv), &persons);
                    let Some((s2, _)) = second(&f) else { continue };
                    // at real value: the shares are taxed after the main-home allowance
                    // and the funeral costs, but the heirs receive the goods themselves
                    let net = |s: &SuccessionEstimate| -> Cents {
                        let scale = if s.estate.value_cents > 0 {
                            real_value(&s.estate) as f64 / s.estate.value_cents as f64
                        } else {
                            1.0
                        };
                        s.heirs
                            .iter()
                            .filter(|h| kids(h.person_id))
                            .map(|h| (h.share_cents as f64 * scale).round() as Cents - h.duties_cents)
                            .sum()
                    };
                    let recovered: Cents = s2
                        .heirs
                        .iter()
                        .map(|h| recovered_by(h.person_id, &f, first_insurance(first.id)))
                        .sum();
                    let spouse = f.heirs.iter().filter(|h| h.person_id == survivor.id);
                    rows.push(OptionOutcome {
                        option: if setup.married() { applied } else { None },
                        provision: v.provision,
                        current: if setup.married() {
                            Some(applied) == base.devolution.as_ref().map(|d| d.option)
                        } else {
                            v.provision == setup.provision
                        },
                        spouse_cents: spouse.clone().map(|h| h.share_cents).sum(),
                        spouse_duties_cents: spouse.map(|h| h.duties_cents).sum(),
                        first_duties_cents: f
                            .heirs
                            .iter()
                            .filter(|h| kids(h.person_id))
                            .map(|h| h.duties_cents)
                            .sum(),
                        second_duties_cents: s2.duties_cents,
                        children_net_cents: net(&f) + net(&s2) + recovered,
                    });
                }
                options.push(OptionSet {
                    first_id: first.id,
                    survivor_id: survivor.id,
                    rows,
                });
            }
        }

        Ok(TransmissionOverview {
            setup,
            options,
            events,
            // what can still be given is about today
            gifts: gift_summaries(&couple_of(&persons, today), &persons, &donations, setup.union, today),
            as_of: date,
            years,
        })
    }
}

fn set_keeps(ev: &mut DeathEvent, partner: &Person, kept: Cents) {
    if kept <= 0 {
        return;
    }
    if !ev.recipients.iter().any(|r| r.person_id == Some(partner.id)) {
        ev.recipients.push(blank(Some(partner.id), &partner.name, Kinship::Spouse));
    }
    if let Some(r) = ev.recipients.iter_mut().find(|r| r.person_id == Some(partner.id)) {
        r.keeps_cents = kept;
    }
}

fn blank(id: Option<i64>, name: &str, kinship: Kinship) -> Recipient {
    Recipient {
        person_id: id,
        name: name.to_string(),
        kinship,
        gifts_cents: 0,
        inheritance_cents: 0,
        full: 0.0,
        usufruct: 0.0,
        bare: 0.0,
        matrimonial_cents: 0,
        insurance_cents: 0,
        cover_cents: 0,
        recovered_cents: 0,
        duties_cents: 0,
        net_cents: 0,
        exempt: false,
        keeps_cents: 0,
        usufruct_base_cents: 0,
        represents: None,
    }
}

fn event(
    deceased_id: i64,
    after_id: Option<i64>,
    succ: Option<&SuccessionEstimate>,
    ins: Option<&InsuredEstimate>,
    persons: &[Person],
    donations: &[crate::transmission::Donation],
    first: Option<(&SuccessionEstimate, Cents, Option<&InsuredEstimate>)>,
) -> DeathEvent {
    let mut by: Vec<Recipient> = Vec::new();
    let deceased = persons.iter().find(|p| p.id == deceased_id);
    let entry = |by: &mut Vec<Recipient>, id: Option<i64>, name: &str, label_key: &str| -> usize {
        if let Some(i) = by.iter().position(|r| match id {
            Some(_) => r.person_id == id,
            None => r.person_id.is_none() && r.name.trim().to_lowercase() == label_key,
        }) {
            return i;
        }
        let kinship = match (
            deceased,
            id.and_then(|i| persons.iter().find(|p| p.id == i)),
        ) {
            (Some(d), Some(p)) => life_insurance::kinship_between(d, p),
            _ => Kinship::Other,
        };
        by.push(blank(id, name, kinship));
        by.len() - 1
    };
    if let Some(s) = succ {
        for h in &s.heirs {
            let i = entry(&mut by, Some(h.person_id), &h.name, "");
            let r = &mut by[i];
            r.inheritance_cents += h.share_cents;
            r.full = h.full;
            r.usufruct = h.usufruct;
            r.bare = h.bare;
            r.duties_cents += h.duties_cents;
            r.exempt = h.exempt;
            r.usufruct_base_cents =
                (real_value(&s.estate) as f64 * h.usufruct).round() as Cents;
            r.represents = s
                .estate
                .devolution
                .as_ref()
                .and_then(|d| d.heirs.iter().find(|x| x.person_id == h.person_id))
                .and_then(|x| x.represents.map(|(c, _)| c));
        }
        if let Some(partner) = s
            .estate
            .devolution
            .as_ref()
            .and_then(|d| d.partner_id)
            .filter(|_| s.estate.matrimonial_cents > 0)
        {
            let name = persons
                .iter()
                .find(|p| p.id == partner)
                .map_or("", |p| p.name.as_str());
            let i = entry(&mut by, Some(partner), name, "");
            by[i].matrimonial_cents += s.estate.matrimonial_cents;
            by[i].exempt = true;
        }
    }
    if let Some(e) = ins {
        for b in &e.beneficiaries {
            let i = entry(&mut by, b.key.person_id, &b.name, &b.key.label);
            let r = &mut by[i];
            r.insurance_cents += b.net_cents + b.duties_cents;
            r.cover_cents += b.cover_cents;
            r.duties_cents += b.duties_cents;
            r.exempt = r.exempt || b.exempt;
            r.kinship = b.kinship;
        }
    }
    if let Some((f, _, fi)) = first {
        for r in by.iter_mut() {
            if let Some(id) = r.person_id {
                r.recovered_cents = recovered_by(id, f, fi);
            }
        }
    }
    for r in by.iter_mut() {
        if let Some(id) = r.person_id {
            r.gifts_cents = donations
                .iter()
                .filter(|d| d.donor_id == deceased_id && d.donee_id == id)
                .map(|d| d.value_cents)
                .sum();
        }
        r.net_cents =
            r.inheritance_cents + r.matrimonial_cents + r.insurance_cents + r.recovered_cents
                - r.duties_cents;
    }
    // Recorded donees with nothing else on this death still show their gifts.
    for d in donations.iter().filter(|d| d.donor_id == deceased_id) {
        if by.iter().any(|r| r.person_id == Some(d.donee_id)) {
            continue;
        }
        if let Some(p) = persons.iter().find(|p| p.id == d.donee_id) {
            let i = entry(&mut by, Some(p.id), &p.name, "");
            by[i].gifts_cents = donations
                .iter()
                .filter(|x| x.donor_id == deceased_id && x.donee_id == p.id)
                .map(|x| x.value_cents)
                .sum();
        }
    }
    by.sort_by_key(|r| std::cmp::Reverse(r.net_cents + r.gifts_cents));
    DeathEvent {
        deceased_id,
        after_id,
        succession: succ.cloned(),
        insurance_cents: ins.map_or(0, |e| {
            e.value_cents - e.social_levies_cents - e.to_estate_cents
        }),
        cover_cents: ins.map_or(0, |e| {
            e.contracts
                .iter()
                .filter(|c| c.cover && !c.to_estate)
                .map(|c| c.value_cents)
                .sum()
        }),
        insurance_to_estate_cents: ins.map_or(0, |e| e.to_estate_cents),
        insurance_deferred_cents: ins.map_or(0, |e| e.deferred.iter().map(|d| d.value_cents).sum()),
        duties_cents: by.iter().map(|r| r.duties_cents).sum(),
        net_cents: by.iter().map(|r| r.net_cents).sum(),
        gifts_cents: by.iter().map(|r| r.gifts_cents).sum(),
        inherited_from_first_cents: first.map_or(0, |(_, a, _)| a),
        recipients: by,
    }
}

fn gift_summaries(
    couple: &[&Person],
    persons: &[Person],
    donations: &[crate::transmission::Donation],
    union: Option<crate::life_insurance::Union>,
    date: NaiveDate,
) -> Vec<GiftSummary> {
    let pairs: Vec<AllowanceStatus> = transmission::household_pairs(donations, persons, union, date);
    couple
        .iter()
        .map(|p| {
            let mine: Vec<&AllowanceStatus> = pairs.iter().filter(|a| a.donor_id == p.id).collect();
            GiftSummary {
                donor_id: p.id,
                given_cents: donations
                    .iter()
                    .filter(|d| d.donor_id == p.id)
                    .map(|d| d.value_cents)
                    .sum(),
                tax_free_left_cents: mine.iter().map(|a| a.tax_free_left_cents).sum(),
                donee_ids: mine.iter().map(|a| a.donee_id).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};
    use crate::people::{NewPerson, Owner, Right};
    use crate::succession::SpouseOption;

    fn person(s: &Store, name: &str, relation: Relation, born: &str) -> i64 {
        s.create_person(&NewPerson {
            name: name.into(),
            relation,
            birth_date: Some(NaiveDate::parse_from_str(born, "%Y-%m-%d").unwrap()),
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
        .unwrap()
        .id
    }

    #[test]
    fn overview_compares_options_over_both_deaths() {
        let s = Store::in_memory().unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let me = s.list_persons().unwrap()[0].id;
        s.update_person(
            me,
            &NewPerson {
                name: "Moi".into(),
                relation: Relation::Me,
                birth_date: NaiveDate::from_ymd_opt(1956, 1, 1),
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            },
        )
        .unwrap();
        let spouse = person(&s, "Léa", Relation::Spouse, "1958-01-01");
        let k1 = person(&s, "Emma", Relation::Child, "1990-01-01");
        person(&s, "Hugo", Relation::Child, "1992-01-01");
        s.set_couple_union(Some(crate::life_insurance::Union::MarriedSeparateProperty))
            .unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Livret".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        s.set_valuation(acc.id, d, 2_000_000_00, "manuel").unwrap();
        s.set_account_owners(
            acc.id,
            &[Owner {
                person_id: me,
                share_bp: 10_000,
                right: Right::FullOwnership,
            }],
        )
        .unwrap();
        let o = s.transmission_overview(d).unwrap();
        // in 10 years: the Livret A has grown at its rate, the people are older
        let later = s.transmission_overview_in(d, 10, &[]).unwrap();
        assert_eq!(later.years, 10);
        assert_eq!(later.as_of, d.checked_add_months(chrono::Months::new(120)).unwrap());
        let gross = |o: &TransmissionOverview| {
            o.events
                .iter()
                .find(|e| e.deceased_id == me && e.after_id.is_none())
                .and_then(|e| e.succession.as_ref())
                .map(|s| s.estate.gross_cents)
                .unwrap()
        };
        let expected = (2_000_000_00f64 * (1.0 + crate::securities::perf::livret_a_rate(d)).powf((later.as_of - d).num_days() as f64 / 365.25)).round() as Cents;
        assert!((gross(&later) - expected).abs() < 1_000_00, "{} vs {expected}", gross(&later));
        assert_eq!(gross(&o), 2_000_000_00);
        // both orders
        assert_eq!(o.options.len(), 2);
        let set = o.options.iter().find(|x| x.first_id == me).unwrap();
        assert_eq!(set.rows.len(), 2);
        let usufruct = set
            .rows
            .iter()
            .find(|x| x.option == Some(SpouseOption::Usufruct))
            .unwrap();
        let quarter = set
            .rows
            .iter()
            .find(|x| x.option == Some(SpouseOption::Quarter))
            .unwrap();
        assert!(usufruct.current && !quarter.current);
        // the usufruct is not taxed again on the second death
        assert_eq!(usufruct.second_duties_cents, 0);
        assert!(quarter.second_duties_cents > 0);
        // four events: my death, Léa's, both in each order
        assert_eq!(o.events.len(), 4);
        let both = o.events.iter().find(|e| e.after_id == Some(me)).unwrap();
        let emma = both
            .recipients
            .iter()
            .find(|r| r.person_id == Some(k1))
            .unwrap();
        // default option: usufruct, Emma recovers full ownership without duties
        assert!(emma.recovered_cents > 0);
        let first = o
            .events
            .iter()
            .find(|e| e.deceased_id == me && e.after_id.is_none())
            .unwrap();
        let lea = first
            .recipients
            .iter()
            .find(|r| r.person_id == Some(spouse))
            .unwrap();
        assert!(lea.exempt && lea.usufruct == 1.0);
        assert_eq!(lea.usufruct_base_cents, 2_000_000_00);
        // Léa keeps nothing of her own here (separate property, no account)
        assert_eq!(lea.keeps_cents, 0);
        assert_eq!(o.gifts.len(), 2);
        // universal community with full attribution: nothing on the first death,
        // everything (both halves) on the second
        s.set_couple_union(Some(crate::life_insurance::Union::MarriedUniversalFull))
            .unwrap();
        let o = s.transmission_overview(d).unwrap();
        let first = o.events.iter().find(|e| e.deceased_id == me && e.after_id.is_none()).unwrap();
        let est = &first.succession.as_ref().unwrap().estate;
        assert_eq!(est.value_cents, 0);
        assert_eq!(est.matrimonial_cents, 1_000_000_00);
        let both = o.events.iter().find(|e| e.after_id == Some(me)).unwrap();
        let e2 = &both.succession.as_ref().unwrap().estate;
        assert_eq!(e2.gross_cents, 2_000_000_00);
        assert!(o.gifts.iter().all(|g| g.tax_free_left_cents > 0 && g.donee_ids.len() == 3));
    }

    #[test]
    fn renouncing_child_and_securities_per() {
        let s = Store::in_memory().unwrap();
        let d = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        let me = s.me().unwrap();
        let kid = person(&s, "Emma", Relation::Child, "1980-01-01");
        let grandkid = person(&s, "Lou", Relation::Grandchild, "2010-01-01");
        let mut lou = s.get_person(grandkid).unwrap();
        lou.parent_id = Some(kid);
        s.update_person(
            grandkid,
            &NewPerson {
                name: lou.name,
                relation: lou.relation,
                birth_date: lou.birth_date,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: Some(kid),
            },
        )
        .unwrap();
        let per = s
            .create_account(&NewAccount {
                name: "PER titres".into(),
                institution: String::new(),
                kind: AccountKind::Per,
            })
            .unwrap();
        s.set_valuation(per.id, d, 201_500_00, "manuel").unwrap();
        // an insurance PER is outside the estate; a securities one is in it, without a clause
        assert_eq!(s.life_contracts().unwrap().len(), 1);
        let mut profile = s.finance_profile().unwrap();
        profile.accounts.entry(per.id).or_default().securities_per = true;
        s.save_finance_profile(&profile).unwrap();
        assert!(s.life_contracts().unwrap().is_empty());
        assert!(s.life_contract(per.id).is_err());
        let heirs = |renounced: &[i64]| {
            let o = s.transmission_overview_in(d, 0, renounced).unwrap();
            let e = o.events.into_iter().find(|e| e.deceased_id == me).unwrap();
            e.succession
                .unwrap()
                .heirs
                .iter()
                .map(|h| (h.person_id, h.share_cents, h.allowance_cents))
                .collect::<Vec<_>>()
        };
        assert_eq!(heirs(&[]), vec![(kid, 200_000_00, 100_000_00)]);
        // she renounces: her child comes in her place, with her allowance
        assert_eq!(heirs(&[kid]), vec![(grandkid, 200_000_00, 100_000_00)]);
    }

    #[test]
    fn ifi_of_a_house_given_in_bare_ownership() {
        use crate::realestate::{Property, PropertyType, Usage};
        let s = Store::in_memory().unwrap();
        let today = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        let me = s.me().unwrap();
        let parent = person(&s, "Jean", Relation::Parent, "1952-06-01");
        let p = Property {
            account_id: 0,
            property_type: PropertyType::House,
            usage: Usage::SecondaryResidence,
            address: String::new(),
            commune_code: String::new(),
            commune_name: String::new(),
            surface_m2: None,
            purchase_date: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
            purchase_price_cents: 2_000_000_00,
            notary_fees_cents: 0,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 100.0,
            loans: vec![],
            acquisition: crate::realestate::Acquisition::Donation,
        };
        let acc = s.create_property("Maison", "", &p).unwrap().account_id;
        s.set_valuation(acc, today, 2_000_000_00, "manuel").unwrap();
        let o = |person_id, right| Owner { person_id, share_bp: 10_000, right };
        s.set_account_owners(acc, &[o(parent, Right::Usufruct), o(me, Right::BareOwnership)])
            .unwrap();
        let ifi = |who: i64| {
            let scope = crate::people::Scope { persons: vec![who], ..Default::default() };
            s.indicators(&scope, today).unwrap().ifi
        };
        assert_eq!((ifi(parent).taxable_cents, ifi(parent).duty_cents), (2_000_000_00, 7_400_00));
        assert_eq!((ifi(me).taxable_cents, ifi(me).duty_cents), (0, 0));
    }
}
