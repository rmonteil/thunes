//! Projets d'épargne : rangés dans le coffre (table `settings`, clé
//! `savings_projects`), sans table dédiée.

use chrono::NaiveDate;

use super::Store;
use crate::error::{Error, Result};
use crate::model::Cents;
use crate::projects::Project;

const KEY: &str = "savings_projects";

impl Store {
    /// Tous les projets, réalisés compris, dans l'ordre de création.
    pub fn list_projects(&self) -> Result<Vec<Project>> {
        Ok(self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    fn put_projects(&self, list: &[Project]) -> Result<()> {
        self.set_setting(
            KEY,
            &serde_json::to_string(list).map_err(|e| Error::Invalid(e.to_string()))?,
        )
    }

    /// Crée (id 0) ou remplace un projet ; rend son id.
    pub fn save_project(&self, p: &Project, today: NaiveDate) -> Result<i64> {
        if p.name.trim().is_empty() {
            return Err(Error::Invalid("Donne un nom au projet.".into()));
        }
        if p.target_cents <= 0 {
            return Err(Error::Invalid("Indique le montant à réunir.".into()));
        }
        if p.saved_cents < 0 || p.monthly_cents.is_some_and(|m| m < 0) {
            return Err(Error::Invalid(
                "Les montants ne peuvent pas être négatifs.".into(),
            ));
        }
        if let Some(id) = p.account_id
            && !self.list_accounts()?.iter().any(|a| a.id == id)
        {
            return Err(Error::Invalid("Ce compte n'existe plus.".into()));
        }
        let mut list = self.list_projects()?;
        let mut p = p.clone();
        p.name = p.name.trim().to_string();
        if p.account_id.is_none() {
            p.whole_account = false;
        }
        if p.whole_account {
            p.saved_cents = 0;
        }
        if p.id == 0 {
            p.id = list.iter().map(|x| x.id).max().unwrap_or(0) + 1;
            p.created_on = p.created_on.or(Some(today));
            list.push(p.clone());
        } else {
            let slot = list
                .iter_mut()
                .find(|x| x.id == p.id)
                .ok_or(Error::NotFound)?;
            p.created_on = slot.created_on.or(p.created_on);
            *slot = p.clone();
        }
        self.put_projects(&list)?;
        Ok(p.id)
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        let mut list = self.list_projects()?;
        let n = list.len();
        list.retain(|p| p.id != id);
        if list.len() == n {
            return Err(Error::NotFound);
        }
        self.put_projects(&list)
    }

    /// « J'ai mis de côté » : ajoute (ou retire, si négatif) un montant à la
    /// part réservée ou au montant noté à la main.
    pub fn add_to_project(&self, id: i64, amount_cents: Cents) -> Result<Project> {
        let mut list = self.list_projects()?;
        let p = list
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or(Error::NotFound)?;
        if p.whole_account {
            return Err(Error::Invalid(
                "Ce projet suit la valeur de son compte : mets plutôt la valeur du compte à jour."
                    .into(),
            ));
        }
        p.saved_cents = (p.saved_cents + amount_cents).max(0);
        let out = p.clone();
        self.put_projects(&list)?;
        Ok(out)
    }

    /// Marque un projet comme réalisé (ou l'annule avec `None`).
    pub fn set_project_done(&self, id: i64, done_on: Option<NaiveDate>) -> Result<()> {
        let mut list = self.list_projects()?;
        let p = list
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or(Error::NotFound)?;
        p.done_on = done_on;
        self.put_projects(&list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 5).unwrap()
    }

    #[test]
    fn projects_roundtrip() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "LDDS".into(),
                institution: String::new(),
                kind: AccountKind::Ldds,
            })
            .unwrap()
            .id;
        let id = s
            .save_project(
                &Project {
                    name: " Japon ".into(),
                    target_cents: 4_000_00,
                    account_id: Some(acc),
                    saved_cents: 500_00,
                    ..Default::default()
                },
                today(),
            )
            .unwrap();
        assert_eq!(id, 1);
        let p = &s.list_projects().unwrap()[0];
        assert_eq!(p.name, "Japon");
        assert_eq!(p.created_on, Some(today()));
        assert_eq!(s.add_to_project(id, 200_00).unwrap().saved_cents, 700_00);
        let id2 = s
            .save_project(
                &Project {
                    name: "Voiture".into(),
                    target_cents: 1,
                    whole_account: true,
                    saved_cents: 9,
                    ..Default::default()
                },
                today(),
            )
            .unwrap();
        assert_eq!(id2, 2);
        assert!(!s.list_projects().unwrap()[1].whole_account);
        s.set_project_done(id, Some(today())).unwrap();
        s.delete_project(id2).unwrap();
        assert_eq!(s.list_projects().unwrap().len(), 1);
        assert!(
            s.save_project(
                &Project {
                    name: "".into(),
                    target_cents: 1,
                    ..Default::default()
                },
                today()
            )
            .is_err()
        );
        assert!(
            s.save_project(
                &Project {
                    name: "x".into(),
                    target_cents: 1,
                    account_id: Some(999),
                    ..Default::default()
                },
                today()
            )
            .is_err()
        );
    }
}
