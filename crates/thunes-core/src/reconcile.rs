//! Monthly bank reconciliation: compare, month by month, the bank statement
//! with the transactions Thunes knows about.
//!
//! As in personal-finance software (Quicken, YNAB…), we start from the
//! statement's opening balance, tick the transactions that appear on it, and
//! the sum must land on the statement's closing balance. When it does, the
//! month is validated: it is then locked (a statement containing its
//! transactions can no longer be removed) and any transaction that later
//! arrives in that month flags it "to review".
//!
//! Transactions present in Thunes but missing from the statement (deferred
//! debit, transaction booked the next day) stay unticked: they are carried
//! over to the following month, where they get ticked in turn.
//!
//! Pure module: computed balances come from [`crate::history`] (a single
//! source for the balance series), the entered state is kept in the vault by the store.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::history::{Op, Point};
use crate::model::{Cents, Valuation};

/// What the user entered for one month of an account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthState {
    /// Statement opening balance, if the user corrected it.
    #[serde(default)]
    pub opening_cents: Option<Cents>,
    /// Statement closing balance.
    #[serde(default)]
    pub closing_cents: Option<Cents>,
    /// Statement end date (end of month if absent).
    #[serde(default)]
    pub statement_date: Option<NaiveDate>,
    /// Ticked transactions; absent = Thunes' suggestion (all those in the period).
    #[serde(default)]
    pub pointed: Option<Vec<i64>>,
    /// Validation day: the month is reconciled and locked.
    #[serde(default)]
    pub validated_on: Option<NaiveDate>,
    /// Transactions known at validation: a newcomer makes the month "to review".
    #[serde(default)]
    pub seen: Vec<i64>,
}

/// Reconciliation state of an account: one `MonthState` per month (YYYY-MM).
pub type AccountState = BTreeMap<String, MonthState>;

/// Where a month stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Nothing started.
    #[serde(rename = "a_rapprocher")]
    ToReconcile,
    /// Started (balance entered or transactions ticked), not yet validated.
    #[serde(rename = "en_cours")]
    InProgress,
    /// Validated and still consistent with the transactions.
    #[serde(rename = "rapproche")]
    Reconciled,
    /// Validated, but a transaction has arrived or disappeared since.
    #[serde(rename = "a_revoir")]
    ToReview,
}

/// Where the opening balance used comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningFrom {
    /// Entered by the user (read from the statement).
    #[serde(rename = "saisi")]
    Entered,
    /// Closing balance of the previous month's statement, already reconciled.
    #[serde(rename = "mois_precedent")]
    PreviousMonth,
    /// Balance computed by Thunes on the day before the month.
    Thunes,
}

/// Where the closing balance used comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosingFrom {
    #[serde(rename = "saisi")]
    Entered,
    /// Balance read from an imported statement.
    #[serde(rename = "releve")]
    Statement,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
    pub pointed: bool,
    /// Transaction from a previous month, missing from its statement.
    pub carried: bool,
    /// Dated after the statement end (will probably appear on the next one).
    pub after_end: bool,
}

/// Plain-language explanation of the gap.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hint {
    pub text: String,
    /// Transaction to tick or untick to resolve the gap.
    pub op_id: Option<i64>,
    /// What the suggested button does: "point" or "unpoint".
    pub action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthView {
    /// YYYY-MM.
    pub month: String,
    pub start: NaiveDate,
    /// Statement end (end of month by default).
    pub end: NaiveDate,
    pub month_end: NaiveDate,
    pub status: Status,
    pub validated_on: Option<NaiveDate>,
    pub opening_cents: Option<Cents>,
    pub opening_from: Option<OpeningFrom>,
    /// Balance computed by Thunes on the day before the month (for comparison).
    pub thunes_opening_cents: Option<Cents>,
    pub closing_cents: Option<Cents>,
    pub closing_from: Option<ClosingFrom>,
    /// Balance computed by Thunes at the statement end (for comparison, "Yes, it's the same").
    pub thunes_closing_cents: Option<Cents>,
    pub lines: Vec<Line>,
    pub pointed_cents: Cents,
    pub unpointed_cents: Cents,
    /// Expected closing balance: opening + ticked transactions.
    pub expected_cents: Option<Cents>,
    /// Statement balance − expected balance; 0 = the month can be validated.
    pub gap_cents: Option<Cents>,
    pub hints: Vec<Hint>,
    /// Why a validated month is "to review".
    pub changes: Vec<String>,
    pub can_validate: bool,
    /// Previous month not reconciled although the account is tracked: the
    /// opening balance then comes from Thunes' computation.
    pub previous_pending: Option<String>,
}

