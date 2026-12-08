//! Reads payslips (PDF or photo) and prints what Thunes understands of them:
//! `cargo run -p thunes-core --example read_payslip -- payslip.pdf [other.pdf…]`
//! `--lines` also prints the lines read; `--brief` prints one line per file.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let brief = args.iter().any(|a| a == "--brief");
    let show_lines = args.iter().any(|a| a == "--lines");
    // `--why`: what the bulk import would do with it (saved or "to check", and why).
    let why = args.iter().any(|a| a == "--why");
    for path in args.iter().filter(|a| !a.starts_with("--")) {
        let bytes = std::fs::read(path).expect("reading the file");
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if show_lines {
            match thunes_core::salary::pdf::read_lines(&bytes) {
                Ok((lines, ocr)) => {
                    println!(
                        "--- {name} ({} lines{})",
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
                        "{name} | {} | {} | {} | missing optional fields: {:?} | notes: {:?}",
                        p.month,
                        if reasons.is_empty() {
                            "SAVED"
                        } else {
                            "TO CHECK"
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
                        "{name} | {} | {} | gross {} | net paid {} | before tax {} | taxable {} | PAS (withholding) {} | cost {} | {}{} | {ms} ms",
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
            Err(e) => println!("{name} | ERROR: {e} | {ms} ms"),
        }
    }
}
