//! Reading the transactions of a PDF bank account statement.
//!
//! Method, with no bank-specific template:
//! 1. we locate the table header ("Débit" / "Crédit", sometimes "Solde");
//! 2. a transaction line starts with a date (dd/mm or dd/mm/yyyy) and
//!    ends with one or two amounts; the direction is read from the amount's column;
//! 3. the following lines without a date or amount complete the label;
//! 4. a statement may cover several accounts (La Banque Postale): we
//!    split it at each "ancien solde";
//! 5. when the direction could not be read (no header), it is guessed from the
//!    label, then corrected if that makes it land on the closing balance.

use chrono::{Datelike, NaiveDate};

use super::ParsedOp;
use super::pdf_layout::{Cell, Line};
use super::text::{normalize, parse_amount};
use crate::model::Cents;

/// Columns located in the table header.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Columns {
    pub debit: Option<(f64, f64)>,
    pub credit: Option<(f64, f64)>,
    /// Running balance column, to ignore.
    pub balance: Option<(f64, f64)>,
}

impl Columns {
    fn usable(&self) -> bool {
        self.debit.is_some() && self.credit.is_some()
    }
}

/// Transaction read, with what we know about the reliability of its direction.
#[derive(Debug, Clone, PartialEq)]
pub struct RawOp {
    pub op: ParsedOp,
    /// The direction was guessed from the label (no readable column).
    pub sign_guessed: bool,
    /// Index of the starting line in the statement.
    pub line: usize,
}

fn header_columns(line: &Line) -> Option<Columns> {
    let mut cols = Columns::default();
    for c in &line.cells {
        let n = normalize(&c.text);
        let n = n.trim_matches(|ch: char| !ch.is_alphanumeric());
        let range = Some((c.x0, c.x1));
        if n.starts_with("debit")
            || n == "sommes au debit"
            || n == "montant debit"
            || n.ends_with(" debit")
        {
            cols.debit = range;
        } else if n.starts_with("credit")
            || n == "sommes au credit"
            || n == "montant credit"
            || n.ends_with(" credit")
        {
            cols.credit = range;
        } else if n == "solde" || n.starts_with("solde (") || n == "solde en euros" {
            cols.balance = range;
        }
    }
    cols.usable().then_some(cols)
}

/// Date at the start of a cell: "01/10", "01/10/2026", "01.10.26".
fn leading_date(text: &str) -> Option<(u32, u32, Option<i32>, usize)> {
    let re = date_re();
    let m = re.captures(text)?;
    let day: u32 = m[1].parse().ok()?;
    let month: u32 = m[2].parse().ok()?;
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
        return None;
    }
    let year = m
        .get(3)
        .and_then(|y| y.as_str().parse::<i32>().ok())
        .map(|y| if y < 100 { 2000 + y } else { y });
    Some((day, month, year, m.get(0).map_or(0, |x| x.end())))
}

fn date_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"^(\d{1,2})[/.](\d{1,2})(?:[/.](\d{4}|\d{2}))?(?:\s|$)")
            .expect("date regex")
    })
}

fn amount_cell_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"^[-+−]?\s?\d{1,3}(?:[ \u{a0}\u{202f}.]?\d{3})*,\d{2}\s?(?:€|eur|EUR)?\s?[-+]?$",
        )
        .expect("amount regex")
    })
}

/// Amount if the cell is only an amount.
fn cell_amount(c: &Cell) -> Option<Cents> {
    let t = c.text.trim();
    amount_cell_re()
        .is_match(t)
        .then(|| parse_amount(&t.replace('−', "-")))
        .flatten()
}

/// An amount in a label cell, stuck at the end ("CB CARREFOUR 12,50").
fn trailing_amount(text: &str) -> Option<(String, Cents)> {
    let (head, last) = text.rsplit_once(' ')?;
    let c = Cell {
        text: last.to_owned(),
        x0: 0.0,
        x1: 0.0,
    };
    // "1 234,56": the thousands separator is also a space.
    if let Some((h2, thousands)) = head.rsplit_once(' ')
        && thousands.len() <= 3
        && thousands.chars().all(|ch| ch.is_ascii_digit())
        && !h2.is_empty()
        && let Some(v) = cell_amount(&Cell {
            text: format!("{thousands} {last}"),
            x0: 0.0,
            x1: 0.0,
        })
        && last.len() == 6
    {
        return Some((h2.trim().to_owned(), v));
    }
    cell_amount(&c).map(|v| (head.trim().to_owned(), v))
}

