//! Death covers (prévoyance): the capital an insurer pays when the insured dies,
//! usually through the employer's group contract, plus the survivor's and
//! education annuities it may add.
//!
//! A death cover is insurance, not savings: nothing can be withdrawn and nothing is
//! paid unless the insured dies (or, for the incapacity and invalidity parts, stops
//! working). Its capital goes to the beneficiaries of its clause, outside the estate,
//! like a life insurance (art. L132-12 of the Insurance Code).
//!
//! Taxation on death (BOFiP BOI-TCAS-AUT-60, version of 30/03/2023):
//! - group contract subscribed within a professional activity (employer
//!   prévoyance, Madelin contract): outside art. 990 I (§ 150);
//! - individual temporary death insurance (non-surrenderable): the 990 I base is
//!   the annual premium, not the capital (§ 180), so the capital is in practice
//!   paid without duties.
//!
//! See [`crate::life_insurance::cover_bases`] for the bases fed to the estimate.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::life_insurance::{Beneficiary, Contract, CoverTax, Exemption, FULL, MAX_RANK, Unwind};
use crate::model::Cents;
use crate::people::{Person, Relation};
use crate::transmission::Kinship;

/// Who subscribed the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CoverKind {
    /// Group contract of the employer (or a Madelin contract of a self-employed person).
    #[default]
    #[serde(rename = "collectif")]
    Group,
    /// Individual contract (temporary death insurance taken out on one's own).
    #[serde(rename = "individuel")]
    Individual,
}

impl CoverKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Group => "collectif",
            Self::Individual => "individuel",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "individuel" => Self::Individual,
            _ => Self::Group,
        }
    }
}

/// How the death capital is expressed in the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CapitalMode {
    /// A percentage of the reference salary (e.g. 300 % of the annual gross).
    #[default]
    #[serde(rename = "salaire")]
    SalaryShare,
    /// A fixed amount.
    #[serde(rename = "montant")]
    Fixed,
}

impl CapitalMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SalaryShare => "salaire",
            Self::Fixed => "montant",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "montant" => Self::Fixed,
            _ => Self::SalaryShare,
        }
    }
}

/// A death cover (contrat de prévoyance) and its beneficiary clause.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeathCover {
    #[serde(default)]
    pub id: i64,
    /// Person whose death triggers the payout.
    pub insured_id: i64,
    /// Insurer or contract name (e.g. « Malakoff Humanis »).
    #[serde(default)]
    pub insurer: String,
    #[serde(default)]
    pub kind: CoverKind,
    #[serde(default)]
    pub capital_mode: CapitalMode,
    /// Fixed capital (`CapitalMode::Fixed`).
    #[serde(default)]
    pub capital_cents: Option<Cents>,
    /// Capital as a share of the reference salary, in basis points (30 000 = 300 %).
    #[serde(default)]
    pub salary_share_bp: Option<u32>,
    /// Extra share per dependent child, in basis points.
    #[serde(default)]
    pub child_share_bp: Option<u32>,
    /// Reference salary (annual gross). `None`: taken from the payslips.
    #[serde(default)]
    pub salary_cents: Option<Cents>,
    /// Dependent children as the contract defines them. `None`: the insured's minor
    /// children tracked in Thunes.
    #[serde(default)]
    pub dependents: Option<u32>,
    /// Annual premium (individual contract: the base of art. 990 I).
    #[serde(default)]
    pub annual_premium_cents: Option<Cents>,
    /// End of the cover (leaving the employer, retirement, term of the contract).
    #[serde(default)]
    pub ends_on: Option<NaiveDate>,
    /// Survivor's annuity (rente de conjoint), per year.
    #[serde(default)]
    pub spouse_annuity_cents: Option<Cents>,
    /// Education annuity (rente éducation), per year and per child.
    #[serde(default)]
    pub education_annuity_cents: Option<Cents>,
    /// Age until which the education annuity is paid (as written in the contract).
    #[serde(default)]
    pub education_until_age: Option<u32>,
    /// Free notes: incapacity, invalidity, accident doubling…
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub reviewed_on: Option<NaiveDate>,
    /// Beneficiaries designated. Empty: the contract's default clause applies.
    #[serde(default)]
    pub beneficiaries: Vec<Beneficiary>,
}

