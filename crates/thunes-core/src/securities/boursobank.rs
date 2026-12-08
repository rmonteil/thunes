//! Reading brokerage documents:
//! - BoursoBank trade confirmations (avis d'opéré, « OPERATION DE BOURSE », buy or sell);
//! - BoursoBank coupon statements (« COUPONS REMBOURSEMENTS », dividends);
//! - positions CSV file (portfolio export: ISIN, quantity, cost price).
//!
//! Each document then goes through the preview: nothing is saved without review.

use std::sync::OnceLock;

use chrono::NaiveDate;
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{SecTx, TxKind, isin_valid};
use crate::import::text::{self, find_amounts, parse_amount, parse_date};
use crate::model::Cents;

/// A line of a positions file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedLine {
    pub isin: String,
    pub name: String,
    pub quantity: f64,
    #[serde(rename = "pru")]
    pub unit_cost: Option<f64>,
    pub price: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    /// Trade confirmation or coupon statement.
    Operations,
    /// Positions of a portfolio at a given date.
    Positions,
    #[serde(rename = "inconnu")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedDoc {
    pub file: String,
    pub kind: DocKind,
    pub txs: Vec<SecTx>,
    pub positions: Vec<ParsedLine>,
    /// « PEA », « PEA-PME » or « CTO » if the document says so.
    pub envelope: Option<String>,
    /// Document date (positions).
    pub date: Option<NaiveDate>,
    pub notes: Vec<String>,
}

impl ParsedDoc {
    fn empty(file: &str) -> Self {
        Self {
            file: file.into(),
            kind: DocKind::Unknown,
            txs: vec![],
            positions: vec![],
            envelope: None,
            date: None,
            notes: vec![],
        }
    }
}

/// Reads a file (PDF or CSV).
pub fn parse_file(file: &str, bytes: &[u8]) -> ParsedDoc {
    let lower = file.to_ascii_lowercase();
    if lower.ends_with(".pdf") || bytes.starts_with(b"%PDF") {
        let lines = std::panic::catch_unwind(|| crate::import::pdf_layout::extract(bytes));
        return match lines {
            Ok(Ok(lines)) if !lines.is_empty() => {
                let text: Vec<String> = lines.iter().map(|l| l.text()).collect();
                parse_text(file, &text.join("\n"))
            }
            Ok(Ok(_)) => with_note(
                file,
                "ce PDF ne contient pas de texte (document scanné ?) : il ne peut pas être lu automatiquement",
            ),
            _ => with_note(file, "PDF illisible"),
        };
    }
    let content = text::decode(bytes);
    let doc = parse_positions_csv(file, &content);
    if doc.kind == DocKind::Unknown {
        parse_text(file, &content)
    } else {
        doc
    }
}

fn with_note(file: &str, note: &str) -> ParsedDoc {
    let mut d = ParsedDoc::empty(file);
    d.notes.push(note.into());
    d
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("regex"))
}

fn envelope_in(text: &str) -> Option<String> {
    let n = text::normalize(text);
    if n.contains("pea-pme") || n.contains("pea pme") {
        Some("PEA-PME".into())
    } else if n.contains("compte pea") || n.contains(" pea ") {
        Some("PEA".into())
    } else if n.contains("compte titres ordinaire")
        || n.contains("compte-titres ordinaire")
        || n.contains(" cto ")
    {
        Some("CTO".into())
    } else {
        None
    }
}

/// Trade confirmations and coupon statements (PDF text).
pub fn parse_text(file: &str, text: &str) -> ParsedDoc {
    let mut doc = ParsedDoc::empty(file);
    doc.envelope = envelope_in(text);
    let upper = text.to_uppercase();
    if upper.contains("DETAIL COUPONS") || upper.contains("COUPONS REMBOURSEMENTS") {
        doc.kind = DocKind::Operations;
        doc.txs = coupons(text);
        if doc.txs.is_empty() {
            doc.notes.push(
                "relevé de coupons reconnu, mais aucune ligne de dividende n'a pu être lue".into(),
            );
        }
        return doc;
    }
    let notice = upper.contains("OPERATION DE BOURSE")
        || upper.contains("OPÉRATION DE BOURSE")
        || upper.contains("AVIS D'OPERE")
        || upper.contains("AVIS D'OPÉRÉ");
    if notice
        && upper.contains("ISIN")
        && (upper.contains("COURS EXÉCUTÉ") || upper.contains("COURS EXECUTE"))
    {
        doc.kind = DocKind::Operations;
        // A single file may contain several confirmations.
        static SPLIT: OnceLock<Regex> = OnceLock::new();
        let split = re(&SPLIT, r"(?i)op[ée]ration de bourse|avis d'op[ée]r[ée]");
        let starts: Vec<usize> = split.find_iter(text).map(|m| m.start()).collect();
        for (i, s) in starts.iter().enumerate() {
            let end = starts.get(i + 1).copied().unwrap_or(text.len());
            match trade(&text[*s..end]) {
                Ok(t) => doc.txs.push(t),
                Err(e) => doc.notes.push(e),
            }
        }
        // Two-page confirmations: the same reference appears again, keep it only once.
        let mut seen = std::collections::HashSet::new();
        doc.txs.retain(|t| seen.insert(t.reference.clone()));
        return doc;
    }
    doc.notes.push("document non reconnu : attendu un avis d'opéré ou un relevé de coupons BoursoBank, ou un fichier de positions (CSV)".into());
    doc
}

