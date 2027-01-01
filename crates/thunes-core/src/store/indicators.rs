//! Financial indicators of a scope, gathered from the vault: the
//! only way to obtain them, so the figures are identical on every screen
//! (home, salary, tax, net-worth report…).

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};

use super::Store;
use crate::error::Result;
use crate::finance::categorize::Categorizer;
use crate::finance::joint_transfers::{JointInput, TransferDay, transfer_days};
use crate::finance::profile::FinanceProfile;
use crate::finance::{self, HouseholdFacts, Indicators, Inputs};
use crate::joint::{JointSettings, Plan};
use crate::ledger::Attribution;
use crate::model::Cents;
use crate::people::{Person, Relation, Right, Scope};

impl Store {
    /// Indicators of a scope on a date.
    pub fn indicators(&self, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
        indicators_for(self, scope, today)
    }

    /// What was put aside each month over a period of the operations engine, with
    /// the same rule as the reference savings rate. No rate for a month that has
    /// just begun: half a month and an income are needed to say anything.
    pub fn period_saved(
        &self,
        scope: &Scope,
        o: &crate::ledger::Overview,
        today: NaiveDate,
    ) -> Result<finance::Saved> {
        // What the principal builds belongs to the owners: their share, as in the net worth.
        let owned = self.owner_shares(scope)?;
        let principal: f64 = self
            .list_properties()?
            .iter()
            .map(|p| {
                let w = owned.get(&p.account_id).copied().unwrap_or(0.0);
                p.loan_month(today).principal_cents as f64 * w
            })
            .sum();
        let paid = o
            .categories
            .iter()
            .find(|c| c.key == "depense:credit_immo")
            .map_or(0, |c| c.monthly_cents);
        let mut s = finance::saved(
            o.avg_income_cents,
            o.avg_co_holders_cents,
            o.avg_expense_cents,
            paid,
            principal.round() as Cents,
        );
        if o.in_progress && !crate::recap::can_conclude(today, o.avg_income_cents) {
            s.rate = None;
        }
        Ok(s)
    }