impl DeathCover {
    pub fn validate(&self) -> crate::Result<()> {
        let invalid = |m: &str| Err(crate::Error::Invalid(m.into()));
        match self.capital_mode {
            CapitalMode::Fixed if self.capital_cents.is_none_or(|c| c <= 0) => {
                return invalid("indique le montant du capital décès");
            }
            CapitalMode::SalaryShare if self.salary_share_bp.is_none_or(|s| s == 0) => {
                return invalid(
                    "indique le pourcentage du salaire versé au décès (par exemple 300 %)",
                );
            }
            _ => {}
        }
        if self.salary_share_bp.is_some_and(|s| s > 200_000)
            || self.child_share_bp.is_some_and(|s| s > 100_000)
        {
            return invalid(
                "pourcentage du salaire trop élevé : vérifie la saisie (300 % s'écrit 300)",
            );
        }
        for v in [
            self.capital_cents,
            self.salary_cents,
            self.annual_premium_cents,
            self.spouse_annuity_cents,
            self.education_annuity_cents,
        ]
        .into_iter()
        .flatten()
        {
            if v < 0 {
                return invalid("les montants ne peuvent pas être négatifs");
            }
        }
        if self.education_until_age.is_some_and(|a| a > 30) {
            return invalid("âge de fin de la rente éducation invalide");
        }
        for b in &self.beneficiaries {
            if b.rank == 0 || b.rank > MAX_RANK {
                return invalid("rang de bénéficiaire invalide");
            }
            if b.share_bp == 0 || b.share_bp > FULL {
                return invalid("chaque part doit être comprise entre 0 et 100 %");
            }
            if b.person_id.is_none() && b.label.trim().is_empty() {
                return invalid("un bénéficiaire sans personne liée doit avoir un nom");
            }
            if b.person_id == Some(self.insured_id) {
                return invalid("l'assuré ne peut pas être son propre bénéficiaire au décès");
            }
        }
        let mut ranks: Vec<u8> = self.beneficiaries.iter().map(|b| b.rank).collect();
        ranks.dedup();
        for r in ranks {
            let sum: u32 = self
                .beneficiaries
                .iter()
                .filter(|b| b.rank == r)
                .map(|b| b.share_bp)
                .sum();
            if sum != FULL {
                return Err(crate::Error::Invalid(format!(
                    "les parts du rang {r} doivent totaliser 100 % (actuellement {} %)",
                    sum / 100
                )));
            }
        }
        Ok(())
    }

    /// Still in force at this date.
    pub fn active_at(&self, date: NaiveDate) -> bool {
        self.ends_on.is_none_or(|e| date < e)
    }

    pub fn tax(&self) -> CoverTax {
        CoverTax {
            group: self.kind == CoverKind::Group,
            annual_premium_cents: self.annual_premium_cents,
        }
    }

    /// The contract as the life-insurance estimate sees it (`account_id` = −id).
    pub fn as_contract(&self, beneficiaries: Vec<Beneficiary>) -> Contract {
        Contract {
            account_id: -self.id,
            insured_id: self.insured_id,
            clause_text: String::new(),
            premiums_before_70_cents: None,
            premiums_after_70_cents: None,
            premiums_before_1998_cents: None,
            reviewed_on: self.reviewed_on,
            co_insured_id: None,
            unwind: Unwind::FirstDeath,
            uc_share_bp: None,
            beneficiaries,
        }
    }
}

/// Children counted as dependent by default: the insured's own children, alive and
/// minor at the date.
pub fn minor_children<'a>(
    insured: &Person,
    persons: &'a [Person],
    date: NaiveDate,
) -> Vec<&'a Person> {
    persons
        .iter()
        .filter(|p| {
            !p.archived
                && p.alive_at(date)
                && p.relation == Relation::Child
                && crate::life_insurance::kinship_between(insured, p) == Kinship::DirectLine
                && p.age_at(date).is_some_and(|a| a < 18)
        })
        .collect()
}

/// Where the reference salary comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SalarySource {
    #[serde(rename = "saisi")]
    Manual,
    /// Gross of the last twelve months of payslips.
    #[serde(rename = "bulletins")]
    Payslips,
    /// Fewer than twelve payslips: their average × 12.
    #[serde(rename = "bulletins_partiels")]
    PartialPayslips,
    #[serde(rename = "inconnu")]
    Unknown,
}

/// The capital a cover would pay at a date.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverCapital {
    pub capital_cents: Cents,
    pub salary_cents: Option<Cents>,
    pub salary_source: SalarySource,
    pub dependents: u32,
    /// The dependents were counted from the tracked children (not entered).
    pub dependents_counted: bool,
}

