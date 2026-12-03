//! Projections de démonstration (JSON) : `cargo run --example demo_projection`.

// Montants en centimes : 1_234_56.
#![allow(clippy::inconsistent_digit_grouping)]

use std::collections::BTreeMap;

use thunes_core::model::AccountKind;
use thunes_core::projection::{Position, Scenario, default_assumption, project};

fn main() {
    let positions = vec![
        Position { kind: AccountKind::CompteCourant, value_cents: 2_825_00, invested_cents: Some(2_825_00) },
        Position { kind: AccountKind::LivretA, value_cents: 22_950_00, invested_cents: Some(22_950_00) },
        Position { kind: AccountKind::Pea, value_cents: 31_669_00, invested_cents: Some(26_400_00) },
        Position { kind: AccountKind::AssuranceVie, value_cents: 27_176_00, invested_cents: Some(23_520_00) },
        Position { kind: AccountKind::Crypto, value_cents: 7_988_00, invested_cents: Some(5_740_00) },
    ];
    let base = Scenario {
        id: "actuel".into(),
        name: "Situation actuelle".into(),
        horizon_years: 20,
        inflation: 0.02,
        monthly: BTreeMap::from([(AccountKind::Pea, 300_00), (AccountKind::AssuranceVie, 150_00)]),
        contribution_growth: 0.0,
        assumptions: BTreeMap::new(),
        goal_cents: Some(400_000_00),
    };
    let mut more = base.clone();
    more.id = "plus".into();
    more.name = "+300 € en PEA".into();
    more.monthly.insert(AccountKind::Pea, 600_00);
    let scenarios = vec![base, more];
    let results: Vec<_> = scenarios.iter().map(|s| project(&positions, s, 3_000)).collect();
    let defaults: BTreeMap<_, _> = AccountKind::ALL.iter().map(|k| (*k, default_assumption(*k))).collect();
    println!(
        "{}",
        serde_json::json!({
            "context": { "positions": positions, "defaults": defaults, "scenarios": scenarios },
            "results": results,
        })
    );
}
