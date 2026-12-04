//! Import de relevés (CSV, OFX, PDF) avec contrôle avant enregistrement.
//!
//! Deux temps, volontairement séparés :
//! 1. [`parse`] lit le fichier sans rien toucher à la base, et [`analyze`]
//!    construit un aperçu : opérations, soldes proposés, doublons, contrôles.
//! 2. Seul ce que la personne a validé dans l'aperçu est enregistré
//!    (`Store::commit_import`), et l'import reste annulable.

pub mod analyze;
mod csv_file;
mod ofx;
mod pdf;
mod pdf_layout;
mod pdf_ops;
pub mod text;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Cents;

pub use analyze::{ExistingOp, ExistingValuation, analyze, find_duplicates, fingerprints};

/// Opération lue dans un relevé (positive = crédit, négative = débit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedOp {
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceKind {
    /// Solde de début de période (« ancien solde »).
    Opening,
    /// Solde de fin de période, ou valeur à une date.
    Closing,
}

/// Solde ou valeur écrit dans le fichier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatedBalance {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub kind: BalanceKind,
    /// Extrait du fichier qui justifie cette valeur, montré à l'écran.
    pub evidence: String,
    /// La date n'est pas écrite à côté du solde : elle est supposée.
    pub date_guessed: bool,
}

/// Cumul des versements écrit dans le fichier (assurance vie, PEA…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatedInvested {
    pub date: NaiveDate,
    pub cents: Cents,
    pub evidence: String,
}

/// Résultat brut de la lecture d'un fichier.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Parsed {
    /// Format reconnu, en clair (« CSV BoursoBank », « OFX », « PDF »…).
    pub format: String,
    /// Établissement deviné d'après le contenu.
    pub institution: Option<String>,
    /// Numéro ou libellé du compte trouvé dans le fichier.
    pub account_hint: Option<String>,
    pub operations: Vec<ParsedOp>,
    pub balances: Vec<StatedBalance>,
    pub invested: Vec<StatedInvested>,
    /// Totaux débit / crédit annoncés par le relevé, s'il y en a.
    pub totals: Option<(Cents, Cents)>,
    /// Remarques de lecture (lignes ignorées, hypothèses…).
    pub notes: Vec<String>,
}

/// Lit un fichier, quel que soit son format. N'écrit rien.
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
    Ok(parsed)
}

/// Lit un fichier qui peut contenir plusieurs comptes (relevé PDF
/// multi-comptes) : une lecture par compte. N'écrit rien.
pub fn parse_many(file_name: &str, bytes: &[u8]) -> Result<Vec<Parsed>> {
    let lower = file_name.to_lowercase();
    if !(bytes.starts_with(b"%PDF") || lower.ends_with(".pdf")) {
        return parse(file_name, bytes).map(|p| vec![p]);
    }
    let mut all = pdf::parse_all(bytes)?;
    for p in &mut all {
        if p.institution.is_none() {
            p.institution = guess_institution(&text::normalize(file_name));
        }
    }
    all.retain(|p| !(p.operations.is_empty() && p.balances.is_empty() && p.invested.is_empty()));
    if all.is_empty() {
        return Err(Error::Invalid(format!("rien d'exploitable dans « {file_name} » (PDF) : ni opérations ni soldes reconnus")));
    }
    Ok(all)
}

/// Empreinte SHA-256 du fichier, pour reconnaître un fichier déjà importé.
pub fn file_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// Établissement reconnu dans un texte déjà normalisé.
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
    // Le premier nommé dans le document : « virement depuis BoursoBank » sur un
    // relevé de La Banque Postale ne doit pas l'emporter sur l'en-tête.
    KNOWN
        .iter()
        .filter_map(|(k, v)| normalized.find(k).map(|pos| (pos, v)))
        .min_by_key(|(pos, _)| *pos)
        .map(|(_, v)| (*v).to_owned())
}

/// Lignes d'un PDF telles que lues (position et cellules), pour le diagnostic.
#[doc(hidden)]
pub fn debug_pdf_lines(bytes: &[u8]) -> Vec<String> {
    pdf_layout::extract(bytes)
        .map(|lines| {
            lines
                .iter()
                .map(|l| {
                    let cells: Vec<String> = l.cells.iter().map(|c| format!("[{:.0}-{:.0}] {}", c.x0, c.x1, c.text)).collect();
                    format!("p{} y{:.1} s{:.1} | {}", l.page, l.y, l.size, cells.join(" | "))
                })
                .collect()
        })
        .unwrap_or_default()
}
