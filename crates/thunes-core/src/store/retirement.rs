//! Retraite obligatoire : ce que l'on sait de chaque personne (relevé, saisie),
//! gardé chiffré dans le coffre (table `settings`, sans migration), et les
//! estimations qui en découlent. C'est la source unique des pensions pour
//! l'écran Retraite, l'indépendance financière et les projections.

use std::collections::BTreeMap;

use chrono::{Months, NaiveDate};
use serde::Serialize;

use super::Store;
use crate::error::{Error, Result};
use crate::finance::profile::IncomeKind;
use crate::people::{Person, Relation};
use crate::retirement::{self, Context, Estimate, PensionPlan, Record};

const RECORDS_KEY: &str = "retirement.records";

/// Une personne, ce qui est saisi pour elle et son estimation.
#[derive(Debug, Clone, Serialize)]
pub struct PersonRetirement {
    pub person: Person,
    pub record: Record,
    /// Absente sans date de naissance.
    pub estimate: Option<Estimate>,
    /// Années de bulletins de paie disponibles (pour dire d'où viennent les revenus).
    pub payslip_years: Vec<i32>,
}

impl Store {
    pub fn retirement_records(&self) -> Result<BTreeMap<i64, Record>> {
        Ok(self
            .get_setting(RECORDS_KEY)?
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default())
    }

    /// Enregistre (ou efface, si vide) ce que l'on sait de la retraite d'une personne.
    pub fn save_retirement_record(&self, record: &Record) -> Result<()> {
        if !self.list_persons()?.iter().any(|p| p.id == record.person_id) {
            return Err(Error::Invalid("personne inconnue".into()));
        }
        if record.quarters.is_some_and(|q| q > 260) {
            return Err(Error::Invalid("plus de 260 trimestres : vérifie le total du relevé".into()));
        }
        if record.incomes.iter().any(|y| y.income_cents < 0) || record.other.iter().any(|o| o.monthly_gross_cents < 0) {
            return Err(Error::Invalid("un montant est négatif".into()));
        }
        let mut all = self.retirement_records()?;
        if record.is_empty() {
            all.remove(&record.person_id);
        } else {
            let mut r = record.clone();
            r.incomes.sort_by_key(|y| y.year);
            r.official.sort_by_key(|o| o.age_months);
            all.insert(r.person_id, r);
        }
        let json = serde_json::to_string(&all).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(RECORDS_KEY, &json)
    }

    /// Ce que Thunes sait par ailleurs d'une personne : bulletins, budget, enfants.
    pub fn retirement_context(&self, person: &Person, today: NaiveDate) -> Result<Context> {
        let payslips: Vec<_> = self.list_payslips()?.into_iter().filter(|p| p.person_id == person.id).collect();
        let mut years: BTreeMap<i32, (i64, u32)> = BTreeMap::new();
        for p in payslips.iter().filter(|p| p.gross_cents.is_some()) {
            let e = years.entry(p.year()).or_default();
            e.0 += p.gross_cents.unwrap_or(0);
            e.1 += 1;
        }
        let since = today.checked_sub_months(Months::new(12)).unwrap_or(today);
        let recent: Vec<i64> = payslips
            .iter()
            .filter(|p| p.date().is_some_and(|d| d > since && d <= today))
            .filter_map(|p| p.gross_cents)
            .collect();
        // Plusieurs bulletins un même mois (deux employeurs) : on compte les mois distincts.
        let months = payslips
            .iter()
            .filter(|p| p.gross_cents.is_some() && p.date().is_some_and(|d| d > since && d <= today))
            .map(|p| p.month.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let trailing = (months >= 3).then(|| recent.iter().sum::<i64>() * 12 / months as i64);
        let profile = self.finance_profile()?;
        let budget: f64 = profile
            .incomes
            .iter()
            .filter(|l| l.kind == IncomeKind::Salaire && l.person_id == Some(person.id))
            .map(|l| l.frequency.monthly(l.amount_cents))
            .sum();
        let persons = self.list_persons()?;
        // Enfants du foyer, quand la personne en est un parent (moi ou conjoint).
        let children = if matches!(person.relation, Relation::Moi | Relation::Conjoint) {
            persons.iter().filter(|p| p.relation == Relation::Enfant).count() as u32
        } else {
            0
        };
        Ok(Context {
            birth: person.birth_date,
            today,
            payslip_years: years,
            payslip_trailing_gross: trailing,
            budget_net_monthly: (budget > 0.0).then_some(budget.round() as i64),
            children,
            inflation: profile.inflation,
        })
    }

    /// Adultes du foyer (ou des personnes données), avec leur estimation.
    pub fn retirement_overview(&self, persons: &[i64], today: NaiveDate) -> Result<Vec<PersonRetirement>> {
        let records = self.retirement_records()?;
        let mut out = Vec::new();
        for p in self.list_persons()? {
            if !persons.contains(&p.id) || p.archived || !p.alive_at(today) || p.age_at(today).is_some_and(|a| a < 16) {
                continue;
            }
            if p.age_at(today).is_none() && !matches!(p.relation, Relation::Moi | Relation::Conjoint) {
                continue;
            }
            let record = records.get(&p.id).cloned().unwrap_or(Record { person_id: p.id, ..Record::default() });
            let ctx = self.retirement_context(&p, today)?;
            let estimate = retirement::estimate(&record, &ctx);
            let payslip_years = ctx.payslip_years.keys().copied().collect();
            out.push(PersonRetirement { person: p, record, estimate, payslip_years });
        }
        Ok(out)
    }

    /// Pensions des personnes données, selon l'année d'arrêt (indépendance financière).
    pub fn pension_plans(&self, persons: &[i64], today: NaiveDate) -> Result<Vec<PensionPlan>> {
        let records = self.retirement_records()?;
        let mut out = Vec::new();
        for p in self.list_persons()? {
            if !persons.contains(&p.id) || p.archived || !p.alive_at(today) {
                continue;
            }
            // Sans rien de saisi ni de bulletins, pas d'estimation silencieuse.
            let record = records.get(&p.id).cloned().unwrap_or(Record { person_id: p.id, ..Record::default() });
            let ctx = self.retirement_context(&p, today)?;
            if record.is_empty() && ctx.payslip_years.len() < 2 {
                continue;
            }
            if let Some(plan) = retirement::plan(&record, &ctx).filter(|pl| pl.planned.monthly_net_cents > 0) {
                out.push(plan);
            }
        }
        Ok(out)
    }
}
