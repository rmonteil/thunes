//! Assurance vie (et PER assurantiel) : clause bénéficiaire et fiscalité au décès.
//!
//! Règles françaises en vigueur en 2026 (inchangées par la loi de finances 2026) :
//!
//! - **Art. 990 I du CGI** : capitaux issus des primes versées avant les 70 ans de
//!   l'assuré (gains compris). Abattement de 152 500 € par bénéficiaire, tous contrats
//!   d'un même assuré confondus, puis 20 % jusqu'à 700 000 € taxables et 31,25 %
//!   au-delà. En cas de clause démembrée, usufruitier et nus-propriétaires sont
//!   bénéficiaires au prorata du barème de l'art. 669, et l'abattement est réparti
//!   dans les mêmes proportions.
//! - **Art. 757 B** : primes versées après 70 ans (les gains sont exonérés).
//!   Abattement global de 30 500 € par assuré, partagé entre les bénéficiaires
//!   taxables au prorata ; l'excédent suit les droits de succession (barème de
//!   l'art. 777, après l'abattement de succession restant).
//! - **Exonérés** (art. 796-0 bis) : l'époux ou le partenaire de PACS.
//! - **PER assurantiel** : décès avant 70 ans → 990 I sur tout le capital ;
//!   après 70 ans → 757 B sur toutes les primes.
//!
//! Ce sont des estimations « si le décès survenait à telle date » pour piloter sa
//! clause, pas une liquidation de succession : le notaire et l'assureur font foi.

use std::collections::BTreeMap;

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents, Valuation};
use crate::people::{Person, Relation, Right, usufruct_rate};
use crate::transmission::{Donation, Kinship, recall};

/// Abattement de l'art. 990 I par bénéficiaire.
pub const ALLOWANCE_990I: Cents = 152_500_00;
/// Fraction taxable (après abattement) taxée à 20 %, au-delà 31,25 %.
pub const BRACKET_990I: Cents = 700_000_00;
/// Abattement global de l'art. 757 B, par assuré.
pub const ALLOWANCE_757B: Cents = 30_500_00;
/// Abattement de succession à défaut d'autre abattement (art. 788 IV).
pub const DEFAULT_SUCCESSION_ALLOWANCE: Cents = 1_594_00;
/// Rangs possibles dans une clause (« à défaut… à défaut… »).
pub const MAX_RANK: u8 = 5;
/// Somme des parts d'un rang : 100 %.
pub const FULL: u32 = 10_000;

/// Un bénéficiaire désigné dans la clause.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beneficiary {
    /// 1 = premier rang, 2 = « à défaut », etc.
    pub rank: u8,
    /// Personne suivie dans Thunes, ou `None` pour un libellé libre
    /// (« mes héritiers », une association, un ami…).
    #[serde(default)]
    pub person_id: Option<i64>,
    #[serde(default)]
    pub label: String,
    /// Lien de parenté avec l'assuré (fixe la fiscalité).
    pub kinship: Kinship,
    /// Part dans le rang, en points de base (10 000 = 100 %).
    pub share_bp: u32,
    /// Pleine propriété, usufruit ou nue-propriété (clause démembrée).
    #[serde(default)]
    pub right: Right,
    /// Date de naissance d'un bénéficiaire libre (pour valoriser un usufruit).
    #[serde(default)]
    pub birth_date: Option<NaiveDate>,
    /// Le bénéficiaire a accepté la clause : elle ne peut plus être changée sans lui.
    #[serde(default)]
    pub accepted: bool,
}

/// Clause bénéficiaire d'un contrat (1:1 avec un compte assurance vie ou PER).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    pub account_id: i64,
    /// Assuré : celui dont le décès déclenche le versement.
    pub insured_id: i64,
    /// Texte exact de la clause, tel que rédigé chez l'assureur.
    #[serde(default)]
    pub clause_text: String,
    /// Primes versées avant / après 70 ans. `None` : déduites des versements cumulés.
    #[serde(default)]
    pub premiums_before_70_cents: Option<Cents>,
    #[serde(default)]
    pub premiums_after_70_cents: Option<Cents>,
    /// Date de la dernière relecture de la clause.
    #[serde(default)]
    pub reviewed_on: Option<NaiveDate>,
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
                return invalid("l'assuré ne peut pas être son propre bénéficiaire au décès".into());
            }
        }
        for rank in self.ranks() {
            let sum = |r: Right| -> u32 {
                self.beneficiaries.iter().filter(|b| b.rank == rank && b.right == r).map(|b| b.share_bp).sum()
            };
            let (pp, us, np) = (sum(Right::PleinePropriete), sum(Right::Usufruit), sum(Right::NuePropriete));
            if pp + us != FULL || pp + np != FULL {
                return invalid(if us + np == 0 {
                    format!("les parts du rang {rank} doivent totaliser 100 % (actuellement {} %)", pp / 100)
                } else {
                    format!(
                        "rang {rank} : pleine propriété + usufruit et pleine propriété + nue-propriété doivent chacun faire 100 %"
                    )
                });
            }
        }
        for p in [self.premiums_before_70_cents, self.premiums_after_70_cents].into_iter().flatten() {
            if p < 0 {
                return invalid("les primes versées ne peuvent pas être négatives".into());
            }
        }
        Ok(())
    }

    /// Rangs utilisés, dans l'ordre.
    pub fn ranks(&self) -> Vec<u8> {
        let mut r: Vec<u8> = self.beneficiaries.iter().map(|b| b.rank).collect();
        r.sort_unstable();
        r.dedup();
        r
    }
}

