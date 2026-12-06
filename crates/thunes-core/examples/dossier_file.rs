//! Écrit le fichier chiffré du dossier pour mes proches d'un coffre :
//! `cargo run --example dossier_file -- <dossier du coffre> <mot de passe du coffre> <mot de passe du fichier> <sortie.html>`.
use thunes_core::Store;
use thunes_core::vault::VaultPaths;

fn main() -> thunes_core::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let s = Store::open(&VaultPaths::in_dir(std::path::Path::new(&a[1])), &a[2])?;
    let (file, n) = s.seal_dossier(chrono::Local::now().date_naive(), &a[3], true)?;
    std::fs::write(&a[4], file)?;
    let d = s.dossier(chrono::Local::now().date_naive())?;
    std::fs::write(
        format!("{}.clair.html", a[4]),
        thunes_core::dossier::render_html(&d, false),
    )?;
    println!("{} ({n} documents)", a[4]);
    Ok(())
}
