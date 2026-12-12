//! Reads tax notices (PDF, scan or photo) and prints what Thunes understands:
//! `cargo run -p thunes-core --example read_tax_notice -- avis.pdf [other.pdf…]`
fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("reading the file");
        let t = std::time::Instant::now();
        let looks = thunes_core::salary::notice::looks_like(&path, &bytes);
        match thunes_core::salary::notice::read(&bytes) {
            Ok(r) => {
                println!(
                    "--- {path} ({} ms, recognized: {looks}{})",
                    t.elapsed().as_millis(),
                    if r.ocr { ", OCR" } else { "" }
                );
                println!("{:#?}", r.notice);
                println!("code: {:?}", r.code);
                println!(
                    "certified: {:?}  tax: {:?}  marginal: {:?}",
                    r.certified, r.tax_cents, r.marginal_rate
                );
                for (k, v) in &r.evidence {
                    println!("  {k:<12} {v}");
                }
                for n in &r.notes {
                    println!("  ! {n}");
                }
            }
            Err(e) => println!("--- {path}: {e}"),
        }
    }
}
