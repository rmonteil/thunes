//! Who inherits, and what (civil law, without a will unless a provision is recorded).
//!
//! Rules checked on service-public.gouv.fr on 11/12/2026:
//! - F1270 (deceased with children): a married spouse chooses between the usufruct of
//!   the whole estate and a quarter in full ownership when all children are common
//!   (usufruct by default if they do not choose); PACS partner and cohabiting partner
//!   inherit nothing without a will. Children's reserve: 1/2 (1 child), 2/3 (2),
//!   3/4 (3 or more): the disposable quota is the rest.
//! - F1632 (no children): married spouse 1/2 with both parents alive, 3/4 with one,
//!   everything otherwise; unmarried deceased: parents 1/4 each, siblings the rest.
//! - F2767 (gift to the last survivor): disposable quota in full ownership, or 1/4
//!   in full ownership + 3/4 in usufruct, or the usufruct of everything; without
//!   children, the whole estate.
//!
//! - F2529 (16/06/2026): four orders of heirs, each excluding the next: descendants;
//!   parents with brothers and sisters and their descendants; other ascendants;
//!   ordinary collaterals (uncles, aunts, cousins). Without parents, siblings or their
//!   descendants, the ascendants inherit, half for each side of the family (a parent
//!   alone: half, the other half to the ascendants of the other side, art. 738-1); a
//!   side without ascendants leaves everything to the other. Uncles, aunts and cousins
//!   come only when no ascendant is alive, again half for each side, the closest
//!   degree first. Collaterals beyond the 6th degree do not inherit (art. 745
//!   of the Civil Code).
//! - Representation (art. 751 to 755): the descendants of a child, or of a brother or
//!   sister, who died first take their part, shared per branch.
//!
//! - Renouncing (F35794): an heir who renounces is represented by their descendants,
//!   like one who died first ([`with_predeceased`]).
//!
//! Simplifications, said in the interface: no right of return of the parents, brothers
//! and sisters, the
//! PACS or cohabiting partner's will gives them the disposable quota, a relative
//! whose side is not said is put on the side that has nobody else; when Thunes cannot
//! tell who takes a part (the other side of the family is not tracked), the estate
//! is marked incomplete.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::life_insurance::Union;
use crate::people::{FamilySide, Parentage, Person, Relation, usufruct_rate};

/// What the surviving spouse takes in the estate of the first to die.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpouseOption {
    /// A quarter in full ownership (the only legal option with non-common children).
    #[serde(rename = "quart")]
    Quarter,
    /// The usufruct of the whole estate (legal default when the spouse does not choose).
    #[serde(rename = "usufruit")]
    Usufruct,
    /// Gift to the last survivor: the disposable quota in full ownership.
    #[serde(rename = "quotite")]
    DisposableQuota,
    /// Gift to the last survivor: 1/4 in full ownership and 3/4 in usufruct.
    #[serde(rename = "quart_usufruit")]
    QuarterAndUsufruct,
}

impl SpouseOption {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quarter => "quart",
            Self::Usufruct => "usufruit",
            Self::DisposableQuota => "quotite",
            Self::QuarterAndUsufruct => "quart_usufruit",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "quart" => Self::Quarter,
            "usufruit" => Self::Usufruct,
            "quotite" => Self::DisposableQuota,
            "quart_usufruit" => Self::QuarterAndUsufruct,
            _ => return None,
        })
    }
}

/// What the household said about the couple.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CoupleSetup {
    /// `None`: not specified (assumed married under the legal regime, with a reminder).
    pub union: Option<Union>,
    /// Married: gift to the last survivor; PACS or cohabiting: a will in favour of the
    /// other. Assumed reciprocal.
    pub provision: bool,
    /// The spouse's choice to simulate; `None`: the legal default.
    pub option: Option<SpouseOption>,
}

impl CoupleSetup {
    pub fn married(&self) -> bool {
        self.union.is_none_or(Union::married)
    }
}

