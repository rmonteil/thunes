//! Reading a tax notice (avis d'impôt sur les revenus, or avis de situation
//! déclarative) from its PDF, a scan or a photo, entirely on the computer.
//!
//! Two sources, crossed:
//! - the 2D-Doc printed on the first page, signed by the DGFiP: income year,
//!   revenu fiscal de référence, number of parts, declarants. When its
//!   signature checks out, these values are certain;
//! - the text of the notice, for what the code doesn't hold: net taxable
//!   income, available retirement savings ceiling (plafond épargne retraite),
//!   tax reductions and credits, net tax, marginal rate.
//!
//! Nothing is saved here: the reading fills the « Mon impôt » form, which the
//! user checks before saving.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::TaxNotice;
use crate::error::{Error, Result};
use crate::import::pdf_layout::Line;
use crate::import::text::normalize;
use crate::model::Cents;
use crate::twoddoc::{self, Seal};

/// What Thunes read on a notice, to review before saving.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NoticeReading {
    /// Proposed values (empty fields: not found).
    pub notice: TaxNotice,
    /// Where each value comes from (key = field of `notice`): the notice
    /// line, or the 2D-Doc.
    pub evidence: BTreeMap<String, String>,
    /// Fields guaranteed by the signed 2D-Doc (key = field of `notice`).
    pub certified: Vec<String>,
    /// The 2D-Doc, if one was found.
    pub code: Option<CodeInfo>,
    /// Net income tax of the notice, to compare with Thunes' estimate.
    pub tax_cents: Option<Cents>,
    /// Marginal rate written on the notice (0.11 = 11 %).
    pub marginal_rate: Option<f64>,
    /// Declarants' names, as on the notice.
    pub declarants: Vec<String>,
    /// Read by OCR (scan or photo): to check closely.
    pub ocr: bool,
    /// Doubts and differences, in plain words.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CodeInfo {
    pub seal: Seal,
    /// « avis d'impôt sur les revenus »…
    pub document: String,
    pub signed_on: Option<chrono::NaiveDate>,
    /// Certification authority and certificate (« FR04 FPE7 »).
    pub key: String,
}

/// Words that tell a notice's text is readable (otherwise: OCR).
const NOTICE_WORDS: &[&str] = &[
    "revenu fiscal de reference",
    "revenu imposable",
    "impot sur le revenu",
    "nombre de parts",
    "prelevements sociaux",
    "plafond",
];

/// Is this file a tax notice? Cheap check for the imports that receive any
/// kind of document (bulk import, payslip drop zone).
pub fn looks_like(file_name: &str, bytes: &[u8]) -> bool {
    let name = normalize(file_name);
    if name.contains("avis") && (name.contains("impot") || name.contains("situation_declarative")) {
        return true;
    }
    if super::pdf::is_image(bytes) {
        // A photo: only its 2D-Doc tells (a few tenths of a second).
        return image::load_from_memory(bytes)
            .ok()
            .and_then(|i| twoddoc::scan::in_image(&i.to_luma8()))
            .is_some_and(|t| is_tax_code(&t));
    }
    if !bytes.starts_with(b"%PDF") {
        return false;
    }
    let lines = std::panic::catch_unwind(|| crate::import::pdf_layout::extract(bytes))
        .ok()
        .and_then(|r| r.ok())
        .unwrap_or_default();
    is_notice_text(&lines) || twoddoc::scan::in_text(&lines).is_some_and(|t| is_tax_code(&t))
}

fn is_notice_text(lines: &[Line]) -> bool {
    lines.iter().take(80).any(|l| {
        let t = normalize(&l.text());
        t.contains("avis_ir")
            || t.contains("avis d'impot etabli")
            || t.contains("avis de situation declarative")
    }) || lines.iter().any(|l| {
        let t = normalize(&l.text());
        t.contains("impot et prelevements sociaux sur les revenus de")
    })
}

/// A 2D-Doc of an avis d'impôt (04) or avis de situation déclarative (18, 24).
fn is_tax_code(text: &str) -> bool {
    twoddoc::parse(text).is_ok_and(|c| matches!(c.doc_type.as_str(), "04" | "18" | "24"))
}