/// Lien de parenté fiscal entre l'assuré et un bénéficiaire, déduit des relations
/// (toutes définies par rapport à « Moi »).
pub fn kinship_between(insured: &Person, b: &Person) -> Kinship {
    use Relation::*;
    match (insured.relation, b.relation) {
        (Moi, Conjoint) | (Conjoint, Moi) => Kinship::Epoux,
        (Moi | Conjoint, Enfant) | (Enfant, Moi | Conjoint) => Kinship::LigneDirecte,
        (Moi, Parent) | (Parent, Moi) => Kinship::LigneDirecte,
        (Parent, Enfant) => Kinship::PetitEnfant,
        (Enfant, Enfant) => Kinship::FrereSoeur,
        _ => Kinship::Autre,
    }
}

/// Abattement de succession (art. 779 et 788), qui diffère des donations pour les
/// petits-enfants et les tiers. L'époux est exonéré (pas d'abattement utile).
pub fn succession_allowance(k: Kinship) -> Cents {
    match k {
        Kinship::LigneDirecte => 100_000_00,
        Kinship::FrereSoeur => 15_932_00,
        Kinship::NeveuNiece => 7_967_00,
        Kinship::Epoux => 0,
        Kinship::PetitEnfant | Kinship::ArrierePetitEnfant | Kinship::Autre => DEFAULT_SUCCESSION_ALLOWANCE,
    }
}

/// Droits de l'art. 990 I sur une part taxable (après abattement).
pub fn duties_990i(taxable: Cents) -> Cents {
    if taxable <= 0 {
        return 0;
    }
    let low = taxable.min(BRACKET_990I) as f64 * 0.20;
    let high = (taxable - BRACKET_990I).max(0) as f64 * 0.3125;
    (low + high).round() as Cents
}

/// D'où viennent les montants de primes utilisés.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PremiumsSource {
    /// Saisis dans la clause.
    Manuel,
    /// Déduits des versements cumulés et de la date des 70 ans.
    Versements,
    /// Aucun versement connu : toute la valeur est supposée versée avant 70 ans.
    Estime,
}

/// Primes avant / après 70 ans, déduites de l'historique des versements cumulés.
pub fn split_premiums(
    valuations: &[Valuation],
    seventy: Option<NaiveDate>,
    value: Cents,
    date: NaiveDate,
) -> (Cents, Cents, PremiumsSource) {
    let mut vals: Vec<&Valuation> =
        valuations.iter().filter(|v| v.date <= date && v.invested_cents.is_some()).collect();
    vals.sort_by_key(|v| v.date);
    let Some(last) = vals.last() else {
        return (value.max(0), 0, PremiumsSource::Estime);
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
    (before, total - before, PremiumsSource::Versements)
}

/// Contrat avec sa valeur à la date d'estimation.
#[derive(Debug, Clone)]
pub struct ContractInput<'a> {
    pub contract: &'a Contract,
    pub name: String,
    pub kind: AccountKind,
    pub value_cents: Cents,
    pub valuations: &'a [Valuation],
    /// Date de souscription (fiche du compte), pour repérer les contrats anciens.
    pub opened_on: Option<NaiveDate>,
}

/// « Mes héritiers » et ses variantes : la part se répartit entre les héritiers.
pub fn is_heirs_label(label: &str) -> bool {
    let l = label.to_lowercase();
    l.contains("héritier") || l.contains("heritier")
}

/// Identifie un bénéficiaire à travers les contrats d'un même assuré.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct BeneficiaryKey {
    pub person_id: Option<i64>,
    /// Libellé normalisé (vide pour une personne suivie).
    pub label: String,
}

impl BeneficiaryKey {
    fn of(b: &Beneficiary) -> Self {
        match b.person_id {
            Some(id) => Self { person_id: Some(id), label: String::new() },
            None => Self { person_id: None, label: b.label.trim().to_lowercase() },
        }
    }
}

