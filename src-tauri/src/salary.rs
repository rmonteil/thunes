//! Commandes du suivi du salaire : bulletins de paie, épargne salariale,
//! analyse année par année et conseils d'épargne.

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::finance::profile::{IncomeKind, IncomeLine};
use thunes_core::finance::{Indicators, Source};
use thunes_core::life_insurance::Union;
use thunes_core::model::{AccountKind, Cents};
use thunes_core::people::{Person, Relation, Scope};
use thunes_core::salary::pdf::{self, PayslipDraft};
use thunes_core::salary::{self, Advice, AdviceInputs, PayExtra, Payslip, SalaryReport, TaxEstimate, TaxHousehold, TaxNotice, tax};
use thunes_core::store::{QueueAdd, QueuedPayslip};
use thunes_core::{Error, Result, Store};

use crate::AppState;
use crate::finance::indicators_for;

/// Ligne « Salaire » du budget et son lien avec les bulletins.
#[derive(Serialize)]
pub struct BudgetLink {
    pub person_id: i64,
    /// Ligne du budget qui suit les bulletins, s'il y en a une.
    pub linked_line: Option<String>,
    /// Montant saisi à la main dans le budget (lignes Salaire non reliées).
    pub manual_monthly_cents: Cents,
}

#[derive(Serialize)]
pub struct SalaryOverview {
    pub report: SalaryReport,
    pub advice: Advice,
    pub payslips: Vec<Payslip>,
    pub extras: Vec<PayExtra>,
    pub employers: Vec<String>,
    pub links: Vec<BudgetLink>,
    pub persons: Vec<i64>,
}

fn source_str(s: Source) -> String {
    match s {
        Source::Operations => "operations",
        Source::Patrimoine => "patrimoine",
        Source::Budget => "budget",
        Source::Aucune => "aucune",
    }
    .into()
}

fn alive(p: &Person) -> bool {
    !p.archived && p.death_date.is_none()
}

/// Foyer fiscal estimé : le couple marié ou pacsé est imposé ensemble, sinon
/// chacun seul ; les enfants de moins de 21 ans sont à charge (rattachés à
/// « Moi » pour un couple en concubinage). Renvoie aussi « vit seul » (case T).
fn tax_household(persons_all: &[Person], scope_persons: &[i64], union: Option<Union>, today: NaiveDate) -> (Vec<i64>, u32, bool) {
    let me = persons_all.iter().find(|p| p.relation == Relation::Moi && alive(p));
    let spouse = persons_all.iter().find(|p| p.relation == Relation::Conjoint && alive(p) && p.in_household);
    let joint = union.is_none_or(|u| u.married() || u == Union::Pacse);
    let reference = if scope_persons.len() == 1 { scope_persons[0] } else { me.map_or(0, |p| p.id) };
    let mut adults = vec![reference];
    if joint
        && let (Some(m), Some(sp)) = (me, spouse)
        && (reference == m.id || reference == sp.id) {
            adults = vec![m.id, sp.id];
        }
    let children_of_reference = adults.len() == 2 || me.is_none_or(|m| m.id == reference);
    let children = if children_of_reference {
        persons_all
            .iter()
            .filter(|p| p.relation == Relation::Enfant && alive(p) && p.in_household)
            .filter(|p| p.age_at(today).is_none_or(|a| a < 21))
            .count() as u32
    } else {
        0
    };
    (adults, children, spouse.is_none())
}

