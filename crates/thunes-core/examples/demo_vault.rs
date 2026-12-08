//! Coffre de démonstration complet (foyer, comptes, biens, opérations, budget),
//! pour essayer l'application sans ses vraies données :
//! `cargo run --example demo_vault -- <dossier>` (mot de passe : « demo1234 »).
//! Depuis la version 0.74, l'écran d'ouverture de Thunes le crée aussi en un clic.
//!
//! `cargo run --release --example demo_vault -- <dossier> --large 8` : le même foyer
//! avec 8 ans d'historique (volume réaliste), pour mesurer les performances.

use chrono::Local;
use thunes_core::Store;
use thunes_core::demo::Volume;
use thunes_core::vault::VaultPaths;

fn main() -> thunes_core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).expect("dossier du coffre").clone();
    let volume = match args.iter().position(|a| a == "--large") {
        Some(i) => Volume::large(args.get(i + 1).and_then(|y| y.parse().ok()).unwrap_or(8)),
        None => Volume::DEMO,
    };
    std::fs::create_dir_all(&dir).expect("dossier");
    let started = std::time::Instant::now();
    let s = Store::create(
        &VaultPaths::in_dir(std::path::Path::new(&dir)),
        thunes_core::demo::PASSWORD,
    )?;
    thunes_core::demo::populate_with(&s, Local::now().date_naive(), volume)?;
    println!(
        "Coffre de démonstration créé dans {dir} en {:.1} s (mot de passe : {})",
        started.elapsed().as_secs_f64(),
        thunes_core::demo::PASSWORD
    );
    Ok(())
}
