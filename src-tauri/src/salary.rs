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
use thunes_core::salary::{
    self, Advice, AdviceInputs, PayExtra, Payslip, PersonIncome, SalaryReport, TaxEstimate,
    TaxHousehold, TaxNotice,
};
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
    /// Bulletins importés à qui il manque un détail facultatif (mutuelle, coût
    /// employeur), du plus récent au plus ancien : à compléter un par un.
    pub to_complete: Vec<ToComplete>,
}

#[derive(Serialize)]
pub struct ToComplete {
    pub id: i64,
    pub missing: Vec<String>,
    /// Champs du formulaire correspondants (`health_cents`…), montrés en premier.
    pub fields: Vec<String>,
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
fn tax_household(
    persons_all: &[Person],
    scope_persons: &[i64],
    union: Option<Union>,
    today: NaiveDate,
) -> (Vec<i64>, u32, bool) {
    let me = persons_all
        .iter()
        .find(|p| p.relation == Relation::Moi && alive(p));
    let spouse = persons_all
        .iter()
        .find(|p| p.relation == Relation::Conjoint && alive(p) && p.in_household);
    let joint = union.is_none_or(|u| u.married() || u == Union::Pacse);
    let reference = if scope_persons.len() == 1 {
        scope_persons[0]
    } else {
        me.map_or(0, |p| p.id)
    };
    let mut adults = vec![reference];
    if joint
        && let (Some(m), Some(sp)) = (me, spouse)
        && (reference == m.id || reference == sp.id)
    {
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

/// Impôt du foyer fiscal et adultes de ce foyer qui ont 70 ans ou plus (leurs
/// versements PER ne sont plus déductibles, LF 2026 : la règle est par personne).
pub struct HouseholdTax {
    pub estimate: Option<TaxEstimate>,
    pub adults: Vec<i64>,
    pub per_too_old: Vec<i64>,
}

impl HouseholdTax {
    /// Tous les adultes du foyer ont passé 70 ans : plus aucun versement PER déductible.
    pub fn all_too_old(&self) -> bool {
        !self.adults.is_empty() && self.adults.iter().all(|a| self.per_too_old.contains(a))
    }
}

/// Coefficient prudent du net versé (après impôt à la source) au net imposable,
/// pour les salaires et pensions saisis au budget.
const NET_PAID_TO_TAXABLE: f64 = 1.10;

/// Impôt du foyer fiscal du périmètre : avis d'impôt s'il est saisi, sinon
/// estimation d'après les bulletins (abattement de 10 % par personne), les
/// revenus d'activité, pensions et loyers du budget et les factures
/// d'indépendant. Source unique de la tranche marginale.
pub fn household_tax(s: &Store, scope: &Scope, today: NaiveDate) -> Result<HouseholdTax> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let profile = s.finance_profile()?;
    let (adults, children, lives_alone) =
        tax_household(&people, &persons, s.couple_union()?, today);
    let by_slips = salary::taxable_by_person(&s.list_payslips()?, today);
    // Factures d'indépendant : revenu après abattement micro ; avec le versement
    // libératoire, hors barème mais retenu pour le taux effectif.
    let by_invoices =
        thunes_core::freelance::income_by_person(&s.list_activities()?, &s.list_invoices()?, today);
    let retirement = s.retirement_records()?;
    let me = s.me()?;
    // Lignes du foyer sans personne (loyers, pensions) : rattachées au foyer de « Moi ».
    let shared_to = (adults.len() == 2 || adults.contains(&me)).then(|| adults[0]);
    let incomes: Vec<PersonIncome> = adults
        .iter()
        .map(|p| {
            let freelance = by_invoices.get(p).map(|st| st.taxable_cents);
            let slips = by_slips.get(p).copied();
            let mut salaries = slips.map_or(0.0, |t| t as f64);
            let mut pensions = 0.0;
            let mut other = freelance.unwrap_or(0) as f64;
            let mine = |l: &&IncomeLine| {
                l.person_id == Some(*p) || (l.person_id.is_none() && shared_to == Some(*p))
            };
            for l in profile.incomes.iter().filter(mine) {
                let annual = l.amount_cents as f64 * l.frequency.per_year();
                match l.kind {
                    // micro-foncier : abattement de 30 %
                    IncomeKind::Loyers => other += annual * 0.70,
                    // Pensions remontées au net imposable, abattues ensuite pour tout le foyer
                    IncomeKind::Pension => pensions += annual * NET_PAID_TO_TAXABLE,
                    // Les bulletins donnent déjà les salaires ; les lignes sans personne restent au foyer.
                    _ if slips.is_some() || l.person_id.is_none() => {}
                    // Un revenu d'indépendant sans factures est pris tel quel (résultat imposable).
                    IncomeKind::Independant if freelance.is_some() => {}
                    IncomeKind::Independant => other += annual,
                    IncomeKind::Salaire | IncomeKind::Prime | IncomeKind::TreiziemeMois => {
                        salaries += annual * NET_PAID_TO_TAXABLE
                    }
                    _ => {}
                }
            }
            // Déjà retraité sans ligne « Pension » au budget : la pension saisie avec la retraite.
            let has_pension_line = profile
                .incomes
                .iter()
                .any(|l| l.kind == IncomeKind::Pension && mine(&l));
            if !has_pension_line
                && let Some(r) = retirement
                    .get(p)
                    .filter(|r| r.status == thunes_core::retirement::Status::Retraite)
                && let Some(m) = r.current_pension_cents
            {
                pensions += m as f64 * 12.0 * NET_PAID_TO_TAXABLE;
            }
            PersonIncome {
                salaries_cents: salaries.round() as Cents,
                pensions_cents: pensions.round() as Cents,
                other_cents: other.round() as Cents,
            }
        })
        .collect();
    let extra: Cents = adults
        .iter()
        .filter_map(|p| by_invoices.get(p))
        .map(|st| st.liberatoire_base_cents)
        .sum();
    let household = TaxHousehold {
        adults: adults.len() as u32,
        children,
        lives_alone,
        taxable_cents: salary::household_taxable(&incomes),
        effective_rate_extra_cents: extra,
    };
    let notice = s.tax_notice()?;
    let per_too_old = adults
        .iter()
        .copied()
        .filter(|id| {
            people
                .iter()
                .find(|p| p.id == *id)
                .and_then(|p| p.age_at(today))
                .is_some_and(|a| a >= 70)
        })
        .collect();
    Ok(HouseholdTax {
        estimate: salary::estimate_tax(&household, notice.as_ref()),
        adults,
        per_too_old,
    })
}

/// Tranche à la sortie du PER et horizon de blocage : pensions estimées des
/// adultes du foyer fiscal (écran Retraite) et leur premier départ. Source
/// unique pour le conseil PER et les projections.
pub(crate) fn per_exit(s: &Store, ht: &HouseholdTax, today: NaiveDate) -> salary::per::ExitGuess {
    let plans = s.pension_plans(&ht.adults, today).unwrap_or_default();
    let pensions: Vec<Cents> = plans.iter().map(|p| p.planned.monthly_net_cents).collect();
    let first = plans
        .iter()
        .map(|p| p.planned.start)
        .filter(|d| *d > today)
        .min();
    salary::per::guess_exit(ht.estimate.as_ref(), &pensions, first, today)
}

/// Conseil PER du périmètre (verdict du moteur unique), pour le rappel de fin
/// d'année et la boîte « À faire ».
pub(crate) fn per_advice(
    s: &Store,
    scope: &Scope,
    today: NaiveDate,
    ind: &Indicators,
) -> Result<Option<salary::per::PerAdvice>> {
    Ok(household_advice(s, scope, today, ind)?.1.per)
}

/// Bulletins du périmètre et plan d'épargne (avec le conseil PER).
fn household_advice(
    s: &Store,
    scope: &Scope,
    today: NaiveDate,
    ind: &Indicators,
) -> Result<(salary::SalaryReport, salary::Advice)> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let all_slips = s.list_payslips()?;
    let all_extras = s.list_pay_extras()?;
    let profile = s.finance_profile()?;
    let report = salary::report(&all_slips, &all_extras, &persons, today, profile.inflation);

    // Autres revenus du périmètre : tout sauf les salaires déjà donnés par les bulletins.
    let with_slips: Vec<i64> = report.persons.iter().map(|p| p.person_id).collect();
    let all_household = people
        .iter()
        .filter(|p| p.in_household)
        .all(|p| persons.contains(&p.id));
    let other: f64 = profile
        .incomes
        .iter()
        .filter(|l| match l.person_id {
            Some(p) => persons.contains(&p),
            None => all_household,
        })
        .filter(|l| {
            let salary_kind = matches!(
                l.kind,
                IncomeKind::Salaire
                    | IncomeKind::Prime
                    | IncomeKind::TreiziemeMois
                    | IncomeKind::Interessement
            );
            !(salary_kind && l.person_id.is_some_and(|p| with_slips.contains(&p)))
        })
        .map(|l| l.frequency.monthly(l.amount_cents))
        .sum();

    let ht = household_tax(s, scope, today)?;
    let accounts = s.list_accounts()?;
    // Versements de l'année sur les PER des adultes du foyer fiscal de moins de 70 ans.
    let per_paid: Cents = ind
        .ceilings
        .per
        .iter()
        .filter(|p| {
            p.person_id
                .is_none_or(|id| ht.adults.contains(&id) && !ht.per_too_old.contains(&id))
        })
        .map(|p| p.paid_this_year_cents)
        .sum();
    let weights = s.owner_shares(scope)?;
    let projects = crate::projects::summary_for(s, scope, today)?;
    let held = |k: AccountKind| {
        accounts
            .iter()
            .any(|a| !a.archived && a.kind == k && weights.get(&a.id).copied().unwrap_or(0.0) > 0.0)
    };
    let inp = AdviceInputs {
        other_income_monthly_cents: other.round() as Cents,
        expenses_monthly_cents: ind.expenses.monthly_cents,
        essential_monthly_cents: ind.expenses.essential_monthly_cents,
        expenses_source: source_str(ind.expenses.source),
        actual_monthly_cents: (ind.savings.source != Source::Aucune)
            .then_some(ind.savings.monthly_cents),
        actual_source: source_str(ind.savings.source),
        emergency_gap_cents: ind.emergency.gap_cents,
        emergency_target_cents: ind.emergency.target_cents,
        rfr_cents: s.tax_notice()?.and_then(|n| n.rfr_cents),
        tax: ht.estimate.clone(),
        per_too_old: ht.all_too_old(),
        per_too_old_persons: ht.per_too_old.clone(),
        per_paid_cents: per_paid,
        per_exit: Some(per_exit(s, &ht, today)),
        has_pee: held(AccountKind::EpargneSalariale),
        has_per: held(AccountKind::Per),
        has_lep: held(AccountKind::Lep),
        projects_monthly_cents: projects.monthly_cents,
        projects_count: projects.projects.len(),
        projects_late: projects.late,
        provisions_monthly_cents: projects.provisions_monthly_cents,
        provisions_count: projects.provisions.len(),
    };
    let advice = salary::advice(&report, &inp, &all_extras, &persons, today);
    Ok((report, advice))
}

fn overview(s: &Store, scope: &Scope, today: NaiveDate) -> Result<SalaryOverview> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let all_slips = s.list_payslips()?;
    let all_extras = s.list_pay_extras()?;
    let profile = s.finance_profile()?;
    let ind: Indicators = indicators_for(s, scope, today)?;
    let (report, advice) = household_advice(s, scope, today, &ind)?;

