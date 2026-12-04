//! Lit un bulletin de paie PDF et affiche ce que Thunes en comprend :
//! `cargo run -p thunes-core --example read_payslip -- bulletin.pdf`
fn main() {
    let path = std::env::args().nth(1).expect("chemin du PDF");
    let bytes = std::fs::read(&path).expect("lecture du fichier");
    match thunes_core::salary::pdf::parse(&bytes, &[(1, "Robin".into())]) {
        Ok(d) => {
            println!("{:#?}", d.payslip);
            for (k, v) in &d.evidence {
                println!("{k:>14} ← {v}");
            }
            for n in d.notes.iter().chain(d.payslip.checks().iter()) {
                println!("! {n}");
            }
        }
        Err(e) => println!("erreur : {e}"),
    }
}
