//! Payslip parsing (PDF, scan or photo; old layouts and the "clarified"
//! layout in force since 2018): each amount found is returned with the line that justifies it, so
//! the user can check before saving.
//!
//! Contributions have several columns (base, rate, employee share, employer
//! share): we locate the "salarié / employeur" header to pick the right one.
//! Without a header, an ambiguous amount is left empty rather than guessed.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::Payslip;
use crate::error::{Error, Result};
use crate::import::ocr;
use crate::import::pdf_layout::{self, Line};
use crate::import::text::{normalize, parse_amount, parse_date};
use crate::model::Cents;

/// Parsed payslip, to be reviewed before saving.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PayslipDraft {
    pub payslip: Payslip,
    /// Payslip line each amount comes from (key = field name).
    #[serde(default)]
    pub evidence: BTreeMap<String, String>,
    /// What was not found or remains doubtful.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Person recognised by their name on the payslip.
    #[serde(default)]
    pub person_guessed: bool,
    /// Read by OCR (scan or photo): check closely.
    #[serde(default)]
    pub ocr: bool,
    /// Number of main amounts found (net paid, gross, taxable net, tax…).
    #[serde(default)]
    pub found: usize,
}

/// Document lines, and whether they come from OCR. The PDF text is
/// preferred; a scan, a photo or a PDF whose text is unreadable (fonts
/// without a character mapping) goes through OCR.
pub fn read_lines(bytes: &[u8]) -> Result<(Vec<Line>, bool)> {
    read_lines_with(bytes, PAYSLIP_WORDS, 2)
}

const PAYSLIP_WORDS: &[&str] = &[
    "brut",
    "net a payer",
    "net paye",
    "cotisation",
    "salaire",
    "bulletin",
    "imposable",
    "securite sociale",
];

/// Like `read_lines`, for another document: the PDF text is deemed readable
/// if at least `min_hits` lines contain one of the expected words.
pub fn read_lines_with(bytes: &[u8], words: &[&str], min_hits: usize) -> Result<(Vec<Line>, bool)> {
    if is_image(bytes) {
        if let Some(missing) = ocr::missing_tools(false) {
            return Err(Error::Invalid(missing_message(&missing)));
        }
        let lines =
            ocr::image(bytes).map_err(|e| Error::Invalid(format!("photo illisible : {e}")))?;
        return Ok((lines, true));
    }
    if !bytes.starts_with(b"%PDF") && !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return Err(Error::Invalid(
            "ce fichier n'est ni un PDF ni une photo (JPEG, PNG, TIFF)".into(),
        ));
    }
    let text = std::panic::catch_unwind(|| pdf_layout::extract(bytes))
        .unwrap_or_else(|_| Err("mise en page non prise en charge".into()));
    if let Ok(lines) = &text
        && readable(lines, words, min_hits)
    {
        return Ok((lines.clone(), false));
    }
    match ocr::missing_tools(true) {
        None => {
            let lines =
                ocr::pdf(bytes).map_err(|e| Error::Invalid(format!("PDF illisible : {e}")))?;
            Ok((lines, true))
        }
        // Without OCR: the text, however poor, is better than nothing.
        Some(_) if text.as_ref().is_ok_and(|l| !l.is_empty()) => {
            Ok((text.unwrap_or_default(), false))
        }
        Some(missing) => Err(Error::Invalid(match text {
            Err(e) => format!("PDF illisible ({e}). {}", missing_message(&missing)),
            Ok(_) => format!(
                "ce PDF est un scan, sans texte. {}",
                missing_message(&missing)
            ),
        })),
    }
}

fn missing_message(how: &str) -> String {
    if crate::system::OS == crate::system::Os::Android {
        return format!(
            "Sur téléphone, Thunes ne sait pas lire le texte des scans et des photos : {how}. Tu peux aussi saisir les montants à la main."
        );
    }
    format!(
        "Pour lire les scans et les photos, Thunes utilise la reconnaissance de texte de ton ordinateur (rien ne part sur Internet) : {how}, puis réessaie. Tu peux aussi saisir les montants à la main."
    )
}