/// Reads a notice (text PDF, scanned PDF or photo).
pub fn read(bytes: &[u8]) -> Result<NoticeReading> {
    let image = super::pdf::is_image(bytes);
    let lines = super::pdf::read_lines_with(bytes, NOTICE_WORDS, 2);
    let raw_code = if image {
        image::load_from_memory(bytes)
            .ok()
            .and_then(|i| twoddoc::scan::in_image(&i.to_luma8()))
    } else {
        let text_lines = lines.as_ref().map(|(l, _)| l.as_slice()).unwrap_or(&[]);
        twoddoc::scan::in_pdf(bytes, text_lines)
    };
    let (lines, ocr) = match lines {
        Ok(l) => l,
        // The code alone is enough to fill the essentials.
        Err(_) if raw_code.is_some() => (vec![], false),
        Err(e) => return Err(e),
    };
    let mut r = from_lines(&lines);
    r.ocr = ocr;
    if let Some(raw) = raw_code {
        apply_code(&mut r, &raw);
    }
    if r.notice.is_empty() && r.notice.year.is_none() {
        return Err(Error::Invalid(
            "aucun chiffre d'avis d'impôt trouvé dans ce fichier : est-ce bien l'avis (et pas la déclaration) ?".into(),
        ));
    }
    Ok(r)
}

/// Integer amounts of a line, after its label: « Revenu imposable....  66666 »
/// gives [66666]; « Plafond… en 2025.....  = 15161  = 16064 » gives both.
/// Thousands may be spaced (« 72 603 »). A lone « - » cell is a sign
/// written apart and is ignored (amounts are taken as written, positive).
fn amounts(line: &Line) -> Vec<i64> {
    line.cells
        .iter()
        .skip(1)
        .filter_map(|c| {
            let t: String = c
                .text
                .trim_start_matches(['=', '+', '-', '*', ' '])
                .chars()
                .filter(|ch| !ch.is_whitespace() && *ch != '\u{a0}' && *ch != '\u{202f}')
                .collect();
            (!t.is_empty() && t.len() <= 10 && t.chars().all(|c| c.is_ascii_digit()))
                .then(|| t.parse().ok())
                .flatten()
        })
        .collect()
}

/// A line made of a single amount (« 72 603 »).
fn lone_amount(line: &Line) -> Option<i64> {
    let t: String = line.text().chars().filter(|c| !c.is_whitespace()).collect();
    (line.cells.len() == 1
        && !t.is_empty()
        && t.len() <= 10
        && t.chars().all(|c| c.is_ascii_digit()))
    .then(|| t.parse().ok())
    .flatten()
}

/// « 3,00 » → 3.0; « 11,00% » → 11.0.
fn decimal(s: &str) -> Option<f64> {
    let t: String = s
        .trim()
        .trim_end_matches('%')
        .trim()
        .replace(',', ".")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    t.parse().ok()
}

