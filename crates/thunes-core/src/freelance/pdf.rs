//! Reading of an issued invoice (PDF from the invoicing tool, scan or photo):
//! number, client, dates, amount excl. tax (HT), VAT, amount incl. tax (TTC). Each value found is
//! returned with the line that supports it, for checking before saving.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::Invoice;
use crate::error::{Error, Result};
use crate::import::pdf_layout::Line;
use crate::import::text::{find_amounts, find_dates, normalize};
use crate::model::Cents;

/// Invoice read, to be checked before saving.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct InvoiceDraft {
    pub invoice: Invoice,
    /// Line each value comes from (key = field name).
    #[serde(default)]
    pub evidence: BTreeMap<String, String>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub ocr: bool,
    /// Main values found (number, date, excl. tax, incl. tax…).
    #[serde(default)]
    pub found: usize,
    /// Franchise en base mention ("TVA non applicable, art. 293 B du CGI").
    #[serde(default)]
    pub vat_exempt_mention: bool,
    /// SIRET numbers printed on the invoice (the issuer's, sometimes the
    /// client's): used to file it under the right activity period.
    #[serde(default)]
    pub sirets: Vec<String>,
}

fn has(t: &str, words: &[&str]) -> bool {
    words.iter().any(|w| t.contains(w))
}

/// Words that indicate the PDF text really is an invoice.
const INVOICE_WORDS: &[&str] = &["facture", "total", "montant", "tva", "ht", "ttc", "client"];

/// Reads an invoice (text PDF, scanned PDF or photo).
pub fn parse(bytes: &[u8]) -> Result<InvoiceDraft> {
    let (lines, ocr) = crate::salary::pdf::read_lines_with(bytes, INVOICE_WORDS, 2)?;
    if lines.is_empty() {
        return Err(Error::Invalid(
            "aucun texte trouvé dans ce fichier : saisis la facture à la main".into(),
        ));
    }
    let mut d = parse_lines(&lines);
    d.ocr = ocr;
    if ocr {
        d.notes.insert(0, "Facture lue par reconnaissance de texte (scan ou photo) : vérifie chaque valeur avec le document.".into());
    }
    if d.found == 0 {
        return Err(Error::Invalid("ce fichier ne ressemble pas à une facture : ni numéro, ni montant hors taxes ou TTC reconnus".into()));
    }
    Ok(d)
}

/// Last amount of a line (the right-hand column of a totals table).
fn last_amount(t: &str) -> Option<Cents> {
    find_amounts(t).last().map(|(_, c)| *c).filter(|c| *c > 0)
}

/// SIRET numbers of a line ("SIRET : 123 456 789 00012"), digits only, valid ones.
fn sirets(raw: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)siret\s*(?:n\s*[°º]\s*)?[:\-]?\s*((?:\d[ \.]?){13}\d)")
            .expect("siret regex")
    });
    re.captures_iter(raw)
        .map(|c| {
            c[1].chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
        })
        .filter(|n| super::siret_is_valid(n))
        .collect()
}

/// Invoice number: "Facture n° 2026-014", "FACTURE F-0042", "N° de facture : 14".
fn invoice_number(raw: &str) -> Option<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)(?:facture|invoice)\s*(?:n\s*[°ºo]\.?|num[ée]ro|no\.?|#)?\s*(?:de\s+facture)?\s*[:\-]?\s*([A-Z0-9][A-Z0-9\-_/\.]{0,30})|(?:n\s*[°º]|num[ée]ro)\s*(?:de\s+)?facture\s*[:\-]?\s*([A-Z0-9][A-Z0-9\-_/\.]{0,30})")
            .expect("invoice number regex")
    });
    for cap in re.captures_iter(raw) {
        let m = cap.get(1).or_else(|| cap.get(2))?;
        let n = m.as_str().trim_end_matches(['.', '-', '/']);
        // A number contains a digit; a date is not one.
        if n.chars().any(|c| c.is_ascii_digit()) && find_dates(n).is_empty() && !n.contains("/20") {
            return Some(n.to_string());
        }
    }
    None
}

