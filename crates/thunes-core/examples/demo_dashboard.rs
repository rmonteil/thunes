//! Génère un tableau de bord de démonstration au format JSON (utile pour
//! tester l'interface sans données réelles) : `cargo run --example demo_dashboard`.

// Les montants en centimes s'écrivent 1_234_56 (euros_centimes).
#![allow(clippy::inconsistent_digit_grouping)]

use chrono::{Days, NaiveDate};
use thunes_core::model::{AccountKind, NewAccount};
use thunes_core::{Store, analytics};

fn main() -> thunes_core::Result<()> {
    let s = Store::in_memory()?;
    let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let accounts = [
        ("Livret A", "BoursoBank", AccountKind::LivretA, 15_000_00, 22_950_00, 0.0),
        ("Compte courant", "La Banque Postale", AccountKind::CompteCourant, 2_500_00, 3_100_00, 0.15),
        ("PEA", "BoursoBank", AccountKind::Pea, 8_000_00, 31_000_00, 0.06),
        ("Assurance vie", "Yomoni", AccountKind::AssuranceVie, 12_000_00, 26_400_00, 0.03),
        ("Coinbase", "Coinbase", AccountKind::Crypto, 1_500_00, 6_800_00, 0.25),
    ];
    for (i, (name, inst, kind, start, end, noise)) in accounts.into_iter().enumerate() {
        let a = s.create_account(&NewAccount { name: name.into(), institution: inst.into(), kind })?;
        let months = 36;
        for m in 0..=months {
            let date = today.checked_sub_days(Days::new((months - m) * 30 + i as u64)).unwrap();
            let t = m as f64 / months as f64;
            let wobble = (m as f64 * 1.7 + i as f64).sin() * noise;
            let v = (start as f64 + (end - start) as f64 * t) * (1.0 + wobble * t);
            // Versements : réguliers, sans les plus-values (seulement pour les placements).
            let invested = matches!(kind, AccountKind::Pea | AccountKind::AssuranceVie | AccountKind::Crypto)
                .then(|| (start as f64 + (end - start) as f64 * 0.8 * t).round() as i64);
            s.set_valuation_with_invested(a.id, date, v.round() as i64, invested, "demo")?;
        }
    }
    let db = analytics::dashboard(&s.list_accounts()?, &s.all_valuations()?, &s.list_properties()?, today);
    println!("{}", serde_json::to_string(&db).unwrap());
    Ok(())
}
