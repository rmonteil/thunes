//! Savings projects: stored in the vault (`settings` table, key
//! `savings_projects`), with no dedicated table.

use chrono::NaiveDate;

use super::Store;
use crate::error::{Error, Result};
use crate::model::Cents;
use crate::people::Scope;
use crate::projects::{Project, Schedule, Summary};

const KEY: &str = "savings_projects";

impl Store {
    /// Projects visible in a scope: the household's, and those of the chosen people.
    pub fn projects_in_scope(&self, scope: &Scope) -> Result<Vec<Project>> {
        let persons = scope.resolve_persons(&self.list_persons()?);
        Ok(self
            .list_projects()?
            .into_iter()
            .filter(|p| p.person_id.is_none_or(|id| persons.contains(&id)))
            .collect())
    }

    /// Status of a scope's projects and recurring expenses: the only
    /// input of the `projects` engine (screen, savings plan, safety buffer, true available).
    pub fn projects_summary(&self, scope: &Scope, today: NaiveDate) -> Result<Summary> {
        Ok(crate::projects::summarize(
            &self.projects_in_scope(scope)?,
            &self.list_accounts()?,
            &self.all_valuations()?,
            &self.provision_schedules(today)?,
            today,
        ))
    }

    /// Schedules of outgoing standing orders, for provisions: suspended
    /// and finished ones keep their amount but no longer have a due date.
    pub fn provision_schedules(&self, today: NaiveDate) -> Result<Vec<Schedule>> {
        Ok(self
            .list_standing_orders()?
            .into_iter()
            .filter(|o| o.amount_cents < 0)
            .map(|o| Schedule {
                id: o.id,
                label: o.label.clone(),
                amount_cents: -o.amount_cents,
                period_months: o.frequency.months(),
                next_due: o.next_due(today),
                account_id: Some(o.account_id),
            })
            .collect())
    }

    /// All projects, completed ones included, in creation order.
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

