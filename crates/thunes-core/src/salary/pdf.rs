//! Lecture d'un bulletin de paie PDF (modèle « clarifié » en vigueur depuis
//! 2018) : chaque montant trouvé est rendu avec la ligne qui le justifie, pour
//! que l'utilisateur vérifie avant d'enregistrer.
//!
//! Les cotisations ont plusieurs colonnes (base, taux, part salariale, part
//! employeur) : on repère l'en-tête « salarié / employeur » pour prendre la
//! bonne. Sans en-tête, un montant ambigu est laissé vide plutôt que deviné.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Serialize;

use super::Payslip;
use crate::error::{Error, Result};
use crate::import::pdf_layout::{self, Line};
use crate::import::text::{find_amounts, normalize, parse_date};
use crate::model::Cents;

/// Bulletin lu, à vérifier avant enregistrement.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PayslipDraft {
    pub payslip: Payslip,
    /// Ligne du bulletin d'où vient chaque montant (clé = nom du champ).
    pub evidence: BTreeMap<String, String>,
    /// Ce qui n'a pas été trouvé ou reste douteux.
    pub notes: Vec<String>,
    /// Personne reconnue par son nom dans le bulletin.
    pub person_guessed: bool,
}

pub fn parse(bytes: &[u8], persons: &[(i64, String)]) -> Result<PayslipDraft> {
    let lines = std::panic::catch_unwind(|| pdf_layout::extract(bytes))
        .map_err(|_| Error::Invalid("PDF illisible : mise en page non prise en charge".into()))?
        .map_err(|e| Error::Invalid(format!("PDF illisible : {e}")))?;
    if lines.is_empty() {
        return Err(Error::Invalid(
            "ce PDF ne contient pas de texte (bulletin scanné ?) : saisis les montants à la main".into(),
        ));
    }
    let draft = parse_lines(&lines, persons);
    if draft.payslip.net_paid_cents == 0 && draft.payslip.gross_cents.is_none() {
        return Err(Error::Invalid(
            "ce PDF ne ressemble pas à un bulletin de paie : ni « net payé » ni « salaire brut » trouvés".into(),
        ));
    }
    Ok(draft)
}

/// Montant et position horizontale (centre).
#[derive(Debug, Clone, Copy)]
struct Amount {
    x: f64,
    cents: Cents,
}

struct Row {
    label: String,
    raw: String,
    amounts: Vec<Amount>,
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

/// Intitulé : les cellules de tête qui ne sont pas des nombres.
fn label_of(line: &Line) -> String {
    let mut parts = vec![];
    for c in &line.cells {
        if c.text.chars().any(|ch| ch.is_ascii_digit()) && !find_amounts(&c.text).is_empty() && !parts.is_empty() {
            break;
        }
        parts.push(c.text.as_str());
    }
    normalize(&parts.join(" "))
}

fn has(label: &str, words: &[&str]) -> bool {
    words.iter().any(|w| label.contains(w))
}

/// En-tête des cotisations : centre de chaque colonne, et lesquelles sont la
/// part salariale et la part employeur.
#[derive(Debug, Clone)]
struct Columns {
    centers: Vec<f64>,
    employee: usize,
    employer: usize,
}

fn columns(lines: &[Line]) -> Option<Columns> {
    lines.iter().find_map(|l| {
        let cells: Vec<String> = l.cells.iter().map(|c| normalize(&c.text)).collect();
        let employee = cells.iter().position(|t| t.contains("salari") || t.contains("a deduire") || t.contains("retenue"))?;
        let employer = cells.iter().position(|t| t.contains("employeur") || t.contains("patronal"))?;
        Some(Columns { centers: l.cells.iter().map(|c| c.center()).collect(), employee, employer })
    })
}

/// Pour un total : le premier montant si le suivant ressemble à un cumul annuel.
fn total(amounts: &[Amount]) -> Option<Cents> {
    match amounts {
        [] => None,
        [a] => Some(a.cents),
        [first, .., last] if last.cents > first.cents * 3 / 2 => Some(first.cents),
        [.., last] => Some(last.cents),
    }
}

/// Part salariale et part employeur d'une ligne de cotisation.
fn parts(amounts: &[Amount], cols: Option<&Columns>) -> (Option<Cents>, Option<Cents>) {
    match cols {
        Some(c) => {
            // Chaque montant va à la colonne d'en-tête la plus proche.
            let column = |a: &Amount| {
                c.centers
                    .iter()
                    .enumerate()
                    .min_by(|x, y| (x.1 - a.x).abs().total_cmp(&(y.1 - a.x).abs()))
                    .map(|(i, _)| i)
            };
            // Dans une colonne « part salarié », le taux précède le montant : on prend le plus à droite.
            let employee = amounts.iter().rev().find(|a| column(a) == Some(c.employee)).map(|a| a.cents);
            let employer = amounts.iter().rev().find(|a| column(a) == Some(c.employer)).map(|a| a.cents);
            (employee, employer)
        }
        None if amounts.len() == 1 => (Some(amounts[0].cents), None),
        None => (None, None),
    }
}

const MONTHS: [&str; 12] = [
    "janvier", "fevrier", "mars", "avril", "mai", "juin", "juillet", "aout", "septembre", "octobre",
    "novembre", "decembre",
];

/// Mois payé : « Période du 01/03/2026 au 31/03/2026 », « Mars 2026 », « 03/2026 ».
fn month_of(texts: &[String]) -> Option<String> {
    static PERIOD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let period = PERIOD.get_or_init(|| {
        regex::Regex::new(r"du\s+(\d{1,2}/\d{1,2}/\d{2,4})\s+au\s+(\d{1,2}/\d{1,2}/\d{2,4})").expect("regex période")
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
            .expect("regex mois")
    });
    // On préfère une ligne qui parle de période ou de paie.
    let mut candidates: Vec<&String> = texts.iter().filter(|t| has(t, &["periode", "paie", "mois", "bulletin"])).collect();
    candidates.extend(texts.iter());
    for t in candidates {
        if let Some(c) = named.captures(t) {
            let m = MONTHS.iter().position(|m| *m == &c[1])? + 1;
            return Some(format!("{}-{m:02}", &c[2]));
        }
    }
    static NUM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let num = NUM.get_or_init(|| regex::Regex::new(r"periode[^0-9]{0,20}\b(\d{1,2})[/-](20\d\d)\b").expect("regex mm/aaaa"));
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

/// Raison sociale : une ligne avec une forme juridique, sinon celle qui précède le SIRET.
fn employer_of(lines: &[Line]) -> Option<String> {
    static FORM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let form = FORM.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(sas|sasu|sarl|eurl|sa|snc|sca|scop|selarl|association)\b").expect("regex forme")
    });
    let top: Vec<&Line> = lines.iter().filter(|l| l.page <= 1).take(25).collect();
    for l in &top {
        for c in &l.cells {
            let n = normalize(&c.text);
            if form.is_match(&c.text) && !has(&n, &["bulletin", "salarie", "convention", "capital"]) && c.text.len() <= 60 {
                return Some(c.text.trim().to_string());
            }
        }
    }
    for (i, l) in top.iter().enumerate() {
        if normalize(&l.text()).contains("siret") && i > 0 {
            let prev = top[i - 1].cells.first()?.text.trim().to_string();
            if !prev.is_empty() && prev.len() <= 60 {
                return Some(prev);
            }
        }
    }
    None
}

