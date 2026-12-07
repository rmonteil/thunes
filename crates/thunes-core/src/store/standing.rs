//! Opérations permanentes : rangées dans le coffre (table `settings`, clé
//! `standing_orders`), avec les suggestions écartées, sans table dédiée.

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::error::{Error, Result};
use crate::finance::categorize::{Categorizer, OpCategory};
use crate::finance::forecast::recurring_series;
use crate::model::{AccountKind, Cents};
use crate::standing::{StandingOrder, Suggestion, suggestions};

const KEY: &str = "standing_orders";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    orders: Vec<StandingOrder>,
    /// Suggestions écartées (`standing::suggestion_key`).
    dismissed: Vec<String>,
}

/// Une opération permanente avec ce que l'écran en montre.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StandingRow {
    pub order: StandingOrder,
    pub account_name: String,
    pub active: bool,
    pub next_due: Option<NaiveDate>,
    /// Dernière opération réelle reconnue sur le compte.
    pub last_seen: Option<NaiveDate>,
    pub monthly_cents: Cents,
}

/// L'onglet « Opérations permanentes ».
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct StandingOverview {
    /// Par prochaine échéance (les suspendues et terminées à la fin).
    pub rows: Vec<StandingRow>,
    /// Séries détectées pas encore confirmées, ni écartées.
    pub suggestions: Vec<Suggestion>,
    /// Sorties et entrées actives, ramenées au mois (positifs).
    pub monthly_out_cents: Cents,
    pub monthly_in_cents: Cents,
}

