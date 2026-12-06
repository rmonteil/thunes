//! Lecture du relevé de carrière (relevé de situation individuelle d'info-retraite,
//! relevé de l'Assurance retraite, relevé de points Agirc-Arrco) et de
//! l'estimation indicative globale (EIG, à partir de 55 ans).
//!
//! Ces documents changent de présentation selon l'année et la caisse : la
//! lecture est tolérante, chaque valeur est rendue avec la ligne qui la
//! justifie, et rien n'est enregistré sans vérification.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{OfficialEstimate, Record, YearIncome};
use crate::error::Result;
use crate::import::text::{find_dates, normalize, parse_amount};
use crate::salary::pdf::read_lines_with;

/// Relevé lu, à vérifier avant enregistrement.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StatementDraft {
    /// Valeurs lues (les autres champs restent vides).
    pub record: Record,
    /// Date de naissance lue, pour contrôle avec la fiche de la personne.
    pub birth_date: Option<NaiveDate>,
    /// Ligne du document d'où vient chaque valeur (clé = nom du champ, ou « année 2015 »).
    pub evidence: BTreeMap<String, String>,
    /// Ce qui n'a pas été trouvé ou reste douteux.
    pub notes: Vec<String>,
    /// Lu par reconnaissance de texte (scan ou photo) : à vérifier de près.
    pub ocr: bool,
    /// Nombre de valeurs trouvées.
    pub found: usize,
}

const WORDS: &[&str] = &[
    "retraite",
    "trimestre",
    "agirc",
    "arrco",
    "releve",
    "carriere",
    "regime",
    "assurance retraite",
    "points",
    "estimation",
];

/// Lit un relevé (PDF texte, scan ou photo).
pub fn parse(bytes: &[u8], today: NaiveDate) -> Result<StatementDraft> {
    let (lines, ocr) = read_lines_with(bytes, WORDS, 2)?;
    let texts: Vec<String> = lines.iter().map(|l| l.text()).collect();
    let mut d = parse_text(&texts, today);
    d.ocr = ocr;
    if ocr {
        d.notes.push(
            "Document lu par reconnaissance de texte : compare chaque valeur avec le relevé."
                .into(),
        );
    }
    Ok(d)
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    None,
    /// Régime de base (général, indépendants, agricole salarié…) : revenus et trimestres.
    Base,
    AgircArrco,
    /// Autre régime à points (Ircantec, RAFP, CNAVPL, RCI…) : signalé seulement.
    OtherPoints,
    Estimate,
}

fn has(t: &str, words: &[&str]) -> bool {
    words.iter().any(|w| t.contains(w))
}

/// Entier seul (« 4 », « 128 »).
fn integer(cell: &str) -> Option<u32> {
    let t = cell.trim().trim_end_matches(['T', 't']).trim();
    (!t.is_empty() && t.len() <= 3 && t.chars().all(|c| c.is_ascii_digit()))
        .then(|| t.parse().ok())
        .flatten()
}

/// Nombre décimal de points (« 6 543,21 », « 1234.5 »).
fn decimal(cell: &str) -> Option<f64> {
    parse_amount(cell).map(|c| c as f64 / 100.0)
}

fn cells(line: &str) -> Vec<String> {
    line.split("  ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Âge écrit « 62 ans et 9 mois », « 64 ans », « à 67 ans ».
fn age_in(t: &str) -> Option<u32> {
    let i = t.find(" ans")?;
    let before = t[..i].trim_end();
    let digits: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let years: u32 = digits.parse().ok()?;
    if !(50..=75).contains(&years) {
        return None;
    }
    let rest = &t[i + 4..];
    let months = rest
        .trim_start()
        .strip_prefix("et ")
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|m| *m < 12 && rest.contains("mois"))
        .unwrap_or(0);
    Some(years * 12 + months)
}

/// Montants en euros d'une ligne (avec « € » ou des centimes).
fn euros(line: &str) -> Vec<i64> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(\d{1,3}(?:[ \u{a0}\u{202f}.]\d{3})*(?:,\d{1,2})?)\s?(?:€|euros?\b)")
            .expect("regex")
    });
    let mut out: Vec<i64> = re
        .captures_iter(line)
        .filter_map(|c| parse_amount(&c[1]))
        .collect();
    out.extend(
        crate::import::text::find_amounts(line)
            .into_iter()
            .map(|(_, c)| c),
    );
    out
}

