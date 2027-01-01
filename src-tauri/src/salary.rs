//! Salary tracking commands: payslips, employee savings,
//! year-by-year analysis and savings advice.

use chrono::{Datelike, Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::finance::profile::{IncomeKind, IncomeLine};
use thunes_core::finance::{Indicators, Source};
use thunes_core::life_insurance::Union;
use thunes_core::model::{AccountKind, Cents};
use thunes_core::people::{Person, Relation, Scope};
use thunes_core::salary::notice::{self, NoticeReading};
use thunes_core::salary::pdf::{self, PayslipDraft};
use thunes_core::salary::{
    self, Advice, AdviceInputs, PayExtra, Payslip, PersonIncome, SalaryReport, TaxEstimate,
    TaxHousehold, TaxNotice,
};
use thunes_core::store::{QueueAdd, QueuedPayslip};
use thunes_core::{Error, Result, Store};

use crate::AppState;
use crate::finance::indicators_for;

/// The budget's « Salaire » line and its link to the payslips.
#[derive(Serialize)]
pub struct BudgetLink {
    pub person_id: i64,
    /// Budget line that follows the payslips, if there is one.
    pub linked_line: Option<String>,
    /// Amount entered by hand in the budget (unlinked Salaire lines).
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
    /// Imported payslips missing an optional detail (health insurance, employer
    /// cost), most recent first: to be completed one by one.
    pub to_complete: Vec<ToComplete>,
}

#[derive(Serialize)]
pub struct ToComplete {
    pub id: i64,
    pub missing: Vec<String>,
    /// Corresponding form fields (`health_cents`…), shown first.
    pub fields: Vec<String>,
}

fn source_str(s: Source) -> String {
    match s {
        Source::Operations => "operations",
        Source::NetWorth => "patrimoine",
        Source::Budget => "budget",
        Source::Unavailable => "aucune",
    }
    .into()
}

fn alive(p: &Person) -> bool {
    !p.archived && p.death_date.is_none()
}

/// Estimated tax household: a married or PACS couple is taxed jointly, otherwise
/// each one alone; children under 21 on 1 January are dependents (attached to
/// « Moi » (me) for an unmarried cohabiting couple). Also returns « vit seul »
/// (lives alone, case T) and whether the parent is widowed.
fn tax_household(
    persons_all: &[Person],
    scope_persons: &[i64],
    union: Option<Union>,
    today: NaiveDate,
) -> (Vec<i64>, u32, bool, bool) {
    let me = persons_all
        .iter()
        .find(|p| p.relation == Relation::Me && alive(p));
    let spouse = persons_all
        .iter()
        .find(|p| p.relation == Relation::Spouse && alive(p) && p.in_household);
    let joint = union.is_none_or(|u| u.married() || u == Union::CivilPartnership);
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
            .filter(|p| p.relation == Relation::Child && alive(p) && p.in_household)
            .filter(|p| salary::counted_child(p.birth_date, today.year()))
            .count() as u32
    } else {
        0
    };
    // Widowed since a previous year: the couple's parts are kept with children.
    let widowed = joint
        && spouse.is_none()
        && me.is_some_and(|m| m.id == reference)
        && persons_all.iter().any(|p| {
            p.relation == Relation::Spouse
                && p.death_date.is_some_and(|d| d.year() < today.year())
        });
    (adults, children, spouse.is_none(), widowed)
}

/// Tax of the tax household and the adults of that household aged 70 or over (their
/// PER contributions are no longer deductible, LF 2026 (2026 Finance Act): the rule is per person).
pub struct HouseholdTax {
    pub estimate: Option<TaxEstimate>,
    pub adults: Vec<i64>,
    pub per_too_old: Vec<i64>,
}

impl HouseholdTax {
    /// All adults of the household are over 70: no PER contribution is deductible any more.
    pub fn all_too_old(&self) -> bool {
        !self.adults.is_empty() && self.adults.iter().all(|a| self.per_too_old.contains(a))
    }
}

