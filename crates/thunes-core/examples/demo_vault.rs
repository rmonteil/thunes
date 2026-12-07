//! Coffre de démonstration complet (foyer, comptes, biens, opérations, budget),
//! pour essayer l'application sans ses vraies données :
//! `cargo run --example demo_vault -- <dossier>` (mot de passe : « demo1234 »).
//! Depuis la version 0.74, l'écran d'ouverture de Thunes le crée aussi en un clic.

use chrono::Local;
use thunes_core::Store;
use thunes_core::vault::VaultPaths;

fn main() -> thunes_core::Result<()> {
    let dir = std::env::args().nth(1).expect("dossier du coffre");
    std::fs::create_dir_all(&dir).expect("dossier");
    let s = Store::create(
        &VaultPaths::in_dir(std::path::Path::new(&dir)),
        thunes_core::demo::PASSWORD,
    )?;
    thunes_core::demo::populate(&s, Local::now().date_naive())?;
    println!(
        "Coffre de démonstration créé dans {dir} (mot de passe : {})",
        thunes_core::demo::PASSWORD
    );
    Ok(())
}
