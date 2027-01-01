//! People in the household (or outside it) and account holders.
//!
//! Each account or asset belongs to one or more people, with a share in basis
//! points (10,000 = 100%). A 50/50 joint account has two holders at 5,000. The sum
//! may be below 100%: the rest belongs to someone not tracked (e.g. a property
//! bought with a third party).
//!
//! An account with no recorded holder belongs entirely to "Moi" (me).
//!
//! Démembrement (split ownership: donation-partage with reserved usufruct…): a holder
//! owns the full ownership, the usufruct or the bare ownership (nue-propriété) of
//! their share. Their economic share follows the tax scale of article 669 of the
//! CGI, based on the usufructuary's age at the calculation date.
//!
//! The **scope** (`Scope`) says which people and which kinds of assets are being
//! looked at. An account's weight in this scope is the sum of the shares of the
//! selected people (0 if its kind is excluded).

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{Account, Category};

/// 100 % en points de base.
pub const FULL_SHARE: u32 = 10_000;

/// A person's relationship to "Moi" (me). Every relationship is stated from "Moi"'s
/// point of view; the kinship between any two people (donor and donee, deceased and
/// heir) is deduced from it (see [`Relation::position`] and
/// [`crate::transmission::kinship_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    #[serde(rename = "moi")]
    Me,
    #[serde(rename = "conjoint")]
    Spouse,
    #[serde(rename = "enfant")]
    Child,
    Parent,
    /// Brother or sister (co-donee of a gift from the parents, co-owner in indivision…).
    #[serde(rename = "frere_soeur")]
    Sibling,
    /// Grandchild (€31,865 gift allowance).
    #[serde(rename = "petit_enfant")]
    Grandchild,
    /// Nephew or niece.
    #[serde(rename = "neveu_niece")]
    NephewNiece,
    /// Grandparent.
    #[serde(rename = "grand_parent")]
    Grandparent,
    /// Great-grandchild (€5,310 gift allowance).
    #[serde(rename = "arriere_petit_enfant")]
    GreatGrandchild,
    /// Uncle or aunt (a parent's brother or sister).
    #[serde(rename = "oncle_tante")]
    UncleAunt,
    /// First cousin (an uncle's or aunt's child): 4th degree.
    #[serde(rename = "cousin")]
    Cousin,
    /// Grand-nephew or grand-niece (a nephew's or niece's child): 4th degree.
    #[serde(rename = "petit_neveu")]
    GrandNephew,
    /// Great-uncle or great-aunt (a grandparent's brother or sister): 4th degree.
    #[serde(rename = "grand_oncle")]
    GreatUncle,
    /// More distant relative (a cousin's child, second cousin…): 5th or 6th degree,
    /// still an heir without a will, taxed like a stranger.
    #[serde(rename = "parent_eloigne")]
    DistantRelative,
    /// No family tie (friend, godchild, partner's relative…).
    #[serde(rename = "autre")]
    Other,
}

impl Relation {
    pub const ALL: [Self; 15] = [
        Self::Me,
        Self::Spouse,
        Self::Child,
        Self::Parent,
        Self::Sibling,
        Self::Grandchild,
        Self::NephewNiece,
        Self::Grandparent,
        Self::GreatGrandchild,
        Self::UncleAunt,
        Self::Cousin,
        Self::GrandNephew,
        Self::GreatUncle,
        Self::DistantRelative,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Me => "moi",
            Self::Spouse => "conjoint",
            Self::Child => "enfant",
            Self::Parent => "parent",
            Self::Sibling => "frere_soeur",
            Self::Grandchild => "petit_enfant",
            Self::NephewNiece => "neveu_niece",
            Self::Grandparent => "grand_parent",
            Self::GreatGrandchild => "arriere_petit_enfant",
            Self::UncleAunt => "oncle_tante",
            Self::Cousin => "cousin",
            Self::GrandNephew => "petit_neveu",
            Self::GreatUncle => "grand_oncle",
            Self::DistantRelative => "parent_eloigne",
            Self::Other => "autre",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|r| r.as_str() == s)
            .unwrap_or(Self::Other)
    }

    /// Place in "Moi"'s family tree: `(up, down)` = go up `up` generations from
    /// "Moi" to a common ancestor, then down `down` generations. A parent is (1, 0),
    /// a nephew (1, 2), a cousin (2, 2). `None` for the spouse and strangers.
    pub fn position(self) -> Option<(u8, u8)> {
        Some(match self {
            Self::Me => (0, 0),
            Self::Child => (0, 1),
            Self::Grandchild => (0, 2),
            Self::GreatGrandchild => (0, 3),
            Self::Parent => (1, 0),
            Self::Sibling => (1, 1),
            Self::NephewNiece => (1, 2),
            Self::GrandNephew => (1, 3),
            Self::Grandparent => (2, 0),
            Self::UncleAunt => (2, 1),
            Self::Cousin => (2, 2),
            Self::DistantRelative => (2, 3),
            Self::GreatUncle => (3, 1),
            Self::Spouse | Self::Other => return None,
        })
    }

    /// Relation of this person's parent, for the "child of" link (representation).
    pub fn parent_relation(self) -> Option<Self> {
        Some(match self {
            Self::Grandchild => Self::Child,
            Self::GreatGrandchild => Self::Grandchild,
            Self::NephewNiece => Self::Sibling,
            Self::GrandNephew => Self::NephewNiece,
            Self::Cousin => Self::UncleAunt,
            _ => return None,
        })
    }

    /// Relatives on one side of the family (father's or mother's): the side matters
    /// when the estate is split between both sides (art. 746 of the Civil Code).
    pub fn has_side(self) -> bool {
        matches!(
            self,
            Self::Parent
                | Self::Grandparent
                | Self::UncleAunt
                | Self::Cousin
                | Self::GreatUncle
                | Self::DistantRelative
        )
    }
}

