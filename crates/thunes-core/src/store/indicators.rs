//! Indicateurs financiers d'un périmètre, rassemblés depuis le coffre : la
//! seule façon de les obtenir, pour des chiffres identiques sur tous les écrans
//! (accueil, salaire, impôt, bilan patrimonial…).

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};

use super::Store;
use crate::error::Result;
use crate::finance::profile::FinanceProfile;
use crate::finance::{self, Indicators, Inputs};
use crate::model::Cents;
use crate::people::Scope;

impl Store {
    /// Indicateurs d'un périmètre à une date.
    pub fn indicators(&self, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
        indicators_for(self, scope, today)
    }
}

fn indicators_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
    let accounts = s.list_accounts()?;
    let valuations = s.all_valuations()?;
    let properties = s.list_properties()?;
    let since = today.checked_sub_months(Months::new(14)).unwrap_or(today);
    let operations = s.operations_since(since)?;
    let profile = s.finance_profile()?;
    let weights = s.owner_shares(scope)?;
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let household: Vec<i64> = people
        .iter()
        .filter(|p| p.in_household && !p.archived)
        .map(|p| p.id)
        .collect();
    // Âge de référence : la personne choisie si une seule, sinon « Moi ».
    let me = s.me()?;
    let reference = if persons.len() == 1 { persons[0] } else { me };
    let age = people
        .iter()
        .find(|p| p.id == reference)
        .and_then(|p| p.age_at(today));
    let salary_taxable = crate::salary::taxable_by_person(&s.list_payslips()?, today);
    let activities = s.list_activities()?;
    let invoices = s.list_invoices()?;
    let payments: Vec<(NaiveDate, &str)> = operations
        .iter()
        .filter(|o| o.amount_cents < 0)
        .map(|o| (o.date, o.label.as_str()))
        .collect();
    let freelance_due =
        crate::freelance::unpaid_dues(&activities, &invoices, &persons, &payments, today);
    let freelance_pro: BTreeMap<i64, Cents> =
        crate::freelance::income_by_person(&activities, &invoices, today)
            .into_iter()
            .map(|(p, st)| (p, st.professional_cents))
            .collect();
    let msci = s.security_prices()?.series(crate::securities::MSCI_WORLD);
    let projects = s.projects_summary(scope, today)?;
    let pensions = s.pension_plans(&persons, today)?;
    let holders = holders(s, &accounts)?;
    let withholding = withholding_monthly(s, &profile, &persons, today)?;
    let line_fees = s.line_fees(today)?;
    let standing = s.list_standing_orders()?;
    Ok(finance::indicators(&Inputs {
        accounts: &accounts,
        valuations: &valuations,
        properties: &properties,
        operations: &operations,
        profile: &profile,
        weights: &weights,
        persons: &persons,
        household: &household,
        age,
        today,
        salary_taxable: &salary_taxable,
        freelance_pro: &freelance_pro,
        msci_world: (!msci.is_empty()).then_some(&msci),
        reserved: &projects.reserved_by_account,
        provisions: &projects.provisions_by_account,
        provisions_unassigned_cents: projects.provisions_unassigned_cents,
        pensions: &pensions,
        holders: &holders,
        withholding_monthly_cents: withholding,
        line_fees: &line_fees,
        standing: &standing,
        freelance_due_cents: freelance_due,
    }))
}

/// Titulaire principal de chaque compte (le premier propriétaire).
fn holders(s: &Store, accounts: &[crate::model::Account]) -> Result<HashMap<i64, i64>> {
    let ownership = s.ownership()?;
    Ok(accounts
        .iter()
        .filter_map(|a| {
            ownership
                .owners_of(a.id)
                .first()
                .map(|o| (a.id, o.person_id))
        })
        .collect())
}

/// Impôt prélevé à la source chaque mois sur les revenus des personnes retenues :
/// moyenne des 12 derniers mois de bulletins, sinon taux de l'avis appliqué aux
/// salaires, pensions et revenus d'indépendant du budget.
fn withholding_monthly(
    s: &Store,
    profile: &FinanceProfile,
    persons: &[i64],
    today: NaiveDate,
) -> Result<Cents> {
    let since = today.checked_sub_months(Months::new(12)).unwrap_or(today);
    let slips = s.list_payslips()?;
    let mut total = 0.0;
    let mut with_slips = vec![];
    for p in persons {
        let recent: Vec<_> = slips
            .iter()
            .filter(|x| x.person_id == *p && x.date().is_some_and(|d| d > since && d <= today))
            .collect();
        if recent.is_empty() {
            continue;
        }
        with_slips.push(*p);
        let months: std::collections::BTreeSet<&str> =
            recent.iter().map(|x| x.month.as_str()).collect();
        total += recent
            .iter()
            .map(|x| x.tax_cents.unwrap_or(0))
            .sum::<Cents>() as f64
            / months.len().max(1) as f64;
    }
    if let Some(rate) = s
        .tax_notice()?
        .and_then(|n| n.withholding_rate)
        .filter(|r| *r > 0.0 && *r < 1.0)
    {
        use crate::finance::profile::IncomeKind;
        let base: f64 = profile
            .incomes
            .iter()
            .filter(|l| {
                matches!(
                    l.kind,
                    IncomeKind::Salaire
                        | IncomeKind::Prime
                        | IncomeKind::TreiziemeMois
                        | IncomeKind::Pension
                        | IncomeKind::Independant
                )
            })
            .filter(|l| match l.person_id {
                Some(p) => persons.contains(&p) && !with_slips.contains(&p),
                // Ligne du foyer : déjà couverte par les bulletins, sauf une pension.
                None => with_slips.is_empty() || l.kind == IncomeKind::Pension,
            })
            .map(|l| l.frequency.monthly(l.amount_cents))
            .sum();
        // Le net versé est après impôt : net avant impôt = net versé / (1 − taux).
        total += base * rate / (1.0 - rate);
    }
    Ok(total.round() as Cents)
}