/// Conservative ratio from net paid (after withholding tax) to net taxable,
/// for salaries entered in the budget.
const NET_PAID_TO_TAXABLE: f64 = 1.10;

/// Tax of the scope's tax household: the avis d'impôt if entered, otherwise
/// an estimate based on the payslips (10% allowance per person), the
/// budget's earned income, pensions and rent, and the self-employment
/// invoices. Single source of the marginal tax bracket.
pub fn household_tax(s: &Store, scope: &Scope, today: NaiveDate) -> Result<HouseholdTax> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let profile = s.finance_profile()?;
    let (adults, children, lives_alone, widowed) =
        tax_household(&people, &persons, s.couple_union()?, today);
    let by_slips = salary::taxable_by_person(&s.list_payslips()?, today);
    // Self-employment invoices: income after the micro allowance; with the versement
    // libératoire (flat-rate withholding), outside the tax scale but used for the effective rate.
    let by_invoices =
        thunes_core::freelance::income_by_person(&s.list_activities()?, &s.list_invoices()?, today);
    let retirement = s.retirement_records()?;
    let notice = s.tax_notice()?;
    // Pensions: net before tax → taxable (deductible CSG), same ratio as the PER
    // exit; the withholding rate of the notice brings back the net before tax.
    let withholding = notice
        .as_ref()
        .and_then(|n| n.withholding_rate)
        .filter(|r| (0.0..0.5).contains(r))
        .unwrap_or(0.0);
    let pension_to_taxable = salary::per::PENSION_TAXABLE_PER_NET / (1.0 - withholding);
    let me = s.me()?;
    // Household lines without a person (rent, pensions): attached to the household of « Moi » (me).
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
                    // micro-foncier: 30% allowance
                    IncomeKind::Rents => other += annual * 0.70,
                    // Pensions grossed up to net taxable, then the allowance is applied for the whole household
                    IncomeKind::Pension => pensions += annual * pension_to_taxable,
                    // The payslips already give the salaries; lines without a person stay with the household.
                    _ if slips.is_some() || l.person_id.is_none() => {}
                    // Self-employment income without invoices is taken as is (taxable profit).
                    IncomeKind::SelfEmployed if freelance.is_some() => {}
                    IncomeKind::SelfEmployed => other += annual,
                    IncomeKind::Salary | IncomeKind::Bonus | IncomeKind::ThirteenthMonth => {
                        salaries += annual * NET_PAID_TO_TAXABLE
                    }
                    _ => {}
                }
            }
            // Already retired without a « Pension » line in the budget: the pension entered with the retirement data.
            let has_pension_line = profile
                .incomes
                .iter()
                .any(|l| l.kind == IncomeKind::Pension && mine(&l));
            if !has_pension_line
                && let Some(r) = retirement
                    .get(p)
                    .filter(|r| r.status == thunes_core::retirement::Status::Retired)
                && let Some(m) = r.current_pension_cents
            {
                pensions += m as f64 * 12.0 * pension_to_taxable;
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
    let year = today.year();
    // 65 or over on 31 December: special allowance on modest incomes.
    let seniors = adults
        .iter()
        .filter_map(|id| people.iter().find(|p| p.id == *id)?.birth_date)
        .filter(|b| b.year() + 65 <= year)
        .count() as u32;
    let mut household = TaxHousehold {
        adults: adults.len() as u32,
        children,
        lives_alone,
        widowed,
        taxable_cents: 0,
        effective_rate_extra_cents: extra,
        income_year: today.year(),
    };
    let exempt = notice
        .as_ref()
        .is_some_and(|n| salary::untaxed_notice(&household, n, year - 1));
    household.taxable_cents = salary::household_taxable_with(&incomes, year, exempt, seniors);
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

/// Tax bracket at PER exit and lock-up horizon: estimated pensions of the
/// tax household's adults (Retraite screen) and their first retirement. Single
/// source for the PER advice and the projections.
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

/// PER advice for the scope (verdict of the single engine), for the year-end
/// reminder and the « À faire » (to do) box.
pub(crate) fn per_advice(
    s: &Store,
    scope: &Scope,
    today: NaiveDate,
    ind: &Indicators,
) -> Result<Option<salary::per::PerAdvice>> {
    Ok(household_advice(s, scope, today, ind)?.1.per)
}

/// The scope's payslips and savings plan (with the PER advice).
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

    // Other incomes in the scope: everything except salaries already given by the payslips.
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
                IncomeKind::Salary
                    | IncomeKind::Bonus
                    | IncomeKind::ThirteenthMonth
                    | IncomeKind::ProfitSharing
            );
            !(salary_kind && l.person_id.is_some_and(|p| with_slips.contains(&p)))
        })
        .map(|l| l.frequency.monthly(l.amount_cents))
        .sum();

    let ht = household_tax(s, scope, today)?;
    let accounts = s.list_accounts()?;
    // The year's contributions to the PERs of the tax household's adults under 70.
    let young: Vec<_> = ind
        .ceilings
        .per
        .iter()
        .filter(|p| {
            p.person_id
                .is_none_or(|id| ht.adults.contains(&id) && !ht.per_too_old.contains(&id))
        })
        .collect();
    let per_paid: Cents = young.iter().map(|p| p.paid_this_year_cents).sum();
    let per_paid_last_year: Cents = young.iter().map(|p| p.paid_last_year_cents).sum();
    // A spouse outside the scope has at least the floor (shared by the couple).
    let floor = thunes_core::rules::per_bounds(today.year()).0;
    let others = ht
        .adults
        .iter()
        .filter(|id| !ht.per_too_old.contains(id))
        .filter(|id| !young.iter().any(|p| p.person_id == Some(**id)))
        .count() as Cents;
    let per_ceiling: Cents =
        young.iter().map(|p| p.ceiling_cents).sum::<Cents>() + others * floor;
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
        actual_monthly_cents: (ind.savings.source != Source::Unavailable)
            .then_some(ind.savings.monthly_cents),
        actual_source: source_str(ind.savings.source),
        emergency_gap_cents: ind.emergency.gap_cents,
        emergency_target_cents: ind.emergency.target_cents,
        rfr_cents: s.tax_notice()?.and_then(|n| n.rfr_cents),
        territory: s.finance_profile()?.territory,
        tax: ht.estimate.clone(),
        per_too_old: ht.all_too_old(),
        per_too_old_persons: ht.per_too_old.clone(),
        per_paid_cents: per_paid,
        per_paid_last_year_cents: per_paid_last_year,
        per_ceiling_estimate_cents: (!ht.adults.is_empty()).then_some(per_ceiling),
        per_exit: Some(per_exit(s, &ht, today)),
        has_pee: held(AccountKind::EmployeeSavings),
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
                .filter(|l| l.person_id == Some(*pid) && l.kind == IncomeKind::Salary)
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

