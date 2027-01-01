//! Life insurance (assurance vie, and insurance-based PER): beneficiary clause and
//! taxation on death.
//!
//! French rules, checked on service-public.gouv.fr on 01/01/2027 (F22414, F34982:
//! unchanged by the 2027 finance act):
//!
//! - **Art. 990 I of the CGI** (French tax code): capital arising from premiums paid
//!   before the insured turns 70 (gains included). Allowance of €152,500 per
//!   beneficiary, across all contracts of the same insured, then 20% up to €700,000
//!   taxable and 31.25% above. With a dismembered clause (démembrement), the
//!   usufructuary and bare owners (nus-propriétaires) are beneficiaries pro rata to
//!   the art. 669 scale, and the allowance is split in the same proportions.
//! - **Art. 757 B**: premiums paid after 70 (gains are exempt). Global allowance of
//!   €30,500 per insured, shared pro rata among taxable beneficiaries; the excess
//!   follows inheritance duties (art. 777 scale, after the remaining inheritance
//!   allowance).
//! - **Exempt** (art. 796-0 bis): the spouse or PACS partner.
//! - **Insurance-based PER**: death before 70 → 990 I on the whole capital;
//!   after 70 → 757 B on the whole capital, gains included (service-public F34982).
//!   A PER held on a securities account has no clause: it belongs to the estate.
//!
//! These are "if death occurred on such a date" estimates to steer one's clause, not
//! an actual estate settlement: the notary and the insurer are authoritative.

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents, Valuation};
use crate::people::{Person, Relation, Right, usufruct_rate};
use crate::transmission::{CashRoom, Donation, DonationKind, Kinship, recall};

/// Art. 990 I allowance per beneficiary.
pub const ALLOWANCE_990I: Cents = 152_500_00;
/// Taxable portion (after allowance) taxed at 20%; above it, 31.25%.
pub const BRACKET_990I: Cents = 700_000_00;
/// Art. 757 B global allowance, per insured.
pub const ALLOWANCE_757B: Cents = 30_500_00;
/// Inheritance allowance when no other allowance applies (art. 788 IV).
pub const DEFAULT_SUCCESSION_ALLOWANCE: Cents = 1_594_00;
/// Possible ranks in a clause ("failing whom… failing whom…").
pub const MAX_RANK: u8 = 5;
/// Sum of the shares of a rank: 100%.
pub const FULL: u32 = 10_000;
/// Additional allowance for a disabled person (art. 779 II), on inheritance.
pub const DISABLED_ALLOWANCE: Cents = 159_325_00;
/// Social levies on death on the unit-linked (unités de compte) gains of a life
/// insurance (17.2%, excluded from the 2026 CSG increase). A PER paid out on death
/// bears none.
pub const SOCIAL_RATE_AV: f64 = 0.172;

/// Beneficiary-specific exemption, in addition to that of the spouse or PACS partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exemption {
    #[default]
    #[serde(rename = "aucune")]
    None,
    /// Brother or sister who is single, widowed, divorced or separated, over 50 or
    /// infirm, and has lived with the deceased for 5 years (art. 796-0 ter).
    #[serde(rename = "frere_soeur")]
    Sibling,
    /// Body listed in art. 795 of the CGI: the State, local authorities, public
    /// institutions, associations and foundations recognised as being of public utility,
    /// endowment funds… A mere general-interest association does not qualify.
    #[serde(rename = "organisme")]
    Charity,
}

impl Exemption {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "aucune",
            Self::Sibling => "frere_soeur",
            Self::Charity => "organisme",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "frere_soeur" => Self::Sibling,
            "organisme" => Self::Charity,
            _ => Self::None,
        }
    }
}

/// Payout trigger of a jointly subscribed contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unwind {
    /// Paid on the first death of the two co-insured.
    #[default]
    #[serde(rename = "premier_deces")]
    FirstDeath,
    /// The contract continues for the survivor and is only paid on the second death.
    #[serde(rename = "second_deces")]
    SecondDeath,
}

impl Unwind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FirstDeath => "premier_deces",
            Self::SecondDeath => "second_deces",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s == "second_deces" {
            Self::SecondDeath
        } else {
            Self::FirstDeath
        }
    }
}

/// Status of the "Moi" (me) + spouse couple: it determines the exemption and heir status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Union {
    /// Married under a community property regime (the default regime).
    #[serde(rename = "marie_communaute")]
    MarriedCommunity,
    /// Married under separation of property.
    #[serde(rename = "marie_separation")]
    MarriedSeparateProperty,
    /// Married under participation in acquests (separation during the marriage, the
    /// gains are shared at dissolution through a claim the notary computes).
    #[serde(rename = "marie_participation")]
    MarriedParticipation,
    /// Married under universal community: everything is common.
    #[serde(rename = "marie_communaute_universelle")]
    MarriedUniversal,
    /// Universal community with full attribution to the survivor: the whole community
    /// goes to the surviving spouse through the marriage contract, outside the estate.
    #[serde(rename = "marie_communaute_universelle_integrale")]
    MarriedUniversalFull,
    #[serde(rename = "pacse")]
    CivilPartnership,
    #[serde(rename = "concubin")]
    Cohabiting,
}

impl Union {
    pub fn married(self) -> bool {
        !matches!(self, Self::CivilPartnership | Self::Cohabiting)
    }

    /// The couple's fully-owned assets are split half and half on death.
    pub fn community(self) -> bool {
        matches!(
            self,
            Self::MarriedCommunity | Self::MarriedUniversal | Self::MarriedUniversalFull
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MarriedCommunity => "marie_communaute",
            Self::MarriedSeparateProperty => "marie_separation",
            Self::MarriedParticipation => "marie_participation",
            Self::MarriedUniversal => "marie_communaute_universelle",
            Self::MarriedUniversalFull => "marie_communaute_universelle_integrale",
            Self::CivilPartnership => "pacse",
            Self::Cohabiting => "concubin",
        }
    }

    /// Wording shown to the user (dossier for relatives, bilan).
    pub fn label(self) -> &'static str {
        match self {
            Self::MarriedCommunity => "Mariés sans contrat (communauté réduite aux acquêts)",
            Self::MarriedSeparateProperty => "Mariés sous séparation de biens",
            Self::MarriedParticipation => "Mariés sous participation aux acquêts",
            Self::MarriedUniversal => "Mariés sous communauté universelle",
            Self::MarriedUniversalFull => {
                "Mariés sous communauté universelle avec attribution intégrale au survivant"
            }
            Self::CivilPartnership => "Pacsés",
            Self::Cohabiting => "En concubinage (sans mariage ni PACS)",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "marie_communaute" => Self::MarriedCommunity,
            "marie_separation" => Self::MarriedSeparateProperty,
            "marie_participation" => Self::MarriedParticipation,
            "marie_communaute_universelle" => Self::MarriedUniversal,
            "marie_communaute_universelle_integrale" => Self::MarriedUniversalFull,
            "pacse" => Self::CivilPartnership,
            "concubin" => Self::Cohabiting,
            _ => return None,
        })
    }
}

/// A beneficiary named in the clause.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beneficiary {
    /// 1 = first rank, 2 = "failing whom", etc.
    pub rank: u8,
    /// Person tracked in Thunes, or `None` for a free-text label
    /// ("mes héritiers" (my heirs), a charity, a friend…).
    #[serde(default)]
    pub person_id: Option<i64>,
    #[serde(default)]
    pub label: String,
    /// Kinship with the insured (determines taxation).
    pub kinship: Kinship,
    /// Share within the rank, in basis points (10,000 = 100%).
    pub share_bp: u32,
    /// Full ownership, usufruct or bare ownership (dismembered clause).
    #[serde(default)]
    pub right: Right,
    /// Birth date of a free-text beneficiary (to value a usufruct).
    #[serde(default)]
    pub birth_date: Option<NaiveDate>,
    /// The beneficiary has accepted the clause: it can no longer be changed without them.
    #[serde(default)]
    pub accepted: bool,
    #[serde(default)]
    pub exemption: Exemption,
    /// Disabled person: additional €159,325 inheritance allowance (757 B).
    #[serde(default)]
    pub disabled: bool,
    /// « Vivant ou représenté »: if they died first, their descendants take their share
    /// (the other beneficiaries of the rank otherwise).
    #[serde(default)]
    pub represented: bool,
}

/// Beneficiary clause of a contract (1:1 with a life insurance or PER account).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    pub account_id: i64,
    /// Insured: the person whose death triggers the payout.
    pub insured_id: i64,
    /// Exact text of the clause, as worded with the insurer.
    #[serde(default)]
    pub clause_text: String,
    /// Premiums paid before / after 70. `None`: derived from cumulative deposits.
    #[serde(default)]
    pub premiums_before_70_cents: Option<Cents>,
    #[serde(default)]
    pub premiums_after_70_cents: Option<Cents>,
    /// Premiums paid before 13 October 1998 (part of the above): not taxed on death,
    /// except those paid after 70 on a contract opened from 20 November 1991.
    #[serde(default)]
    pub premiums_before_1998_cents: Option<Cents>,
    /// Date the clause was last reviewed.
    #[serde(default)]
    pub reviewed_on: Option<NaiveDate>,
    /// Co-insured of a jointly subscribed contract (usually the spouse).
    #[serde(default)]
    pub co_insured_id: Option<i64>,
    #[serde(default)]
    pub unwind: Unwind,
    /// Share of the contract in unit-linked funds (social levies on their gains on death).
    #[serde(default)]
    pub uc_share_bp: Option<u32>,
    #[serde(default)]
    pub beneficiaries: Vec<Beneficiary>,
}

impl Contract {
    pub fn validate(&self) -> crate::Result<()> {
        let invalid = |m: String| Err(crate::Error::Invalid(m));
        for b in &self.beneficiaries {
            if b.rank == 0 || b.rank > MAX_RANK {
                return invalid(format!("rang {} invalide (1 à {MAX_RANK})", b.rank));
            }
            if b.share_bp == 0 || b.share_bp > FULL {
                return invalid("chaque part doit être comprise entre 0 et 100 %".into());
            }
            if b.person_id.is_none() && b.label.trim().is_empty() {
                return invalid("un bénéficiaire sans personne liée doit avoir un nom".into());
            }
            if b.person_id == Some(self.insured_id) {
                return invalid(
                    "l'assuré ne peut pas être son propre bénéficiaire au décès".into(),
                );
            }
            if b.exemption == Exemption::Sibling && b.kinship != Kinship::Sibling {
                return invalid(
                    "l'exonération des frères et sœurs ne vaut que pour un frère ou une sœur"
                        .into(),
                );
            }
        }
        if self.co_insured_id == Some(self.insured_id) {
            return invalid("le co-assuré doit être une autre personne que l'assuré".into());
        }
        if self.uc_share_bp.is_some_and(|u| u > FULL) {
            return invalid("la part en unités de compte ne peut pas dépasser 100 %".into());
        }
        for rank in self.ranks() {
            let sum = |r: Right| -> u32 {
                self.beneficiaries
                    .iter()
                    .filter(|b| b.rank == rank && b.right == r)
                    .map(|b| b.share_bp)
                    .sum()
            };
            let (pp, us, np) = (
                sum(Right::FullOwnership),
                sum(Right::Usufruct),
                sum(Right::BareOwnership),
            );
            if pp + us != FULL || pp + np != FULL {
                return invalid(if us + np == 0 {
                    format!(
                        "les parts du rang {rank} doivent totaliser 100 % (actuellement {} %)",
                        pp / 100
                    )
                } else {
                    format!(
                        "rang {rank} : pleine propriété + usufruit et pleine propriété + nue-propriété doivent chacun faire 100 %"
                    )
                });
            }
        }
        for p in [self.premiums_before_70_cents, self.premiums_after_70_cents]
            .into_iter()
            .flatten()
        {
            if p < 0 {
                return invalid("les primes versées ne peuvent pas être négatives".into());
            }
        }
        Ok(())
    }

    /// Ranks in use, in order.
    pub fn ranks(&self) -> Vec<u8> {
        let mut r: Vec<u8> = self.beneficiaries.iter().map(|b| b.rank).collect();
        r.sort_unstable();
        r.dedup();
        r
    }
}

/// What the estimate knows about the household beyond the contracts.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// Couple status; `None`: unknown (assumed married for devolution, with a reminder).
    pub union: Option<Union>,
    /// Each insured's estate outside life insurance, for art. 757 B.
    pub estates: HashMap<i64, Estate>,
}

/// A person's estate outside life insurance: enough to place art. 757 B on the scale.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Estate {
    /// Net share of accounts and assets (usufruct excluded, it ends on death).
    pub value_cents: Cents,
    /// Half of the spouse's unsettled contracts paid for by the community: it enters
    /// the civil division (Praslicka case law) but is not taxed on the first death
    /// (Ciot ministerial answer, 2016). Not included in `value_cents`.
    pub praslicka_cents: Cents,
    /// Legal heirs and their share (children in equal shares, married spouse 1/4).
    pub heirs: Vec<(i64, f64)>,
    /// False when other, unmodelled heirs are possible (no child: parents, brothers
    /// and sisters): 757 B duties are then only a minimum.
    pub complete: bool,
    /// Breakdown of the taxable net estate (`value_cents`): gross assets, deductible
    /// debts, capital repaid by borrower insurance, 20% main-home allowance and flat
    /// funeral allowance.
    #[serde(default)]
    pub gross_cents: Cents,
    #[serde(default)]
    pub debts_cents: Cents,
    #[serde(default)]
    pub insurance_repaid_cents: Cents,
    #[serde(default)]
    pub main_home_allowance_cents: Cents,
    #[serde(default)]
    pub funeral_cents: Cents,
    /// Universal community with full attribution: the deceased's half of the
    /// community, which the survivor receives through the marriage contract (outside
    /// the estate, no duties). Not included in `value_cents`.
    #[serde(default)]
    pub matrimonial_cents: Cents,
    /// Who inherits what, by right (full ownership, usufruct, bare ownership).
    #[serde(default)]
    pub devolution: Option<crate::succession::Devolution>,
    /// Account by account: the deceased's share, net of the debt it carries.
    #[serde(default)]
    pub lines: Vec<EstateLine>,
    /// Particular bequests of the will, valued.
    #[serde(default)]
    pub bequests: Vec<BequestValue>,
    /// Participation in acquests: the claim of the estate on the survivor (positive,
    /// the deceased enriched less during the marriage) or its debt to them (negative).
    /// Included in `value_cents` (and in `gross_cents` or `debts_cents`).
    #[serde(default)]
    pub participation_cents: Cents,
}

/// A particular bequest, valued at the date.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BequestValue {
    pub bequest_id: i64,
    pub beneficiary_id: i64,
    /// The account or asset, or « Somme d'argent ».
    pub label: String,
    pub cents: Cents,
}

/// One account or asset in an estate.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EstateLine {
    pub account_id: i64,
    pub name: String,
    /// Share of the value counted in the estate (after the debt it carries).
    pub cents: Cents,
    /// Fraction of the account counted (half of a common asset, an own share…).
    pub factor: f64,
    /// Goes to the survivor through the marriage contract instead.
    pub matrimonial: bool,
    /// Own property: held before the marriage, or received by gift or inheritance.
    #[serde(default)]
    pub own: bool,
}

