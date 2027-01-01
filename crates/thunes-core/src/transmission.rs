//! Wealth transfer: donations (including donation-partage), allowances and duties.
//!
//! French rules (CGI art. 777, 779, 784, 790 A bis, 790 G), dated where the law
//! changes: scales and allowances unchanged on 01/01/2027; cash gifts of 2027 follow
//! article 9 of the 2027 finance act (law n° 2026-1330 of 30/12/2026). These are
//! estimates to steer one's wealth, not a notarial deed: the notary's figures prevail.
//!
//! - Allowance per donor and per donee, which is restored 15 years
//!   after each donation (rappel fiscal / tax look-back).
//! - Family gift of cash (don familial de sommes d'argent): €31,865 more if the donor is
//!   under 80 and the donee is an adult (child, grandchild…). For a gift made in 2027:
//!   €70,000, whatever the donor's age, then a flat 6 % up to €150,000, outside the
//!   look-back; both within €300,000 per donee, all donors combined.
//! - Gift for a new home or an energy renovation: up to
//!   €100,000 per donor and donee, paid between 15/02/2025 and
//!   31/12/2026.
//! - Présents d'usage (customary gifts): exempt from duties.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;
use crate::people::{FULL_SHARE, Person, Relation, Right};

/// Years during which a donation uses up the allowance.
pub const RECALL_YEARS: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DonationKind {
    /// Donation-partage before a notary (often with a reserved usufruit).
    DonationPartage,
    /// Simple donation before a notary.
    #[serde(rename = "donation_simple")]
    SimpleDonation,
    /// Declared don manuel (manual gift: transfer, securities…).
    #[serde(rename = "don_manuel")]
    ManualGift,
    /// Family gift of cash (art. 790 G).
    #[serde(rename = "don_familial_argent")]
    FamilyCashGift,
    /// Gift for buying a new home or for renovation works (art. 790 A bis).
    #[serde(rename = "don_logement")]
    HousingGift,
    /// Présent d'usage (customary gift: birthday, wedding…), exempt from duties.
    #[serde(rename = "present_usage")]
    CustomaryGift,
}

impl DonationKind {
    pub const ALL: [Self; 6] = [
        Self::DonationPartage,
        Self::SimpleDonation,
        Self::ManualGift,
        Self::FamilyCashGift,
        Self::HousingGift,
        Self::CustomaryGift,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DonationPartage => "donation_partage",
            Self::SimpleDonation => "donation_simple",
            Self::ManualGift => "don_manuel",
            Self::FamilyCashGift => "don_familial_argent",
            Self::HousingGift => "don_logement",
            Self::CustomaryGift => "present_usage",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .unwrap_or(Self::ManualGift)
    }
}

/// Kinship between donor and donee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kinship {
    /// Parent → child (or child → parent).
    #[serde(rename = "ligne_directe")]
    DirectLine,
    #[serde(rename = "petit_enfant")]
    Grandchild,
    #[serde(rename = "arriere_petit_enfant")]
    GreatGrandchild,
    /// Spouse or PACS partner.
    #[serde(rename = "epoux")]
    Spouse,
    #[serde(rename = "frere_soeur")]
    Sibling,
    #[serde(rename = "neveu_niece")]
    NephewNiece,
    /// Grand-nephew or grand-niece: 4th degree (55 %, no allowance), but the family
    /// gift of cash is open to them when their parent has died (art. 790 G).
    #[serde(rename = "petit_neveu")]
    GrandNephew,
    /// Other relative up to the 4th degree (uncle or aunt receiving from a nephew,
    /// first cousin, great-uncle…): 55 %, no gift allowance.
    #[serde(rename = "parent_4e_degre")]
    FourthDegree,
    /// Relative beyond the 4th degree, or no family tie: 60 %.
    #[serde(rename = "autre")]
    Other,
}

impl Kinship {
    pub const ALL: [Self; 9] = [
        Self::DirectLine,
        Self::Grandchild,
        Self::GreatGrandchild,
        Self::Spouse,
        Self::Sibling,
        Self::NephewNiece,
        Self::GrandNephew,
        Self::FourthDegree,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectLine => "ligne_directe",
            Self::Grandchild => "petit_enfant",
            Self::GreatGrandchild => "arriere_petit_enfant",
            Self::Spouse => "epoux",
            Self::Sibling => "frere_soeur",
            Self::NephewNiece => "neveu_niece",
            Self::GrandNephew => "petit_neveu",
            Self::FourthDegree => "parent_4e_degre",
            Self::Other => "autre",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .unwrap_or(Self::Other)
    }

    /// Allowance of art. 779 (donations), in cents.
    pub fn allowance_cents(self) -> Cents {
        match self {
            Self::DirectLine => 100_000_00,
            Self::Grandchild => 31_865_00,
            Self::GreatGrandchild => 5_310_00, // art. 790 D (service-public F14203)
            Self::Spouse => 80_724_00,
            Self::Sibling => 15_932_00,
            Self::NephewNiece => 7_967_00,
            Self::GrandNephew | Self::FourthDegree | Self::Other => 0,
        }
    }

    /// The family gift of cash is open to these relationships.
    fn family_cash_eligible(self) -> bool {
        matches!(
            self,
            Self::DirectLine
                | Self::Grandchild
                | Self::GreatGrandchild
                | Self::NephewNiece
                | Self::GrandNephew
        )
    }

    /// Scale of art. 777: (bracket ceiling in cents, rate).
    fn scale(self) -> &'static [(Cents, f64)] {
        const DIRECT: &[(Cents, f64)] = &[
            (8_072_00, 0.05),
            (12_109_00, 0.10),
            (15_932_00, 0.15),
            (552_324_00, 0.20),
            (902_838_00, 0.30),
            (1_805_677_00, 0.40),
            (Cents::MAX, 0.45),
        ];
        const SPOUSE: &[(Cents, f64)] = &[
            (8_072_00, 0.05),
            (15_932_00, 0.10),
            (31_865_00, 0.15),
            (552_324_00, 0.20),
            (902_838_00, 0.30),
            (1_805_677_00, 0.40),
            (Cents::MAX, 0.45),
        ];
        const SIBLINGS: &[(Cents, f64)] = &[(24_430_00, 0.35), (Cents::MAX, 0.45)];
        // relatives up to the 4th degree (nephews and nieces included)
        const NEPHEW: &[(Cents, f64)] = &[(Cents::MAX, 0.55)];
        const OTHER: &[(Cents, f64)] = &[(Cents::MAX, 0.60)];
        match self {
            Self::DirectLine | Self::Grandchild | Self::GreatGrandchild => DIRECT,
            Self::Spouse => SPOUSE,
            Self::Sibling => SIBLINGS,
            Self::NephewNiece | Self::GrandNephew | Self::FourthDegree => NEPHEW,
            Self::Other => OTHER,
        }
    }

    /// Duties on a cumulative taxable share.
    pub fn duties_cents(self, taxable: Cents) -> Cents {
        let mut duties = 0.0;
        let mut floor = 0;
        for &(ceiling, rate) in self.scale() {
            if taxable <= floor {
                break;
            }
            duties += (taxable.min(ceiling) - floor) as f64 * rate;
            floor = ceiling;
        }
        duties.round() as Cents
    }
}

/// Family gift of cash, outside 2027 (art. 790 G).
pub const FAMILY_CASH_CENTS: Cents = 31_865_00;
/// Family gift of cash made in 2027 (2027 finance act, art. 9, IV).
pub const FAMILY_CASH_2027_CENTS: Cents = 70_000_00;
/// Cash gifts of 2027 beyond the exemption: flat rate (2027 finance act, art. 9, I).
pub const FLAT_RATE_2027: f64 = 0.06;
/// Ceiling of the flat rate per donor and donee.
pub const FLAT_RATE_2027_CENTS: Cents = 150_000_00;
/// Ceiling per donee, all donors combined: one for the exempt gifts, one for
/// the flat-rate ones.
pub const CASH_2027_DONEE_CENTS: Cents = 300_000_00;