/// One heir's share of the estate, by right (fractions of the whole estate).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeirShare {
    pub person_id: i64,
    /// Full ownership.
    pub full: f64,
    /// Usufruct (surviving spouse).
    pub usufruct: f64,
    /// Bare ownership (children, when the spouse takes a usufruct).
    pub bare: f64,
    /// Taxable value as a fraction of the estate: usufruct and bare ownership valued
    /// with the art. 669 scale at the spouse's age.
    pub value: f64,
    /// Grandchild (or nephew…) inheriting in place of a predeceased child (or brother
    /// or sister): that person's id and the number of people sharing their part.
    pub represents: Option<(i64, u32)>,
    /// Fraction of the represented person's part (and allowance) this heir takes.
    #[serde(default)]
    pub represents_share: f64,
}

/// The legal devolution of one person's estate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Devolution {
    pub heirs: Vec<HeirShare>,
    /// False when relatives Thunes does not track may also inherit.
    pub complete: bool,
    /// Options open to the surviving spouse (empty: nothing to choose).
    pub options: Vec<SpouseOption>,
    /// The option applied.
    pub option: Option<SpouseOption>,
    /// The surviving spouse or partner, if any.
    pub partner_id: Option<i64>,
    /// Art. 669 usufruct rate at the spouse's age (when a usufruct is involved).
    pub usufruct_rate: Option<f64>,
    /// A child of the deceased is not the surviving spouse's: the spouse only has the
    /// quarter in full ownership (without a gift to the last survivor), and that child
    /// can challenge an advantage given by the marriage contract.
    pub step_children: bool,
}

/// Reserve-free share for a number of children (art. 913 of the Civil Code).
pub fn disposable_quota(children: usize) -> f64 {
    match children {
        0 => 1.0,
        1 => 0.5,
        2 => 1.0 / 3.0,
        _ => 0.25,
    }
}

/// Usufruct value at an age, 50 % if the age is unknown (same rule as ownership weights).
fn rate_for(p: &Person, date: NaiveDate) -> f64 {
    p.age_at(date).map_or(0.5, usufruct_rate)
}

