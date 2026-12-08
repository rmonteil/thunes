//! Custom categories ("Cantine" under Children, "Ménage" under Housing,
//! "Rémunération Malt" under self-employment income…).
//!
//! Like Monarch's or Copilot's groups, a user-defined category is always
//! filed under a Thunes category (its "parent"): every engine (budget,
//! savings rate, income tax, joint account…) counts the transaction in the
//! parent and stays correct; the Transactions page, the rules, the split
//! and the budget additionally show the breakdown per custom category.
//!
//! A transaction, a split share or a rule carries the id of its custom
//! category next to its category (`custom`). Deleting a custom category
//! moves its transactions back to the parent; changing its parent moves
//! them there.

use serde::{Deserialize, Serialize};

use super::categorize::{OpCategory, Rule};
use crate::{Error, Result};

/// Prefix of custom category keys: "perso:7".
pub const CUSTOM_PREFIX: &str = "perso:";
/// Maximum length of a name.
pub const NAME_MAX: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCategory {
    pub id: u32,
    pub name: String,
    /// Thunes category it is filed under (an expense or an income).
    pub parent: OpCategory,
}

pub fn custom_key(id: u32) -> String {
    format!("{CUSTOM_PREFIX}{id}")
}

pub fn parse_custom_key(key: &str) -> Option<u32> {
    key.strip_prefix(CUSTOM_PREFIX)?.parse().ok()
}

/// Category (and custom category) designated by a UI key:
/// "depense:sante", "epargne" or "perso:7".
pub fn resolve_key(key: &str, customs: &[CustomCategory]) -> Option<(OpCategory, Option<u32>)> {
    match parse_custom_key(key) {
        Some(id) => customs
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.parent, Some(c.id))),
        None => crate::ledger::parse_category_key(key).map(|c| (c, None)),
    }
}

/// A custom category only makes sense under an expense or an income.
fn check_parent(parent: &OpCategory) -> Result<()> {
    match parent {
        OpCategory::Expense(_) | OpCategory::Income(_) => Ok(()),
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

/// Adds (`id` absent) or updates a custom category. Returns the updated list
/// and the saved category. Two categories cannot have the same name (case
/// and accents ignored).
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

/// Rules after the parent change (`Some`) or the deletion (`None`) of custom
/// category `id`: the rule follows the new parent, or falls back to the old
/// parent without a custom category.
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
        let children = OpCategory::Expense(ExpenseKind::Children);
        let (l, c) = upsert(&[], None, "  Cantine   scolaire ", children).unwrap();
        assert_eq!((c.id, c.name.as_str()), (1, "Cantine scolaire"));
        let (l, c2) = upsert(
            &l,
            None,
            "Malt",
            OpCategory::Income(IncomeKind::SelfEmployed),
        )
        .unwrap();
        assert_eq!(c2.id, 2);
        assert!(upsert(&l, None, "cantine SCOLAIRE", children).is_err());
        assert!(upsert(&l, None, "", children).is_err());
        assert!(upsert(&l, None, "Livret", OpCategory::Savings).is_err());
        // Renaming while keeping one's own name is allowed.
        let (l, c) = upsert(&l, Some(1), "Cantine Scolaire", children).unwrap();
        assert_eq!(c.name, "Cantine Scolaire");
        assert_eq!(l.len(), 2);
        assert_eq!(resolve_key("perso:2", &l), Some((c2.parent, Some(2))));
        assert_eq!(resolve_key("perso:9", &l), None);
        assert_eq!(resolve_key("depense:enfants", &l), Some((children, None)));
    }
}