fn number(raw: &str) -> Option<f64> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    let s = s.replace(',', ".");
    s.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// A trade confirmation: cash buy or sell.
fn trade(block: &str) -> Result<SecTx, String> {
    static ISIN: OnceLock<Regex> = OnceLock::new();
    static PRICE: OnceLock<Regex> = OnceLock::new();
    static LINE: OnceLock<Regex> = OnceLock::new();
    static REF: OnceLock<Regex> = OnceLock::new();
    static SIDE: OnceLock<Regex> = OnceLock::new();
    let isin = re(&ISIN, r"(?i)code\s+isin\s*:?\s*([A-Z]{2}[A-Z0-9]{9}[0-9])")
        .captures(block)
        .map(|c| c[1].to_uppercase())
        .ok_or("avis d'opéré sans code ISIN lisible")?;
    if !isin_valid(&isin) {
        return Err(format!("code ISIN {isin} illisible ou faux"));
    }
    let side = re(&SIDE, r"\b(ACHAT|VENTE)\b")
        .captures(&block.to_uppercase())
        .map(|c| c[1].to_owned())
        .ok_or("ni achat ni vente trouvé dans l'avis")?;
    let kind = if side == "ACHAT" {
        TxKind::Buy
    } else {
        TxKind::Sell
    };
    let price = re(
        &PRICE,
        r"(?i)cours\s+ex[ée]cut[ée]\s*:?\s*([0-9][0-9 \u{a0}]*(?:,[0-9]+)?)",
    )
    .captures(block)
    .and_then(|c| number(&c[1]));
    // « 29/05/2024 400 NOM DE LA VALEUR »: execution date, quantity, name.
    let line_re = re(
        &LINE,
        r"(?m)^\s*(\d{2}/\d{2}/\d{4})\s+(\d+(?:,\d+)?)\s+(\S.*?)\s*$",
    );
    let (date, quantity, name) = line_re
        .captures_iter(block)
        .find_map(|c| {
            let name = c[3]
                .split("Référence")
                .next()
                .unwrap_or("")
                .split("Type d'ordre")
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            let d = parse_date(&c[1])?;
            let q = number(&c[2])?;
            (q > 0.0 && !name.is_empty() && !name.starts_with(|ch: char| ch.is_ascii_digit()))
                .then_some((d, q, name))
        })
        .ok_or("date, quantité ou nom du titre introuvables dans l'avis")?;
    let reference = re(&REF, r"(?i)r[ée]f[ée]rence\s*:\s*(\d{5,})")
        .captures(block)
        .map(|c| format!("ordre:{}", &c[1]));
    // Amounts: from the first « Montant … brut » to « Sous réserve »: first = gross, last = net.
    let lower = block.to_lowercase();
    let start = lower.find("montant").unwrap_or(0);
    let end = lower[start..]
        .find("sous réserve")
        .map_or(block.len(), |e| start + e);
    let amounts: Vec<Cents> = block[start..end]
        .lines()
        .flat_map(find_amounts)
        .map(|(_, c)| c.abs())
        .collect();
    let computed = price.map(|p| (p * quantity * 100.0).round() as Cents);
    let gross = amounts.first().copied().or(computed);
    let net = amounts
        .last()
        .copied()
        .or(gross)
        .ok_or("montant de l'opération introuvable")?;
    let gross = gross.unwrap_or(net);
    let fees = match kind {
        TxKind::Buy => net - gross,
        _ => gross - net,
    }
    .max(0);
    if let Some(c) = computed
        && (c - gross).abs() > 100 + gross / 100
    {
        return Err(format!(
            "{name} : quantité × cours ({}) ne correspond pas au montant brut ({}) : avis à vérifier",
            euros(c),
            euros(gross)
        ));
    }
    Ok(SecTx {
        id: 0,
        account_id: 0,
        reference: reference
            .unwrap_or_else(|| format!("{}:{date}:{isin}:{quantity}:{net}", kind.as_str())),
        isin,
        name,
        date,
        kind,
        quantity,
        unit_price: price.or_else(|| (quantity > 0.0).then(|| gross as f64 / 100.0 / quantity)),
        gross_cents: Some(gross),
        fees_cents: fees,
        tax_cents: 0,
        net_cents: net,
        source: "boursobank".into(),
    })
}