pub(crate) fn is_image(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"\x89PNG")
        || b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || (b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

/// Does the extracted text look like a payslip? Some payroll software
/// writes with fonts whose characters don't map to text.
fn readable(lines: &[Line], words: &[&str], min_hits: usize) -> bool {
    let hits = lines
        .iter()
        .map(|l| normalize(&l.text()))
        .filter(|t| has(t, words))
        .count();
    hits >= min_hits
}

/// Reads a payslip (text PDF, scanned PDF or photo). A single file may
/// contain several payslips (one month per page or per pair of pages):
/// each is returned separately. What wasn't found is reported in
/// `notes` and left to fill in rather than rejecting the whole payslip.
pub fn parse(bytes: &[u8], persons: &[(i64, String)]) -> Result<Vec<PayslipDraft>> {
    let (lines, ocr) = read_lines(bytes)?;
    if lines.is_empty() {
        return Err(Error::Invalid("aucun texte trouvé, même par la reconnaissance de texte : saisis les montants à la main".into()));
    }
    let mut drafts = vec![];
    for doc in split_payslips(&lines) {
        let mut d = parse_lines(doc, persons);
        d.ocr = ocr;
        if ocr {
            drop_misread(&mut d);
            d.notes.insert(0, "Bulletin lu par reconnaissance de texte (scan ou photo) : vérifie chaque montant avec le document.".into());
            if !ocr::french_installed() {
                d.notes.insert(
                    1,
                    format!(
                        "Lecture faite sans le français (accents) : {} pour une meilleure lecture.",
                        ocr::french_hint()
                    ),
                );
            }
        }
        drafts.push(d);
    }
    // Pages with nothing useful (terms and conditions, blank back page…): dropped
    // if at least one payslip remains.
    let useful = |d: &PayslipDraft| d.found > 0;
    if drafts.iter().any(useful) {
        drafts.retain(useful);
    } else {
        return Err(Error::Invalid(if ocr {
            "aucun montant de bulletin reconnu dans ce scan (net payé, brut, net imposable…) : vérifie qu'il est net et droit, ou saisis les montants à la main".into()
        } else {
            "ce PDF ne ressemble pas à un bulletin de paie : aucun montant reconnu (net payé, salaire brut, net imposable…)".into()
        }));
    }
    Ok(drafts)
}

/// Amounts clearly misread by OCR (a lost comma or digit): very far from
/// the other totals of the same payslip. Left empty, to be filled in.
fn drop_misread(d: &mut PayslipDraft) {
    let p = &d.payslip;
    let mut values: Vec<Cents> = [
        p.gross_cents,
        Some(p.net_paid_cents).filter(|v| *v > 0),
        p.net_taxable_cents,
        p.net_before_tax_cents,
    ]
    .into_iter()
    .flatten()
    .filter(|v| *v > 0)
    .collect();
    if values.len() < 2 {
        return;
    }
    values.sort_unstable();
    let reference = values[values.len() / 2] as f64;
    let wrong = |v: Cents| (v as f64) < reference * 0.3 || (v as f64) > reference * 3.0;
    let mut dropped = vec![];
    let p = &mut d.payslip;
    for (key, label, value) in [
        ("gross", "le salaire brut", &mut p.gross_cents),
        ("net_taxable", "le net imposable", &mut p.net_taxable_cents),
        (
            "net_before_tax",
            "le net avant impôt",
            &mut p.net_before_tax_cents,
        ),
    ] {
        if let Some(v) = *value
            && wrong(v)
        {
            *value = None;
            d.evidence.remove(key);
            dropped.push(format!("{label} ({})", amount_display(v)));
        }
    }
    if p.net_paid_cents > 0 && wrong(p.net_paid_cents) {
        dropped.push(format!(
            "le net payé ({})",
            amount_display(p.net_paid_cents)
        ));
        p.net_paid_cents = 0;
        d.evidence.remove("net_paid");
    }
    if !dropped.is_empty() {
        d.found = d.found.saturating_sub(dropped.len());
        d.notes.push(format!(
            "Montant mal lu, laissé vide : {}. Complète-le à partir du bulletin.",
            dropped.join(", ")
        ));
    }
}

/// Splits a document into payslips: a new pay period starts a new payslip.
fn split_payslips(lines: &[Line]) -> Vec<&[Line]> {
    let mut pages: Vec<(u32, usize, usize)> = vec![];
    for (i, l) in lines.iter().enumerate() {
        match pages.last_mut() {
            Some(p) if p.0 == l.page => p.2 = i + 1,
            _ => pages.push((l.page, i, i + 1)),
        }
    }
    let mut out: Vec<(usize, usize, Option<String>)> = vec![];
    for (_, a, b) in pages {
        let texts: Vec<String> = lines[a..b].iter().map(|l| normalize(&l.text())).collect();
        let month = month_of(&texts);
        match out.last_mut() {
            // Same month, or page without a month (continuation of the payslip): extend.
            Some(cur) if month.is_none() || cur.2.is_none() || cur.2 == month => {
                cur.1 = b;
                if cur.2.is_none() {
                    cur.2 = month;
                }
            }
            _ => out.push((a, b, month)),
        }
    }
    out.into_iter().map(|(a, b, _)| &lines[a..b]).collect()
}

/// Amounts in a payslip text, with their position (in bytes). Payroll
/// software writes "4 200,00", "4 200.00", "4200,00" or "4.200,00", and
/// rates with 3 or 4 decimals ("6,9000"): on a payslip, a dot or comma
/// followed by 2 to 4 digits always marks decimals (thousands are
/// separated by a space).
fn find_amounts(text: &str) -> Vec<(usize, Cents)> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"(?:[-−]\s?)?(?:\d{1,3}(?:\.\d{3})+,\d{2}|\d{1,3}(?:[ \u{a0}\u{202f}]\d{3})+[.,]\d{2,4}|\d+[.,]\d{2,4})\b",
        )
        .expect("payslip amount regex")
    });
    let mut out = vec![];
    let mut at = 0;
    while let Some(m) = re.find_at(text, at) {
        let raw = m.as_str();
        // Not in the middle of a number or a word ("2026 123,45", "A12.50").
        let glued = raw.starts_with(|c: char| c.is_ascii_digit())
            && text[..m.start()]
                .ends_with(|c: char| c.is_alphanumeric() || c == ',' || c == '.' || c == '/');
        if glued {
            at = m.start() + raw.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        // A date or a number ("01.06.2012", "1.2.3") is not an amount.
        let rest = &text[m.end()..];
        if rest.starts_with(['.', ',', '/']) && rest[1..].starts_with(|c: char| c.is_ascii_digit())
        {
            at = m.end();
            while text[at..]
                .starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',' || c == '/')
            {
                at += 1;
            }
            continue;
        }
        if let Some(c) = amount_value(raw) {
            out.push((m.start(), c));
        }
        at = m.end();
    }
    out
}