/// Ce que reçoit un bénéficiaire d'un contrat.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShareLine {
    pub key: BeneficiaryKey,
    pub name: String,
    pub right: Right,
    /// Fraction économique du contrat (usufruit et nue-propriété au barème 669).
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
    /// Capital relevant de l'art. 990 I.
    pub base_990i_cents: Cents,
    /// Primes relevant de l'art. 757 B (gains exonérés).
    pub base_757b_cents: Cents,
    /// Rang qui reçoit (le premier dont un bénéficiaire est présent).
    pub rank_used: Option<u8>,
    /// Personne ne peut recevoir : le capital rejoint la succession.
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
    pub base_990i_cents: Cents,
    pub allowance_990i_cents: Cents,
    pub duties_990i_cents: Cents,
    pub base_757b_cents: Cents,
    pub allowance_757b_cents: Cents,
    /// Abattement de succession encore disponible (après donations rappelées).
    pub succession_allowance_cents: Cents,
    pub duties_757b_cents: Cents,
    pub duties_cents: Cents,
    pub net_cents: Cents,
    /// Ce que le bénéficiaire touche réellement : sa part en pleine propriété et,
    /// pour un usufruitier, tout le capital démembré (quasi-usufruit).
    pub cash_cents: Cents,
    /// Nu-propriétaire : créance de restitution sur la succession de l'usufruitier.
    pub restitution_cents: Cents,
    /// Âge, si c'est une personne suivie (alerte bénéficiaire mineur).
    pub age: Option<u32>,
    /// Abattement 990 I non utilisé : ce qu'on peut encore lui transmettre sans droits
    /// par des versements avant 70 ans.
    pub allowance_990i_left_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InsuredEstimate {
    pub insured_id: i64,
    pub age: Option<u32>,
    /// Date des 70 ans de l'assuré.
    pub seventy_on: Option<NaiveDate>,
    pub contracts: Vec<ContractEstimate>,
    pub beneficiaries: Vec<BeneficiaryTotal>,
    pub value_cents: Cents,
    pub to_estate_cents: Cents,
    pub duties_cents: Cents,
    pub net_cents: Cents,
    pub allowance_757b_used_cents: Cents,
    /// Versements encore possibles avant 70 ans sans droits, avec la clause actuelle.
    pub tax_free_room_cents: Option<Cents>,
    pub hints: Vec<String>,
}