/// Flat funeral expense deduction allowed without receipts (art. 775 of the CGI).
pub const FUNERAL_ALLOWANCE_CENTS: Cents = 1_500_00;
/// Allowance on the main home occupied by the spouse, the PACS partner, a minor or
/// protected child, or an adult child who cannot work because of a disability (art. 764
/// bis of the CGI; service-public F14198).
pub const MAIN_HOME_ALLOWANCE: f64 = 0.20;

/// An heir's duties on the estate outside life insurance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeirDuty {
    pub person_id: i64,
    pub name: String,
    pub fraction: f64,
    /// Particular bequest received on top of the share (included in `share_cents`).
    #[serde(default)]
    pub bequest_cents: Cents,
    /// Rights received, as fractions of the estate (see [`crate::succession::HeirShare`]).
    pub full: f64,
    pub usufruct: f64,
    pub bare: f64,
    pub share_cents: Cents,
    /// Recalled gifts less than 15 years old.
    pub recalled_cents: Cents,
    /// Allowance still available before this inheritance.
    pub allowance_cents: Cents,
    pub exempt: bool,
    pub duties_cents: Cents,
    /// Duties under the other reading of art. 784 of the CGI, when a past gift is
    /// involved and the point is not settled (equal to `duties_cents` otherwise):
    /// - a gift covered by its own allowance (€31,865 for a grandchild, art. 790 B)
    ///   would leave the inheritance allowance untouched (€1,594 of art. 788 IV, or
    ///   the represented parent's): art. 784 does not list art. 788;
    /// - gifts to a represented parent would not reduce the allowance their
    ///   representatives share (they are not gifts to them);
    /// - nephews and nieces alone in place of the only brother or sister: the brother
    ///   and sister scale by representation, or 55 % in their own right.
    ///
    /// `duties_cents` keeps the prudent reading; the interface shows both.
    #[serde(default)]
    pub duties_low_cents: Cents,
}

/// A person's estate outside life insurance, if they died on the date.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SuccessionEstimate {
    pub deceased_id: i64,
    pub estate: Estate,
    pub heirs: Vec<HeirDuty>,
    pub duties_cents: Cents,
    /// Civil recall of gifts made in advance on inheritance (art. 843 of the Civil
    /// Code): one line per heir concerned. Empty when no gift is to be reported.
    #[serde(default)]
    pub civil_recall: Vec<CivilRecall>,
    /// Gifts « hors part successorale » above the disposable quota: the excess may be
    /// reduced at the request of the children (art. 919-2 of the Civil Code).
    #[serde(default)]
    pub outside_share_excess_cents: Cents,
    /// Particular bequests, after any reduction to the disposable quota.
    #[serde(default)]
    pub bequests: Vec<BequestValue>,
    /// Bequests cut because they exceed the disposable quota (art. 926).
    #[serde(default)]
    pub bequests_reduced_cents: Cents,
}

/// One heir's gifts brought back into the estate when it is shared.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CivilRecall {
    pub person_id: i64,
    /// Gifts reported (at the value given: the notary uses the value at the sharing).
    pub gifts_cents: Cents,
    /// What the heir would have received without the gifts.
    pub legal_cents: Cents,
    /// What the heir receives from the estate once the gifts are counted.
    pub after_cents: Cents,
    /// The gifts exceed the heir's share: they receive nothing more, and the
    /// difference is settled with the notary (indemnity, or renouncing).
    pub exceeds: bool,
}

/// Whether a gift is brought back into the estate: every gift « en avance de part
/// successorale » (the default), whatever its age, except a donation-partage, a
/// customary present and a gift made « hors part successorale ».
pub fn reportable(d: &Donation) -> bool {
    !d.outside_share
        && !matches!(
            d.kind,
            crate::transmission::DonationKind::DonationPartage
                | crate::transmission::DonationKind::CustomaryGift
        )
}

/// Civil recall (rapport, art. 843 of the Civil Code): the co-heirs other than the
/// spouse share the estate plus the gifts each of them received in advance, and each
/// takes their gifts out of their part. Gifts are then deducted from what is taxed
/// (ministerial answer QE 90194, 2006). Returns the adjusted fractions of the estate,
/// and the lines for the heirs concerned.
fn civil_recall(
    deceased: &Person,
    estate: &Estate,
    value: Cents,
    persons: &[Person],
    donations: &[Donation],
    union: Option<Union>,
) -> (Vec<(i64, f64)>, Vec<CivilRecall>) {
    let rights = |id: i64| {
        estate
            .devolution
            .as_ref()
            .and_then(|d| d.heirs.iter().find(|h| h.person_id == id))
    };
    let given = |to: i64| -> Cents {
        donations
            .iter()
            .filter(|d| d.donor_id == deceased.id && d.donee_id == to && reportable(d))
            .map(|d| d.value_cents)
            .sum()
    };
    let in_group = |id: i64| {
        persons.iter().find(|p| p.id == id).is_some_and(|p| {
            effective_kinship(kinship_between(deceased, p), union) != Kinship::Spouse
        })
    };
    // gifts of each co-heir; a representative brings back their share of the gifts
    // the represented parent received (art. 848)
    let gifts: Vec<(i64, f64, Cents)> = estate
        .heirs
        .iter()
        .filter(|(id, _)| in_group(*id))
        .map(|(id, f)| {
            let own = given(*id);
            let inherited = rights(*id)
                .and_then(|r| r.represents.map(|(h, n)| (h, n, r.represents_share)))
                .map_or(0, |(h, n, share)| {
                    let share = if share > 0.0 { share } else { 1.0 / f64::from(n.max(1)) };
                    (given(h) as f64 * share).round() as Cents
                });
            (*id, *f, own + inherited)
        })
        .collect();
    let mut fractions = estate.heirs.clone();
    let mut lines = Vec::new();
    let total_gifts: Cents = gifts.iter().map(|g| g.2).sum();
    let group: f64 = gifts.iter().map(|g| g.1).sum();
    if total_gifts > 0 && group > 0.0 && value > 0 {
        let pot = value as f64 * group;
        // heirs whose gifts exceed their part keep them and drop out (art. 845 ff.)
        let mut active: Vec<usize> = (0..gifts.len()).collect();
        loop {
            let weight: f64 = active.iter().map(|&i| gifts[i].1).sum();
            let mass = pot + active.iter().map(|&i| gifts[i].2 as f64).sum::<f64>();
            let before = active.len();
            active.retain(|&i| mass * gifts[i].1 / weight - gifts[i].2 as f64 >= 0.0);
            if active.len() == before || active.is_empty() {
                break;
            }
        }
        let weight: f64 = active.iter().map(|&i| gifts[i].1).sum();
        let mass = pot + active.iter().map(|&i| gifts[i].2 as f64).sum::<f64>();
        for (i, (id, f, g)) in gifts.iter().enumerate() {
            let after = if active.contains(&i) {
                mass * f / weight - *g as f64
            } else {
                0.0
            };
            if let Some(e) = fractions.iter_mut().find(|(h, _)| h == id) {
                e.1 = after / value as f64;
            }
            if *g > 0 || (after - value as f64 * f).abs() >= 1.0 {
                lines.push(CivilRecall {
                    person_id: *id,
                    gifts_cents: *g,
                    legal_cents: (value as f64 * f).round() as Cents,
                    after_cents: after.round() as Cents,
                    exceeds: !active.contains(&i),
                });
            }
        }
    }
    (fractions, lines)
}

/// What remains of the disposable quota (art. 913 of the Civil Code: 1/2, 1/3 or 1/4
/// of the estate plus every gift, with one, two, three or more children) once the
/// gifts « hors part successorale » and the gifts to people who do not inherit are
/// counted. Without children, a married spouse has a reserve of a quarter (art. 914-1).
/// `None`: nobody has a reserve. Negative: those gifts already exceed it.
fn disposable_left(
    deceased: &Person,
    estate: &Estate,
    persons: &[Person],
    donations: &[Donation],
    union: Option<Union>,
) -> Option<Cents> {
    let rights = |id: i64| {
        estate
            .devolution
            .as_ref()
            .and_then(|d| d.heirs.iter().find(|h| h.person_id == id))
    };
    let children = reserved_children(deceased, estate, persons, union);
    let spouse_inherits = union.is_none_or(Union::married)
        && estate.heirs.iter().any(|(id, _)| {
            persons
                .iter()
                .any(|p| p.id == *id && kinship_between(deceased, p) == Kinship::Spouse)
        });
    let share = match children.len() {
        0 if spouse_inherits => 0.75,
        0 => return None,
        n => crate::succession::disposable_quota(n),
    };
    // a gift to someone who does not inherit, or outside the share, uses up the quota;
    // one made in advance to an heir (or to a child who is represented) is on their part
    let on_the_quota = |d: &Donation| {
        d.outside_share
            || !(children.contains(&d.donee_id)
                || estate.heirs.iter().any(|(id, _)| {
                    *id == d.donee_id && rights(*id).is_none_or(|r| r.represents.is_none())
                }))
    };
    let given = |keep: &dyn Fn(&Donation) -> bool| -> Cents {
        lifetime_gifts(deceased, donations)
            .filter(|d| keep(d))
            .map(|d| d.value_cents)
            .sum()
    };
    let quota = (estate.value_cents.max(0) + given(&|_| true)) as f64 * share;
    Some(quota.round() as Cents - given(&on_the_quota))
}

/// Every gift of the deceased but the customary presents, which count neither for the
/// recall nor for the reserve (art. 852 of the Civil Code).
fn lifetime_gifts<'a>(
    deceased: &Person,
    donations: &'a [Donation],
) -> impl Iterator<Item = &'a Donation> {
    let id = deceased.id;
    donations
        .iter()
        .filter(move |d| d.donor_id == id && d.kind != DonationKind::CustomaryGift)
}

/// The deceased's children who inherit or are represented: they have a reserve.
fn reserved_children(
    deceased: &Person,
    estate: &Estate,
    persons: &[Person],
    union: Option<Union>,
) -> std::collections::BTreeSet<i64> {
    let represents = |id: i64| {
        estate
            .devolution
            .as_ref()
            .and_then(|d| d.heirs.iter().find(|h| h.person_id == id))
            .and_then(|h| h.represents)
    };
    estate
        .heirs
        .iter()
        .filter_map(|(id, _)| {
            let p = persons.iter().find(|p| p.id == *id)?;
            if effective_kinship(kinship_between(deceased, p), union) == Kinship::Spouse {
                return None;
            }
            let head = represents(*id).map_or(p.id, |(h, _)| h);
            let h = persons.iter().find(|q| q.id == head)?;
            // a parent is direct line too, but has no reserve
            let child = crate::transmission::generations(deceased, h) == Some((0, 1));
            (child && kinship_between(deceased, h) == Kinship::DirectLine).then_some(head)
        })
        .collect()
}

/// Fraction of the existing assets `pot` the surviving spouse or partner takes in full
/// ownership, once the gifts are counted.
///
/// - Legal right (a quarter; a half or three quarters without children): worked out on
///   the existing assets plus the gifts to be reported, but taken only on the existing
///   ones, without touching the children's reserve (art. 758-5 of the Civil Code).
/// - Gift to the last survivor or will: the disposable quota is worked out on the
///   existing assets plus every gift (art. 922), less what the gifts already use of it.
fn spouse_fraction(
    deceased: &Person,
    estate: &Estate,
    fraction: f64,
    pot: Cents,
    persons: &[Person],
    donations: &[Donation],
    union: Option<Union>,
) -> f64 {
    use crate::succession::SpouseOption;
    let Some(dv) = estate.devolution.as_ref().filter(|_| pot > 0) else {
        return fraction;
    };
    let children = reserved_children(deceased, estate, persons, union);
    let gifts: Vec<&Donation> = lifetime_gifts(deceased, donations).collect();
    let all: Cents = gifts.iter().map(|d| d.value_cents).sum();
    let legal_quarter = dv.option == Some(SpouseOption::Quarter);
    if all == 0 && !legal_quarter {
        return fraction;
    }
    let pot = pot as f64;
    // the reserve is worked out before the bequests (`pot` is what they leave)
    let assets = if legal_quarter { estate.value_cents.max(0) as f64 } else { pot };
    let quota = crate::succession::disposable_quota(children.len());
    // gifts made in advance to a child, imputed on that child's reserve first
    let advance = |child: i64| -> f64 {
        gifts
            .iter()
            .filter(|d| d.donee_id == child && !d.outside_share)
            .map(|d| d.value_cents as f64)
            .sum()
    };
    let reserve_each = (assets + all as f64) * (1.0 - quota) / children.len().max(1) as f64;
    let reserve_left: f64 = children
        .iter()
        .map(|c| (reserve_each - advance(*c)).max(0.0))
        .sum();
    let free = (pot - reserve_left).max(0.0);
    let right = match dv.option {
        Some(SpouseOption::Usufruct | SpouseOption::QuarterAndUsufruct) => return fraction,
        Some(SpouseOption::Quarter) => {
            let reported: Cents = gifts
                .iter()
                .filter(|d| reportable(d))
                .filter(|d| {
                    children.contains(&d.donee_id)
                        || estate.heirs.iter().any(|(id, _)| *id == d.donee_id)
                })
                .map(|d| d.value_cents)
                .sum();
            fraction * (pot + reported as f64)
        }
        // the disposable quota left by a gift to the last survivor or a will
        _ if !children.is_empty() => free,
        // no child: the legal half or three quarters, on the gifts to the parents too
        _ => {
            let reported: Cents = gifts
                .iter()
                .filter(|d| reportable(d) && estate.heirs.iter().any(|(id, _)| *id == d.donee_id))
                .map(|d| d.value_cents)
                .sum();
            return (fraction * (pot + reported as f64)).min(pot) / pot;
        }
    };
    right.min(free) / pot
}

/// What recalled gifts leave of an inheritance: `(allowance left, amount already
/// taxed)`. Art. 784 of the CGI: the allowances applied to the gifts are counted, and
/// the gifts come first in the brackets, for the part that was taxed. A gift has its own
/// allowance (€31,865 for a grandchild, against €1,594 in an inheritance).
fn after_gifts(kinship: Kinship, disabled: bool, recalled: Cents, allowance: Cents) -> (Cents, Cents) {
    let gift_allowance = kinship.allowance_cents() + if disabled { DISABLED_ALLOWANCE } else { 0 };
    let used = recalled.min(gift_allowance);
    ((allowance - used).max(0), recalled - used)
}