    let mut employers: Vec<String> = all_slips
        .iter()
        .map(|p| p.employer.clone())
        .filter(|e| !e.is_empty())
        .collect();
    employers.sort();
    employers.dedup();
    let links = persons
        .iter()
        .map(|pid| {
            let lines: Vec<&IncomeLine> = profile
                .incomes
                .iter()
                .filter(|l| l.person_id == Some(*pid) && l.kind == IncomeKind::Salaire)
                .collect();
            BudgetLink {
                person_id: *pid,
                linked_line: lines.iter().find(|l| l.from_payslips).map(|l| l.id.clone()),
                manual_monthly_cents: lines
                    .iter()
                    .filter(|l| !l.from_payslips)
                    .map(|l| l.frequency.monthly(l.amount_cents).round() as Cents)
                    .sum(),
            }
        })
        .collect();
    let to_complete = all_slips
        .iter()
        .rev()
        .filter(|p| persons.contains(&p.person_id) && p.source != "saisie")
        .filter_map(|p| {
            let missing = p.missing_detail_fields();
            (!missing.is_empty()).then(|| ToComplete {
                id: p.id,
                missing: missing.iter().map(|(_, l)| l.to_string()).collect(),
                fields: missing.iter().map(|(k, _)| k.to_string()).collect(),
            })
        })
        .collect();
    Ok(SalaryOverview {
        to_complete,
        report,
        advice,
        payslips: all_slips
            .into_iter()
            .filter(|p| persons.contains(&p.person_id))
            .rev()
            .collect(),
        extras: all_extras
            .into_iter()
            .filter(|e| persons.contains(&e.person_id))
            .rev()
            .collect(),
        employers,
        links,
        persons,
    })
}