/// Values read in the text of the notice.
fn from_lines(lines: &[Line]) -> NoticeReading {
    let mut r = NoticeReading::default();
    fn put(r: &mut NoticeReading, key: &str, line: &Line) {
        r.evidence.entry(key.into()).or_insert_with(|| line.text());
    }
    for (i, line) in lines.iter().enumerate() {
        let t = normalize(&line.text());
        let label = line
            .cells
            .first()
            .map(|c| normalize(&c.text))
            .unwrap_or_default();
        let first = amounts(line).first().copied();
        if r.notice.year.is_none()
            && let Some(at) = t.find("sur les revenus de ")
            && let Some(y) = t[at + 19..].get(..4).and_then(|y| y.parse::<i32>().ok())
            && (2000..2100).contains(&y)
        {
            r.notice.year = Some(y);
            put(&mut r, "year", line);
        } else if label.starts_with("revenu imposable") && r.notice.taxable_cents.is_none() {
            if let Some(v) = first {
                r.notice.taxable_cents = Some(v * 100);
                put(&mut r, "taxable", line);
            }
        } else if label.starts_with("revenu fiscal de reference") && r.notice.rfr_cents.is_none() {
            if let Some(v) = first {
                r.notice.rfr_cents = Some(v * 100);
                put(&mut r, "rfr", line);
            }
        } else if label.starts_with("nombre de parts") && r.notice.parts.is_none() {
            if let Some(p) = line.cells.get(1).and_then(|c| decimal(&c.text)) {
                r.notice.parts = Some(p);
                put(&mut r, "parts", line);
            }
        } else if label.starts_with("plafond pour les cotisations versees en") {
            // One ceiling per declarant: the household's room is their sum.
            let all = amounts(line);
            if !all.is_empty() {
                r.notice.per_room_cents = Some(all.iter().sum::<i64>() * 100);
                put(&mut r, "per_room", line);
            }
        } else if label.starts_with("total des reductions d'impot") {
            if let Some(v) = first {
                r.notice.reductions_cents = Some(v * 100);
                put(&mut r, "reductions", line);
            }
        } else if label.starts_with("montant du credit d'impot calcule") {
            if let Some(v) = first {
                r.notice.credits_cents = Some(v * 100);
                put(&mut r, "credits", line);
            }
        } else if label.starts_with("total de l'impot sur le revenu net") && r.tax_cents.is_none() {
            if let Some(v) = first {
                r.tax_cents = Some(v * 100);
                put(&mut r, "tax", line);
            }
        } else if label.starts_with("taux marginal d'imposition") {
            r.marginal_rate = line
                .cells
                .get(1)
                .and_then(|c| decimal(&c.text))
                .map(|p| p / 100.0);
        } else if t.contains("taux de prelevement a la source")
            && r.notice.withholding_rate.is_none()
            && let Some(rate) = line
                .cells
                .iter()
                .skip(1)
                .find(|c| c.text.contains('%'))
                .and_then(|c| decimal(&c.text))
            && (0.0..=45.0).contains(&rate)
        {
            r.notice.withholding_rate = Some(rate / 100.0);
            put(&mut r, "withholding", line);
        }
        // First page: the figures of the « Revenu fiscal de référence / Nombre
        // de parts » box, whose labels are sometimes not in the text: a
        // lone amount followed by a lone « 3,00 ».
        if line.page == 1
            && r.notice.parts.is_none()
            && line.cells.len() == 1
            && let Some(next) = lines.get(i + 1)
            && next.page == 1
            && next.cells.len() == 1
            && next.text().trim().len() <= 5
            && next.text().contains(',')
            && let Some(p) = decimal(&next.text())
            && (1.0..=20.0).contains(&p)
            && (p * 4.0).fract() == 0.0
            && lone_amount(line).is_some()
        {
            r.notice.parts = Some(p);
            r.evidence.insert(
                "parts".into(),
                format!(
                    "Page 1, sous le revenu fiscal de référence : {}",
                    next.text()
                ),
            );
        }
    }
    r
}

