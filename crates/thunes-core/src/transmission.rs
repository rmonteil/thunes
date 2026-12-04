//! Transmission : donations (dont donation-partage), abattements et droits.
//!
//! Règles françaises en vigueur en 2026 (CGI art. 777, 779, 784, 790 A bis,
//! 790 G). Ce sont des estimations pour piloter son patrimoine, pas un acte
//! notarié : le notaire fait foi.
//!
//! - Abattement par donateur et par bénéficiaire, qui se reconstitue 15 ans
//!   après chaque donation (rappel fiscal).
//! - Don familial de sommes d'argent : 31 865 € de plus si le donateur a
//!   moins de 80 ans et le bénéficiaire est majeur (enfant, petit-enfant…).
//! - Don pour un logement neuf ou une rénovation énergétique : jusqu'à
//!   100 000 € par donateur et bénéficiaire, versé entre le 15/02/2025 et le
//!   31/12/2026.
//! - Présents d'usage : hors droits.

use std::collections::BTreeMap;

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;
use crate::people::{Person, Right};

/// Années pendant lesquelles une donation consomme l'abattement.
pub const RECALL_YEARS: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DonationKind {
    /// Donation-partage devant notaire (souvent avec réserve d'usufruit).
    DonationPartage,
    /// Donation simple devant notaire.
    DonationSimple,
    /// Don manuel (virement, titres…) déclaré.
    DonManuel,
    /// Don familial de sommes d'argent (art. 790 G).
    DonFamilialArgent,
    /// Don pour l'achat d'un logement neuf ou des travaux (art. 790 A bis).
    DonLogement,
    /// Présent d'usage (anniversaire, mariage…), hors droits.
    PresentUsage,
}

impl DonationKind {
    pub const ALL: [Self; 6] = [
        Self::DonationPartage,
        Self::DonationSimple,
        Self::DonManuel,
        Self::DonFamilialArgent,
        Self::DonLogement,
        Self::PresentUsage,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DonationPartage => "donation_partage",
            Self::DonationSimple => "donation_simple",
            Self::DonManuel => "don_manuel",
            Self::DonFamilialArgent => "don_familial_argent",
            Self::DonLogement => "don_logement",
            Self::PresentUsage => "present_usage",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|k| k.as_str() == s).unwrap_or(Self::DonManuel)
    }
}

/// Lien de parenté entre donateur et bénéficiaire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kinship {
    /// Parent → enfant (ou enfant → parent).
    LigneDirecte,
    PetitEnfant,
    ArrierePetitEnfant,
    /// Époux ou partenaire de PACS.
    Epoux,
    FrereSoeur,
    NeveuNiece,
    Autre,
}

impl Kinship {
    pub const ALL: [Self; 7] = [
        Self::LigneDirecte,
        Self::PetitEnfant,
        Self::ArrierePetitEnfant,
        Self::Epoux,
        Self::FrereSoeur,
        Self::NeveuNiece,
        Self::Autre,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LigneDirecte => "ligne_directe",
            Self::PetitEnfant => "petit_enfant",
            Self::ArrierePetitEnfant => "arriere_petit_enfant",
            Self::Epoux => "epoux",
            Self::FrereSoeur => "frere_soeur",
            Self::NeveuNiece => "neveu_niece",
            Self::Autre => "autre",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|k| k.as_str() == s).unwrap_or(Self::Autre)
    }

    /// Abattement de l'art. 779 (donations), en centimes.
    pub fn allowance_cents(self) -> Cents {
        match self {
            Self::LigneDirecte => 100_000_00,
            Self::PetitEnfant => 31_865_00,
            Self::ArrierePetitEnfant => 5_460_00,
            Self::Epoux => 80_724_00,
            Self::FrereSoeur => 15_932_00,
            Self::NeveuNiece => 7_967_00,
            Self::Autre => 0,
        }
    }

    /// Le don familial de sommes d'argent est ouvert à ces liens.
    fn family_cash_eligible(self) -> bool {
        matches!(
            self,
            Self::LigneDirecte | Self::PetitEnfant | Self::ArrierePetitEnfant | Self::NeveuNiece
        )
    }

    /// Barème de l'art. 777 : (plafond de la tranche en centimes, taux).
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
        const NEPHEW: &[(Cents, f64)] = &[(Cents::MAX, 0.55)];
        const OTHER: &[(Cents, f64)] = &[(Cents::MAX, 0.60)];
        match self {
            Self::LigneDirecte | Self::PetitEnfant | Self::ArrierePetitEnfant => DIRECT,
            Self::Epoux => SPOUSE,
            Self::FrereSoeur => SIBLINGS,
            Self::NeveuNiece => NEPHEW,
            Self::Autre => OTHER,
        }
    }

    /// Droits sur une part taxable cumulée.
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

