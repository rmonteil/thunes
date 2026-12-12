//! Joint account storage: settings, monthly plans and transfers.

use rusqlite::{OptionalExtension, params};

use super::Store;
use crate::error::{Error, Result};
use crate::joint::{Contribution, JointSettings, Plan, SETTINGS_KEY, SplitMode};
use crate::model::{AccountKind, Cents};
use crate::people::Relation;

impl Store {
    /// Saved settings, or guessed on first use: the current account
    /// held by at least two household members, and its holders.
    pub fn joint_settings(&self) -> Result<JointSettings> {
        if let Some(json) = self.get_setting(SETTINGS_KEY)? {
            return serde_json::from_str(&json).map_err(|e| {
                Error::Invalid(format!("réglages du compte commun illisibles : {e}"))
            });
        }
        let mut s = JointSettings::default();
        let persons = self.list_persons()?;
        let household: Vec<i64> = persons
            .iter()
            .filter(|p| p.in_household && !p.archived)
            .map(|p| p.id)
            .collect();
        let ownership = self.ownership()?;
        let candidate = self
            .list_accounts()?
            .into_iter()
            .filter(|a| !a.archived && a.kind == AccountKind::CurrentAccount)
            .map(|a| {
                let owners: Vec<i64> = ownership
                    .owners_of(a.id)
                    .into_iter()
                    .map(|o| o.person_id)
                    .filter(|id| household.contains(id))
                    .collect();
                (a, owners)
            })
            .find(|(_, owners)| owners.len() >= 2);
        if let Some((a, owners)) = candidate {
            s.account_id = Some(a.id);
            s.persons = owners;
        } else {
            // Me + spouse/partner if any.
            s.persons = persons
                .iter()
                .filter(|p| !p.archived && matches!(p.relation, Relation::Me | Relation::Spouse))
                .map(|p| p.id)
                .collect();
        }
        Ok(s)
    }

    pub fn save_joint_settings(&self, s: &JointSettings) -> Result<()> {
        s.validate()?;
        if let Some(id) = s.account_id {
            self.get_account(id)?;
        }
        let json = serde_json::to_string(s).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(SETTINGS_KEY, &json)
    }

    /// Saves (or replaces) a month's plan.
    pub fn save_joint_plan(&self, plan: &Plan, account_id: Option<i64>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM joint_months WHERE month = ?1", [&plan.month])?;
        tx.execute(
            "INSERT INTO joint_months (month, account_id, budget_cents, mode, deduct_balance, cushion_cents,
                 rounding_cents, balance_cents, balance_used_cents, to_transfer_cents, recommended_cents, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                plan.month,
                account_id,
                plan.budget_cents,
                plan.mode.as_str(),
                plan.deduct_balance,
                plan.cushion_cents,
                plan.rounding_cents,
                plan.balance_cents,
                plan.balance_used_cents,
                plan.to_transfer_cents,
                plan.recommended_cents,
                plan.note,
            ],
        )?;
        for c in &plan.contributions {
            tx.execute(
                "INSERT INTO joint_contributions (month, person_id, income_cents, share_bp, amount_cents, paid)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![plan.month, c.person_id, c.income_cents, c.share_bp, c.amount_cents, c.paid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Checks or unchecks « viré » (transferred) for a person.
    pub fn set_joint_paid(&self, month: &str, person_id: i64, paid: bool) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE joint_contributions SET paid = ?3 WHERE month = ?1 AND person_id = ?2",
            params![month, person_id, paid],
        )?;
        if n == 0 { Err(Error::NotFound) } else { Ok(()) }
    }

    pub fn delete_joint_plan(&self, month: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM joint_months WHERE month = ?1", [month])?;
        Ok(())
    }

    pub fn joint_plan(&self, month: &str) -> Result<Option<Plan>> {
        Ok(self.joint_plans_where(Some(month))?.into_iter().next())
    }

    /// All plans, oldest first.
    pub fn joint_plans(&self) -> Result<Vec<Plan>> {
        self.joint_plans_where(None)
    }