/// Inheritance duties (art. 777 scale) on the net estate outside life insurance:
/// each heir receives their legal share, the allowance is reduced by gifts less than
/// 15 years old, and a married or PACS-partnered spouse is exempt.
pub fn succession_duties(
    deceased: &Person,
    estate: &Estate,
    persons: &[Person],
    donations: &[Donation],
    union: Option<Union>,
    date: NaiveDate,
) -> SuccessionEstimate {
    let value = estate.value_cents.max(0);
    let is_spouse = |id: i64| {
        persons.iter().find(|p| p.id == id).is_some_and(|p| {
            effective_kinship(kinship_between(deceased, p), union) == Kinship::Spouse
        })
    };
    let left = disposable_left(deceased, estate, persons, donations, union);
    let outside_share_excess_cents = left.map_or(0, |l| (-l).max(0));
    // bequests beyond the disposable quota are reduced in proportion (art. 926)
    let asked: Cents = estate.bequests.iter().map(|b| b.cents).sum();
    let room = left.map_or(value, |l| l.clamp(0, value));
    let ratio = if asked > room && asked > 0 {
        room as f64 / asked as f64
    } else {
        1.0
    };
    let bequests: Vec<BequestValue> = estate
        .bequests
        .iter()
        .map(|b| BequestValue {
            cents: (b.cents as f64 * ratio).round() as Cents,
            ..b.clone()
        })
        .collect();
    let bequests_reduced_cents = asked - bequests.iter().map(|b| b.cents).sum::<Cents>();
    // a bequest to the spouse who inherits is imputed on their rights (art. 758-6)
    let to_spouse = |b: &BequestValue| {
        is_spouse(b.beneficiary_id) && estate.heirs.iter().any(|(h, _)| *h == b.beneficiary_id)
    };
    let pot = value
        - bequests
            .iter()
            .filter(|b| !to_spouse(b))
            .map(|b| b.cents)
            .sum::<Cents>();
    // the spouse's (or partner's) part first, then the co-heirs share the rest
    let mut shared = estate.clone();
    if let Some(i) = estate
        .devolution
        .as_ref()
        .and_then(|d| d.partner_id)
        .and_then(|id| estate.heirs.iter().position(|(h, _)| *h == id))
    {
        let f = estate.heirs[i].1;
        let g = spouse_fraction(deceased, estate, f, pot, persons, donations, union);
        if (g - f).abs() > 1e-9 && f < 1.0 {
            for (j, e) in shared.heirs.iter_mut().enumerate() {
                e.1 = if j == i { g } else { e.1 * (1.0 - g) / (1.0 - f) };
            }
        }
    }
    let (mut fractions, mut civil_recall) =
        civil_recall(deceased, &shared, pot, persons, donations, union);
    for r in &mut civil_recall {
        if let Some((_, f)) = estate.heirs.iter().find(|(h, _)| *h == r.person_id) {
            r.legal_cents = (pot as f64 * f).round() as Cents;
        }
    }
    for b in bequests.iter().filter(|b| to_spouse(b)) {
        let Some(i) = fractions.iter().position(|(h, _)| *h == b.beneficiary_id) else {
            continue;
        };
        if pot <= 0 {
            continue;
        }
        let f = fractions[i].1;
        let target = (b.cents as f64 / pot as f64).max(f).min(1.0);
        if target > f {
            let scale = if f < 1.0 { (1.0 - target) / (1.0 - f) } else { 0.0 };
            for (j, e) in fractions.iter_mut().enumerate() {
                e.1 = if j == i { target } else { e.1 * scale };
            }
        }
    }
    let bequeathed = |id: i64| -> Cents {
        bequests
            .iter()
            .filter(|b| b.beneficiary_id == id && !to_spouse(b))
            .map(|b| b.cents)
            .sum()
    };
    // legatees who are not heirs
    for b in &bequests {
        if !fractions.iter().any(|(h, _)| *h == b.beneficiary_id) {
            fractions.push((b.beneficiary_id, 0.0));
        }
    }
    // Branches of brothers and sisters among the heirs (alive, or represented). With a
    // single one, nephews and nieces gain nothing from representation in the division;
    // whether they then keep the brother-and-sister scale could not be re-read on
    // BOFiP (BOI-ENR-DMTG-10-50-80) on 01/01/2027: both are worked out, the higher kept.
    let sibling_branches: std::collections::BTreeSet<i64> = fractions
        .iter()
        .filter_map(|(id, _)| {
            let head = estate
                .devolution
                .as_ref()
                .and_then(|d| d.heirs.iter().find(|h| h.person_id == *id))
                .and_then(|h| h.represents)
                .map_or(*id, |(h, _)| h);
            let q = persons.iter().find(|q| q.id == head)?;
            (kinship_between(deceased, q) == Kinship::Sibling).then_some(head)
        })
        .collect();
    let heirs: Vec<HeirDuty> = fractions
        .iter()
        .filter_map(|(id, f)| {
            let p = persons.iter().find(|p| p.id == *id)?;
            let bequest = bequeathed(*id);
            let share = (pot.max(0) as f64 * f).round() as Cents + bequest;
            let rights = estate
                .devolution
                .as_ref()
                .and_then(|d| d.heirs.iter().find(|h| h.person_id == *id));
            let represents = rights.and_then(|r| r.represents);
            // an heir representing a parent who died first (grandchild, nephew…) is
            // taxed with that parent's kinship, and shares that parent's allowance
            // with the others representing them (art. 779; service-public F14198)
            let head = represents.and_then(|(h, _)| persons.iter().find(|q| q.id == h));
            let kinship = match head {
                Some(h) => kinship_between(deceased, h),
                None if represents.is_some() => Kinship::DirectLine,
                None => effective_kinship(kinship_between(deceased, p), union),
            };
            // spouse or PACS partner; brother or sister meeting art. 796-0 ter
            let exempt = kinship == Kinship::Spouse
                || (represents.is_none()
                    && kinship == Kinship::Sibling
                    && p.sibling_exempt
                    && deceased.relation == Relation::Me);
            let pair: Vec<&Donation> = donations
                .iter()
                .filter(|d| d.donor_id == deceased.id && d.donee_id == *id)
                .collect();
            let recalled = recall(&pair, persons, date, CashRoom::default()).taxable;
            // Prudent reading: the represented person's gifts used up part of the
            // allowance they share, but do not push the representatives up the scale
            // (they are not gifts to them: Cass. com., 8 July 2026, n° 25-13.219, read in
            // commentaries only). Neither point could be re-read on BOFiP or Légifrance
            // on 01/01/2027: `duties_low_cents` gives the other reading.
            let branch_left = |head: i64| -> Cents {
                let gifts: Vec<&Donation> = donations
                    .iter()
                    .filter(|d| d.donor_id == deceased.id && d.donee_id == head)
                    .collect();
                let given = recall(&gifts, persons, date, CashRoom::default()).taxable;
                after_gifts(kinship, false, given, succession_allowance(kinship)).0
            };
            let base = match (represents, rights.map_or(0.0, |r| r.represents_share)) {
                (None, _) => succession_allowance(kinship),
                (Some((h, _)), f) if f > 0.0 => (branch_left(h) as f64 * f).round() as Cents,
                (Some((h, n)), _) => branch_left(h) / Cents::from(n.max(1)),
            };
            let full_allowance = heir_allowance(base, p.disabled);
            let own = effective_kinship(kinship_between(deceased, p), union);
            let (allowance, before) = after_gifts(own, p.disabled, recalled, full_allowance);
            let due = |allowance: Cents| {
                kinship.duties_cents(before + (share - allowance).max(0))
                    - kinship.duties_cents(before)
            };
            // in their own right: 55 % after their own allowance (art. 777 and 779 V)
            let own_right = (represents.is_some()
                && kinship == Kinship::Sibling
                && own == Kinship::NephewNiece
                && sibling_branches.len() == 1)
                .then(|| {
                    let full = heir_allowance(succession_allowance(own), p.disabled);
                    let (left, before) = after_gifts(own, p.disabled, recalled, full);
                    let duties = own.duties_cents(before + (share - left).max(0)) - own.duties_cents(before);
                    (left, duties)
                });
            let by_representation = if exempt { 0 } else { due(allowance) };
            let (allowance, duties) = match own_right {
                Some((left, d)) if d > by_representation => (left, d),
                _ => (allowance, by_representation),
            };
            // the other reading of art. 784 (see `HeirDuty::duties_low_cents`)
            let duties_low = if exempt {
                0
            } else {
                let base = match (represents, rights.map_or(0.0, |r| r.represents_share)) {
                    (None, _) => base,
                    (Some(_), f) if f > 0.0 => (succession_allowance(kinship) as f64 * f).round() as Cents,
                    (Some((_, n)), _) => succession_allowance(kinship) / Cents::from(n.max(1)),
                };
                let full = heir_allowance(base, p.disabled);
                // art. 790 B and 790 D allowances are not the one of the inheritance
                let apart = matches!(own, Kinship::Grandchild | Kinship::GreatGrandchild);
                due(if apart { full } else { after_gifts(own, p.disabled, recalled, full).0 })
                    .min(duties)
                    .min(own_right.map_or(duties, |(_, d)| d))
            };
            // rights scaled by the civil recall (same nature, other amount)
            let legal = estate
                .heirs
                .iter()
                .find(|(h, _)| h == id)
                .map_or(*f, |(_, f)| *f);
            let scale = if legal > 0.0 && value > 0 {
                f * pot as f64 / (legal * value as f64)
            } else {
                1.0
            };
            Some(HeirDuty {
                person_id: *id,
                name: p.name.clone(),
                fraction: if value > 0 { share as f64 / value as f64 } else { *f },
                bequest_cents: bequest,
                full: rights.map_or(*f, |r| r.full * scale),
                usufruct: rights.map_or(0.0, |r| r.usufruct),
                bare: rights.map_or(0.0, |r| r.bare * scale),
                share_cents: share,
                recalled_cents: recalled,
                allowance_cents: if exempt { 0 } else { allowance },
                exempt,
                duties_cents: duties,
                duties_low_cents: duties_low,
            })
        })
        .collect();
    SuccessionEstimate {
        deceased_id: deceased.id,
        estate: estate.clone(),
        duties_cents: heirs.iter().map(|h| h.duties_cents).sum(),
        heirs,
        civil_recall,
        outside_share_excess_cents,
        bequests,
        bequests_reduced_cents,
    }
}

/// Legal heirs in full ownership, for a "my heirs" clause: the devolution without a
/// will, the married spouse taking a quarter in full ownership (see [`crate::succession`]).
pub fn heirs_of(
    insured: &Person,
    persons: &[Person],
    union: Option<Union>,
    date: NaiveDate,
) -> Vec<(i64, f64)> {
    let setup = crate::succession::CoupleSetup {
        union,
        provision: false,
        option: Some(crate::succession::SpouseOption::Quarter),
    };
    crate::succession::devolution(insured, persons, &setup, date)
        .heirs
        .into_iter()
        .map(|h| (h.person_id, h.full))
        .collect()
}

/// Effective tax kinship: a cohabiting (unmarried) "spouse" is taxed as a third party
/// (990 I above €152,500, 60% on the 757 B part).
pub fn effective_kinship(k: Kinship, union: Option<Union>) -> Kinship {
    if k == Kinship::Spouse && union == Some(Union::Cohabiting) {
        Kinship::Other
    } else {
        k
    }
}

/// Tax kinship between the insured and a beneficiary, derived from the relations
/// (all defined relative to "Moi" (me)).
pub fn kinship_between(insured: &Person, b: &Person) -> Kinship {
    crate::transmission::kinship_of(insured, b)
}

/// Inheritance allowance (art. 779 and 788), which differs from gifts for
/// grandchildren and third parties. The spouse is exempt (no allowance needed).
pub fn succession_allowance(k: Kinship) -> Cents {
    match k {
        Kinship::DirectLine => 100_000_00,
        Kinship::Sibling => 15_932_00,
        Kinship::NephewNiece => 7_967_00,
        Kinship::Spouse => 0,
        Kinship::Grandchild
        | Kinship::GreatGrandchild
        | Kinship::GrandNephew
        | Kinship::FourthDegree
        | Kinship::Other => DEFAULT_SUCCESSION_ALLOWANCE,
    }
}

/// Inheritance allowance of an heir, with the disabled person's €159,325 (art. 779 II)
/// on top of the kinship allowance; the €1,594 of art. 788 IV only applies when no
/// other allowance does, so a disabled heir has the €159,325 alone (service-public
/// F14198).
pub fn heir_allowance(kinship_allowance: Cents, disabled: bool) -> Cents {
    match (disabled, kinship_allowance == DEFAULT_SUCCESSION_ALLOWANCE) {
        (false, _) => kinship_allowance,
        (true, true) => DISABLED_ALLOWANCE,
        (true, false) => kinship_allowance + DISABLED_ALLOWANCE,
    }
}

/// Art. 990 I duties on a taxable share (after allowance).
pub fn duties_990i(taxable: Cents) -> Cents {
    if taxable <= 0 {
        return 0;
    }
    let low = taxable.min(BRACKET_990I) as f64 * 0.20;
    let high = (taxable - BRACKET_990I).max(0) as f64 * 0.3125;
    (low + high).round() as Cents
}

/// Where the premium amounts used come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PremiumsSource {
    /// Entered in the clause.
    #[serde(rename = "manuel")]
    Manual,
    /// Derived from cumulative deposits and the date of the 70th birthday.
    #[serde(rename = "versements")]
    FromDeposits,
    /// No known deposit: the whole value is assumed paid before 70.
    #[serde(rename = "estime")]
    Estimated,
}

/// Premiums before / after 70, derived from the cumulative deposit history.
pub fn split_premiums(
    valuations: &[Valuation],
    seventy: Option<NaiveDate>,
    value: Cents,
    date: NaiveDate,
) -> (Cents, Cents, PremiumsSource) {
    let mut vals: Vec<&Valuation> = valuations
        .iter()
        .filter(|v| v.date <= date && v.invested_cents.is_some())
        .collect();
    vals.sort_by_key(|v| v.date);
    let Some(last) = vals.last() else {
        return (value.max(0), 0, PremiumsSource::Estimated);
    };
    let total = last.invested_cents.unwrap_or(0).max(0);
    let before = match seventy {
        Some(s) if s <= date => vals
            .iter()
            .rev()
            .find(|v| v.date < s)
            .and_then(|v| v.invested_cents)
            .unwrap_or(0)
            .clamp(0, total),
        _ => total,
    };
    (before, total - before, PremiumsSource::FromDeposits)
}

/// Contract with its value on the estimate date.
#[derive(Debug, Clone)]
pub struct ContractInput<'a> {
    pub contract: &'a Contract,
    pub name: String,
    pub kind: AccountKind,
    pub value_cents: Cents,
    pub valuations: &'a [Valuation],
    /// Subscription date (account record), to spot old contracts.
    pub opened_on: Option<NaiveDate>,
    /// Death cover (prévoyance) rather than a savings contract: see [`CoverTax`].
    pub cover: Option<CoverTax>,
}

/// How a death cover (prévoyance, `crate::death_cover`) is taxed on death.
///
/// BOFiP BOI-TCAS-AUT-60 (30/03/2023): group contracts subscribed within a
/// professional activity (art. 154 bis and 998 1° of the CGI: employer
/// prévoyance, Madelin) are outside art. 990 I (§ 150). For a non-surrenderable
/// contract (temporary death insurance), the 990 I base is the annual premium, not
/// the capital (§ 180).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverTax {
    /// Group contract of a professional activity: no 990 I at all.
    pub group: bool,
    /// Annual premium of an individual contract (990 I base, or 757 B base per year
    /// paid after 70).
    pub annual_premium_cents: Option<Cents>,
}

/// "Mes héritiers" (my heirs) and its variants: the share is split among the heirs.
pub fn is_heirs_label(label: &str) -> bool {
    let l = label.to_lowercase();
    l.contains("héritier") || l.contains("heritier")
}

/// Identifies a beneficiary across the contracts of the same insured.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct BeneficiaryKey {
    pub person_id: Option<i64>,
    /// Normalized label (empty for a tracked person).
    pub label: String,
}