fn amount_value(raw: &str) -> Option<Cents> {
    let s: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if s.contains('.') && s.contains(',') {
        return parse_amount(&s);
    }
    let (negative, s) = match s.strip_prefix(['-', '−']) {
        Some(t) => (true, t),
        None => (false, s.as_str()),
    };
    let (int, frac) = s.split_once(['.', ','])?;
    let int: i64 = int.parse().ok()?;
    let mut frac: String = frac.chars().take(3).collect();
    while frac.len() < 3 {
        frac.push('0');
    }
    let milli: i64 = frac.parse().ok()?;
    let cents = int.checked_mul(100)? + (milli + 5) / 10;
    Some(if negative { -cents } else { cents })
}

/// Amount and horizontal position (centre).
#[derive(Debug, Clone, Copy)]
struct Amount {
    x: f64,
    cents: Cents,
}

struct Row {
    label: String,
    raw: String,
    amounts: Vec<Amount>,
    /// Read in a table or below the label: used only if nothing more reliable was found.
    weak: bool,
}

fn amounts_of(line: &Line) -> Vec<Amount> {
    let mut out = vec![];
    for cell in &line.cells {
        let found = find_amounts(&cell.text);
        let len = cell.text.len().max(1) as f64;
        for (pos, cents) in found {
            let x = cell.x0 + (cell.x1 - cell.x0) * (pos as f64 + 3.0) / len;
            out.push(Amount { x, cents });
        }
    }
    out
}

/// Label: the leading cells that are not numbers.
fn label_of(line: &Line) -> String {
    let mut parts = vec![];
    for c in &line.cells {
        if c.text.chars().any(|ch| ch.is_ascii_digit())
            && !find_amounts(&c.text).is_empty()
            && !parts.is_empty()
        {
            break;
        }
        parts.push(c.text.as_str());
    }
    normalize(&parts.join(" "))
}

/// Does the label contain one of the words? Punctuation ignored: "Complémentaire
/// - Santé", "Complémentaire santé" and "Complémentaire-Santé" are equivalent.
fn has(label: &str, words: &[&str]) -> bool {
    let flat = flatten(label);
    words
        .iter()
        .any(|w| label.contains(w) || flat.contains(&flatten(w)) || near(&flat, &flatten(w)))
}

/// Does the text contain the word give or take one letter? OCR sometimes
/// confuses a letter ("SALATRE BRUT", "NET IMPOSAELE"): tolerated for long labels.
fn near(text: &str, word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    if w.len() < 10 {
        return false;
    }
    let t: Vec<char> = text.chars().collect();
    t.windows(w.len())
        .any(|win| win.iter().zip(&w).filter(|(a, b)| a != b).count() <= 1)
}

