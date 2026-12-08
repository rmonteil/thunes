//! Statement import (CSV, OFX, PDF) with a check before saving.
//!
//! Two steps, deliberately separate:
//! 1. [`parse`] reads the file without touching the database, and [`analyze`]
//!    builds a preview: transactions, proposed balances, duplicates, checks.
//! 2. Only what the person validated in the preview is saved
//!    (`Store::commit_import`), and the import remains undoable.

pub mod analyze;
mod csv_file;
pub mod ocr;
mod ofx;
mod pdf;
pub mod pdf_layout;
mod pdf_ops;
pub mod text;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{AccountKind, Cents};

pub use analyze::{ExistingOp, ExistingValuation, analyze, find_duplicates, fingerprints};

/// Transaction read from a statement (positive = credit, negative = debit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedOp {
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceKind {
    /// Balance at the start of the period ("ancien solde").
    Opening,
    /// Balance at the end of the period, or value at a date.
    Closing,
}

/// Balance or value written in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatedBalance {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub kind: BalanceKind,
    /// Excerpt of the file that justifies this value, shown on screen.
    pub evidence: String,
    /// The date is not written next to the balance: it is assumed.
    pub date_guessed: bool,
}

/// Cumulative contributions written in the file (life insurance, PEA…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatedInvested {
    pub date: NaiveDate,
    pub cents: Cents,
    pub evidence: String,
}

/// Raw result of reading a file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Parsed {
    /// Recognized format, in plain words ("CSV BoursoBank", "OFX", "PDF"…).
    pub format: String,
    /// Institution guessed from the content.
    pub institution: Option<String>,
    /// Account number or label found in the file.
    pub account_hint: Option<String>,
    /// Guessed contract type (PER, life insurance…), from the file
    /// name or, for a series of values, its content.
    #[serde(default)]
    pub account_kind: Option<AccountKind>,
    pub operations: Vec<ParsedOp>,
    pub balances: Vec<StatedBalance>,
    pub invested: Vec<StatedInvested>,
    /// Debit / credit totals stated by the statement, if any.
    pub totals: Option<(Cents, Cents)>,
    /// Reading notes (ignored lines, assumptions…).
    pub notes: Vec<String>,
}

/// Reads a file, whatever its format. Writes nothing.
pub fn parse(file_name: &str, bytes: &[u8]) -> Result<Parsed> {
    let lower = file_name.to_lowercase();
    let mut parsed = if bytes.starts_with(b"%PDF") || lower.ends_with(".pdf") {
        pdf::parse(bytes)?
    } else {
        let content = text::decode(bytes);
        if lower.ends_with(".ofx") || lower.ends_with(".qfx") || content.contains("<OFX>") {
            ofx::parse(&content)?
        } else {
            csv_file::parse(&content)?
        }
    };
    if parsed.institution.is_none() {
        parsed.institution = guess_institution(&text::normalize(file_name));
    }
    if parsed.operations.is_empty() && parsed.balances.is_empty() && parsed.invested.is_empty() {
        return Err(Error::Invalid(format!(
            "rien d'exploitable dans « {file_name} » ({}) : ni opérations ni soldes reconnus",
            parsed.format
        )));
    }
    parsed.account_kind = guess_kind(file_name, &parsed, Some(bytes));
    Ok(parsed)
}

/// Reads a file that may contain several accounts (multi-account PDF
/// statement, CSV export of all accounts): one reading per account.
/// Writes nothing.
pub fn parse_many(file_name: &str, bytes: &[u8]) -> Result<Vec<Parsed>> {
    let lower = file_name.to_lowercase();
    let is_pdf = bytes.starts_with(b"%PDF") || lower.ends_with(".pdf");
    let mut all = if is_pdf {
        pdf::parse_all(bytes)?
    } else {
        let content = text::decode(bytes);
        if lower.ends_with(".ofx") || lower.ends_with(".qfx") || content.contains("<OFX>") {
            return parse(file_name, bytes).map(|p| vec![p]);
        }
        let all = csv_file::parse_all(&content)?;
        if all.len() <= 1 {
            return parse(file_name, bytes).map(|p| vec![p]);
        }
        all
    };
    for p in &mut all {
        if p.institution.is_none() {
            p.institution = guess_institution(&text::normalize(file_name));
        }
    }
    all.retain(|p| !(p.operations.is_empty() && p.balances.is_empty() && p.invested.is_empty()));
    for p in &mut all {
        // export of several accounts: each one's name ("Livret A") tells its type
        let named = if is_pdf {
            None
        } else {
            p.account_hint
                .as_deref()
                .and_then(|h| kind_in(&text::normalize(h)))
        };
        p.account_kind = named.or_else(|| guess_kind(file_name, p, None));
    }
    if all.is_empty() {
        return Err(Error::Invalid(format!(
            "rien d'exploitable dans « {file_name} » : ni opérations ni soldes reconnus"
        )));
    }
    Ok(all)
}

/// Is the account number written in a file ("CPT COURANT 98765432",
/// "00098765432") found in this IBAN? Leading zeros are
/// ignored; a number with fewer than 6 digits is not enough.
pub fn account_number_in_iban(hint: &str, iban: &str) -> bool {
    let iban: String = iban
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    // the account number is in the BBAN, after the country code and the check digits
    let bban = iban.get(4..).unwrap_or("");
    hint.split(|c: char| !c.is_ascii_digit())
        .map(|run| run.trim_start_matches('0'))
        .filter(|run| run.len() >= 6)
        .any(|run| bban.contains(run))
}