/// Devolution of `deceased`'s estate among the tracked people alive at `date`.
/// Only "Moi" and the spouse are covered (the others' families are not tracked).
pub fn devolution(
    deceased: &Person,
    persons: &[Person],
    setup: &CoupleSetup,
    date: NaiveDate,
) -> Devolution {
    let empty = Devolution {
        heirs: vec![],
        complete: false,
        options: vec![],
        option: None,
        partner_id: None,
        usufruct_rate: None,
        step_children: false,
    };
    if !matches!(deceased.relation, Relation::Me | Relation::Spouse) {
        return empty;
    }
    let alive = |p: &&Person| !p.archived && p.alive_at(date) && p.id != deceased.id;
    let with = |r: Relation| -> Vec<&Person> {
        persons
            .iter()
            .filter(alive)
            .filter(|p| p.relation == r)
            .collect()
    };
    let kids: Vec<&Person> = with(Relation::Child)
        .into_iter()
        .filter(|k| k.is_child_of(deceased))
        .collect();
    // Representation: the deceased's predeceased children are represented by their
    // descendants ("child of" links; grandchildren without a link are shared out
    // between the predeceased children that have none).
    let dead = |r: Relation, keep: &dyn Fn(&Person) -> bool| -> Vec<&Person> {
        persons
            .iter()
            .filter(|p| p.relation == r && !p.archived && !p.alive_at(date) && p.id != deceased.id)
            .filter(|p| keep(p))
            .collect()
    };
    let dead_kids = dead(Relation::Child, &|p| p.is_child_of(deceased));
    let strands = represented(&dead_kids, &with(Relation::Grandchild), persons, date);
    let partner_relation = if deceased.relation == Relation::Me {
        Relation::Spouse
    } else {
        Relation::Me
    };
    let partner = persons
        .iter()
        .filter(alive)
        .find(|p| p.relation == partner_relation);
    // Parents and siblings are tracked relative to "Moi" only.
    let (parents, siblings) = if deceased.relation == Relation::Me {
        (with(Relation::Parent), with(Relation::Sibling))
    } else {
        (vec![], vec![])
    };
    let married = partner.is_some() && setup.married();
    let mut out = Devolution {
        partner_id: partner.map(|p| p.id),
        ..empty
    };
    let share = |id: i64, full: f64| HeirShare {
        person_id: id,
        full,
        usufruct: 0.0,
        bare: 0.0,
        value: full,
        represents: None,
        represents_share: 0.0,
    };

    let branches = kids.len() + strands.len();
    if branches > 0 {
        out.complete = true;
        let n = branches as f64;
        out.step_children = married && kids.iter().any(|k| k.parentage != Parentage::Both);
        // each child's share, then the grandchildren representing a predeceased child
        let children = |out: &mut Devolution, full: f64, bare: f64, u: f64| {
            out.heirs.extend(kids.iter().map(|k| HeirShare {
                person_id: k.id,
                full,
                usufruct: 0.0,
                bare,
                value: full + bare * (1.0 - u),
                represents: None,
                represents_share: 0.0,
            }));
            for (child, reps) in &strands {
                out.heirs.extend(reps.iter().map(|(g, f)| HeirShare {
                    person_id: g.id,
                    full: full * f,
                    usufruct: 0.0,
                    bare: bare * f,
                    value: (full + bare * (1.0 - u)) * f,
                    represents: Some((*child, reps.len() as u32)),
                    represents_share: *f,
                }));
            }
        };
        if married {
            out.options = if setup.provision {
                vec![
                    SpouseOption::Usufruct,
                    SpouseOption::QuarterAndUsufruct,
                    SpouseOption::DisposableQuota,
                ]
            } else if out.step_children {
                // a child from another union: the quarter only (art. 757)
                vec![SpouseOption::Quarter]
            } else {
                vec![SpouseOption::Usufruct, SpouseOption::Quarter]
            };
            let option = setup
                .option
                .filter(|o| out.options.contains(o))
                .unwrap_or(out.options[0]);
            out.option = Some(option);
            let sp = partner.expect("married implies a partner");
            let u = rate_for(sp, date);
            // (spouse full, spouse usufruct): children get the rest in full ownership,
            // and the bare ownership of what the spouse holds in usufruct.
            let (full, usufruct) = match option {
                SpouseOption::Quarter => (0.25, 0.0),
                SpouseOption::Usufruct => (0.0, 1.0),
                SpouseOption::DisposableQuota => (disposable_quota(branches), 0.0),
                SpouseOption::QuarterAndUsufruct => (0.25, 0.75),
            };
            if usufruct > 0.0 {
                out.usufruct_rate = Some(u);
            }
            out.heirs.push(HeirShare {
                person_id: sp.id,
                full,
                usufruct,
                bare: 0.0,
                value: full + usufruct * u,
                represents: None,
                represents_share: 0.0,
            });
            children(&mut out, (1.0 - full - usufruct).max(0.0) / n, usufruct / n, u);
        } else {
            // PACS or cohabiting partner named in a will: the disposable quota.
            let quota = match partner {
                Some(p) if setup.provision => {
                    let q = disposable_quota(branches);
                    out.heirs.push(share(p.id, q));
                    q
                }
                _ => 0.0,
            };
            children(&mut out, (1.0 - quota) / n, 0.0, 0.0);
        }
        return out;
    }

    // No children.
    let p = parents.len().min(2);
    if married {
        let sp = partner.expect("married implies a partner");
        if setup.provision {
            // the gift to the last survivor can give everything
            out.heirs.push(share(sp.id, 1.0));
        } else {
            let each = 0.25;
            out.heirs.push(share(sp.id, 1.0 - each * p as f64));
            out.heirs
                .extend(parents.iter().take(2).map(|q| share(q.id, each)));
        }
        // Parents untracked: they may still be alive (the spouse's share is then lower).
        let known = p + dead(Relation::Parent, &|_| true).len();
        out.complete = deceased.relation == Relation::Me && known >= 2 || setup.provision;
        return out;
    }
    if let Some(pt) = partner.filter(|_| setup.provision) {
        // no reserved heir without children: the will can give everything
        out.heirs.push(share(pt.id, 1.0));
        out.complete = true;
        return out;
    }
    // Second order: parents, brothers and sisters, and the descendants of a brother
    // or sister who died first (nephews, grand-nephews…).
    let dead_siblings = if deceased.relation == Relation::Me {
        dead(Relation::Sibling, &|_| true)
    } else {
        vec![]
    };
    let nephews = if deceased.relation == Relation::Me {
        with(Relation::NephewNiece)
    } else {
        vec![]
    };
    let sibling_strands = represented(&dead_siblings, &nephews, persons, date);
    let branches = siblings.len() + sibling_strands.len();
    let push_strands = |out: &mut Devolution, each: f64| {
        for (sib, reps) in &sibling_strands {
            out.heirs.extend(reps.iter().map(|(n, f)| HeirShare {
                represents: Some((*sib, reps.len() as u32)),
                represents_share: *f,
                ..share(n.id, each * f)
            }));
        }
    };
    if branches > 0 {
        let parents_part = 0.25 * p as f64;
        out.heirs
            .extend(parents.iter().take(2).map(|q| share(q.id, 0.25)));
        let each = (1.0 - parents_part) / branches as f64;
        out.heirs.extend(siblings.iter().map(|q| share(q.id, each)));
        push_strands(&mut out, each);
        out.complete = true;
        return out;
    }
    if p == 2 {
        out.heirs
            .extend(parents.iter().take(2).map(|q| share(q.id, 0.5)));
        out.complete = true;
        return out;
    }
    if deceased.relation != Relation::Me {
        return out;
    }
    // Third and fourth orders, split between the father's and the mother's sides.
    let far: Vec<&Person> = persons
        .iter()
        .filter(alive)
        .filter(|q| far_rank(q.relation).is_some())
        .collect();
    if let Some(parent) = parents.first() {
        // One parent: half for them, half for the ascendants of the other side (art.
        // 738-1); without any, everything for the parent. Uncles and cousins are of a
        // further order: excluded.
        let other: Vec<&Person> = far
            .iter()
            .copied()
            .filter(|q| q.relation == Relation::Grandparent)
            .filter(|q| parent.family_side.is_none() || q.family_side != parent.family_side)
            .collect();
        let found = closest(&other);
        out.heirs
            .push(share(parent.id, if found.is_empty() { 1.0 } else { 0.5 }));
        for q in &found {
            out.heirs.push(share(q.id, 0.5 / found.len() as f64));
        }
        // no ascendant recorded on the other side: one may still be alive
        out.complete = !found.is_empty();
        return out;
    }
    // Ascendants exclude collaterals: the split between the two sides is made within
    // one order, never across (art. 734, 747 to 749).
    let ascendants: Vec<&Person> = far
        .iter()
        .copied()
        .filter(|q| q.relation == Relation::Grandparent)
        .collect();
    let only_ascendants = !ascendants.is_empty();
    let far = if only_ascendants { ascendants } else { far };
    let side = |s: Option<FamilySide>| -> Vec<&Person> {
        far.iter().copied().filter(|q| q.family_side == s).collect()
    };
    let (mut pat, mut mat, unknown) = (
        side(Some(FamilySide::Paternal)),
        side(Some(FamilySide::Maternal)),
        side(None),
    );
    match (pat.is_empty(), mat.is_empty()) {
        (true, true) => {
            // sides not said: the closest relatives take everything (unsure)
            let found = closest(&unknown);
            for q in &found {
                out.heirs.push(share(q.id, 1.0 / found.len() as f64));
            }
            out.complete = false;
            return out;
        }
        (true, false) => pat = unknown,
        (false, true) => mat = unknown,
        (false, false) => {}
    }
    let sides: Vec<Vec<&Person>> = [pat, mat]
        .iter()
        .map(|group| closest(group))
        .filter(|found| !found.is_empty())
        .collect();
    // a side without an heir leaves its half to the other
    for found in &sides {
        let each = 1.0 / sides.len() as f64 / found.len() as f64;
        out.heirs.extend(found.iter().map(|q| share(q.id, each)));
    }
    out.complete = sides.len() == 2;
    out
}

