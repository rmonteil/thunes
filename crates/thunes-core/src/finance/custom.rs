//! Catégories personnalisées (« Cantine » dans Enfants, « Ménage » dans
//! Logement, « Rémunération Malt » dans les revenus d'indépendant…).
//!
//! Comme les groupes de Monarch ou de Copilot, une catégorie à soi est toujours
//! rangée sous une catégorie de Thunes (son « parent ») : tous les moteurs
//! (budget, taux d'épargne, impôt, compte commun…) comptent l'opération dans
//! le parent et restent justes ; la page Opérations, les règles, la ventilation
//! et le budget montrent en plus le détail par catégorie personnalisée.
//!
//! Une opération, une part de ventilation ou une règle porte l'identifiant de
//! sa catégorie personnalisée à côté de sa catégorie (`custom`). Supprimer une
//! catégorie personnalisée ramène ses opérations dans le parent ; changer son
//! parent les y déplace.

use serde::{Deserialize, Serialize};

use super::categorize::{OpCategory, Rule};
use crate::{Error, Result};

/// Préfixe des clés de catégories personnalisées : « perso:7 ».
pub const CUSTOM_PREFIX: &str = "perso:";
/// Longueur maximale d'un nom.
pub const NAME_MAX: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCategory {
    pub id: u32,
    pub name: String,
    /// Catégorie de Thunes sous laquelle elle est rangée (une dépense ou un revenu).
    pub parent: OpCategory,
}

pub fn custom_key(id: u32) -> String {
    format!("{CUSTOM_PREFIX}{id}")
}

pub fn parse_custom_key(key: &str) -> Option<u32> {
    key.strip_prefix(CUSTOM_PREFIX)?.parse().ok()
}

/// Catégorie (et catégorie personnalisée) désignée par une clé de l'interface :
/// « depense:sante », « epargne » ou « perso:7 ».
pub fn resolve_key(key: &str, customs: &[CustomCategory]) -> Option<(OpCategory, Option<u32>)> {
    match parse_custom_key(key) {
        Some(id) => customs
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.parent, Some(c.id))),
        None => crate::ledger::parse_category_key(key).map(|c| (c, None)),
    }
}

/// Une catégorie personnalisée n'a de sens que sous une dépense ou un revenu.
fn check_parent(parent: &OpCategory) -> Result<()> {
    match parent {
        OpCategory::Depense(_) | OpCategory::Revenu(_) => Ok(()),
        _ => Err(Error::Invalid(
            "range ta catégorie sous une dépense ou un revenu".into(),
        )),
    }
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err(Error::Invalid("donne un nom à ta catégorie".into()));
    }
    if n.chars().count() > NAME_MAX {
        return Err(Error::Invalid(format!(
            "nom trop long : {NAME_MAX} caractères au plus"
        )));
    }
    Ok(n)
}

/// Ajoute (`id` absent) ou modifie une catégorie personnalisée. Rend la liste
/// à jour et la catégorie enregistrée. Deux catégories ne peuvent pas porter
/// le même nom (majuscules et accents ignorés).
pub fn upsert(
    customs: &[CustomCategory],
    id: Option<u32>,
    name: &str,
    parent: OpCategory,
) -> Result<(Vec<CustomCategory>, CustomCategory)> {
    check_parent(&parent)?;
    let name = clean_name(name)?;
    let norm = super::categorize::normalize(&name);
    if customs
        .iter()
        .any(|c| Some(c.id) != id && super::categorize::normalize(&c.name) == norm)
    {
        return Err(Error::Invalid(format!(
            "tu as déjà une catégorie « {name} »"
        )));
    }
    let mut out = customs.to_vec();
    let saved = match id {
        Some(id) => {
            let c = out
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or_else(|| Error::Invalid("cette catégorie n'existe plus".into()))?;
            c.name = name;
            c.parent = parent;
            c.clone()
        }
        None => {
            let c = CustomCategory {
                id: customs.iter().map(|c| c.id).max().unwrap_or(0) + 1,
                name,
                parent,
            };
            out.push(c.clone());
            c
        }
    };
    Ok((out, saved))
}

/// Règles après le changement de parent (`Some`) ou la suppression (`None`)
/// de la catégorie personnalisée `id` : la règle suit le nouveau parent, ou
/// revient à l'ancien parent sans catégorie personnalisée.
pub fn retarget_rules(rules: &[Rule], id: u32, parent: Option<OpCategory>) -> Vec<Rule> {
    rules
        .iter()
        .cloned()
        .map(|mut r| {
            if r.custom == Some(id) {
                match parent {
                    Some(p) => r.category = p,
                    None => r.custom = None,
                }
            }
            for s in &mut r.shares {
                if s.custom == Some(id) {
                    match parent {
                        Some(p) => s.category = p,
                        None => s.custom = None,
                    }
                }
            }
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::profile::{ExpenseKind, IncomeKind};

    #[test]
    fn upsert_names_parents_and_keys() {
        let enfants = OpCategory::Depense(ExpenseKind::Enfants);
        let (l, c) = upsert(&[], None, "  Cantine   scolaire ", enfants).unwrap();
        assert_eq!((c.id, c.name.as_str()), (1, "Cantine scolaire"));
        let (l, c2) = upsert(
            &l,
            None,
            "Malt",
            OpCategory::Revenu(IncomeKind::Independant),
        )
        .unwrap();
        assert_eq!(c2.id, 2);
        assert!(upsert(&l, None, "cantine SCOLAIRE", enfants).is_err());
        assert!(upsert(&l, None, "", enfants).is_err());
        assert!(upsert(&l, None, "Livret", OpCategory::Epargne).is_err());
        // Renommer en gardant son propre nom est permis.
        let (l, c) = upsert(&l, Some(1), "Cantine Scolaire", enfants).unwrap();
        assert_eq!(c.name, "Cantine Scolaire");
        assert_eq!(l.len(), 2);
        assert_eq!(resolve_key("perso:2", &l), Some((c2.parent, Some(2))));
        assert_eq!(resolve_key("perso:9", &l), None);
        assert_eq!(resolve_key("depense:enfants", &l), Some((enfants, None)));
    }
}