fn flatten(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '%' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Contributions header: centre of each column, and which ones are the
/// employee share and the employer share.
#[derive(Debug, Clone)]
struct Columns {
    centers: Vec<f64>,
    /// Right edge of the header.
    right: f64,
    employee: usize,
    employer: usize,
}

fn columns(lines: &[Line]) -> Option<Columns> {
    lines.iter().find_map(|l| {
        let cells: Vec<String> = l.cells.iter().map(|c| normalize(&c.text)).collect();
        let employee = cells.iter().position(|t| {
            t.contains("salari") || t.contains("a deduire") || t.contains("retenue")
        })?;
        let employer = cells
            .iter()
            .position(|t| t.contains("employeur") || t.contains("patronal"))?;
        Some(Columns {
            centers: l.cells.iter().map(|c| c.center()).collect(),
            right: l.cells.iter().map(|c| c.x1).fold(0.0, f64::max),
            employee,
            employer,
        })
    })
}

/// For a total: the first amount if the next one looks like a year-to-date total.
fn total(amounts: &[Amount]) -> Option<Cents> {
    // "Salaire brut  151,67  21,060  3 194,13": base × rate = amount.
    if amounts.len() >= 3 {
        let a: Vec<Cents> = amounts.iter().map(|x| x.cents.abs()).collect();
        let n = a.len();
        let product = a[n - 3] as f64 * a[n - 2] as f64;
        // Hours × hourly rate, or base × rate in %.
        if a[n - 3] > 0
            && a[n - 2] > 0
            && [100.0, 10_000.0]
                .iter()
                .any(|d| (product / d - a[n - 1] as f64).abs() <= 100.0)
        {
            return Some(amounts[n - 1].cents);
        }
    }
    match amounts {
        [] => None,
        [a] => Some(a.cents),
        [first, .., last] if last.cents > first.cents * 3 / 2 => Some(first.cents),
        [.., last] => Some(last.cents),
    }
}

/// Amounts of a total without those of a box to the right of the table
/// ("SALAIRE BRUT  4 200,00 … Plafond Sécu : 3 311,00").
fn in_table(amounts: &[Amount], cols: Option<&Columns>) -> Vec<Amount> {
    match cols {
        Some(c) if amounts.iter().any(|a| a.x <= c.right + 40.0) => amounts
            .iter()
            .copied()
            .filter(|a| a.x <= c.right + 40.0)
            .collect(),
        _ => amounts.to_vec(),
    }
}

/// Employee share and employer share of a contribution line.
fn parts(amounts: &[Amount], cols: Option<&Columns>) -> (Option<Cents>, Option<Cents>) {
    match cols {
        Some(c) => {
            // Each amount goes to the nearest header column.
            let column = |a: &Amount| {
                c.centers
                    .iter()
                    .enumerate()
                    .min_by(|x, y| (x.1 - a.x).abs().total_cmp(&(y.1 - a.x).abs()))
                    .map(|(i, _)| i)
            };
            // In a "part salarié" column, the rate precedes the amount: take the rightmost.
            let employee = amounts
                .iter()
                .rev()
                .find(|a| column(a) == Some(c.employee))
                .map(|a| a.cents);
            let employer = amounts
                .iter()
                .rev()
                .find(|a| column(a) == Some(c.employer))
                .map(|a| a.cents);
            (employee, employer)
        }
        None if amounts.len() == 1 => (Some(amounts[0].cents), None),
        None => (None, None),
    }
}

/// Totals whose amount is written below the label ("Net payé en euros" then,
/// one line below, "2 800,75").
fn values_below(lines: &[Line]) -> Vec<Row> {
    const KEYS: [&str; 5] = [
        "net a payer avant impot",
        "net paye",
        "net a payer",
        "net imposable",
        "salaire brut",
    ];
    let mut out = vec![];
    for (i, l) in lines.iter().enumerate() {
        // A table header ("Brut  Net imposable  Coût global") is read by `column_totals`.
        let line_text = normalize(&l.text());
        if TABLE_LABELS
            .iter()
            .filter(|t| has(&line_text, &[t]))
            .count()
            >= 2
        {
            continue;
        }
        for c in &l.cells {
            let n = normalize(&c.text);
            let Some(key) = KEYS.iter().find(|k| has(&n, &[k])) else {
                continue;
            };
            if !find_amounts(&c.text).is_empty()
                || l.cells.iter().any(|o| {
                    o.x0 > c.x1 && !find_amounts(&o.text).is_empty() && o.x0 - c.x1 < 150.0
                })
            {
                continue;
            }
            let below = lines[i + 1..]
                .iter()
                .take(2)
                .take_while(|b| b.page == l.page && b.y - l.y < l.size * 3.5)
                .flat_map(amounts_of)
                .find(|a| a.x >= c.x0 - 30.0 && a.x <= c.x1 + 60.0);
            if let Some(a) = below {
                out.push(Row {
                    label: (*key).to_string(),
                    raw: format!("{} … {}", c.text, amount_display(a.cents)),
                    amounts: vec![a],
                    weak: true,
                });
            }
        }
    }
    out
}

/// Labels of a column-based totals table, and their neighbours not to be confused with.
const TABLE_LABELS: [&str; 20] = [
    "net imposable",
    "net fiscal",
    "net a payer avant impot",
    "net a payer",
    "net paye",
    "net verse",
    "salaire brut",
    "brut",
    "cout global",
    "cout total",
    "cout employeur",
    "total verse employeur",
    "heures",
    "plafond",
    "patronales",
    "allegements",
    "conges",
    "base",
    "taux",
    "cotisations",
];

/// Monthly totals written in columns, like:
///
/// ```text
///          Brut       Plafond S.S.   Net imposable   Coût Global
/// Mensuel  4 889,12   4 005,00       3 993,97        7 286,11
/// Annuel   49 595,07  40 050,00      40 519,44       73 703,77
/// ```
///
/// Each amount on the month's line goes to the nearest label above.
fn column_totals(lines: &[Line]) -> Vec<Row> {
    let mut out = vec![];
    for (i, head) in lines.iter().enumerate() {
        // Anchors: (estimated) centre of each header word, and the known label containing it.
        let mut anchors: Vec<(f64, Option<&str>)> = vec![];
        for c in &head.cells {
            if !find_amounts(&c.text).is_empty() {
                anchors.clear();
                break;
            }
            let n = normalize(&c.text);
            let len = n.chars().count().max(1) as f64;
            let mut labels: Vec<(usize, usize, &str)> = vec![];
            for label in TABLE_LABELS {
                for (at, _) in n.match_indices(label) {
                    let start = n[..at].chars().count();
                    let end = start + label.chars().count();
                    // The longest wins ("net a payer avant impot" rather than "net a payer").
                    if !labels.iter().any(|l| l.0 <= start && end <= l.1) {
                        labels.retain(|l| !(start <= l.0 && l.1 <= end));
                        labels.push((start, end, label));
                    }
                }
            }
            let mut pos = 0;
            for word in n.split(' ') {
                let start = pos;
                let end = start + word.chars().count();
                pos = end + 1;
                let center = c.x0 + (c.x1 - c.x0) * ((start + end) as f64 / 2.0) / len;
                let label = labels
                    .iter()
                    .find(|l| l.0 <= start && end <= l.1)
                    .map(|l| l.2);
                anchors.push((center, label));
            }
        }
        let known = anchors
            .iter()
            .filter_map(|a| a.1)
            .filter(|l| ["net", "brut", "cout"].iter().any(|k| l.contains(k)))
            .count();
        if known == 0 || anchors.len() < 3 {
            continue;
        }
        // Month line: the first numeric line that follows, excluding year-to-date totals.
        let values = lines[i + 1..]
            .iter()
            .take(4)
            .take_while(|l| l.page == head.page && l.y - head.y < head.size * 8.0)
            .map(|l| (l, amounts_of(l)))
            .find(|(l, a)| {
                let t = normalize(&l.text());
                a.len() >= 2 && !has(&t, &["cumul", "annuel", "annee", "exercice", "depuis"])
            });
        let Some((line, amounts)) = values else {
            continue;
        };
        for a in amounts {
            let nearest = anchors
                .iter()
                .min_by(|x, y| (x.0 - a.x).abs().total_cmp(&(y.0 - a.x).abs()));
            if let Some((_, Some(label))) = nearest {
                out.push(Row {
                    label: (*label).to_string(),
                    raw: format!(
                        "{} : {} ({})",
                        label_display(label),
                        amount_display(a.cents),
                        line.cells.first().map_or("", |c| c.text.as_str())
                    ),
                    amounts: vec![a],
                    weak: true,
                });
            }
        }
    }
    out
}

fn label_display(label: &str) -> String {
    let mut c = label.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

fn amount_display(cents: Cents) -> String {
    format!("{},{:02}", cents / 100, (cents % 100).abs())
}

const MONTHS: [&str; 12] = [
    "janvier",
    "fevrier",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "aout",
    "septembre",
    "octobre",
    "novembre",
    "decembre",
];

/// Month paid: "Période du 01/03/2026 au 31/03/2026", "Mars 2026", "03/2026".
fn month_of(texts: &[String]) -> Option<String> {
    static PERIOD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let period = PERIOD.get_or_init(|| {
        regex::Regex::new(
            r"du\s*:?\s*(\d{1,2}/\d{1,2}/\d{2,4})\s+au\s*:?\s*(\d{1,2}/\d{1,2}/\d{2,4})",
        )
        .expect("period regex")
    });
    for t in texts {
        if let Some(c) = period.captures(t)
            && let Some(d) = parse_date(&c[2])
        {
            return Some(d.format("%Y-%m").to_string());
        }
    }
    static NAMED: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let named = NAMED.get_or_init(|| {
        regex::Regex::new(r"\b(janvier|fevrier|mars|avril|mai|juin|juillet|aout|septembre|octobre|novembre|decembre)\s+(20\d\d)\b")
            .expect("month regex")
    });
    // Prefer a line mentioning a period or pay.
    let mut candidates: Vec<&String> = texts
        .iter()
        .filter(|t| has(t, &["periode", "paie", "mois", "bulletin"]))
        .collect();
    candidates.extend(texts.iter());
    for t in candidates {
        if let Some(c) = named.captures(t) {
            let m = MONTHS.iter().position(|m| *m == &c[1])? + 1;
            return Some(format!("{}-{m:02}", &c[2]));
        }
    }
    static NUM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let num = NUM.get_or_init(|| {
        regex::Regex::new(r"periode[^0-9]{0,20}\b(\d{1,2})[/-](20\d\d)\b").expect("mm/yyyy regex")
    });
    for t in texts {
        if let Some(c) = num.captures(t) {
            let m: u32 = c[1].parse().ok()?;
            if (1..=12).contains(&m) {
                return Some(format!("{}-{m:02}", &c[2]));
            }
        }
    }
    None
}

/// Company name: a line with a legal form, otherwise the one preceding the SIRET.
fn employer_of(lines: &[Line]) -> Option<String> {
    static FORM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let form = FORM.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(sas|sasu|sarl|eurl|sa|snc|sca|scop|selarl|association)\b")
            .expect("legal form regex")
    });
    let top: Vec<&Line> = lines.iter().filter(|l| l.page <= 1).take(25).collect();
    for l in &top {
        for c in &l.cells {
            let n = normalize(&c.text);
            if form.is_match(&c.text)
                && !has(&n, &["bulletin", "salarie", "convention", "capital"])
                && c.text.len() <= 60
            {
                return Some(c.text.trim().to_string());
            }
        }
    }
    // Otherwise, above the SIRET: the company name, then the address.
    static ADDRESS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let address = ADDRESS.get_or_init(|| {
        regex::Regex::new(r"(?i)^\d|\b\d{5}\b|\b(rue|avenue|av\.|bd|boulevard|place|villa|chemin|route|allee|impasse|quai|cours|cedex|bp|cs)\b")
            .expect("address regex")
    });
    let siret = top
        .iter()
        .position(|l| normalize(&l.text()).contains("siret"))?;
    for l in top[..siret].iter().rev().take(6) {
        let Some(c) = l.cells.first() else { continue };
        let t = c.text.trim();
        let n = normalize(t);
        let skip = address.is_match(&n)
            || has(
                &n,
                &[
                    "bulletin",
                    "etablissement",
                    "periode",
                    "paiement",
                    "page",
                    "salaire",
                    "paie",
                    "mployeur",
                    "nace",
                    "naf",
                    "urssaf",
                    "siret",
                    "matricule",
                    "convention",
                ],
            )
            || t.chars().filter(|c| c.is_alphabetic()).count() < 3
            || t.len() > 60;
        if !skip {
            return Some(t.to_string());
        }
    }
    None
}