/// The same people, those in `ids` taken as dead before `date`: an heir who renounces
/// is represented by their descendants as if they had died first (art. 754 and 805 of
/// the Civil Code; service-public F35794).
pub fn with_predeceased(persons: &[Person], ids: &[i64], date: NaiveDate) -> Vec<Person> {
    persons
        .iter()
        .cloned()
        .map(|mut p| {
            if ids.contains(&p.id) && p.alive_at(date) {
                p.death_date = Some(date);
            }
            p
        })
        .collect()
}

/// Rank of a third- or fourth-order heir in one side of the family: ascendants
/// first, then collaterals by degree (up to the 6th). `None`: not such an heir.
fn far_rank(r: Relation) -> Option<u8> {
    match r {
        Relation::Grandparent => Some(0),
        Relation::UncleAunt => Some(3),
        Relation::Cousin | Relation::GreatUncle => Some(4),
        Relation::DistantRelative => Some(5),
        _ => None,
    }
}

/// The closest relatives of a group (same rank), who share its part equally.
fn closest<'a>(group: &[&'a Person]) -> Vec<&'a Person> {
    let Some(best) = group.iter().filter_map(|q| far_rank(q.relation)).min() else {
        return vec![];
    };
    group
        .iter()
        .copied()
        .filter(|q| far_rank(q.relation) == Some(best))
        .collect()
}