/// Payslip gross of a person: `(annual gross, months used)`, over the twelve most
/// recent months that have a gross amount, up to `date`.
pub fn payslip_gross(
    payslips: &[crate::salary::Payslip],
    person_id: i64,
    date: NaiveDate,
) -> Option<(Cents, u32)> {
    use std::collections::BTreeMap;
    let limit = date.format("%Y-%m").to_string();
    let mut months: BTreeMap<&str, Cents> = BTreeMap::new();
    for p in payslips
        .iter()
        .filter(|p| p.person_id == person_id && p.month.as_str() <= limit.as_str())
    {
        if let Some(g) = p.gross_cents {
            *months.entry(p.month.as_str()).or_default() += g;
        }
    }
    let last: Vec<Cents> = months.values().rev().take(12).copied().collect();
    if last.is_empty() {
        return None;
    }
    let n = last.len() as u32;
    let sum: Cents = last.iter().sum();
    Some(((sum as f64 * 12.0 / f64::from(n)).round() as Cents, n))
}

/// Capital paid on death at `date`.
pub fn capital(
    cover: &DeathCover,
    payslips: Option<(Cents, u32)>,
    minor_children: u32,
) -> CoverCapital {
    let (dependents, counted) = match cover.dependents {
        Some(d) => (d, false),
        None => (minor_children, true),
    };
    let (salary, source) = match (cover.salary_cents, payslips) {
        (Some(s), _) => (Some(s), SalarySource::Manual),
        (None, Some((g, n))) if n >= 12 => (Some(g), SalarySource::Payslips),
        (None, Some((g, _))) => (Some(g), SalarySource::PartialPayslips),
        (None, None) => (None, SalarySource::Unknown),
    };
    let capital = match cover.capital_mode {
        CapitalMode::Fixed => cover.capital_cents.unwrap_or(0),
        CapitalMode::SalaryShare => {
            let share = u64::from(cover.salary_share_bp.unwrap_or(0))
                + u64::from(cover.child_share_bp.unwrap_or(0)) * u64::from(dependents);
            salary.map_or(0, |s| (s as f64 * share as f64 / 10_000.0).round() as Cents)
        }
    };
    CoverCapital {
        capital_cents: capital.max(0),
        salary_cents: salary,
        salary_source: source,
        dependents,
        dependents_counted: counted,
    }
}

/// One education annuity: a child, the yearly amount and how long it lasts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EducationAnnuity {
    pub child_id: i64,
    pub yearly_cents: Cents,
    /// Years left until the age written in the contract (`None` if not entered).
    pub years: Option<u32>,
    /// Yearly amount × years left.
    pub total_cents: Option<Cents>,
}

/// Annuities a cover adds to the capital, for the people of the household.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Annuities {
    /// The insured's spouse or partner, if one is tracked.
    pub spouse_id: Option<i64>,
    pub spouse_yearly_cents: Option<Cents>,
    pub education: Vec<EducationAnnuity>,
}

pub fn annuities(
    cover: &DeathCover,
    insured: &Person,
    persons: &[Person],
    date: NaiveDate,
) -> Annuities {
    let spouse = persons.iter().find(|p| {
        !p.archived
            && p.alive_at(date)
            && p.id != insured.id
            && crate::life_insurance::kinship_between(insured, p) == Kinship::Spouse
    });
    let education = match cover.education_annuity_cents.filter(|c| *c > 0) {
        None => vec![],
        Some(yearly) => persons
            .iter()
            .filter(|p| {
                !p.archived
                    && p.alive_at(date)
                    && p.relation == Relation::Child
                    && crate::life_insurance::kinship_between(insured, p) == Kinship::DirectLine
            })
            .filter_map(|child| {
                let age = child.age_at(date);
                let years = match (cover.education_until_age, age) {
                    (Some(until), Some(a)) if a >= until => return None,
                    (Some(until), Some(a)) => Some(until - a),
                    _ => None,
                };
                Some(EducationAnnuity {
                    child_id: child.id,
                    yearly_cents: yearly,
                    years,
                    total_cents: years.map(|y| yearly * i64::from(y)),
                })
            })
            .collect(),
    };
    Annuities {
        spouse_id: spouse.map(|s| s.id),
        spouse_yearly_cents: cover
            .spouse_annuity_cents
            .filter(|c| *c > 0 && spouse.is_some()),
        education,
    }
}

/// A cover with what it would pay today, for the Transmission screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverView {
    pub cover: DeathCover,
    pub capital: CoverCapital,
    pub annuities: Annuities,
    /// The clause applied: the one entered, or the contract's default clause.
    pub clause: Vec<Beneficiary>,
    pub default_clause: bool,
    pub active: bool,
    pub warnings: Vec<String>,
}