fn rate_of(text: &str) -> Option<f64> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(\d{1,2}(?:[.,]\d{1,3})?)\s*%").expect("regex taux"));
    re.captures(text).and_then(|c| c[1].replace(',', ".").parse::<f64>().ok()).map(|r| r / 100.0)
}

pub fn parse_lines(lines: &[Line], persons: &[(i64, String)]) -> PayslipDraft {
    let cols = columns(lines);
    let texts: Vec<String> = lines.iter().map(|l| normalize(&l.text())).collect();
    let mut rows: Vec<Row> = vec![];
    for l in lines {
        // « Net imposable : 4 333,51      Total versé par l'employeur : 7 510,15 » :
        // plusieurs couples intitulé + montant sur une même ligne.
        let pairs: Vec<&crate::import::pdf_layout::Cell> = l
            .cells
            .iter()
            .filter(|c| c.text.chars().filter(|ch| ch.is_alphabetic()).count() >= 4 && !find_amounts(&c.text).is_empty())
            .collect();
        if pairs.len() >= 2 && pairs.len() == l.cells.len() {
            for c in pairs {
                let one = Line { page: l.page, y: l.y, size: l.size, cells: vec![c.clone()] };
                rows.push(Row { label: label_of(&one), raw: c.text.clone(), amounts: amounts_of(&one) });
            }
        } else {
            rows.push(Row { label: label_of(l), raw: l.text(), amounts: amounts_of(l) });
        }
    }
    let mut p = Payslip { source: "pdf".into(), ..Default::default() };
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
        if has(l, &["net a payer avant impot", "net avant impot", "net a payer avant prelevement", "net avant prelevement"]) {
            if p.net_before_tax_cents.is_none() {
                p.net_before_tax_cents = total(&r.amounts);
                set("net_before_tax", &mut ev);
            }
        } else if has(l, &["net imposable", "net fiscal", "imposable net"]) {
            // La ligne dédiée l'emporte sur la base lue à la ligne de l'impôt.
            if p.net_taxable_cents.is_none() || taxable_from_tax_line {
                p.net_taxable_cents = total(&r.amounts);
                ev.insert("net_taxable".into(), r.raw.clone());
                taxable_from_tax_line = false;
            }
        } else if has(l, &["preleve a la source", "prelevement a la source", "retenue a la source", "impot preleve"])
            || (has(l, &["impot sur le revenu"]) && !has(l, &["csg", "crds", "deductible", "avant"]))
        {
            if p.tax_cents.is_none() {
                let rate = rate_of(&r.raw);
                // Base × taux = montant : on cherche le triplet cohérent.
                let a: Vec<Cents> = r.amounts.iter().map(|x| x.cents).collect();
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
        } else if has(l, &["total verse par l'employeur", "total verse par l employeur", "cout total employeur", "cout global", "cout employeur", "cout total"]) {
            if p.employer_cost_cents.is_none() {
                p.employer_cost_cents = total(&r.amounts);
                set("employer_cost", &mut ev);
            }
        } else if has(l, &["net paye", "net a payer", "net verse", "net a verser", "net du salarie", "montant verse"]) {
            if net_paid.is_none() {
                net_paid = total(&r.amounts);
                set("net_paid", &mut ev);
            }
        } else if has(l, &["salaire brut", "total brut", "brut total", "remuneration brute", "brut mensuel", "brut du mois"]) || l == "brut" {
            if p.gross_cents.is_none() {
                p.gross_cents = total(&r.amounts);
                set("gross", &mut ev);
            }
        } else if has(l, &["complementaire sante", "mutuelle", "frais de sante", "sante complementaire"]) {
            let (e, _) = parts(&r.amounts, cols.as_ref());
            match e {
                Some(v) => {
                    health += v.abs();
                    health_found = true;
                    set("health", &mut ev);
                }
                None => ambiguous.push("mutuelle"),
            }
        } else if has(l, &["prevoyance", "incapacite", "deces"]) && !has(l, &["securite sociale", "maladie", "vieillesse"]) {
            let (e, _) = parts(&r.amounts, cols.as_ref());
            match e {
                Some(v) => {
                    provident += v.abs();
                    provident_found = true;
                    set("provident", &mut ev);
                }
                None => ambiguous.push("prévoyance"),
            }
        } else if has(l, &["titre restaurant", "titres restaurant", "titres-restaurant", "titre-restaurant", "ticket restaurant", "tickets restaurant", "carte dejeuner", "carte restaurant"]) {
            let (e, er) = parts(&r.amounts, cols.as_ref());
            if let Some(v) = e {
                meal_emp = Some(meal_emp.unwrap_or(0) + v.abs());
                set("meal_employee", &mut ev);
            }
            if let Some(v) = er {
                meal_er = Some(meal_er.unwrap_or(0) + v.abs());
                set("meal_employer", &mut ev);
            }
        } else if has(l, &["prime", "13e mois", "13eme mois", "treizieme mois", "gratification", "bonus"])
            && !has(l, &["transport", "panier", "indemnite"])
            && let Some(a) = r.amounts.last()
        {
            bonus += a.cents.abs();
            set("bonus", &mut ev);
        }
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
        p.tax_rate = texts.iter().filter(|t| has(t, &["taux personnalise", "taux neutre", "taux non personnalise", "taux pas", "taux de prelevement"])).find_map(|t| rate_of(t));
    }
    p.month = month_of(&texts).unwrap_or_default();
    p.employer = employer_of(lines).unwrap_or_default();

    // Personne : son nom écrit dans le bulletin.
    let mut person_guessed = false;
    let all = texts.join(" ");
    let matches: Vec<i64> = persons
        .iter()
        .filter(|(_, name)| {
            let n = normalize(name);
            n.split_whitespace().filter(|w| w.len() >= 3).any(|w| all.split(|c: char| !c.is_alphanumeric()).any(|t| t == w))
        })
        .map(|(id, _)| *id)
        .collect();
    if matches.len() == 1 {
        p.person_id = matches[0];
        person_guessed = true;
    }

    for (field, label) in [
        ("net_paid", "le net payé"),
        ("gross", "le salaire brut"),
        ("net_taxable", "le net imposable"),
        ("tax", "l'impôt prélevé à la source"),
    ] {
        if !ev.contains_key(field) {
            notes.push(format!("Pas trouvé {label} : complète-le à partir du bulletin."));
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
    PayslipDraft { payslip: p, evidence: ev, notes, person_guessed }
}

/// Date d'un mois « AAAA-MM ».
pub fn month_date(month: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()
}

#[cfg(test)]
pub(crate) fn lines_from_text(text: &str) -> Vec<Line> {
    use crate::import::pdf_layout::Cell;
    // Police à chasse fixe : 5 points par caractère ; 2 espaces ou plus séparent les cellules.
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
                        && let Some(s) = start.take() {
                            let end = j - spaces + 1;
                            let t: String = chars[s..end].iter().collect();
                            cells.push(Cell { text: t.trim().into(), x0: s as f64 * 5.0, x1: end as f64 * 5.0 });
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
                cells.push(Cell { text: t.trim().into(), x0: s as f64 * 5.0, x1: end as f64 * 5.0 });
            }
            Line { page: 1, y: i as f64 * 12.0, size: 10.0, cells }
        })
        .collect()
}