/// Reads the lines of an invoice.
pub fn parse_lines(lines: &[Line]) -> InvoiceDraft {
    let mut d = InvoiceDraft::default();
    let ev = |k: &str, l: &str, d: &mut InvoiceDraft| {
        d.evidence
            .insert(k.into(), l.trim().chars().take(140).collect());
    };
    let texts: Vec<String> = lines.iter().map(|l| l.text()).collect();
    let norm: Vec<String> = texts.iter().map(|t| normalize(t)).collect();
    let (mut ht, mut vat, mut ttc): (Option<Cents>, Option<Cents>, Option<Cents>) =
        (None, None, None);
    let mut issued: Option<NaiveDate> = None;
    let mut due: Option<NaiveDate> = None;
    let mut paid: Option<NaiveDate> = None;
    let mut first_date: Option<(NaiveDate, usize)> = None;

    for (i, (raw, t)) in texts.iter().zip(norm.iter()).enumerate() {
        for n in sirets(raw) {
            if !d.sirets.contains(&n) {
                d.sirets.push(n);
            }
        }
        if d.invoice.number.is_empty()
            && let Some(n) = invoice_number(raw)
        {
            d.invoice.number = n;
            ev("number", raw, &mut d);
        }
        if has(
            t,
            &[
                "293 b",
                "293b",
                "tva non applicable",
                "franchise en base",
                "exoneration de tva",
            ],
        ) {
            d.vat_exempt_mention = true;
            ev("vat_cents", raw, &mut d);
        }
        let dates = find_dates(raw);
        if let Some((_, dt)) = dates.first() {
            if first_date.is_none() {
                first_date = Some((*dt, i));
            }
            if has(
                t,
                &[
                    "echeance",
                    "a regler avant",
                    "a payer avant",
                    "date limite",
                    "payable avant",
                    "payable le",
                    "date de paiement prevue",
                    "due date",
                ],
            ) {
                if due.is_none() {
                    due = Some(*dt);
                    ev("due_on", raw, &mut d);
                }
            } else if has(
                t,
                &[
                    "acquitte",
                    "payee le",
                    "paye le",
                    "reglee le",
                    "regle le",
                    "encaisse",
                ],
            ) {
                paid = Some(dates.last().map(|x| x.1).unwrap_or(*dt));
                ev("paid_on", raw, &mut d);
            } else if issued.is_none()
                && has(
                    t,
                    &[
                        "date de facture",
                        "date d'emission",
                        "date de la facture",
                        "date facture",
                        "emise le",
                        "date :",
                        "date",
                        "facture du",
                        "fait le",
                        "le ",
                    ],
                )
                && !has(t, &["livraison", "commande", "naissance", "execution"])
            {
                issued = Some(*dt);
                ev("issued_on", raw, &mut d);
            }
        }
        // Totals: keep the last one seen (the summary is at the bottom).
        let amount = last_amount(raw);
        if let Some(a) = amount {
            let is_ttc = has(
                t,
                &[
                    "ttc",
                    "net a payer",
                    "total a payer",
                    "montant a payer",
                    "reste a payer",
                    "total du",
                    "amount due",
                ],
            );
            let is_ht = has(
                t,
                &[
                    "total ht",
                    "montant ht",
                    "total hors tax",
                    "montant hors tax",
                    "sous-total",
                    "sous total",
                    "total h.t",
                    "base ht",
                    "total net ht",
                ],
            ) || (t.ends_with(" ht") && t.starts_with("total"));
            let is_vat = t.contains("tva")
                && !has(
                    t,
                    &[
                        "n° tva",
                        "no tva",
                        "numero de tva",
                        "tva intra",
                        "intracom",
                        "non applicable",
                        "tva fr",
                        "tva : fr",
                        "tva: fr",
                        "ttc",
                        "hors",
                    ],
                );
            if is_ttc && !is_ht {
                ttc = Some(a);
                ev("ttc", raw, &mut d);
            } else if is_ht {
                ht = Some(a);
                ev("amount_ht_cents", raw, &mut d);
            } else if is_vat {
                vat = Some(a);
                ev("vat_cents", raw, &mut d);
            } else if t.starts_with("total") && ttc.is_none() && ht.is_none() {
                // "Total 1 200,00" without qualification: excl. tax under the franchise, incl. tax otherwise.
                ttc = Some(a);
                ev("ttc", raw, &mut d);
            }
        }
        // Client: line after "Facturé à", "Client", "Destinataire"…
        if d.invoice.client.is_empty()
            && has(
                t,
                &[
                    "facture a",
                    "client :",
                    "client:",
                    "destinataire",
                    "adresse de facturation",
                    "bill to",
                    "a l'attention de",
                ],
            )
        {
            let after = raw
                .split_once(':')
                .map(|(_, r)| r.trim().to_string())
                .filter(|r| r.len() >= 2 && find_amounts(r).is_empty());
            let next = texts
                .get(i + 1)
                .map(|n| n.trim().to_string())
                .filter(|n| n.len() >= 2 && find_amounts(n).is_empty() && find_dates(n).is_empty());
            if let Some(c) = after.or(next) {
                d.invoice.client = c.chars().take(80).collect();
                ev(
                    "client",
                    if raw.contains(':') {
                        raw
                    } else {
                        texts[i + 1].as_str()
                    },
                    &mut d,
                );
            }
        }
    }

    // Cross-checks: HT + VAT = TTC.
    match (ht, vat, ttc) {
        (Some(h), None, Some(t)) if t >= h => vat = Some(t - h),
        (None, Some(v), Some(t)) if t > v => ht = Some(t - v),
        (None, None, Some(t)) if d.vat_exempt_mention => {
            ht = Some(t);
            vat = Some(0);
        }
        (None, None, Some(t)) => {
            ht = Some(t);
            d.notes.push("Seul un total a été trouvé : il est pris comme montant hors taxes. Si la facture comporte de la TVA, corrige le hors taxes et la TVA.".into());
        }
        (Some(_), None, None) if d.vat_exempt_mention => vat = Some(0),
        (Some(h), Some(v), Some(t)) if (h + v - t).abs() > 2 => {
            d.notes.push(format!(
                "Hors taxes + TVA ne font pas le TTC lu ({}) : vérifie les trois montants.",
                crate::salary::euros(t)
            ));
        }
        _ => {}
    }
    if d.vat_exempt_mention {
        vat = Some(0);
    }
    if issued.is_none()
        && let Some((dt, i)) = first_date
    {
        issued = Some(dt);
        ev("issued_on", &texts[i], &mut d);
        d.notes
            .push("Date de facture devinée (première date du document) : vérifie-la.".into());
    }

    d.invoice.amount_ht_cents = ht.unwrap_or(0);
    d.invoice.vat_cents = vat.unwrap_or(0);
    d.invoice.issued_on = issued;
    d.invoice.due_on = due.filter(|x| issued.is_none_or(|i| *x >= i));
    d.invoice.paid_on = paid;
    d.invoice.source = "pdf".into();
    d.found = [
        !d.invoice.number.is_empty(),
        issued.is_some(),
        ht.is_some(),
        ttc.is_some(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if d.invoice.number.is_empty() {
        d.notes.push("Numéro de facture non trouvé.".into());
    }
    if ht.is_none() {
        d.notes
            .push("Montant hors taxes non trouvé : saisis-le.".into());
    }
    if d.invoice.client.is_empty() {
        d.notes.push(
            "Client non trouvé : indique-le pour retrouver le paiement dans tes opérations.".into(),
        );
    }
    d
}

#[cfg(test)]
pub(crate) fn lines_for_tests(text: &str) -> Vec<Line> {
    crate::salary::pdf::lines_from_text(text)
}
