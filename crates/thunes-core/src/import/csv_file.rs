//! Fichiers CSV : exports BoursoBank et La Banque Postale, et tout CSV dont
//! on reconnaît les colonnes (date, libellé, montant ou débit/crédit, solde).

use std::collections::BTreeMap;

use chrono::NaiveDate;

use super::text::{normalize, parse_amount, parse_date};
use super::{BalanceKind, Parsed, ParsedOp, StatedBalance, StatedInvested, guess_institution};
use crate::error::{Error, Result};

#[derive(Default, Debug)]
struct Columns {
    date: Option<usize>,
    label: Vec<usize>,
    amount: Option<usize>,
    debit: Option<usize>,
    credit: Option<usize>,
    balance: Option<usize>,
    invested: Option<usize>,
    account_num: Option<usize>,
    account_label: Option<usize>,
}

fn detect_columns(header: &[String]) -> Columns {
    let mut c = Columns::default();
    for (i, raw) in header.iter().enumerate() {
        let h = normalize(raw).replace([' ', '\'', '.', '(', ')'], "");
        let is = |keys: &[&str]| keys.iter().any(|k| h.contains(k));
        if h.starts_with("date") || h == "jour" {
            // date d'opération de préférence à la date de valeur
            let value_date = h.contains("val") && !h.contains("valor");
            match c.date {
                None => c.date = Some(i),
                Some(_) if !value_date && h.contains("op") => c.date = Some(i),
                _ => {}
            }
        } else if is(&["accountnum", "numerocompte", "numcompte", "iban"]) {
            c.account_num = Some(i);
        } else if is(&["accountlabel", "intitulecompte", "nomcompte"]) {
            c.account_label = Some(i);
        } else if is(&["solde", "balance", "valorisation", "valeur", "encours"]) {
            c.balance = Some(i);
        } else if is(&["verse", "versement", "investi", "invested"]) {
            c.invested = Some(i);
        } else if is(&["debit"]) {
            c.debit = Some(i);
        } else if is(&["credit"]) {
            c.credit = Some(i);
        } else if is(&["montant", "amount", "somme"]) {
            c.amount = Some(i);
        } else if is(&["libelle", "label", "description", "intitule", "nature", "detail", "memo", "commentaire", "comment"]) {
            // libellé principal d'abord ; les commentaires complètent
            c.label.push(i);
        }
    }
    c
}

fn looks_like_header(row: &[String]) -> bool {
    let c = detect_columns(row);
    c.date.is_some() && (c.amount.is_some() || c.debit.is_some() || c.credit.is_some() || c.balance.is_some())
}

fn detect_delimiter(content: &str) -> u8 {
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).take(40).collect();
    let mut best = (b';', 0usize);
    for d in *b";\t,|" {
        // nombre de lignes qui ont au moins 2 séparateurs
        let score = lines.iter().filter(|l| l.bytes().filter(|&b| b == d).count() >= 2).count();
        if score > best.1 {
            best = (d, score);
        }
    }
    best.0
}

