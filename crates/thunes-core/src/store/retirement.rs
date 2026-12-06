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
    /// Pension nette mensuelle déjà inscrite au budget pour cette personne.
    pub budget_pension_cents: Option<i64>,
    /// 62 ans ou plus, situation jamais choisie et rien d'une carrière saisi :
    /// demander « Touches-tu déjà ta retraite ? » plutôt que de supposer un salarié.
    pub ask_retired: bool,
}

/// Âge à partir duquel on demande si la personne touche déjà sa retraite.
pub const ASK_RETIRED_FROM_AGE: u32 = 62;

/// Pension du budget attribuée à une personne : ses lignes « Pension, retraite »,
/// et pour « Moi » les lignes du foyer sans personne.
pub fn budget_pension(
    profile: &crate::finance::profile::FinanceProfile,
    person: &Person,
) -> Option<i64> {
    let total: f64 = profile
        .incomes
        .iter()
        .filter(|l| l.kind == IncomeKind::Pension)
        .filter(|l| {
            l.person_id == Some(person.id)
                || (l.person_id.is_none() && person.relation == Relation::Moi)
        })
        .map(|l| l.frequency.monthly(l.amount_cents))
        .sum();
    (total > 0.0).then_some(total.round() as i64)
}

fn should_ask_retired(rec: &Record, person: &Person, today: NaiveDate) -> bool {
    !rec.status_confirmed
        && rec.status == retirement::Status::Salarie
        && person
            .age_at(today)
            .is_some_and(|a| a >= ASK_RETIRED_FROM_AGE)
        && rec.quarters.is_none()
        && rec.incomes.is_empty()
        && rec.official.is_empty()
        && rec.agirc_arrco_points.is_none()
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
        if !self
            .list_persons()?
            .iter()
            .any(|p| p.id == record.person_id)
        {
            return Err(Error::Invalid("personne inconnue".into()));
        }
        if record.quarters.is_some_and(|q| q > 260) {
            return Err(Error::Invalid(
                "plus de 260 trimestres : vérifie le total du relevé".into(),
            ));
        }
        if record.incomes.iter().any(|y| y.income_cents < 0)
            || record.other.iter().any(|o| o.monthly_gross_cents < 0)
        {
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

    /// Inscrit la pension nette mensuelle d'un retraité dans le budget (sa ligne
    /// « Pension, retraite », créée au besoin) : le budget est la source unique de
    /// la pension, reprise par la page Retraite, l'impôt et le plan. L'ancienne
    /// saisie de la page Retraite est alors effacée.
    pub fn set_budget_pension(&self, person_id: i64, monthly_cents: i64) -> Result<()> {
        use crate::finance::profile::{Frequency, IncomeLine};
        let person = self
            .list_persons()?
            .into_iter()
            .find(|p| p.id == person_id)
            .ok_or_else(|| Error::Invalid("personne inconnue".into()))?;
        if monthly_cents < 0 {
            return Err(Error::Invalid("un montant est négatif".into()));
        }
        let mut profile = self.finance_profile()?;
        let is_his =
            |l: &IncomeLine| l.kind == IncomeKind::Pension && l.person_id == Some(person_id);
        if monthly_cents == 0 {
            profile.incomes.retain(|l| !is_his(l));
        } else if let Some(i) = profile.incomes.iter().position(is_his) {
            let keep = profile.incomes[i].id.clone();
            profile.incomes[i].amount_cents = monthly_cents;
            profile.incomes[i].frequency = Frequency::Mensuel;
            // Une seule ligne fait foi : les autres de la personne sont retirées.
            profile.incomes.retain(|l| !is_his(l) || l.id == keep);
        } else {
            profile.incomes.push(IncomeLine {
                id: format!("pension-{person_id}"),
                person_id: Some(person_id),
                label: format!("Pension de retraite de {}", person.name),
                kind: IncomeKind::Pension,
                amount_cents: monthly_cents,
                frequency: Frequency::Mensuel,
                from_payslips: false,
                from_invoices: false,
            });
        }
        self.save_finance_profile(&profile)?;
        if let Some(mut r) = self
            .retirement_records()?
            .remove(&person_id)
            .filter(|r| r.current_pension_cents.is_some())
        {
            r.current_pension_cents = None;
            self.save_retirement_record(&r)?;
        }
        Ok(())
    }

    /// Ce que Thunes sait par ailleurs d'une personne : bulletins, budget, enfants.
    pub fn retirement_context(&self, person: &Person, today: NaiveDate) -> Result<Context> {
        let payslips: Vec<_> = self
            .list_payslips()?
            .into_iter()
            .filter(|p| p.person_id == person.id)
            .collect();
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
            .filter(|p| {
                p.gross_cents.is_some() && p.date().is_some_and(|d| d > since && d <= today)
            })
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
            persons
                .iter()
                .filter(|p| p.relation == Relation::Enfant)
                .count() as u32
        } else {
            0
        };
        Ok(Context {
            birth: person.birth_date,
            today,
            payslip_years: years,
            payslip_trailing_gross: trailing,
            budget_net_monthly: (budget > 0.0).then_some(budget.round() as i64),
            budget_pension_monthly: budget_pension(&profile, person),
            children,
            inflation: profile.inflation,
        })
    }

    /// Adultes du foyer (ou des personnes données), avec leur estimation.
    pub fn retirement_overview(
        &self,
        persons: &[i64],
        today: NaiveDate,
    ) -> Result<Vec<PersonRetirement>> {
        let records = self.retirement_records()?;
        let mut out = Vec::new();
        for p in self.list_persons()? {
            if !persons.contains(&p.id)
                || p.archived
                || !p.alive_at(today)
                || p.age_at(today).is_some_and(|a| a < 16)
            {
                continue;
            }
            if p.age_at(today).is_none()
                && !matches!(p.relation, Relation::Moi | Relation::Conjoint)
            {
                continue;
            }
            let record = records.get(&p.id).cloned().unwrap_or(Record {
                person_id: p.id,
                ..Record::default()
            });
            let ctx = self.retirement_context(&p, today)?;
            let estimate = retirement::estimate(&record, &ctx);
            let payslip_years = ctx.payslip_years.keys().copied().collect();
            let ask_retired = should_ask_retired(&record, &p, today);
            let budget_pension_cents = ctx.budget_pension_monthly;
            out.push(PersonRetirement {
                person: p,
                record,
                estimate,
                payslip_years,
                budget_pension_cents,
                ask_retired,
            });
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
            let record = records.get(&p.id).cloned().unwrap_or(Record {
                person_id: p.id,
                ..Record::default()
            });
            let ctx = self.retirement_context(&p, today)?;
            if record.is_empty() && ctx.payslip_years.len() < 2 {
                continue;
            }
            if let Some(plan) =
                retirement::plan(&record, &ctx).filter(|pl| pl.planned.monthly_net_cents > 0)
            {
                out.push(plan);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::finance::profile::Frequency;
    use crate::people::NewPerson;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn person(s: &Store, name: &str, relation: Relation, birth: NaiveDate) -> Person {
        s.create_person(&NewPerson {
            name: name.into(),
            relation,
            birth_date: Some(birth),
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
        })
        .unwrap()
    }

    #[test]
    fn retraite_reconnu_et_pension_saisie_une_fois() {
        let s = Store::in_memory().unwrap();
        let today = d(2026, 12, 5);
        let jean = person(&s, "Jean", Relation::Conjoint, d(1952, 3, 1));
        let row = |s: &Store| s.retirement_overview(&[jean.id], today).unwrap().remove(0);
        // 74 ans, rien de saisi : on demande au lieu de supposer un salarié.
        assert!(row(&s).ask_retired);

        // « Oui, je suis retraité », puis le montant : il va dans le budget.
        let rec = Record {
            person_id: jean.id,
            status: retirement::Status::Retraite,
            status_confirmed: true,
            current_pension_cents: Some(1_500_00),
            ..Record::default()
        };
        s.save_retirement_record(&rec).unwrap();
        assert!(!row(&s).ask_retired);
        s.set_budget_pension(jean.id, 1_970_00).unwrap();
        let profile = s.finance_profile().unwrap();
        let lines: Vec<_> = profile
            .incomes
            .iter()
            .filter(|l| l.kind == IncomeKind::Pension)
            .collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (
                lines[0].person_id,
                lines[0].amount_cents,
                lines[0].frequency
            ),
            (Some(jean.id), 1_970_00, Frequency::Mensuel)
        );
        let r = row(&s);
        assert_eq!(r.budget_pension_cents, Some(1_970_00));
        // L'ancienne saisie est effacée : une seule source.
        assert_eq!(r.record.current_pension_cents, None);
        let e = r.estimate.unwrap();
        assert_eq!(e.chosen.net_cents, 1_970_00);
        assert_eq!(e.pension_source, retirement::PensionSource::Budget);

        // Modifier met à jour la même ligne.
        s.set_budget_pension(jean.id, 2_000_00).unwrap();
        let n = s
            .finance_profile()
            .unwrap()
            .incomes
            .iter()
            .filter(|l| l.kind == IncomeKind::Pension)
            .count();
        assert_eq!(n, 1);
        assert_eq!(row(&s).budget_pension_cents, Some(2_000_00));

        // « Pas encore » : la question ne revient pas.
        let paul = person(&s, "Paul", Relation::Parent, d(1963, 1, 1));
        let ask = |s: &Store| {
            s.retirement_overview(&[paul.id], today)
                .unwrap()
                .remove(0)
                .ask_retired
        };
        assert!(ask(&s));
        s.save_retirement_record(&Record {
            person_id: paul.id,
            status_confirmed: true,
            ..Record::default()
        })
        .unwrap();
        assert!(!ask(&s));
    }
}