impl BeneficiaryKey {
    fn of(b: &Beneficiary) -> Self {
        match b.person_id {
            Some(id) => Self {
                person_id: Some(id),
                label: String::new(),
            },
            None => Self {
                person_id: None,
                label: b.label.trim().to_lowercase(),
            },
        }
    }
}

/// What a beneficiary receives from a contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShareLine {
    pub key: BeneficiaryKey,
    pub name: String,
    pub right: Right,
    /// Economic fraction of the contract (usufruct and bare ownership at the 669 scale).
    pub fraction: f64,
    pub gross_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContractEstimate {
    pub account_id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub value_cents: Cents,
    pub premiums_before_70_cents: Cents,
    pub premiums_after_70_cents: Cents,
    pub premiums_source: PremiumsSource,
    /// Capital falling under art. 990 I.
    pub base_990i_cents: Cents,
    /// Capital arising from premiums paid before 13 October 1998: no duties.
    #[serde(default)]
    pub exempt_1998_cents: Cents,
    /// Falling under art. 757 B: the premiums (gains exempt), or a PER's whole capital.
    pub base_757b_cents: Cents,
    /// Social levies due on death on unit-linked gains.
    pub social_levies_cents: Cents,
    /// Death cover (prévoyance): `account_id` is then minus the cover's id.
    pub cover: bool,
    /// Receiving rank (the first one with a beneficiary present).
    pub rank_used: Option<u8>,
    /// Nobody can receive: the capital goes into the estate.
    pub to_estate: bool,
    pub shares: Vec<ShareLine>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BeneficiaryTotal {
    pub key: BeneficiaryKey,
    pub name: String,
    pub kinship: Kinship,
    pub exempt: bool,
    pub gross_cents: Cents,
    /// Part of `gross_cents` paid by death covers (prévoyance).
    pub cover_cents: Cents,
    pub base_990i_cents: Cents,
    pub allowance_990i_cents: Cents,
    pub duties_990i_cents: Cents,
    pub base_757b_cents: Cents,
    pub allowance_757b_cents: Cents,
    /// Inheritance allowance still available (after recalled gifts).
    pub succession_allowance_cents: Cents,
    /// Share of the estate outside life insurance, counted before 757 B on the scale.
    pub estate_share_cents: Cents,
    pub duties_757b_cents: Cents,
    pub duties_cents: Cents,
    pub net_cents: Cents,
    /// What the beneficiary actually receives: their full-ownership share and, for a
    /// usufructuary, all the dismembered capital (quasi-usufruct).
    pub cash_cents: Cents,
    /// Bare owner: restitution claim on the usufructuary's estate.
    pub restitution_cents: Cents,
    /// Age, if this is a tracked person (minor beneficiary alert).
    pub age: Option<u32>,
    /// Unused 990 I allowance: what can still be passed on to them duty-free through
    /// deposits before 70.
    pub allowance_990i_left_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InsuredEstimate {
    /// Person whose death is simulated (on the second death: the survivor).
    pub insured_id: i64,
    /// Second death of a co-insured couple: the person who died first.
    pub second_death_of: Option<i64>,
    /// Jointly subscribed contracts paid on the second death: nothing is paid on this death.
    pub deferred: Vec<DeferredContract>,
    /// Estate outside life insurance used for art. 757 B, if known.
    pub estate: Option<Estate>,
    pub social_levies_cents: Cents,
    pub age: Option<u32>,
    /// Date of the insured's 70th birthday.
    pub seventy_on: Option<NaiveDate>,
    pub contracts: Vec<ContractEstimate>,
    pub beneficiaries: Vec<BeneficiaryTotal>,
    pub value_cents: Cents,
    pub to_estate_cents: Cents,
    pub duties_cents: Cents,
    pub net_cents: Cents,
    pub allowance_757b_used_cents: Cents,
    /// Deposits still possible before 70 without duties, with the current clause.
    pub tax_free_room_cents: Option<Cents>,
    pub hints: Vec<String>,
}

/// Jointly subscribed contract that continues for the survivor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeferredContract {
    pub account_id: i64,
    pub name: String,
    pub value_cents: Cents,
    /// The other co-insured, for whom the contract continues.
    pub survivor_id: i64,
}

fn plus_years(d: NaiveDate, years: u32) -> NaiveDate {
    d.checked_add_months(Months::new(12 * years))
        .unwrap_or(NaiveDate::MAX)
}

fn money(c: Cents) -> String {
    let e = (c as f64 / 100.0).round() as i64;
    let s = e.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    format!("{}{out} €", if e < 0 { "-" } else { "" })
}

/// Estimate on the death of each insured, at a date.
///
/// `absent`: people assumed to have died first or who renounce (simulation); their
/// share accrues to the other beneficiaries of the same rank, or passes to the next rank.
pub fn estimate(
    contracts: &[ContractInput<'_>],
    persons: &[Person],
    donations: &[Donation],
    date: NaiveDate,
    absent: &[i64],
    ctx: &Context,
) -> Vec<InsuredEstimate> {
    let person = |id: i64| persons.iter().find(|p| p.id == id);
    let deferred_second = |c: &ContractInput<'_>| {
        c.contract.co_insured_id.is_some() && c.contract.unwind == Unwind::SecondDeath
    };
    // one simulated death per insured or co-insured
    let mut ids: Vec<i64> = contracts
        .iter()
        .flat_map(|c| std::iter::once(c.contract.insured_id).chain(c.contract.co_insured_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for id in ids {
        let mut paid: Vec<&ContractInput<'_>> = Vec::new();
        let mut deferred = Vec::new();
        for c in contracts {
            let ct = c.contract;
            if ct.insured_id != id && ct.co_insured_id != Some(id) {
                continue;
            }
            if deferred_second(c) {
                let other = if ct.insured_id == id {
                    ct.co_insured_id.unwrap_or(ct.insured_id)
                } else {
                    ct.insured_id
                };
                deferred.push(DeferredContract {
                    account_id: ct.account_id,
                    name: c.name.clone(),
                    value_cents: c.value_cents.max(0),
                    survivor_id: other,
                });
            } else {
                paid.push(c);
            }
        }
        let mut gone = absent.to_vec();
        gone.push(id);
        out.push(estimate_event(
            id, None, &paid, deferred, persons, donations, date, &gone, ctx,
        ));
    }
    // second death of co-insured couples: the younger one is assumed to survive
    let mut pairs: BTreeMap<(i64, i64), Vec<&ContractInput<'_>>> = BTreeMap::new();
    for c in contracts.iter().filter(|c| deferred_second(c)) {
        let (a, b) = (
            c.contract.insured_id,
            c.contract.co_insured_id.unwrap_or(c.contract.insured_id),
        );
        pairs.entry((a.min(b), a.max(b))).or_default().push(c);
    }
    for ((a, b), list) in pairs {
        let born = |id: i64| person(id).and_then(|p| p.birth_date);
        let (first, survivor) = if born(a) > born(b) { (b, a) } else { (a, b) };
        let mut gone = absent.to_vec();
        gone.extend([first, survivor]);
        out.push(estimate_event(
            survivor,
            Some(first),
            &list,
            vec![],
            persons,
            donations,
            date,
            &gone,
            ctx,
        ));
    }
    out
}

/// Estimate for one death: `list` holds the contracts paid on this death.
#[allow(clippy::too_many_arguments)]
fn estimate_event(
    insured_id: i64,
    second_death_of: Option<i64>,
    list: &[&ContractInput<'_>],
    deferred: Vec<DeferredContract>,
    persons: &[Person],
    donations: &[Donation],
    date: NaiveDate,
    absent: &[i64],
    ctx: &Context,
) -> InsuredEstimate {
    let person = |id: i64| persons.iter().find(|p| p.id == id);
    {
        {
            let insured = person(insured_id);
            let age = insured.and_then(|p| p.age_at(date));
            let seventy_on = insured
                .and_then(|p| p.birth_date)
                .map(|b| plus_years(b, 70));
            let is_present = |b: &Beneficiary| match b.person_id {
                Some(id) => {
                    !absent.contains(&id)
                        && person(id).is_some_and(|p| !p.archived && p.alive_at(date))
                }
                None => true,
            };
            // the absent taken as dead first, so that their descendants represent them
            let survivors = crate::succession::with_predeceased(persons, absent, date);
            let name_of = |b: &Beneficiary| match b.person_id {
                Some(id) => person(id).map_or_else(|| "?".to_string(), |p| p.name.clone()),
                None => b.label.trim().to_string(),
            };

            // beneficiary → (name, kinship, 990 I base, 757 B base, 990 I allowance weight)
            struct Acc {
                name: String,
                kinship: Kinship,
                gross: f64,
                cover: f64,
                b990: f64,
                b757: f64,
                weight_990: f64,
                cash: f64,
                restitution: f64,
                exempt: bool,
                disabled: bool,
            }
            let mut acc: BTreeMap<BeneficiaryKey, Acc> = BTreeMap::new();
            let mut estimates = Vec::new();
            let mut hints = Vec::new();

            let mut social_total: Cents = 0;
            for c in list {
                let ct = c.contract;
                // « vivants ou représentés »: descendants in place of an absent beneficiary
                let clause: Vec<Beneficiary> = ct
                    .beneficiaries
                    .iter()
                    .flat_map(|b| stand_ins(b, insured, &survivors, date).unwrap_or_else(|| vec![b.clone()]))
                    .collect();
                let mut warnings = Vec::new();
                let (before, after, source) = if c.cover.is_some() {
                    (0, 0, PremiumsSource::Manual)
                } else {
                    match (ct.premiums_before_70_cents, ct.premiums_after_70_cents) {
                        (None, None) => {
                            split_premiums(c.valuations, seventy_on, c.value_cents, date)
                        }
                        (b, a) => (b.unwrap_or(0), a.unwrap_or(0), PremiumsSource::Manual),
                    }
                };
                if ct.co_insured_id == Some(insured_id) && source == PremiumsSource::Manual {
                    warnings.push(
                        "Versements avant / après 70 ans saisis pour l'autre assuré : ici, c'est l'âge du co-assuré à chaque versement qui compte. Vérifie le partage 990 I / 757 B."
                            .into(),
                    );
                }
                if ct.uc_share_bp.is_some_and(|u| u > 0)
                    && source == PremiumsSource::Estimated
                    && c.kind != AccountKind::Per
                {
                    warnings.push("Prélèvements sociaux non estimés : versements inconnus. Saisis le montant versé sur le contrat.".into());
                }
                // social levies on unit-linked gains, withheld before duties
                let gross_value = c.value_cents.max(0);
                let social = match ct.uc_share_bp {
                    // a PER paid out on death bears no social levies
                    Some(uc)
                        if source != PremiumsSource::Estimated && c.kind != AccountKind::Per =>
                    {
                        let rate = SOCIAL_RATE_AV;
                        // approximation: total gains × unit-linked share
                        let gain = (gross_value - before - after).max(0) as f64;
                        (gain * f64::from(uc) / f64::from(FULL) * rate).round() as Cents
                    }
                    _ => 0,
                };
                social_total += social;
                let value = gross_value - social;
                // contracts opened before 20/11/1991: never under 757 B; premiums paid
                // before 13/10/1998 (on any contract, if paid before 70) are not taxed
                // (impots.gouv.fr table « Je suis bénéficiaire d'une assurance-vie »)
                let old_contract = c.kind != AccountKind::Per
                    && c.opened_on
                        .is_some_and(|o| o < NaiveDate::from_ymd_opt(1991, 11, 20).expect("valid date"));
                let early = if c.kind == AccountKind::Per {
                    0
                } else {
                    ct.premiums_before_1998_cents.unwrap_or(0).max(0)
                };
                let (before, after) = if old_contract {
                    (before + after, 0)
                } else {
                    (before, after)
                };
                let early = early.min(before);
                // share of the capital arising from pre-70 premiums
                let (base990, base757) = if let Some(cov) = c.cover {
                    cover_bases(cov, age, value)
                } else if c.kind == AccountKind::Per {
                    match age {
                        // F34982: savings and gains are taxed, not only the premiums
                        Some(a) if a >= 70 => (0, value),
                        _ => (value, 0),
                    }
                } else if before + after > 0 {
                    let v1 = (value as f64 * (before - early) as f64 / (before + after) as f64)
                        .round() as Cents;
                    (v1, after)
                } else {
                    (value, 0)
                };
                let exempt_1998 = if early > 0 && before + after > 0 {
                    (value as f64 * early as f64 / (before + after) as f64).round() as Cents
                } else {
                    0
                };
                // capital paid outside 990 I / 757 B: gains on post-70 premiums (exempt)
                if c.cover.is_none()
                    && c.kind != AccountKind::Per
                    && source == PremiumsSource::Estimated
                    && age.is_some_and(|a| a >= 70) {
                    warnings.push(
                        "Versements inconnus : tout est supposé versé avant 70 ans. Saisis les primes versées après 70 ans pour une estimation juste."
                            .into(),
                    );
                }
                if c.cover.is_none() && insured.and_then(|p| p.birth_date).is_none() {
                    warnings.push("Renseigne la date de naissance de l'assuré (cap des 70 ans, valeur de l'usufruit).".into());
                }

                if old_contract && ct.premiums_before_1998_cents.is_none() {
                    warnings.push(
                        "Contrat souscrit avant le 20/11/1991 : les primes versées avant le 13/10/1998 ne sont pas taxées. Indique leur montant dans la fiche du contrat ; en attendant, tout est compté au 990 I."
                            .into(),
                    );
                }
                let ranks = ct.ranks();
                let rank_used = ranks.iter().copied().find(|r| {
                    clause
                        .iter()
                        .any(|b| b.rank == *r && is_present(b))
                });
                let mut shares = Vec::new();
                if ct.beneficiaries.is_empty() && c.cover.is_none() {
                    warnings.push(
                        "Aucun bénéficiaire renseigné ici. Sans clause, le capital entre dans la succession et perd l'abattement de 152\u{a0}500\u{a0}€ par bénéficiaire (vérifie la clause par défaut des conditions générales)."
                            .into(),
                    );
                } else if ranks.len() == 1 && c.cover.is_none() {
                    warnings.push(
                        "Un seul rang : ajoute un bénéficiaire « à défaut » (par exemple « mes héritiers ») au cas où le premier décède avant toi."
                            .into(),
                    );
                }
                for b in ct.beneficiaries.iter().filter(|b| {
                    b.person_id
                        .is_some_and(|id| person(id).is_some_and(|p| p.archived))
                }) {
                    warnings.push(format!(
                        "{} est archivé(e) : vérifie que la clause est toujours à jour.",
                        name_of(b)
                    ));
                }
                if let Some(r) = rank_used {
                    let in_rank: Vec<&Beneficiary> = clause
                        .iter()
                        .filter(|b| b.rank == r && is_present(b))
                        .collect();
                    // usufruct value based on the usufructuaries' ages (weighted average)
                    let usufructuaries: Vec<&&Beneficiary> = in_rank
                        .iter()
                        .filter(|b| b.right == Right::Usufruct)
                        .collect();
                    let us_rate = if usufructuaries.is_empty() {
                        0.0
                    } else {
                        let w: f64 = usufructuaries.iter().map(|b| f64::from(b.share_bp)).sum();
                        usufructuaries
                            .iter()
                            .map(|b| {
                                let birth = b.person_id.and_then(|id| person(id)).and_then(|p| p.birth_date).or(b.birth_date);
                                let rate = birth.and_then(|d| date.years_since(d)).map_or(0.5, usufruct_rate);
                                if birth.is_none() {
                                    warnings.push(format!(
                                        "Date de naissance de {} inconnue : usufruit compté à 50 %.",
                                        name_of(b)
                                    ));
                                }
                                rate * f64::from(b.share_bp)
                            })
                            .sum::<f64>()
                            / w
                    };
                    // present shares, scaled to 100% (accrual among those present)
                    let total = |r: Right| -> f64 {
                        in_rank
                            .iter()
                            .filter(|b| b.right == r)
                            .map(|b| f64::from(b.share_bp))
                            .sum()
                    };
                    let (pp, us, np) = (
                        total(Right::FullOwnership),
                        total(Right::Usufruct),
                        total(Right::BareOwnership),
                    );
                    let dismembered = us > 0.0 && np > 0.0;
                    let kids: Vec<&Person> = insured
                        .map(|ins| {
                            persons
                                .iter()
                                .filter(|p| {
                                    p.relation == Relation::Child
                                        && !p.archived
                                        && !absent.contains(&p.id)
                                        && p.id != ins.id
                                        && kinship_between(ins, p) == Kinship::DirectLine
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    // legal heirs (married spouse included), otherwise the children in equal shares
                    let mut legal: Vec<(i64, f64)> = insured
                        .map(|ins| heirs_of(ins, &survivors, ctx.union, date))
                        .unwrap_or_default();
                    if legal.is_empty() && !kids.is_empty() {
                        legal = kids
                            .iter()
                            .map(|k| (k.id, 1.0 / kids.len() as f64))
                            .collect();
                    }
                    // one €152,500 per usufructuary / bare owner pair, split between the two
                    // (BOI-TCAS-AUT-60 § 310), and never more than one in all for each
                    let count = |r: Right| in_rank.iter().filter(|b| b.right == r).count() as f64;
                    let (usufructs, bares) = (count(Right::Usufruct), count(Right::BareOwnership));
                    for b in &in_rank {
                        let s = f64::from(b.share_bp);
                        let (fraction, weight) = match b.right {
                            Right::FullOwnership if dismembered => (s / (pp + us), 1.0),
                            Right::FullOwnership => (s / pp.max(1.0), 1.0),
                            Right::Usufruct if dismembered => {
                                (s / (pp + us) * us_rate, (us_rate * bares).min(1.0))
                            }
                            Right::BareOwnership if dismembered => {
                                (s / (pp + np) * (1.0 - us_rate), ((1.0 - us_rate) * usufructs).min(1.0))
                            }
                            // incomplete dismemberment (the other party is absent): full ownership
                            Right::Usufruct => (s / (pp + us), 1.0),
                            Right::BareOwnership => (s / (pp + np), 1.0),
                        };
                        let right = if dismembered {
                            b.right
                        } else {
                            Right::FullOwnership
                        };
                        // share of capital received / owed: the usufructuary receives everything
                        // (quasi-usufruct), the bare owner holds a restitution claim of the same amount
                        let whole = match right {
                            Right::FullOwnership => fraction,
                            Right::Usufruct => s / (pp + us),
                            Right::BareOwnership => s / (pp + np),
                        };
                        // "mes héritiers" (my heirs): split according to inheritance shares (art.
                        // L132-8 of the Insurance Code), each with their own allowance; the married
                        // spouse is exempt
                        let heirs = b.person_id.is_none() && is_heirs_label(&b.label);
                        if heirs && legal.is_empty() {
                            warnings.push(
                                "« Mes héritiers » : ni enfant ni conjoint marié renseigné, la part est comptée comme un seul bénéficiaire en ligne directe (parents, frères et sœurs non modélisés)."
                                    .into(),
                            );
                        }
                        type Target = (BeneficiaryKey, String, Kinship, f64, bool, bool);
                        let targets: Vec<Target> = if heirs && !legal.is_empty() {
                            legal
                                .iter()
                                .filter_map(|(id, part)| {
                                    let p = person(*id)?;
                                    let kinship = insured
                                        .map_or(Kinship::DirectLine, |ins| kinship_between(ins, p));
                                    let spouse = kinship == Kinship::Spouse;
                                    Some((
                                        BeneficiaryKey {
                                            person_id: Some(p.id),
                                            label: String::new(),
                                        },
                                        p.name.clone(),
                                        kinship,
                                        *part,
                                        spouse,
                                        p.disabled,
                                    ))
                                })
                                .collect()
                        } else {
                            let kinship = effective_kinship(b.kinship, ctx.union);
                            let exempt =
                                kinship == Kinship::Spouse || b.exemption != Exemption::None;
                            vec![(
                                BeneficiaryKey::of(b),
                                name_of(b),
                                kinship,
                                1.0,
                                exempt,
                                // ticked on the clause, or on the person's sheet
                                b.disabled
                                    || b.person_id.is_some_and(|id| {
                                        persons.iter().any(|p| p.id == id && p.disabled)
                                    }),
                            )]
                        };
                        for (key, name, kinship, part, exempt, disabled) in targets {
                            let f = fraction * part;
                            let gross = value as f64 * f;
                            shares.push(ShareLine {
                                key: key.clone(),
                                name: name.clone(),
                                right,
                                fraction: f,
                                gross_cents: gross.round() as Cents,
                            });
                            let e = acc.entry(key).or_insert_with(|| Acc {
                                name,
                                kinship,
                                gross: 0.0,
                                cover: 0.0,
                                b990: 0.0,
                                b757: 0.0,
                                weight_990: 0.0,
                                cash: 0.0,
                                restitution: 0.0,
                                exempt,
                                disabled,
                            });
                            e.gross += gross;
                            if c.cover.is_some() {
                                e.cover += gross;
                            }
                            e.b990 += base990 as f64 * f;
                            e.b757 += base757 as f64 * f;
                            e.weight_990 = e.weight_990.max(weight);
                            match right {
                                Right::BareOwnership => {
                                    e.restitution += value as f64 * whole * part
                                }
                                _ => e.cash += value as f64 * whole * part,
                            }
                        }
                    }
                }
                let to_estate = rank_used.is_none();
                if to_estate && !ct.beneficiaries.is_empty() {
                    warnings.push(
                        "Aucun bénéficiaire désigné n'est présent : le capital rejoint la succession.".into(),
                    );
                }
                estimates.push(ContractEstimate {
                    account_id: ct.account_id,
                    name: c.name.clone(),
                    kind: c.kind,
                    value_cents: gross_value,
                    premiums_before_70_cents: before,
                    premiums_after_70_cents: after,
                    premiums_source: source,
                    base_990i_cents: base990,
                    exempt_1998_cents: exempt_1998,
                    base_757b_cents: base757,
                    social_levies_cents: social,
                    cover: c.cover.is_some(),
                    rank_used,
                    to_estate,
                    shares,
                    warnings,
                });
            }

            // 757 B: global allowance shared among taxable beneficiaries
            let taxable_757: f64 = acc.values().filter(|a| !a.exempt).map(|a| a.b757).sum();
            let estate = ctx
                .estates
                .get(&insured_id)
                .filter(|_| second_death_of.is_none())
                .cloned();
            let allowance_757 = (ALLOWANCE_757B as f64).min(taxable_757);
            let mut totals: Vec<BeneficiaryTotal> = acc
                .into_iter()
                .map(|(key, a)| {
                    let exempt = a.exempt;
                    let estate_share = match (&estate, key.person_id) {
                        (Some(e), Some(id)) => {
                            e.heirs.iter().find(|(h, _)| *h == id).map_or(0, |(_, f)| {
                                (e.value_cents.max(0) as f64 * f).round() as Cents
                            })
                        }
                        _ => 0,
                    };
                    let b990 = a.b990.round() as Cents;
                    let b757 = a.b757.round() as Cents;
                    let allowance990 = (ALLOWANCE_990I as f64 * a.weight_990).round() as Cents;
                    let (used990, duties990) = if exempt {
                        (0, 0)
                    } else {
                        let used = b990.min(allowance990);
                        (used, duties_990i(b990 - used))
                    };
                    let (allow757, succ_left, duties757) = if exempt || b757 == 0 {
                        (0, 0, 0)
                    } else {
                        let allow = if taxable_757 > 0.0 {
                            (allowance_757 * a.b757 / taxable_757).round() as Cents
                        } else {
                            0
                        };
                        // gifts from the insured to this beneficiary still within the tax recall period
                        let recalled = key
                            .person_id
                            .map(|id| {
                                let pair: Vec<&Donation> = donations
                                    .iter()
                                    .filter(|d| d.donor_id == insured_id && d.donee_id == id)
                                    .collect();
                                recall(&pair, persons, date, CashRoom::default()).taxable
                            })
                            .unwrap_or(0);
                        let allowance =
                            heir_allowance(succession_allowance(a.kinship), a.disabled);
                        // the estate outside life insurance comes first: it uses up the allowance
                        // and pushes 757 B into the next brackets of the scale
                        let (left, taxed) = after_gifts(a.kinship, a.disabled, recalled, allowance);
                        let allowance_left = (left - estate_share).max(0);
                        let excess_before = taxed + (estate_share - left).max(0);
                        let taxable_now = ((b757 - allow).max(0) - allowance_left).max(0);
                        let duties = a.kinship.duties_cents(excess_before + taxable_now)
                            - a.kinship.duties_cents(excess_before);
                        (allow, allowance_left, duties)
                    };
                    let duties = duties990 + duties757;
                    let gross = a.gross.round() as Cents;
                    let age = key
                        .person_id
                        .and_then(|id| person(id))
                        .and_then(|p| p.age_at(date));
                    BeneficiaryTotal {
                        key,
                        name: a.name,
                        kinship: a.kinship,
                        exempt,
                        gross_cents: gross,
                        cover_cents: (a.cover.round() as Cents).min(gross),
                        base_990i_cents: b990,
                        allowance_990i_cents: used990,
                        duties_990i_cents: duties990,
                        base_757b_cents: b757,
                        allowance_757b_cents: allow757,
                        succession_allowance_cents: succ_left,
                        estate_share_cents: estate_share,
                        duties_757b_cents: duties757,
                        duties_cents: duties,
                        net_cents: gross - duties,
                        cash_cents: a.cash.round() as Cents,
                        restitution_cents: a.restitution.round() as Cents,
                        age,
                        allowance_990i_left_cents: if exempt {
                            0
                        } else {
                            (allowance990 - b990).max(0)
                        },
                    }
                })
                .collect();
            totals.sort_by(|a, b| b.gross_cents.cmp(&a.gross_cents));

            let value: Cents = estimates.iter().map(|e| e.value_cents).sum();
            let to_estate: Cents = estimates
                .iter()
                .filter(|e| e.to_estate)
                .map(|e| e.value_cents - e.social_levies_cents)
                .sum();
            let duties: Cents = totals.iter().map(|t| t.duties_cents).sum();

            // minor beneficiaries
            for t in totals
                .iter()
                .filter(|t| t.age.is_some_and(|a| a < 18) && t.gross_cents > 0)
            {
                hints.push(format!(
                    "{} est mineur(e) : le capital serait géré par son administrateur légal jusqu'à sa majorité. La clause peut désigner un tiers administrateur (art. 384 du Code civil).",
                    t.name
                ));
            }

            // deposits still possible duty-free before 70: the first taxable
            // beneficiary to exhaust their allowance sets the limit
            let base990_total: Cents = estimates
                .iter()
                .filter(|e| !e.to_estate && !e.cover)
                .map(|e| e.base_990i_cents)
                .sum();
            let tax_free_room = (age.is_some_and(|a| a < 70) && base990_total > 0)
                .then(|| {
                    totals
                        .iter()
                        .filter(|t| !t.exempt && t.base_990i_cents > 0 && t.cover_cents < t.gross_cents)
                        .map(|t| {
                            let share = t.base_990i_cents as f64 / base990_total as f64;
                            (t.allowance_990i_left_cents as f64 / share).round() as Cents
                        })
                        .min()
                })
                .flatten();

            // optimisation ideas, in plain language
            if let (Some(a), Some(s)) = (age, seventy_on) {
                if let Some(room) = tax_free_room.filter(|r| *r > 0) {
                    hints.push(format!(
                        "Jusqu'au {} (70 ans), tu peux encore verser environ {} sur ces contrats sans que tes bénéficiaires paient de droits, avec la clause actuelle.",
                        s.format("%d/%m/%Y"),
                        money(room)
                    ));
                }
                let per = |c: &&ContractInput<'_>| c.kind == AccountKind::Per && c.cover.is_none();
                if a >= 70 && list.iter().any(|c| per(&c)) {
                    hints.push(
                        "PER : après 70 ans, tout le capital est taxé au barème des successions au-delà de 30\u{a0}500\u{a0}€, gains compris."
                            .into(),
                    );
                }
                if a >= 70 && list.iter().any(|c| !per(&c) && c.cover.is_none()) {
                    hints.push(
                        "Assurance vie : après 70 ans, les gains des nouveaux versements sont exonérés de droits (les prélèvements sociaux restent dus) : seules les primes sont taxées au-delà de 30\u{a0}500\u{a0}€ au total, et l'abattement personnel de succession est partagé avec le reste de l'héritage."
                            .into(),
                    );
                }
            }
            if totals.iter().any(|t| t.exempt && t.gross_cents > 0)
                && list.iter().any(|c| c.contract.ranks().len() > 1)
                && totals.iter().filter(|t| !t.exempt).count() == 0
            {
                hints.push(
                    "Ton conjoint, exonéré, reçoit tout. S'il renonce par écrit (avant d'avoir accepté le capital ; ce n'est pas une donation), le rang suivant reçoit, avec 152\u{a0}500\u{a0}€ d'abattement chacun. Clique sur son nom dans « Et si… » pour comparer."
                        .into(),
                );
            }
            if totals.iter().any(|t| t.duties_990i_cents > 0)
                && !list.iter().any(|c| {
                    c.contract
                        .beneficiaries
                        .iter()
                        .any(|b| b.right != Right::FullOwnership)
                })
                && persons
                    .iter()
                    .any(|p| p.relation == Relation::Spouse && !p.archived)
            {
                hints.push(
                    "Clause démembrée (usufruit au conjoint, nue-propriété aux enfants) : le conjoint perçoit et utilise tout le capital, les enfants ne sont taxés que sur la nue-propriété et ont une créance de restitution déductible de sa succession. À formaliser par une convention de quasi-usufruit, sinon le fisc peut contester la dette (art. 773 du CGI)."
                        .into(),
                );
            }
            if totals.iter().any(|t| t.restitution_cents > 0) {
                hints.push(
                    "Clause démembrée : l'usufruitier perçoit le capital (quasi-usufruit) ; chaque nu-propriétaire reçoit une créance de restitution, payée au décès de l'usufruitier et déductible de sa succession."
                        .into(),
                );
            }

            InsuredEstimate {
                insured_id,
                second_death_of,
                deferred,
                estate,
                social_levies_cents: social_total,
                age,
                seventy_on,
                contracts: estimates,
                value_cents: value,
                to_estate_cents: to_estate,
                duties_cents: duties,
                net_cents: value - to_estate - duties - social_total,
                allowance_757b_used_cents: allowance_757.round() as Cents,
                tax_free_room_cents: tax_free_room,
                beneficiaries: totals,
                hints,
            }
        }
    }
}

/// A represented beneficiary who is dead (or assumed so): their living descendants, each
/// with their part of the share. `None`: nothing to replace, or nobody to do it.
fn stand_ins(
    b: &Beneficiary,
    insured: Option<&Person>,
    survivors: &[Person],
    date: NaiveDate,
) -> Option<Vec<Beneficiary>> {
    let (insured, id) = (insured?, b.person_id.filter(|_| b.represented)?);
    let head = survivors.iter().find(|p| p.id == id && !p.alive_at(date))?;
    let reps = crate::succession::descendants_of(head, survivors, date, 0);
    let share = |f: f64| (f64::from(b.share_bp) * f).round() as u32;
    let total: u32 = reps.iter().map(|(_, f)| share(*f)).sum();
    (!reps.is_empty()).then(|| {
        reps.iter()
            .enumerate()
            .map(|(i, (p, f))| Beneficiary {
                person_id: Some(p.id),
                label: String::new(),
                kinship: kinship_between(insured, p),
                // the first one takes the rounding
                share_bp: if i == 0 { share(*f) + b.share_bp - total.min(b.share_bp) } else { share(*f) },
                birth_date: None,
                accepted: false,
                exemption: Exemption::None,
                disabled: p.disabled,
                ..b.clone()
            })
            .collect()
    })
}

/// 990 I and 757 B bases of a death cover (see [`CoverTax`]): `(990 I, 757 B)`.
///
/// Individual contract: the annual premium falls under 990 I before 70; at 70 or
/// older, the premiums paid since 70 fall under 757 B (approximated as one annual
/// premium per year since the 70th birthday). Never more than the capital paid.
pub fn cover_bases(cov: CoverTax, age: Option<u32>, capital: Cents) -> (Cents, Cents) {
    if cov.group {
        return (0, 0);
    }
    let premium = cov.annual_premium_cents.unwrap_or(0).max(0);
    match age {
        Some(a) if a >= 70 => (0, (premium * i64::from(a - 70 + 1)).min(capital.max(0))),
        _ => (premium.min(capital.max(0)), 0),
    }
}

/// Standard clause offered by insurers, applied to the tracked people.
pub fn standard_clause(insured: &Person, persons: &[Person]) -> Vec<Beneficiary> {
    let alive: Vec<&Person> = persons
        .iter()
        .filter(|p| !p.archived && p.id != insured.id)
        .collect();
    let spouse = alive
        .iter()
        .find(|p| kinship_between(insured, p) == Kinship::Spouse);
    let kids: Vec<&&Person> = alive
        .iter()
        .filter(|p| {
            kinship_between(insured, p) == Kinship::DirectLine
                && matches!(p.relation, Relation::Child)
        })
        .collect();
    let mut out = Vec::new();
    let mut rank = 1;
    if let Some(s) = spouse {
        out.push(Beneficiary {
            rank,
            person_id: Some(s.id),
            label: String::new(),
            kinship: Kinship::Spouse,
            share_bp: FULL,
            right: Right::FullOwnership,
            birth_date: None,
            accepted: false,
            exemption: Exemption::None,
            disabled: false,
            represented: false,
        });
        rank += 1;
    }
    if !kids.is_empty() {
        out.extend(split_equally(
            &kids,
            rank,
            Kinship::DirectLine,
            Right::FullOwnership,
        ));
        rank += 1;
    }
    out.push(Beneficiary {
        rank,
        person_id: None,
        label: "Mes héritiers".into(),
        kinship: Kinship::DirectLine,
        share_bp: FULL,
        right: Right::FullOwnership,
        birth_date: None,
        accepted: false,
        exemption: Exemption::None,
        disabled: false,
        represented: false,
    });
    out
}

fn split_equally(
    people: &[&&Person],
    rank: u8,
    kinship: Kinship,
    right: Right,
) -> Vec<Beneficiary> {
    let n = people.len() as u32;
    people
        .iter()
        .enumerate()
        .map(|(i, p)| Beneficiary {
            rank,
            person_id: Some(p.id),
            label: String::new(),
            kinship,
            // the first one absorbs the rounding so the total is 100%
            share_bp: FULL / n + if i == 0 { FULL % n } else { 0 },
            right,
            birth_date: None,
            accepted: false,
            exemption: Exemption::None,
            disabled: false,
            represented: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn person(id: i64, relation: Relation, born: &str) -> Person {
        Person {
            id,
            name: format!("P{id}"),
            relation,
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

    fn family() -> Vec<Person> {
        vec![
            person(1, Relation::Me, "1966-06-01"),
            person(2, Relation::Spouse, "1966-01-01"),
            person(3, Relation::Child, "1995-01-01"),
            person(4, Relation::Child, "1998-01-01"),
        ]
    }

    fn ben(rank: u8, id: i64, kinship: Kinship, share_bp: u32, right: Right) -> Beneficiary {
        Beneficiary {
            rank,
            person_id: Some(id),
            label: String::new(),
            kinship,
            share_bp,
            right,
            birth_date: None,
            accepted: false,
            exemption: Exemption::None,
            disabled: false,
            represented: false,
        }
    }

    fn contract(beneficiaries: Vec<Beneficiary>) -> Contract {
        Contract {
            account_id: 10,
            insured_id: 1,
            clause_text: String::new(),
            premiums_before_70_cents: None,
            premiums_after_70_cents: None,
            premiums_before_1998_cents: None,
            reviewed_on: None,
            beneficiaries,
            co_insured_id: None,
            unwind: Unwind::FirstDeath,
            uc_share_bp: None,
        }
    }

    fn input<'a>(c: &'a Contract, value: Cents, vals: &'a [Valuation]) -> ContractInput<'a> {
        ContractInput {
            contract: c,
            name: "AV".into(),
            kind: AccountKind::LifeInsurance,
            value_cents: value,
            valuations: vals,
            opened_on: None,
            cover: None,
        }
    }

    #[test]
    fn scale_990i() {
        assert_eq!(duties_990i(0), 0);
        assert_eq!(duties_990i(100_000_00), 20_000_00);
        // 700,000 at 20% + 100,000 at 31.25%
        assert_eq!(duties_990i(800_000_00), 140_000_00 + 31_250_00);
    }

    #[test]
    fn two_children_before_70() {
        let c = contract(vec![
            ben(1, 3, Kinship::DirectLine, 5_000, Right::FullOwnership),
            ben(1, 4, Kinship::DirectLine, 5_000, Right::FullOwnership),
        ]);
        c.validate().unwrap();
        let est = &estimate(
            &[input(&c, 500_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert_eq!(est.beneficiaries.len(), 2);
        let b = &est.beneficiaries[0];
        assert_eq!(b.gross_cents, 250_000_00);
        assert_eq!(b.allowance_990i_cents, 152_500_00);
        // (250,000 − 152,500) × 20%
        assert_eq!(b.duties_990i_cents, 19_500_00);
        assert_eq!(est.duties_cents, 39_000_00);
        assert_eq!(est.net_cents, 500_000_00 - 39_000_00);
    }

    #[test]
    fn spouse_exempt_and_renunciation() {
        let c = contract(vec![
            ben(1, 2, Kinship::Spouse, FULL, Right::FullOwnership),
            ben(2, 3, Kinship::DirectLine, 5_000, Right::FullOwnership),
            ben(2, 4, Kinship::DirectLine, 5_000, Right::FullOwnership),
        ]);
        let inputs = [input(&c, 400_000_00, &[])];
        let est = &estimate(
            &inputs,
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert_eq!(est.duties_cents, 0);
        assert_eq!(est.contracts[0].rank_used, Some(1));
        assert!(!est.hints.is_empty());
        // the spouse renounces: the children receive €200,000 each
        let est = &estimate(
            &inputs,
            &family(),
            &[],
            d("2026-12-04"),
            &[2],
            &Context::default(),
        )[0];
        assert_eq!(est.contracts[0].rank_used, Some(2));
        assert_eq!(est.duties_cents, 2 * 9_500_00);
    }

    #[test]
    fn dismembered_clause_splits_allowance() {
        // spouse born in 1966: 60 years old on 04/12/2026 → usufruct 50%
        let c = contract(vec![
            ben(1, 2, Kinship::Spouse, FULL, Right::Usufruct),
            ben(1, 3, Kinship::DirectLine, 5_000, Right::BareOwnership),
            ben(1, 4, Kinship::DirectLine, 5_000, Right::BareOwnership),
        ]);
        c.validate().unwrap();
        let est = &estimate(
            &[input(&c, 1_000_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        let kid = est
            .beneficiaries
            .iter()
            .find(|b| b.key.person_id == Some(3))
            .unwrap();
        assert_eq!(kid.gross_cents, 250_000_00);
        // split allowance: 152,500 × 50%
        assert_eq!(kid.allowance_990i_cents, 76_250_00);
        assert_eq!(kid.duties_990i_cents, 34_750_00);
        let spouse = est
            .beneficiaries
            .iter()
            .find(|b| b.key.person_id == Some(2))
            .unwrap();
        assert!(spouse.exempt);
        assert_eq!(spouse.duties_cents, 0);
    }

    #[test]
    fn premiums_after_70_use_757b() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1950-01-01"));
        let vals = [
            Valuation {
                id: 1,
                account_id: 10,
                date: d("2019-06-01"),
                value_cents: 100_000_00,
                source: "m".into(),
                invested_cents: Some(100_000_00),
            },
            Valuation {
                id: 2,
                account_id: 10,
                date: d("2026-01-01"),
                value_cents: 200_000_00,
                source: "m".into(),
                invested_cents: Some(160_000_00),
            },
        ];
        let c = contract(vec![ben(
            1,
            3,
            Kinship::DirectLine,
            FULL,
            Right::FullOwnership,
        )]);
        let est = &estimate(
            &[input(&c, 200_000_00, &vals)],
            &persons,
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        let ce = &est.contracts[0];
        assert_eq!(ce.premiums_source, PremiumsSource::FromDeposits);
        assert_eq!(
            (ce.premiums_before_70_cents, ce.premiums_after_70_cents),
            (100_000_00, 60_000_00)
        );
        assert_eq!(ce.base_990i_cents, 125_000_00);
        assert_eq!(ce.base_757b_cents, 60_000_00);
        let b = &est.beneficiaries[0];
        assert_eq!(b.duties_990i_cents, 0);
        // 60,000 − 30,500 = 29,500, under the €100,000 inheritance allowance
        assert_eq!(b.allowance_757b_cents, 30_500_00);
        assert_eq!(b.duties_757b_cents, 0);
    }

    #[test]
    fn after_70_with_recalled_gifts() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1950-01-01"));
        let mut c = contract(vec![ben(
            1,
            3,
            Kinship::DirectLine,
            FULL,
            Right::FullOwnership,
        )]);
        c.premiums_before_70_cents = Some(0);
        c.premiums_after_70_cents = Some(80_500_00);
        let gift = Donation {
            id: 1,
            date: d("2020-01-01"),
            donor_id: 1,
            donee_id: 3,
            kind: crate::transmission::DonationKind::ManualGift,
            kinship: Kinship::DirectLine,
            value_cents: 100_000_00,
            right: Right::FullOwnership,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
            outside_share: false,
        };
        let est = &estimate(
            &[input(&c, 90_000_00, &[])],
            &persons,
            &[gift],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        let b = &est.beneficiaries[0];
        // €100,000 allowance used up by the gift: €50,000 taxed on the scale
        assert_eq!(b.succession_allowance_cents, 0);
        assert_eq!(
            b.duties_757b_cents,
            Kinship::DirectLine.duties_cents(50_000_00)
        );
    }

    #[test]
    fn no_clause_goes_to_estate() {
        let c = contract(vec![]);
        let est = &estimate(
            &[input(&c, 50_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert!(est.contracts[0].to_estate);
        assert_eq!(est.to_estate_cents, 50_000_00);
        assert!(!est.contracts[0].warnings.is_empty());
    }

    #[test]
    fn heirs_split_between_children() {
        let mut c = contract(vec![Beneficiary {
            rank: 1,
            person_id: None,
            label: "Mes héritiers".into(),
            kinship: Kinship::DirectLine,
            share_bp: FULL,
            right: Right::FullOwnership,
            birth_date: None,
            accepted: false,
            exemption: Exemption::None,
            disabled: false,
            represented: false,
        }]);
        c.validate().unwrap();
        let pacs = Context {
            union: Some(Union::CivilPartnership),
            ..Context::default()
        };
        let est = &estimate(
            &[input(&c, 400_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &pacs,
        )[0];
        // PACS partners: the two children, each with their allowance: 2 × (200,000 − 152,500) × 20%
        assert_eq!(est.beneficiaries.len(), 2);
        assert_eq!(est.duties_cents, 2 * 9_500_00);
        // married: the spouse inherits a quarter, exempt; €150,000 per child, under the allowance
        let est = &estimate(
            &[input(&c, 400_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert_eq!(est.beneficiaries.len(), 3);
        assert_eq!(est.duties_cents, 0);
        assert!(
            est.beneficiaries
                .iter()
                .any(|b| b.key.person_id == Some(2) && b.exempt && b.gross_cents == 100_000_00)
        );
        c.beneficiaries[0].label = "Association".into();
        let est = &estimate(
            &[input(&c, 400_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert_eq!(est.beneficiaries.len(), 1);
    }

    #[test]
    fn quasi_usufruct_and_room() {
        let c = contract(vec![
            ben(1, 2, Kinship::Spouse, FULL, Right::Usufruct),
            ben(1, 3, Kinship::DirectLine, FULL, Right::BareOwnership),
        ]);
        // usufruct 50%: the child is taxed on €50,000, allowance €76,250
        let est = &estimate(
            &[input(&c, 100_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        let spouse = est
            .beneficiaries
            .iter()
            .find(|b| b.key.person_id == Some(2))
            .unwrap();
        let kid = est
            .beneficiaries
            .iter()
            .find(|b| b.key.person_id == Some(3))
            .unwrap();
        assert_eq!(spouse.cash_cents, 100_000_00);
        assert_eq!(kid.cash_cents, 0);
        assert_eq!(kid.restitution_cents, 100_000_00);
        assert_eq!(kid.gross_cents, 50_000_00);
        // €26,250 allowance left on a 50% taxed share: €52,500 can be deposited
        assert_eq!(est.tax_free_room_cents, Some(52_500_00));
    }

    #[test]
    fn validation() {
        let bad = contract(vec![ben(
            1,
            3,
            Kinship::DirectLine,
            6_000,
            Right::FullOwnership,
        )]);
        assert!(bad.validate().is_err());
        let me = contract(vec![ben(1, 1, Kinship::Other, FULL, Right::FullOwnership)]);
        assert!(me.validate().is_err());
        let p = family();
        let std = standard_clause(&p[0], &p);
        let c = contract(std);
        c.validate().unwrap();
        assert_eq!(c.ranks(), vec![1, 2, 3]);
    }

    #[test]
    fn concubin_is_taxed_and_heirs_follow_union() {
        let c = contract(vec![ben(1, 2, Kinship::Spouse, FULL, Right::FullOwnership)]);
        let ctx = Context {
            union: Some(Union::Cohabiting),
            ..Context::default()
        };
        let est = &estimate(
            &[input(&c, 300_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &ctx,
        )[0];
        // taxed as a third party under 990 I: (300,000 − 152,500) × 20%
        assert_eq!(est.duties_cents, 29_500_00);
        let p = family();
        let married = heirs_of(&p[0], &p, Some(Union::MarriedCommunity), d("2026-12-04"));
        assert_eq!(married, vec![(2, 0.25), (3, 0.375), (4, 0.375)]);
        let pacs = heirs_of(&p[0], &p, Some(Union::CivilPartnership), d("2026-12-04"));
        assert_eq!(pacs, vec![(3, 0.5), (4, 0.5)]);
    }

    #[test]
    fn sibling_and_charity_exemptions() {
        let mut p = family();
        p.push(person(5, Relation::Sibling, "1970-01-01"));
        let mut b = ben(1, 5, Kinship::Sibling, 5_000, Right::FullOwnership);
        b.exemption = Exemption::Sibling;
        let charity = Beneficiary {
            rank: 1,
            person_id: None,
            label: "Fondation".into(),
            kinship: Kinship::Other,
            share_bp: 5_000,
            right: Right::FullOwnership,
            birth_date: None,
            accepted: false,
            exemption: Exemption::Charity,
            disabled: false,
            represented: false,
        };
        let c = contract(vec![b, charity]);
        c.validate().unwrap();
        let est = &estimate(
            &[input(&c, 800_000_00, &[])],
            &p,
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        assert_eq!(est.duties_cents, 0);
        // a non-exempt brother cannot be marked as such
        let mut bad = ben(1, 3, Kinship::DirectLine, FULL, Right::FullOwnership);
        bad.exemption = Exemption::Sibling;
        assert!(contract(vec![bad]).validate().is_err());
    }

    #[test]
    fn estate_pushes_757b_into_scale_and_disability_allowance() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1950-01-01"));
        let mut c = contract(vec![ben(
            1,
            3,
            Kinship::DirectLine,
            FULL,
            Right::FullOwnership,
        )]);
        c.premiums_before_70_cents = Some(0);
        c.premiums_after_70_cents = Some(60_500_00);
        let run = |c: &Contract, ctx: &Context| {
            estimate(
                &[input(c, 60_500_00, &[])],
                &persons,
                &[],
                d("2026-12-04"),
                &[],
                ctx,
            )[0]
            .clone()
        };
        assert_eq!(run(&c, &Context::default()).duties_cents, 0);
        let mut estates = HashMap::new();
        estates.insert(
            1,
            Estate {
                value_cents: 200_000_00,
                praslicka_cents: 0,
                heirs: vec![(3, 0.5), (4, 0.5)],
                complete: true,
                ..Default::default()
            },
        );
        let ctx = Context {
            union: Some(Union::CivilPartnership),
            estates,
        };
        let est = run(&c, &ctx);
        let b = &est.beneficiaries[0];
        // €100,000 of inheritance uses up the allowance: the €30,000 taxable under 757 B
        // goes on the scale from the first bracket
        assert_eq!(b.estate_share_cents, 100_000_00);
        assert_eq!(
            b.duties_757b_cents,
            Kinship::DirectLine.duties_cents(30_000_00)
        );
        // disabled child: an extra €159,325 allowance
        c.beneficiaries[0].disabled = true;
        assert_eq!(run(&c, &ctx).duties_cents, 0);
    }

    #[test]
    fn co_subscription_second_death() {
        let mut c = contract(vec![
            ben(1, 3, Kinship::DirectLine, 5_000, Right::FullOwnership),
            ben(1, 4, Kinship::DirectLine, 5_000, Right::FullOwnership),
        ]);
        c.co_insured_id = Some(2);
        c.unwind = Unwind::SecondDeath;
        c.validate().unwrap();
        let all = estimate(
            &[input(&c, 500_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        );
        // death of each of the two (nothing paid, contract continues), then second death
        assert_eq!(all.len(), 3);
        assert!(all[0].contracts.is_empty() && all[0].deferred.len() == 1);
        assert_eq!(all[0].deferred[0].survivor_id, 2);
        let last = &all[2];
        // the younger one (1) is assumed to survive
        assert_eq!((last.insured_id, last.second_death_of), (1, Some(2)));
        assert_eq!(last.duties_cents, 39_000_00);
        // payout on first death: paid on each simulated death
        c.unwind = Unwind::FirstDeath;
        let all = estimate(
            &[input(&c, 500_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].contracts.len(), 1);
    }

    #[test]
    fn social_levies_on_uc_gains() {
        let mut c = contract(vec![ben(
            1,
            3,
            Kinship::DirectLine,
            FULL,
            Right::FullOwnership,
        )]);
        c.premiums_before_70_cents = Some(400_000_00);
        c.premiums_after_70_cents = Some(0);
        c.uc_share_bp = Some(FULL);
        let est = &estimate(
            &[input(&c, 500_000_00, &[])],
            &family(),
            &[],
            d("2026-12-04"),
            &[],
            &Context::default(),
        )[0];
        // €100,000 of gains × 17.2%
        assert_eq!(est.social_levies_cents, 17_200_00);
        let base = 500_000_00 - 17_200_00;
        assert_eq!(est.duties_cents, duties_990i(base - 152_500_00));
        assert_eq!(est.net_cents, base - est.duties_cents);
    }

    #[test]
    fn nephew_representing_a_sibling_is_taxed_as_a_sibling() {
        let mut p = vec![
            person(1, Relation::Me, "1960-01-01"),
            person(7, Relation::Sibling, "1962-01-01"),
            person(9, Relation::NephewNiece, "1990-01-01"),
            person(10, Relation::NephewNiece, "1992-01-01"),
            person(20, Relation::Cousin, "1980-01-01"),
            // a living sister: two branches (a single one is an unsettled case, see
            // `reference_cases_recomputed_by_hand`)
            person(6, Relation::Sibling, "1964-01-01"),
        ];
        p[1].death_date = Some(d("2020-01-01"));
        p[2].parent_id = Some(7);
        p[3].parent_id = Some(7);
        let date = d("2026-12-12");
        let dv = crate::succession::devolution(&p[0], &p, &Default::default(), date);
        let estate = Estate {
            value_cents: 200_000_00,
            heirs: dv.heirs.iter().map(|h| (h.person_id, h.full)).collect(),
            complete: dv.complete,
            devolution: Some(dv),
            ..Default::default()
        };
        let s = succession_duties(&p[0], &estate, &p, &[], None, date);
        let n = s.heirs.iter().find(|h| h.person_id == 9).unwrap();
        // 50 000 € each, half of the sibling's 15 932 € allowance, sibling scale
        assert_eq!(n.allowance_cents, 7_966_00);
        assert_eq!(n.duties_cents, Kinship::Sibling.duties_cents(50_000_00 - 7_966_00));
        assert_eq!(n.duties_low_cents, n.duties_cents);
        // a cousin who would inherit is taxed at 55 % after 1 594 €
        let estate = Estate {
            value_cents: 10_000_00,
            heirs: vec![(20, 1.0)],
            ..Default::default()
        };
        let s = succession_duties(&p[0], &estate, &p, &[], None, date);
        assert_eq!(s.heirs[0].duties_cents, (10_000_00 - 1_594_00) * 55 / 100);
        // disabled: 159 325 € instead of 1 594 € (not both)
        p[4].disabled = true;
        let s = succession_duties(&p[0], &estate, &p, &[], None, date);
        assert_eq!(s.heirs[0].allowance_cents, DISABLED_ALLOWANCE);
    }

    #[test]
    fn gifts_in_advance_are_brought_back_when_the_estate_is_shared() {
        let p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(2, Relation::Child, "1980-01-01"),
            person(3, Relation::Child, "1982-01-01"),
        ];
        let date = d("2026-12-12");
        let estate = Estate {
            value_cents: 300_000_00,
            heirs: vec![(2, 0.5), (3, 0.5)],
            complete: true,
            ..Default::default()
        };
        let gift = |value: Cents, kind: crate::transmission::DonationKind, outside: bool| Donation {
            id: 1,
            date: d("2000-01-01"),
            donor_id: 1,
            donee_id: 2,
            kind,
            kinship: Kinship::DirectLine,
            value_cents: value,
            right: Right::FullOwnership,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
            outside_share: outside,
        };
        use crate::transmission::DonationKind as K;
        // 300 000 € + 100 000 € given = 200 000 € each: the first child takes 100 000 €
        let s = succession_duties(&p[0], &estate, &p, &[gift(100_000_00, K::SimpleDonation, false)], None, date);
        let share = |s: &SuccessionEstimate, id| s.heirs.iter().find(|h| h.person_id == id).unwrap().share_cents;
        assert_eq!(share(&s, 2), 100_000_00);
        assert_eq!(share(&s, 3), 200_000_00);
        assert_eq!(s.civil_recall.len(), 2);
        assert_eq!(s.civil_recall[0].gifts_cents, 100_000_00);
        assert_eq!(s.civil_recall[0].legal_cents, 150_000_00);
        // the gift is over 15 years old: full allowance on what they receive
        assert_eq!(s.heirs.iter().find(|h| h.person_id == 2).unwrap().duties_cents, 0);
        // « hors part successorale », donation-partage, customary present: not brought back
        for g in [
            gift(100_000_00, K::SimpleDonation, true),
            gift(100_000_00, K::DonationPartage, false),
            gift(100_000_00, K::CustomaryGift, false),
        ] {
            let s = succession_duties(&p[0], &estate, &p, &[g], None, date);
            assert_eq!(share(&s, 2), 150_000_00);
            assert!(s.civil_recall.is_empty());
            assert_eq!(s.outside_share_excess_cents, 0);
        }
        // a gift above the share: that child receives nothing more, the other the rest
        let s = succession_duties(&p[0], &estate, &p, &[gift(500_000_00, K::SimpleDonation, false)], None, date);
        assert_eq!(share(&s, 2), 0);
        assert_eq!(share(&s, 3), 300_000_00);
        assert!(s.civil_recall[0].exceeds);
        // hors part above the disposable third of (300 000 + 600 000) = 300 000 €
        let s = succession_duties(&p[0], &estate, &p, &[gift(600_000_00, K::SimpleDonation, true)], None, date);
        assert_eq!(s.outside_share_excess_cents, 300_000_00);
    }

    #[test]
    fn particular_bequests_come_out_of_the_estate() {
        let p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(2, Relation::Child, "1980-01-01"),
            person(3, Relation::Child, "1982-01-01"),
            person(4, Relation::Other, "1970-01-01"),
        ];
        let date = d("2026-12-12");
        let estate = |bequests: Vec<BequestValue>| Estate {
            value_cents: 300_000_00,
            heirs: vec![(2, 0.5), (3, 0.5)],
            complete: true,
            bequests,
            ..Default::default()
        };
        let b = |to: i64, cents: Cents| BequestValue {
            bequest_id: to,
            beneficiary_id: to,
            label: "Somme d'argent".into(),
            cents,
        };
        let get = |s: &SuccessionEstimate, id| s.heirs.iter().find(|h| h.person_id == id).cloned().unwrap();
        // 50 000 € to a friend: the children share 250 000 €, the friend pays 60 %
        let s = succession_duties(&p[0], &estate(vec![b(4, 50_000_00)]), &p, &[], None, date);
        assert_eq!(get(&s, 2).share_cents, 125_000_00);
        let friend = get(&s, 4);
        assert_eq!(friend.share_cents, 50_000_00);
        assert_eq!(friend.bequest_cents, 50_000_00);
        assert_eq!(friend.duties_cents, (50_000_00 - 1_594_00) * 60 / 100);
        // above the disposable third (100 000 €): cut down to it
        let s = succession_duties(&p[0], &estate(vec![b(4, 200_000_00)]), &p, &[], None, date);
        assert_eq!(get(&s, 4).share_cents, 100_000_00);
        assert_eq!(s.bequests_reduced_cents, 100_000_00);
        assert_eq!(get(&s, 3).share_cents, 100_000_00);
        // to a child: on top of their share
        let s = succession_duties(&p[0], &estate(vec![b(3, 20_000_00)]), &p, &[], None, date);
        assert_eq!(get(&s, 2).share_cents, 140_000_00);
        assert_eq!(get(&s, 3).share_cents, 160_000_00);
    }

    #[test]
    fn premiums_before_1998_are_not_taxed() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1940-01-01"));
        let mut c = contract(vec![ben(1, 3, Kinship::DirectLine, FULL, Right::FullOwnership)]);
        c.premiums_before_70_cents = Some(300_000_00);
        c.premiums_after_70_cents = Some(100_000_00);
        c.premiums_before_1998_cents = Some(200_000_00);
        let run = |opened: &str| {
            let mut i = input(&c, 800_000_00, &[]);
            i.opened_on = Some(d(opened));
            estimate(&[i], &persons, &[], d("2026-12-04"), &[], &Context::default())
                .remove(0)
        };
        // opened before 20/11/1991: half the premiums before 1998 → half the capital
        // exempt, the rest under 990 I whatever the age
        let old = run("1990-06-01");
        let ce = &old.contracts[0];
        assert_eq!(ce.exempt_1998_cents, 400_000_00);
        assert_eq!(ce.base_990i_cents, 400_000_00);
        assert_eq!(ce.base_757b_cents, 0);
        assert_eq!(old.duties_cents, duties_990i(400_000_00 - ALLOWANCE_990I));
        assert!(old.contracts[0].warnings.iter().all(|w| !w.contains("1991")));
        // opened later: the pre-1998 premiums (paid before 70) are exempt, the
        // post-70 premiums stay under 757 B
        let later = run("1995-06-01");
        let ce = &later.contracts[0];
        assert_eq!(ce.exempt_1998_cents, 400_000_00);
        assert_eq!(ce.base_990i_cents, 200_000_00);
        assert_eq!(ce.base_757b_cents, 100_000_00);
    }

    fn given(to: i64, date: &str, value: Cents, kinship: Kinship) -> Donation {
        Donation {
            id: 0,
            date: d(date),
            donor_id: 1,
            donee_id: to,
            kind: DonationKind::ManualGift,
            kinship,
            value_cents: value,
            right: Right::FullOwnership,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
            outside_share: false,
        }
    }

    /// The estate of `p[0]` under the legal devolution.
    fn estate_of(p: &[Person], value: Cents, option: Option<crate::succession::SpouseOption>) -> Estate {
        let setup = crate::succession::CoupleSetup {
            union: Some(Union::MarriedSeparateProperty),
            provision: false,
            option,
        };
        let dv = crate::succession::devolution(&p[0], p, &setup, d("2027-01-02"));
        Estate {
            value_cents: value,
            heirs: dv.heirs.iter().map(|h| (h.person_id, h.value)).collect(),
            complete: dv.complete,
            devolution: Some(dv),
            ..Default::default()
        }
    }

    fn heir(s: &SuccessionEstimate, id: i64) -> HeirDuty {
        s.heirs.iter().find(|h| h.person_id == id).cloned().unwrap()
    }

    #[test]
    fn per_after_70_is_taxed_on_the_whole_capital() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1951-06-01"));
        let mut c = contract(vec![ben(1, 3, Kinship::DirectLine, FULL, Right::FullOwnership)]);
        c.premiums_before_70_cents = Some(120_000_00);
        c.premiums_after_70_cents = Some(0);
        let mut i = input(&c, 200_000_00, &[]);
        i.kind = AccountKind::Per;
        let est = estimate(&[i], &persons, &[], d("2027-01-02"), &[], &Context::default()).remove(0);
        // F34982: 200,000 − 30,500 − 100,000 = 69,500 taxable
        assert_eq!(est.contracts[0].base_757b_cents, 200_000_00);
        assert_eq!(est.duties_cents, 12_094_35);
        assert!(est.hints.iter().any(|h| h.starts_with("PER")));
        assert!(!est.hints.iter().any(|h| h.starts_with("Assurance vie : après 70 ans")));
    }

    #[test]
    fn a_father_alone_takes_everything() {
        let mut p = vec![
            person(1, Relation::Me, "1970-01-01"),
            person(5, Relation::Parent, "1945-01-01"),
            person(21, Relation::UncleAunt, "1950-01-01"),
        ];
        p[1].family_side = Some(crate::people::FamilySide::Paternal);
        p[2].family_side = Some(crate::people::FamilySide::Maternal);
        let s = succession_duties(&p[0], &estate_of(&p, 400_000_00, None), &p, &[], None, d("2027-01-02"));
        assert_eq!(s.heirs.len(), 1);
        assert_eq!(heir(&s, 5).share_cents, 400_000_00);
        assert_eq!(s.duties_cents, 58_194_35);
    }

    #[test]
    fn bequest_to_a_grandchild_who_already_received() {
        let p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(2, Relation::Child, "1980-01-01"),
            person(3, Relation::Grandchild, "2005-01-01"),
        ];
        let run = |gifts: &[Donation]| {
            let mut e = estate_of(&p, 500_000_00, None);
            e.bequests = vec![BequestValue {
                bequest_id: 1,
                beneficiary_id: 3,
                label: String::new(),
                cents: 50_000_00,
            }];
            heir(&succession_duties(&p[0], &e, &p, gifts, None, d("2027-01-02")), 3)
        };
        // no gift: 50,000 − 1,594 = 48,406
        assert_eq!(run(&[]).duties_cents, 7_875_55);
        // €31,865 given in 2020 without duties: the brackets start from zero. Prudent
        // reading: the gift's allowance is counted (art. 784), nothing is left of the
        // €1,594 → 403.60 + 403.70 + 573.45 + 34,068 × 20 % = 8,194.35. Other reading
        // (art. 784 does not list art. 788; service-public F35794 does not make the
        // €1,594 depend on past gifts): 48,406 taxable → 7,875.55. Shown as a range.
        let h = run(&[given(3, "2020-01-01", 31_865_00, Kinship::Grandchild)]);
        assert_eq!((h.allowance_cents, h.duties_cents), (0, 8_194_35));
        assert_eq!(h.duties_low_cents, 7_875_55);
        // no past gift, or a child (same allowance in both cases): nothing unsure
        assert_eq!(run(&[]).duties_low_cents, 7_875_55);
        // €41,865: €10,000 already taxed, the next brackets follow
        let h = run(&[given(3, "2020-01-01", 41_865_00, Kinship::Grandchild)]);
        assert_eq!(
            h.duties_cents,
            Kinship::Grandchild.duties_cents(60_000_00) - Kinship::Grandchild.duties_cents(10_000_00)
        );
    }

    #[test]
    fn spouse_quarter_counts_the_reported_gifts() {
        use crate::succession::SpouseOption::Quarter;
        let p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(2, Relation::Spouse, "1952-01-01"),
            person(3, Relation::Child, "1980-01-01"),
        ];
        let union = Some(Union::MarriedSeparateProperty);
        let run = |value: Cents, gift: Cents| {
            let g = given(3, "2015-01-01", gift, Kinship::DirectLine);
            succession_duties(&p[0], &estate_of(&p, value, Some(Quarter)), &p, &[g], union, d("2027-01-02"))
        };
        // art. 758-5: (800,000 + 100,000) / 4
        let s = run(800_000_00, 100_000_00);
        assert_eq!(heir(&s, 2).share_cents, 225_000_00);
        assert_eq!(heir(&s, 3).share_cents, 575_000_00);
        // never more than what exists: 1/4 of 600,000 is above the 100,000 left
        let s = run(100_000_00, 500_000_00);
        assert_eq!(heir(&s, 2).share_cents, 100_000_00);
        assert_eq!(heir(&s, 3).share_cents, 0);
        // nor into the child's reserve: a bequest already takes the whole quota
        let mut e = estate_of(&p, 800_000_00, Some(Quarter));
        e.bequests = vec![BequestValue {
            bequest_id: 1,
            beneficiary_id: 3,
            label: String::new(),
            cents: 400_000_00,
        }];
        let s = succession_duties(&p[0], &e, &p, &[], union, d("2027-01-02"));
        assert_eq!(heir(&s, 2).share_cents, 0);
    }

    #[test]
    fn spouse_without_children_has_a_reserve() {
        let p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(2, Relation::Spouse, "1952-01-01"),
            person(4, Relation::Other, "1970-01-01"),
        ];
        let union = Some(Union::MarriedSeparateProperty);
        let mut e = estate_of(&p, 400_000_00, None);
        e.bequests = vec![BequestValue {
            bequest_id: 1,
            beneficiary_id: 4,
            label: String::new(),
            cents: 400_000_00,
        }];
        // art. 914-1: three quarters at most to a friend
        let s = succession_duties(&p[0], &e, &p, &[], union, d("2027-01-02"));
        assert_eq!(heir(&s, 4).share_cents, 300_000_00);
        assert_eq!(heir(&s, 2).share_cents, 100_000_00);
        // a gift already made to that friend uses up the quota
        let g = given(4, "2015-01-01", 100_000_00, Kinship::Other);
        let s = succession_duties(&p[0], &e, &p, &[g], union, d("2027-01-02"));
        assert_eq!(heir(&s, 4).share_cents, 275_000_00);
    }

    #[test]
    fn representatives_share_what_is_left_of_the_allowance() {
        let mut p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(3, Relation::Child, "1980-01-01"),
            person(8, Relation::Grandchild, "2005-01-01"),
            person(9, Relation::Grandchild, "2007-01-01"),
        ];
        p[1].death_date = Some(d("2024-01-01"));
        p[2].parent_id = Some(3);
        p[3].parent_id = Some(3);
        let g = given(3, "2020-01-01", 60_000_00, Kinship::DirectLine);
        let s = succession_duties(&p[0], &estate_of(&p, 300_000_00, None), &p, &[g], None, d("2027-01-02"));
        // €40,000 left of the parent's €100,000, half each; the scale starts from zero
        let h = heir(&s, 8);
        assert_eq!((h.share_cents, h.allowance_cents), (150_000_00, 20_000_00));
        assert_eq!(h.duties_cents, Kinship::DirectLine.duties_cents(130_000_00));
        // 130,000 taxable: 1,380.75 + 114,068 × 20 % = 24,194.35; if the parent's gifts
        // are not held against them at all: 100,000 taxable → 18,194.35
        assert_eq!((h.duties_cents, h.duties_low_cents), (24_194_35, 18_194_35));
    }

    #[test]
    fn clause_living_or_represented() {
        let mut p = family();
        p.push(person(8, Relation::Grandchild, "2005-01-01"));
        p.push(person(9, Relation::Grandchild, "2007-01-01"));
        p[4].parent_id = Some(3);
        p[5].parent_id = Some(3);
        let mut c = contract(vec![
            ben(1, 3, Kinship::DirectLine, 5_000, Right::FullOwnership),
            ben(1, 4, Kinship::DirectLine, 5_000, Right::FullOwnership),
        ]);
        let run = |c: &Contract, p: &[Person], absent: &[i64]| {
            let e = estimate(&[input(c, 400_000_00, &[])], p, &[], d("2027-01-02"), absent, &Context::default())
                .remove(0);
            let of = |id| {
                e.beneficiaries
                    .iter()
                    .find(|b| b.key.person_id == Some(id))
                    .map(|b| b.gross_cents)
            };
            (of(3), of(4), of(8), of(9))
        };
        // not represented: the other beneficiary takes everything
        assert_eq!(run(&c, &p, &[3]), (None, Some(400_000_00), None, None));
        for b in &mut c.beneficiaries {
            b.represented = true;
        }
        let split = (None, Some(200_000_00), Some(100_000_00), Some(100_000_00));
        assert_eq!(run(&c, &p, &[3]), split);
        // really dead, without any simulation
        p[2].death_date = Some(d("2026-01-01"));
        assert_eq!(run(&c, &p, &[]), split);
    }

    #[test]
    fn usufructuary_allowance_per_bare_owner() {
        // a 72-year-old usufructuary taxed like a third party: 30 %, two bare owners
        let mut p = family();
        p[1].birth_date = Some(d("1954-06-01"));
        let c = contract(vec![
            ben(1, 2, Kinship::Other, FULL, Right::Usufruct),
            ben(1, 3, Kinship::DirectLine, 5_000, Right::BareOwnership),
            ben(1, 4, Kinship::DirectLine, 5_000, Right::BareOwnership),
        ]);
        let e = estimate(&[input(&c, 1_000_000_00, &[])], &p, &[], d("2027-01-02"), &[], &Context::default())
            .remove(0);
        let get = |id| e.beneficiaries.iter().find(|b| b.key.person_id == Some(id)).unwrap();
        // two pairs: 2 × 30 % of 152,500 for the usufructuary, 70 % for each bare owner
        assert_eq!(get(2).allowance_990i_cents, 91_500_00);
        assert_eq!(get(3).allowance_990i_cents, 106_750_00);
    }

    #[test]
    fn disabled_heir_keeps_their_allowance_under_my_heirs() {
        let mut p = vec![
            person(1, Relation::Me, "1945-01-01"),
            person(3, Relation::Child, "1980-01-01"),
        ];
        p[1].disabled = true;
        let mut b = ben(1, 3, Kinship::DirectLine, FULL, Right::FullOwnership);
        b.person_id = None;
        b.label = "Mes héritiers".into();
        let mut c = contract(vec![b]);
        c.premiums_before_70_cents = Some(0);
        c.premiums_after_70_cents = Some(280_000_00);
        let e = estimate(&[input(&c, 280_000_00, &[])], &p, &[], d("2027-01-02"), &[], &Context::default())
            .remove(0);
        // 280,000 − 30,500 is below 100,000 + 159,325
        assert_eq!(e.duties_cents, 0);
    }

    /// Reference cases recomputed by hand from the official scales (service-public
    /// F35794 and F22414, re-read on 01/01/2027; art. 777, 779, 990 I, 757 B of the CGI).
    #[test]
    fn reference_cases_recomputed_by_hand() {
        let day = d("2027-01-02");
        let duties = |p: &[Person], value: Cents| {
            let s = succession_duties(&p[0], &estate_of(p, value, None), p, &[], None, day);
            s.heirs.iter().map(|h| (h.person_id, h.duties_cents)).collect::<Vec<_>>()
        };
        // two children, €800,000 net: 400,000 − 100,000 = 300,000 each
        // → 403.60 + 403.70 + 573.45 + 284,068 × 20 % = 58,194.35
        let p = [
            person(1, Relation::Me, "1950-01-01"),
            person(3, Relation::Child, "1980-01-01"),
            person(4, Relation::Child, "1982-01-01"),
        ];
        assert_eq!(duties(&p, 800_000_00), [(3, 58_194_35), (4, 58_194_35)]);
        // a brother alone, €100,000: 100,000 − 15,932 = 84,068
        // → 24,430 × 35 % + 59,638 × 45 % = 8,550.50 + 26,837.10 = 35,387.60
        let p = [person(1, Relation::Me, "1950-01-01"), person(6, Relation::Sibling, "1952-01-01")];
        assert_eq!(duties(&p, 100_000_00), [(6, 35_387_60)]);
        // a brother and the two children of a sister who died first, €200,000: the
        // nephews take her half, share her allowance (7,966 each) and her scale
        // → 50,000 − 7,966 = 42,034 → 8,550.50 + 17,604 × 45 % = 16,472.30 each
        let mut p = vec![
            person(1, Relation::Me, "1950-01-01"),
            person(6, Relation::Sibling, "1952-01-01"),
            person(7, Relation::Sibling, "1954-01-01"),
            person(30, Relation::NephewNiece, "1985-01-01"),
            person(31, Relation::NephewNiece, "1987-01-01"),
        ];
        p[2].death_date = Some(d("2020-01-01"));
        p[3].parent_id = Some(7);
        p[4].parent_id = Some(7);
        assert_eq!(duties(&p, 200_000_00), [(6, 35_387_60), (30, 16_472_30), (31, 16_472_30)]);
        // the brother died too, without children: one branch only. By representation:
        // 100,000 − 7,966 = 92,034 → 8,550.50 + 67,604 × 45 % = 38,972.30; in their own
        // right: (100,000 − 7,967) × 55 % = 50,618.15. Unsettled: the higher, and a range.
        p[1].death_date = Some(d("2019-01-01"));
        let s = succession_duties(&p[0], &estate_of(&p, 200_000_00, None), &p, &[], None, day);
        let h = heir(&s, 30);
        assert_eq!((h.duties_cents, h.duties_low_cents, h.allowance_cents), (50_618_15, 38_972_30, 7_967_00));

        // art. 990 I, premiums before 70: €1,000,000 to one child
        // → 847,500 taxable: 700,000 × 20 % + 147,500 × 31.25 % = 186,093.75
        let fam = family();
        let c = contract(vec![ben(1, 3, Kinship::DirectLine, FULL, Right::FullOwnership)]);
        let e = estimate(&[input(&c, 1_000_000_00, &[])], &fam, &[], day, &[], &Context::default()).remove(0);
        assert_eq!(e.duties_cents, 186_093_75);
        // art. 757 B, €100,000 paid after 70, a child and a nephew by halves, no other
        // estate: 30,500 shared (15,250 each); the child stays under 100,000; the
        // nephew: 50,000 − 15,250 − 7,967 = 26,783 × 55 % = 14,730.65
        let mut old = family();
        old[0].birth_date = Some(d("1945-06-01"));
        old.push(person(30, Relation::NephewNiece, "1985-01-01"));
        let after_70 = |with: Beneficiary| {
            let mut c = contract(vec![with, ben(1, 30, Kinship::NephewNiece, 5_000, Right::FullOwnership)]);
            c.premiums_before_70_cents = Some(0);
            c.premiums_after_70_cents = Some(100_000_00);
            estimate(&[input(&c, 130_000_00, &[])], &old, &[], day, &[], &Context::default())
                .remove(0)
                .duties_cents
        };
        assert_eq!(after_70(ben(1, 3, Kinship::DirectLine, 5_000, Right::FullOwnership)), 14_730_65);
        // with the exempt spouse instead of the child, the nephew has the whole 30,500:
        // 50,000 − 30,500 − 7,967 = 11,533 × 55 % = 6,343.15
        assert_eq!(after_70(ben(1, 2, Kinship::Spouse, 5_000, Right::FullOwnership)), 6_343_15);
    }
}