pub fn parse(content: &str) -> Result<Parsed> {
    let delimiter = detect_delimiter(content);
    let rows: Vec<Vec<String>> = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(content.as_bytes())
        .records()
        .filter_map(|r| r.ok())
        .map(|r| r.iter().map(|s| s.trim().to_owned()).collect())
        .collect();

    let header_at = rows
        .iter()
        .take(40)
        .position(|r| looks_like_header(r))
        .ok_or_else(|| Error::Invalid("CSV : impossible de trouver la ligne d'en-tête (colonnes date et montant ou solde)".into()))?;
    let header = &rows[header_at];
    let cols = detect_columns(header);
    let normalized_all = normalize(content.get(..content.len().min(4000)).unwrap_or(content));

    let mut p = Parsed { format: "CSV".into(), ..Default::default() };
    let header_norm: Vec<String> = header.iter().map(|h| normalize(h)).collect();
    if header_norm.iter().any(|h| h == "accountbalance" || h == "dateop") {
        p.format = "CSV BoursoBank".into();
        p.institution = Some("BoursoBank".into());
    } else if normalized_all.contains("compte tenu en") || normalized_all.contains("banque postale") {
        p.format = "CSV La Banque Postale".into();
        p.institution = Some("La Banque Postale".into());
    } else {
        p.institution = guess_institution(&normalized_all);
    }

    // ---- préambule (La Banque Postale) : « Numéro Compte ; 0123… », « Solde (EUROS) ; 1 234,56 », « Date ; … »
    let mut preamble_balance = None;
    let mut preamble_date = None;
    for row in &rows[..header_at] {
        let Some(key) = row.first().map(|k| normalize(k)) else { continue };
        let value = row.iter().skip(1).find(|v| !v.is_empty()).cloned().unwrap_or_default();
        if key.contains("solde") {
            preamble_balance = parse_amount(&value).map(|c| (c, row.join(" ; ")));
            if let Some(d) = row.iter().find_map(|v| parse_date(v)) {
                preamble_date = Some(d);
            }
        } else if (key.contains("compte") && (key.contains("numero") || key.contains("n°")))
            || (key.starts_with("type") && p.account_hint.is_none())
        {
            p.account_hint = Some(value.clone());
        } else if key.starts_with("date") {
            preamble_date = preamble_date.or_else(|| parse_date(&value));
        }
    }

    // ---- lignes
    let mut skipped = 0;
    let mut row_balances: Vec<(NaiveDate, i64, String)> = Vec::new();
    let mut account_balance_col: BTreeMap<i64, usize> = BTreeMap::new();
    fn get(row: &[String], i: Option<usize>) -> &str {
        i.and_then(|i| row.get(i)).map(String::as_str).unwrap_or("")
    }
    let valuation_series = cols.amount.is_none() && cols.debit.is_none() && cols.credit.is_none();

    for row in &rows[header_at + 1..] {
        if row.iter().all(|c| c.is_empty()) {
            continue;
        }
        let Some(date) = parse_date(get(row, cols.date)) else {
            skipped += 1;
            continue;
        };
        if p.account_hint.is_none() {
            let hint = [get(row, cols.account_label), get(row, cols.account_num)]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if !hint.is_empty() {
                p.account_hint = Some(hint);
            }
        }
        let balance = parse_amount(get(row, cols.balance));
        if valuation_series {
            let Some(value) = balance else {
                skipped += 1;
                continue;
            };
            p.balances.push(StatedBalance {
                date,
                value_cents: value,
                kind: BalanceKind::Closing,
                evidence: row.join(" ; "),
                date_guessed: false,
            });
            if let Some(inv) = parse_amount(get(row, cols.invested)) {
                p.invested.push(StatedInvested { date, cents: inv, evidence: row.join(" ; ") });
            }
            continue;
        }
        let amount = match (cols.amount, parse_amount(get(row, cols.debit)), parse_amount(get(row, cols.credit))) {
            (Some(_), _, _) => parse_amount(get(row, cols.amount)),
            (None, d, c) if d.is_some() || c.is_some() => Some(c.unwrap_or(0).abs() - d.unwrap_or(0).abs()),
            _ => None,
        };
        let Some(amount) = amount else {
            skipped += 1;
            continue;
        };
        let label = cols
            .label
            .iter()
            .map(|&i| get(row, Some(i)))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        p.operations.push(ParsedOp { date, label, amount_cents: amount });
        if let Some(b) = balance {
            *account_balance_col.entry(b).or_default() += 1;
            row_balances.push((date, b, row.join(" ; ")));
        }
    }
    if skipped > 0 {
        p.notes.push(format!("{skipped} ligne(s) ignorée(s) : date ou montant illisible."));
    }

    // ---- soldes
    let last_op = p.operations.iter().map(|o| o.date).max();
    if account_balance_col.len() == 1 && row_balances.len() > 1 {
        // BoursoBank : la même valeur sur chaque ligne = solde du compte au moment de l'export.
        let (date, value, evidence) = row_balances[0].clone();
        let date = last_op.unwrap_or(date);
        p.balances.push(StatedBalance { date, value_cents: value, kind: BalanceKind::Closing, evidence, date_guessed: true });
        p.notes.push(
            "Le solde de ce fichier est celui du jour de l'export. Il est rattaché à la dernière opération : \
             si ta période s'arrête avant aujourd'hui, corrige le solde de fin ci-dessous."
                .into(),
        );
    } else if !row_balances.is_empty() {
        // Solde courant ligne à ligne : on garde le solde de fin de chaque journée.
        let chronological = row_balances.first().map(|r| r.0) <= row_balances.last().map(|r| r.0);
        let mut by_day: BTreeMap<NaiveDate, (i64, String)> = BTreeMap::new();
        let iter: Box<dyn Iterator<Item = &(NaiveDate, i64, String)>> =
            if chronological { Box::new(row_balances.iter()) } else { Box::new(row_balances.iter().rev()) };
        for (d, v, e) in iter {
            by_day.insert(*d, (*v, e.clone()));
        }
        for (date, (value, evidence)) in by_day {
            p.balances.push(StatedBalance { date, value_cents: value, kind: BalanceKind::Closing, evidence, date_guessed: false });
        }
    } else if let Some((value, evidence)) = preamble_balance {
        let (date, guessed) = match preamble_date {
            Some(d) => (d, false),
            None => (last_op.unwrap_or_else(|| chrono::Local::now().date_naive()), true),
        };
        p.balances.push(StatedBalance { date, value_cents: value, kind: BalanceKind::Closing, evidence, date_guessed: guessed });
        if guessed {
            p.notes.push("Le solde indiqué en tête de fichier n'a pas de date : il est rattaché à la dernière opération.".into());
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn boursobank() {
        let csv = "dateOp;dateVal;label;category;categoryParent;supplierFound;amount;comment;accountNum;accountLabel;accountbalance\n\
            2026-11-28;2026-11-28;\"CARTE 27/11/26 MONOP\";\"Alimentation\";\"Vie quotidienne\";\"monoprix\";-23,40;;00040123456;BoursoBank;1 520,10\n\
            2026-11-25;2026-11-25;\"VIR SALAIRE\";\"Salaires\";\"Revenus\";\"\";2 500,00;;00040123456;BoursoBank;1 520,10\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.format, "CSV BoursoBank");
        assert_eq!(p.operations.len(), 2);
        assert_eq!(p.operations[0].amount_cents, -2340);
        assert_eq!(p.operations[0].label, "CARTE 27/11/26 MONOP");
        assert_eq!(p.account_hint.as_deref(), Some("BoursoBank 00040123456"));
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 152010);
        assert_eq!(p.balances[0].date, d("2026-11-28"));
        assert!(p.balances[0].date_guessed);
    }

    #[test]
    fn banque_postale_latin1_preamble() {
        let raw = b"Num\xe9ro Compte   ;0123456X020\r\nType   ;CCP\r\nCompte tenu en   ;euros\r\nDate   ;03/12/2026\r\nSolde (EUROS)   ;1 234,56\r\n\r\nDate;Libell\xe9;Montant(EUROS)\r\n02/12/2026;\"PRLV SEPA EDF\";-45,00\r\n01/12/2026;\"VIREMENT DE M. X\";100,00\r\n";
        let p = parse(&super::super::text::decode(raw)).unwrap();
        assert_eq!(p.format, "CSV La Banque Postale");
        assert_eq!(p.account_hint.as_deref(), Some("0123456X020"));
        assert_eq!(p.operations.len(), 2);
        assert_eq!(p.operations[1].amount_cents, 10000);
        assert_eq!(p.balances[0].value_cents, 123456);
        assert_eq!(p.balances[0].date, d("2026-12-03"));
        assert!(!p.balances[0].date_guessed);
    }

    #[test]
    fn debit_credit_and_running_balance() {
        let csv = "Date,Libellé,Débit,Crédit,Solde\n01/10/2026,A,10.00,,990.00\n02/10/2026,B,,20.00,1010.00\n02/10/2026,C,5.00,,1005.00\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.operations.iter().map(|o| o.amount_cents).collect::<Vec<_>>(), vec![-1000, 2000, -500]);
        assert_eq!(p.balances.len(), 2);
        assert_eq!(p.balances[1].value_cents, 100500);
    }

    #[test]
    fn valuation_series() {
        let csv = "date;valeur;versements\n31/10/2026;10 500,00;10 000,00\n30/11/2026;10 700,00;10 200,00\n";
        let p = parse(csv).unwrap();
        assert!(p.operations.is_empty());
        assert_eq!(p.balances.len(), 2);
        assert_eq!(p.invested[1].cents, 1020000);
    }

    #[test]
    fn no_header() {
        assert!(parse("bonjour\nau revoir\n").is_err());
    }
}