#[tauri::command(async)]
pub fn salary_overview(state: State<'_, AppState>, scope: Option<Scope>) -> Result<SalaryOverview> {
    let today = Local::now().date_naive();
    state.with_reader(|s| overview(s, &scope.unwrap_or_default(), today))
}

/// Intérêt d'un versement PER pour le périmètre (verdict du moteur unique).
#[tauri::command(async)]
pub fn per_verdict(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<Option<salary::per::PerAdvice>> {
    let today = Local::now().date_naive();
    let scope = scope.unwrap_or_default();
    state.with_reader(|s| {
        let ind = indicators_for(s, &scope, today)?;
        per_advice(s, &scope, today, &ind)
    })
}

/// Impôt du foyer (avis ou estimation) : tranche utilisée par la crypto, les projections…
#[tauri::command(async)]
pub fn household_tax_estimate(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<Option<TaxEstimate>> {
    state.with_reader(|s| {
        Ok(household_tax(s, &scope.unwrap_or_default(), Local::now().date_naive())?.estimate)
    })
}

#[tauri::command(async)]
pub fn tax_notice(state: State<'_, AppState>) -> Result<TaxNotice> {
    state.with_reader(|s| Ok(s.tax_notice()?.unwrap_or_default()))
}

#[tauri::command(async)]
pub fn set_tax_notice(state: State<'_, AppState>, notice: TaxNotice) -> Result<()> {
    state.with_store(|s| s.set_tax_notice(&notice))
}

#[tauri::command(async)]
pub fn save_payslip(state: State<'_, AppState>, payslip: Payslip) -> Result<i64> {
    state.with_store(|s| s.save_payslip(&payslip, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_payslip(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_payslip(id, Local::now().date_naive()))
}

/// Contrôles de cohérence d'un bulletin en cours de saisie (jamais bloquants).
#[tauri::command(async)]
pub fn payslip_checks(state: State<'_, AppState>, payslip: Payslip) -> Result<Vec<String>> {
    let mut out = payslip.checks();
    if payslip.person_id > 0
        && let Some(existing) = state
            .with_store(|s| s.find_payslip(payslip.person_id, &payslip.month, &payslip.employer))?
        && existing.id != payslip.id
    {
        out.insert(
            0,
            format!(
                "Un bulletin de ce mois existe déjà ({} net versé) : il sera remplacé.",
                salary::euros(existing.net_paid_cents)
            ),
        );
    }
    Ok(out)
}

/// Règles du bulletin selon son mois : champs qui existaient, repères réglementaires.
#[tauri::command(async)]
pub fn payslip_era(month: String) -> salary::era::PayslipEra {
    salary::era::of(&month)
}

#[tauri::command(async)]
pub fn save_pay_extra(state: State<'_, AppState>, extra: PayExtra) -> Result<i64> {
    state.with_store(|s| s.save_pay_extra(&extra, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_pay_extra(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_pay_extra(id))
}

/// Lit un bulletin PDF, sans rien enregistrer : l'utilisateur vérifie d'abord.
#[tauri::command]
pub async fn payslip_read(state: State<'_, AppState>, bytes: Vec<u8>) -> Result<Vec<PayslipDraft>> {
    let persons: Vec<(i64, String)> = state.with_store(|s| {
        Ok(s.list_persons()?
            .into_iter()
            .filter(|p| !p.archived)
            .map(|p| (p.id, p.name))
            .collect())
    })?;
    let mut drafts = tauri::async_runtime::spawn_blocking(move || pdf::parse(&bytes, &persons))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))??;
    let me = state.with_store(|s| s.me())?;
    let known: Vec<String> = state.with_store(|s| {
        Ok(s.list_payslips()?
            .into_iter()
            .map(|p| p.employer)
            .filter(|e| !e.is_empty())
            .collect())
    })?;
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
#[tauri::command(async)]
pub fn payslip_queue(state: State<'_, AppState>) -> Result<Vec<QueuedPayslip>> {
    state.with_store(|s| s.payslip_queue())
}

/// Ajoute des bulletins lus à la file, sans doublon.
/// Avec `save_complete`, les bulletins complets et cohérents sont enregistrés
/// directement : seuls les autres passent par la vérification.
#[tauri::command(async)]
pub fn enqueue_payslips(
    state: State<'_, AppState>,
    items: Vec<QueuedPayslip>,
    include_saved: bool,
    save_complete: Option<bool>,
) -> Result<QueueAdd> {
    let today = save_complete
        .unwrap_or(false)
        .then(|| Local::now().date_naive());
    state.with_store(|s| s.import_payslips(items, include_saved, today))
}

/// Remplace la file : bulletin validé ou ignoré, correction en cours.
#[tauri::command(async)]
pub fn set_payslip_queue(state: State<'_, AppState>, queue: Vec<QueuedPayslip>) -> Result<()> {
    state.with_store(|s| s.set_payslip_queue(&queue))
}

/// Relie la ligne « Salaire » du budget d'une personne à ses bulletins (la crée
/// au besoin), ou défait ce lien.
#[tauri::command(async)]
pub fn link_salary_budget(state: State<'_, AppState>, person_id: i64, linked: bool) -> Result<()> {
    state.with_store(|s| s.link_salary_budget(person_id, linked, Local::now().date_naive()))
}

#[cfg(test)]
#[allow(clippy::inconsistent_digit_grouping)]
mod tests {
    use super::*;
    use chrono::Datelike;
    use thunes_core::people::NewPerson;
    use thunes_core::salary::tax;

    #[test]
    fn foyer_fiscal() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let lea = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Conjoint,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
            })
            .unwrap();
        s.create_person(&NewPerson {
            name: "Emma".into(),
            relation: Relation::Enfant,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
        })
        .unwrap();
        let people = s.list_persons().unwrap();
        let today = Local::now().date_naive();
        assert_eq!(
            tax_household(&people, &[me, lea.id], Some(Union::Pacse), today),
            (vec![me, lea.id], 1, false)
        );
        // Concubins : chacun seul, enfants rattachés à « Moi », pas de case T
        assert_eq!(
            tax_household(&people, &[me], Some(Union::Concubin), today),
            (vec![me], 1, false)
        );
        assert_eq!(
            tax_household(&people, &[lea.id], Some(Union::Concubin), today),
            (vec![lea.id], 0, false)
        );
        assert_eq!(
            tax_household(&people, &[lea.id], Some(Union::MarieCommunaute), today)
                .0
                .len(),
            2
        );
    }

    fn line(kind: IncomeKind, monthly: Cents, person: Option<i64>) -> IncomeLine {
        IncomeLine {
            id: format!("{kind:?}"),
            person_id: person,
            label: String::new(),
            kind,
            amount_cents: monthly,
            frequency: thunes_core::finance::profile::Frequency::Mensuel,
            from_payslips: false,
            from_invoices: false,
        }
    }

    #[test]
    fn impot_estime_avec_pensions_loyers_et_bulletins() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = Local::now().date_naive();
        // Retraité seul : 2 500 € de pension nette par mois, sans avis d'impôt
        let mut profile = s.finance_profile().unwrap();
        profile.incomes = vec![line(IncomeKind::Pension, 2_500_00, Some(me))];
        s.save_finance_profile(&profile).unwrap();
        let t = household_tax(&s, &Scope::default(), today)
            .unwrap()
            .estimate
            .expect("impôt estimé");
        assert_eq!(t.taxable_cents, tax::taxable_from_pensions(&[33_000_00]));
        assert!(t.tax_cents > 0 && t.marginal_rate >= 0.11);
        // Salarié avec bulletins et un studio loué 750 € par mois (ligne du foyer) :
        // les loyers comptent aussi dans la branche « bulletins »
        profile.incomes = vec![line(IncomeKind::Loyers, 750_00, None)];
        s.save_finance_profile(&profile).unwrap();
        let year = today.year() - 1;
        for m in 1..=12 {
            let slip = Payslip {
                person_id: me,
                month: format!("{year}-{m:02}"),
                net_paid_cents: 3_000_00,
                net_taxable_cents: Some(3_300_00),
                ..Default::default()
            };
            s.save_payslip(&slip, today).unwrap();
        }
        let t = household_tax(&s, &Scope::default(), today)
            .unwrap()
            .estimate
            .expect("impôt estimé");
        assert_eq!(
            t.taxable_cents,
            tax::taxable_from_salaries(39_600_00) + 6_300_00
        );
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