/// Whether a PER contribution is worthwhile for the scope (verdict of the single engine).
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

/// Household tax (notice or estimate): bracket used by crypto, projections…
#[tauri::command(async)]
pub fn household_tax_estimate(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<Option<TaxEstimate>> {
    state.with_reader(|s| {
        Ok(household_tax(s, &scope.unwrap_or_default(), Local::now().date_naive())?.estimate)
    })
}

/// Result of a check of the official-rates feed.
#[derive(serde::Serialize, Default)]
pub struct RulesRefresh {
    /// Already checked today: nothing downloaded.
    pub skipped: bool,
    /// Official figures that changed (shown in « À faire »).
    pub changes: Vec<thunes_core::rules::changes::RuleChange>,
    pub error: Option<String>,
    /// Last download of the feed, and the day the feed was last reviewed.
    pub checked_on: Option<NaiveDate>,
    pub feed_updated: Option<NaiveDate>,
}

/// Downloads the official-rates feed once a day (or now with `force`),
/// validates and installs it, then records what changed.
#[tauri::command]
pub async fn rules_refresh(state: State<'_, AppState>, force: bool) -> Result<RulesRefresh> {
    let today = Local::now().date_naive();
    let status = |s: &thunes_core::Store| -> Result<(Option<NaiveDate>, Option<NaiveDate>)> {
        Ok((
            s.rules_feed_checked()?,
            s.rules_feed()?.and_then(|f| f.updated),
        ))
    };
    if !force && state.with_reader(|s| s.rules_feed_checked())? == Some(today) {
        let (checked_on, feed_updated) = state.with_reader(status)?;
        return Ok(RulesRefresh {
            skipped: true,
            checked_on,
            feed_updated,
            ..Default::default()
        });
    }
    let mut out = RulesRefresh::default();
    match thunes_sync::rules::fetch(thunes_core::rules::feed::URL).await {
        Ok(text) => match serde_json::from_str::<thunes_core::rules::feed::Feed>(&text) {
            Ok(feed) => {
                if let Err(e) = state.with_store(|s| s.save_rules_feed(&feed, today)) {
                    out.error = Some(format!("taux officiels refusés : {e}"));
                    state.with_store(|s| s.set_rules_feed_checked(today))?;
                }
            }
            Err(e) => out.error = Some(format!("taux officiels illisibles : {e}")),
        },
        Err(e) => out.error = Some(e.to_string()),
    }
    out.changes = state.with_store(|s| s.check_rule_changes(today))?;
    (out.checked_on, out.feed_updated) = state.with_reader(status)?;
    Ok(out)
}

/// Official figures that changed and are not read yet.
#[tauri::command(async)]
pub fn rule_changes(
    state: State<'_, AppState>,
) -> Result<Vec<thunes_core::rules::changes::RuleChange>> {
    state.with_reader(|s| s.rule_changes(Local::now().date_naive()))
}

/// Yearly figures in use this year (thunes_core::rules): PASS, PER bounds…
#[tauri::command]
pub fn rules_info() -> thunes_core::rules::RulesInfo {
    thunes_core::rules::info(Local::now().date_naive().year())
}

#[tauri::command(async)]
pub fn tax_notice(state: State<'_, AppState>) -> Result<TaxNotice> {
    state.with_reader(|s| Ok(s.tax_notice()?.unwrap_or_default()))
}

#[tauri::command(async)]
pub fn set_tax_notice(state: State<'_, AppState>, notice: TaxNotice) -> Result<()> {
    state.with_store(|s| s.set_tax_notice(&notice))
}

/// Reads a tax notice (PDF, scan or photo): 2D-Doc checked against the DGFiP
/// keys, plus the figures of its text. Saves nothing: the « Mon impôt » form
/// is filled for review.
#[tauri::command]
pub async fn tax_notice_read(state: State<'_, AppState>, bytes: Vec<u8>) -> Result<NoticeReading> {
    let mut reading = tauri::async_runtime::spawn_blocking(move || notice::read(&bytes))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))??;
    // A notice of another household (parents, a friend…): flag it.
    let names: Vec<String> = state.with_reader(|s| {
        Ok(s.list_persons()?
            .into_iter()
            .filter(|p| !p.archived)
            .map(|p| p.name)
            .collect())
    })?;
    if let Some(note) = notice::foreign_household(&reading.declarants, &names) {
        reading.notes.push(note);
    }
    Ok(reading)
}