pub fn parse_text(lines: &[String], today: NaiveDate) -> StatementDraft {
    let mut d = StatementDraft::default();
    let mut section = Section::None;
    let mut incomes: BTreeMap<i32, (i64, Option<u32>, String)> = BTreeMap::new();
    let mut official: BTreeMap<u32, (i64, bool, String)> = BTreeMap::new();
    let mut other_points: Vec<String> = Vec::new();
    for raw in lines {
        let t = normalize(raw);
        if t.is_empty() {
            continue;
        }
        // Date de naissance.
        if d.birth_date.is_none()
            && (t.contains("ne le")
                || t.contains("nee le")
                || t.contains("ne(e) le")
                || t.contains("date de naissance"))
            && let Some((_, date)) = find_dates(raw)
                .into_iter()
                .find(|(_, x)| x.year() > 1920 && *x < today)
        {
            d.birth_date = Some(date);
            d.evidence.insert("birth_date".into(), raw.trim().into());
        }
        // Date du relevé.
        if d.record.statement_date.is_none()
            && has(
                &t,
                &[
                    "situation au",
                    "releve au",
                    "edite le",
                    "date d'edition",
                    "etabli le",
                    "arrete au",
                    "donnees connues au",
                    "au titre de vos droits au",
                ],
            )
            && let Some((_, date)) = find_dates(raw)
                .into_iter()
                .find(|(_, x)| *x <= today && x.year() > 1990)
        {
            d.record.statement_date = Some(date);
            d.evidence
                .insert("statement_date".into(), raw.trim().into());
        }
        // Changement de section.
        if has(&t, &["agirc", "arrco"]) {
            section = Section::AgircArrco;
        } else if has(
            &t,
            &[
                "ircantec",
                "rafp",
                "cnavpl",
                "cipav",
                "carmf",
                "carpimko",
                "complementaire des independants",
                "rci ",
                "retraite additionnelle",
            ],
        ) {
            section = Section::OtherPoints;
        } else if has(
            &t,
            &[
                "regime general",
                "assurance retraite",
                "cnav",
                "carsat",
                "securite sociale des independants",
                "msa salaries",
                "regime de base",
                "salaires et revenus",
            ],
        ) {
            section = Section::Base;
        } else if has(
            &t,
            &[
                "estimation indicative",
                "montant estime",
                "montant mensuel estime",
                "si vous partez",
                "depart a ",
            ],
        ) {
            section = Section::Estimate;
        }

        // Total des trimestres (tous régimes).
        if t.contains("trimestre")
            && has(
                &t,
                &[
                    "total",
                    "duree d'assurance",
                    "nombre de trimestres",
                    "tous regimes",
                ],
            )
            && !t.contains("requis")
            && !t.contains("necessaire")
        {
            if let Some(q) = cells(raw)
                .iter()
                .rev()
                .filter_map(|c| integer(c))
                .find(|q| (1..=250).contains(q))
                .or_else(|| {
                    t.split(|c: char| !c.is_ascii_digit())
                        .filter_map(|n| n.parse::<u32>().ok())
                        .rfind(|q| (5..=250).contains(q))
                })
            {
                d.record.quarters = Some(q);
                d.evidence.insert("quarters".into(), raw.trim().into());
            }
            continue;
        }
        // Points.
        if t.contains("point")
            && (t.contains("total") || t.contains("nombre") || t.contains("acquis"))
        {
            let value = cells(raw)
                .iter()
                .rev()
                .filter_map(|c| decimal(c))
                .find(|p| *p > 0.0)
                .or_else(|| t.split_whitespace().filter_map(decimal).rfind(|p| *p > 0.0));
            if let Some(p) = value {
                if section == Section::AgircArrco || has(&t, &["agirc", "arrco"]) {
                    d.record.agirc_arrco_points = Some(p);
                    d.evidence
                        .insert("agirc_arrco_points".into(), raw.trim().into());
                } else if section == Section::OtherPoints {
                    other_points.push(raw.trim().into());
                }
                continue;
            }
        }
        // Estimation : « à 64 ans … 1 850 € ».
        if let Some(age) = age_in(&t)
            && (section == Section::Estimate || has(&t, &["estim", "montant", "depart", "mensuel"]))
        {
            let amounts = euros(raw);
            if let Some(&a) = amounts.iter().filter(|a| **a >= 50_00).max() {
                // Plusieurs lignes pour un âge (un régime chacune, puis le total) : on garde le total.
                let gross = t.contains("brut") && !t.contains("net");
                let e = official.entry(age).or_insert((0, gross, String::new()));
                if a > e.0 {
                    *e = (a, gross, raw.trim().into());
                }
                continue;
            }
        }
        // Ligne d'une année du régime de base : « 2015  ENTREPRISE  32 456 €  4 ».
        if section == Section::Base || section == Section::None {
            let cs = cells(raw);
            let first = cs.first().map(String::as_str).unwrap_or("");
            let year: Option<i32> = first
                .get(..4)
                .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
                .and_then(|y| y.parse().ok())
                .filter(|y| (1950..=today.year()).contains(y))
                .filter(|_| first.len() == 4 || !first.as_bytes()[4].is_ascii_digit());
            if let Some(y) = year {
                let rest: Vec<&String> = cs.iter().skip(1).collect();
                let income = rest
                    .iter()
                    .filter_map(|c| parse_amount(c))
                    .find(|a| *a >= 100_00 && !c_is_int_small(a));
                let quarters = rest
                    .iter()
                    .rev()
                    .filter_map(|c| integer(c))
                    .find(|q| *q <= 4);
                if income.is_some() || quarters.is_some() {
                    let e = incomes.entry(y).or_insert((0, None, String::new()));
                    e.0 += income.unwrap_or(0);
                    if let Some(q) = quarters {
                        e.1 = Some((e.1.unwrap_or(0) + q).min(4));
                    }
                    if !e.2.is_empty() {
                        e.2.push_str(" | ");
                    }
                    e.2.push_str(raw.trim());
                }
            }
        }
    }
    for (y, (income, q, line)) in incomes {
        d.record.incomes.push(YearIncome {
            year: y,
            income_cents: income,
            quarters: q,
        });
        d.evidence.insert(format!("année {y}"), line);
    }
    for (age, (amount, gross, line)) in official {
        d.record.official.push(OfficialEstimate {
            age_months: age,
            monthly_cents: amount,
            gross,
        });
        d.evidence.insert(format!("estimation {age}"), line);
    }
    if !other_points.is_empty() {
        d.notes.push(format!(
            "Points d'un autre régime lus ({}) : ajoute le montant estimé de cette pension dans « Autres régimes » (il figure sur l'estimation ou le simulateur info-retraite).",
            other_points.join(" ; ")
        ));
    }
    d.found = usize::from(d.record.quarters.is_some())
        + usize::from(d.record.agirc_arrco_points.is_some())
        + d.record.incomes.len().min(1)
        + d.record.official.len().min(1);
    if d.record.quarters.is_none() {
        let sum: u32 = d.record.incomes.iter().filter_map(|y| y.quarters).sum();
        if sum > 0 {
            d.notes.push(format!("Total des trimestres non trouvé : {sum} trimestres d'après le détail des années (régime de base seul)."));
            d.record.quarters = Some(sum);
        } else {
            d.notes.push("Nombre total de trimestres non trouvé : saisis-le (rubrique « durée d'assurance » ou « total des trimestres »).".into());
        }
    }
    if d.record.agirc_arrco_points.is_none() {
        d.notes.push("Points Agirc-Arrco non trouvés : si tu as été salarié du privé, ils sont sur le relevé (partie « Agirc-Arrco »).".into());
    }
    if d.record.statement_date.is_none() {
        d.notes.push("Date du relevé non trouvée : indique-la (les totaux valent jusqu'au 31 décembre de l'année précédente).".into());
    }
    d
}

/// Un montant « rond » sans centimes inférieur à 5 € n'est pas un revenu (trimestres lus comme montant).
fn c_is_int_small(a: &i64) -> bool {
    *a < 5_00
}