/// State of each month, for the "Solde mois par mois" (month-by-month balance) list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthStatus {
    pub month: String,
    pub status: Status,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Overview {
    /// Months that have transactions, most recent first.
    pub months: Vec<MonthStatus>,
    /// At least one validated month: the account is tracked (reminders).
    pub followed: bool,
    /// Next month to reconcile (the one after the last validated, if it has transactions or is over).
    pub next: Option<String>,
    /// Validated months that became "to review".
    pub to_review: Vec<String>,
}

/// Tracked account with a pending month ("À faire" to-do reminders).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReconcileDue {
    pub account_id: i64,
    pub account_name: String,
    /// Next finished month to reconcile.
    pub next: Option<String>,
    /// Other finished months overdue after `next`.
    pub late: usize,
    /// Validated months that became "to review".
    pub to_review: Vec<String>,
}

/// "2026-11" → 1 November 2026.
pub fn month_start(month: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()
}

pub fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

pub fn last_day(start: NaiveDate) -> NaiveDate {
    start
        .checked_add_months(Months::new(1))
        .map(|n| n - Days::new(1))
        .unwrap_or(start)
}

fn next_month(month: &str) -> Option<String> {
    month_start(month)
        .and_then(|s| s.checked_add_months(Months::new(1)))
        .map(month_key)
}

/// Balance computed by Thunes at the end of a day (last point of the balance series).
pub fn balance_at(points: &[Point], d: NaiveDate) -> Option<Cents> {
    let i = points.partition_point(|p| p.date <= d);
    (i > 0).then(|| points[i - 1].value_cents)
}

/// Transactions ticked in the validated months before `month`.
fn pointed_before(state: &AccountState, month: &str) -> HashSet<i64> {
    state
        .iter()
        .filter(|(m, s)| m.as_str() < month && s.validated_on.is_some())
        .flat_map(|(_, s)| s.pointed.iter().flatten().copied())
        .collect()
}

/// Transactions to examine for a month: those of the month, and those of
/// earlier months left off any statement since the first validated month.
fn candidates<'a>(
    ops: &'a [Op],
    state: &AccountState,
    month: &str,
    start: NaiveDate,
    month_end: NaiveDate,
) -> Vec<(&'a Op, bool)> {
    let first_validated = state
        .iter()
        .filter(|(m, s)| m.as_str() < month && s.validated_on.is_some())
        .map(|(m, _)| m.as_str())
        .next()
        .and_then(month_start);
    let done = pointed_before(state, month);
    let mut out: Vec<(&Op, bool)> = ops
        .iter()
        .filter_map(|o| {
            if o.date >= start && o.date <= month_end {
                Some((o, false))
            } else if o.date < start
                && first_validated.is_some_and(|f| o.date >= f)
                && !done.contains(&o.id)
            {
                Some((o, true))
            } else {
                None
            }
        })
        .collect();
    out.sort_by_key(|(o, _)| (o.date, o.id));
    out
}

/// Closing balance of a statement imported within the month (the latest).
fn imported_closing(
    vals: &[Valuation],
    start: NaiveDate,
    month_end: NaiveDate,
) -> Option<(NaiveDate, Cents)> {
    vals.iter()
        .filter(|v| v.source == "import" && v.date >= start && v.date <= month_end)
        .max_by_key(|v| (v.date, v.id))
        .map(|v| (v.date, v.value_cents))
}