fn rate_of(text: &str) -> Option<f64> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re =
        RE.get_or_init(|| regex::Regex::new(r"(\d{1,2}(?:[.,]\d{1,3})?)\s*%").expect("rate regex"));
    re.captures(text)
        .and_then(|c| c[1].replace(',', ".").parse::<f64>().ok())
        .map(|r| r / 100.0)
}

pub fn parse_lines(lines: &[Line], persons: &[(i64, String)]) -> PayslipDraft {
    let cols = columns(lines);
    let texts: Vec<String> = lines.iter().map(|l| normalize(&l.text())).collect();
    let mut rows: Vec<Row> = vec![];
    for l in lines {
        // "Net imposable : 4 333,51      Total versé par l'employeur : 7 510,15",
        // "Solde : 14,50 jours   Coût global : 4 664,97": several label +
        // amounts pairs on the same line. A new label starts as soon as a
        // text cell follows amounts.
        let mut segments: Vec<Vec<crate::import::pdf_layout::Cell>> = vec![];
        let mut with_amount = false;
        for c in &l.cells {
            let letters = c.text.chars().filter(|ch| ch.is_alphabetic()).count();
            let amounts = !find_amounts(&c.text).is_empty();
            if segments.is_empty() || (with_amount && letters >= 4) {
                segments.push(vec![]);
                with_amount = false;
            }
            segments.last_mut().expect("segment").push(c.clone());
            with_amount |= amounts;
        }
        for cells in segments {
            let one = Line {
                page: l.page,
                y: l.y,
                size: l.size,
                cells,
            };
            rows.push(Row {
                label: label_of(&one),
                raw: one.text(),
                amounts: amounts_of(&one),
                weak: false,
            });
        }
    }
    rows.extend(values_below(lines));
    // Dedicated lines first ("Net payé  3 362,38"); totals read from a
    // column table are only used if the dedicated line is missing.
    rows.extend(column_totals(lines));
    let mut p = Payslip {
        source: "pdf".into(),
        ..Default::default()
    };
    let mut ev: BTreeMap<String, String> = BTreeMap::new();
    let mut notes = vec![];
    let mut net_paid = None;

    let mut health = 0;
    let mut health_found = false;
    let mut provident = 0;
    let mut provident_found = false;
    let mut bonus = 0;
    let mut meal_emp: Option<Cents> = None;
    let mut meal_er: Option<Cents> = None;
    let mut ambiguous = vec![];
    let mut taxable_from_tax_line = false;

    for r in &rows {
        let l = r.label.as_str();
        if l.is_empty() || r.amounts.is_empty() || has(l, &["cumul"]) {
            continue;
        }
        let set = |field: &str, ev: &mut BTreeMap<String, String>| {
            ev.entry(field.into()).or_insert_with(|| r.raw.clone());
        };
        if has(
            l,
            &[
                "net a payer avant impot",
                "net avant impot",
                "net a payer avant prelevement",
                "net avant prelevement",
            ],
        ) {
            if p.net_before_tax_cents.is_none() {
                p.net_before_tax_cents = total(&in_table(&r.amounts, cols.as_ref()));
                set("net_before_tax", &mut ev);
            }
        } else if has(
            l,
            &[
                "net imposable",
                "net fiscal",
                "imposable net",
                "total imposable",
                "salaire imposable",
                "montant imposable",
                "remuneration imposable",
            ],
        ) {
            // The dedicated line wins over the base read on the tax line;
            // a summary table is only a fallback.
            if p.net_taxable_cents.is_none() || (taxable_from_tax_line && !r.weak) {
                p.net_taxable_cents = total(&in_table(&r.amounts, cols.as_ref()));
                ev.insert("net_taxable".into(), r.raw.clone());
                taxable_from_tax_line = false;
            }
        } else if has(
            l,
            &[
                "preleve a la source",
                "prelevement a la source",
                "retenue a la source",
                "impot preleve",
            ],
        ) || (has(l, &["impot sur le revenu"])
            && !has(l, &["csg", "crds", "deductible", "avant"]))
        {
            if p.tax_cents.is_none() {
                let rate = rate_of(&r.raw);
                // Base × rate = amount: look for the consistent triplet.
                let a: Vec<Cents> = r.amounts.iter().map(|x| x.cents.abs()).collect();
                let mut found = None;
                for i in 0..a.len() {
                    for j in 0..a.len() {
                        for k in 0..a.len() {
                            if i != j && j != k && i != k && a[j] <= 60_00 {
                                let t = a[i] as f64 * a[j] as f64 / 10_000.0;
                                if (t - a[k] as f64).abs() <= 100.0 && found.is_none() {
                                    found = Some((a[i], a[j], a[k]));
                                }
                            }
                        }
                    }
                }
                if let Some((base, rt, t)) = found {
                    p.tax_cents = Some(t);
                    p.tax_rate = Some(rt as f64 / 10_000.0);
                    if p.net_taxable_cents.is_none() {
                        p.net_taxable_cents = Some(base);
                        set("net_taxable", &mut ev);
                        taxable_from_tax_line = true;
                    }
                } else {
                    p.tax_cents = r.amounts.last().map(|x| x.cents.abs());
                    p.tax_rate = rate;
                }
                set("tax", &mut ev);
            }
        } else if has(
            l,
            &[
                "total verse par l'employeur",
                "total verse par l employeur",
                "cout total employeur",
                "cout global",
                "cout employeur",
                "cout total",
            ],
        ) {
            if p.employer_cost_cents.is_none() {
                p.employer_cost_cents = total(&in_table(&r.amounts, cols.as_ref()));
                set("employer_cost", &mut ev);
            }
        } else if has(
            l,
            &[
                "net paye",
                "net a payer",
                "net verse",
                "net a verser",
                "net du salarie",
                "montant verse",
            ],
        ) {
            if net_paid.is_none() {
                net_paid = total(&in_table(&r.amounts, cols.as_ref()));
                set("net_paid", &mut ev);
            }
        } else if has(
            l,
            &[
                "salaire brut",
                "total brut",
                "total du brut",
                "brut total",
                "remuneration brute",
                "brut mensuel",
                "brut du mois",
                "brut fiscal",
                "brut soumis",
            ],
        ) || l == "brut"
        {
            if p.gross_cents.is_none() {
                p.gross_cents = total(&in_table(&r.amounts, cols.as_ref()));
                set("gross", &mut ev);
            }
        } else if has(
            l,
            &[
                "complementaire sante",
                "mutuelle",
                "frais de sante",
                "sante complementaire",
            ],
        ) {
            let (e, _) = parts(&r.amounts, cols.as_ref());
            match e {
                Some(v) => {
                    health += v.abs();
                    health_found = true;
                    set("health", &mut ev);
                }
                None => ambiguous.push("mutuelle"),
            }
        } else if has(l, &["prevoyance", "incapacite", "deces"])
            && !has(l, &["securite sociale", "maladie", "vieillesse"])
        {
            let (e, _) = parts(&r.amounts, cols.as_ref());
            match e {
                Some(v) => {
                    provident += v.abs();
                    provident_found = true;
                    set("provident", &mut ev);
                }
                None => ambiguous.push("prévoyance"),
            }
        } else if has(
            l,
            &[
                "titre restaurant",
                "titres restaurant",
                "titres-restaurant",
                "titre-restaurant",
                "ticket restaurant",
                "tickets restaurant",
                "carte dejeuner",
                "carte restaurant",
            ],
        ) {
            let (e, er) = parts(&r.amounts, cols.as_ref());
            if let Some(v) = e {
                meal_emp = Some(meal_emp.unwrap_or(0) + v.abs());
                set("meal_employee", &mut ev);
            }
            if let Some(v) = er {
                meal_er = Some(meal_er.unwrap_or(0) + v.abs());
                set("meal_employer", &mut ev);
            }
        } else if has(
            l,
            &[
                "prime",
                "13e mois",
                "13eme mois",
                "treizieme mois",
                "gratification",
                "bonus",
            ],
        ) && !has(l, &["transport", "panier", "indemnite"])
            && let Some(a) = r.amounts.last()
        {
            bonus += a.cents.abs();
            set("bonus", &mut ev);
        }
    }
    // No "salaire brut" line: the base of the uncapped old-age contribution
    // (vieillesse déplafonnée) is the month's gross salary.
    if p.gross_cents.is_none()
        && let Some(r) = rows.iter().find(|r| {
            has(&r.label, &["deplafonne", "deplaf"])
                && !r.amounts.is_empty()
                && !has(&r.label, &["cumul"])
        })
    {
        p.gross_cents = Some(r.amounts[0].cents.abs());
        ev.insert(
            "gross".into(),
            format!("{} (assiette = salaire brut)", r.raw),
        );
        notes.push("Salaire brut déduit de l'assiette de la cotisation vieillesse déplafonnée : vérifie-le.".into());
    }
    if health_found {
        p.health_cents = Some(health);
    }
    if provident_found {
        p.provident_cents = Some(provident);
    }
    if bonus > 0 {
        p.bonus_cents = Some(bonus);
    }
    p.meal_employee_cents = meal_emp;
    p.meal_employer_cents = meal_er;
    p.net_paid_cents = net_paid.unwrap_or(0);
    if p.tax_rate.is_none() {
        p.tax_rate = texts
            .iter()
            .filter(|t| {
                has(
                    t,
                    &[
                        "taux personnalise",
                        "taux neutre",
                        "taux non personnalise",
                        "taux pas",
                        "taux de prelevement",
                    ],
                )
            })
            .find_map(|t| rate_of(t));
    }
    p.month = month_of(&texts).unwrap_or_default();
    p.employer = employer_of(lines).unwrap_or_default();

    // Person: their name written on the payslip.
    let mut person_guessed = false;
    let all = texts.join(" ");
    let matches: Vec<i64> = persons
        .iter()
        .filter(|(_, name)| {
            let n = normalize(name);
            n.split_whitespace()
                .filter(|w| w.len() >= 3)
                .any(|w| all.split(|c: char| !c.is_alphanumeric()).any(|t| t == w))
        })
        .map(|(id, _)| *id)
        .collect();
    if matches.len() == 1 {
        p.person_id = matches[0];
        person_guessed = true;
    }

    // Withholding tax only exists since January 2019: an older tax line is
    // a simulation (end of 2018) or a parsing error (CSG "non déductible de
    // l'impôt sur le revenu"…).
    let before_withholding = !super::era::withholding(&p.month);
    if before_withholding {
        if let Some(line) = ev.remove("tax") {
            notes.push(format!(
                "Ligne d'impôt écartée (« {line} ») : le prélèvement à la source n'existe que depuis janvier 2019, rien n'a été retenu sur ce bulletin."
            ));
        }
        p.tax_cents = None;
        p.tax_rate = None;
        // At the end of 2018, the printed "net payé" was only an indicative net
        // after a simulated tax: the employee received the net before tax.
        if texts
            .iter()
            .any(|t| has(t, &["net indicatif", "avant mise en oeuvre"]))
            && let Some(n) = p.net_before_tax_cents
            && n > p.net_paid_cents
        {
            notes.push(format!(
                "Le net payé imprimé ({}) n'était qu'une simulation avant le prélèvement à la source : le net versé est le net avant impôt ({}).",
                super::euros(p.net_paid_cents),
                super::euros(n)
            ));
            p.net_paid_cents = n;
            let line = ev.get("net_before_tax").cloned().unwrap_or_default();
            ev.insert(
                "net_paid".into(),
                format!("{line} (le net payé imprimé était indicatif)"),
            );
        }
        // Before 2019, net pay is also net before tax.
        if p.net_before_tax_cents
            .is_some_and(|n| n == p.net_paid_cents)
        {
            p.net_before_tax_cents = None;
            ev.remove("net_before_tax");
        }
    }
    for (field, label) in [
        ("net_paid", "le net payé"),
        ("gross", "le salaire brut"),
        ("net_taxable", "le net imposable"),
        ("tax", "l'impôt prélevé à la source"),
    ] {
        if field == "tax" && before_withholding {
            continue;
        }
        if !ev.contains_key(field) {
            notes.push(format!(
                "Pas trouvé {label} : complète-le à partir du bulletin."
            ));
        }
    }
    if p.month.is_empty() {
        notes.push("Mois du bulletin introuvable : indique-le.".into());
    }
    if !ambiguous.is_empty() {
        ambiguous.dedup();
        notes.push(format!(
            "Part salariale de {} impossible à distinguer de la part employeur : complète-la si tu veux la suivre.",
            ambiguous.join(" et ")
        ));
    }
    let found = [
        "net_paid",
        "gross",
        "net_taxable",
        "tax",
        "net_before_tax",
        "employer_cost",
    ]
    .iter()
    .filter(|f| ev.contains_key(**f))
    .count();
    PayslipDraft {
        payslip: p,
        evidence: ev,
        notes,
        person_guessed,
        ocr: false,
        found,
    }
}

