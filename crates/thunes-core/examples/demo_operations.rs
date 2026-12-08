//! Fake data for the "Opérations" page and the bulk import, in
//! JSON format, to test the UI: `cargo run --example demo_operations`.

#![allow(clippy::inconsistent_digit_grouping)]

use std::collections::HashMap;

use chrono::{Datelike, Days, NaiveDate};
use serde_json::json;
use thunes_core::Store;
use thunes_core::ledger::{self, Filter};
use thunes_core::model::{AccountKind, NewAccount};
use thunes_core::store::BankOp;

fn main() -> thunes_core::Result<()> {
    let s = Store::in_memory()?;
    let checking = s.create_account(&NewAccount {
        name: "Compte courant".into(),
        institution: "BoursoBank".into(),
        kind: AccountKind::CurrentAccount,
    })?;
    let ccp = s.create_account(&NewAccount {
        name: "CCP joint".into(),
        institution: "La Banque Postale".into(),
        kind: AccountKind::CurrentAccount,
    })?;
    let livret_a = s.create_account(&NewAccount {
        name: "Livret A".into(),
        institution: "La Banque Postale".into(),
        kind: AccountKind::LivretA,
    })?;

    let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let mut ops: Vec<(i64, BankOp)> = Vec::new();
    let mut seed: u64 = 42;
    let mut rnd = |n: i64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as i64).rem_euclid(n)
    };
    let push = |acc: i64,
                d: NaiveDate,
                label: &str,
                cp: Option<&str>,
                cents: i64,
                ops: &mut Vec<(i64, BankOp)>| {
        ops.push((
            acc,
            BankOp {
                external_id: Some(format!("{acc}-{}", ops.len())),
                date: d,
                value_date: None,
                label: label.into(),
                counterparty: cp.map(Into::into),
                amount_cents: cents,
            },
        ));
    };
    let mut m = NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
    while m <= today {
        let day = |n: u32| m.with_day(n.min(28)).unwrap();
        push(
            checking.id,
            day(1),
            "VIR SEPA EXEMPLE SAS SALAIRE",
            Some("EXEMPLE SAS"),
            3_250_00 + rnd(200_00),
            &mut ops,
        );
        push(
            checking.id,
            day(3),
            "VIR INST VERS CCP JOINT",
            None,
            -1_200_00,
            &mut ops,
        );
        push(
            ccp.id,
            day(4),
            "VIREMENT INSTANTANE DE ROBIN Virement depuis BoursoBank",
            None,
            1_200_00,
            &mut ops,
        );
        push(
            ccp.id,
            day(5),
            "PRELEVEMENT DE ECHEANCE PRET",
            None,
            -1_248_41,
            &mut ops,
        );
        push(
            ccp.id,
            day(5),
            "PRELEVEMENT DE TOTALENERGIES ELECTRICITE",
            None,
            -73_00 - rnd(40_00),
            &mut ops,
        );
        push(
            ccp.id,
            day(5),
            "PRELEVEMENT DE Free Telecom",
            None,
            -24_28,
            &mut ops,
        );
        push(
            checking.id,
            day(6),
            "PRLV SEPA ORANGE SA",
            None,
            -9_99,
            &mut ops,
        );
        push(
            checking.id,
            day(15),
            "CARTE SPOTIFY",
            None,
            -10_99,
            &mut ops,
        );
        push(
            checking.id,
            day(20),
            "VIR PERMANENT VERS LIVRET A",
            None,
            -300_00,
            &mut ops,
        );
        push(
            livret_a.id,
            day(20),
            "VIREMENT RECU DE COMPTE COURANT",
            None,
            300_00,
            &mut ops,
        );
        for k in 0..(8 + rnd(6)) {
            let shops = [
                ("ACHAT CB E.LECLERC", 45_00),
                ("ACHAT CB AUCHAN", 30_00),
                ("CARTE CARREFOUR CITY", 15_00),
                ("ACHAT CB LIDL", 25_00),
            ];
            let (l, base) = shops[(rnd(4)) as usize];
            push(
                ccp.id,
                day(2 + (k as u32 * 3) % 26),
                l,
                None,
                -(base + rnd(60_00)),
                &mut ops,
            );
        }
        for k in 0..(3 + rnd(4)) {
            let r = [
                ("CARTE BRASSERIE DU COIN", 25_00),
                ("CARTE SUMUP *HELLO BAO", 15_00),
                ("CARTE UBER EATS", 22_00),
                ("CARTE CINEMA PATHE", 12_00),
            ];
            let (l, base) = r[(rnd(4)) as usize];
            push(
                checking.id,
                day(7 + k as u32 * 5),
                l,
                None,
                -(base + rnd(30_00)),
                &mut ops,
            );
        }
        if m.month() == 7 || m.month() == 8 {
            push(
                checking.id,
                day(10),
                "CARTE AIRBNB",
                None,
                -(650_00 + rnd(300_00)),
                &mut ops,
            );
        }
        if m.month().is_multiple_of(3) {
            push(
                checking.id,
                day(12),
                "CARTE AMAZON EU SARL",
                None,
                -(40_00 + rnd(150_00)),
                &mut ops,
            );
            push(
                checking.id,
                day(18),
                "CARTE PHARMACIE",
                None,
                -(8_00 + rnd(25_00)),
                &mut ops,
            );
            push(
                checking.id,
                day(22),
                "REMBOURSEMENT CPAM",
                None,
                18_00 + rnd(30_00),
                &mut ops,
            );
            push(
                checking.id,
                day(24),
                "CARTE R MOTORS GARAGE",
                None,
                -(90_00 + rnd(400_00)),
                &mut ops,
            );
        }
        if m.month() == 9 {
            push(
                checking.id,
                day(15),
                "PRELEVEMENT DGFIP IMPOT TF",
                None,
                -1_120_00,
                &mut ops,
            );
        }
        m = m.checked_add_months(chrono::Months::new(1)).unwrap();
    }
    for acc in [checking.id, ccp.id, livret_a.id] {
        let list: Vec<BankOp> = ops
            .iter()
            .filter(|(a, _)| *a == acc)
            .map(|(_, o)| o.clone())
            .collect();
        s.save_bank_operations(acc, &list)?;
    }
    // A category adjusted by hand.
    let rows = s.all_operation_rows()?;
    if let Some(r) = rows.iter().find(|r| r.label.contains("GARAGE")) {
        s.set_operations_category(
            &[r.id],
            Some(thunes_core::finance::categorize::OpCategory::Expense(
                thunes_core::finance::profile::ExpenseKind::Transport,
            )),
        )?;
    }
    let rows = s.all_operation_rows()?;
    let allowed: HashMap<i64, f64> = [(checking.id, 1.0), (ccp.id, 1.0), (livret_a.id, 1.0)].into();
    let f = Filter {
        from: today
            .checked_sub_months(chrono::Months::new(11))
            .map(|d| d.with_day(1).unwrap()),
        limit: Some(100),
        ..Default::default()
    };
    let overview = ledger::overview(&rows, &[], &allowed, &f);
    let _ = Days::new(1);

    // Bulk import: the tests' fake statements, analyzed for the checking account.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    let mut batch = Vec::new();
    for name in [
        "statement-boursobank.pdf",
        "statement-banque-postale.pdf",
        "statement-multi-accounts.pdf",
    ] {
        let bytes = std::fs::read(format!("{dir}{name}")).expect("fixture");
        let all = thunes_core::import::parse_many(name, &bytes)?;
        let count = all.len();
        for (index, parsed) in all.into_iter().enumerate() {
            let account = if index == 0 && name.contains("bourso") {
                Some(checking.id)
            } else {
                None
            };
            let existing = account
                .map(|a| s.existing_operations(a))
                .transpose()?
                .unwrap_or_default();
            let analysis = thunes_core::import::analyze(&parsed, &existing, &[], None, None, today);
            batch.push(json!({
                "section": { "file_name": name, "file_hash": format!("h{name}"), "index": index, "count": count,
                    "parsed": parsed, "account_id": account, "suggested": account.is_some(), "previous_import": null },
                "analysis": analysis,
            }));
        }
    }
    println!(
        "{}",
        json!({ "accounts": s.list_accounts()?, "overview": overview, "batch": batch })
    );
    Ok(())
}