pub const FAMILY_CASH_CENTS: Cents = 31_865_00;
pub const HOUSING_GIFT_CENTS: Cents = 100_000_00;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Donation {
    #[serde(default)]
    pub id: i64,
    pub date: NaiveDate,
    pub donor_id: i64,
    pub donee_id: i64,
    pub kind: DonationKind,
    pub kinship: Kinship,
    /// Valeur fiscale transmise (pour une nue-propriété : valeur de la
    /// nue-propriété au barème de l'art. 669).
    pub value_cents: Cents,
    /// Droit transmis.
    #[serde(default)]
    pub right: Right,
    /// Compte ou bien concerné, le cas échéant.
    #[serde(default)]
    pub account_id: Option<i64>,
    /// Droits effectivement payés, si connus.
    #[serde(default)]
    pub duties_paid_cents: Option<Cents>,
    #[serde(default)]
    pub note: String,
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

/// Situation fiscale d'un couple donateur → bénéficiaire à une date.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AllowanceStatus {
    pub donor_id: i64,
    pub donee_id: i64,
    pub kinship: Kinship,
    /// Abattement total du lien de parenté.
    pub allowance_cents: Cents,
    /// Donations taxables des 15 dernières années (après exonérations).
    pub recalled_cents: Cents,
    pub allowance_left_cents: Cents,
    /// Don familial de sommes d'argent encore possible (0 si conditions non remplies).
    pub family_cash_left_cents: Cents,
    /// Raison pour laquelle le don familial n'est pas ouvert, le cas échéant.
    pub family_cash_note: Option<String>,
    /// Don « logement » encore possible jusqu'au 31/12/2026.
    pub housing_left_cents: Cents,
    /// Total transmissible sans droits aujourd'hui.
    pub tax_free_left_cents: Cents,
    /// Droits estimés déjà dus sur la période (barème sur le cumul).
    pub duties_estimated_cents: Cents,
    pub duties_paid_cents: Cents,
    /// Date à laquelle la plus ancienne donation rappelée sort du rappel.
    pub next_recharge: Option<(NaiveDate, Cents)>,
    /// Total donné depuis toujours (toutes formes).
    pub total_given_cents: Cents,
}

fn plus_years(d: NaiveDate, years: u32) -> NaiveDate {
    d.checked_add_months(Months::new(12 * years)).unwrap_or(NaiveDate::MAX)
}

/// Part taxable d'un ensemble de donations rappelées (exonérations déduites).
pub(crate) struct Recall {
    pub(crate) taxable: Cents,
    family_cash_used: Cents,
    housing_used: Cents,
    paid: Cents,
    /// (date de sortie du rappel, montant taxable qui sort)
    expiries: Vec<(NaiveDate, Cents)>,
}

