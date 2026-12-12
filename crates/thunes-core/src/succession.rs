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
//! Simplifications, said in the interface: children are assumed common to the couple,
//! no representation (grandchildren of a predeceased child), no right of return of
//! the parents, the PACS or cohabiting partner's will gives them the disposable quota.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::life_insurance::Union;
use crate::people::{Parentage, Person, Relation, usufruct_rate};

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
    /// Grandchild inheriting in place of a predeceased child (representation): that
    /// child's id and the number of grandchildren sharing their part (and allowance).
    pub represents: Option<(i64, u32)>,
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
    // Representation: the deceased's predeceased children are represented by the
    // grandchildren (shared equally between those children when there are several:
    // Thunes does not know whose children they are).
    let dead_kids: Vec<&Person> = persons
        .iter()
        .filter(|p| {
            p.relation == Relation::Child
                && !p.archived
                && !p.alive_at(date)
                && p.is_child_of(deceased)
        })
        .collect();
    let grandkids = with(Relation::Grandchild);
    let strands: Vec<(i64, Vec<&Person>)> = if grandkids.is_empty() {
        vec![]
    } else {
        dead_kids
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let mine = grandkids
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| j % dead_kids.len() == i)
                    .map(|(_, g)| *g)
                    .collect();
                (d.id, mine)
            })
            .filter(|(_, g): &(i64, Vec<&Person>)| !g.is_empty())
            .collect()
    };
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
            }));
            for (child, gks) in &strands {
                let m = gks.len() as f64;
                out.heirs.extend(gks.iter().map(|g| HeirShare {
                    person_id: g.id,
                    full: full / m,
                    usufruct: 0.0,
                    bare: bare / m,
                    value: (full + bare * (1.0 - u)) / m,
                    represents: Some((*child, gks.len() as u32)),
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
        out.complete = deceased.relation == Relation::Me && p == 2 || setup.provision;
        return out;
    }
    if let Some(pt) = partner.filter(|_| setup.provision) {
        // no reserved heir without children: the will can give everything
        out.heirs.push(share(pt.id, 1.0));
        out.complete = true;
        return out;
    }
    match (p, siblings.len()) {
        (0, 0) => {}
        (_, 0) => {
            let each = 1.0 / p as f64;
            out.heirs
                .extend(parents.iter().take(2).map(|q| share(q.id, each)));
            out.complete = p == 2;
        }
        (_, s) => {
            let parents_part = 0.25 * p as f64;
            out.heirs
                .extend(parents.iter().take(2).map(|q| share(q.id, 0.25)));
            let each = (1.0 - parents_part) / s as f64;
            out.heirs.extend(siblings.iter().map(|q| share(q.id, each)));
            out.complete = true;
        }
    }
    out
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
}