/// French label of a relation (dossier, error messages).
pub fn relation_label(r: Relation) -> &'static str {
    match r {
        Relation::Me => "Moi",
        Relation::Spouse => "Conjoint(e)",
        Relation::Child => "Enfant",
        Relation::Parent => "Parent",
        Relation::Sibling => "Frère ou sœur",
        Relation::Grandchild => "Petit-enfant",
        Relation::NephewNiece => "Neveu ou nièce",
        Relation::Grandparent => "Grand-parent",
        Relation::GreatGrandchild => "Arrière-petit-enfant",
        Relation::UncleAunt => "Oncle ou tante",
        Relation::Cousin => "Cousin(e) germain(e)",
        Relation::GrandNephew => "Petit-neveu ou petite-nièce",
        Relation::GreatUncle => "Grand-oncle ou grand-tante",
        Relation::DistantRelative => "Parent éloigné",
        Relation::Other => "Autre",
    }
}

/// The father's or the mother's side of "Moi"'s family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FamilySide {
    #[serde(rename = "paternel")]
    Paternal,
    #[serde(rename = "maternel")]
    Maternal,
}

impl FamilySide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paternal => "paternel",
            Self::Maternal => "maternel",
        }
    }

    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            Some("paternel") => Some(Self::Paternal),
            Some("maternel") => Some(Self::Maternal),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub relation: Relation,
    pub birth_date: Option<NaiveDate>,
    /// Avatar colour (#rrggbb), chosen automatically if absent.
    pub color: Option<String>,
    /// Part of the household (default scope). False for a third party
    /// (brother, ex-spouse…) with whom an account or asset is shared.
    pub in_household: bool,
    pub archived: bool,
    /// Date of death: any usufruct they held ends on that day.
    #[serde(default)]
    pub death_date: Option<NaiveDate>,
    /// A child's parents: the couple's, or only one of them (another union).
    #[serde(default)]
    pub parentage: Parentage,
    /// Disabled person (art. 779 II of the CGI: extra €159,325 allowance).
    #[serde(default)]
    pub disabled: bool,
    /// Brother or sister meeting the art. 796-0 ter conditions (exempt on "Moi"'s death).
    #[serde(default)]
    pub sibling_exempt: bool,
    /// Father's or mother's side, for parents, grandparents, uncles, cousins…
    #[serde(default)]
    pub family_side: Option<FamilySide>,
    /// "Child of": the tracked parent of a grandchild, nephew, cousin… (whom they
    /// represent if that parent died first).
    #[serde(default)]
    pub parent_id: Option<i64>,
}

/// Whose child a person with the "enfant" relation is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Parentage {
    /// The couple's child (or the only parent's, without a spouse).
    #[default]
    #[serde(rename = "commun")]
    Both,
    /// "Moi"'s child from another union.
    #[serde(rename = "moi")]
    Me,
    /// The spouse's child from another union.
    #[serde(rename = "conjoint")]
    Spouse,
}

impl Parentage {
    pub fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Both => None,
            Self::Me => Some("moi"),
            Self::Spouse => Some("conjoint"),
        }
    }

    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("moi") => Self::Me,
            Some("conjoint") => Self::Spouse,
            _ => Self::Both,
        }
    }
}

impl Person {
    /// Is this person a child of `parent` ("Moi" or the spouse)? Step-children are not.
    pub fn is_child_of(&self, parent: &Person) -> bool {
        self.relation == Relation::Child
            && match (parent.relation, self.parentage) {
                (Relation::Me, Parentage::Both | Parentage::Me) => true,
                (Relation::Spouse, Parentage::Both | Parentage::Spouse) => true,
                _ => false,
            }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewPerson {
    pub name: String,
    pub relation: Relation,
    #[serde(default)]
    pub birth_date: Option<NaiveDate>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default = "yes")]
    pub in_household: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub death_date: Option<NaiveDate>,
    #[serde(default)]
    pub parentage: Parentage,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub sibling_exempt: bool,
    #[serde(default)]
    pub family_side: Option<FamilySide>,
    #[serde(default)]
    pub parent_id: Option<i64>,
}

fn yes() -> bool {
    true
}

impl Person {
    /// Age in completed years at a date.
    pub fn age_at(&self, date: NaiveDate) -> Option<u32> {
        date.years_since(self.birth_date?)
    }

    /// Still alive on this date (death on that very day: no).
    pub fn alive_at(&self, date: NaiveDate) -> bool {
        self.death_date.is_none_or(|d| date < d)
    }
}

/// Right held over an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    #[default]
    #[serde(rename = "pleine_propriete")]
    FullOwnership,
    #[serde(rename = "usufruit")]
    Usufruct,
    #[serde(rename = "nue_propriete")]
    BareOwnership,
}

impl Right {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullOwnership => "pleine_propriete",
            Self::Usufruct => "usufruit",
            Self::BareOwnership => "nue_propriete",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "usufruit" => Self::Usufruct,
            "nue_propriete" => Self::BareOwnership,
            _ => Self::FullOwnership,
        }
    }
}