pub(crate) fn recall(donations: &[&Donation], date: NaiveDate) -> Recall {
    let mut r = Recall { taxable: 0, family_cash_used: 0, housing_used: 0, paid: 0, expiries: vec![] };
    let mut sorted: Vec<&&Donation> = donations.iter().filter(|d| d.date <= date).collect();
    sorted.sort_by_key(|d| d.date);
    for d in sorted {
        let end = plus_years(d.date, RECALL_YEARS);
        if end <= date {
            continue;
        }
        let taxable = match d.kind {
            DonationKind::PresentUsage => 0,
            DonationKind::DonFamilialArgent => {
                let exempt = d.value_cents.min(FAMILY_CASH_CENTS - r.family_cash_used).max(0);
                r.family_cash_used += exempt;
                d.value_cents - exempt
            }
            DonationKind::DonLogement => {
                let exempt = d.value_cents.min(HOUSING_GIFT_CENTS - r.housing_used).max(0);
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
    let start = NaiveDate::from_ymd_opt(2025, 2, 15).expect("date valide");
    let end = NaiveDate::from_ymd_opt(2026, 12, 31).expect("date valide");
    (start..=end).contains(&date)
}

/// Situation de chaque couple donateur → bénéficiaire ayant au moins une donation.
pub fn allowances(donations: &[Donation], persons: &[Person], date: NaiveDate) -> Vec<AllowanceStatus> {
    let mut pairs: BTreeMap<(i64, i64), Vec<&Donation>> = BTreeMap::new();
    for d in donations {
        pairs.entry((d.donor_id, d.donee_id)).or_default().push(d);
    }
    pairs
        .into_iter()
        .map(|((donor, donee), list)| {
            // le lien de la donation la plus récente fait foi
            let kinship = list.iter().max_by_key(|d| d.date).map(|d| d.kinship).unwrap_or(Kinship::Autre);
            status(donor, donee, kinship, &list, persons, date)
        })
        .collect()
}

/// Situation d'un couple donné, même sans donation passée (pour simuler).
pub fn status(
    donor_id: i64,
    donee_id: i64,
    kinship: Kinship,
    list: &[&Donation],
    persons: &[Person],
    date: NaiveDate,
) -> AllowanceStatus {
    let r = recall(list, date);
    let allowance = kinship.allowance_cents();
    let taxable_net = (r.taxable - allowance).max(0);
    let age = |id: i64| persons.iter().find(|p| p.id == id).and_then(|p| p.age_at(date));
    let family_cash_note = if !kinship.family_cash_eligible() {
        Some("réservé aux enfants, petits-enfants, neveux et nièces".to_string())
    } else {
        match (age(donor_id), age(donee_id)) {
            (Some(a), _) if a >= 80 => Some("le donateur doit avoir moins de 80 ans".into()),
            (_, Some(a)) if a < 18 => Some("le bénéficiaire doit être majeur (ou émancipé)".into()),
            (None, _) | (_, None) => Some("renseigne les dates de naissance pour vérifier les conditions d'âge".into()),
            _ => None,
        }
    };
    let family_cash_left = if family_cash_note.is_none() { FAMILY_CASH_CENTS - r.family_cash_used } else { 0 };
    // Art. 790 A bis : enfants, petits-enfants, arrière-petits-enfants et, à défaut
    // de descendance, neveux et nièces.
    let housing_eligible = matches!(
        kinship,
        Kinship::LigneDirecte | Kinship::PetitEnfant | Kinship::ArrierePetitEnfant | Kinship::NeveuNiece
    );
    let housing_left = if housing_eligible && housing_window_open(date) { HOUSING_GIFT_CENTS - r.housing_used } else { 0 };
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
        family_cash_note,
        housing_left_cents: housing_left.max(0),
        tax_free_left_cents: allowance_left + family_cash_left.max(0),
        duties_estimated_cents: kinship.duties_cents(taxable_net),
        duties_paid_cents: r.paid,
        next_recharge: expiries.first().copied(),
        total_given_cents: list.iter().map(|d| d.value_cents).sum(),
    }
}

/// Simulation d'une nouvelle donation : droits supplémentaires dus.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GiftSimulation {
    pub value_cents: Cents,
    pub taxable_cents: Cents,
    pub duties_cents: Cents,
    /// Taux moyen des droits sur le montant donné.
    pub effective_rate: f64,
}

pub fn simulate(
    kinship: Kinship,
    kind: DonationKind,
    previous: &[&Donation],
    value_cents: Cents,
    date: NaiveDate,
) -> GiftSimulation {
    let before = recall(previous, date);
    let probe = Donation {
        id: 0,
        date,
        donor_id: 0,
        donee_id: 0,
        kind,
        kinship,
        value_cents,
        right: Right::PleinePropriete,
        account_id: None,
        duties_paid_cents: None,
        note: String::new(),
    };
    let mut all: Vec<&Donation> = previous.to_vec();
    all.push(&probe);
    let after = recall(&all, date);
    let allowance = kinship.allowance_cents();
    let net = |t: Cents| (t - allowance).max(0);
    let duties = kinship.duties_cents(net(after.taxable)) - kinship.duties_cents(net(before.taxable));
    GiftSimulation {
        value_cents,
        taxable_cents: net(after.taxable) - net(before.taxable),
        duties_cents: duties,
        effective_rate: if value_cents > 0 { duties as f64 / value_cents as f64 } else { 0.0 },
    }
}

/// Valeur de la nue-propriété transmise d'un bien, selon l'âge du donateur
/// qui garde l'usufruit (art. 669).
pub fn bare_ownership_value(full_value_cents: Cents, usufructuary_age: u32) -> Cents {
    (full_value_cents as f64 * (1.0 - crate::people::usufruct_rate(usufructuary_age))).round() as Cents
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
            kinship: Kinship::LigneDirecte,
            value_cents: value,
            right: Right::PleinePropriete,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
        }
    }

    fn person(id: i64, born: &str) -> Person {
        Person {
            id,
            name: String::new(),
            relation: Relation::Autre,
            birth_date: Some(d(born)),
            color: None,
            in_household: true,
            archived: false,
        }
    }

    #[test]
    fn direct_line_scale() {
        // 50 000 € taxables : 8 072×5 % + 4 037×10 % + 3 823×15 % + 34 068×20 % = 8 194,35 €
        assert_eq!(Kinship::LigneDirecte.duties_cents(50_000_00), 8_194_35);
        assert_eq!(Kinship::LigneDirecte.duties_cents(0), 0);
        assert_eq!(Kinship::FrereSoeur.duties_cents(10_000_00), 3_500_00);
    }

    #[test]
    fn allowance_recall_and_recharge() {
        let persons = [person(1, "1965-01-01"), person(2, "1995-01-01")];
        let gifts = [
            gift("2015-06-01", DonationKind::DonationPartage, 60_000_00),
            gift("2024-03-01", DonationKind::DonManuel, 30_000_00),
            gift("2024-12-24", DonationKind::PresentUsage, 2_000_00),
        ];
        let s = &allowances(&gifts, &persons, d("2026-12-03"))[0];
        assert_eq!(s.recalled_cents, 90_000_00);
        assert_eq!(s.allowance_left_cents, 10_000_00);
        assert_eq!(s.family_cash_left_cents, FAMILY_CASH_CENTS);
        assert_eq!(s.tax_free_left_cents, 10_000_00 + FAMILY_CASH_CENTS);
        assert_eq!(s.housing_left_cents, HOUSING_GIFT_CENTS);
        assert_eq!(s.duties_estimated_cents, 0);
        assert_eq!(s.next_recharge, Some((d("2030-06-01"), 60_000_00)));

        // après le 1er juin 2030, la donation-partage sort du rappel
        let later = &allowances(&gifts, &persons, d("2030-06-02"))[0];
        assert_eq!(later.allowance_left_cents, 70_000_00);
        assert_eq!(later.housing_left_cents, 0);
    }

    #[test]
    fn family_cash_needs_adult_donee_and_young_donor() {
        let persons = [person(1, "1965-01-01"), person(2, "2015-01-01")];
        let gifts = [gift("2026-01-01", DonationKind::DonManuel, 1_000_00)];
        let s = &allowances(&gifts, &persons, d("2026-12-03"))[0];
        assert_eq!(s.family_cash_left_cents, 0);
        assert!(s.family_cash_note.as_deref().unwrap().contains("majeur"));
    }

    #[test]
    fn simulate_beyond_allowance() {
        let prev = gift("2020-01-01", DonationKind::DonManuel, 100_000_00);
        let sim = simulate(Kinship::LigneDirecte, DonationKind::DonationSimple, &[&prev], 50_000_00, d("2026-12-03"));
        assert_eq!(sim.taxable_cents, 50_000_00);
        assert_eq!(sim.duties_cents, 8_194_35);
        // don familial d'argent : 31 865 € exonérés en plus
        let sim = simulate(Kinship::LigneDirecte, DonationKind::DonFamilialArgent, &[&prev], 31_865_00, d("2026-12-03"));
        assert_eq!(sim.duties_cents, 0);
    }

    #[test]
    fn bare_ownership_from_age() {
        // donateur de 62 ans : usufruit 40 %, nue-propriété 60 %
        assert_eq!(bare_ownership_value(400_000_00, 62), 240_000_00);
    }
}