fn plus_years(d: NaiveDate, years: u32) -> NaiveDate {
    d.checked_add_months(Months::new(12 * years)).unwrap_or(NaiveDate::MAX)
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

/// Estimation au décès de chaque assuré, à une date.
///
/// `absent` : personnes supposées prédécédées ou qui renoncent (simulation) ; leur
/// part accroît celle des autres bénéficiaires du même rang, ou passe au rang suivant.
pub fn estimate(
    contracts: &[ContractInput<'_>],
    persons: &[Person],
    donations: &[Donation],
    date: NaiveDate,
    absent: &[i64],
) -> Vec<InsuredEstimate> {
    let person = |id: i64| persons.iter().find(|p| p.id == id);
    let mut by_insured: BTreeMap<i64, Vec<&ContractInput<'_>>> = BTreeMap::new();
    for c in contracts {
        by_insured.entry(c.contract.insured_id).or_default().push(c);
    }
    by_insured
        .into_iter()
        .map(|(insured_id, list)| {
            let insured = person(insured_id);
            let age = insured.and_then(|p| p.age_at(date));
            let seventy_on = insured.and_then(|p| p.birth_date).map(|b| plus_years(b, 70));
            let is_present = |b: &Beneficiary| match b.person_id {
                Some(id) => !absent.contains(&id) && person(id).is_some_and(|p| !p.archived),
                None => true,
            };
            let name_of = |b: &Beneficiary| match b.person_id {
                Some(id) => person(id).map_or_else(|| "?".to_string(), |p| p.name.clone()),
                None => b.label.trim().to_string(),
            };

            // bénéficiaire → (nom, lien, base 990 I, base 757 B, poids d'abattement 990 I)
            struct Acc {
                name: String,
                kinship: Kinship,
                gross: f64,
                b990: f64,
                b757: f64,
                weight_990: f64,
                cash: f64,
                restitution: f64,
            }
            let mut acc: BTreeMap<BeneficiaryKey, Acc> = BTreeMap::new();
            let mut estimates = Vec::new();
            let mut hints = Vec::new();

            for c in &list {
                let ct = c.contract;
                let mut warnings = Vec::new();
                let (before, after, source) = match (ct.premiums_before_70_cents, ct.premiums_after_70_cents) {
                    (None, None) => split_premiums(c.valuations, seventy_on, c.value_cents, date),
                    (b, a) => (b.unwrap_or(0), a.unwrap_or(0), PremiumsSource::Manuel),
                };
                let value = c.value_cents.max(0);
                // part du capital issue des primes d'avant 70 ans
                let (base990, base757) = if c.kind == AccountKind::Per {
                    match age {
                        Some(a) if a >= 70 => (0, before + after),
                        _ => (value, 0),
                    }
                } else if before + after > 0 {
                    let v1 = (value as f64 * before as f64 / (before + after) as f64).round() as Cents;
                    (v1, after)
                } else {
                    (value, 0)
                };
                // capital versé hors 990 I / 757 B : gains des primes d'après 70 ans (exonérés)
                if source == PremiumsSource::Estime && age.is_some_and(|a| a >= 70) {
                    warnings.push(
                        "Versements inconnus : tout est supposé versé avant 70 ans. Saisis les primes versées après 70 ans pour une estimation juste."
                            .into(),
                    );
                }
                if insured.and_then(|p| p.birth_date).is_none() {
                    warnings.push("Renseigne la date de naissance de l'assuré (cap des 70 ans, valeur de l'usufruit).".into());
                }

                if let Some(o) = c.opened_on {
                    if o < NaiveDate::from_ymd_opt(1991, 11, 20).expect("date valide") {
                        warnings.push(
                            "Contrat souscrit avant le 20/11/1991 : les primes versées avant le 13/10/1998 sont exonérées et celles versées ensuite relèvent du 990 I quel que soit l'âge. Ce régime n'est pas calculé ici."
                                .into(),
                        );
                    }
                }
                let ranks = ct.ranks();
                let rank_used =
                    ranks.iter().copied().find(|r| ct.beneficiaries.iter().any(|b| b.rank == *r && is_present(b)));
                let mut shares = Vec::new();
                if ct.beneficiaries.is_empty() {
                    warnings.push(
                        "Aucun bénéficiaire renseigné ici. Sans clause, le capital entre dans la succession et perd l'abattement de 152\u{a0}500\u{a0}€ par bénéficiaire (vérifie la clause par défaut des conditions générales)."
                            .into(),
                    );
                } else if ranks.len() == 1 {
                    warnings.push(
                        "Un seul rang : ajoute un bénéficiaire « à défaut » (par exemple « mes héritiers ») au cas où le premier décède avant toi."
                            .into(),
                    );
                }
                for b in ct.beneficiaries.iter().filter(|b| b.person_id.is_some_and(|id| person(id).is_some_and(|p| p.archived))) {
                    warnings.push(format!("{} est archivé(e) : vérifie que la clause est toujours à jour.", name_of(b)));
                }
                if let Some(r) = rank_used {
                    let in_rank: Vec<&Beneficiary> =
                        ct.beneficiaries.iter().filter(|b| b.rank == r && is_present(b)).collect();
                    // valeur de l'usufruit selon l'âge des usufruitiers (moyenne pondérée)
                    let usufructuaries: Vec<&&Beneficiary> = in_rank.iter().filter(|b| b.right == Right::Usufruit).collect();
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
                    // parts présentes, rapportées à 100 % (accroissement entre présents)
                    let total = |r: Right| -> f64 {
                        in_rank.iter().filter(|b| b.right == r).map(|b| f64::from(b.share_bp)).sum()
                    };
                    let (pp, us, np) = (total(Right::PleinePropriete), total(Right::Usufruit), total(Right::NuePropriete));
                    let dismembered = us > 0.0 && np > 0.0;
                    let kids: Vec<&Person> = insured
                        .map(|ins| {
                            persons
                                .iter()
                                .filter(|p| {
                                    p.relation == Relation::Enfant
                                        && !p.archived
                                        && !absent.contains(&p.id)
                                        && p.id != ins.id
                                        && kinship_between(ins, p) == Kinship::LigneDirecte
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    for b in &in_rank {
                        let s = f64::from(b.share_bp);
                        let (fraction, weight) = match b.right {
                            Right::PleinePropriete if dismembered => (s / (pp + us), 1.0),
                            Right::PleinePropriete => (s / pp.max(1.0), 1.0),
                            Right::Usufruit if dismembered => (s / (pp + us) * us_rate, us_rate),
                            Right::NuePropriete if dismembered => (s / (pp + np) * (1.0 - us_rate), 1.0 - us_rate),
                            // démembrement incomplet (l'autre partie est absente) : pleine propriété
                            Right::Usufruit => (s / (pp + us), 1.0),
                            Right::NuePropriete => (s / (pp + np), 1.0),
                        };
                        let right = if dismembered { b.right } else { Right::PleinePropriete };
                        // part de capital touchée / due : l'usufruitier perçoit tout (quasi-usufruit),
                        // le nu-propriétaire détient une créance de restitution du même montant
                        let whole = match right {
                            Right::PleinePropriete => fraction,
                            Right::Usufruit => s / (pp + us),
                            Right::NuePropriete => s / (pp + np),
                        };
                        // « mes héritiers » : réparti entre les enfants de l'assuré, chacun son abattement
                        let heirs = b.person_id.is_none() && is_heirs_label(&b.label);
                        if heirs && kids.is_empty() {
                            warnings.push(
                                "« Mes héritiers » : aucun enfant renseigné, la part est comptée comme un seul bénéficiaire en ligne directe."
                                    .into(),
                            );
                        }
                        let targets: Vec<(BeneficiaryKey, String, Kinship, f64)> = if heirs && !kids.is_empty() {
                            let n = kids.len() as f64;
                            kids.iter()
                                .map(|k| {
                                    (
                                        BeneficiaryKey { person_id: Some(k.id), label: String::new() },
                                        k.name.clone(),
                                        Kinship::LigneDirecte,
                                        1.0 / n,
                                    )
                                })
                                .collect()
                        } else {
                            vec![(BeneficiaryKey::of(b), name_of(b), b.kinship, 1.0)]
                        };
                        for (key, name, kinship, part) in targets {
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
                                b990: 0.0,
                                b757: 0.0,
                                weight_990: 0.0,
                                cash: 0.0,
                                restitution: 0.0,
                            });
                            e.gross += gross;
                            e.b990 += base990 as f64 * f;
                            e.b757 += base757 as f64 * f;
                            e.weight_990 = e.weight_990.max(weight);
                            match right {
                                Right::NuePropriete => e.restitution += value as f64 * whole * part,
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
                    value_cents: value,
                    premiums_before_70_cents: before,
                    premiums_after_70_cents: after,
                    premiums_source: source,
                    base_990i_cents: base990,
                    base_757b_cents: base757,
                    rank_used,
                    to_estate,
                    shares,
                    warnings,
                });
            }

            // 757 B : abattement global partagé entre bénéficiaires taxables
            let taxable_757: f64 = acc.values().filter(|a| a.kinship != Kinship::Epoux).map(|a| a.b757).sum();
            let allowance_757 = (ALLOWANCE_757B as f64).min(taxable_757);
            let mut totals: Vec<BeneficiaryTotal> = acc
                .into_iter()
                .map(|(key, a)| {
                    let exempt = a.kinship == Kinship::Epoux;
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
                        let allow = if taxable_757 > 0.0 { (allowance_757 * a.b757 / taxable_757).round() as Cents } else { 0 };
                        // donations de l'assuré à ce bénéficiaire encore dans le rappel fiscal
                        let recalled = key
                            .person_id
                            .map(|id| {
                                let pair: Vec<&Donation> =
                                    donations.iter().filter(|d| d.donor_id == insured_id && d.donee_id == id).collect();
                                recall(&pair, date).taxable
                            })
                            .unwrap_or(0);
                        let allowance = succession_allowance(a.kinship);
                        let allowance_left = (allowance - recalled).max(0);
                        let excess_before = (recalled - allowance).max(0);
                        let taxable_now = ((b757 - allow).max(0) - allowance_left).max(0);
                        let duties = a.kinship.duties_cents(excess_before + taxable_now)
                            - a.kinship.duties_cents(excess_before);
                        (allow, allowance_left, duties)
                    };
                    let duties = duties990 + duties757;
                    let gross = a.gross.round() as Cents;
                    let age = key.person_id.and_then(|id| person(id)).and_then(|p| p.age_at(date));
                    BeneficiaryTotal {
                        key,
                        name: a.name,
                        kinship: a.kinship,
                        exempt,
                        gross_cents: gross,
                        base_990i_cents: b990,
                        allowance_990i_cents: used990,
                        duties_990i_cents: duties990,
                        base_757b_cents: b757,
                        allowance_757b_cents: allow757,
                        succession_allowance_cents: succ_left,
                        duties_757b_cents: duties757,
                        duties_cents: duties,
                        net_cents: gross - duties,
                        cash_cents: a.cash.round() as Cents,
                        restitution_cents: a.restitution.round() as Cents,
                        age,
                        allowance_990i_left_cents: if exempt { 0 } else { (allowance990 - b990).max(0) },
                    }
                })
                .collect();
            totals.sort_by(|a, b| b.gross_cents.cmp(&a.gross_cents));

            let value: Cents = estimates.iter().map(|e| e.value_cents).sum();
            let to_estate: Cents = estimates.iter().filter(|e| e.to_estate).map(|e| e.value_cents).sum();
            let duties: Cents = totals.iter().map(|t| t.duties_cents).sum();

            // bénéficiaires mineurs
            for t in totals.iter().filter(|t| t.age.is_some_and(|a| a < 18) && t.gross_cents > 0) {
                hints.push(format!(
                    "{} est mineur(e) : le capital serait géré par son administrateur légal jusqu'à sa majorité. La clause peut désigner un tiers administrateur (art. 384 du Code civil).",
                    t.name
                ));
            }

            // versements encore possibles sans droits avant 70 ans : le premier
            // bénéficiaire taxable à épuiser son abattement fixe la limite
            let base990_total: Cents = estimates.iter().filter(|e| !e.to_estate).map(|e| e.base_990i_cents).sum();
            let tax_free_room = (age.is_some_and(|a| a < 70) && base990_total > 0)
                .then(|| {
                    totals
                        .iter()
                        .filter(|t| !t.exempt && t.base_990i_cents > 0)
                        .map(|t| {
                            let share = t.base_990i_cents as f64 / base990_total as f64;
                            (t.allowance_990i_left_cents as f64 / share).round() as Cents
                        })
                        .min()
                })
                .flatten();

            // pistes d'optimisation, en langage simple
            if let (Some(a), Some(s)) = (age, seventy_on) {
                if let Some(room) = tax_free_room.filter(|r| *r > 0) {
                    hints.push(format!(
                        "Jusqu'au {} (70 ans), tu peux encore verser environ {} sur ces contrats sans que tes bénéficiaires paient de droits, avec la clause actuelle.",
                        s.format("%d/%m/%Y"),
                        money(room)
                    ));
                }
                if a >= 70 {
                    hints.push(
                        "Après 70 ans, les gains des nouveaux versements sont exonérés de droits (les prélèvements sociaux restent dus) : seules les primes sont taxées au-delà de 30\u{a0}500\u{a0}€ au total, et l'abattement personnel de succession est partagé avec le reste de l'héritage."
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
                && !list.iter().any(|c| c.contract.beneficiaries.iter().any(|b| b.right != Right::PleinePropriete))
                && persons.iter().any(|p| p.relation == Relation::Conjoint && !p.archived)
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
                age,
                seventy_on,
                contracts: estimates,
                value_cents: value,
                to_estate_cents: to_estate,
                duties_cents: duties,
                net_cents: value - to_estate - duties,
                allowance_757b_used_cents: allowance_757.round() as Cents,
                tax_free_room_cents: tax_free_room,
                beneficiaries: totals,
                hints,
            }
        })
        .collect()
}

/// Clause type proposée par les assureurs, sur les personnes suivies.
pub fn standard_clause(insured: &Person, persons: &[Person]) -> Vec<Beneficiary> {
    let alive: Vec<&Person> = persons.iter().filter(|p| !p.archived && p.id != insured.id).collect();
    let spouse = alive.iter().find(|p| kinship_between(insured, p) == Kinship::Epoux);
    let kids: Vec<&&Person> = alive.iter().filter(|p| kinship_between(insured, p) == Kinship::LigneDirecte
        && matches!(p.relation, Relation::Enfant)).collect();
    let mut out = Vec::new();
    let mut rank = 1;
    if let Some(s) = spouse {
        out.push(Beneficiary {
            rank,
            person_id: Some(s.id),
            label: String::new(),
            kinship: Kinship::Epoux,
            share_bp: FULL,
            right: Right::PleinePropriete,
            birth_date: None,
            accepted: false,
        });
        rank += 1;
    }
    if !kids.is_empty() {
        out.extend(split_equally(&kids, rank, Kinship::LigneDirecte, Right::PleinePropriete));
        rank += 1;
    }
    out.push(Beneficiary {
        rank,
        person_id: None,
        label: "Mes héritiers".into(),
        kinship: Kinship::LigneDirecte,
        share_bp: FULL,
        right: Right::PleinePropriete,
        birth_date: None,
        accepted: false,
    });
    out
}

fn split_equally(people: &[&&Person], rank: u8, kinship: Kinship, right: Right) -> Vec<Beneficiary> {
    let n = people.len() as u32;
    people
        .iter()
        .enumerate()
        .map(|(i, p)| Beneficiary {
            rank,
            person_id: Some(p.id),
            label: String::new(),
            kinship,
            // le premier absorbe l'arrondi pour totaliser 100 %
            share_bp: FULL / n + if i == 0 { FULL % n } else { 0 },
            right,
            birth_date: None,
            accepted: false,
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
        }
    }

    fn family() -> Vec<Person> {
        vec![
            person(1, Relation::Moi, "1966-06-01"),
            person(2, Relation::Conjoint, "1966-01-01"),
            person(3, Relation::Enfant, "1995-01-01"),
            person(4, Relation::Enfant, "1998-01-01"),
        ]
    }

    fn ben(rank: u8, id: i64, kinship: Kinship, share_bp: u32, right: Right) -> Beneficiary {
        Beneficiary { rank, person_id: Some(id), label: String::new(), kinship, share_bp, right, birth_date: None, accepted: false }
    }

    fn contract(beneficiaries: Vec<Beneficiary>) -> Contract {
        Contract {
            account_id: 10,
            insured_id: 1,
            clause_text: String::new(),
            premiums_before_70_cents: None,
            premiums_after_70_cents: None,
            reviewed_on: None,
            beneficiaries,
        }
    }

    fn input<'a>(c: &'a Contract, value: Cents, vals: &'a [Valuation]) -> ContractInput<'a> {
        ContractInput {
            contract: c,
            name: "AV".into(),
            kind: AccountKind::AssuranceVie,
            value_cents: value,
            valuations: vals,
            opened_on: None,
        }
    }

    #[test]
    fn scale_990i() {
        assert_eq!(duties_990i(0), 0);
        assert_eq!(duties_990i(100_000_00), 20_000_00);
        // 700 000 à 20 % + 100 000 à 31,25 %
        assert_eq!(duties_990i(800_000_00), 140_000_00 + 31_250_00);
    }

    #[test]
    fn two_children_before_70() {
        let c = contract(vec![
            ben(1, 3, Kinship::LigneDirecte, 5_000, Right::PleinePropriete),
            ben(1, 4, Kinship::LigneDirecte, 5_000, Right::PleinePropriete),
        ]);
        c.validate().unwrap();
        let est = &estimate(&[input(&c, 500_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
        assert_eq!(est.beneficiaries.len(), 2);
        let b = &est.beneficiaries[0];
        assert_eq!(b.gross_cents, 250_000_00);
        assert_eq!(b.allowance_990i_cents, 152_500_00);
        // (250 000 − 152 500) × 20 %
        assert_eq!(b.duties_990i_cents, 19_500_00);
        assert_eq!(est.duties_cents, 39_000_00);
        assert_eq!(est.net_cents, 500_000_00 - 39_000_00);
    }

    #[test]
    fn spouse_exempt_and_renunciation() {
        let c = contract(vec![
            ben(1, 2, Kinship::Epoux, FULL, Right::PleinePropriete),
            ben(2, 3, Kinship::LigneDirecte, 5_000, Right::PleinePropriete),
            ben(2, 4, Kinship::LigneDirecte, 5_000, Right::PleinePropriete),
        ]);
        let inputs = [input(&c, 400_000_00, &[])];
        let est = &estimate(&inputs, &family(), &[], d("2026-12-04"), &[])[0];
        assert_eq!(est.duties_cents, 0);
        assert_eq!(est.contracts[0].rank_used, Some(1));
        assert!(!est.hints.is_empty());
        // le conjoint renonce : les enfants reçoivent 200 000 € chacun
        let est = &estimate(&inputs, &family(), &[], d("2026-12-04"), &[2])[0];
        assert_eq!(est.contracts[0].rank_used, Some(2));
        assert_eq!(est.duties_cents, 2 * 9_500_00);
    }

    #[test]
    fn dismembered_clause_splits_allowance() {
        // conjoint né en 1966 : 60 ans au 04/12/2026 → usufruit 50 %
        let c = contract(vec![
            ben(1, 2, Kinship::Epoux, FULL, Right::Usufruit),
            ben(1, 3, Kinship::LigneDirecte, 5_000, Right::NuePropriete),
            ben(1, 4, Kinship::LigneDirecte, 5_000, Right::NuePropriete),
        ]);
        c.validate().unwrap();
        let est = &estimate(&[input(&c, 1_000_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
        let kid = est.beneficiaries.iter().find(|b| b.key.person_id == Some(3)).unwrap();
        assert_eq!(kid.gross_cents, 250_000_00);
        // abattement réparti : 152 500 × 50 %
        assert_eq!(kid.allowance_990i_cents, 76_250_00);
        assert_eq!(kid.duties_990i_cents, 34_750_00);
        let spouse = est.beneficiaries.iter().find(|b| b.key.person_id == Some(2)).unwrap();
        assert!(spouse.exempt);
        assert_eq!(spouse.duties_cents, 0);
    }

    #[test]
    fn premiums_after_70_use_757b() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1950-01-01"));
        let vals = [
            Valuation { id: 1, account_id: 10, date: d("2019-06-01"), value_cents: 100_000_00, source: "m".into(), invested_cents: Some(100_000_00) },
            Valuation { id: 2, account_id: 10, date: d("2026-01-01"), value_cents: 200_000_00, source: "m".into(), invested_cents: Some(160_000_00) },
        ];
        let c = contract(vec![ben(1, 3, Kinship::LigneDirecte, FULL, Right::PleinePropriete)]);
        let est = &estimate(&[input(&c, 200_000_00, &vals)], &persons, &[], d("2026-12-04"), &[])[0];
        let ce = &est.contracts[0];
        assert_eq!(ce.premiums_source, PremiumsSource::Versements);
        assert_eq!((ce.premiums_before_70_cents, ce.premiums_after_70_cents), (100_000_00, 60_000_00));
        assert_eq!(ce.base_990i_cents, 125_000_00);
        assert_eq!(ce.base_757b_cents, 60_000_00);
        let b = &est.beneficiaries[0];
        assert_eq!(b.duties_990i_cents, 0);
        // 60 000 − 30 500 = 29 500, sous l'abattement de succession de 100 000 €
        assert_eq!(b.allowance_757b_cents, 30_500_00);
        assert_eq!(b.duties_757b_cents, 0);
    }

    #[test]
    fn after_70_with_recalled_gifts() {
        let mut persons = family();
        persons[0].birth_date = Some(d("1950-01-01"));
        let mut c = contract(vec![ben(1, 3, Kinship::LigneDirecte, FULL, Right::PleinePropriete)]);
        c.premiums_before_70_cents = Some(0);
        c.premiums_after_70_cents = Some(80_500_00);
        let gift = Donation {
            id: 1,
            date: d("2020-01-01"),
            donor_id: 1,
            donee_id: 3,
            kind: crate::transmission::DonationKind::DonManuel,
            kinship: Kinship::LigneDirecte,
            value_cents: 100_000_00,
            right: Right::PleinePropriete,
            account_id: None,
            duties_paid_cents: None,
            note: String::new(),
        };
        let est = &estimate(&[input(&c, 90_000_00, &[])], &persons, &[gift], d("2026-12-04"), &[])[0];
        let b = &est.beneficiaries[0];
        // abattement de 100 000 € consommé par la donation : 50 000 € taxés au barème
        assert_eq!(b.succession_allowance_cents, 0);
        assert_eq!(b.duties_757b_cents, Kinship::LigneDirecte.duties_cents(50_000_00));
    }

    #[test]
    fn no_clause_goes_to_estate() {
        let c = contract(vec![]);
        let est = &estimate(&[input(&c, 50_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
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
            kinship: Kinship::LigneDirecte,
            share_bp: FULL,
            right: Right::PleinePropriete,
            birth_date: None,
            accepted: false,
        }]);
        c.validate().unwrap();
        let est = &estimate(&[input(&c, 400_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
        // deux enfants, chacun son abattement : 2 × (200 000 − 152 500) × 20 %
        assert_eq!(est.beneficiaries.len(), 2);
        assert_eq!(est.duties_cents, 2 * 9_500_00);
        c.beneficiaries[0].label = "Association".into();
        let est = &estimate(&[input(&c, 400_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
        assert_eq!(est.beneficiaries.len(), 1);
    }

    #[test]
    fn quasi_usufruct_and_room() {
        let c = contract(vec![
            ben(1, 2, Kinship::Epoux, FULL, Right::Usufruit),
            ben(1, 3, Kinship::LigneDirecte, FULL, Right::NuePropriete),
        ]);
        // usufruit 50 % : l'enfant est taxé sur 50 000 €, abattement 76 250 €
        let est = &estimate(&[input(&c, 100_000_00, &[])], &family(), &[], d("2026-12-04"), &[])[0];
        let spouse = est.beneficiaries.iter().find(|b| b.key.person_id == Some(2)).unwrap();
        let kid = est.beneficiaries.iter().find(|b| b.key.person_id == Some(3)).unwrap();
        assert_eq!(spouse.cash_cents, 100_000_00);
        assert_eq!(kid.cash_cents, 0);
        assert_eq!(kid.restitution_cents, 100_000_00);
        assert_eq!(kid.gross_cents, 50_000_00);
        // reste 26 250 € d'abattement sur une part taxée de 50 % : 52 500 € versables
        assert_eq!(est.tax_free_room_cents, Some(52_500_00));
    }

    #[test]
    fn validation() {
        let bad = contract(vec![ben(1, 3, Kinship::LigneDirecte, 6_000, Right::PleinePropriete)]);
        assert!(bad.validate().is_err());
        let me = contract(vec![ben(1, 1, Kinship::Autre, FULL, Right::PleinePropriete)]);
        assert!(me.validate().is_err());
        let p = family();
        let std = standard_clause(&p[0], &p);
        let c = contract(std);
        c.validate().unwrap();
        assert_eq!(c.ranks(), vec![1, 2, 3]);
    }
}