    fn joint_plans_where(&self, month: Option<&str>) -> Result<Vec<Plan>> {
        let mut stmt = self.conn.prepare(
            "SELECT month, budget_cents, mode, deduct_balance, cushion_cents, rounding_cents, balance_cents,
                    balance_used_cents, to_transfer_cents, recommended_cents, note
             FROM joint_months WHERE ?1 IS NULL OR month = ?1 ORDER BY month",
        )?;
        let mut plans: Vec<Plan> = stmt
            .query_map([month], |r| {
                Ok(Plan {
                    month: r.get(0)?,
                    budget_cents: r.get(1)?,
                    mode: SplitMode::parse(&r.get::<_, String>(2)?),
                    deduct_balance: r.get(3)?,
                    cushion_cents: r.get(4)?,
                    rounding_cents: r.get(5)?,
                    balance_cents: r.get(6)?,
                    balance_used_cents: r.get(7)?,
                    to_transfer_cents: r.get(8)?,
                    total_cents: 0,
                    contributions: Vec::new(),
                    recommended_cents: r.get(9)?,
                    note: r.get(10)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT person_id, income_cents, share_bp, amount_cents, paid FROM joint_contributions
             WHERE month = ?1 ORDER BY rowid",
        )?;
        for plan in &mut plans {
            plan.contributions = stmt
                .query_map([&plan.month], |r| {
                    let income: Cents = r.get(1)?;
                    let amount: Cents = r.get(3)?;
                    Ok(Contribution {
                        person_id: r.get(0)?,
                        income_cents: income,
                        share_bp: r.get(2)?,
                        amount_cents: amount,
                        share: 0.0,
                        effort: (income > 0).then(|| amount as f64 / income as f64),
                        remaining_cents: income - amount,
                        paid: r.get(4)?,
                        received_on: None,
                    })
                })?
                .collect::<std::result::Result<_, _>>()?;
            plan.total_cents = plan.contributions.iter().map(|c| c.amount_cents).sum();
            let total = plan.total_cents;
            for c in &mut plan.contributions {
                c.share = if total > 0 {
                    c.amount_cents as f64 / total as f64
                } else {
                    0.0
                };
            }
        }
        Ok(plans)
    }

    /// Last known balance of an account (value and date).
    /// Latest value of an account, in euros (a foreign-currency account is converted at the latest rate).
    pub fn latest_value(&self, account_id: i64) -> Result<Option<(chrono::NaiveDate, Cents)>> {
        let raw: Option<(chrono::NaiveDate, Cents)> = self
            .conn
            .query_row(
                "SELECT date, value_cents FROM valuations WHERE account_id = ?1 ORDER BY date DESC LIMIT 1",
                [account_id],
                |r| Ok((super::parse_date(0, &r.get::<_, String>(0)?)?, r.get(1)?)),
            )
            .optional()?;
        raw.map(|(d, c)| Ok((d, self.latest_in_eur(account_id, c)?)))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::joint::{Participant, PlanInput, compute};
    use crate::model::NewAccount;
    use crate::people::{NewPerson, Owner};

    #[test]
    fn plans_roundtrip_and_settings_are_guessed() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let partner = s
            .create_person(&NewPerson {
                name: "Camille".into(),
                relation: Relation::Spouse,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            })
            .unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Joint".into(),
                institution: "Bourso".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        s.set_account_owners(
            acc.id,
            &[Owner::full(me, 5_000), Owner::full(partner.id, 5_000)],
        )
        .unwrap();

        let settings = s.joint_settings().unwrap();
        assert_eq!(settings.account_id, Some(acc.id));
        assert_eq!(settings.persons, vec![me, partner.id]);
        s.save_joint_settings(&JointSettings {
            cushion_cents: 200_00,
            ..settings.clone()
        })
        .unwrap();
        assert_eq!(s.joint_settings().unwrap().cushion_cents, 200_00);

        let input = PlanInput {
            month: "2026-12".into(),
            budget_cents: 2_000_00,
            mode: SplitMode::Prorata,
            deduct_balance: false,
            cushion_cents: 0,
            rounding_cents: 100,
            participants: vec![
                Participant {
                    person_id: me,
                    income_cents: 3_000_00,
                    share_bp: None,
                    paid: false,
                },
                Participant {
                    person_id: partner.id,
                    income_cents: 2_000_00,
                    share_bp: None,
                    paid: false,
                },
            ],
            note: "Noël".into(),
        };
        let mut plan = compute(&input, Some(150_00)).unwrap();
        plan.recommended_cents = Some(1_900_00);
        s.save_joint_plan(&plan, Some(acc.id)).unwrap();
        s.save_joint_plan(&plan, Some(acc.id)).unwrap(); // replaces
        let back = s.joint_plan("2026-12").unwrap().unwrap();
        assert_eq!(back, plan);
        s.set_joint_paid("2026-12", me, true).unwrap();
        assert!(s.joint_plans().unwrap()[0].contributions[0].paid);
        assert!(s.set_joint_paid("2026-11", me, true).is_err());
        s.delete_joint_plan("2026-12").unwrap();
        assert!(s.joint_plans().unwrap().is_empty());
        assert_eq!(s.latest_value(acc.id).unwrap(), None);
    }
}