fn euros(c: Cents) -> String {
    format!("{},{:02} €", c / 100, (c % 100).abs())
}

/// Lines of a coupon statement: « 15/02/2024 248 NOM (ISIN) gross … net ».
fn coupons(text: &str) -> Vec<SecTx> {
    static LINE: OnceLock<Regex> = OnceLock::new();
    let line_re = re(
        &LINE,
        r"(?m)^\s*(\d{2}/\d{2}/\d{4})\s+(\d+(?:,\d+)?)\s+(.+?)\s*\(([A-Z]{2}[A-Z0-9]{9}[0-9])\)\s*(.*)$",
    );
    let mut out = vec![];
    for c in line_re.captures_iter(text) {
        let (Some(date), Some(quantity)) = (parse_date(&c[1]), number(&c[2])) else {
            continue;
        };
        let isin = c[4].to_owned();
        if !isin_valid(&isin) {
            continue;
        }
        let amounts: Vec<Cents> = find_amounts(&c[5])
            .into_iter()
            .map(|(_, a)| a.abs())
            .collect();
        let (Some(&gross), Some(&net)) = (amounts.first(), amounts.last()) else {
            continue;
        };
        out.push(SecTx {
            id: 0,
            account_id: 0,
            reference: format!("coupon:{date}:{isin}:{net}"),
            isin,
            name: c[3].trim().to_owned(),
            date,
            kind: TxKind::Dividend,
            quantity,
            unit_price: None,
            gross_cents: Some(gross),
            fees_cents: 0,
            tax_cents: (gross - net).max(0),
            net_cents: net,
            source: "boursobank".into(),
        });
    }
    out
}

/// Positions file (CSV): columns recognized in French or English.
pub fn parse_positions_csv(file: &str, content: &str) -> ParsedDoc {
    let mut doc = ParsedDoc::empty(file);
    let Some(header_line) = content.lines().find(|l| !l.trim().is_empty()) else {
        return doc;
    };
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|s| header_line.matches(*s).count())
        .unwrap_or(';');
    let cells = |l: &str| -> Vec<String> {
        l.split(sep)
            .map(|c| c.trim().trim_matches('"').trim().to_owned())
            .collect()
    };
    let header: Vec<String> = cells(header_line)
        .iter()
        .map(|h| text::normalize(h))
        .collect();
    let col = |names: &[&str]| header.iter().position(|h| names.iter().any(|n| h == n));
    let (Some(ci), Some(cq)) = (
        col(&["isin", "code isin", "code"]),
        col(&[
            "quantity",
            "quantite",
            "qte",
            "nombre",
            "nombre de titres",
            "qty",
        ]),
    ) else {
        return doc;
    };
    let cn = col(&[
        "name",
        "nom",
        "libelle",
        "valeur",
        "titre",
        "nom de la valeur",
    ]);
    let cp = col(&[
        "buyingprice",
        "pru",
        "prix de revient",
        "prix de revient unitaire",
        "prix d'achat",
        "prix moyen",
        "cours moyen d'achat",
        "pam",
    ]);
    let cl = col(&["lastprice", "cours", "dernier cours", "cours actuel"]);
    let num = |v: &[String], i: Option<usize>| -> Option<f64> {
        let raw = v.get(i?)?;
        number(
            raw.trim_end_matches(['€', ' '])
                .trim_end_matches("EUR")
                .trim(),
        )
        .or_else(|| parse_amount(raw).map(|c| c as f64 / 100.0))
    };
    for l in content.lines().skip_while(|l| l.trim().is_empty()).skip(1) {
        let v = cells(l);
        let Some(isin) = v.get(ci).map(|s| s.to_uppercase()) else {
            continue;
        };
        if !isin_valid(&isin) {
            if !isin.is_empty() {
                doc.notes.push(format!(
                    "ligne ignorée : « {isin} » n'est pas un code ISIN valide"
                ));
            }
            continue;
        }
        let Some(quantity) = num(&v, Some(cq)).filter(|q| *q > 0.0) else {
            continue;
        };
        doc.positions.push(ParsedLine {
            name: cn.and_then(|i| v.get(i)).cloned().unwrap_or_default(),
            isin,
            quantity,
            unit_cost: num(&v, cp).filter(|p| *p > 0.0),
            price: num(&v, cl).filter(|p| *p > 0.0),
        });
    }
    if !doc.positions.is_empty() {
        doc.kind = DocKind::Positions;
        doc.envelope = envelope_in(file);
    }
    doc
}
