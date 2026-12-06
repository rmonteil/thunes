//! Catégories personnalisées : enregistrement, changement de parent et
//! suppression, avec les opérations, parts de ventilation et règles qui s'y
//! rattachent (voir `finance::custom`).

use rusqlite::params;

use super::Store;
use super::operations::{category_json, parse_category, parse_custom, parse_splits};
use crate::error::{Error, Result};
use crate::finance::categorize::OpCategory;
use crate::finance::custom::{self, CustomCategory};

impl Store {
    pub fn custom_categories(&self) -> Result<Vec<CustomCategory>> {
        Ok(self.finance_profile()?.custom_categories)
    }

    /// Ajoute (`id` absent) ou modifie une catégorie personnalisée. Changer son
    /// parent y déplace ses opérations, parts de ventilation et règles.
    pub fn save_custom_category(
        &self,
        id: Option<u32>,
        name: &str,
        parent: OpCategory,
    ) -> Result<CustomCategory> {
        let mut profile = self.finance_profile()?;
        let before = id.and_then(|i| {
            profile
                .custom_categories
                .iter()
                .find(|c| c.id == i)
                .cloned()
        });
        let (list, saved) = custom::upsert(&profile.custom_categories, id, name, parent)?;
        profile.custom_categories = list;
        if before.is_some_and(|b| b.parent != parent) {
            profile.category_rules =
                custom::retarget_rules(&profile.category_rules, saved.id, Some(parent));
            self.retarget_custom_ops(saved.id, Some(parent))?;
        }
        self.save_finance_profile(&profile)?;
        Ok(saved)
    }

    /// Supprime une catégorie personnalisée : ses opérations, parts et règles
    /// reviennent dans la catégorie parente. Rend le nombre d'opérations touchées.
    pub fn delete_custom_category(&self, id: u32) -> Result<usize> {
        let mut profile = self.finance_profile()?;
        if !profile.custom_categories.iter().any(|c| c.id == id) {
            return Err(Error::Invalid("cette catégorie n'existe plus".into()));
        }
        let n = self.retarget_custom_ops(id, None)?;
        profile.category_rules = custom::retarget_rules(&profile.category_rules, id, None);
        profile.custom_categories.retain(|c| c.id != id);
        self.save_finance_profile(&profile)?;
        Ok(n)
    }

    /// Nombre d'opérations rangées (en tout ou pour une part) dans chaque
    /// catégorie personnalisée.
    pub fn custom_category_counts(&self) -> Result<std::collections::BTreeMap<u32, usize>> {
        let mut out = std::collections::BTreeMap::new();
        for (_, cat, splits) in self.custom_rows()? {
            let mut ids: Vec<u32> = parse_custom(cat.as_deref()).into_iter().collect();
            ids.extend(parse_splits(splits).iter().filter_map(|p| p.custom));
            ids.sort_unstable();
            ids.dedup();
            for id in ids {
                *out.entry(id).or_default() += 1;
            }
        }
        Ok(out)
    }

    /// Opérations dont la catégorie ou une part porte une catégorie personnalisée.
    fn custom_rows(&self) -> Result<Vec<(i64, Option<String>, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, category, splits FROM operations
             WHERE category LIKE '%\"custom\"%' OR splits LIKE '%\"custom\"%'",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Déplace sous `parent` (ou libère, avec `None`) tout ce qui porte la
    /// catégorie personnalisée `id`.
    fn retarget_custom_ops(&self, id: u32, parent: Option<OpCategory>) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        for (op, cat, splits) in self.custom_rows()? {
            let mut touched = false;
            let mut new_cat = cat.clone();
            if parse_custom(cat.as_deref()) == Some(id)
                && let Some(old) = parse_category(cat)
            {
                new_cat = Some(match parent {
                    Some(p) => category_json(p, Some(id)),
                    None => category_json(old, None),
                });
                touched = true;
            }
            let mut parts = parse_splits(splits.clone());
            for p in parts.iter_mut().filter(|p| p.custom == Some(id)) {
                match parent {
                    Some(c) => p.category = c,
                    None => p.custom = None,
                }
                touched = true;
            }
            if touched {
                let new_splits = if parts.is_empty() {
                    splits
                } else {
                    Some(serde_json::to_string(&parts).expect("JSON"))
                };
                tx.execute(
                    "UPDATE operations SET category = ?2, splits = ?3 WHERE id = ?1",
                    params![op, new_cat, new_splits],
                )?;
                n += 1;
            }
        }
        tx.commit()?;
        Ok(n)
    }
}
