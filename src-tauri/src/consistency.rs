#![allow(clippy::inconsistent_digit_grouping)]
//! The same figure on every screen: what each screen's command answers is compared
//! on the demo vault, for the household then for each person, on a 1 January (the
//! day when averages and « this year » are the easiest to get wrong).

use chrono::NaiveDate;
use thunes_core::Store;
use thunes_core::ledger::Filter;
use thunes_core::model::Cents;
use thunes_core::people::Scope;
use thunes_core::projection;

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

/// « Budget » over the last twelve full months, as the screen asks for it.
fn last_year() -> Filter {
    Filter {
        from: Some(d("2026-01-01")),
        to: Some(d("2026-12-31")),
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
    let today = d("2027-01-01");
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
    for (name, scope) in &scopes {
        let at = |what: &str| format!("{name}, {what}");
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
        let bilan = s.bilan(scope, today, &ind, Default::default()).unwrap();
        near(bilan.totals.net_cents, net, cents, &at("PDF"));
        let january = crate::recap::recap_for(&s, scope, today, today).unwrap();
        if let Some(w) = &january.recap.worth {
            near(w.end_cents, net, cents, &at("monthly recap"));
        }

        // ---- debts: indicators, PDF
        assert_eq!(ind.debt.remaining_cents, ind.wealth.debt_cents, "{name}");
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
        }

        // ---- income, expenses, savings: Budget, indicators, recap of each month
        let ov = crate::operations::overview_for(&s, scope, last_year(), today).unwrap();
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

        // ---- on 1 January, nothing is concluded from a day
        let day = crate::operations::overview_for(
            &s,
            scope,
            Filter {
                from: Some(today),
                full_months: true,
                ..Default::default()
            },
            today,
        )
        .unwrap();
        assert_eq!(day.saved.unwrap().rate, None, "{name}");
        if let Some(f) = &january.recap.flows {
            assert_eq!(f.current.rate, None, "{name}");
        }

        // ---- financial independence: plan, passive income
        let passive = crate::passive::report_for(&s, scope, today).unwrap();
        assert_eq!(passive.fire_target_cents, ind.fire.target_cents, "{name}");
        assert_eq!(passive.expenses_monthly_cents, ind.expenses.monthly_cents);

        // ---- planned and actual use the same share of the joint account
        if let Some(share) = ind.budget.shared_expense_share {
            let paid = ov
                .categories
                .iter()
                .find(|c| c.key == "depense:credit_immo")
                .map_or(0, |c| c.monthly_cents);
            near(
                paid,
                (1_148_00.0 * share).round() as Cents,
                5_00,
                &at("loan share"),
            );
        }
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
