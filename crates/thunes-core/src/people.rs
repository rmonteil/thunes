//! Personnes du foyer (ou extérieures) et titulaires des comptes.
//!
//! Chaque compte ou bien appartient à une ou plusieurs personnes, avec une
//! quote-part en points de base (10 000 = 100 %). Un compte joint 50/50 a deux
//! titulaires à 5 000. La somme peut être inférieure à 100 % : le reste
//! appartient à quelqu'un qu'on ne suit pas (ex. un bien acheté avec un tiers).
//!
//! Un compte sans titulaire enregistré appartient entièrement à « Moi ».
//!
//! Le **périmètre** (`Scope`) dit quelles personnes et quels types de
//! patrimoine on regarde. Le poids d'un compte dans ce périmètre est la somme
//! des quote-parts des personnes sélectionnées (0 si son type est exclu).

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{Account, Category};

/// 100 % en points de base.
pub const FULL_SHARE: u32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Moi,
    Conjoint,
    Enfant,
    Parent,
    Autre,
}

impl Relation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Moi => "moi",
            Self::Conjoint => "conjoint",
            Self::Enfant => "enfant",
            Self::Parent => "parent",
            Self::Autre => "autre",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "moi" => Self::Moi,
            "conjoint" => Self::Conjoint,
            "enfant" => Self::Enfant,
            "parent" => Self::Parent,
            _ => Self::Autre,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub relation: Relation,
    pub birth_date: Option<NaiveDate>,
    /// Couleur d'avatar (#rrggbb), choisie automatiquement si absente.
    pub color: Option<String>,
    /// Fait partie du foyer (périmètre par défaut). Faux pour un tiers
    /// (frère, ex-conjoint…) avec qui on partage un compte ou un bien.
    pub in_household: bool,
    pub archived: bool,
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
}

fn yes() -> bool {
    true
}

impl Person {
    /// Âge révolu à une date.
    pub fn age_at(&self, date: NaiveDate) -> Option<u32> {
        date.years_since(self.birth_date?)
    }
}

/// Titulaire d'un compte avec sa quote-part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub person_id: i64,
    /// Quote-part en points de base (10 000 = 100 %).
    pub share_bp: u32,
}

/// Ce que l'on regarde : quelles personnes, quels types de patrimoine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    /// Personnes retenues ; vide = tout le foyer.
    #[serde(default)]
    pub persons: Vec<i64>,
    /// Familles de patrimoine retenues ; vide = toutes.
    #[serde(default)]
    pub categories: Vec<Category>,
}

impl Scope {
    pub fn is_everything(&self) -> bool {
        self.persons.is_empty() && self.categories.is_empty()
    }

    /// Identifiants des personnes effectivement retenues.
    pub fn resolve_persons(&self, persons: &[Person]) -> Vec<i64> {
        if self.persons.is_empty() {
            persons.iter().filter(|p| p.in_household).map(|p| p.id).collect()
        } else {
            self.persons.clone()
        }
    }

    pub fn includes_category(&self, c: Category) -> bool {
        self.categories.is_empty() || self.categories.contains(&c)
    }
}

/// Titulaires de chaque compte. Un compte absent appartient à 100 % à « Moi ».
#[derive(Debug, Clone, Default)]
pub struct Ownership {
    pub owners: HashMap<i64, Vec<Owner>>,
    /// La personne « Moi », titulaire par défaut.
    pub default_person: i64,
}

impl Ownership {
    pub fn owners_of(&self, account_id: i64) -> Vec<Owner> {
        match self.owners.get(&account_id) {
            Some(o) if !o.is_empty() => o.clone(),
            _ => vec![Owner { person_id: self.default_person, share_bp: FULL_SHARE }],
        }
    }

    /// Part (0..1) d'un compte qui revient aux personnes données.
    pub fn share_of(&self, account_id: i64, persons: &[i64]) -> f64 {
        let bp: u32 = self
            .owners_of(account_id)
            .iter()
            .filter(|o| persons.contains(&o.person_id))
            .map(|o| o.share_bp)
            .sum();
        f64::from(bp.min(FULL_SHARE)) / f64::from(FULL_SHARE)
    }