/// SHA-256 fingerprint of the file, to recognize an already imported file.
pub fn file_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// Recognized contract type: first in the file name, then, for a
/// series of values without transactions (history of an investment), in its
/// content. A bank statement is not read: its labels and its advertising
/// inserts often talk about life insurance or PER.
pub(crate) fn guess_kind(
    file_name: &str,
    parsed: &Parsed,
    bytes: Option<&[u8]>,
) -> Option<AccountKind> {
    if let Some(k) = kind_in(&text::normalize(file_name)) {
        return Some(k);
    }
    if !parsed.operations.is_empty() || parsed.format.contains("PDF") {
        return None;
    }
    let content = text::decode(bytes?);
    kind_in(&text::normalize(
        content.get(..content.len().min(2000)).unwrap_or(&content),
    ))
}

/// Contract type named in a normalized text, whole words only
/// ("per" must not come out of "opération" or "période").
pub(crate) fn kind_in(normalized: &str) -> Option<AccountKind> {
    let words: String = normalized
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words = format!(
        " {} ",
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    const KINDS: [(&str, AccountKind); 14] = [
        (" plan epargne retraite ", AccountKind::Per),
        (" plan d epargne retraite ", AccountKind::Per),
        (" per ", AccountKind::Per),
        (" perin ", AccountKind::Per),
        (" assurance vie ", AccountKind::LifeInsurance),
        (" pea pme ", AccountKind::PeaPme),
        (" pea ", AccountKind::Pea),
        (" plan epargne en actions ", AccountKind::Pea),
        (" plan d epargne en actions ", AccountKind::Pea),
        (" compte titres ", AccountKind::Cto),
        (" cto ", AccountKind::Cto),
        (" ldds ", AccountKind::Ldds),
        (" livret a ", AccountKind::LivretA),
        (" lep ", AccountKind::Lep),
    ];
    // the first one named wins; on a tie, the most specific (ordered list)
    KINDS
        .iter()
        .enumerate()
        .filter_map(|(i, (k, v))| words.find(k).map(|pos| ((pos, i), *v)))
        .min_by_key(|(key, _)| *key)
        .map(|(_, v)| v)
}

/// Institution recognized in an already normalized text.
pub(crate) fn guess_institution(normalized: &str) -> Option<String> {
    const KNOWN: [(&str, &str); 7] = [
        ("boursobank", "BoursoBank"),
        ("boursorama", "BoursoBank"),
        ("banque postale", "La Banque Postale"),
        ("labanquepostale", "La Banque Postale"),
        ("yomoni", "Yomoni"),
        ("suravenir", "Yomoni"),
        ("coinbase", "Coinbase"),
    ];
    // The first one named in the document: "virement depuis BoursoBank" on a
    // La Banque Postale statement must not win over the header.
    KNOWN
        .iter()
        .filter_map(|(k, v)| normalized.find(k).map(|pos| (pos, v)))
        .min_by_key(|(pos, _)| *pos)
        .map(|(_, v)| (*v).to_owned())
}

/// Lines of a PDF as read (position and cells), for diagnostics.
#[doc(hidden)]
pub fn debug_pdf_lines(bytes: &[u8]) -> Vec<String> {
    pdf_layout::extract(bytes)
        .map(|lines| {
            lines
                .iter()
                .map(|l| {
                    let cells: Vec<String> = l
                        .cells
                        .iter()
                        .map(|c| format!("[{:.0}-{:.0}] {}", c.x0, c.x1, c.text))
                        .collect();
                    format!(
                        "p{} y{:.1} s{:.1} | {}",
                        l.page,
                        l.y,
                        l.size,
                        cells.join(" | ")
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    #[test]
    fn contract_kind_from_file_name_and_content() {
        let k = |s: &str| kind_in(&text::normalize(s));
        assert_eq!(k("yomoni-per-historique.csv"), Some(AccountKind::Per));
        assert_eq!(
            k("Yomoni assurance-vie immo.csv"),
            Some(AccountKind::LifeInsurance)
        );
        assert_eq!(k("Plan d'épargne retraite"), Some(AccountKind::Per));
        assert_eq!(k("releve PEA PME 2026.pdf"), Some(AccountKind::PeaPme));
        assert_eq!(k("export_pea.csv"), Some(AccountKind::Pea));
        // "per" inside a word doesn't count
        assert_eq!(k("operations période"), None);
        assert_eq!(k("export-operations-04-12-2026.csv"), None);

        let series = "Date;Valorisation;Montant versé\n31/10/2026;1000,00;900,00\n";
        let p = parse("historique.csv", series.as_bytes()).unwrap();
        assert_eq!(p.account_kind, None);
        let p = parse("yomoni-assurance-vie.csv", series.as_bytes()).unwrap();
        assert_eq!(p.account_kind, Some(AccountKind::LifeInsurance));
        // a statement with transactions only relies on the file name
        let ops = "Date;Libellé;Montant\n02/11/2026;Versement PER Yomoni;-100,00\n";
        assert_eq!(
            parse("releve.csv", ops.as_bytes()).unwrap().account_kind,
            None
        );
    }
}

#[cfg(test)]
mod iban_tests {
    #[test]
    fn account_number_found_in_iban() {
        let iban = "FR76 1234 5000 0100 0987 6543 210";
        assert!(super::account_number_in_iban(
            "CPT COURANT CAMILLE 98765432",
            iban
        ));
        assert!(super::account_number_in_iban("00098765432", iban));
        assert!(!super::account_number_in_iban("CPT JOINT 98395432", iban));
        assert!(!super::account_number_in_iban("Livret 123", iban));
    }
}