/// Representation: for each predeceased `head` (child, brother or sister), the living
/// descendants who take their part, with the fraction of it each one takes (equal
/// per branch, a predeceased descendant being represented in turn). Descendants are
/// found through the "child of" links; `unlinked` people (grandchildren or nephews
/// without one) are shared out between the heads that have no linked descendant.
/// Heads with nobody to represent them are left out (their part goes to the others).
fn represented<'a>(
    heads: &[&'a Person],
    unlinked: &[&'a Person],
    persons: &'a [Person],
    date: NaiveDate,
) -> Vec<(i64, Vec<(&'a Person, f64)>)> {
    let mut out: Vec<(i64, Vec<(&Person, f64)>)> = heads
        .iter()
        .map(|h| (h.id, descendants_of(h, persons, date, 0)))
        .collect();
    let pool: Vec<&Person> = unlinked
        .iter()
        .copied()
        .filter(|p| p.parent_id.is_none())
        .collect();
    let empty: Vec<usize> = (0..out.len()).filter(|&i| out[i].1.is_empty()).collect();
    if !pool.is_empty() && !empty.is_empty() {
        for (j, g) in pool.iter().enumerate() {
            out[empty[j % empty.len()]].1.push((g, 0.0));
        }
        for &i in &empty {
            let n = out[i].1.len() as f64;
            for r in &mut out[i].1 {
                r.1 = 1.0 / n;
            }
        }
    }
    out.retain(|(_, reps)| !reps.is_empty());
    out
}

/// Living descendants of `head` through the "child of" links, with their fraction of
/// `head`'s part.
pub(crate) fn descendants_of<'a>(
    head: &Person,
    persons: &'a [Person],
    date: NaiveDate,
    depth: u8,
) -> Vec<(&'a Person, f64)> {
    if depth > 4 {
        return vec![];
    }
    let branches: Vec<Vec<(&Person, f64)>> = persons
        .iter()
        .filter(|c| c.parent_id == Some(head.id) && !c.archived && c.id != head.id)
        .map(|c| {
            if c.alive_at(date) {
                vec![(c, 1.0)]
            } else {
                descendants_of(c, persons, date, depth + 1)
            }
        })
        .filter(|b| !b.is_empty())
        .collect();
    let n = branches.len() as f64;
    branches
        .into_iter()
        .flat_map(|b| b.into_iter().map(move |(p, f)| (p, f / n)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: i64, relation: Relation, born: &str) -> Person {
        Person {
            id,
            name: format!("P{id}"),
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
        }
    }

    fn d() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
    }

    fn family() -> Vec<Person> {
        vec![
            person(1, Relation::Me, "1970-01-01"),
            person(2, Relation::Spouse, "1972-06-01"), // 54: usufruct 50 %
            person(3, Relation::Child, "2000-01-01"),
            person(4, Relation::Child, "2003-01-01"),
        ]
    }

    fn setup(union: Union, provision: bool, option: Option<SpouseOption>) -> CoupleSetup {
        CoupleSetup {
            union: Some(union),
            provision,
            option,
        }
    }

    #[test]
    fn married_with_children_defaults_to_usufruct() {
        let p = family();
        let dv = devolution(&p[0], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert_eq!(dv.option, Some(SpouseOption::Usufruct));
        assert_eq!(
            dv.options,
            vec![SpouseOption::Usufruct, SpouseOption::Quarter]
        );
        let spouse = &dv.heirs[0];
        assert_eq!((spouse.full, spouse.usufruct), (0.0, 1.0));
        assert!((spouse.value - 0.5).abs() < 1e-9);
        let kid = &dv.heirs[1];
        assert!((kid.bare - 0.5).abs() < 1e-9);
        assert!((kid.value - 0.25).abs() < 1e-9);
        let total: f64 = dv.heirs.iter().map(|h| h.value).sum();
        assert!((total - 1.0).abs() < 1e-9);
    }

    #[test]
    fn quarter_option_and_gift_to_last_survivor() {
        let p = family();
        let q = devolution(
            &p[0],
            &p,
            &setup(
                Union::MarriedSeparateProperty,
                false,
                Some(SpouseOption::Quarter),
            ),
            d(),
        );
        assert_eq!(q.heirs[0].full, 0.25);
        assert!((q.heirs[1].full - 0.375).abs() < 1e-9);
        // a gift-only option without the gift falls back to the default
        let fallback = devolution(
            &p[0],
            &p,
            &setup(
                Union::MarriedCommunity,
                false,
                Some(SpouseOption::DisposableQuota),
            ),
            d(),
        );
        assert_eq!(fallback.option, Some(SpouseOption::Usufruct));
        let qd = devolution(
            &p[0],
            &p,
            &setup(
                Union::MarriedCommunity,
                true,
                Some(SpouseOption::DisposableQuota),
            ),
            d(),
        );
        // two children: a third
        assert!((qd.heirs[0].full - 1.0 / 3.0).abs() < 1e-9);
        let mixed = devolution(
            &p[0],
            &p,
            &setup(
                Union::MarriedCommunity,
                true,
                Some(SpouseOption::QuarterAndUsufruct),
            ),
            d(),
        );
        assert!((mixed.heirs[0].value - (0.25 + 0.75 * 0.5)).abs() < 1e-9);
        assert!((mixed.heirs[1].bare - 0.375).abs() < 1e-9);
    }

    #[test]
    fn pacs_partner_inherits_only_with_a_will() {
        let p = family();
        let none = devolution(&p[0], &p, &setup(Union::CivilPartnership, false, None), d());
        assert_eq!(none.heirs.len(), 2);
        assert!(none.heirs.iter().all(|h| h.person_id != 2));
        let will = devolution(&p[0], &p, &setup(Union::CivilPartnership, true, None), d());
        assert_eq!(will.heirs[0].person_id, 2);
        assert!((will.heirs[0].full - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn step_child_limits_the_spouse_to_a_quarter() {
        let mut p = family();
        p[3].parentage = Parentage::Me;
        let dv = devolution(&p[0], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert!(dv.step_children);
        assert_eq!(dv.options, vec![SpouseOption::Quarter]);
        assert_eq!(dv.heirs[0].full, 0.25);
        // the spouse's death: only the common child inherits from them
        let theirs = devolution(&p[1], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert!(theirs.heirs.iter().all(|h| h.person_id != 4));
    }

    #[test]
    fn grandchildren_represent_a_predeceased_child() {
        let mut p = family();
        p[3].death_date = Some(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap());
        p.push(person(8, Relation::Grandchild, "2015-01-01"));
        p.push(person(9, Relation::Grandchild, "2017-01-01"));
        let dv = devolution(&p[0], &p, &setup(Union::CivilPartnership, false, None), d());
        let g = dv.heirs.iter().find(|h| h.person_id == 8).unwrap();
        assert_eq!(g.full, 0.25);
        assert_eq!(g.represents, Some((4, 2)));
        let k = dv.heirs.iter().find(|h| h.person_id == 3).unwrap();
        assert_eq!(k.full, 0.5);
    }

    #[test]
    fn no_children_parents_and_siblings() {
        let mut p = vec![
            person(1, Relation::Me, "1980-01-01"),
            person(2, Relation::Spouse, "1981-01-01"),
            person(5, Relation::Parent, "1950-01-01"),
            person(6, Relation::Parent, "1952-01-01"),
            person(7, Relation::Sibling, "1983-01-01"),
        ];
        let married = devolution(&p[0], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert_eq!(married.heirs[0].full, 0.5);
        assert!(married.complete);
        // a parent died: the spouse gets 3/4
        p[3].death_date = Some(NaiveDate::from_ymd_opt(2020, 1, 1).unwrap());
        let one = devolution(&p[0], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert_eq!(one.heirs[0].full, 0.75);
        // PACS, no will: the parent 1/4, the sibling 3/4
        let pacs = devolution(&p[0], &p, &setup(Union::CivilPartnership, false, None), d());
        let sib = pacs.heirs.iter().find(|h| h.person_id == 7).unwrap();
        assert_eq!(sib.full, 0.75);
        // the spouse's own parents are not tracked: incomplete
        let theirs = devolution(&p[1], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert_eq!(theirs.heirs[0].full, 1.0);
        assert!(!theirs.complete);
    }

    #[test]
    fn nephews_represent_a_predeceased_sibling() {
        let mut p = vec![
            person(1, Relation::Me, "1960-01-01"),
            person(5, Relation::Parent, "1935-01-01"),
            person(7, Relation::Sibling, "1962-01-01"),
            person(8, Relation::Sibling, "1964-01-01"),
            person(9, Relation::NephewNiece, "1990-01-01"),
            person(10, Relation::NephewNiece, "1992-01-01"),
            person(11, Relation::NephewNiece, "1994-01-01"),
        ];
        p[3].death_date = Some(NaiveDate::from_ymd_opt(2022, 1, 1).unwrap());
        p[4].parent_id = Some(8);
        p[5].parent_id = Some(8);
        p[6].parent_id = Some(7); // the living sibling's child: does not inherit
        let dv = devolution(&p[0], &p, &CoupleSetup::default(), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        assert_eq!(full(5), Some(0.25));
        assert_eq!(full(7), Some(0.375));
        assert_eq!(full(9), Some(0.1875));
        assert_eq!(full(11), None);
        let n = dv.heirs.iter().find(|h| h.person_id == 9).unwrap();
        assert_eq!(n.represents, Some((8, 2)));
        assert!((n.represents_share - 0.5).abs() < 1e-9);
        assert!(dv.complete);
    }

    #[test]
    fn far_relatives_split_between_both_sides() {
        let mut p = vec![
            person(1, Relation::Me, "1960-01-01"),
            person(20, Relation::Grandparent, "1930-01-01"),
            person(21, Relation::UncleAunt, "1955-01-01"),
            person(22, Relation::Cousin, "1985-01-01"),
            person(23, Relation::Cousin, "1987-01-01"),
        ];
        p[1].family_side = Some(FamilySide::Paternal);
        p[2].family_side = Some(FamilySide::Paternal); // excluded by the grandparent
        p[3].family_side = Some(FamilySide::Maternal);
        p[4].family_side = Some(FamilySide::Maternal);
        let dv = devolution(&p[0], &p, &CoupleSetup::default(), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        // the ascendant excludes the uncle and the cousins, even of the other side
        assert_eq!(full(20), Some(1.0));
        assert_eq!(dv.heirs.len(), 1);
        // without any ascendant: half for each side, the closest degree
        let mut r = p.clone();
        r.remove(1);
        let dv = devolution(&r[0], &r, &CoupleSetup::default(), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        assert_eq!(full(21), Some(0.5));
        assert_eq!(full(22), Some(0.25));
        assert!(dv.complete);
        // one parent alive: everything for them, never the other side's cousins
        let mut q = p.clone();
        let mut dad = person(5, Relation::Parent, "1932-01-01");
        dad.family_side = Some(FamilySide::Paternal);
        q.push(dad);
        let dv = devolution(&q[0], &q, &CoupleSetup::default(), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        assert_eq!(full(5), Some(1.0));
        assert_eq!(dv.heirs.len(), 1);
        // a grandparent on the other side: half each (art. 738-1)
        q[1].family_side = Some(FamilySide::Maternal);
        let dv = devolution(&q[0], &q, &CoupleSetup::default(), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        assert_eq!((full(5), full(20), full(22)), (Some(0.5), Some(0.5), None));
        assert!(dv.complete);
        // sides not said: the closest take all, flagged as unsure
        for x in &mut p {
            x.family_side = None;
        }
        let dv = devolution(&p[0], &p, &CoupleSetup::default(), d());
        assert_eq!(dv.heirs.len(), 1);
        assert_eq!(dv.heirs[0].full, 1.0);
        assert!(!dv.complete);
    }

    #[test]
    fn renouncing_opens_representation() {
        let mut p = family();
        p.push(person(8, Relation::Grandchild, "2015-01-01"));
        p.push(person(9, Relation::Grandchild, "2017-01-01"));
        p[4].parent_id = Some(4);
        p[5].parent_id = Some(4);
        let q = with_predeceased(&p, &[4], d());
        let dv = devolution(&q[0], &q, &setup(Union::CivilPartnership, false, None), d());
        let full = |id| dv.heirs.iter().find(|h| h.person_id == id).map(|h| h.full);
        assert_eq!((full(3), full(4)), (Some(0.5), None));
        assert_eq!((full(8), full(9)), (Some(0.25), Some(0.25)));
    }

    #[test]
    fn married_without_children_excludes_far_relatives() {
        let p = vec![
            person(1, Relation::Me, "1960-01-01"),
            person(2, Relation::Spouse, "1961-01-01"),
            person(20, Relation::Grandparent, "1930-01-01"),
            person(7, Relation::Sibling, "1962-01-01"),
        ];
        let dv = devolution(&p[0], &p, &setup(Union::MarriedCommunity, false, None), d());
        assert_eq!(dv.heirs.len(), 1);
        assert_eq!(dv.heirs[0].full, 1.0);
    }
}