    /// Poids de chaque compte dans le périmètre (0..1). Un compte exclu vaut 0.
    pub fn weights(&self, accounts: &[Account], persons: &[Person], scope: &Scope) -> HashMap<i64, f64> {
        let selected = scope.resolve_persons(persons);
        accounts
            .iter()
            .map(|a| {
                let w = if scope.includes_category(a.kind.category()) {
                    self.share_of(a.id, &selected)
                } else {
                    0.0
                };
                (a.id, w)
            })
            .collect()
    }
}

/// Vérifie une liste de titulaires : au moins un, pas de doublon, total ≤ 100 %.
pub fn validate_owners(owners: &[Owner]) -> crate::Result<()> {
    let invalid = |m: &str| Err(crate::Error::Invalid(m.into()));
    if owners.is_empty() {
        return invalid("un compte doit avoir au moins un titulaire");
    }
    if owners.iter().any(|o| o.share_bp == 0) {
        return invalid("chaque titulaire doit avoir une quote-part positive");
    }
    let total: u32 = owners.iter().map(|o| o.share_bp).sum();
    if total > FULL_SHARE {
        return invalid("le total des quote-parts dépasse 100 %");
    }
    let mut ids: Vec<i64> = owners.iter().map(|o| o.person_id).collect();
    ids.sort_unstable();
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
            person(1, Relation::Moi, true),
            person(2, Relation::Conjoint, true),
            person(3, Relation::Enfant, true),
            person(4, Relation::Autre, false), // frère, hors foyer
        ];
        let accounts = [
            acc(10, AccountKind::Pea),          // à moi (aucun titulaire enregistré)
            acc(11, AccountKind::CompteCourant), // joint 50/50 avec conjoint
            acc(12, AccountKind::LivretA),      // livret de l'enfant
            acc(13, AccountKind::Immobilier),   // 50 % moi, 50 % frère
        ];
        let o = |p, s| Owner { person_id: p, share_bp: s };
        let ownership = Ownership {
            default_person: 1,
            owners: HashMap::from([
                (11, vec![o(1, 5_000), o(2, 5_000)]),
                (12, vec![o(3, 10_000)]),
                (13, vec![o(1, 5_000), o(4, 5_000)]),
            ]),
        };

        let foyer = ownership.weights(&accounts, &persons, &Scope::default());
        assert_eq!(foyer[&10], 1.0);
        assert_eq!(foyer[&11], 1.0);
        assert_eq!(foyer[&12], 1.0);
        assert_eq!(foyer[&13], 0.5); // la part du frère n'est pas au foyer

        let moi = ownership.weights(&accounts, &persons, &Scope { persons: vec![1], categories: vec![] });
        assert_eq!((moi[&10], moi[&11], moi[&12], moi[&13]), (1.0, 0.5, 0.0, 0.5));

        let enfant_et_moi_livrets = ownership.weights(
            &accounts,
            &persons,
            &Scope { persons: vec![1, 3], categories: vec![Category::EpargneReglementee] },
        );
        assert_eq!(
            (enfant_et_moi_livrets[&10], enfant_et_moi_livrets[&12], enfant_et_moi_livrets[&13]),
            (0.0, 1.0, 0.0)
        );
    }

    #[test]
    fn owners_validation() {
        let o = |p, s| Owner { person_id: p, share_bp: s };
        assert!(validate_owners(&[o(1, 10_000)]).is_ok());
        assert!(validate_owners(&[o(1, 3_000)]).is_ok()); // reste à un tiers
        assert!(validate_owners(&[]).is_err());
        assert!(validate_owners(&[o(1, 6_000), o(2, 6_000)]).is_err());
        assert!(validate_owners(&[o(1, 5_000), o(1, 5_000)]).is_err());
        assert!(validate_owners(&[o(1, 0)]).is_err());
    }
}
