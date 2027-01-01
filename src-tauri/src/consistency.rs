#![allow(clippy::inconsistent_digit_grouping)]
//! The same figure on every screen: what each screen's command answers is compared
//! on the demo vault, for the household then for each person, on a 1 January (the
//! day when averages and « this year » are the easiest to get wrong).

use chrono::{Datelike, NaiveDate};
use thunes_core::Store;
use thunes_core::ledger::Filter;
use thunes_core::model::Cents;
use thunes_core::people::Scope;
use thunes_core::projection;

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

/// « Budget » over the last twelve full months, as the screen asks for it.
fn last_year(today: NaiveDate) -> Filter {
    let month = today.with_day(1).unwrap();
    Filter {
        from: month.checked_sub_months(chrono::Months::new(12)),
        to: month.pred_opt(),
        full_months: true,
        limit: Some(0),
        ..Default::default()
    }
}

fn near(a: Cents, b: Cents, tolerance: Cents, what: &str) {
    assert!((a - b).abs() <= tolerance, "{what}: {a} ≠ {b}");
}

#[test]
fn every_screen_shows_the_same_figures() {
    same_figures_on(d("2027-01-01"));
}

/// Other days where periods are easy to get wrong: mid-month (the month under way
/// can be summed up), a last day of year, a 1 March after a short February, a
/// 29 February.
#[test]
fn every_screen_shows_the_same_figures_on_other_days() {
    for day in ["2027-01-15", "2026-12-31", "2027-03-01", "2028-02-29"] {
        same_figures_on(d(day));
    }
}