/// Is this file a tax notice? (bulk import and payslip drop zone route it
/// to « Mon impôt »).
#[tauri::command]
pub async fn is_tax_notice(file_name: String, bytes: Vec<u8>) -> Result<bool> {
    tauri::async_runtime::spawn_blocking(move || notice::looks_like(&file_name, &bytes))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))
}

#[tauri::command(async)]
pub fn save_payslip(state: State<'_, AppState>, payslip: Payslip) -> Result<i64> {
    state.with_store(|s| s.save_payslip(&payslip, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_payslip(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_payslip(id, Local::now().date_naive()))
}

/// Consistency checks on a payslip being entered (never blocking).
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

/// Payslip rules according to its month: fields that existed, regulatory benchmarks.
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

/// Reads a PDF payslip, without saving anything: the user checks first.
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
        // Employer misread by OCR (« GROY/PE ALLO-MEDIA »): we take the already known name.
        if let Some(name) = pdf::closest_employer(&d.payslip.employer, &known) {
            d.payslip.employer = name;
        }
    }
    Ok(drafts)
}

/// Imported payslips waiting to be checked (resumed on reopening).
#[tauri::command(async)]
pub fn payslip_queue(state: State<'_, AppState>) -> Result<Vec<QueuedPayslip>> {
    state.with_store(|s| s.payslip_queue())
}