/// Impôt du foyer fiscal du périmètre : avis d'impôt s'il est saisi, sinon
/// estimation d'après les bulletins (abattement de 10 % par personne) et les
/// revenus d'activité du budget. Source unique de la tranche marginale.
pub fn household_tax(s: &Store, scope: &Scope, today: NaiveDate) -> Result<(Option<TaxEstimate>, bool)> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let profile = s.finance_profile()?;
    let (adults, children, lives_alone) = tax_household(&people, &persons, s.couple_union()?, today);
    let by_slips = salary::taxable_by_person(&s.list_payslips()?, today);
    // Factures d'indépendant : revenu après abattement micro (0 avec le versement libératoire).
    let by_invoices = thunes_core::freelance::income_by_person(&s.list_activities()?, &s.list_invoices()?, today);
    let taxable: Cents = adults
        .iter()
        .map(|p| {
            let freelance = by_invoices.get(p).map(|st| st.taxable_cents);
            if let Some(t) = by_slips.get(p) {
                return tax::taxable_from_salaries(*t) + freelance.unwrap_or(0);
            }
            // Sans bulletin : revenus d'activité du budget (net versé). Salaires et
            // pensions remontés au net imposable puis abattus de 10 % ; un revenu
            // d'indépendant sans factures est pris tel quel (résultat imposable).
            let mut salaries = 0.0;
            let mut other = freelance.unwrap_or(0) as f64;
            for l in profile.incomes.iter().filter(|l| l.person_id == Some(*p) && l.kind.is_professional()) {
                let annual = l.amount_cents as f64 * l.frequency.per_year();
                match l.kind {
                    IncomeKind::Independant if freelance.is_some() => {}
                    IncomeKind::Independant => other += annual,
                    // micro-foncier : abattement de 30 %
                    IncomeKind::Loyers => other += annual * 0.70,
                    IncomeKind::Allocations => {}
                    _ => salaries += annual * 1.10,
                }
            }
            tax::taxable_from_salaries(salaries.round() as Cents) + other.round() as Cents
        })
        .sum();
    let household = TaxHousehold { adults: adults.len() as u32, children, lives_alone, taxable_cents: taxable };
    let notice = s.tax_notice()?;
    let too_old = adults.iter().all(|id| people.iter().find(|p| p.id == *id).and_then(|p| p.age_at(today)).is_some_and(|a| a >= 70));
    Ok((salary::estimate_tax(&household, notice.as_ref()), too_old))
}

fn overview(s: &Store, scope: &Scope, today: NaiveDate) -> Result<SalaryOverview> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let all_slips = s.list_payslips()?;
    let all_extras = s.list_pay_extras()?;
    let profile = s.finance_profile()?;
    let report = salary::report(&all_slips, &all_extras, &persons, today, profile.inflation);
    let ind: Indicators = indicators_for(s, scope, today)?;

    // Autres revenus du périmètre : tout sauf les salaires déjà donnés par les bulletins.
    let with_slips: Vec<i64> = report.persons.iter().map(|p| p.person_id).collect();
    let all_household = people.iter().filter(|p| p.in_household).all(|p| persons.contains(&p.id));
    let other: f64 = profile
        .incomes
        .iter()
        .filter(|l| match l.person_id {
            Some(p) => persons.contains(&p),
            None => all_household,
        })
        .filter(|l| {
            let salary_kind = matches!(l.kind, IncomeKind::Salaire | IncomeKind::Prime | IncomeKind::TreiziemeMois | IncomeKind::Interessement);
            !(salary_kind && l.person_id.is_some_and(|p| with_slips.contains(&p)))
        })
        .map(|l| l.frequency.monthly(l.amount_cents))
        .sum();

    let (tax, per_too_old) = household_tax(s, scope, today)?;
    let accounts = s.list_accounts()?;
    let weights = s.owner_shares(scope)?;
    let projects = crate::projects::summary_for(s, scope, today)?;
    let held = |k: AccountKind| accounts.iter().any(|a| !a.archived && a.kind == k && weights.get(&a.id).copied().unwrap_or(0.0) > 0.0);
    let inp = AdviceInputs {
        other_income_monthly_cents: other.round() as Cents,
        expenses_monthly_cents: ind.expenses.monthly_cents,
        essential_monthly_cents: ind.expenses.essential_monthly_cents,
        expenses_source: source_str(ind.expenses.source),
        actual_monthly_cents: (ind.savings.source != Source::Aucune).then_some(ind.savings.monthly_cents),
        actual_source: source_str(ind.savings.source),
        emergency_gap_cents: ind.emergency.gap_cents,
        emergency_target_cents: ind.emergency.target_cents,
        tax,
        per_too_old,
        has_pee: held(AccountKind::EpargneSalariale),
        has_per: held(AccountKind::Per),
        projects_monthly_cents: projects.monthly_cents,
        projects_count: projects.projects.len(),
        projects_late: projects.late,
    };
    let advice = salary::advice(&report, &inp, &all_extras, &persons, today);

    let mut employers: Vec<String> = all_slips.iter().map(|p| p.employer.clone()).filter(|e| !e.is_empty()).collect();
    employers.sort();
    employers.dedup();
    let links = persons
        .iter()
        .map(|pid| {
            let lines: Vec<&IncomeLine> = profile.incomes.iter().filter(|l| l.person_id == Some(*pid) && l.kind == IncomeKind::Salaire).collect();
            BudgetLink {
                person_id: *pid,
                linked_line: lines.iter().find(|l| l.from_payslips).map(|l| l.id.clone()),
                manual_monthly_cents: lines.iter().filter(|l| !l.from_payslips).map(|l| l.frequency.monthly(l.amount_cents).round() as Cents).sum(),
            }
        })
        .collect();
    Ok(SalaryOverview {
        report,
        advice,
        payslips: all_slips.into_iter().filter(|p| persons.contains(&p.person_id)).rev().collect(),
        extras: all_extras.into_iter().filter(|e| persons.contains(&e.person_id)).rev().collect(),
        employers,
        links,
        persons,
    })
}