fn is_2027(date: NaiveDate) -> bool {
    date.year() == 2027
}

/// Ceiling of the family gift of cash for a gift made on `date`.
pub fn family_cash_ceiling(date: NaiveDate) -> Cents {
    if is_2027(date) {
        FAMILY_CASH_2027_CENTS
    } else {
        FAMILY_CASH_CENTS
    }
}

/// What a donee can still receive in cash in 2027 under the two ceilings of
/// €300,000, given what the other donors gave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CashRoom {
    pub exempt_cents: Cents,
    pub flat_cents: Cents,
}

impl Default for CashRoom {
    fn default() -> Self {
        Self {
            exempt_cents: CASH_2027_DONEE_CENTS,
            flat_cents: CASH_2027_DONEE_CENTS,
        }
    }
}

/// Room left to `donor_id` by the other donors' 2027 cash gifts to the same donee.
pub fn cash_room(
    donations: &[Donation],
    donor_id: i64,
    donee_id: i64,
    persons: &[Person],
    date: NaiveDate,
) -> CashRoom {
    let mut donors: BTreeMap<i64, Vec<&Donation>> = BTreeMap::new();
    for d in donations.iter().filter(|d| {
        d.donee_id == donee_id
            && d.donor_id != donor_id
            && d.kind == DonationKind::FamilyCashGift
            && d.date <= date
    }) {
        donors.entry(d.donor_id).or_default().push(d);
    }
    let mut room = CashRoom::default();
    for list in donors.values() {
        let r = recall(list, persons, date, room);
        room.exempt_cents = (room.exempt_cents - r.exempt_2027).max(0);
        room.flat_cents = (room.flat_cents - r.flat).max(0);
    }
    room
}
pub const HOUSING_GIFT_CENTS: Cents = 100_000_00;
/// Housing gift: exemption capped at €300,000 per donee,
/// all donors combined (art. 790 A bis).
pub const HOUSING_GIFT_DONEE_CENTS: Cents = 300_000_00;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Donation {
    #[serde(default)]
    pub id: i64,
    pub date: NaiveDate,
    pub donor_id: i64,
    pub donee_id: i64,
    pub kind: DonationKind,
    pub kinship: Kinship,
    /// Taxable value transferred (for a nue-propriété: value of the
    /// nue-propriété per the art. 669 scale).
    pub value_cents: Cents,
    /// Right transferred.
    #[serde(default)]
    pub right: Right,
    /// Account or asset concerned, if any.
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Duties actually paid, if known.
    #[serde(default)]
    pub duties_paid_cents: Option<Cents>,
    #[serde(default)]
    pub note: String,
    /// Gift « hors part successorale » (préciput): not reported when the
    /// estate is shared, but limited to the disposable quota.
    #[serde(default)]
    pub outside_share: bool,
}

/// A particular bequest in a will (legs particulier): a sum of money, or all or part
/// of the testator's share of an account or asset, to one person. The legatee does
/// not bear the estate's debts; a bequest to an heir comes on top of their share
/// (art. 843 of the Civil Code), except for the spouse, on whose rights it is imputed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bequest {
    #[serde(default)]
    pub id: i64,
    pub testator_id: i64,
    pub beneficiary_id: i64,
    /// Account or asset bequeathed; `None` for a sum of money.
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Share of the testator's part of the account (10 000 = all of it).
    #[serde(default = "full_share")]
    pub share_bp: u32,
    /// Sum of money bequeathed (when no account).
    #[serde(default)]
    pub amount_cents: Option<Cents>,
    #[serde(default)]
    pub note: String,
}

fn full_share() -> u32 {
    FULL_SHARE
}

impl Bequest {
    pub fn validate(&self) -> crate::Result<()> {
        let invalid = |m: &str| Err(crate::Error::Invalid(m.into()));
        if self.testator_id == self.beneficiary_id {
            return invalid("on ne se lègue rien à soi-même : choisis un autre bénéficiaire");
        }
        match (self.account_id, self.amount_cents) {
            (Some(_), _) if self.share_bp == 0 || self.share_bp > FULL_SHARE => {
                invalid("la part léguée du compte doit être comprise entre 1 et 100 %")
            }
            (Some(_), _) => Ok(()),
            (None, Some(c)) if c > 0 => Ok(()),
            _ => invalid("indique le compte ou le bien légué, ou la somme léguée"),
        }
    }
}

impl Donation {
    pub fn validate(&self) -> crate::Result<()> {
        let invalid = |m: &str| Err(crate::Error::Invalid(m.into()));
        if self.value_cents <= 0 {
            return invalid("le montant de la donation doit être positif");
        }
        if self.donor_id == self.donee_id {
            return invalid("le donateur et le bénéficiaire doivent être différents");
        }
        Ok(())
    }
}

/// Tax status of a donor → donee pair at a date.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AllowanceStatus {
    pub donor_id: i64,
    pub donee_id: i64,
    pub kinship: Kinship,
    /// Total allowance for the kinship.
    pub allowance_cents: Cents,
    /// Taxable donations over the last 15 years (after exemptions).
    pub recalled_cents: Cents,
    pub allowance_left_cents: Cents,
    /// Family gift of cash still possible (0 if conditions are not met).
    pub family_cash_left_cents: Cents,
    /// Ceiling of that gift on the date: €70,000 in 2027, €31,865 otherwise.
    pub family_cash_ceiling_cents: Cents,
    /// Cash still taxable at the flat 6 % once the exemption is used (2027 only).
    pub flat_rate_left_cents: Cents,
    /// Reason why the family gift is not available, if applicable.
    pub family_cash_note: Option<String>,
    /// "Housing" gift still possible until 31/12/2026.
    pub housing_left_cents: Cents,
    /// Total transferable free of duties today.
    pub tax_free_left_cents: Cents,
    /// Estimated duties already owed over the period (scale applied to the cumulative total).
    pub duties_estimated_cents: Cents,
    /// Same, if the allowance turns out to apply before the 6 % on the 2027 cash gifts.
    pub duties_low_cents: Cents,
    pub duties_paid_cents: Cents,
    /// Date on which the oldest recalled donation leaves the look-back period.
    pub next_recharge: Option<(NaiveDate, Cents)>,
    /// Total ever given (all forms).
    pub total_given_cents: Cents,
}

fn plus_years(d: NaiveDate, years: u32) -> NaiveDate {
    d.checked_add_months(Months::new(12 * years))
        .unwrap_or(NaiveDate::MAX)
}

/// Taxable share of a set of recalled donations (exemptions deducted).
pub(crate) struct Recall {
    pub(crate) taxable: Cents,
    family_cash_used: Cents,
    /// Part of `family_cash_used` from 2027 gifts (ceiling per donee).
    exempt_2027: Cents,
    /// Cash given in 2027 taxed at the flat 6 %: outside the look-back of art. 784.
    flat: Cents,
    housing_used: Cents,
    paid: Cents,
    /// (date leaving the look-back period, taxable amount leaving)
    expiries: Vec<(NaiveDate, Cents)>,
}

