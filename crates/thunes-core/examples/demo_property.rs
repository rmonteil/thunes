//! Données de démonstration pour l'écran immobilier (JSON) :
//! `cargo run --example demo_property`.

// Montants en centimes : 1_234_56.
#![allow(clippy::inconsistent_digit_grouping)]

use chrono::Local;
use thunes_core::dvf::{HousingType, Level, PriceStat};
use thunes_core::model::{AccountKind, NewAccount};
use thunes_core::realestate::{Loan, Property, PropertyType, Usage};
use thunes_core::{Store, analytics};

fn main() -> thunes_core::Result<()> {
    let s = Store::in_memory()?;
    let today = Local::now().date_naive();
    let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
    let a = s.create_account(&NewAccount {
        name: "Livret A".into(),
        institution: "BoursoBank".into(),
        kind: AccountKind::LivretA,
    })?;
    s.set_valuation(a.id, d("2021-01-01"), 15_000_00, "manual")?;
    s.set_valuation(a.id, d("2026-01-01"), 22_950_00, "manual")?;
    let p = Property {
        account_id: 0,
        property_type: PropertyType::Appartement,
        usage: Usage::Locatif,
        address: String::new(),
        commune_code: "35238".into(),
        commune_name: "Rennes".into(),
        surface_m2: Some(48.0),
        purchase_date: d("2020-09-15"),
        purchase_price_cents: 182_000_00,
        notary_fees_cents: 13_650_00,
        agency_fees_cents: 0,
        works_cents: 6_000_00,
        share_pct: 50.0,
        loan: Some(Loan {
            amount_cents: 160_000_00,
            rate_pct: 1.15,
            months: 240,
            start_date: d("2020-09-15"),
        }),
    };
    let created = s.create_property("T2 Rennes centre", "", &p)?;
    let medians = [
        (2020, 3_650.0),
        (2021, 3_900.0),
        (2022, 4_180.0),
        (2023, 4_020.0),
        (2024, 3_870.0),
        (2025, 3_920.0),
        (2026, 3_980.0),
    ];
    let mut stats = Vec::new();
    for (y, m) in medians {
        for (level, code, name, n, k) in [
            (Level::Commune, "35238", "Rennes", 2_100, 1.0),
            (Level::Departement, "35", "35", 6_500, 0.72),
        ] {
            stats.push(PriceStat {
                level,
                code: code.into(),
                name: name.into(),
                housing: HousingType::Appartement,
                year: y,
                sales: n,
                median_m2: m * k,
                q1_m2: m * k * 0.8,
                q3_m2: m * k * 1.2,
            });
        }
    }
    s.replace_market_prices("35", &[2020, 2021, 2022, 2023, 2024, 2025, 2026], &stats)?;
    let db = analytics::dashboard(
        &s.list_accounts()?,
        &s.all_valuations()?,
        &s.list_properties()?,
        today,
    );
    let out = serde_json::json!({
        "dashboard": db,
        "properties": s.list_properties()?,
        "report": s.property_report(created.account_id, today)?,
        "valuations": s.list_valuations(created.account_id)?,
        "imports": s.market_imports()?,
        "communes": s.market_communes("35")?,
    });
    println!("{out}");
    Ok(())
}
