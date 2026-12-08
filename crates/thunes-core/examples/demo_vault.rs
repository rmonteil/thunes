//! Complete demo vault (household, accounts, assets, transactions, budget),
//! to try the app without one's real data:
//! `cargo run --example demo_vault -- <folder>` (password: "demo1234").
//! Since version 0.74, the Thunes opening screen also creates it in one click.
//!
//! `cargo run --release --example demo_vault -- <folder> --large 8`: the same household
//! with 8 years of history (realistic volume), to measure performance.

use chrono::Local;
use thunes_core::Store;
use thunes_core::demo::Volume;
use thunes_core::vault::VaultPaths;

fn main() -> thunes_core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).expect("vault folder").clone();
    let volume = match args.iter().position(|a| a == "--large") {
        Some(i) => Volume::large(args.get(i + 1).and_then(|y| y.parse().ok()).unwrap_or(8)),
        None => Volume::DEMO,
    };
    std::fs::create_dir_all(&dir).expect("folder");
    let started = std::time::Instant::now();
    let s = Store::create(
        &VaultPaths::in_dir(std::path::Path::new(&dir)),
        thunes_core::demo::PASSWORD,
    )?;
    thunes_core::demo::populate_with(&s, Local::now().date_naive(), volume)?;
    println!(
        "Demo vault created in {dir} in {:.1} s (password: {})",
        started.elapsed().as_secs_f64(),
        thunes_core::demo::PASSWORD
    );
    Ok(())
}