/// Conditions of the exemptions of art. 790 G (family gift) and 790 A bis (housing
/// gift), checked at the gift date. An unknown birth date does not cause
/// the exemption to be lost (the record flags it separately).
pub(crate) fn exemption_ok(d: &Donation, persons: &[Person]) -> bool {
    let person = |id: i64| persons.iter().find(|p| p.id == id);
    let age = |id: i64| person(id).and_then(|p| p.age_at(d.date));
    // Nephews and nieces: only if the donor has no descendants; grand-nephews too,
    // and only in place of their parent who died (art. 790 G).
    let nephew_ok = !matches!(d.kinship, Kinship::NephewNiece | Kinship::GrandNephew)
        || !donor_has_descendants(d.donor_id, persons);
    let nephew_ok = nephew_ok
        && (d.kinship != Kinship::GrandNephew
            || person(d.donee_id).is_none_or(|p| parent_died_by(p, persons, d.date)));
    match d.kind {
        DonationKind::FamilyCashGift => {
            d.kinship.family_cash_eligible()
                && nephew_ok
                && (is_2027(d.date) || age(d.donor_id).is_none_or(|a| a < 80))
                && age(d.donee_id).is_none_or(|a| a >= 18)
        }
        DonationKind::HousingGift => {
            // art. 790 A bis stopped at nephews and nieces: no grand-nephew
            d.kinship.family_cash_eligible()
                && d.kinship != Kinship::GrandNephew
                && nephew_ok
                && housing_window_open(d.date)
        }
        _ => true,
    }
}

/// Does the donor have a child or grandchild among the tracked people?
fn donor_has_descendants(donor_id: i64, persons: &[Person]) -> bool {
    let Some(donor) = persons.iter().find(|p| p.id == donor_id) else {
        return false;
    };
    persons.iter().filter(|p| !p.archived && p.id != donor.id).any(|p| {
        matches!(generations(donor, p), Some((0, down)) if down > 0)
            && kinship_of(donor, p) != Kinship::Other
    })
}

/// Has this person's tracked parent ("child of") died by `date`? Unknown parent: we
/// cannot tell, so the condition is not held against them (the interface asks).
fn parent_died_by(p: &Person, persons: &[Person], date: NaiveDate) -> bool {
    match p.parent_id.and_then(|id| persons.iter().find(|q| q.id == id)) {
        Some(parent) => !parent.alive_at(date),
        None => true,
    }
}

pub(crate) fn recall(
    donations: &[&Donation],
    persons: &[Person],
    date: NaiveDate,
    room: CashRoom,
) -> Recall {
    let mut r = Recall {
        taxable: 0,
        family_cash_used: 0,
        exempt_2027: 0,
        flat: 0,
        housing_used: 0,
        paid: 0,
        expiries: vec![],
    };
    let mut sorted: Vec<&&Donation> = donations.iter().filter(|d| d.date <= date).collect();
    sorted.sort_by_key(|d| d.date);
    for d in sorted {
        let end = plus_years(d.date, RECALL_YEARS);
        if end <= date {
            continue;
        }
        let taxable = match d.kind {
            DonationKind::CustomaryGift => 0,
            DonationKind::FamilyCashGift if exemption_ok(d, persons) => {
                let mut exempt = d
                    .value_cents
                    .min(family_cash_ceiling(d.date) - r.family_cash_used)
                    .max(0);
                let mut flat = 0;
                if is_2027(d.date) {
                    exempt = exempt.min(room.exempt_cents - r.exempt_2027).max(0);
                    r.exempt_2027 += exempt;
                    flat = (d.value_cents - exempt)
                        .min(FLAT_RATE_2027_CENTS.min(room.flat_cents) - r.flat)
                        .max(0);
                    r.flat += flat;
                }
                r.family_cash_used += exempt;
                d.value_cents - exempt - flat
            }
            DonationKind::HousingGift if exemption_ok(d, persons) => {
                let exempt = d
                    .value_cents
                    .min(HOUSING_GIFT_CENTS - r.housing_used)
                    .max(0);
                r.housing_used += exempt;
                d.value_cents - exempt
            }
            _ => d.value_cents,
        };
        r.taxable += taxable;
        r.paid += d.duties_paid_cents.unwrap_or(0);
        if taxable > 0 {
            r.expiries.push((end, taxable));
        }
    }
    r
}

fn housing_window_open(date: NaiveDate) -> bool {
    let start = NaiveDate::from_ymd_opt(2025, 2, 15).expect("valid date");
    let end = NaiveDate::from_ymd_opt(2026, 12, 31).expect("valid date");
    (start..=end).contains(&date)
}

/// "Housing gift" exemption already received by a donee, all
/// donors combined (each donor within their €100,000 limit).
pub fn housing_received_cents(
    donations: &[Donation],
    donee_id: i64,
    persons: &[Person],
    date: NaiveDate,
) -> Cents {
    let mut donors: BTreeMap<i64, Vec<&Donation>> = BTreeMap::new();
    for d in donations.iter().filter(|d| d.donee_id == donee_id) {
        donors.entry(d.donor_id).or_default().push(d);
    }
    donors
        .values()
        .map(|list| recall(list, persons, date, CashRoom::default()).housing_used)
        .sum()
}

/// Caps a pair's remaining housing gift by the donee's ceiling.
pub fn cap_housing_left(
    status: &mut AllowanceStatus,
    donations: &[Donation],
    persons: &[Person],
    date: NaiveDate,
) {
    let left = (HOUSING_GIFT_DONEE_CENTS
        - housing_received_cents(donations, status.donee_id, persons, date))
    .max(0);
    status.housing_left_cents = status.housing_left_cents.min(left);
}

/// Status of each donor → donee pair with at least one donation.
pub fn allowances(
    donations: &[Donation],
    persons: &[Person],
    date: NaiveDate,
) -> Vec<AllowanceStatus> {
    let mut pairs: BTreeMap<(i64, i64), Vec<&Donation>> = BTreeMap::new();
    for d in donations {
        pairs.entry((d.donor_id, d.donee_id)).or_default().push(d);
    }
    pairs
        .into_iter()
        .map(|((donor, donee), list)| {
            // the kinship of the most recent donation prevails
            let kinship = list
                .iter()
                .max_by_key(|d| d.date)
                .map(|d| d.kinship)
                .unwrap_or(Kinship::Other);
            let room = cash_room(donations, donor, donee, persons, date);
            let mut st = status(donor, donee, kinship, &list, persons, date, room);
            cap_housing_left(&mut st, donations, persons, date);
            st
        })
        .collect()
}

/// Every pair worth showing: those with a recorded donation, then the household's
/// natural ones without any yet (the couple → children and grandchildren, the parents
/// of "Moi" → "Moi" and their siblings), with their full allowances.
pub fn household_pairs(
    donations: &[Donation],
    persons: &[Person],
    union: Option<crate::life_insurance::Union>,
    date: NaiveDate,
) -> Vec<AllowanceStatus> {
    let mut out = allowances(donations, persons, date);
    let live = |p: &&Person| !p.archived && p.alive_at(date);
    let of = |rs: &[Relation]| -> Vec<&Person> {
        persons
            .iter()
            .filter(live)
            .filter(|p| rs.contains(&p.relation))
            .collect()
    };
    let couple = of(&[Relation::Me, Relation::Spouse]);
    let descendants = of(&[Relation::Child, Relation::Grandchild, Relation::GreatGrandchild]);
    let elders = of(&[Relation::Parent, Relation::Grandparent]);
    let heirs = of(&[Relation::Me, Relation::Sibling]);
    let me = of(&[Relation::Me]);
    let relatives = of(&[
        Relation::Spouse,
        Relation::Sibling,
        Relation::NephewNiece,
        Relation::GrandNephew,
    ]);
    let spouse = of(&[Relation::Spouse]);
    let pairs = couple
        .iter()
        .flat_map(|d| descendants.iter().map(move |k| (*d, *k)))
        .chain(elders.iter().flat_map(|d| heirs.iter().map(move |k| (*d, *k))))
        // "Moi" → spouse or partner, brothers and sisters, nephews and nieces; spouse → "Moi"
        .chain(me.iter().flat_map(|d| relatives.iter().map(move |k| (*d, *k))))
        .chain(spouse.iter().flat_map(|d| me.iter().map(move |k| (*d, *k))));
    for (donor, donee) in pairs {
        if out
            .iter()
            .any(|a| a.donor_id == donor.id && a.donee_id == donee.id)
        {
            continue;
        }
        let kinship = crate::life_insurance::effective_kinship(kinship_of(donor, donee), union);
        // a stranger (step-child, cohabiting partner) or a 4th-degree relative has no
        // allowance: nothing to show (a grand-nephew only when the family gift is open)
        if matches!(kinship, Kinship::Other | Kinship::FourthDegree) {
            continue;
        }
        let room = cash_room(donations, donor.id, donee.id, persons, date);
        let mut st = status(donor.id, donee.id, kinship, &[], persons, date, room);
        cap_housing_left(&mut st, donations, persons, date);
        out.push(st);
    }
    out
}

