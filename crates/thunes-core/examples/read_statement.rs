//! Reads statements the way the import does, without saving anything, and prints
//! what was understood: `cargo run --example read_statement -- statement1.pdf statement2.pdf`.

use std::collections::HashSet;

use chrono::Local;
use thunes_core::import::{self, analyze::Level};

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("readable file");
        println!("=== {path}");
        if std::env::var("LIGNES").is_ok() {
            for l in import::debug_pdf_lines(&bytes) {
                println!("{l}");
            }
        }
        let parsed = match import::parse_many(&path, &bytes) {
            Ok(p) => p,
            Err(e) => {
                println!("  ERROR: {e}");
                continue;
            }
        };
        for p in parsed {
            println!(
                "  {} · {:?} · account {:?} · {} transactions",
                p.format,
                p.institution,
                p.account_hint,
                p.operations.len()
            );
            for b in &p.balances {
                println!(
                    "  balance {:?} {} {} (date guessed: {})",
                    b.kind, b.date, b.value_cents, b.date_guessed
                );
            }
            if std::env::var("DETAIL").is_ok() {
                for o in &p.operations {
                    println!("    {} {:>10} {}", o.date, o.amount_cents, o.label);
                }
            }
            let debit: i64 = p
                .operations
                .iter()
                .filter(|o| o.amount_cents < 0)
                .map(|o| -o.amount_cents)
                .sum();
            let credit: i64 = p
                .operations
                .iter()
                .filter(|o| o.amount_cents > 0)
                .map(|o| o.amount_cents)
                .sum();
            println!(
                "  debits {debit} · credits {credit} · stated totals {:?}",
                p.totals
            );
            let a = import::analyze(&p, &[], &[], None, None, Local::now().date_naive());
            for c in a.checks {
                let mark = match c.level {
                    Level::Ok => "✓",
                    Level::Info => "·",
                    Level::Warning => "!",
                    Level::Error => "✗",
                };
                println!("  {mark} {} : {}", c.title, c.detail);
            }
            let _ = HashSet::<()>::new();
        }
    }
}
