//! Plusieurs coffres sur un même ordinateur : un coffre par profil (moi, un
//! proche, un essai…), chacun avec son mot de passe et ses fichiers. Un seul
//! est ouvert à la fois.
//!
//! Disposition dans le dossier de l'application (`~/.local/share/fr.thunes.app`) :
//! - `coffres.json` : la liste des coffres (nom, dossier, dates d'ouverture).
//!   En clair, car il faut la lire avant tout mot de passe : elle ne contient
//!   aucun chiffre, seulement les noms choisis.
//! - le premier coffre (celui d'avant la 0.74) reste à la racine
//!   (`thunes.db`, `thunes.salt`, `rappels.json`) : rien n'est déplacé ;
//! - les suivants vont dans `coffres/<nom>/`, avec les mêmes fichiers.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::vault::VaultPaths;

pub const REGISTRY_FILE: &str = "coffres.json";
const SUBDIR: &str = "coffres";
/// Identifiant du coffre rangé à la racine (le coffre unique des versions d'avant).
pub const MAIN_ID: &str = "principal";
/// Nom donné au coffre trouvé à la racine.
pub const MAIN_NAME: &str = "Mon coffre";
pub const NAME_MAX: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VaultEntry {
    pub id: String,
    pub name: String,
    /// Dossier relatif à la racine de l'application ("" = la racine).
    pub dir: String,
    pub created: Option<String>,
    pub last_opened: Option<String>,
    /// Coffre de démonstration (mot de passe connu, données fictives).
    pub demo: bool,
    /// Prévenir « un rappel t'attend » quand ce coffre est fermé.
    pub locked_reminders: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Registry {
    /// Dernier coffre ouvert : proposé en premier à l'ouverture.
    pub last: Option<String>,
    pub vaults: Vec<VaultEntry>,
}

impl Registry {
    pub fn get(&self, id: &str) -> Option<&VaultEntry> {
        self.vaults.iter().find(|v| v.id == id)
    }
}

pub struct Vaults {
    root: PathBuf,
}

fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// Nom de dossier lisible : minuscules sans accents, tirets.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ÿ' => 'y',
            'ñ' => 'n',
            'œ' => {
                out.push_str("oe");
                continue;
            }
            'æ' => {
                out.push_str("ae");
                continue;
            }
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "coffre".into() } else { out }
}

fn has_vault(dir: &Path) -> bool {
    VaultPaths::in_dir(dir).exists()
}