/// Amount to the cent: a reconciliation gap often comes down to a few cents.
fn euros(c: Cents) -> String {
    let abs = c.unsigned_abs();
    let units = (abs / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in units.chars().enumerate() {
        if i > 0 && (units.len() - i).is_multiple_of(3) {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    format!(
        "{}{grouped},{:02} €",
        if c < 0 { "-" } else { "" },
        abs % 100
    )
}

fn fr_date(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

/// What changed in a validated month.
fn changes(s: &MonthState, lines: &[Line], ops: &[Op]) -> Vec<String> {
    let mut out = Vec::new();
    if s.validated_on.is_none() {
        return out;
    }
    let live: HashSet<i64> = ops.iter().map(|o| o.id).collect();
    let gone = s
        .pointed
        .iter()
        .flatten()
        .filter(|id| !live.contains(id))
        .count();
    if gone > 0 {
        out.push(if gone > 1 {
            format!(
                "{gone} opérations cochées ont disparu (relevé retiré ou opérations remplacées)."
            )
        } else {
            "Une opération cochée a disparu (relevé retiré ou opération remplacée).".into()
        });
    }
    let seen: HashSet<i64> = s.seen.iter().copied().collect();
    let new: Vec<&Line> = lines
        .iter()
        .filter(|l| !l.carried && !seen.contains(&l.id))
        .collect();
    if !new.is_empty() {
        let first = new[0];
        out.push(if new.len() > 1 {
            format!(
                "{} opérations sont arrivées depuis la validation, dont « {} » du {} ({}).",
                new.len(),
                first.label,
                fr_date(first.date),
                euros(first.amount_cents)
            )
        } else {
            format!(
                "Une opération est arrivée depuis la validation : « {} » du {} ({}).",
                first.label,
                fr_date(first.date),
                euros(first.amount_cents)
            )
        });
    }
    out
}

/// View of a month to reconcile.
pub fn month_view(
    month: &str,
    ops: &[Op],
    points: &[Point],
    vals: &[Valuation],
    state: &AccountState,
) -> Option<MonthView> {
    let start = month_start(month)?;
    let month_end = last_day(start);
    let s = state.get(month).cloned().unwrap_or_default();
    let imported = imported_closing(vals, start, month_end);
    let end = s
        .statement_date
        .filter(|d| *d >= start && *d <= month_end)
        .or(imported
            .map(|(d, _)| d)
            .filter(|_| s.closing_cents.is_none()))
        .unwrap_or(month_end);

    let cands = candidates(ops, state, month, start, month_end);
    let pointed: HashSet<i64> = match &s.pointed {
        Some(p) => p.iter().copied().collect(),
        None => cands
            .iter()
            .filter(|(o, _)| o.date <= end)
            .map(|(o, _)| o.id)
            .collect(),
    };
    let lines: Vec<Line> = cands
        .iter()
        .map(|(o, carried)| Line {
            id: o.id,
            date: o.date,
            label: o.label.clone(),
            amount_cents: o.amount_cents,
            pointed: pointed.contains(&o.id),
            carried: *carried,
            after_end: o.date > end,
        })
        .collect();
    let pointed_cents: Cents = lines
        .iter()
        .filter(|l| l.pointed)
        .map(|l| l.amount_cents)
        .sum();
    let unpointed_cents: Cents = lines
        .iter()
        .filter(|l| !l.pointed)
        .map(|l| l.amount_cents)
        .sum();

    // Opening balance: entered, else end of the previous reconciled statement, else Thunes.
    let prev_key = month_key(start - Days::new(1));
    let prev = state.get(&prev_key).filter(|p| p.validated_on.is_some());
    // Before the first point of the balance series (day before the first transaction),
    // the balance is that first point's if it precedes the month's transactions.
    let thunes_opening = balance_at(points, start - Days::new(1)).or_else(|| {
        let first = points.first()?;
        let first_op = ops.iter().map(|o| o.date).filter(|d| *d >= start).min()?;
        (first.date < first_op).then_some(first.value_cents)
    });
    let (opening, opening_from) = match (
        s.opening_cents,
        prev.and_then(|p| p.closing_cents),
        thunes_opening,
    ) {
        (Some(o), _, _) => (Some(o), Some(OpeningFrom::Entered)),
        (None, Some(c), _) => (Some(c), Some(OpeningFrom::PreviousMonth)),
        (None, None, Some(t)) => (Some(t), Some(OpeningFrom::Thunes)),
        _ => (None, None),
    };
    let (closing, closing_from) = match (s.closing_cents, imported) {
        (Some(c), _) => (Some(c), Some(ClosingFrom::Entered)),
        (None, Some((_, c))) => (Some(c), Some(ClosingFrom::Statement)),
        _ => (None, None),
    };
    let expected = opening.map(|o| o + pointed_cents);
    let gap = closing.zip(expected).map(|(c, e)| c - e);

    let followed = state.values().any(|m| m.validated_on.is_some());
    let previous_pending = (followed
        && prev.is_none()
        && state
            .iter()
            .any(|(m, x)| m.as_str() < prev_key.as_str() && x.validated_on.is_some()))
    .then(|| prev_key.clone());

    let mut hints = Vec::new();
    match gap {
        Some(0) => {}
        Some(g) => {
            if let Some(l) = lines.iter().find(|l| !l.pointed && l.amount_cents == g) {
                hints.push(Hint {
                    text: format!(
                        "L'écart est égal à « {} » du {} ({}) : si elle figure sur ton relevé, coche-la.",
                        l.label,
                        fr_date(l.date),
                        euros(l.amount_cents)
                    ),
                    op_id: Some(l.id),
                    action: Some("point".into()),
                });
            } else if let Some(l) = lines.iter().find(|l| l.pointed && l.amount_cents == -g) {
                hints.push(Hint {
                    text: format!(
                        "L'écart est égal à « {} » du {} ({}) : si elle n'est pas sur ton relevé (ou si elle y est en double dans Thunes), décoche-la.",
                        l.label,
                        fr_date(l.date),
                        euros(l.amount_cents)
                    ),
                    op_id: Some(l.id),
                    action: Some("unpoint".into()),
                });
            } else if unpointed_cents != 0 && unpointed_cents == g {
                hints.push(Hint {
                    text: "L'écart est égal aux opérations décochées : si elles figurent toutes sur ton relevé, coche-les.".into(),
                    op_id: None,
                    action: Some("point_all".into()),
                });
            } else if g > 0 {
                hints.push(Hint {
                    text: format!(
                        "Ton relevé indique {} de plus que Thunes : il manque sans doute un crédit (virement reçu, remboursement…). Importe le relevé de ce mois : les opérations déjà connues sont écartées.",
                        euros(g)
                    ),
                    op_id: None,
                    action: Some("import".into()),
                });
            } else {
                hints.push(Hint {
                    text: format!(
                        "Ton relevé indique {} de moins que Thunes : il manque sans doute une dépense (prélèvement, frais bancaires, carte…). Importe le relevé de ce mois : les opérations déjà connues sont écartées.",
                        euros(-g)
                    ),
                    op_id: None,
                    action: Some("import".into()),
                });
            }
        }
        None => {}
    }
    if let (Some(OpeningFrom::Entered), Some(t)) = (opening_from, thunes_opening)
        && s.opening_cents != Some(t)
        && let Some(o) = s.opening_cents
    {
        hints.push(Hint {
            text: format!(
                "Le solde de début de ton relevé ({}) diffère de {} de celui que calcule Thunes ({}) : il manque sans doute des opérations avant le {}.",
                euros(o),
                euros((o - t).abs()),
                euros(t),
                fr_date(start)
            ),
            op_id: None,
            action: None,
        });
    }

    let ch = changes(&s, &lines, ops);
    let status = if s.validated_on.is_some() {
        if ch.is_empty() {
            Status::Reconciled
        } else {
            Status::ToReview
        }
    } else if s != MonthState::default() {
        Status::InProgress
    } else {
        Status::ToReconcile
    };

    Some(MonthView {
        month: month.to_string(),
        start,
        end,
        month_end,
        status,
        validated_on: s.validated_on,
        opening_cents: opening,
        opening_from,
        thunes_opening_cents: thunes_opening,
        closing_cents: closing,
        closing_from,
        thunes_closing_cents: balance_at(points, end),
        can_validate: gap == Some(0) && s.validated_on.is_none(),
        lines,
        pointed_cents,
        unpointed_cents,
        expected_cents: expected,
        gap_cents: gap,
        hints,
        changes: ch,
        previous_pending,
    })
}

/// State of each month of an account and next month to reconcile.
pub fn overview(
    ops: &[Op],
    points: &[Point],
    vals: &[Valuation],
    state: &AccountState,
    today: NaiveDate,
) -> Overview {
    let mut keys: Vec<String> = ops.iter().map(|o| month_key(o.date)).collect();
    keys.extend(state.keys().cloned());
    keys.sort();
    keys.dedup();
    let mut months = Vec::new();
    let mut to_review = Vec::new();
    for k in keys.iter().rev() {
        let status = if state.contains_key(k) {
            month_view(k, ops, points, vals, state)
                .map(|v| v.status)
                .unwrap_or(Status::ToReconcile)
        } else {
            Status::ToReconcile
        };
        if status == Status::ToReview {
            to_review.push(k.clone());
        }
        months.push(MonthStatus {
            month: k.clone(),
            status,
        });
    }
    let last_validated = state
        .iter()
        .filter(|(_, s)| s.validated_on.is_some())
        .map(|(m, _)| m.clone())
        .next_back();
    let next = last_validated.as_deref().and_then(next_month).filter(|n| {
        month_start(n).is_some_and(|s| last_day(s) < today)
            && !state.get(n).is_some_and(|x| x.validated_on.is_some())
    });
    Overview {
        months,
        followed: last_validated.is_some(),
        next,
        to_review,
    }
}

/// Overdue months after `next` (finished, not validated), for the reminder.
pub fn late_after(next: &str, today: NaiveDate) -> usize {
    let mut n = 0;
    let mut m = next_month(next);
    while let Some(k) = m {
        match month_start(&k) {
            Some(s) if last_day(s) < today => n += 1,
            _ => break,
        }
        m = next_month(&k);
    }
    n
}

/// Validates a month: the gap must be zero. Freezes the opening balance, the date
/// and the ticked transactions, and records the known transactions.
pub fn validate(view: &MonthView, s: &mut MonthState, today: NaiveDate) -> Result<(), String> {
    if s.validated_on.is_some() {
        return Err("Ce mois est déjà rapproché.".into());
    }
    match view.gap_cents {
        None => return Err("Saisis d'abord les soldes de début et de fin de ton relevé.".into()),
        Some(0) => {}
        Some(g) => {
            return Err(format!(
                "Il reste un écart de {} : le mois ne peut pas être validé.",
                euros(g)
            ));
        }
    }
    s.opening_cents = view.opening_cents;
    s.closing_cents = view.closing_cents;
    s.statement_date = Some(view.end);
    s.pointed = Some(
        view.lines
            .iter()
            .filter(|l| l.pointed)
            .map(|l| l.id)
            .collect(),
    );
    s.seen = view.lines.iter().map(|l| l.id).collect();
    s.validated_on = Some(today);
    Ok(())
}

/// Locked transactions: ticked in a validated month.
pub fn locked_ops(state: &AccountState) -> HashSet<i64> {
    state
        .values()
        .filter(|s| s.validated_on.is_some())
        .flat_map(|s| s.pointed.iter().flatten().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Origin;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn op(id: i64, date: &str, amount: Cents) -> Op {
        Op {
            id,
            date: d(date),
            label: format!("OP {id}"),
            amount_cents: amount,
        }
    }
    fn pt(date: &str, v: Cents) -> Point {
        Point {
            date: d(date),
            value_cents: v,
            invested_cents: None,
            origin: Origin::Computed,
        }
    }

    /// Account at €1,000 end of October, −50 on 3/11, +200 on 20/11, −30 on 30/11.
    fn sample() -> (Vec<Op>, Vec<Point>) {
        let ops = vec![
            op(1, "2026-11-03", -50_00),
            op(2, "2026-11-20", 200_00),
            op(3, "2026-11-30", -30_00),
        ];
        let points = vec![
            pt("2026-10-31", 1_000_00),
            pt("2026-11-03", 950_00),
            pt("2026-11-20", 1_150_00),
            pt("2026-11-30", 1_120_00),
        ];
        (ops, points)
    }

    #[test]
    fn statement_that_matches_can_be_validated() {
        let (ops, points) = sample();
        let mut state = AccountState::new();
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.status, Status::ToReconcile);
        assert_eq!(v.opening_cents, Some(1_000_00));
        assert_eq!(v.opening_from, Some(OpeningFrom::Thunes));
        assert_eq!(v.thunes_closing_cents, Some(1_120_00));
        assert!(v.lines.iter().all(|l| l.pointed));
        assert_eq!(v.gap_cents, None);
        assert!(!v.can_validate);

        state.insert(
            "2026-11".into(),
            MonthState {
                closing_cents: Some(1_120_00),
                ..Default::default()
            },
        );
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.status, Status::InProgress);
        assert_eq!(v.gap_cents, Some(0));
        assert!(v.can_validate);
        let s = state.get_mut("2026-11").unwrap();
        validate(&v, s, d("2026-12-05")).unwrap();
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.status, Status::Reconciled);
        assert_eq!(locked_ops(&state).len(), 3);
    }

    #[test]
    fn missing_operation_is_explained() {
        let (ops, points) = sample();
        let mut state = AccountState::new();
        // The statement does not contain the 30/11 transaction (booked on 1 December).
        state.insert(
            "2026-11".into(),
            MonthState {
                closing_cents: Some(1_150_00),
                ..Default::default()
            },
        );
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.gap_cents, Some(30_00));
        assert_eq!(v.hints[0].op_id, Some(3));
        assert_eq!(v.hints[0].action.as_deref(), Some("unpoint"));
        // Unticked: the gap drops to zero and it moves to the next month.
        state.get_mut("2026-11").unwrap().pointed = Some(vec![1, 2]);
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.gap_cents, Some(0));
        validate(&v, state.get_mut("2026-11").unwrap(), d("2026-12-05")).unwrap();

        let mut ops2 = ops.clone();
        ops2.push(op(4, "2026-12-02", -10_00));
        let mut points2 = points.clone();
        points2.push(pt("2026-12-02", 1_110_00));
        let dec = month_view("2026-12", &ops2, &points2, &[], &state).unwrap();
        assert_eq!(dec.opening_cents, Some(1_150_00));
        assert_eq!(dec.opening_from, Some(OpeningFrom::PreviousMonth));
        let carried: Vec<i64> = dec
            .lines
            .iter()
            .filter(|l| l.carried)
            .map(|l| l.id)
            .collect();
        assert_eq!(carried, vec![3]);
        // −30 carried over and −10: 1,150 − 40 = 1,110.
        assert_eq!(dec.expected_cents, Some(1_110_00));
    }

    #[test]
    fn missing_credit_suggests_import() {
        let (ops, points) = sample();
        let mut state = AccountState::new();
        state.insert(
            "2026-11".into(),
            MonthState {
                closing_cents: Some(1_220_00),
                ..Default::default()
            },
        );
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.gap_cents, Some(100_00));
        assert_eq!(v.hints[0].action.as_deref(), Some("import"));
        assert!(validate(&v, state.get_mut("2026-11").unwrap(), d("2026-12-05")).is_err());
    }

    #[test]
    fn new_operation_in_validated_month_needs_review() {
        let (mut ops, points) = sample();
        let mut state = AccountState::new();
        state.insert(
            "2026-11".into(),
            MonthState {
                closing_cents: Some(1_120_00),
                ..Default::default()
            },
        );
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        validate(&v, state.get_mut("2026-11").unwrap(), d("2026-12-05")).unwrap();
        ops.push(op(9, "2026-11-15", -12_00));
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.status, Status::ToReview);
        assert_eq!(v.changes.len(), 1);
        assert!(!v.lines.iter().find(|l| l.id == 9).unwrap().pointed);
        let o = overview(&ops, &points, &[], &state, d("2027-01-10"));
        assert_eq!(o.to_review, vec!["2026-11".to_string()]);
        assert!(o.followed);
        assert_eq!(o.next.as_deref(), Some("2026-12"));
        assert_eq!(late_after("2026-12", d("2027-01-10")), 0);
        assert_eq!(late_after("2026-12", d("2027-03-10")), 2);
    }

    #[test]
    fn amounts_keep_cents() {
        assert_eq!(euros(-37), "-0,37 €");
        assert_eq!(euros(153_218), "1\u{202f}532,18 €");
    }

    #[test]
    fn imported_statement_gives_closing() {
        let (ops, points) = sample();
        let vals = vec![Valuation {
            id: 1,
            account_id: 1,
            date: d("2026-11-30"),
            value_cents: 1_120_00,
            source: "import".into(),
            invested_cents: None,
        }];
        let v = month_view("2026-11", &ops, &points, &vals, &AccountState::new()).unwrap();
        assert_eq!(v.closing_from, Some(ClosingFrom::Statement));
        assert_eq!(v.gap_cents, Some(0));
        assert!(v.can_validate);
    }

    #[test]
    fn statement_ending_before_month_end() {
        let (ops, points) = sample();
        let mut state = AccountState::new();
        state.insert(
            "2026-11".into(),
            MonthState {
                closing_cents: Some(1_150_00),
                statement_date: Some(d("2026-11-25")),
                ..Default::default()
            },
        );
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        let l3 = v.lines.iter().find(|l| l.id == 3).unwrap();
        assert!(l3.after_end && !l3.pointed);
        assert_eq!(v.gap_cents, Some(0));
        assert_eq!(v.thunes_closing_cents, Some(1_150_00));
    }
}
