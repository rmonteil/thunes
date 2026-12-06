//! Import de relevés (CSV, OFX, PDF) avec contrôle avant enregistrement.
//!
//! Deux temps, volontairement séparés :
//! 1. [`parse`] lit le fichier sans rien toucher à la base, et [`analyze`]
//!    construit un aperçu : opérations, soldes proposés, doublons, contrôles.
//! 2. Seul ce que la personne a validé dans l'aperçu est enregistré
//!    (`Store::commit_import`), et l'import reste annulable.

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
    /// Type de contrat deviné (PER, assurance vie…), d'après le nom du
    /// fichier ou, pour une série de valeurs, son contenu.
    #[serde(default)]
    pub account_kind: Option<AccountKind>,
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
    parsed.account_kind = guess_kind(file_name, &parsed, Some(bytes));
    Ok(parsed)
}

/// Lit un fichier qui peut contenir plusieurs comptes (relevé PDF
/// multi-comptes, export CSV de tous les comptes) : une lecture par compte.
/// N'écrit rien.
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
        // export de plusieurs comptes : le nom de chacun (« Livret A ») dit son type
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

/// Le numéro de compte écrit dans un fichier (« CPT COURANT 98765432 »,
/// « 00098765432 ») se retrouve-t-il dans cet IBAN ? Les zéros de tête sont
/// ignorés ; un numéro de moins de 6 chiffres ne suffit pas.
pub fn account_number_in_iban(hint: &str, iban: &str) -> bool {
    let iban: String = iban
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    // le numéro de compte est dans le BBAN, après le code pays et la clé
    let bban = iban.get(4..).unwrap_or("");
    hint.split(|c: char| !c.is_ascii_digit())
        .map(|run| run.trim_start_matches('0'))
        .filter(|run| run.len() >= 6)
        .any(|run| bban.contains(run))
}

/// Empreinte SHA-256 du fichier, pour reconnaître un fichier déjà importé.
pub fn file_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

/// Type de contrat reconnu : d'abord dans le nom du fichier, puis, pour une
/// série de valeurs sans opérations (historique d'un placement), dans son
/// contenu. Un relevé bancaire n'est pas lu : ses libellés et ses encarts
/// publicitaires parlent souvent d'assurance vie ou de PER.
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

/// Type de contrat nommé dans un texte normalisé, mots entiers seulement
/// (« per » ne doit pas sortir de « opération » ni de « période »).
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
        (" assurance vie ", AccountKind::AssuranceVie),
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
    // le premier nommé l'emporte ; à égalité, le plus précis (liste ordonnée)
    KINDS
        .iter()
        .enumerate()
        .filter_map(|(i, (k, v))| words.find(k).map(|pos| ((pos, i), *v)))
        .min_by_key(|(key, _)| *key)
        .map(|(_, v)| v)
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
            Some(AccountKind::AssuranceVie)
        );
        assert_eq!(k("Plan d'épargne retraite"), Some(AccountKind::Per));
        assert_eq!(k("releve PEA PME 2026.pdf"), Some(AccountKind::PeaPme));
        assert_eq!(k("export_pea.csv"), Some(AccountKind::Pea));
        // « per » dans un mot ne compte pas
        assert_eq!(k("operations période"), None);
        assert_eq!(k("export-operations-04-12-2026.csv"), None);

        let series = "Date;Valorisation;Montant versé\n31/10/2026;1000,00;900,00\n";
        let p = parse("historique.csv", series.as_bytes()).unwrap();
        assert_eq!(p.account_kind, None);
        let p = parse("yomoni-assurance-vie.csv", series.as_bytes()).unwrap();
        assert_eq!(p.account_kind, Some(AccountKind::AssuranceVie));
        // un relevé avec opérations ne se fie qu'au nom du fichier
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