/// Lines not to take as transactions or as label continuations:
/// balances, totals, page carry-overs, footers.
fn is_summary(n: &str) -> bool {
    const START: [&str; 11] = [
        "solde",
        "total",
        "sous-total",
        "sous total",
        "report",
        "a reporter",
        "nouveau solde",
        "ancien solde",
        "montant net",
        "page ",
        "suite au verso",
    ];
    const ANYWHERE: [&str; 6] = [
        "solde au",
        "solde precedent",
        "solde crediteur",
        "solde debiteur",
        "total des",
        "a reporter",
    ];
    START.iter().any(|k| n.starts_with(k)) || ANYWHERE.iter().any(|k| n.contains(k))
}

/// Labels that announce a credit when the statement doesn't let us read the column.
const CREDIT_WORDS: [&str; 16] = [
    "vir recu",
    "virement recu",
    "vir sepa recu",
    "vir inst recu",
    "virement de",
    "vir de ",
    "remise",
    "avoir",
    "remboursement",
    "rembt",
    "salaire",
    "interets",
    "prime",
    "versement especes",
    "depot",
    "credit ",
];

fn guess_credit(label: &str) -> bool {
    let n = format!("{} ", normalize(label));
    CREDIT_WORDS
        .iter()
        .any(|w| n.starts_with(w) || n.contains(&format!(" {w}")))
}

/// Year of a date without a year: that of the end of the period, or the previous one
/// if the date would fall after it (statement from December to January).
fn resolve_date(
    day: u32,
    month: u32,
    year: Option<i32>,
    end: Option<NaiveDate>,
) -> Option<NaiveDate> {
    let end = end.unwrap_or_else(|| chrono::Local::now().date_naive());
    let y = year.unwrap_or(end.year());
    let d = NaiveDate::from_ymd_opt(y, month, day)?;
    if year.is_none() && d > end + chrono::Days::new(20) {
        return NaiveDate::from_ymd_opt(y - 1, month, day);
    }
    Some(d)
}