/// Tax value of a life usufruct (art. 669-I of the CGI), as a fraction of full
/// ownership, based on the usufructuary's age in completed years.
pub fn usufruct_rate(age: u32) -> f64 {
    match age {
        0..=20 => 0.9,
        21..=30 => 0.8,
        31..=40 => 0.7,
        41..=50 => 0.6,
        51..=60 => 0.5,
        61..=70 => 0.4,
        71..=80 => 0.3,
        81..=90 => 0.2,
        _ => 0.1,
    }
}

/// Ages at which the usufruct value drops by one bracket (art. 669).
pub const USUFRUCT_STEPS: [u32; 8] = [21, 31, 41, 51, 61, 71, 81, 91];

/// Usufruct of an account at a date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UsufructState {
    /// Value of the still-living usufruct, as a fraction of full ownership.
    pub rate: f64,
    /// Share of the usufruct still held by living usufructuaries (0..1).
    pub alive_fraction: f64,
    /// Factor applied to each living usufructuary's share: 1, or more when a
    /// reversion clause gave them the share of a usufructuary who died.
    pub reverted: f64,
}

/// Account holder with their share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub person_id: i64,
    /// Share in basis points (10,000 = 100%).
    pub share_bp: u32,
    #[serde(default)]
    pub right: Right,
}

impl Owner {
    pub fn full(person_id: i64, share_bp: u32) -> Self {
        Self {
            person_id,
            share_bp,
            right: Right::FullOwnership,
        }
    }
}

/// What is being looked at: which people, which kinds of assets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    /// Selected people; empty = the whole household.
    #[serde(default)]
    pub persons: Vec<i64>,
    /// Selected asset families; empty = all.
    #[serde(default)]
    pub categories: Vec<Category>,
}

impl Scope {
    pub fn is_everything(&self) -> bool {
        self.persons.is_empty() && self.categories.is_empty()
    }

    /// IDs of the people actually selected.
    pub fn resolve_persons(&self, persons: &[Person]) -> Vec<i64> {
        if self.persons.is_empty() {
            persons
                .iter()
                .filter(|p| p.in_household)
                .map(|p| p.id)
                .collect()
        } else {
            self.persons.clone()
        }
    }

    pub fn includes_category(&self, c: Category) -> bool {
        self.categories.is_empty() || self.categories.contains(&c)
    }
}

/// Holders of each account. A missing account belongs 100% to "Moi" (me).
#[derive(Debug, Clone, Default)]
pub struct Ownership {
    pub owners: HashMap<i64, Vec<Owner>>,
    /// The "Moi" person, default holder.
    pub default_person: i64,
    /// Dismembered accounts with a usufruct reversion clause: when a
    /// usufructuary dies, the other usufructuaries take their usufruct.
    pub reversion: std::collections::HashSet<i64>,
    /// Earlier holders of an account, oldest first: each set held it until the date
    /// (exclusive), from the end of the previous one. Empty: today's holders always.
    pub periods: HashMap<i64, Vec<(NaiveDate, Vec<Owner>)>>,
}

impl Ownership {
    pub fn owners_of(&self, account_id: i64) -> Vec<Owner> {
        match self.owners.get(&account_id) {
            Some(o) if !o.is_empty() => o.clone(),
            _ => vec![Owner::full(self.default_person, FULL_SHARE)],
        }
    }

    /// Holders of an account at a date: an earlier set if it held it then.
    pub fn owners_at(&self, account_id: i64, date: NaiveDate) -> Vec<Owner> {
        self.periods
            .get(&account_id)
            .and_then(|p| p.iter().find(|(until, o)| date < *until && !o.is_empty()))
            .map_or_else(|| self.owners_of(account_id), |(_, o)| o.clone())
    }

    /// Usufruct value (0..1) on a dismembered account: average of the living
    /// usufructuaries' rates, weighted by their share. A usufructuary with no
    /// birth date counts as 50%.
    pub fn usufruct_rate_of(&self, account_id: i64, persons: &[Person], date: NaiveDate) -> f64 {
        self.usufruct_at(account_id, persons, date).rate
    }

    /// State of an account's usufruct at a date.
    pub fn usufruct_at(
        &self,
        account_id: i64,
        persons: &[Person],
        date: NaiveDate,
    ) -> UsufructState {
        let person = |id: i64| persons.iter().find(|p| p.id == id);
        let usufruct: Vec<Owner> = self
            .owners_at(account_id, date)
            .into_iter()
            .filter(|o| o.right == Right::Usufruct)
            .collect();
        let total: u32 = usufruct.iter().map(|o| o.share_bp).sum();
        let alive: Vec<&Owner> = usufruct
            .iter()
            .filter(|o| person(o.person_id).is_none_or(|p| p.alive_at(date)))
            .collect();
        let alive_bp: u32 = alive.iter().map(|o| o.share_bp).sum();
        if total == 0 {
            return UsufructState {
                rate: 0.5,
                alive_fraction: 1.0,
                reverted: 1.0,
            };
        }
        if alive_bp == 0 {
            return UsufructState {
                rate: 0.0,
                alive_fraction: 0.0,
                reverted: 1.0,
            };
        }
        let rate = |id: i64| {
            person(id)
                .and_then(|p| p.age_at(date))
                .map_or(0.5, usufruct_rate)
        };
        UsufructState {
            rate: alive
                .iter()
                .map(|o| rate(o.person_id) * f64::from(o.share_bp))
                .sum::<f64>()
                / f64::from(alive_bp),
            // Reversion clause: the living usufructuaries take the dead's usufruct
            // (art. 1133 doesn't apply: the bare owners don't recover it yet).
            alive_fraction: if self.reversion.contains(&account_id) {
                1.0
            } else {
                f64::from(alive_bp) / f64::from(total)
            },
            reverted: if self.reversion.contains(&account_id) {
                f64::from(total) / f64::from(alive_bp)
            } else {
                1.0
            },
        }
    }