#[tauri::command]
pub fn salary_overview(state: State<'_, AppState>, scope: Option<Scope>) -> Result<SalaryOverview> {
    let today = Local::now().date_naive();
    state.with_store(|s| overview(s, &scope.unwrap_or_default(), today))
}

/// Impôt du foyer (avis ou estimation) : tranche utilisée par la crypto, les projections…
#[tauri::command]
pub fn household_tax_estimate(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Option<TaxEstimate>> {
    state.with_store(|s| Ok(household_tax(s, &scope.unwrap_or_default(), Local::now().date_naive())?.0))
}

#[tauri::command]
pub fn tax_notice(state: State<'_, AppState>) -> Result<TaxNotice> {
    state.with_store(|s| Ok(s.tax_notice()?.unwrap_or_default()))
}

#[tauri::command]
pub fn set_tax_notice(state: State<'_, AppState>, notice: TaxNotice) -> Result<()> {
    state.with_store(|s| s.set_tax_notice(&notice))
}

#[tauri::command]
pub fn save_payslip(state: State<'_, AppState>, payslip: Payslip) -> Result<i64> {
    state.with_store(|s| s.save_payslip(&payslip, Local::now().date_naive()))
}

#[tauri::command]
pub fn delete_payslip(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_payslip(id, Local::now().date_naive()))
}

/// Contrôles de cohérence d'un bulletin en cours de saisie (jamais bloquants).
#[tauri::command]
pub fn payslip_checks(state: State<'_, AppState>, payslip: Payslip) -> Result<Vec<String>> {
    let mut out = payslip.checks();
    if payslip.person_id > 0
        && let Some(existing) = state.with_store(|s| s.find_payslip(payslip.person_id, &payslip.month, &payslip.employer))?
        && existing.id != payslip.id {
            out.insert(0, format!("Un bulletin de ce mois existe déjà ({} net versé) : il sera remplacé.", salary::euros(existing.net_paid_cents)));
        }
    Ok(out)
}

/// Règles du bulletin selon son mois : champs qui existaient, repères réglementaires.
#[tauri::command]
pub fn payslip_era(month: String) -> salary::era::PayslipEra {
    salary::era::of(&month)
}

#[tauri::command]
pub fn save_pay_extra(state: State<'_, AppState>, extra: PayExtra) -> Result<i64> {
    state.with_store(|s| s.save_pay_extra(&extra, Local::now().date_naive()))
}

#[tauri::command]
pub fn delete_pay_extra(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_pay_extra(id))
}