/// Adds read payslips to the queue, without duplicates.
/// With `save_complete`, complete and consistent payslips are saved
/// directly: only the others go through checking.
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

/// Replaces the queue: payslip approved or skipped, correction in progress.
#[tauri::command(async)]
pub fn set_payslip_queue(state: State<'_, AppState>, queue: Vec<QueuedPayslip>) -> Result<()> {
    state.with_store(|s| s.set_payslip_queue(&queue))
}

/// Links a person's budget « Salaire » line to their payslips (creating it
/// if needed), or undoes that link.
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
    fn tax_household_composition() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let lea = s
            .create_person(&NewPerson {
                name: "Léa".into(),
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
        s.create_person(&NewPerson {
            name: "Emma".into(),
            relation: Relation::Child,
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
        let people = s.list_persons().unwrap();
        let today = Local::now().date_naive();
        assert_eq!(
            tax_household(&people, &[me, lea.id], Some(Union::CivilPartnership), today),
            (vec![me, lea.id], 1, false, false)
        );
        // Unmarried cohabiting: each alone, children attached to « Moi », no case T
        assert_eq!(
            tax_household(&people, &[me], Some(Union::Cohabiting), today),
            (vec![me], 1, false, false)
        );
        assert_eq!(
            tax_household(&people, &[lea.id], Some(Union::Cohabiting), today),
            (vec![lea.id], 0, false, false)
        );
        assert_eq!(
            tax_household(&people, &[lea.id], Some(Union::MarriedCommunity), today)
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
            frequency: thunes_core::finance::profile::Frequency::Monthly,
            from_payslips: false,
            from_invoices: false,
        }
    }

    #[test]
    fn estimated_tax_with_pensions_rent_and_payslips() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = Local::now().date_naive();
        // Single retiree: €2,500 net pension per month, no avis d'impôt
        let mut profile = s.finance_profile().unwrap();
        profile.incomes = vec![line(IncomeKind::Pension, 2_500_00, Some(me))];
        s.save_finance_profile(&profile).unwrap();
        let t = household_tax(&s, &Scope::default(), today)
            .unwrap()
            .estimate
            .expect("estimated tax");
        assert_eq!(
            t.taxable_cents,
            tax::taxable_from_pensions(&[31_050_00], today.year())
        );
        assert!(t.tax_cents > 0 && t.marginal_rate >= 0.11);
        // Employee with payslips and a studio rented at €750 per month (household line):
        // the rent also counts in the « payslips » branch
        profile.incomes = vec![line(IncomeKind::Rents, 750_00, None)];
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
            .expect("estimated tax");
        assert_eq!(
            t.taxable_cents,
            tax::taxable_from_salaries(39_600_00, today.year()) + 6_300_00
        );
    }

    #[test]
    fn overview_without_payslip() {
        let s = Store::in_memory().unwrap();
        let o = overview(&s, &Scope::default(), Local::now().date_naive()).unwrap();
        assert_eq!(o.report.payslips, 0);
        assert!(o.payslips.is_empty());
        assert!(o.advice.tax.is_none());
    }
}