/// Status of a given pair, even with no past donation (for simulation).
pub fn status(
    donor_id: i64,
    donee_id: i64,
    kinship: Kinship,
    list: &[&Donation],
    persons: &[Person],
    date: NaiveDate,
    room: CashRoom,
) -> AllowanceStatus {
    let r = recall(list, persons, date, room);
    // art. 779 II: a disabled donee has €159,325 more, whatever the kinship
    let disabled = persons
        .iter()
        .any(|p| p.id == donee_id && p.disabled);
    let allowance = kinship.allowance_cents()
        + if disabled {
            crate::life_insurance::DISABLED_ALLOWANCE
        } else {
            0
        };
    let taxable_net = (r.taxable - allowance).max(0);
    let age = |id: i64| {
        persons
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.age_at(date))
    };
    let nephew_blocked = matches!(kinship, Kinship::NephewNiece | Kinship::GrandNephew)
        && donor_has_descendants(donor_id, persons);
    let donee = persons.iter().find(|p| p.id == donee_id);
    let grand_nephew_blocked = kinship == Kinship::GrandNephew
        && donee.is_some_and(|p| !parent_died_by(p, persons, date));
    let family_cash_note = if !kinship.family_cash_eligible() {
        Some("réservé aux enfants, petits-enfants, arrière-petits-enfants, neveux et nièces".to_string())
    } else if nephew_blocked {
        Some(
            "pour un neveu ou une nièce, seulement si le donateur n'a ni enfant ni petit-enfant"
                .to_string(),
        )
    } else if grand_nephew_blocked {
        Some("pour un petit-neveu ou une petite-nièce, seulement si son parent est décédé".to_string())
    } else {
        match (age(donor_id), age(donee_id)) {
            (Some(a), _) if a >= 80 && !is_2027(date) => Some("le donateur doit avoir moins de 80 ans".into()),
            (_, Some(a)) if a < 18 => Some("le bénéficiaire doit être majeur (ou émancipé)".into()),
            (None, _) if !is_2027(date) => {
                Some("renseigne les dates de naissance pour vérifier les conditions d'âge".into())
            }
            (_, None) => Some("renseigne la date de naissance du bénéficiaire (il doit être majeur)".into()),
            _ => None,
        }
    };
    let (mut family_cash_left, mut flat_left) = (0, 0);
    if family_cash_note.is_none() {
        family_cash_left = family_cash_ceiling(date) - r.family_cash_used;
        if is_2027(date) {
            family_cash_left = family_cash_left.min(room.exempt_cents - r.exempt_2027);
            flat_left = FLAT_RATE_2027_CENTS.min(room.flat_cents) - r.flat;
        }
    }
    // Art. 790 A bis: children, grandchildren, great-grandchildren and, failing
    // descendants, nephews and nieces.
    let housing_eligible = matches!(
        kinship,
        Kinship::DirectLine | Kinship::Grandchild | Kinship::GreatGrandchild | Kinship::NephewNiece
    );
    let housing_left = if housing_eligible && !nephew_blocked && housing_window_open(date) {
        HOUSING_GIFT_CENTS - r.housing_used
    } else {
        0
    };
    let allowance_left = (allowance - r.taxable).max(0);
    let mut expiries = r.expiries.clone();
    expiries.sort();
    AllowanceStatus {
        donor_id,
        donee_id,
        kinship,
        allowance_cents: allowance,
        recalled_cents: r.taxable,
        allowance_left_cents: allowance_left,
        family_cash_left_cents: family_cash_left.max(0),
        family_cash_ceiling_cents: family_cash_ceiling(date),
        flat_rate_left_cents: flat_left.max(0),
        family_cash_note,
        housing_left_cents: housing_left.max(0),
        tax_free_left_cents: allowance_left + family_cash_left.max(0),
        duties_estimated_cents: kinship.duties_cents(taxable_net) + flat_duties(r.flat),
        duties_low_cents: kinship.duties_cents(taxable_net)
            + flat_duties((r.flat - allowance_left).max(0)),
        duties_paid_cents: r.paid,
        next_recharge: expiries.first().copied(),
        total_given_cents: list.iter().map(|d| d.value_cents).sum(),
    }
}

fn flat_duties(cents: Cents) -> Cents {
    (cents as f64 * FLAT_RATE_2027).round() as Cents
}

/// Simulation of a new donation: additional duties owed.
///
/// 2027 cash gifts: the law taxes what exceeds the exemption at 6 % and says nothing of
/// the allowance (€100,000 for a child…). The official example ignores it, notaries
/// apply it first: `duties_cents` follows the text, `duties_low_cents` the other reading.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GiftSimulation {
    pub value_cents: Cents,
    pub taxable_cents: Cents,
    pub duties_cents: Cents,
    /// Part of the gift taxed at the flat 6 % (2027 cash gifts).
    pub flat_rate_cents: Cents,
    /// Duties if the remaining allowance applies before the 6 %.
    pub duties_low_cents: Cents,
    /// Average duty rate on the amount given.
    pub effective_rate: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn simulate(
    kinship: Kinship,
    kind: DonationKind,
    previous: &[&Donation],
    value_cents: Cents,
    date: NaiveDate,
    donor_id: i64,
    donee_id: i64,
    persons: &[Person],
    room: CashRoom,
) -> GiftSimulation {
    let before = recall(previous, persons, date, room);
    let probe = Donation {
        id: 0,
        date,
        donor_id,
        donee_id,
        kind,
        kinship,
        value_cents,
        right: Right::FullOwnership,
        account_id: None,
        duties_paid_cents: None,
        note: String::new(),
        outside_share: false,
    };
    let mut all: Vec<&Donation> = previous.to_vec();
    all.push(&probe);
    let after = recall(&all, persons, date, room);
    let allowance = kinship.allowance_cents()
        + if persons.iter().any(|p| p.id == donee_id && p.disabled) {
            crate::life_insurance::DISABLED_ALLOWANCE
        } else {
            0
        };
    let net = |t: Cents| (t - allowance).max(0);
    let scale = kinship.duties_cents(net(after.taxable)) - kinship.duties_cents(net(before.taxable));
    let flat = after.flat - before.flat;
    let allowance_left = (allowance - after.taxable).max(0);
    let beyond_allowance = |flat: Cents| (flat - allowance_left).max(0);
    let duties = scale + flat_duties(flat);
    GiftSimulation {
        value_cents,
        taxable_cents: net(after.taxable) - net(before.taxable) + flat,
        duties_cents: duties,
        flat_rate_cents: flat,
        duties_low_cents: scale + flat_duties(beyond_allowance(after.flat))
            - flat_duties(beyond_allowance(before.flat)),
        effective_rate: if value_cents > 0 {
            duties as f64 / value_cents as f64
        } else {
            0.0
        },
    }
}