/// Lit un bulletin PDF, sans rien enregistrer : l'utilisateur vérifie d'abord.
#[tauri::command]
pub async fn payslip_read(state: State<'_, AppState>, bytes: Vec<u8>) -> Result<Vec<PayslipDraft>> {
    let persons: Vec<(i64, String)> =
        state.with_store(|s| Ok(s.list_persons()?.into_iter().filter(|p| !p.archived).map(|p| (p.id, p.name)).collect()))?;
    let mut drafts = tauri::async_runtime::spawn_blocking(move || pdf::parse(&bytes, &persons))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))??;
    let me = state.with_store(|s| s.me())?;
    let known: Vec<String> = state.with_store(|s| Ok(s.list_payslips()?.into_iter().map(|p| p.employer).filter(|e| !e.is_empty()).collect()))?;
    for d in &mut drafts {
        if d.payslip.person_id == 0 {
            d.payslip.person_id = me;
        }
        // Employeur mal lu par l'OCR (« GROY/PE ALLO-MEDIA ») : on reprend le nom déjà connu.
        if let Some(name) = pdf::closest_employer(&d.payslip.employer, &known) {
            d.payslip.employer = name;
        }
    }
    Ok(drafts)
}

/// Bulletins importés qui attendent d'être vérifiés (repris à la réouverture).
#[tauri::command]
pub fn payslip_queue(state: State<'_, AppState>) -> Result<Vec<QueuedPayslip>> {
    state.with_store(|s| s.payslip_queue())
}

/// Ajoute des bulletins lus à la file, sans doublon.
#[tauri::command]
pub fn enqueue_payslips(state: State<'_, AppState>, items: Vec<QueuedPayslip>, include_saved: bool) -> Result<QueueAdd> {
    state.with_store(|s| s.enqueue_payslips(items, include_saved))
}

/// Remplace la file : bulletin validé ou ignoré, correction en cours.
#[tauri::command]
pub fn set_payslip_queue(state: State<'_, AppState>, queue: Vec<QueuedPayslip>) -> Result<()> {
    state.with_store(|s| s.set_payslip_queue(&queue))
}

/// Relie la ligne « Salaire » du budget d'une personne à ses bulletins (la crée
/// au besoin), ou défait ce lien.
#[tauri::command]
pub fn link_salary_budget(state: State<'_, AppState>, person_id: i64, linked: bool) -> Result<()> {
    state.with_store(|s| s.link_salary_budget(person_id, linked, Local::now().date_naive()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunes_core::people::NewPerson;

    #[test]
    fn foyer_fiscal() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let lea = s
            .create_person(&NewPerson { name: "Léa".into(), relation: Relation::Conjoint, birth_date: None, color: None, in_household: true, archived: false, death_date: None })
            .unwrap();
        s.create_person(&NewPerson { name: "Emma".into(), relation: Relation::Enfant, birth_date: None, color: None, in_household: true, archived: false, death_date: None })
            .unwrap();
        let people = s.list_persons().unwrap();
        let today = Local::now().date_naive();
        assert_eq!(tax_household(&people, &[me, lea.id], Some(Union::Pacse), today), (vec![me, lea.id], 1, false));
        // Concubins : chacun seul, enfants rattachés à « Moi », pas de case T
        assert_eq!(tax_household(&people, &[me], Some(Union::Concubin), today), (vec![me], 1, false));
        assert_eq!(tax_household(&people, &[lea.id], Some(Union::Concubin), today), (vec![lea.id], 0, false));
        assert_eq!(tax_household(&people, &[lea.id], Some(Union::MarieCommunaute), today).0.len(), 2);
    }

    #[test]
    fn apercu_sans_bulletin() {
        let s = Store::in_memory().unwrap();
        let o = overview(&s, &Scope::default(), Local::now().date_naive()).unwrap();
        assert_eq!(o.report.payslips, 0);
        assert!(o.payslips.is_empty());
        assert!(o.advice.tax.is_none());
    }
}
