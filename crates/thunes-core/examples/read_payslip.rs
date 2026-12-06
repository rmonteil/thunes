//! Lit des bulletins de paie (PDF ou photo) et affiche ce que Thunes en comprend :
//! `cargo run -p thunes-core --example read_payslip -- bulletin.pdf [autre.pdf…]`
//! `--lines` affiche aussi les lignes lues ; `--brief` une ligne par fichier.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let brief = args.iter().any(|a| a == "--brief");
    let show_lines = args.iter().any(|a| a == "--lines");
    // `--why` : ce que l'import en vrac en ferait (enregistré ou « à vérifier », et pourquoi).
    let why = args.iter().any(|a| a == "--why");
    for path in args.iter().filter(|a| !a.starts_with("--")) {
        let bytes = std::fs::read(path).expect("lecture du fichier");
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if show_lines {
            match thunes_core::salary::pdf::read_lines(&bytes) {
                Ok((lines, ocr)) => {
                    println!(
                        "--- {name} ({} lignes{})",
                        lines.len(),
                        if ocr { ", OCR" } else { "" }
                    );
                    for l in &lines {
                        println!("{:>4} {:6.1} | {}", l.page, l.y, l.text());
                    }
                }
                Err(e) => println!("--- {name} : {e}"),
            }
        }
        let t = std::time::Instant::now();
        let res = thunes_core::salary::pdf::parse(&bytes, &[(1, "Robin".into())]);
        let ms = t.elapsed().as_millis();
        match res {
            Ok(drafts) if why => {
                let today = chrono::Local::now().date_naive();
                for d in drafts {
                    let p = &d.payslip;
                    let reasons = p.to_check(today);
                    println!(
                        "{name} | {} | {} | {} | facultatifs manquants : {:?} | notes : {:?}",
                        p.month,
                        if reasons.is_empty() {
                            "ENREGISTRÉ"
                        } else {
                            "À VÉRIFIER"
                        },
                        reasons.join(" / "),
                        p.missing_details(),
                        d.notes
                    );
                }
            }
            Ok(drafts) if brief => {
                for d in drafts {
                    let p = &d.payslip;
                    let e = |c: Option<i64>| {
                        c.map(|v| format!("{:.2}", v as f64 / 100.0))
                            .unwrap_or_else(|| "-".into())
                    };
                    println!(
                        "{name} | {} | {} | brut {} | net payé {} | avant impôt {} | imposable {} | PAS {} | coût {} | {}{} | {ms} ms",
                        p.month,
                        p.employer,
                        e(p.gross_cents),
                        e(Some(p.net_paid_cents).filter(|v| *v != 0)),
                        e(p.net_before_tax_cents),
                        e(p.net_taxable_cents),
                        e(p.tax_cents),
                        e(p.employer_cost_cents),
                        if d.ocr { "OCR " } else { "" },
                        d.notes.len()
                    );
                }
            }
            Ok(drafts) => {
                for d in drafts {
                    println!("=== {name}{}", if d.ocr { " (OCR)" } else { "" });
                    println!("{:#?}", d.payslip);
                    for (k, v) in &d.evidence {
                        println!("{k:>14} ← {v}");
                    }
                    for n in d.notes.iter().chain(d.payslip.checks().iter()) {
                        println!("! {n}");
                    }
                }
            }
            Err(e) => println!("{name} | ERREUR : {e} | {ms} ms"),
        }
    }
}