impl Vaults {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self, e: &VaultEntry) -> PathBuf {
        if e.dir.is_empty() {
            self.root.clone()
        } else {
            self.root.join(&e.dir)
        }
    }

    pub fn paths(&self, e: &VaultEntry) -> VaultPaths {
        VaultPaths::in_dir(&self.dir(e))
    }

    fn read(&self) -> Registry {
        fs::read_to_string(self.root.join(REGISTRY_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, reg: &Registry) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.root.join(REGISTRY_FILE);
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(reg).expect("JSON"))?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    /// La liste, accordée à ce qui est sur le disque : le coffre unique d'avant
    /// (à la racine) y entre sous le nom « Mon coffre », un dossier de
    /// `coffres/` copié à la main y entre sous son nom de dossier, un coffre
    /// dont les fichiers ont disparu en sort.
    pub fn load(&self) -> Registry {
        let mut reg = self.read();
        let before = reg.clone();
        reg.vaults.retain(|v| has_vault(&self.dir(v)));
        if has_vault(&self.root) && !reg.vaults.iter().any(|v| v.dir.is_empty()) {
            let id = if reg.get(MAIN_ID).is_some() {
                unique_id(&reg, MAIN_ID)
            } else {
                MAIN_ID.to_string()
            };
            let name = unique_name(&reg, MAIN_NAME);
            reg.vaults.insert(
                0,
                VaultEntry {
                    id,
                    name,
                    dir: String::new(),
                    locked_reminders: true,
                    ..Default::default()
                },
            );
        }
        if let Ok(rd) = fs::read_dir(self.root.join(SUBDIR)) {
            let mut found: Vec<String> = rd
                .flatten()
                .filter(|e| e.path().is_dir() && has_vault(&e.path()))
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .collect();
            found.sort();
            for name in found {
                let rel = format!("{SUBDIR}/{name}");
                if reg.vaults.iter().any(|v| v.dir == rel) {
                    continue;
                }
                let id = unique_id(&reg, &name);
                let display = unique_name(&reg, &name);
                reg.vaults.push(VaultEntry {
                    id,
                    name: display,
                    dir: rel,
                    locked_reminders: true,
                    ..Default::default()
                });
            }
        }
        if reg.last.as_deref().is_some_and(|l| reg.get(l).is_none()) {
            reg.last = None;
        }
        if reg.last.is_none() {
            reg.last = reg.vaults.first().map(|v| v.id.clone());
        }
        if reg != before {
            let _ = self.save(&reg);
        }
        reg
    }

    pub fn get(&self, id: &str) -> Result<VaultEntry> {
        self.load()
            .get(id)
            .cloned()
            .ok_or_else(|| Error::Invalid("Ce coffre n'existe plus sur cet ordinateur.".into()))
    }

    /// Réserve un dossier et une place dans la liste pour un nouveau coffre.
    /// Le coffre lui-même est créé ensuite (`Store::create` sur `paths`) ; en
    /// cas d'échec, `forget` le retire.
    pub fn add(&self, name: &str, demo: bool) -> Result<VaultEntry> {
        let mut reg = self.load();
        let name = check_name(&reg, name, None)?;
        let base = slug(&name);
        let mut rel = format!("{SUBDIR}/{base}");
        let mut n = 2;
        while self.root.join(&rel).exists() || reg.vaults.iter().any(|v| v.dir == rel) {
            rel = format!("{SUBDIR}/{base}-{n}");
            n += 1;
        }
        let entry = VaultEntry {
            id: unique_id(&reg, &base),
            name,
            dir: rel,
            created: Some(now()),
            last_opened: None,
            demo,
            locked_reminders: !demo,
        };
        fs::create_dir_all(self.dir(&entry))?;
        reg.vaults.push(entry.clone());
        self.save(&reg)?;
        Ok(entry)
    }

    /// Le premier coffre d'un ordinateur va à la racine, comme avant la 0.74 :
    /// une ancienne version de Thunes le retrouverait.
    pub fn add_first(&self, name: &str) -> Result<VaultEntry> {
        let reg = self.load();
        if !reg.vaults.is_empty() || has_vault(&self.root) {
            return self.add(name, false);
        }
        let mut reg = reg;
        let name = check_name(&reg, name, None)?;
        let entry = VaultEntry {
            id: MAIN_ID.into(),
            name,
            dir: String::new(),
            created: Some(now()),
            locked_reminders: true,
            ..Default::default()
        };
        reg.vaults.push(entry.clone());
        self.save(&reg)?;
        Ok(entry)
    }

    /// Retire de la liste un coffre dont la création a échoué (dossier vide compris).
    pub fn forget(&self, id: &str) {
        let mut reg = self.read();
        if let Some(e) = reg.get(id).cloned() {
            if !e.dir.is_empty() && !has_vault(&self.dir(&e)) {
                let _ = fs::remove_dir_all(self.dir(&e));
            }
            reg.vaults.retain(|v| v.id != id);
            if reg.last.as_deref() == Some(id) {
                reg.last = None;
            }
            let _ = self.save(&reg);
        }
    }

    fn update(
        &self,
        id: &str,
        f: impl FnOnce(&mut Registry, usize) -> Result<()>,
    ) -> Result<VaultEntry> {
        let mut reg = self.load();
        let i =
            reg.vaults.iter().position(|v| v.id == id).ok_or_else(|| {
                Error::Invalid("Ce coffre n'existe plus sur cet ordinateur.".into())
            })?;
        f(&mut reg, i)?;
        let e = reg.vaults[i].clone();
        self.save(&reg)?;
        Ok(e)
    }

    /// Ouverture réussie : date et « dernier coffre ouvert ».
    pub fn touch(&self, id: &str) -> Result<VaultEntry> {
        self.update(id, |reg, i| {
            reg.vaults[i].last_opened = Some(now());
            reg.last = Some(id.to_string());
            Ok(())
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<VaultEntry> {
        self.update(id, |reg, i| {
            let name = check_name(reg, name, Some(id))?;
            reg.vaults[i].name = name;
            Ok(())
        })
    }

    pub fn set_locked_reminders(&self, id: &str, on: bool) -> Result<VaultEntry> {
        self.update(id, |reg, i| {
            reg.vaults[i].locked_reminders = on;
            Ok(())
        })
    }

    /// Efface un coffre et ses fichiers (il doit être fermé).
    pub fn delete(&self, id: &str) -> Result<()> {
        let mut reg = self.load();
        let e = reg
            .get(id)
            .cloned()
            .ok_or_else(|| Error::Invalid("Ce coffre n'existe plus sur cet ordinateur.".into()))?;
        if e.dir.is_empty() {
            // À la racine : seulement les fichiers du coffre, pas les réglages
            // de l'application ni les autres coffres.
            for f in [
                "thunes.db",
                "thunes.salt",
                "thunes.db-wal",
                "thunes.db-shm",
                "thunes.db-journal",
                "thunes.db.avant-restauration",
                "thunes.salt.avant-restauration",
                "thunes.db.ancien",
                "thunes.salt.ancien",
                "rappels.json",
            ] {
                let p = self.root.join(f);
                if p.exists() {
                    fs::remove_file(p)?;
                }
            }
        } else {
            let dir = self.dir(&e);
            if dir.exists() {
                fs::remove_dir_all(dir)?;
            }
        }
        reg.vaults.retain(|v| v.id != id);
        if reg.last.as_deref() == Some(id) {
            reg.last = reg.vaults.first().map(|v| v.id.clone());
        }
        self.save(&reg)
    }

    /// Nom libre pour un nouveau coffre : `base`, sinon `base 2`, `base 3`…
    pub fn free_name(&self, base: &str) -> String {
        unique_name(&self.load(), base)
    }
}

fn check_name(reg: &Registry, name: &str, except: Option<&str>) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::Invalid("Donne un nom à ce coffre.".into()));
    }
    if name.chars().count() > NAME_MAX {
        return Err(Error::Invalid(format!(
            "Nom trop long : {NAME_MAX} caractères au plus."
        )));
    }
    let taken = reg
        .vaults
        .iter()
        .any(|v| Some(v.id.as_str()) != except && v.name.to_lowercase() == name.to_lowercase());
    if taken {
        return Err(Error::Invalid(format!(
            "Un coffre s'appelle déjà « {name} » : choisis un autre nom."
        )));
    }
    Ok(name)
}