    /// Economic share (0..1) of each holder of an account.
    ///
    /// When a usufructuary dies, their usufruct ends and merges with the bare
    /// ownership (art. 617 of the Civil Code): the bare owners become full owners
    /// of that share, duty-free (art. 1133 of the CGI). With a reversion clause,
    /// the other usufructuaries take it instead, until the last one dies.
    pub fn economic_shares(
        &self,
        account_id: i64,
        persons: &[Person],
        date: NaiveDate,
    ) -> Vec<(i64, f64)> {
        let owners = self.owners_at(account_id, date);
        let dismembered = owners.iter().any(|o| o.right != Right::FullOwnership);
        let us = if dismembered {
            self.usufruct_at(account_id, persons, date)
        } else {
            UsufructState {
                rate: 0.0,
                alive_fraction: 0.0,
                reverted: 1.0,
            }
        };
        let alive = |id: i64| {
            persons
                .iter()
                .find(|p| p.id == id)
                .is_none_or(|p| p.alive_at(date))
        };
        let mut out: Vec<(i64, f64)> = Vec::new();
        for o in owners {
            let factor = match o.right {
                Right::FullOwnership => 1.0,
                Right::Usufruct if alive(o.person_id) => us.rate * us.reverted,
                Right::Usufruct => 0.0,
                Right::BareOwnership => 1.0 - us.rate * us.alive_fraction,
            };
            let share = f64::from(o.share_bp) / f64::from(FULL_SHARE) * factor;
            match out.iter_mut().find(|(p, _)| *p == o.person_id) {
                Some(e) => e.1 += share,
                None => out.push((o.person_id, share)),
            }
        }
        out
    }

    /// Dates on which the economic share of a dismembered account changes: a
    /// usufructuary moving into a new bracket of the scale (21, 31… 91 years old)
    /// and deaths. Empty for a non-dismembered account.
    pub fn share_changes(&self, account_id: i64, persons: &[Person]) -> Vec<NaiveDate> {
        let earlier = self.periods.get(&account_id);
        let all: Vec<Owner> = earlier
            .into_iter()
            .flatten()
            .flat_map(|(_, o)| o.iter().copied())
            .chain(self.owners_of(account_id))
            .collect();
        let mut dates: Vec<NaiveDate> = all
            .iter()
            .filter(|o| o.right == Right::Usufruct)
            .filter_map(|o| persons.iter().find(|p| p.id == o.person_id))
            .flat_map(|p| {
                let birthdays = p.birth_date.into_iter().flat_map(|b| {
                    USUFRUCT_STEPS
                        .iter()
                        .filter_map(move |&age| b.checked_add_months(chrono::Months::new(12 * age)))
                });
                birthdays
                    .chain(p.death_date)
                    .filter(|d| p.death_date.is_none_or(|death| *d <= death))
                    .collect::<Vec<_>>()
            })
            .chain(earlier.into_iter().flatten().map(|(until, _)| *until))
            .collect();
        dates.sort_unstable();
        dates.dedup();
        dates
    }

    /// Economic share (0..1) of an account that goes to the given people.
    pub fn share_of(
        &self,
        account_id: i64,
        selected: &[i64],
        persons: &[Person],
        date: NaiveDate,
    ) -> f64 {
        self.economic_shares(account_id, persons, date)
            .iter()
            .filter(|(p, _)| selected.contains(p))
            .map(|(_, s)| s)
            .sum::<f64>()
            .min(1.0)
    }

    /// Share (0..1) of an account these people declare for the IFI: a usufructuary
    /// declares the full-ownership value and the bare owner nothing (art. 968 of the
    /// CGI; service-public F563). `split`: legal usufruct of a surviving spouse, where
    /// each declares their part of the art. 669 scale.
    pub fn ifi_share_of(
        &self,
        account_id: i64,
        selected: &[i64],
        persons: &[Person],
        date: NaiveDate,
        split: bool,
    ) -> f64 {
        if split {
            return self.share_of(account_id, selected, persons, date);
        }
        let us = self.usufruct_at(account_id, persons, date);
        let alive = |id: i64| {
            persons
                .iter()
                .find(|p| p.id == id)
                .is_none_or(|p| p.alive_at(date))
        };
        self.owners_at(account_id, date)
            .iter()
            .filter(|o| selected.contains(&o.person_id))
            .map(|o| {
                f64::from(o.share_bp) / f64::from(FULL_SHARE)
                    * match o.right {
                        Right::FullOwnership => 1.0,
                        Right::Usufruct if alive(o.person_id) => us.reverted,
                        Right::Usufruct => 0.0,
                        Right::BareOwnership => 1.0 - us.alive_fraction,
                    }
            })
            .sum::<f64>()
            .min(1.0)
    }