    /// Creates (id 0) or replaces a project; returns its id.
    pub fn save_project(&self, p: &Project, today: NaiveDate) -> Result<i64> {
        if p.name.trim().is_empty() {
            return Err(Error::Invalid("Donne un nom au projet.".into()));
        }
        if p.is_provision() {
            if p.standing_id.is_none() {
                if p.target_cents <= 0 {
                    return Err(Error::Invalid("Indique le montant de la dépense.".into()));
                }
                if p.target_date.is_none() {
                    return Err(Error::Invalid(
                        "Indique la date de la prochaine échéance.".into(),
                    ));
                }
            }
            if !(1..=120).contains(&p.period_months) && p.standing_id.is_none() {
                return Err(Error::Invalid("Choisis le rythme de la dépense.".into()));
            }
        } else if p.target_cents <= 0 {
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
        if p.is_provision() {
            // The envelope is computed: nothing to enter by hand, no whole account.
            p.whole_account = false;
            p.saved_cents = 0;
            p.monthly_cents = None;
        } else {
            p.period_months = 0;
            p.standing_id = None;
        }
        if p.id == 0 {
            p.id = list.iter().map(|x| x.id).max().unwrap_or(0) + 1;
            p.created_on = p.created_on.or(Some(today));
            p.record_saved(today);
            list.push(p.clone());
        } else {
            let slot = list
                .iter_mut()
                .find(|x| x.id == p.id)
                .ok_or(Error::NotFound)?;
            p.created_on = slot.created_on.or(p.created_on);
            // The form doesn't send the history: keep it, add today's amount.
            p.history = std::mem::take(&mut slot.history);
            p.record_saved(today);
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

    /// "J'ai mis de côté" (I set aside): adds (or removes, if negative) an amount to the
    /// reserved share or to the amount entered by hand.
    pub fn add_to_project(
        &self,
        id: i64,
        amount_cents: Cents,
        today: NaiveDate,
    ) -> Result<Project> {
        let mut list = self.list_projects()?;
        let p = list
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or(Error::NotFound)?;
        if p.is_provision() {
            return Err(Error::Invalid(
                "L'enveloppe d'une dépense qui revient se remplit toute seule avec le temps."
                    .into(),
            ));
        }
        if p.whole_account {
            return Err(Error::Invalid(
                "Ce projet suit la valeur de son compte : mets plutôt la valeur du compte à jour."
                    .into(),
            ));
        }
        p.saved_cents = (p.saved_cents + amount_cents).max(0);
        p.record_saved(today);
        let out = p.clone();
        self.put_projects(&list)?;
        Ok(out)
    }

    /// Marks a project as completed (or undoes it with `None`).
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
    fn provisions_are_saved_without_manual_amounts() {
        let s = Store::in_memory().unwrap();
        let base = Project {
            name: "Taxe foncière".into(),
            kind: crate::projects::ProjectKind::Provision,
            target_cents: 1_200_00,
            period_months: 12,
            target_date: NaiveDate::from_ymd_opt(2027, 10, 15),
            saved_cents: 300_00,
            monthly_cents: Some(5_00),
            whole_account: true,
            ..Default::default()
        };
        let id = s.save_project(&base, today()).unwrap();
        let p = &s.list_projects().unwrap()[0];
        assert_eq!(
            (p.saved_cents, p.monthly_cents, p.whole_account),
            (0, None, false)
        );
        assert!(s.add_to_project(id, 100_00, today()).is_err());
        let no_date = Project {
            id: 0,
            target_date: None,
            ..base.clone()
        };
        assert!(s.save_project(&no_date, today()).is_err());
        let sum = s.projects_summary(&Scope::default(), today()).unwrap();
        assert_eq!(sum.provisions.len(), 1);
        assert!(sum.projects.is_empty());
        assert_eq!(sum.provisions_monthly_cents, 100_00);
        // An ordinary project loses the provision-specific fields.
        let other = Project {
            kind: crate::projects::ProjectKind::Trip,
            standing_id: Some(3),
            ..base
        };
        let id2 = s
            .save_project(&Project { id: 0, ..other }, today())
            .unwrap();
        let p2 = s
            .list_projects()
            .unwrap()
            .into_iter()
            .find(|p| p.id == id2)
            .unwrap();
        assert_eq!((p2.period_months, p2.standing_id), (0, None));
    }

    #[test]
    fn provisions_follow_their_standing_order() {
        use crate::standing::{Frequency, StandingOrder};
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Courant".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap()
            .id;
        let order = |label: &str, amount, frequency| StandingOrder {
            account_id: acc,
            label: label.into(),
            amount_cents: amount,
            frequency,
            first_date: NaiveDate::from_ymd_opt(2026, 10, 15).unwrap(),
            ..Default::default()
        };
        let tax = s
            .save_standing_order(
                &order("Taxe foncière", -1_200_00, Frequency::Yearly),
                today(),
            )
            .unwrap();
        s.save_standing_order(&order("Assurance", -300_00, Frequency::Quarterly), today())
            .unwrap();
        s.save_standing_order(&order("Salaire", 3_000_00, Frequency::Yearly), today())
            .unwrap();
        s.save_project(
            &Project {
                name: "Taxe foncière".into(),
                kind: crate::projects::ProjectKind::Provision,
                standing_id: Some(tax),
                ..Default::default()
            },
            today(),
        )
        .unwrap();
        let sum = s.projects_summary(&Scope::default(), today()).unwrap();
        let st = &sum.provisions[0];
        assert_eq!(st.project.target_cents, 1_200_00);
        assert_eq!(
            st.project.target_date,
            NaiveDate::from_ymd_opt(2027, 10, 15)
        );
        assert_eq!(st.project.account_id, Some(acc));
        assert_eq!(st.planned_monthly_cents, 100_00);
        assert_eq!(sum.suggestions.len(), 1);
        assert_eq!(sum.suggestions[0].label, "Assurance");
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
        assert_eq!(
            s.add_to_project(id, 200_00, today()).unwrap().saved_cents,
            700_00
        );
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
