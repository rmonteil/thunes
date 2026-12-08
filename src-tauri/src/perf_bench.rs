//! Banc de mesure des commandes, sur un vrai coffre (audit de performances).
//!
//! `THUNES_PERF_DIR=<dossier du coffre> cargo test --release -p thunes perf_bench -- --ignored --nocapture`
//! (mot de passe du coffre de démonstration). Créer un coffre volumineux :
//! `cargo run --release -p thunes-core --example demo_vault -- <dossier> --large 8`.

use std::time::Instant;

use tauri::Manager;
use thunes_core::Store;
use thunes_core::vault::VaultPaths;

use crate::AppState;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
#[ignore = "banc de mesure : à lancer à la main sur un coffre"]
fn perf_bench() {
    let dir = std::env::var("THUNES_PERF_DIR").expect("THUNES_PERF_DIR");
    let paths = VaultPaths::in_dir(std::path::Path::new(&dir));
    let mut opens = vec![];
    for _ in 0..3 {
        let t = Instant::now();
        drop(Store::open(&paths, thunes_core::demo::PASSWORD).unwrap());
        opens.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "{:<34} {:>8.1} ms",
        "Store::open (déverrouillage)",
        median(opens)
    );
    let store = Store::open(&paths, thunes_core::demo::PASSWORD).unwrap();
    let app = tauri::test::mock_app();
    app.manage(AppState::opened_for_test(&paths, store));
    let st = || app.state::<AppState>();
    let iters: usize = std::env::var("THUNES_PERF_ITERS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(5);
    let mut total = 0.0;
    let mut first_total = 0.0;
    let only = std::env::var("THUNES_PERF_ONLY").ok();
    macro_rules! b {
        ($name:expr, $e:expr) => {
            if only.as_deref().is_none_or(|o| $name.starts_with(o)) {
                let mut v = vec![];
                for _ in 0..iters {
                    let t = Instant::now();
                    let r = $e;
                    v.push(t.elapsed().as_secs_f64() * 1000.0);
                    assert!(r.is_ok(), "{} : {:?}", $name, r.err());
                }
                let first = v[0];
                let m = median(v);
                total += m;
                first_total += first;
                println!(
                    "{:<34} {:>8.1} ms   (1er appel {:>6.1} ms)",
                    $name, m, first
                );
            }
        };
    }
    b!(
        "[cœur] all_operation_rows",
        st().with_store(|s| s.all_operation_rows().map(|_| ()))
    );
    b!(
        "[cœur] categorize_all",
        st().with_store(|s| {
            let rows = s.all_operation_rows()?;
            let rules = s.finance_profile()?.category_rules;
            Ok(thunes_core::ledger::categorize_all(&rows, &rules).len())
        })
    );
    b!("get_dashboard", crate::get_dashboard(st(), None));
    b!(
        "finance_indicators",
        crate::finance::finance_indicators(st(), None)
    );
    b!("data_gaps", crate::gaps::data_gaps(st()));
    b!("pending_work", crate::drafts::pending_work(st()));
    b!("list_accounts", crate::list_accounts(st()));
    b!("list_properties", crate::list_properties(st()));
    b!("list_persons", crate::people::list_persons(st()));
    b!("usages", crate::finance::usages(st()));
    b!(
        "custom_categories",
        crate::operations::custom_categories(st())
    );
    b!("finance_profile", crate::finance::finance_profile(st()));
    b!(
        "monthly_recap",
        crate::recap::monthly_recap(st(), None, None)
    );
    b!("per_verdict", crate::salary::per_verdict(st(), None));
    b!(
        "household_tax_estimate",
        crate::salary::household_tax_estimate(st(), None)
    );
    b!(
        "declaration_guide",
        crate::declaration::declaration_guide(st(), None)
    );
    b!(
        "operations_overview",
        crate::operations::operations_overview(st(), None, None)
    );
    b!(
        "operations_review",
        crate::operations::operations_review(st(), None)
    );
    b!("misread_imports", crate::import::misread_imports(st()));
    b!("passive_income", crate::passive::passive_income(st(), None));
    b!(
        "projects_overview",
        crate::projects::projects_overview(st(), None)
    );
    b!(
        "portfolio_allocation",
        crate::securities::portfolio_allocation(st(), None)
    );
    b!("fx_summary", crate::fx::fx_summary(st()));
    b!(
        "salary_overview",
        crate::salary::salary_overview(st(), None)
    );
    b!(
        "transmission_report",
        crate::people::transmission_report(st())
    );
    b!(
        "projection_context",
        crate::projections::projection_context(st(), None)
    );
    b!(
        "retirement_overview",
        crate::retirement::retirement_overview(st(), None)
    );
    b!(
        "freelance_overview",
        crate::freelance::freelance_overview(st(), None)
    );
    b!(
        "standing_overview",
        crate::standing::standing_overview(st())
    );
    b!("joint_overview", crate::joint::joint_overview(st(), None));
    b!("crypto_view", crate::crypto::crypto_view(st()));
    b!("dossier_view", crate::dossier::dossier_view(st()));
    b!("list_links", crate::sync::list_links(st()));
    let courant = st()
        .with_store(|s| s.list_accounts())
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Compte courant")
        .unwrap()
        .id;
    b!(
        "account_history (courant)",
        crate::account_history(st(), courant)
    );
    b!(
        "reconcile_overview (courant)",
        crate::reconcile::reconcile_overview(st(), courant)
    );
    println!(
        "{:<34} {:>8.1} ms   (1er appel {:>6.1} ms)",
        "TOTAL", total, first_total
    );
    let (ops, vals): (i64, i64) = st()
        .with_store(|s| {
            Ok((
                s.conn_for_bench()
                    .query_row("SELECT count(*) FROM operations", [], |r| r.get(0))?,
                s.conn_for_bench()
                    .query_row("SELECT count(*) FROM valuations", [], |r| r.get(0))?,
            ))
        })
        .unwrap();
    println!("coffre : {ops} opérations, {vals} valeurs");
}