/// Already-known employer resembling the name read (approximate OCR, case,
/// legal form added or missing). Nothing if the name read is already exact.
pub fn closest_employer(read: &str, known: &[String]) -> Option<String> {
    let r = flatten(&normalize(read));
    if r.len() < 3 {
        return None;
    }
    let mut best: Option<(usize, &String)> = None;
    for k in known {
        if k == read {
            return None;
        }
        let n = flatten(&normalize(k));
        let d = if n.contains(&r) || r.contains(&n) {
            0
        } else {
            distance(&r, &n)
        };
        // At most one typo per 4 letters.
        if d * 4 <= n.chars().count() && best.is_none_or(|b| d < b.0) {
            best = Some((d, k));
        }
    }
    best.map(|b| b.1.clone())
}

/// Edit distance (Levenshtein).
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb))
                .min(prev[j + 1] + 1)
                .min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Date of a "YYYY-MM" month.
pub fn month_date(month: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()
}

#[cfg(test)]
pub(crate) fn lines_from_text(text: &str) -> Vec<Line> {
    use crate::import::pdf_layout::Cell;
    // Monospaced font: 5 points per character; 2 or more spaces separate cells.
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            let mut cells = vec![];
            let chars: Vec<char> = l.chars().collect();
            let mut start: Option<usize> = None;
            let mut spaces = 0;
            for (j, ch) in chars.iter().enumerate() {
                if *ch == ' ' {
                    spaces += 1;
                    if spaces >= 2
                        && let Some(s) = start.take()
                    {
                        let end = j - spaces + 1;
                        let t: String = chars[s..end].iter().collect();
                        cells.push(Cell {
                            text: t.trim().into(),
                            x0: s as f64 * 5.0,
                            x1: end as f64 * 5.0,
                        });
                    }
                } else {
                    if start.is_none() {
                        start = Some(j);
                    }
                    spaces = 0;
                }
            }
            if let Some(s) = start {
                let t: String = chars[s..].iter().collect();
                let end = chars.len();
                cells.push(Cell {
                    text: t.trim().into(),
                    x0: s as f64 * 5.0,
                    x1: end as f64 * 5.0,
                });
            }
            Line {
                page: 1,
                y: i as f64 * 12.0,
                size: 10.0,
                cells,
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn amounts_for_tests(text: &str) -> Vec<Cents> {
    find_amounts(text).into_iter().map(|(_, c)| c).collect()
}

#[cfg(test)]
pub(crate) fn split_for_tests(lines: &[Line]) -> Vec<usize> {
    split_payslips(lines)
        .iter()
        .map(|d| {
            d.iter()
                .map(|l| l.page)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        })
        .collect()
}