    /// Weight of each account in the scope (0..1) at a date. An excluded account is 0.
    pub fn weights_at(
        &self,
        accounts: &[Account],
        persons: &[Person],
        scope: &Scope,
        date: NaiveDate,
    ) -> HashMap<i64, f64> {
        let selected = scope.resolve_persons(persons);
        accounts
            .iter()
            .map(|a| {
                let w = if scope.includes_category(a.kind.category()) {
                    self.share_of(a.id, &selected, persons, date)
                } else {
                    0.0
                };
                (a.id, w)
            })
            .collect()
    }
}

/// Usufructuary of a dismembered account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usufructuary {
    pub person_id: i64,
    pub share_bp: u32,
    /// Age in completed years at the calculation date (absent without a birth date).
    pub age: Option<u32>,
    pub death_date: Option<NaiveDate>,
}

/// Next change in the value of the bare ownership.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BareStep {
    pub date: NaiveDate,
    pub person_id: i64,
    /// Age reached on that day, or absent for a death.
    pub age: Option<u32>,
    /// Bare ownership value (fraction of full ownership) from this date on.
    pub bare_rate: f64,
}

/// Where an account's dismemberment stands, and what will change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dismemberment {
    pub as_of: NaiveDate,
    pub usufructuaries: Vec<Usufructuary>,
    /// Value of the still-living usufruct, as a fraction of full ownership.
    pub usufruct_rate: f64,
    /// Bare ownership value, as a fraction of full ownership.
    pub bare_rate: f64,
    /// All the usufruct has ended (death): the bare owners are full owners.
    pub ended_on: Option<NaiveDate>,
    /// A usufructuary with no birth date: usufruct counted at 50%.
    pub missing_birth_date: bool,
    /// Upcoming changes (scale brackets), nearest first.
    pub next_steps: Vec<BareStep>,
    /// Economic share of each holder today (0..1 of the whole account).
    pub shares: Vec<(i64, f64)>,
}