fn unique_name(reg: &Registry, base: &str) -> String {
    let taken = |n: &str| {
        reg.vaults
            .iter()
            .any(|v| v.name.to_lowercase() == n.to_lowercase())
    };
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .expect("un nom libre")
}

fn unique_id(reg: &Registry, base: &str) -> String {
    let base = slug(base);
    if reg.get(&base).is_none() {
        return base;
    }
    (2..)
        .map(|i| format!("{base}-{i}"))
        .find(|n| reg.get(n).is_none())
        .expect("un identifiant libre")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    #[test]
    fn slug_is_readable() {
        assert_eq!(slug("Démonstration"), "demonstration");
        assert_eq!(slug("  Léa & moi !"), "lea-moi");
        assert_eq!(slug("Œuvre"), "oeuvre");
        assert_eq!(slug("???"), "coffre");
    }

    #[test]
    fn legacy_vault_is_kept_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        drop(Store::create(&VaultPaths::in_dir(root), "motdepasse").unwrap());
        let v = Vaults::new(root);
        let reg = v.load();
        assert_eq!(reg.vaults.len(), 1);
        let main = &reg.vaults[0];
        assert_eq!(
            (main.id.as_str(), main.name.as_str(), main.dir.as_str()),
            (MAIN_ID, MAIN_NAME, "")
        );
        assert!(main.locked_reminders);
        assert_eq!(reg.last.as_deref(), Some(MAIN_ID));
        // Les fichiers n'ont pas bougé et s'ouvrent toujours.
        assert!(Store::open(&v.paths(main), "motdepasse").is_ok());
        // Liste enregistrée, stable au rechargement.
        assert_eq!(v.load(), reg);
    }

    #[test]
    fn first_vault_goes_to_root_then_others_in_subfolders() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vaults::new(tmp.path());
        let first = v.add_first("Moi").unwrap();
        assert_eq!(first.dir, "");
        drop(Store::create(&v.paths(&first), "motdepasse").unwrap());
        let test = v.add("Test sœur", false).unwrap();
        assert_eq!(test.dir, "coffres/test-soeur");
        drop(Store::create(&v.paths(&test), "autremotdepasse").unwrap());
        // Mot de passe propre à chaque coffre.
        assert!(Store::open(&v.paths(&test), "motdepasse").is_err());
        assert!(Store::open(&v.paths(&first), "motdepasse").is_ok());
        assert_eq!(v.load().vaults.len(), 2);
        // Le nom doit être unique, sans tenir compte des majuscules.
        assert!(v.add("moi", false).is_err());
        assert!(v.add("   ", false).is_err());
        assert_eq!(v.free_name("Moi"), "Moi 2");
    }

    #[test]
    fn rename_touch_delete() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vaults::new(tmp.path());
        let a = v.add_first("Moi").unwrap();
        drop(Store::create(&v.paths(&a), "motdepasse").unwrap());
        let b = v.add("Essai", false).unwrap();
        drop(Store::create(&v.paths(&b), "motdepasse").unwrap());
        v.touch(&b.id).unwrap();
        assert_eq!(v.load().last.as_deref(), Some(b.id.as_str()));
        assert!(v.rename(&b.id, "Moi").is_err());
        assert_eq!(v.rename(&b.id, " Mon  essai ").unwrap().name, "Mon essai");
        v.delete(&b.id).unwrap();
        assert!(!v.dir(&b).exists());
        let reg = v.load();
        assert_eq!(reg.vaults.len(), 1);
        assert_eq!(reg.last.as_deref(), Some(a.id.as_str()));
        // Supprimer le coffre de la racine laisse les réglages de l'application.
        fs::write(tmp.path().join("arriere-plan.json"), "{}").unwrap();
        v.delete(&a.id).unwrap();
        assert!(!tmp.path().join("thunes.db").exists());
        assert!(tmp.path().join("arriere-plan.json").exists());
        assert!(v.load().vaults.is_empty());
    }

    #[test]
    fn failed_creation_is_forgotten_and_vanished_vault_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let v = Vaults::new(tmp.path());
        let a = v.add("Essai", false).unwrap();
        // Pas encore de fichiers : un rechargement le retire, `forget` nettoie le dossier.
        v.forget(&a.id);
        assert!(!v.dir(&a).exists());
        assert!(v.load().vaults.is_empty());
        // Un dossier copié à la main dans coffres/ est retrouvé.
        let dir = tmp.path().join("coffres").join("copie");
        drop(Store::create(&VaultPaths::in_dir(&dir), "motdepasse").unwrap());
        let reg = v.load();
        assert_eq!(reg.vaults.len(), 1);
        assert_eq!(reg.vaults[0].name, "copie");
        fs::remove_dir_all(&dir).unwrap();
        assert!(v.load().vaults.is_empty());
    }
}