/// Value of the nue-propriété (bare ownership) of an asset transferred, based on the age of the donor
/// who keeps the usufruit (art. 669).
pub fn bare_ownership_value(full_value_cents: Cents, usufructuary_age: u32) -> Cents {
    (full_value_cents as f64 * (1.0 - crate::people::usufruct_rate(usufructuary_age))).round()
        as Cents
}

/// Generations between two relationships, through their closest common ancestor in
/// "Moi"'s family tree: `(donor, donee)` = how many generations each one is below
/// it. `(0, 2)`: the donor is the donee's grandparent; `(1, 1)`: brothers or sisters.
/// The spouse stands in "Moi"'s place towards the couple's descendants only (the
/// spouse is a stranger to "Moi"'s parents, siblings, nephews…). `None`: no family tie.
pub fn generations_from_relations(donor: Relation, donee: Relation) -> Option<(u8, u8)> {
    use Relation::*;
    let descendant = |r: Relation| matches!(r.position(), Some((0, d)) if d > 0);
    let (x, y) = match (donor, donee) {
        (Spouse, r) if descendant(r) => (Me, r),
        (r, Spouse) if descendant(r) => (r, Me),
        _ => (donor, donee),
    };
    let ((ax, bx), (ay, by)) = (x.position()?, y.position()?);
    // Both hang from "Moi"'s ancestor at height max(ax, ay) (the closest tie is
    // assumed: two nephews are taken as cousins unless their parent is known).
    let h = ax.max(ay);
    Some((h - ax + bx, h - ay + by))
}

/// Kinship from generations below the common ancestor (see [`generations`]).
fn kinship_from_generations(donor: u8, donee: u8) -> Kinship {
    match (donor, donee) {
        (0, 0) => Kinship::Other,
        // the donor is an ancestor of the donee
        (0, 1) => Kinship::DirectLine,
        (0, 2) => Kinship::Grandchild,
        (0, _) => Kinship::GreatGrandchild,
        // the donee is an ancestor of the donor (any degree: art. 779 I)
        (_, 0) => Kinship::DirectLine,
        (1, 1) => Kinship::Sibling,
        (1, 2) => Kinship::NephewNiece,
        (1, 3) => Kinship::GrandNephew,
        (x, y) if x + y <= 4 => Kinship::FourthDegree,
        _ => Kinship::Other,
    }
}

/// Kinship deduced from each person's relation to "Moi" (me) (donor or
/// deceased → beneficiary). Used for donations and assurance vie.
pub fn kinship_from_relations(donor: Relation, donee: Relation) -> Kinship {
    use Relation::*;
    match (donor, donee) {
        (Me, Spouse) | (Spouse, Me) => Kinship::Spouse,
        _ => generations_from_relations(donor, donee)
            .map_or(Kinship::Other, |(x, y)| kinship_from_generations(x, y)),
    }
}

/// Generations between two tracked people through their closest common ancestor:
/// [`generations_from_relations`], refined by the "child of" links (a person's own
/// child, two children of the same parent).
pub fn generations(donor: &Person, donee: &Person) -> Option<(u8, u8)> {
    if donee.parent_id == Some(donor.id) {
        return Some((0, 1));
    }
    if donor.parent_id == Some(donee.id) {
        return Some((1, 0));
    }
    if donor.parent_id.is_some() && donor.parent_id == donee.parent_id {
        return Some((1, 1));
    }
    generations_from_relations(donor.relation, donee.relation)
}

/// Kinship between two tracked people: [`kinship_from_relations`], refined by the
/// "child of" links, except that a child of only one of the couple is a stranger to
/// the other (step-child: no allowance, 60 %), and so is a step-grandparent.
pub fn kinship_of(donor: &Person, donee: &Person) -> Kinship {
    use Relation::*;
    let step = |child: &Person, parent: &Person| {
        child.relation == Child
            && matches!(parent.relation, Me | Spouse)
            && !child.is_child_of(parent)
    };
    if step(donee, donor) || step(donor, donee) {
        return Kinship::Other;
    }
    // "Moi"'s family is not related to the spouse's own children
    let not_mine = |c: &Person| c.relation == Child && c.parentage == crate::people::Parentage::Spouse;
    let my_side = |p: &Person| p.relation != Spouse && p.relation.position().is_some_and(|(up, _)| up > 0);
    if (my_side(donor) && not_mine(donee)) || (my_side(donee) && not_mine(donor)) {
        return Kinship::Other;
    }
    if matches!((donor.relation, donee.relation), (Me, Spouse) | (Spouse, Me)) {
        return Kinship::Spouse;
    }
    generations(donor, donee).map_or(Kinship::Other, |(x, y)| kinship_from_generations(x, y))
}

/// Kinship of every ordered pair of active people (donor or deceased → beneficiary),
/// so that the screens never guess it themselves.
pub fn kinship_matrix(persons: &[Person]) -> Vec<(i64, i64, Kinship)> {
    let active: Vec<&Person> = persons.iter().filter(|p| !p.archived).collect();
    active
        .iter()
        .flat_map(|a| {
            active
                .iter()
                .filter(move |b| b.id != a.id)
                .map(move |b| (a.id, b.id, kinship_of(a, b)))
        })
        .collect()
}

/// A donee's share in a donation to several people.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GiftShare {
    pub person_id: i64,
    /// Share of the asset received (10,000 = 100%).
    pub share_bp: u32,
    /// Kinship with the donor; deduced from relations if absent.
    #[serde(default)]
    pub kinship: Option<Kinship>,
    #[serde(default)]
    pub duties_paid_cents: Option<Cents>,
}

/// A donation, possibly to several donees (donation-partage
/// to the children), of an asset in full ownership or nue-propriété.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GiftDeed {
    pub date: NaiveDate,
    pub donor_id: i64,
    pub kind: DonationKind,
    /// Full ownership, or nue-propriété (the donor keeps the usufruit).
    pub right: Right,
    /// Value of the whole asset in full ownership, on the day of the deed.
    pub full_value_cents: Cents,
    #[serde(default)]
    pub account_id: Option<i64>,
    pub donees: Vec<GiftShare>,
    /// Replaces the asset's holders: donor as usufructuary, donees as bare owners.
    #[serde(default)]
    pub update_owners: bool,
    #[serde(default)]
    pub note: String,
    /// Made « hors part successorale »: not brought back when the estate is shared.
    #[serde(default)]
    pub outside_share: bool,
}

/// What a donee receives, and what it costs them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GiftLine {
    pub donee_id: i64,
    pub kinship: Kinship,
    /// Taxable value received (nue-propriété per the art. 669 scale).
    pub value_cents: Cents,
    /// Allowance and look-back before this donation.
    pub status: AllowanceStatus,
    pub simulation: GiftSimulation,
}