fn same_figures_on(today: NaiveDate) {
    let s = Store::in_memory().unwrap();
    thunes_core::demo::populate(&s, today).unwrap();
    let household = s.dashboard(&Scope::default(), today).unwrap();
    // The shares add up to the total, to the cent.
    assert_eq!(
        household
            .by_person
            .iter()
            .map(|p| p.value_cents)
            .sum::<Cents>(),
        household.total_cents
    );

    let mut scopes = vec![("household".to_string(), Scope::default())];
    for p in s.list_persons().unwrap() {
        if p.in_household {
            let scope = Scope {
                persons: vec![p.id],
                ..Default::default()
            };
            scopes.push((format!("person {}", p.id), scope));
        }
    }
    assert!(scopes.len() >= 4);
    // Household figures, then the sum of what each person's filter shows.
    let mut household_sums: Option<[Cents; 5]> = None;
    let mut person_sums = [0; 5];
    for (name, scope) in &scopes {
        let at = |what: &str| format!("{today} {name}, {what}");
        let dash = s.dashboard(scope, today).unwrap();
        let ind = crate::finance::indicators_for(&s, scope, today).unwrap();
        // One rounding per account at most.
        let cents = dash.accounts.len() as Cents;

        // ---- net worth: Patrimoine, indicators, projections, PDF, monthly recap
        let net = dash.total_cents;
        near(ind.wealth.net_cents, net, cents, &at("indicators"));
        assert_eq!(
            ind.wealth.gross_cents - ind.wealth.debt_cents,
            ind.wealth.net_cents
        );
        let positions = s.projection_positions(scope, today).unwrap();
        let projected = projection::project(
            &positions,
            &crate::projections::default_scenario(0, 0, 0.11),
            50,
        );
        near(
            projected.years[0].nominal[2],
            net,
            cents,
            &at("projection start"),
        );
        // What one can live on (main home left out): plan and projections.
        near(
            projected.years[0].spendable_nominal,
            ind.fire.assets_cents,
            cents,
            &at("spendable net worth"),
        );
        let bilan = s.bilan(scope, today, &ind, Default::default()).unwrap();
        near(bilan.totals.net_cents, net, cents, &at("PDF"));
        assert_eq!(bilan.totals.gross_cents, ind.wealth.gross_cents, "{name}");
        assert_eq!(bilan.totals.debt_cents, ind.wealth.debt_cents, "{name}");
        assert_eq!(
            bilan.totals.gross_cents - bilan.totals.debt_cents,
            bilan.totals.net_cents,
            "{today} {name}"
        );
        // Nobody is counted twice, nothing is lost between the filters.
        let sums = [
            ind.savings.monthly_cents,
            ind.expenses.monthly_cents,
            ind.debt.monthly_payments_cents,
            ind.debt.income_monthly_cents,
            ind.debt.remaining_cents,
        ];
        if scope.persons.is_empty() {
            household_sums = Some(sums);
        } else {
            for (total, x) in person_sums.iter_mut().zip(sums) {
                *total += x;
            }
        }
        let january = crate::recap::recap_for(&s, scope, today, today).unwrap();
        if let Some(w) = &january.recap.worth {
            near(w.end_cents, net, cents, &at("monthly recap"));
        }

        // ---- debts: indicators, PDF
        assert_eq!(ind.debt.remaining_cents, ind.wealth.debt_cents, "{name}");
        // The loan table under the debt ratio adds up to the debt shown above it.
        near(
            ind.debt.loans.iter().map(|l| l.remaining_cents).sum(),
            ind.debt.remaining_cents,
            cents,
            &at("loan table"),
        );
        near(
            ind.debt.loans.iter().map(|l| l.monthly_cents).sum(),
            ind.debt.monthly_payments_cents,
            cents,
            &at("loan payments table"),
        );
        near(
            bilan.debts.iter().map(|x| x.counted_cents).sum(),
            ind.wealth.debt_cents,
            cents,
            &at("PDF debts"),
        );
        let budget = bilan.budget.as_ref();
        if let Some(b) = budget {
            assert_eq!(b.debt_ratio, ind.debt.ratio);
            assert_eq!(b.savings_rate, ind.savings.rate);
            // The ratios can be recomputed from what is printed.
            if let Some(r) = b.debt_ratio {
                let printed =
                    b.loan_payments_monthly_cents as f64 / b.debt_income_monthly_cents as f64;
                assert!((r - printed).abs() < 1e-6, "{name}: {r} ≠ {printed}");
            }
            if let Some(r) = b.savings_rate {
                let printed = b.savings_monthly_cents as f64 / b.savings_base_cents as f64;
                assert!((r - printed).abs() < 1e-6, "{name}: {r} ≠ {printed}");
            }
            // The savings printed follow from the lines printed above them:
            // income and contributions − expenses (exceptional ones apart) +
            // loan principal repaid.
            if ind.savings.source == thunes_core::finance::Source::Operations {
                near(
                    b.savings_base_cents - b.expenses_monthly_cents - b.exceptional_monthly_cents
                        + b.loan_principal_monthly_cents,
                    b.savings_monthly_cents,
                    2,
                    &at("PDF savings"),
                );
                assert_eq!(b.savings_monthly_cents, ind.savings.monthly_cents);
                assert_eq!(
                    b.loan_payments_monthly_cents,
                    ind.debt.monthly_payments_cents
                );
            }
        }

        // ---- income, expenses, savings: Budget, indicators, recap of each month
        let ov = crate::operations::overview_for(&s, scope, last_year(today), today).unwrap();
        if ind.savings.source == thunes_core::finance::Source::Operations {
            let saved = ov.saved.unwrap();
            assert_eq!(ov.months_counted, 12, "{name}");
            near(
                ov.avg_income_cents,
                ind.savings.income_monthly_cents,
                1,
                &at("income"),
            );
            near(
                ov.avg_expense_cents,
                ind.expenses.monthly_cents + ind.savings.exceptional_monthly_cents,
                1,
                &at("expenses"),
            );
            near(
                saved.net_cents,
                ind.savings.monthly_cents,
                3,
                &at("savings"),
            );
            let (a, b) = (saved.rate.unwrap(), ind.savings.rate.unwrap());
            assert!((a - b).abs() < 1e-4, "{name}: {a} ≠ {b}");
        }
        for m in &ov.months {
            let month = d(&format!("{}-01", m.month));
            let r = crate::recap::recap_for(&s, scope, month, today).unwrap();
            let f = r.recap.flows.as_ref().unwrap();
            assert_eq!(f.current.income_cents, m.income_cents, "{name} {}", m.month);
            assert_eq!(
                f.current.expense_cents, m.expense_cents,
                "{name} {}",
                m.month
            );
            // Savings + gifts + markets = change in net worth.
            if let Some(w) = &r.recap.worth
                && let (Some(s), Some(k)) = (w.savings_cents, w.market_cents)
            {
                assert_eq!(s + w.received_cents + k, w.delta_cents);
            }
        }

        // ---- the month under way: nothing is concluded before its middle, and
        // Budget › « Ce mois » says the same as the monthly recap
        let day = crate::operations::overview_for(
            &s,
            scope,
            Filter {
                from: today.with_day(1),
                full_months: true,
                ..Default::default()
            },
            today,
        )
        .unwrap();
        let this_month = day.saved.unwrap();
        if today.day() < 15 {
            assert_eq!(this_month.rate, None, "{today} {name}");
        }
        if let Some(f) = &january.recap.flows {
            assert_eq!(f.current.rate, this_month.rate, "{today} {name}");
            if day.in_progress {
                assert_eq!(
                    f.current.saved_cents, this_month.net_cents,
                    "{today} {name}"
                );
            }
        }

        // ---- financial independence: plan, passive income
        let passive = crate::passive::report_for(&s, scope, today).unwrap();
        assert_eq!(passive.fire_target_cents, ind.fire.target_cents, "{name}");
        assert_eq!(passive.expenses_monthly_cents, ind.expenses.monthly_cents);
        assert_eq!(
            passive.fire_possible_monthly_cents, ind.fire.passive_income_monthly_cents,
            "{name}"
        );

        // ---- planned and actual use the same share of the joint account
        if let Some(share) = ind.budget.shared_expense_share {
            let paid = ov
                .categories
                .iter()
                .find(|c| c.key == "depense:credit_immo")
                .map_or(0, |c| c.monthly_cents);
            near(
                paid,
                (1_090_55.0 * share).round() as Cents,
                5_00,
                &at("loan share"),
            );
        }
    }
    for (i, what) in ["savings", "expenses", "loan payments", "income", "debts"]
        .iter()
        .enumerate()
    {
        near(
            person_sums[i],
            household_sums.unwrap()[i],
            5,
            &format!("{today}, {what}: sum of the persons"),
        );
    }
}

/// The property received in October is neither savings nor a market effect.
#[test]
fn gift_month_of_the_demo_vault() {
    let today = d("2027-01-01");
    let s = Store::in_memory().unwrap();
    thunes_core::demo::populate(&s, today).unwrap();
    let all = Scope::default();
    let r = crate::recap::recap_for(&s, &all, d("2026-10-01"), today).unwrap();
    let w = r.recap.worth.unwrap();
    assert_eq!(w.received_cents, 126_000_00);
    assert!(w.savings_cents.is_none_or(|c| c < 10_000_00), "{w:?}");
    let ind = crate::finance::indicators_for(&s, &all, today).unwrap();
    let b = s.bilan(&all, today, &ind, Default::default()).unwrap();
    assert_eq!(b.totals.received_12m_cents, 126_000_00);
    assert!(
        ind.measured
            .months
            .iter()
            .all(|m| m.rate.unwrap_or(0.0) < 1.0)
    );
}