impl Ownership {
    /// Dismemberment of an account at a date; `None` if it isn't dismembered.
    pub fn dismemberment(
        &self,
        account_id: i64,
        persons: &[Person],
        date: NaiveDate,
    ) -> Option<Dismemberment> {
        let owners = self.owners_of(account_id);
        if owners.iter().all(|o| o.right == Right::FullOwnership) {
            return None;
        }
        let person = |id: i64| persons.iter().find(|p| p.id == id);
        let usufructuaries: Vec<Usufructuary> = owners
            .iter()
            .filter(|o| o.right == Right::Usufruct)
            .map(|o| {
                let p = person(o.person_id);
                Usufructuary {
                    person_id: o.person_id,
                    share_bp: o.share_bp,
                    age: p.and_then(|p| p.age_at(date.min(p.death_date.unwrap_or(date)))),
                    death_date: p.and_then(|p| p.death_date),
                }
            })
            .collect();
        let state = self.usufruct_at(account_id, persons, date);
        let bare = |st: UsufructState| 1.0 - st.rate * st.alive_fraction;
        let ended_on = (!usufructuaries.is_empty() && state.alive_fraction == 0.0)
            .then(|| usufructuaries.iter().filter_map(|u| u.death_date).max())
            .flatten();
        let next_steps = self
            .share_changes(account_id, persons)
            .into_iter()
            .filter(|d| *d > date)
            .flat_map(|d| {
                usufructuaries
                    .iter()
                    .filter_map(|u| {
                        let p = person(u.person_id)?;
                        let is_birthday = p.birth_date.is_some_and(|b| {
                            USUFRUCT_STEPS.iter().any(|&a| {
                                b.checked_add_months(chrono::Months::new(12 * a)) == Some(d)
                            })
                        });
                        if p.death_date == Some(d) {
                            Some((u.person_id, None))
                        } else if is_birthday && p.alive_at(d) {
                            Some((u.person_id, p.age_at(d)))
                        } else {
                            None
                        }
                    })
                    .map(|(person_id, age)| BareStep {
                        date: d,
                        person_id,
                        age,
                        bare_rate: bare(self.usufruct_at(account_id, persons, d)),
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        Some(Dismemberment {
            as_of: date,
            missing_birth_date: usufructuaries
                .iter()
                .any(|u| u.age.is_none() && u.death_date.is_none_or(|dd| date < dd)),
            usufructuaries,
            usufruct_rate: state.rate,
            bare_rate: bare(state),
            ended_on,
            next_steps,
            shares: self.economic_shares(account_id, persons, date),
        })
    }
}

/// Future evolution of a dismembered account's share, for projections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareOutlook {
    /// Share of the selected people at each anniversary (index 0 = today),
    /// usufructuaries assumed alive: only the scale brackets matter.
    pub by_year: Vec<f64>,
    /// Share once all the usufruct has ended.
    pub after_reunion: f64,
    /// Today's age of the youngest living usufructuary (the usufruct ends on their death).
    pub usufructuary_age: Option<f64>,
}

impl Ownership {
    /// Future share of the `selected` people in an account whose usufruct is still
    /// running; `None` otherwise.
    pub fn share_outlook(
        &self,
        account_id: i64,
        selected: &[i64],
        persons: &[Person],
        today: NaiveDate,
        years: u32,
    ) -> Option<ShareOutlook> {
        let usufructuaries: Vec<&Person> = self
            .owners_of(account_id)
            .iter()
            .filter(|o| o.right == Right::Usufruct)
            .filter_map(|o| persons.iter().find(|p| p.id == o.person_id))
            .filter(|p| p.alive_at(today))
            .collect();
        if usufructuaries.is_empty() {
            return None;
        }
        // Deaths in the future are unknown: only birth dates matter.
        let alive: Vec<Person> = persons
            .iter()
            .map(|p| {
                if p.alive_at(today) {
                    Person {
                        death_date: None,
                        ..p.clone()
                    }
                } else {
                    p.clone()
                }
            })
            .collect();
        let by_year = (0..=years)
            .map(|y| {
                let d = today
                    .checked_add_months(chrono::Months::new(12 * y))
                    .unwrap_or(today);
                self.share_of(account_id, selected, &alive, d)
            })
            .collect();
        let reunited: Vec<Person> = alive
            .iter()
            .map(|p| {
                let is_us = usufructuaries.iter().any(|u| u.id == p.id);
                Person {
                    death_date: if is_us { Some(today) } else { p.death_date },
                    ..p.clone()
                }
            })
            .collect();
        let usufructuary_age = usufructuaries
            .iter()
            .filter_map(|p| p.birth_date)
            .map(|b| (today - b).num_days() as f64 / 365.25)
            .reduce(f64::min);
        Some(ShareOutlook {
            by_year,
            after_reunion: self.share_of(account_id, selected, &reunited, today),
            usufructuary_age,
        })
    }
}

/// Checks a list of holders: at least one, no duplicates, total ≤ 100%.
pub fn validate_owners(owners: &[Owner]) -> crate::Result<()> {
    let invalid = |m: &str| Err(crate::Error::Invalid(m.into()));
    if owners.is_empty() {
        return invalid("un compte doit avoir au moins un titulaire");
    }
    if owners.iter().any(|o| o.share_bp == 0) {
        return invalid("chaque titulaire doit avoir une quote-part positive");
    }
    let sum = |r: Right| -> u32 {
        owners
            .iter()
            .filter(|o| o.right == r)
            .map(|o| o.share_bp)
            .sum()
    };
    let (pp, us, np) = (
        sum(Right::FullOwnership),
        sum(Right::Usufruct),
        sum(Right::BareOwnership),
    );
    if pp + us > FULL_SHARE || pp + np > FULL_SHARE {
        return invalid("le total des quote-parts dépasse 100 %");
    }
    let mut ids: Vec<(i64, Right)> = owners.iter().map(|o| (o.person_id, o.right)).collect();
    ids.sort_unstable_by_key(|(p, r)| (*p, r.as_str()));
    ids.dedup();
    if ids.len() != owners.len() {
        return invalid("une personne apparaît deux fois parmi les titulaires");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AccountKind;

    fn person(id: i64, relation: Relation, in_household: bool) -> Person {
        Person {
            id,
            name: format!("p{id}"),
            relation,
            birth_date: None,
            color: None,
            in_household,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        }
    }

    fn acc(id: i64, kind: AccountKind) -> Account {
        Account {
            id,
            name: String::new(),
            institution: String::new(),
            kind,
            currency: "EUR".into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        }
    }

    #[test]
    fn weights_follow_people_and_categories() {
        let persons = [
            person(1, Relation::Me, true),
            person(2, Relation::Spouse, true),
            person(3, Relation::Child, true),
            person(4, Relation::Other, false), // brother, outside the household
        ];
        let accounts = [
            acc(10, AccountKind::Pea),           // mine (no recorded holder)
            acc(11, AccountKind::CurrentAccount), // joint 50/50 with spouse
            acc(12, AccountKind::LivretA),       // the child's livret
            acc(13, AccountKind::RealEstate),    // 50% me, 50% brother
        ];
        let o = Owner::full;
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([
                (11, vec![o(1, 5_000), o(2, 5_000)]),
                (12, vec![o(3, 10_000)]),
                (13, vec![o(1, 5_000), o(4, 5_000)]),
            ]),
        };

        let t = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let household = ownership.weights_at(&accounts, &persons, &Scope::default(), t);
        assert_eq!(household[&10], 1.0);
        assert_eq!(household[&11], 1.0);
        assert_eq!(household[&12], 1.0);
        assert_eq!(household[&13], 0.5); // the brother's share is not in the household

        let mine = ownership.weights_at(
            &accounts,
            &persons,
            &Scope {
                persons: vec![1],
                categories: vec![],
            },
            t,
        );
        assert_eq!(
            (mine[&10], mine[&11], mine[&12], mine[&13]),
            (1.0, 0.5, 0.0, 0.5)
        );

        let child_and_me_savings = ownership.weights_at(
            &accounts,
            &persons,
            &Scope {
                persons: vec![1, 3],
                categories: vec![Category::RegulatedSavings],
            },
            t,
        );
        assert_eq!(
            (
                child_and_me_savings[&10],
                child_and_me_savings[&12],
                child_and_me_savings[&13]
            ),
            (0.0, 1.0, 0.0)
        );
    }

    #[test]
    fn owners_validation() {
        let o = Owner::full;
        assert!(validate_owners(&[o(1, 10_000)]).is_ok());
        assert!(validate_owners(&[o(1, 3_000)]).is_ok()); // rest belongs to a third party
        assert!(validate_owners(&[]).is_err());
        assert!(validate_owners(&[o(1, 6_000), o(2, 6_000)]).is_err());
        assert!(validate_owners(&[o(1, 5_000), o(1, 5_000)]).is_err());
        assert!(validate_owners(&[o(1, 0)]).is_err());
        // dismemberment: usufruct 100% + bare ownership 2 × 50%
        let d = |p, s, right| Owner {
            person_id: p,
            share_bp: s,
            right,
        };
        assert!(
            validate_owners(&[
                d(1, 10_000, Right::Usufruct),
                d(2, 5_000, Right::BareOwnership),
                d(3, 5_000, Right::BareOwnership)
            ])
            .is_ok()
        );
        assert!(
            validate_owners(&[
                d(1, 10_000, Right::Usufruct),
                d(2, 10_000, Right::FullOwnership)
            ])
            .is_err()
        );
        assert!(
            validate_owners(&[
                d(1, 10_000, Right::Usufruct),
                d(1, 10_000, Right::BareOwnership)
            ])
            .is_ok()
        );
    }

    #[test]
    fn usufruct_scale_669() {
        assert_eq!(usufruct_rate(20), 0.9);
        assert_eq!(usufruct_rate(21), 0.8);
        assert_eq!(usufruct_rate(60), 0.5);
        assert_eq!(usufruct_rate(61), 0.4);
        assert_eq!(usufruct_rate(91), 0.1);
    }

    #[test]
    fn donation_partage_with_reserved_usufruct() {
        // Me (born in 1965, 61 years old) keeps the usufruct, my two children have the bare ownership.
        let mut me = person(1, Relation::Me, true);
        me.birth_date = NaiveDate::from_ymd_opt(1965, 6, 1);
        let persons = [
            me,
            person(2, Relation::Child, true),
            person(3, Relation::Child, true),
        ];
        let d = |p, s, right| Owner {
            person_id: p,
            share_bp: s,
            right,
        };
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([(
                7,
                vec![
                    d(1, 10_000, Right::Usufruct),
                    d(2, 5_000, Right::BareOwnership),
                    d(3, 5_000, Right::BareOwnership),
                ],
            )]),
        };
        let t = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let eco = ownership.economic_shares(7, &persons, t);
        assert!((eco[0].1 - 0.4).abs() < 1e-9); // usufruct at 61: 40%
        assert!((eco[1].1 - 0.3).abs() < 1e-9); // 50% of 60%
        assert!((ownership.share_of(7, &[1, 2, 3], &persons, t) - 1.0).abs() < 1e-9);
        // at 71, the usufruct is only worth 30%
        let later = NaiveDate::from_ymd_opt(2036, 12, 3).unwrap();
        assert!((ownership.share_of(7, &[1], &persons, later) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn bare_ownership_received_from_father_then_reunited_at_death() {
        // Dad (born on 10/03/1958) keeps the usufruct, Robin and his brother each have 50% of the bare ownership.
        let mut father = person(4, Relation::Parent, false);
        father.birth_date = NaiveDate::from_ymd_opt(1958, 3, 10);
        let persons = [
            person(1, Relation::Me, true),
            person(5, Relation::Sibling, false),
            father.clone(),
        ];
        let d = |p, s, right| Owner {
            person_id: p,
            share_bp: s,
            right,
        };
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([(
                9,
                vec![
                    d(4, 10_000, Right::Usufruct),
                    d(1, 5_000, Right::BareOwnership),
                    d(5, 5_000, Right::BareOwnership),
                ],
            )]),
        };
        let t = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        // 68 years old: usufruct 40%, Robin's share is worth 50% × 60% = 30%
        assert!((ownership.share_of(9, &[1], &persons, t) - 0.3).abs() < 1e-9);
        let dm = ownership.dismemberment(9, &persons, t).unwrap();
        assert!((dm.bare_rate - 0.6).abs() < 1e-9);
        assert_eq!(dm.ended_on, None);
        assert_eq!(dm.usufructuaries[0].age, Some(68));
        // next steps: 71 on 10/03/2029 (70%), 81, 91
        assert_eq!(
            dm.next_steps[0].date,
            NaiveDate::from_ymd_opt(2029, 3, 10).unwrap()
        );
        assert_eq!(dm.next_steps[0].age, Some(71));
        assert!((dm.next_steps[0].bare_rate - 0.7).abs() < 1e-9);
        assert_eq!(dm.next_steps.len(), 3);

        // death on 01/06/2035: the usufruct ends, Robin has 50% in full ownership
        let mut dead = father;
        dead.death_date = NaiveDate::from_ymd_opt(2035, 6, 1);
        let persons = [
            person(1, Relation::Me, true),
            person(5, Relation::Sibling, false),
            dead,
        ];
        let before = NaiveDate::from_ymd_opt(2035, 5, 31).unwrap();
        let after = NaiveDate::from_ymd_opt(2035, 6, 1).unwrap();
        assert!((ownership.share_of(9, &[1], &persons, before) - 0.35).abs() < 1e-9);
        assert!((ownership.share_of(9, &[1], &persons, after) - 0.5).abs() < 1e-9);
        assert_eq!(ownership.share_of(9, &[4], &persons, after), 0.0);
        let dm = ownership.dismemberment(9, &persons, after).unwrap();
        assert_eq!(dm.ended_on, NaiveDate::from_ymd_opt(2035, 6, 1));
        assert!((dm.bare_rate - 1.0).abs() < 1e-9);
        assert!(dm.next_steps.is_empty());
        let dm = ownership.dismemberment(9, &persons, t).unwrap();
        // 71 years old (2029), 81 (2039: after the death, ignored), then the death
        assert_eq!(dm.next_steps.len(), 2);
        assert_eq!(dm.next_steps[1].age, None);
        assert!((dm.next_steps[1].bare_rate - 1.0).abs() < 1e-9);
    }

    #[test]
    fn one_of_two_usufructuaries_dies_without_reversion() {
        let mut a = person(1, Relation::Me, true);
        a.birth_date = NaiveDate::from_ymd_opt(1960, 1, 1);
        let mut b = person(2, Relation::Spouse, true);
        b.birth_date = NaiveDate::from_ymd_opt(1960, 1, 1);
        b.death_date = NaiveDate::from_ymd_opt(2025, 1, 1);
        let persons = [a, b, person(3, Relation::Child, true)];
        let d = |p, s, right| Owner {
            person_id: p,
            share_bp: s,
            right,
        };
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([(
                1,
                vec![
                    d(1, 5_000, Right::Usufruct),
                    d(2, 5_000, Right::Usufruct),
                    d(3, 10_000, Right::BareOwnership),
                ],
            )]),
        };
        let t = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        // 66 years old: usufruct 40%; half of the usufruct has ended → child: 1 − 0.4 × 0.5 = 80%
        let eco = ownership.economic_shares(1, &persons, t);
        assert!((eco.iter().find(|e| e.0 == 3).unwrap().1 - 0.8).abs() < 1e-9);
        assert!((eco.iter().find(|e| e.0 == 1).unwrap().1 - 0.2).abs() < 1e-9);
        assert_eq!(eco.iter().find(|e| e.0 == 2).unwrap().1, 0.0);
        // reversion clause: the surviving usufructuary keeps the whole usufruct, the
        // child recovers nothing until the second death
        let mut ownership = ownership;
        ownership.reversion.insert(1);
        let eco = ownership.economic_shares(1, &persons, t);
        assert!((eco.iter().find(|e| e.0 == 3).unwrap().1 - 0.6).abs() < 1e-9);
        assert!((eco.iter().find(|e| e.0 == 1).unwrap().1 - 0.4).abs() < 1e-9);
        let sum: f64 = eco.iter().map(|e| e.1).sum();
        assert!((sum - 1.0).abs() < 1e-9);
    }

    #[test]
    fn share_outlook_for_projections() {
        let mut father = person(4, Relation::Parent, false);
        father.birth_date = NaiveDate::from_ymd_opt(1958, 3, 10);
        let persons = [
            person(1, Relation::Me, true),
            person(5, Relation::Sibling, false),
            father,
        ];
        let d = |p, s, right| Owner {
            person_id: p,
            share_bp: s,
            right,
        };
        let ownership = Ownership {
            reversion: Default::default(),
            periods: Default::default(),
            default_person: 1,
            owners: HashMap::from([(
                9,
                vec![
                    d(4, 10_000, Right::Usufruct),
                    d(1, 5_000, Right::BareOwnership),
                    d(5, 5_000, Right::BareOwnership),
                ],
            )]),
        };
        let t = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let o = ownership.share_outlook(9, &[1], &persons, t, 25).unwrap();
        assert!((o.by_year[0] - 0.30).abs() < 1e-9);
        assert!((o.by_year[3] - 0.35).abs() < 1e-9); // 2029: 71 years old
        assert!((o.by_year[13] - 0.40).abs() < 1e-9); // 2039: 81 years old
        assert!((o.after_reunion - 0.5).abs() < 1e-9);
        assert!((o.usufructuary_age.unwrap() - 68.7).abs() < 0.1);
        assert!(ownership.share_outlook(42, &[1], &persons, t, 5).is_none());
    }

    #[test]
    fn ifi_falls_on_the_usufructuary() {
        let mut parent = person(1, Relation::Me, true);
        parent.birth_date = NaiveDate::from_ymd_opt(1952, 6, 1); // 74: usufruct 30 %
        let child = person(2, Relation::Child, true);
        let mut persons = [parent, child];
        let o = |id, right| Owner {
            person_id: id,
            share_bp: 10_000,
            right,
        };
        let ownership = Ownership {
            default_person: 1,
            owners: HashMap::from([(7, vec![o(1, Right::Usufruct), o(2, Right::BareOwnership)])]),
            ..Default::default()
        };
        let t = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let share = |persons: &[Person], id, split| ownership.ifi_share_of(7, &[id], persons, t, split);
        // €2,000,000 house: declared in full by the usufructuary, nothing for the child
        assert_eq!(share(&persons, 1, false), 1.0);
        assert_eq!(share(&persons, 2, false), 0.0);
        assert_eq!(crate::finance::ifi_duty(2_000_000_00), 7_400_00);
        assert_eq!(crate::finance::ifi_duty(1_000_000_00), 0);
        // legal usufruct of the surviving spouse: split on the art. 669 scale
        assert!((share(&persons, 1, true) - 0.3).abs() < 1e-9);
        assert!((share(&persons, 2, true) - 0.7).abs() < 1e-9);
        // the usufruct has ended: the child owns, and declares, everything
        persons[0].death_date = NaiveDate::from_ymd_opt(2026, 1, 1);
        assert_eq!(share(&persons, 2, false), 1.0);
    }
}