/// The default clause of most prévoyance contracts, applied to the tracked people:
/// the spouse or PACS partner, failing whom the children in equal shares, failing
/// whom the heirs (same shape as the standard life-insurance clause).
pub fn default_clause(insured: &Person, persons: &[Person]) -> Vec<Beneficiary> {
    crate::life_insurance::standard_clause(insured, persons)
}

/// An empty beneficiary entry, for tests and the editor.
pub fn beneficiary(
    rank: u8,
    person_id: Option<i64>,
    label: &str,
    kinship: Kinship,
    share_bp: u32,
) -> Beneficiary {
    Beneficiary {
        rank,
        person_id,
        label: label.into(),
        kinship,
        share_bp,
        right: crate::people::Right::FullOwnership,
        birth_date: None,
        accepted: false,
        exemption: Exemption::None,
        disabled: false,
        represented: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life_insurance::{self, Context, ContractInput};
    use crate::model::AccountKind;
    use crate::people::Parentage;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn person(id: i64, name: &str, relation: Relation, birth: &str) -> Person {
        Person {
            id,
            name: name.into(),
            relation,
            birth_date: Some(d(birth)),
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Parentage::Both,
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        }
    }

    fn cover() -> DeathCover {
        DeathCover {
            id: 1,
            insured_id: 1,
            insurer: "Malakoff Humanis".into(),
            kind: CoverKind::Group,
            capital_mode: CapitalMode::SalaryShare,
            capital_cents: None,
            salary_share_bp: Some(30_000),
            child_share_bp: Some(10_000),
            salary_cents: None,
            dependents: None,
            annual_premium_cents: None,
            ends_on: None,
            spouse_annuity_cents: None,
            education_annuity_cents: Some(3_000_00),
            education_until_age: Some(18),
            notes: String::new(),
            reviewed_on: None,
            beneficiaries: vec![],
        }
    }

    fn family() -> Vec<Person> {
        vec![
            person(1, "Moi", Relation::Me, "1985-01-01"),
            person(2, "Conjoint", Relation::Spouse, "1986-01-01"),
            person(3, "Aîné", Relation::Child, "2010-06-01"),
            person(4, "Cadet", Relation::Child, "2015-06-01"),
        ]
    }

    #[test]
    fn capital_from_salary_and_children() {
        let date = d("2026-12-12");
        let ps = family();
        let kids = minor_children(&ps[0], &ps, date).len() as u32;
        assert_eq!(kids, 2);
        // 300 % + 2 × 100 % of 50 000 €
        let c = capital(&cover(), Some((50_000_00, 12)), kids);
        assert_eq!(c.capital_cents, 250_000_00);
        assert_eq!(c.salary_source, SalarySource::Payslips);
        assert!(c.dependents_counted);
        // salary entered wins, dependents entered win
        let mut cv = cover();
        cv.salary_cents = Some(40_000_00);
        cv.dependents = Some(0);
        let c = capital(&cv, Some((50_000_00, 12)), kids);
        assert_eq!(c.capital_cents, 120_000_00);
        assert_eq!(c.salary_source, SalarySource::Manual);
        // unknown salary: nothing can be computed
        let c = capital(&cover(), None, 0);
        assert_eq!(
            (c.capital_cents, c.salary_source),
            (0, SalarySource::Unknown)
        );
        // fixed capital
        cv.capital_mode = CapitalMode::Fixed;
        cv.capital_cents = Some(80_000_00);
        assert_eq!(capital(&cv, None, 3).capital_cents, 80_000_00);
    }

    #[test]
    fn payslip_gross_scales_partial_years() {
        let slip = |m: &str, g: Cents| crate::salary::Payslip {
            person_id: 1,
            month: m.into(),
            gross_cents: Some(g),
            ..Default::default()
        };
        let ps = vec![
            slip("2026-10", 4_000_00),
            slip("2026-11", 4_000_00),
            slip("2027-01", 9_000_00),
        ];
        // January 2027 is after the date: ignored; two months → × 6
        assert_eq!(payslip_gross(&ps, 1, d("2026-12-12")), Some((48_000_00, 2)));
        assert_eq!(payslip_gross(&ps, 2, d("2026-12-12")), None);
    }

    #[test]
    fn education_annuity_until_age() {
        let date = d("2026-12-12");
        let ps = family();
        let a = annuities(&cover(), &ps[0], &ps, date);
        assert_eq!(a.spouse_id, Some(2));
        assert_eq!(a.spouse_yearly_cents, None);
        // 16 → 2 years, 11 → 7 years
        let years: Vec<Option<u32>> = a.education.iter().map(|e| e.years).collect();
        assert_eq!(years, vec![Some(2), Some(7)]);
        assert_eq!(a.education[1].total_cents, Some(21_000_00));
    }

    #[test]
    fn validation() {
        let mut c = cover();
        assert!(c.validate().is_ok());
        c.salary_share_bp = None;
        assert!(c.validate().is_err());
        let mut c = cover();
        c.beneficiaries = vec![beneficiary(1, Some(3), "", Kinship::DirectLine, 5_000)];
        assert!(c.validate().is_err());
        c.beneficiaries
            .push(beneficiary(1, Some(4), "", Kinship::DirectLine, 5_000));
        assert!(c.validate().is_ok());
        c.beneficiaries
            .push(beneficiary(2, Some(1), "", Kinship::Other, 10_000));
        assert!(c.validate().is_err(), "the insured can't be a beneficiary");
    }

    fn estimate_with(
        cv: &DeathCover,
        capital: Cents,
        persons: &[Person],
        date: NaiveDate,
    ) -> life_insurance::InsuredEstimate {
        let clause = if cv.beneficiaries.is_empty() {
            default_clause(&persons[0], persons)
        } else {
            cv.beneficiaries.clone()
        };
        let contract = cv.as_contract(clause);
        let input = ContractInput {
            contract: &contract,
            name: cv.insurer.clone(),
            kind: AccountKind::LifeInsurance,
            value_cents: capital,
            valuations: &[],
            opened_on: None,
            cover: Some(cv.tax()),
        };
        life_insurance::estimate(&[input], persons, &[], date, &[], &Context::default())
            .into_iter()
            .next()
            .unwrap()
    }

    #[test]
    fn group_cover_pays_children_without_duties() {
        let date = d("2026-12-12");
        let ps = family();
        // the children receive 500 000 €: a life insurance would be taxed above
        // 152 500 € each, a group prévoyance is outside art. 990 I
        let mut cv = cover();
        cv.beneficiaries = vec![
            beneficiary(1, Some(3), "", Kinship::DirectLine, 5_000),
            beneficiary(1, Some(4), "", Kinship::DirectLine, 5_000),
        ];
        let est = estimate_with(&cv, 500_000_00, &ps, date);
        assert_eq!(est.duties_cents, 0);
        assert_eq!(est.net_cents, 500_000_00);
        let c = &est.contracts[0];
        assert!(c.cover);
        assert_eq!(c.account_id, -1);
        assert_eq!(
            (c.base_990i_cents, c.base_757b_cents, c.social_levies_cents),
            (0, 0, 0)
        );
        assert!(
            est.beneficiaries
                .iter()
                .all(|b| b.cover_cents == 250_000_00)
        );
        // no « deposits before 70 » hint for a cover
        assert_eq!(est.tax_free_room_cents, None);
    }

    #[test]
    fn default_clause_goes_to_the_spouse() {
        let date = d("2026-12-12");
        let ps = family();
        let est = estimate_with(&cover(), 200_000_00, &ps, date);
        assert_eq!(est.contracts[0].rank_used, Some(1));
        assert_eq!(est.beneficiaries.len(), 1);
        assert_eq!(est.beneficiaries[0].key.person_id, Some(2));
        assert!(est.contracts[0].warnings.is_empty());
    }

    #[test]
    fn individual_cover_taxes_the_premium_only() {
        let date = d("2026-12-12");
        let ps = family();
        let mut cv = cover();
        cv.kind = CoverKind::Individual;
        cv.annual_premium_cents = Some(600_00);
        cv.beneficiaries = vec![beneficiary(1, None, "Un ami", Kinship::Other, 10_000)];
        let est = estimate_with(&cv, 300_000_00, &ps, date);
        assert_eq!(est.contracts[0].base_990i_cents, 600_00);
        // 600 € is far below the 152 500 € allowance
        assert_eq!(est.duties_cents, 0);
        // after 70: the premiums paid since 70 fall under 757 B
        let tax = cv.tax();
        assert_eq!(
            life_insurance::cover_bases(tax, Some(72), 300_000_00),
            (0, 1_800_00)
        );
        assert_eq!(
            life_insurance::cover_bases(tax, Some(40), 300_00),
            (300_00, 0)
        );
    }
}