/// Taxable value of each share, remaining allowance and estimated duties.
/// Donations already recorded for this pair (except `ignore`) are recalled.
/// `union`: the couple's status; a cohabiting (concubin) "spouse" is taxed as a third party.
pub fn plan_gift(
    deed: &GiftDeed,
    previous: &[Donation],
    persons: &[Person],
    union: Option<crate::life_insurance::Union>,
) -> crate::Result<Vec<GiftLine>> {
    let invalid = |m: String| Err(crate::Error::Invalid(m));
    if deed.full_value_cents <= 0 {
        return invalid("indique la valeur du bien au jour de la donation".into());
    }
    if deed.donees.is_empty() {
        return invalid("ajoute au moins un bénéficiaire".into());
    }
    if deed.right == Right::Usufruct {
        return invalid("on ne suit pas la donation d'un usufruit seul".into());
    }
    let total: u32 = deed.donees.iter().map(|d| d.share_bp).sum();
    if total == 0 || total > FULL_SHARE || deed.donees.iter().any(|d| d.share_bp == 0) {
        return invalid(
            "les parts des bénéficiaires doivent être positives et ne pas dépasser 100 %".into(),
        );
    }
    let person = |id: i64| persons.iter().find(|p| p.id == id);
    let donor = person(deed.donor_id).ok_or(crate::Error::NotFound)?;
    let mut ids: Vec<i64> = deed.donees.iter().map(|d| d.person_id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != deed.donees.len() || ids.contains(&deed.donor_id) {
        return invalid(
            "chaque bénéficiaire n'apparaît qu'une fois, et n'est pas le donateur".into(),
        );
    }
    let bare_rate = if deed.right == Right::BareOwnership {
        let Some(age) = donor.age_at(deed.date) else {
            return invalid(format!(
                "renseigne la date de naissance de {} : la valeur de la nue-propriété dépend de son âge",
                donor.name
            ));
        };
        1.0 - crate::people::usufruct_rate(age)
    } else {
        1.0
    };
    deed.donees
        .iter()
        .map(|share| {
            let donee = person(share.person_id).ok_or(crate::Error::NotFound)?;
            let kinship = share.kinship.unwrap_or_else(|| {
                crate::life_insurance::effective_kinship(
                    kinship_of(donor, donee),
                    union,
                )
            });
            let value = (deed.full_value_cents as f64 * f64::from(share.share_bp)
                / f64::from(FULL_SHARE)
                * bare_rate)
                .round() as Cents;
            let pair: Vec<&Donation> = previous
                .iter()
                .filter(|d| {
                    d.donor_id == deed.donor_id
                        && d.donee_id == share.person_id
                        && d.date <= deed.date
                })
                .collect();
            let room = cash_room(previous, deed.donor_id, share.person_id, persons, deed.date);
            Ok(GiftLine {
                donee_id: share.person_id,
                kinship,
                value_cents: value,
                status: status(
                    deed.donor_id,
                    share.person_id,
                    kinship,
                    &pair,
                    persons,
                    deed.date,
                    room,
                ),
                simulation: simulate(
                    kinship,
                    deed.kind,
                    &pair,
                    value,
                    deed.date,
                    deed.donor_id,
                    share.person_id,
                    persons,
                    room,
                ),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::Relation;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn gift(date: &str, kind: DonationKind, value: Cents) -> Donation {
        Donation {
            id: 0,
            date: d(date),
            donor_id: 1,
            donee_id: 2,
            kind,
            kinship: Kinship::DirectLine,
            value_cents: value,
            right: Right::FullOwnership,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
            outside_share: false,
        }
    }

    fn person(id: i64, born: &str) -> Person {
        Person {
            id,
            name: String::new(),
            relation: Relation::Other,
            birth_date: Some(d(born)),
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        }
    }

    #[test]
    fn direct_line_scale() {
        // €50,000 taxable: 8,072×5% + 4,037×10% + 3,823×15% + 34,068×20% = €8,194.35
        assert_eq!(Kinship::DirectLine.duties_cents(50_000_00), 8_194_35);
        assert_eq!(Kinship::DirectLine.duties_cents(0), 0);
        assert_eq!(Kinship::Sibling.duties_cents(10_000_00), 3_500_00);
    }

    #[test]
    fn allowance_recall_and_recharge() {
        let persons = [person(1, "1965-01-01"), person(2, "1995-01-01")];
        let gifts = [
            gift("2015-06-01", DonationKind::DonationPartage, 60_000_00),
            gift("2024-03-01", DonationKind::ManualGift, 30_000_00),
            gift("2024-12-24", DonationKind::CustomaryGift, 2_000_00),
        ];
        let s = &allowances(&gifts, &persons, d("2026-12-03"))[0];
        assert_eq!(s.recalled_cents, 90_000_00);
        assert_eq!(s.allowance_left_cents, 10_000_00);
        assert_eq!(s.family_cash_left_cents, FAMILY_CASH_CENTS);
        assert_eq!(s.tax_free_left_cents, 10_000_00 + FAMILY_CASH_CENTS);
        assert_eq!(s.housing_left_cents, HOUSING_GIFT_CENTS);
        assert_eq!(s.duties_estimated_cents, 0);
        assert_eq!(s.next_recharge, Some((d("2030-06-01"), 60_000_00)));

        // after June 1st 2030, the donation-partage leaves the look-back period
        let later = &allowances(&gifts, &persons, d("2030-06-02"))[0];
        assert_eq!(later.allowance_left_cents, 70_000_00);
        assert_eq!(later.housing_left_cents, 0);
    }

    #[test]
    fn housing_gift_capped_per_donee() {
        let persons = [
            person(1, "1960-01-01"),
            person(2, "1995-01-01"),
            person(3, "1961-01-01"),
            person(4, "1940-01-01"),
            person(5, "1942-01-01"),
        ];
        let from = |donor: i64, kind: DonationKind, value: Cents| Donation {
            donor_id: donor,
            ..gift("2025-06-01", kind, value)
        };
        // Three donors have already given €100,000 each for a home
        let gifts = [
            from(1, DonationKind::HousingGift, 100_000_00),
            from(3, DonationKind::HousingGift, 100_000_00),
            from(4, DonationKind::HousingGift, 100_000_00),
            from(5, DonationKind::ManualGift, 1_000_00),
        ];
        let date = d("2026-12-05");
        assert_eq!(
            housing_received_cents(&gifts, 2, &persons, date),
            300_000_00
        );
        let all = allowances(&gifts, &persons, date);
        let fifth = all.iter().find(|s| s.donor_id == 5).unwrap();
        assert_eq!(fifth.housing_left_cents, 0);
        // With only two gifts, €100,000 remains (the donor's ceiling)
        let all = allowances(&gifts[1..], &persons, date);
        assert_eq!(
            all.iter()
                .find(|s| s.donor_id == 5)
                .unwrap()
                .housing_left_cents,
            HOUSING_GIFT_CENTS
        );
    }

    #[test]
    fn family_cash_needs_adult_donee_and_young_donor() {
        let persons = [person(1, "1965-01-01"), person(2, "2015-01-01")];
        let gifts = [gift("2026-01-01", DonationKind::ManualGift, 1_000_00)];
        let s = &allowances(&gifts, &persons, d("2026-12-03"))[0];
        assert_eq!(s.family_cash_left_cents, 0);
        assert!(s.family_cash_note.as_deref().unwrap().contains("majeur"));
    }

    #[test]
    fn simulate_beyond_allowance() {
        let prev = gift("2020-01-01", DonationKind::ManualGift, 100_000_00);
        let persons = [person(1, "1965-01-01"), person(2, "1995-01-01")];
        let sim = simulate(
            Kinship::DirectLine,
            DonationKind::SimpleDonation,
            &[&prev],
            50_000_00,
            d("2026-12-03"),
            1,
            2,
            &persons,
            CashRoom::default(),
        );
        assert_eq!(sim.taxable_cents, 50_000_00);
        assert_eq!(sim.duties_cents, 8_194_35);
        // family gift of cash: an extra €31,865 exempt
        let sim = simulate(
            Kinship::DirectLine,
            DonationKind::FamilyCashGift,
            &[&prev],
            31_865_00,
            d("2026-12-03"),
            1,
            2,
            &persons,
            CashRoom::default(),
        );
        assert_eq!(sim.duties_cents, 0);
    }

    #[test]
    fn exemptions_need_their_conditions() {
        let prev = gift("2020-01-01", DonationKind::ManualGift, 100_000_00);
        // 81-year-old donor: no family gift exemption (art. 790 G)
        let old = [person(1, "1945-01-01"), person(2, "1995-01-01")];
        let sim = simulate(
            Kinship::DirectLine,
            DonationKind::FamilyCashGift,
            &[&prev],
            31_865_00,
            d("2026-12-03"),
            1,
            2,
            &old,
            CashRoom::default(),
        );
        assert_eq!(sim.duties_cents, 4_567_35);
        // housing gift outside the art. 790 A bis window
        let persons = [person(1, "1965-01-01"), person(2, "1995-01-01")];
        let sim = simulate(
            Kinship::DirectLine,
            DonationKind::HousingGift,
            &[&prev],
            31_865_00,
            d("2027-02-01"),
            1,
            2,
            &persons,
            CashRoom::default(),
        );
        assert_eq!(sim.duties_cents, 4_567_35);
        let sim = simulate(
            Kinship::DirectLine,
            DonationKind::HousingGift,
            &[&prev],
            31_865_00,
            d("2026-12-03"),
            1,
            2,
            &persons,
            CashRoom::default(),
        );
        assert_eq!(sim.duties_cents, 0);
        // nephew: only if the donor has no child
        let mut fam = [
            person(1, "1965-01-01"),
            person(2, "1995-01-01"),
            person(3, "1998-01-01"),
        ];
        fam[0].relation = Relation::Me;
        fam[1].relation = Relation::NephewNiece;
        fam[2].relation = Relation::Child;
        let probe = Donation {
            kind: DonationKind::FamilyCashGift,
            kinship: Kinship::NephewNiece,
            ..gift("2026-06-01", DonationKind::ManualGift, 1)
        };
        assert!(!exemption_ok(&probe, &fam));
        assert!(exemption_ok(&probe, &fam[..2]));
    }

    /// Gift of cash in 2027 from 1 to 2.
    fn cash_2027(previous: &[&Donation], value: Cents, persons: &[Person], room: CashRoom) -> GiftSimulation {
        simulate(
            Kinship::DirectLine,
            DonationKind::FamilyCashGift,
            previous,
            value,
            d("2027-02-01"),
            1,
            2,
            persons,
            room,
        )
    }

    #[test]
    fn cash_gifts_of_2027() {
        let all = CashRoom::default();
        let used_up = gift("2022-01-01", DonationKind::ManualGift, 100_000_00);
        // service-public F10203: 85-year-old donor, €90,000: €20,000 at 6 % = €1,200
        let persons = [person(1, "1941-06-01"), person(2, "1990-01-01")];
        let sim = cash_2027(&[&used_up], 90_000_00, &persons, all);
        assert_eq!(sim.flat_rate_cents, 20_000_00);
        assert_eq!(sim.taxable_cents, 20_000_00);
        assert_eq!((sim.duties_cents, sim.duties_low_cents), (1_200_00, 1_200_00));
        // €50,000 with the allowance used up: nothing to pay
        assert_eq!(cash_2027(&[&used_up], 50_000_00, &persons, all).duties_cents, 0);
        // allowance intact: the two readings of the law differ
        let sim = cash_2027(&[], 90_000_00, &persons, all);
        assert_eq!((sim.duties_cents, sim.duties_low_cents), (1_200_00, 0));
        // €30,000 exempted in 2025 leave €40,000
        let y2025 = gift("2025-01-01", DonationKind::FamilyCashGift, 30_000_00);
        let young = [person(1, "1965-01-01"), person(2, "1990-01-01")];
        let sim = cash_2027(&[&used_up, &y2025], 90_000_00, &young, all);
        assert_eq!(sim.flat_rate_cents, 50_000_00);
        // beyond 70,000 + 150,000: back to the allowance and the scale
        let sim = cash_2027(&[&used_up], 240_000_00, &persons, all);
        assert_eq!(sim.flat_rate_cents, 150_000_00);
        assert_eq!(sim.duties_cents, 9_000_00 + 2_194_35);

        // no look-back for the flat-rate part, and the 2027 ceiling does not outlive 2027
        let given = gift("2027-02-01", DonationKind::FamilyCashGift, 90_000_00);
        let st = &allowances(std::slice::from_ref(&given), &persons, d("2027-03-01"))[0];
        assert_eq!(st.recalled_cents, 0);
        assert_eq!(st.allowance_left_cents, 100_000_00);
        assert_eq!(st.family_cash_left_cents, 0);
        assert_eq!(st.flat_rate_left_cents, 130_000_00);
        assert_eq!((st.duties_estimated_cents, st.duties_low_cents), (1_200_00, 0));
        let st = &allowances(&[given], &young, d("2028-03-01"))[0];
        assert_eq!((st.family_cash_left_cents, st.flat_rate_left_cents), (0, 0));
        assert_eq!(st.recalled_cents, 0);
    }

    #[test]
    fn cash_gifts_of_2027_capped_per_donee() {
        let persons: Vec<Person> = (1..=6)
            .map(|i| person(i, if i == 2 { "1990-01-01" } else { "1950-01-01" }))
            .collect();
        // four donors have given €70,000 each, exempt: €20,000 of exemption left
        let gifts: Vec<Donation> = [3, 4, 5, 6]
            .map(|donor| Donation {
                donor_id: donor,
                ..gift("2027-01-15", DonationKind::FamilyCashGift, 70_000_00)
            })
            .into();
        let room = cash_room(&gifts, 1, 2, &persons, d("2027-02-01"));
        assert_eq!(room.exempt_cents, 20_000_00);
        assert_eq!(room.flat_cents, 300_000_00);
        let sim = cash_2027(&[], 70_000_00, &persons, room);
        assert_eq!(sim.flat_rate_cents, 50_000_00);
        let st = status(1, 2, Kinship::DirectLine, &[], &persons, d("2027-02-01"), room);
        assert_eq!(st.family_cash_left_cents, 20_000_00);
    }

    #[test]
    fn cohabiting_partner_is_not_a_spouse() {
        use crate::life_insurance::{Union, effective_kinship};
        let k = kinship_from_relations(Relation::Me, Relation::Spouse);
        assert_eq!(
            effective_kinship(k, Some(Union::CivilPartnership)),
            Kinship::Spouse
        );
        assert_eq!(
            effective_kinship(k, Some(Union::Cohabiting)),
            Kinship::Other
        );
        // €50,000 given to a cohabiting partner (concubin): 60% with no allowance
        assert_eq!(
            Kinship::Other.duties_cents(50_000_00 - Kinship::Other.allowance_cents()),
            30_000_00
        );
    }

    #[test]
    fn gift_allowances_match_service_public() {
        // service-public.fr F14203, checked on 06/12/2026.
        assert_eq!(Kinship::DirectLine.allowance_cents(), 100_000_00);
        assert_eq!(Kinship::Grandchild.allowance_cents(), 31_865_00);
        assert_eq!(Kinship::GreatGrandchild.allowance_cents(), 5_310_00);
        assert_eq!(Kinship::Spouse.allowance_cents(), 80_724_00);
        assert_eq!(Kinship::Sibling.allowance_cents(), 15_932_00);
        assert_eq!(Kinship::NephewNiece.allowance_cents(), 7_967_00);
        // Example from the page: €100,000 taxable in direct line = €18,194.35
        // (the page rounds to €18,194).
        assert_eq!(Kinship::DirectLine.duties_cents(100_000_00), 18_194_35);
    }

    #[test]
    fn bare_ownership_from_age() {
        // 62-year-old donor: usufruit 40%, nue-propriété 60%
        assert_eq!(bare_ownership_value(400_000_00, 62), 240_000_00);
    }

    #[test]
    fn father_gives_bare_ownership_of_house_to_two_sons() {
        let mut father = person(4, "1958-03-10");
        father.relation = Relation::Parent;
        let mut me = person(1, "1990-01-01");
        me.relation = Relation::Me;
        let mut brother = person(5, "1993-01-01");
        brother.relation = Relation::Sibling;
        let persons = [me, brother, father];
        let deed = GiftDeed {
            date: d("2026-11-15"),
            donor_id: 4,
            kind: DonationKind::DonationPartage,
            right: Right::BareOwnership,
            full_value_cents: 400_000_00,
            account_id: None,
            donees: vec![
                GiftShare {
                    person_id: 1,
                    share_bp: 5_000,
                    kinship: None,
                    duties_paid_cents: None,
                },
                GiftShare {
                    person_id: 5,
                    share_bp: 5_000,
                    kinship: None,
                    duties_paid_cents: None,
                },
            ],
            update_owners: false,
            outside_share: false,
            note: String::new(),
        };
        let lines = plan_gift(&deed, &[], &persons, None).unwrap();
        // aged 68: nue-propriété 60% → 400,000 × 50% × 60% = €120,000 each
        assert_eq!(lines[0].kinship, Kinship::DirectLine);
        assert_eq!(lines[1].kinship, Kinship::DirectLine);
        assert_eq!(lines[0].value_cents, 120_000_00);
        // €100,000 allowance: €20,000 taxed in direct line
        // 8,072×5% + 4,037×10% + 3,823×15% + 4,068×20% = €2,194.35
        assert_eq!(lines[0].simulation.taxable_cents, 20_000_00);
        assert_eq!(lines[0].simulation.duties_cents, 2_194_35);
        assert_eq!(lines[0].status.allowance_left_cents, 100_000_00);

        // without the donor's birth date, no nue-propriété value
        let mut no_birth = persons.clone();
        no_birth[2].birth_date = None;
        assert!(plan_gift(&deed, &[], &no_birth, None).is_err());
        // a €30,000 don manuel 5 years ago reduces the allowance
        let mut prev = gift("2021-06-01", DonationKind::ManualGift, 30_000_00);
        prev.donor_id = 4;
        prev.donee_id = 1;
        let lines = plan_gift(&deed, &[prev], &persons, None).unwrap();
        assert_eq!(lines[0].status.allowance_left_cents, 70_000_00);
        assert_eq!(lines[0].simulation.taxable_cents, 50_000_00);
        assert_eq!(lines[1].simulation.taxable_cents, 20_000_00);
    }

    #[test]
    fn kinship_guess() {
        use Relation::*;
        assert_eq!(kinship_from_relations(Parent, Me), Kinship::DirectLine);
        assert_eq!(kinship_from_relations(Parent, Sibling), Kinship::DirectLine);
        assert_eq!(kinship_from_relations(Me, Child), Kinship::DirectLine);
        assert_eq!(kinship_from_relations(Parent, Child), Kinship::Grandchild);
        assert_eq!(kinship_from_relations(Me, Sibling), Kinship::Sibling);
        assert_eq!(kinship_from_relations(Parent, Spouse), Kinship::Other);
    }

    #[test]
    fn extended_family_kinships() {
        use Relation::*;
        let k = kinship_from_relations;
        // ascendants of any degree are direct line (100 000 €)
        assert_eq!(k(Me, Grandparent), Kinship::DirectLine);
        assert_eq!(k(Grandparent, Me), Kinship::Grandchild);
        assert_eq!(k(Grandparent, Sibling), Kinship::Grandchild);
        assert_eq!(k(Grandparent, Child), Kinship::GreatGrandchild);
        assert_eq!(k(Me, GreatGrandchild), Kinship::GreatGrandchild);
        // the spouse stands in for "Moi" towards the couple's descendants only
        assert_eq!(k(Spouse, Grandchild), Kinship::Grandchild);
        assert_eq!(k(Spouse, NephewNiece), Kinship::Other);
        assert_eq!(k(Spouse, Parent), Kinship::Other);
        // collaterals
        assert_eq!(k(Me, NephewNiece), Kinship::NephewNiece);
        assert_eq!(k(UncleAunt, Me), Kinship::NephewNiece);
        assert_eq!(k(UncleAunt, Sibling), Kinship::NephewNiece);
        assert_eq!(k(Me, UncleAunt), Kinship::FourthDegree); // 3rd degree, upwards
        assert_eq!(k(NephewNiece, Me), Kinship::FourthDegree);
        assert_eq!(k(Me, Cousin), Kinship::FourthDegree);
        assert_eq!(k(Me, GreatUncle), Kinship::FourthDegree);
        assert_eq!(k(Me, GrandNephew), Kinship::GrandNephew);
        assert_eq!(k(Sibling, NephewNiece), Kinship::NephewNiece);
        assert_eq!(k(Me, DistantRelative), Kinship::Other); // 5th degree: 60 %
        assert_eq!(k(Me, Other), Kinship::Other);
        // taxes: 55 % up to the 4th degree, 60 % beyond
        assert_eq!(Kinship::FourthDegree.duties_cents(10_000_00), 5_500_00);
        assert_eq!(Kinship::Other.duties_cents(10_000_00), 6_000_00);
        assert_eq!(Kinship::FourthDegree.allowance_cents(), 0);
    }

    #[test]
    fn child_of_links_refine_the_kinship() {
        let mut a = person(10, "2010-01-01");
        a.relation = Relation::Grandchild;
        let mut b = person(11, "2012-01-01");
        b.relation = Relation::Grandchild;
        // without a link two grandchildren are taken as cousins
        assert_eq!(kinship_of(&a, &b), Kinship::FourthDegree);
        a.parent_id = Some(3);
        b.parent_id = Some(3);
        assert_eq!(kinship_of(&a, &b), Kinship::Sibling);
        let mut kid = person(3, "1990-01-01");
        kid.relation = Relation::Child;
        assert_eq!(kinship_of(&kid, &a), Kinship::DirectLine);
        // "Moi"'s uncle is a stranger to the spouse's own child
        let mut uncle = person(20, "1950-01-01");
        uncle.relation = Relation::UncleAunt;
        kid.parentage = crate::people::Parentage::Spouse;
        assert_eq!(kinship_of(&uncle, &kid), Kinship::Other);
    }

    #[test]
    fn family_gift_to_a_grand_nephew_needs_their_parent_gone() {
        let mut me = person(1, "1960-01-01");
        me.relation = Relation::Me;
        let mut nephew = person(2, "1985-01-01");
        nephew.relation = Relation::NephewNiece;
        let mut gn = person(3, "2005-01-01");
        gn.relation = Relation::GrandNephew;
        gn.parent_id = Some(2);
        let mut persons = vec![me, nephew, gn];
        // the housing gift never extended to them, parent alive or not
        let housing = |persons: &[Person]| {
            exemption_ok(
                &Donation {
                    donee_id: 3,
                    kinship: Kinship::GrandNephew,
                    ..gift("2026-06-01", DonationKind::HousingGift, 1)
                },
                persons,
            )
        };
        assert!(!housing(&persons));
        let st = status(1, 3, Kinship::GrandNephew, &[], &persons, d("2026-12-12"), CashRoom::default());
        assert_eq!(st.family_cash_left_cents, 0);
        assert!(st.family_cash_note.unwrap().contains("parent est décédé"));
        persons[1].death_date = Some(d("2020-01-01"));
        let st = status(1, 3, Kinship::GrandNephew, &[], &persons, d("2026-12-12"), CashRoom::default());
        assert_eq!(st.family_cash_left_cents, FAMILY_CASH_CENTS);
        assert_eq!(st.allowance_cents, 0);
        assert!(!housing(&persons));
        assert_eq!(st.housing_left_cents, 0);
    }
}