/// When none of the household's first names appears among the notice's
/// declarants (« MONTEIL ROBIN ALEXANDRE »): a sentence asking whether it
/// is really this household's notice.
pub fn foreign_household(declarants: &[String], persons: &[String]) -> Option<String> {
    if declarants.is_empty() || persons.is_empty() {
        return None;
    }
    let words: Vec<String> = declarants
        .iter()
        .flat_map(|d| {
            normalize(d)
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let known = persons.iter().any(|p| {
        normalize(p)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2)
            .any(|w| words.iter().any(|x| x == w))
    });
    (!known).then(|| {
        format!(
            "Cet avis est au nom de {} : aucune personne de ton foyer dans Thunes ne porte ce nom. Est-ce bien ton avis ?",
            declarants.join(" et ")
        )
    })
}

/// Applies the 2D-Doc: its signed values prevail over the text.
fn apply_code(r: &mut NoticeReading, raw: &str) {
    let Ok(code) = twoddoc::parse(raw) else {
        r.notes.push("Un code 2D-Doc est présent mais n'a pas pu être lu : les chiffres viennent du texte de l'avis.".into());
        return;
    };
    if !matches!(code.doc_type.as_str(), "04" | "18" | "24") {
        r.notes.push(format!(
            "Le code 2D-Doc de ce document est celui d'un {}, pas d'un avis d'impôt.",
            twoddoc::doc_label(&code.doc_type)
        ));
        return;
    }
    let seal = twoddoc::verify(&code);
    r.code = Some(CodeInfo {
        seal,
        document: twoddoc::doc_label(&code.doc_type).into(),
        signed_on: code.signed_on,
        key: format!("{} {}", code.authority, code.certificate),
    });
    r.declarants = ["46", "48"]
        .iter()
        .filter_map(|id| code.field(id))
        .filter(|n| !n.trim().is_empty())
        .map(|n| n.trim().to_owned())
        .collect();
    let year = code.field("45").and_then(|y| y.parse::<i32>().ok());
    let rfr = code
        .field("41")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v * 100);
    let parts = code.field("43").and_then(decimal);
    let tax = code
        .field("4V")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v * 100);
    let label = "Code 2D-Doc de l'avis";
    let mut differs = vec![];
    let mut take = |r: &mut NoticeReading,
                    key: &str,
                    name: &str,
                    text: Option<String>,
                    code: Option<String>| {
        if let (Some(t), Some(c)) = (&text, &code)
            && t != c
        {
            differs.push(format!("{name} : {t} dans le texte, {c} dans le code"));
        }
        if code.is_some() {
            r.evidence.insert(key.into(), label.into());
            if seal == Seal::Valid {
                r.certified.push(key.into());
            }
        }
    };
    let euros = |c: Option<Cents>| c.map(|c| crate::salary::euros(c));
    let p = |v: Option<f64>| v.map(|p| format!("{p}").replace('.', ","));
    take(
        r,
        "year",
        "année des revenus",
        r.notice.year.map(|y| y.to_string()),
        year.map(|y| y.to_string()),
    );
    take(
        r,
        "rfr",
        "revenu fiscal de référence",
        euros(r.notice.rfr_cents),
        euros(rfr),
    );
    take(r, "parts", "nombre de parts", p(r.notice.parts), p(parts));
    if tax.is_some() {
        take(r, "tax", "impôt net", euros(r.tax_cents), euros(tax));
    }
    // With a valid signature, the code prevails; otherwise the text is kept
    // and the code only fills what the text lacks.
    let trusted = seal == Seal::Valid;
    fn pick<T>(trusted: bool, text: &mut Option<T>, code: Option<T>) {
        if code.is_some() && (trusted || text.is_none()) {
            *text = code;
        }
    }
    pick(trusted, &mut r.notice.year, year);
    pick(trusted, &mut r.notice.rfr_cents, rfr);
    pick(trusted, &mut r.notice.parts, parts);
    pick(trusted, &mut r.tax_cents, tax);
    match seal {
        Seal::Valid if !differs.is_empty() => r.notes.push(format!(
            "Le texte du PDF ne correspond pas à son code signé par les impôts ({}) : le fichier a peut-être été retouché. Thunes garde les valeurs du code.",
            differs.join(" ; ")
        )),
        Seal::Valid => {}
        Seal::Invalid => r.notes.push(
            "La signature du code 2D-Doc ne correspond pas à son contenu : ce document a peut-être été modifié. Vérifie chaque chiffre sur ton espace impots.gouv.fr.".into(),
        ),
        Seal::UnknownKey => r.notes.push(format!(
            "Le code 2D-Doc est signé avec une clé que cette version de Thunes ne connaît pas encore ({}) : chiffres lus mais non certifiés. Mets Thunes à jour pour les vérifier.",
            code.authority
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::pdf_layout::Cell;

    /// A line of the notice, cells separated by `|`.
    fn line(page: u32, y: f64, text: &str) -> Line {
        Line {
            page,
            y,
            size: 9.0,
            cells: text
                .split('|')
                .enumerate()
                .map(|(i, t)| Cell {
                    text: t.trim().into(),
                    x0: i as f64 * 100.0,
                    x1: i as f64 * 100.0 + 80.0,
                })
                .collect(),
        }
    }

    /// Text layout of a real notice (revenus 2024), with made-up figures.
    fn notice_lines() -> Vec<Line> {
        vec![
            line(
                1,
                42.9,
                "Impôt et prélèvements sociaux sur les revenus de 2024 AVIS_IR_RG",
            ),
            line(1, 319.9, "31/07/2025|2 215,00 €"),
            line(1, 604.9, "72 603"),
            line(1, 619.9, "3,00"),
            line(
                1,
                696.9,
                "Cet avis permet de régulariser votre prélèvement à la source réalisé en 2024 suite à votre",
            ),
            line(
                2,
                485.9,
                "Revenu imposable...............................................|66666",
            ),
            line(
                2,
                617.9,
                "Total des réductions d'impôt 20..........................|-|31",
            ),
            line(
                2,
                716.9,
                "Frais de garde des jeunes enfants.........................|1252|1252",
            ),
            line(
                2,
                727.9,
                "Montant du crédit d'impôt calculé...........................|-   626",
            ),
            line(
                3,
                80.0,
                "Total de l'impôt sur le revenu net...........................|2530",
            ),
            line(
                3,
                300.0,
                "Revenu fiscal de référence 25..............................|72603",
            ),
            line(
                4,
                200.0,
                "Plafond total de 2023.............................................|15838|16741",
            ),
            line(
                4,
                300.0,
                "Plafond pour les cotisations versées en 2025.......|= 15161|= 16064",
            ),
            line(
                4,
                500.0,
                "Taux marginal d'imposition................................|11,00%",
            ),
        ]
    }

    #[test]
    fn reads_the_figures_of_the_notice_text() {
        let r = from_lines(&notice_lines());
        let n = &r.notice;
        assert_eq!(n.year, Some(2024));
        assert_eq!(n.taxable_cents, Some(6_666_600));
        assert_eq!(n.rfr_cents, Some(7_260_300));
        assert_eq!(n.parts, Some(3.0));
        assert_eq!(n.per_room_cents, Some((15_161 + 16_064) * 100));
        assert_eq!(n.reductions_cents, Some(3_100));
        assert_eq!(n.credits_cents, Some(62_600));
        assert_eq!(r.tax_cents, Some(253_000));
        assert_eq!(r.marginal_rate, Some(0.11));
        assert!(r.evidence["per_room"].contains("2025"));
        assert!(r.certified.is_empty());
    }

    const SAMPLE: &str = "DC04FR000001FFFF1FB60401FR432,75\u{1d}44227801234567845202146RETI PATRICK\u{1d}4A310720224163198\u{1d}47300112345678948RETI SOPHIE\u{1d}490701987765432\u{1f}QHA4A6QOV6AZJEBTIUNR7QOBXINNTMZTD5COQH6VN24NCZTXA7MYXB6SNSNTWAQRYK3ZFP4ZWBGLTJ6SDSPMURF7YFILKQFIAJY7NTI";

    #[test]
    fn an_uncertified_code_fills_only_what_the_text_lacks() {
        // The ANTS sample is signed with a test key: not certified.
        let mut r = NoticeReading::default();
        r.notice.rfr_cents = Some(100);
        apply_code(&mut r, SAMPLE);
        assert_eq!(r.code.as_ref().unwrap().seal, Seal::UnknownKey);
        assert_eq!(r.notice.rfr_cents, Some(100));
        assert_eq!(r.notice.year, Some(2021));
        assert_eq!(r.notice.parts, Some(2.75));
        assert_eq!(r.declarants, ["RETI PATRICK", "RETI SOPHIE"]);
        assert!(r.certified.is_empty());
        assert!(r.notes.iter().any(|n| n.contains("ne connaît pas")));
    }

    #[test]
    fn flags_a_notice_of_another_household() {
        let decl = ["RETI PATRICK".to_string(), "RETI SOPHIE".to_string()];
        assert!(foreign_household(&decl, &["Sophie".into()]).is_none());
        assert!(foreign_household(&decl, &["Patrick Reti".into()]).is_none());
        assert!(
            foreign_household(&decl, &["Karim".into(), "Léa".into()])
                .unwrap()
                .contains("RETI PATRICK et RETI SOPHIE")
        );
        assert!(foreign_household(&[], &["Karim".into()]).is_none());
    }

    #[test]
    fn recognises_a_notice_by_its_name_or_text() {
        assert!(looks_like("Avis_d_impot_2025_sur_les_revenus.pdf", b""));
        assert!(!looks_like("bulletin-2025-01.pdf", b"not a pdf"));
        assert!(is_notice_text(&notice_lines()));
        assert!(is_tax_code(SAMPLE));
    }
}