/// Extracts the transactions from the lines `lines[range]`.
///
/// `cols`: columns already known (header read on a previous page);
/// `end`: end of the statement period, to complete the year.
pub fn extract(
    lines: &[Line],
    end: Option<NaiveDate>,
    mut cols: Option<Columns>,
) -> (Vec<RawOp>, Option<Columns>) {
    let mut ops: Vec<RawOp> = Vec::new();
    // Label being completed: (transaction index, page, y of the last line, x of the label, lines added)
    let mut open: Option<(usize, u32, f64, f64, usize)> = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some(c) = header_columns(line) {
            cols = Some(c);
            open = None;
            continue;
        }
        let first = &line.cells[0];
        let n_line = normalize(&line.text());
        let Some((day, month, year, date_len)) = leading_date(&first.text) else {
            // Continuation of the previous transaction's label?
            if let Some((idx, page, y, x, added)) = open.as_mut() {
                let close = line.page == *page
                    && line.y - *y < line.size * 2.2
                    && line.x0() >= *x - line.size;
                let has_amount = line.cells.iter().any(|c| cell_amount(c).is_some());
                if close && !has_amount && *added < 6 && !is_summary(&n_line) {
                    let extra = line.text().split_whitespace().collect::<Vec<_>>().join(" ");
                    ops[*idx].op.label = format!("{} {extra}", ops[*idx].op.label)
                        .chars()
                        .take(300)
                        .collect();
                    *y = line.y;
                    *added += 1;
                    continue;
                }
            }
            open = None;
            continue;
        };
        open = None;
        // Remaining cells: the end of the first cell (after the date), then the others.
        let mut rest: Vec<Cell> = Vec::new();
        let tail = first.text[date_len..].trim();
        if !tail.is_empty() {
            rest.push(Cell {
                text: tail.to_owned(),
                x0: first.x0,
                x1: first.x1,
            });
        }
        rest.extend(line.cells[1..].iter().cloned());
        // Amounts: trailing cells that are only amounts.
        let mut amounts: Vec<(Cell, Cents)> = Vec::new();
        while let Some(last) = rest.last() {
            match cell_amount(last) {
                Some(v) => {
                    amounts.insert(0, (last.clone(), v));
                    rest.pop();
                }
                None => break,
            }
        }
        if amounts.is_empty()
            && let Some(last) = rest.pop()
        {
            match trailing_amount(&last.text) {
                Some((head, v)) => {
                    amounts.push((
                        Cell {
                            text: String::new(),
                            x0: last.x1 - 1.0,
                            x1: last.x1,
                        },
                        v,
                    ));
                    if !head.is_empty() {
                        rest.push(Cell { text: head, ..last });
                    }
                }
                None => rest.push(last),
            }
        }
        // Label: without the value date, if any.
        let label_cells: Vec<&Cell> = rest
            .iter()
            .filter(|c| leading_date(&c.text).is_none_or(|(_, _, _, l)| l < c.text.trim().len()))
            .collect();
        let label = label_cells
            .iter()
            .map(|c| {
                // "02/10 PRLV EDF": value date at the start of the label
                match leading_date(&c.text) {
                    Some((_, _, _, l))
                        if label_cells.len() == 1
                            && c.text[l..].trim().len() > 2
                            && c.x0 > first.x0 + 1.0 =>
                    {
                        c.text[l..].trim().to_owned()
                    }
                    _ => c.text.clone(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        if amounts.is_empty() || label.is_empty() || is_summary(&normalize(&label)) {
            continue;
        }
        let Some(date) = resolve_date(day, month, year, end) else {
            continue;
        };

        // Choice of the amount and its direction.
        let (cents, guessed) = match &cols {
            Some(c) => {
                let center = |(a, b): (f64, f64)| (a + b) / 2.0;
                let (cd, cc) = (
                    center(c.debit.expect("usable")),
                    center(c.credit.expect("usable")),
                );
                let spread = (cc - cd).abs().max(line.size * 4.0);
                let mut best: Option<(f64, Cents)> = None;
                for (cell, v) in &amounts {
                    let x = cell.center();
                    let (dd, dc) = ((x - cd).abs(), (x - cc).abs());
                    if let Some(bal) = c.balance
                        && (x - center(bal)).abs() < dd.min(dc)
                    {
                        continue; // running balance
                    }
                    let score = dd.min(dc);
                    if score > spread {
                        continue; // far from both columns
                    }
                    let signed = if dd <= dc { -v.abs() } else { v.abs() };
                    if best.is_none_or(|(s, _)| score < s) {
                        best = Some((score, signed));
                    }
                }
                match best {
                    Some((_, v)) => (v, false),
                    None => {
                        let v = amounts[0].1;
                        (
                            if v < 0 || !guess_credit(&label) {
                                -v.abs()
                            } else {
                                v.abs()
                            },
                            true,
                        )
                    }
                }
            }
            None => {
                // Without columns: a signed amount is authoritative, otherwise we guess.
                let (cell, v) = &amounts[0];
                if cell.text.contains(['-', '−', '+']) {
                    (*v, false)
                } else {
                    (
                        if guess_credit(&label) {
                            v.abs()
                        } else {
                            -v.abs()
                        },
                        true,
                    )
                }
            }
        };
        if cents == 0 {
            continue;
        }
        ops.push(RawOp {
            op: ParsedOp {
                date,
                label,
                amount_cents: cents,
            },
            sign_guessed: guessed,
            line: i,
        });
        open = Some((
            ops.len() - 1,
            line.page,
            line.y,
            label_cells.first().map_or(first.x0, |c| c.x0),
            0,
        ));
    }
    (ops, cols)
}

/// Corrects the direction of guessed transactions to land on the stated
/// balance (and on the debit / credit totals when the statement gives them).
/// Returns the number of corrected transactions, or `None` if there is no solution.
pub fn fix_guessed_signs(
    ops: &mut [RawOp],
    opening: Cents,
    closing: Cents,
    totals: Option<(Cents, Cents)>,
) -> Option<usize> {
    let sum: Cents = ops.iter().map(|o| o.op.amount_cents).sum();
    let delta = closing - opening - sum;
    if delta == 0 {
        return Some(0);
    }
    let guessed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.sign_guessed)
        .map(|(i, _)| i)
        .collect();
    if guessed.is_empty() || guessed.len() > 20 {
        return None;
    }
    let mut found: Option<u32> = None;
    for mask in 1u32..(1 << guessed.len()) {
        let change: Cents = guessed
            .iter()
            .enumerate()
            .filter(|(b, _)| mask & (1 << b) != 0)
            .map(|(_, &i)| -2 * ops[i].op.amount_cents)
            .sum();
        if change != delta {
            continue;
        }
        if let Some((debits, credits)) = totals {
            let flipped = |i: usize, b: usize| {
                if mask & (1 << b) != 0 {
                    -ops[i].op.amount_cents
                } else {
                    ops[i].op.amount_cents
                }
            };
            let mut all: Vec<Cents> = ops.iter().map(|o| o.op.amount_cents).collect();
            for (b, &i) in guessed.iter().enumerate() {
                all[i] = flipped(i, b);
            }
            let d: Cents = all.iter().filter(|v| **v < 0).map(|v| -v).sum();
            let c: Cents = all.iter().filter(|v| **v > 0).sum();
            if d != debits || c != credits {
                continue;
            }
        }
        // Prefer the solution that changes the fewest directions.
        if found.is_none_or(|f| mask.count_ones() < f.count_ones()) {
            found = Some(mask);
        }
    }
    let mask = found?;
    for (b, &i) in guessed.iter().enumerate() {
        if mask & (1 << b) != 0 {
            ops[i].op.amount_cents = -ops[i].op.amount_cents;
        }
    }
    Some(mask.count_ones() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str, x0: f64) -> Cell {
        Cell {
            text: text.into(),
            x0,
            x1: x0 + text.len() as f64 * 5.0,
        }
    }

    fn line(y: f64, cells: Vec<Cell>) -> Line {
        Line {
            page: 1,
            y,
            size: 10.0,
            cells,
        }
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn reads_columns_and_continuations() {
        // Debit right-aligned at 400-430, credit at 470-505; amounts right-aligned.
        let lines = vec![
            line(
                90.0,
                vec![
                    cell("Date", 40.0),
                    cell("Libellé", 100.0),
                    cell("Débit", 405.0),
                    cell("Crédit", 475.0),
                ],
            ),
            line(
                100.0,
                vec![
                    cell("01/10", 40.0),
                    cell("PRLV SEPA EDF", 100.0),
                    cell("45,00", 405.0),
                ],
            ),
            line(110.0, vec![cell("REF 123 ECH 01/10", 100.0)]),
            line(
                120.0,
                vec![
                    cell("03/10", 40.0),
                    cell("VIR SALAIRE ACME", 100.0),
                    cell("2 500,00", 465.0),
                ],
            ),
            line(
                130.0,
                vec![
                    cell("Total des opérations", 100.0),
                    cell("45,00", 405.0),
                    cell("2 500,00", 465.0),
                ],
            ),
            line(
                140.0,
                vec![
                    cell("28/09", 40.0),
                    cell("CB CAFE", 100.0),
                    cell("3,20", 410.0),
                ],
            ),
        ];
        let (ops, cols) = extract(&lines, Some(d("2026-10-31")), None);
        assert!(cols.is_some());
        assert_eq!(ops.len(), 3);
        assert_eq!(
            ops[0].op,
            ParsedOp {
                date: d("2026-10-01"),
                label: "PRLV SEPA EDF REF 123 ECH 01/10".into(),
                amount_cents: -4500
            }
        );
        assert_eq!(ops[1].op.amount_cents, 250000);
        assert!(!ops[1].sign_guessed);
        assert_eq!(ops[2].op.date, d("2026-09-28"));
    }

    #[test]
    fn year_rolls_back_in_january_statements() {
        assert_eq!(
            resolve_date(28, 12, None, Some(d("2027-01-31"))),
            Some(d("2026-12-28"))
        );
        assert_eq!(
            resolve_date(2, 1, None, Some(d("2027-01-31"))),
            Some(d("2027-01-02"))
        );
        assert_eq!(
            resolve_date(2, 1, Some(2025), Some(d("2027-01-31"))),
            Some(d("2025-01-02"))
        );
    }

    #[test]
    fn value_date_and_balance_column_are_ignored() {
        let lines = vec![
            line(
                90.0,
                vec![
                    cell("Date", 40.0),
                    cell("Opération", 100.0),
                    cell("Valeur", 300.0),
                    cell("Débit", 380.0),
                    cell("Crédit", 450.0),
                    cell("Solde", 520.0),
                ],
            ),
            line(
                100.0,
                vec![
                    cell("01/10/2026", 40.0),
                    cell("CB BOULANGERIE", 100.0),
                    cell("02/10/2026", 300.0),
                    cell("4,10", 385.0),
                    cell("995,90", 520.0),
                ],
            ),
        ];
        let (ops, _) = extract(&lines, None, None);
        assert_eq!(ops.len(), 1);
        assert_eq!(
            ops[0].op,
            ParsedOp {
                date: d("2026-10-01"),
                label: "CB BOULANGERIE".into(),
                amount_cents: -410
            }
        );
    }

    #[test]
    fn guesses_then_fixes_signs() {
        let lines = vec![
            line(100.0, vec![cell("01/10 CB CARREFOUR 12,50", 40.0)]),
            line(110.0, vec![cell("02/10 VIREMENT DE M DUPONT 100,00", 40.0)]),
            line(120.0, vec![cell("03/10 CHQ 1234567 30,00", 40.0)]),
            line(130.0, vec![cell("04/10 RETOUR ACHAT 1 250,00", 40.0)]),
        ];
        let (mut ops, cols) = extract(&lines, Some(d("2026-10-31")), None);
        assert!(cols.is_none());
        assert_eq!(
            ops.iter().map(|o| o.op.amount_cents).collect::<Vec<_>>(),
            [-1250, 10000, -3000, -125000]
        );
        assert_eq!(ops[1].op.label, "VIREMENT DE M DUPONT");
        // The statement states 1 000,00 → 2 307,50: the "retour achat" is a credit.
        assert_eq!(fix_guessed_signs(&mut ops, 100000, 230750, None), Some(1));
        assert_eq!(ops[3].op.amount_cents, 125000);
        assert_eq!(fix_guessed_signs(&mut ops, 0, 1, None), None);
    }
}