impl Store {
    fn standing_saved(&self) -> Result<Saved> {
        Ok(self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    fn put_standing(&self, s: &Saved) -> Result<()> {
        self.set_setting(
            KEY,
            &serde_json::to_string(s).map_err(|e| Error::Invalid(e.to_string()))?,
        )
    }

    /// Toutes les opérations permanentes, suspendues et terminées comprises.
    pub fn list_standing_orders(&self) -> Result<Vec<StandingOrder>> {
        Ok(self.standing_saved()?.orders)
    }

    /// Crée (id 0) ou remplace une opération permanente ; rend son id.
    pub fn save_standing_order(&self, o: &StandingOrder, today: NaiveDate) -> Result<i64> {
        if o.label.trim().is_empty() {
            return Err(Error::Invalid("Donne un nom à l'opération.".into()));
        }
        if o.amount_cents == 0 {
            return Err(Error::Invalid("Indique le montant.".into()));
        }
        if o.end_date.is_some_and(|e| e < o.first_date) {
            return Err(Error::Invalid(
                "La date de fin est avant la première échéance.".into(),
            ));
        }
        if !self.list_accounts()?.iter().any(|a| a.id == o.account_id) {
            return Err(Error::Invalid("Choisis le compte concerné.".into()));
        }
        let mut saved = self.standing_saved()?;
        let mut o = o.clone();
        o.label = o.label.trim().to_string();
        o.match_label = o.match_label.trim().to_string();
        if o.id == 0 {
            o.id = saved.orders.iter().map(|x| x.id).max().unwrap_or(0) + 1;
            o.created_on = o.created_on.or(Some(today));
            saved.orders.push(o.clone());
        } else {
            let slot = saved
                .orders
                .iter_mut()
                .find(|x| x.id == o.id)
                .ok_or(Error::NotFound)?;
            o.created_on = slot.created_on.or(o.created_on);
            *slot = o.clone();
        }
        self.put_standing(&saved)?;
        Ok(o.id)
    }

    pub fn delete_standing_order(&self, id: i64) -> Result<()> {
        let mut saved = self.standing_saved()?;
        let n = saved.orders.len();
        saved.orders.retain(|o| o.id != id);
        if saved.orders.len() == n {
            return Err(Error::NotFound);
        }
        self.put_standing(&saved)
    }

    /// « Ce n'est pas une opération permanente » : la suggestion ne revient plus.
    pub fn dismiss_standing_suggestion(&self, key: &str) -> Result<()> {
        let mut saved = self.standing_saved()?;
        if !saved.dismissed.iter().any(|k| k == key) {
            saved.dismissed.push(key.to_string());
        }
        self.put_standing(&saved)
    }

    /// L'onglet « Opérations permanentes » : la liste, et les séries détectées
    /// (détecteur unique `recurring_series`) à confirmer, sur les comptes courants.
    pub fn standing_overview(&self, today: NaiveDate) -> Result<StandingOverview> {
        let saved = self.standing_saved()?;
        let accounts = self.list_accounts()?;
        let since = today.checked_sub_months(Months::new(14)).unwrap_or(today);
        let ops = self.operations_since(since)?;
        let rules = self.finance_profile()?.category_rules;
        let cats = Categorizer::new(&rules).categorize(&ops);
        let current: Vec<i64> = accounts
            .iter()
            .filter(|a| a.kind == AccountKind::CompteCourant && !a.archived)
            .map(|a| a.id)
            .collect();
        let series: Vec<_> = recurring_series(&ops, &cats, today)
            .into_iter()
            .filter(|s| current.contains(&s.account_id))
            .collect();
        let names: Vec<String> = self
            .list_persons()?
            .into_iter()
            .filter_map(|p| p.name.split_whitespace().next().map(str::to_string))
            .collect();
        let mut sugg = suggestions(&series, &saved.orders, &saved.dismissed);
        for s in &mut sugg {
            s.order.label = crate::standing::with_names(&s.order.label, &names);
        }
        let mut out = StandingOverview {
            suggestions: sugg,
            ..Default::default()
        };
        for o in saved.orders {
            let active = o.is_active(today);
            // Un virement entre ses propres comptes courants n'est ni une entrée ni une sortie.
            let internal = o.category == Some(OpCategory::Interne);
            if active && !internal {
                let m = o.monthly_cents();
                if m < 0 {
                    out.monthly_out_cents -= m;
                } else {
                    out.monthly_in_cents += m;
                }
            }
            out.rows.push(StandingRow {
                account_name: accounts
                    .iter()
                    .find(|a| a.id == o.account_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_default(),
                active,
                next_due: o.next_due(today),
                last_seen: o.last_seen(&ops),
                monthly_cents: o.monthly_cents(),
                order: o,
            });
        }
        out.rows
            .sort_by_key(|r| (!r.active, r.next_due, r.order.label.clone()));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NewAccount;
    use crate::standing::Frequency;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn standing_orders_roundtrip() {
        let s = Store::in_memory().unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Compte courant".into(),
                institution: String::new(),
                kind: AccountKind::CompteCourant,
            })
            .unwrap()
            .id;
        let mut o = StandingOrder {
            account_id: acc,
            label: " Taxe foncière ".into(),
            amount_cents: -120_000,
            frequency: Frequency::Annuelle,
            first_date: d("2026-10-15"),
            ..Default::default()
        };
        let id = s.save_standing_order(&o, d("2026-12-07")).unwrap();
        assert_eq!(id, 1);
        let ov = s.standing_overview(d("2026-12-07")).unwrap();
        assert_eq!(ov.rows[0].order.label, "Taxe foncière");
        assert_eq!(ov.rows[0].next_due, Some(d("2027-10-15")));
        assert_eq!(ov.monthly_out_cents, 10_000);
        o.id = id;
        o.paused = true;
        s.save_standing_order(&o, d("2026-12-08")).unwrap();
        let ov = s.standing_overview(d("2026-12-07")).unwrap();
        assert!(!ov.rows[0].active);
        assert_eq!(ov.rows[0].order.created_on, Some(d("2026-12-07")));
        assert_eq!(ov.monthly_out_cents, 0);
        s.dismiss_standing_suggestion("1|X|-").unwrap();
        s.delete_standing_order(id).unwrap();
        assert!(s.list_standing_orders().unwrap().is_empty());
        // Contrôles.
        o.id = 0;
        o.amount_cents = 0;
        assert!(s.save_standing_order(&o, d("2026-12-07")).is_err());
        o.amount_cents = -1;
        o.account_id = 999;
        assert!(s.save_standing_order(&o, d("2026-12-07")).is_err());
        o.account_id = acc;
        o.end_date = Some(d("2020-01-01"));
        assert!(s.save_standing_order(&o, d("2026-12-07")).is_err());
    }
}
