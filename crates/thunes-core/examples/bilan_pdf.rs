//! Writes a vault's wealth report (bilan patrimonial) as a PDF, to proofread it:
//! `cargo run -p thunes-core --example bilan_pdf -- <vault folder> <password> <file.pdf> [banque|notaire|conseiller|moi]`.

use chrono::Local;
use thunes_core::Store;
use thunes_core::bilan::{Audience, BilanOptions, render_pdf};
use thunes_core::people::Scope;
use thunes_core::vault::VaultPaths;

fn main() -> thunes_core::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("vault folder");
    let password = args.next().expect("password");
    let out = args.next().expect("PDF file");
    let audience = match args.next().as_deref() {
        Some("banque") => Audience::Banque,
        Some("notaire") => Audience::Notaire,
        Some("moi") => Audience::Moi,
        _ => Audience::Conseiller,
    };
    let s = Store::open(&VaultPaths::in_dir(std::path::Path::new(&dir)), &password)?;
    let today = Local::now().date_naive();
    let scope = Scope::default();
    let ind = s.indicators(&scope, today)?;
    let b = s.bilan(
        &scope,
        today,
        &ind,
        BilanOptions {
            audience,
            sections: audience.defaults(),
        },
    )?;
    std::fs::write(&out, render_pdf(&b)).expect("write");
    println!("{out}");
    Ok(())
}