    /// Usual day of each person's transfer to the joint account, as the
    /// forecast uses it (« Compte commun » screen).
    pub fn joint_transfer_days(&self, today: NaiveDate) -> Result<Vec<TransferDay>> {
        let since = today.checked_sub_months(Months::new(7)).unwrap_or(today);
        let ops = self.operations_since(since)?;
        let rules = self.finance_profile()?.category_rules;
        let cats = Categorizer::new(&rules).categorize(&ops);
        let attribution = self.attribution(&Scope::default())?;
        let ctx = joint_context(self, &self.list_persons()?)?;
        Ok(ctx
            .input(&attribution)
            .map(|j| transfer_days(&j, &ops, &cats, today))
            .unwrap_or_default())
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
    let (flow_weights, attribution) = s.flows(scope)?;
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let ownership = s.ownership()?;
    let ifi_weights: HashMap<i64, f64> = properties
        .iter()
        .filter(|p| weights.get(&p.account_id).is_some_and(|w| *w > 0.0))
        .map(|p| {
            // an inherited dismembered property: the surviving spouse's legal usufruct
            let split = p.acquisition == crate::realestate::Acquisition::Inheritance;
            (p.account_id, ownership.ifi_share_of(p.account_id, &persons, &people, today, split))
        })
        .collect();
    let household: Vec<i64> = people
        .iter()
        .filter(|p| p.in_household && !p.archived)
        .map(|p| p.id)
        .collect();
    // Reference age: the chosen person if only one, otherwise « Moi ».
    let me = s.me()?;
    let reference = if persons.len() == 1 { persons[0] } else { me };
    let age = people
        .iter()
        .find(|p| p.id == reference)
        .and_then(|p| p.age_at(today));
    let salary_taxable = crate::salary::taxable_by_person(&s.list_payslips()?, today);
    // Each adult under 70 has a PER ceiling, with or without income.
    let per_adults: Vec<i64> = people
        .iter()
        .filter(|p| persons.contains(&p.id) && !p.archived && p.death_date.is_none())
        .filter(|p| matches!(p.relation, Relation::Me | Relation::Spouse))
        .filter(|p| p.age_at(today).is_none_or(|a| (18..70).contains(&a)))
        .map(|p| p.id)
        .collect();
    let per_match =
        crate::salary::per_match_by_person(&s.list_payslips()?, &s.list_pay_extras()?, today);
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
    let joint_ctx = joint_context(s, &people)?;
    let household_weights = s.owner_shares(&Scope::default())?;
    let assumptions = s.reference_assumptions()?;
    let household_facts = household_facts(s, &accounts, &people, me, today)?;
    Ok(finance::indicators(&Inputs {
        accounts: &accounts,
        valuations: &valuations,
        properties: &properties,
        operations: &operations,
        profile: &profile,
        weights: &weights,
        flow_weights: &flow_weights,
        ifi_weights: &ifi_weights,
        persons: &persons,
        household: &household,
        household_weights: &household_weights,
        assumptions: &assumptions,
        age,
        today,
        salary_taxable: &salary_taxable,
        freelance_pro: &freelance_pro,
        per_adults: &per_adults,
        per_match: &per_match,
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
        attribution: Some(&attribution),
        joint: joint_ctx.input(&attribution),
        household_facts: &household_facts,
    }))
}

/// Settings and saved plans of the joint account, for the forecast.
struct JointContext {
    settings: JointSettings,
    plans: Vec<Plan>,
    names: Vec<(i64, String)>,
}

impl JointContext {
    fn input<'a>(&'a self, attribution: &'a Attribution) -> Option<JointInput<'a>> {
        Some(JointInput {
            account_id: self.settings.account_id?,
            persons: &self.names,
            plans: &self.plans,
            days: &self.settings.transfer_days,
            attribution,
        })
    }
}

fn joint_context(s: &Store, people: &[Person]) -> Result<JointContext> {
    let settings = s.joint_settings()?;
    let plans = s.joint_plans()?;
    // Those who fund the account today, and those of the last plan.
    let mut ids = settings.persons.clone();
    if let Some(p) = plans.last() {
        ids.extend(p.contributions.iter().map(|c| c.person_id));
    }
    let mut names: Vec<(i64, String)> = vec![];
    for id in ids {
        if let Some(p) = people.iter().find(|p| p.id == id)
            && !names.iter().any(|(n, _)| *n == id)
        {
            let first = p.name.split_whitespace().next().unwrap_or(&p.name);
            names.push((id, first.to_string()));
        }
    }
    Ok(JointContext {
        settings,
        plans,
        names,
    })
}

/// Holders of each account and tax households. A minor child of the household
/// files with "Moi"; an adult one is presumed attached until 25 (studies) for the
/// PEA ceiling only.
fn household_facts(
    s: &Store,
    accounts: &[crate::model::Account],
    people: &[Person],
    me: i64,
    today: NaiveDate,
) -> Result<HouseholdFacts> {
    let ownership = s.ownership()?;
    let joint = s.joint_taxation()?;
    let mut facts = HouseholdFacts {
        joint_household: joint.then_some(me),
        cash: s.securities_cash()?,
        ..Default::default()
    };
    for a in accounts {
        let owners = ownership.owners_of(a.id);
        let usufruct = owners.iter().any(|o| o.right == Right::Usufruct);
        facts.owners.insert(
            a.id,
            owners
                .iter()
                .filter(|o| !usufruct || o.right != Right::BareOwnership)
                .map(|o| o.person_id)
                .collect(),
        );
    }
    for p in people.iter().filter(|p| p.in_household && !p.archived) {
        let age = p.age_at(today);
        match p.relation {
            Relation::Spouse if joint => {
                facts.tax_household.insert(p.id, me);
            }
            Relation::Child if age.is_some_and(|a| a < 18) => {
                facts.tax_household.insert(p.id, me);
            }
            Relation::Child if age.is_some_and(|a| a < 25) => {
                facts.attached_children.insert(p.id);
            }
            _ => {}
        }
    }
    Ok(facts)
}

/// Main holder of each account (the first owner).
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

/// Income tax withheld at source each month on the income of the selected persons:
/// average of the last 12 months of payslips, otherwise the tax notice rate applied to the
/// salaries, pensions and self-employment income in the budget.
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
                    IncomeKind::Salary
                        | IncomeKind::Bonus
                        | IncomeKind::ThirteenthMonth
                        | IncomeKind::Pension
                        | IncomeKind::SelfEmployed
                )
            })
            .filter(|l| match l.person_id {
                Some(p) => persons.contains(&p) && !with_slips.contains(&p),
                // Household line: already covered by the payslips, except a pension.
                None => with_slips.is_empty() || l.kind == IncomeKind::Pension,
            })
            .map(|l| l.frequency.monthly(l.amount_cents))
            .sum();
        // Net paid is after tax: net before tax = net paid / (1 − rate).
        total += base * rate / (1.0 - rate);
    }
    Ok(total.round() as Cents)
}
