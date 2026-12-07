//! Rapprochement bancaire mensuel : comparer, mois par mois, le relevé de la
//! banque aux opérations connues de Thunes.
//!
//! Comme dans les logiciels de comptes (Quicken, YNAB…), on part du solde de
//! début du relevé, on coche les opérations qui y figurent, et la somme doit
//! retomber sur le solde de fin du relevé. Quand c'est le cas, le mois est
//! validé : il est alors verrouillé (un relevé qui contient ses opérations ne
//! peut plus être retiré) et toute opération arrivée ensuite dans ce mois le
//! signale « à revoir ».
//!
//! Les opérations présentes dans Thunes mais absentes du relevé (débit
//! différé, opération passée le lendemain) restent décochées : elles sont
//! reportées au mois suivant, où elles se cochent à leur tour.
//!
//! Module pur : les soldes calculés viennent de [`crate::history`] (une seule
//! source pour l'encours), l'état saisi est gardé dans le coffre par le store.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::history::{Op, Point};
use crate::model::{Cents, Valuation};

/// Ce que l'utilisateur a saisi pour un mois d'un compte.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthState {
    /// Solde de début du relevé, s'il l'a corrigé.
    #[serde(default)]
    pub opening_cents: Option<Cents>,
    /// Solde de fin du relevé.
    #[serde(default)]
    pub closing_cents: Option<Cents>,
    /// Date de fin du relevé (fin du mois si absente).
    #[serde(default)]
    pub statement_date: Option<NaiveDate>,
    /// Opérations cochées ; absent = proposition de Thunes (toutes celles de la période).
    #[serde(default)]
    pub pointed: Option<Vec<i64>>,
    /// Jour de validation : le mois est rapproché et verrouillé.
    #[serde(default)]
    pub validated_on: Option<NaiveDate>,
    /// Opérations connues à la validation : une nouvelle venue rend le mois « à revoir ».
    #[serde(default)]
    pub seen: Vec<i64>,
}

/// État du rapprochement d'un compte : un `MonthState` par mois (AAAA-MM).
pub type AccountState = BTreeMap<String, MonthState>;

/// Où en est un mois.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Rien de commencé.
    ARapprocher,
    /// Commencé (solde saisi ou opérations cochées), pas encore validé.
    EnCours,
    /// Validé et toujours d'accord avec les opérations.
    Rapproche,
    /// Validé, mais une opération est arrivée ou a disparu depuis.
    ARevoir,
}

/// D'où vient le solde de début retenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningFrom {
    /// Saisi par l'utilisateur (lu sur le relevé).
    Saisi,
    /// Solde de fin du relevé du mois précédent, déjà rapproché.
    MoisPrecedent,
    /// Solde calculé par Thunes à la veille du mois.
    Thunes,
}

/// D'où vient le solde de fin retenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosingFrom {
    Saisi,
    /// Solde lu dans un relevé importé.
    Releve,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
    pub pointed: bool,
    /// Opération d'un mois précédent, absente de son relevé.
    pub carried: bool,
    /// Datée après la fin du relevé (passera sans doute sur le suivant).
    pub after_end: bool,
}

/// Explication de l'écart, en clair.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hint {
    pub text: String,
    /// Opération à cocher ou décocher pour résoudre l'écart.
    pub op_id: Option<i64>,
    /// Ce que fait le bouton proposé : « point » ou « unpoint ».
    pub action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthView {
    /// AAAA-MM.
    pub month: String,
    pub start: NaiveDate,
    /// Fin du relevé (fin du mois par défaut).
    pub end: NaiveDate,
    pub month_end: NaiveDate,
    pub status: Status,
    pub validated_on: Option<NaiveDate>,
    pub opening_cents: Option<Cents>,
    pub opening_from: Option<OpeningFrom>,
    /// Solde calculé par Thunes à la veille du mois (comparaison).
    pub thunes_opening_cents: Option<Cents>,
    pub closing_cents: Option<Cents>,
    pub closing_from: Option<ClosingFrom>,
    /// Solde calculé par Thunes à la fin du relevé (comparaison, « Oui, c'est le même »).
    pub thunes_closing_cents: Option<Cents>,
    pub lines: Vec<Line>,
    pub pointed_cents: Cents,
    pub unpointed_cents: Cents,
    /// Solde de fin attendu : début + opérations cochées.
    pub expected_cents: Option<Cents>,
    /// Solde du relevé − solde attendu ; 0 = le mois peut être validé.
    pub gap_cents: Option<Cents>,
    pub hints: Vec<Hint>,
    /// Pourquoi un mois validé est « à revoir ».
    pub changes: Vec<String>,
    pub can_validate: bool,
    /// Mois d'avant non rapproché alors que le compte est suivi : le solde de
    /// début vient alors du calcul de Thunes.
    pub previous_pending: Option<String>,
}

/// État de chaque mois, pour la liste « Solde mois par mois ».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthStatus {
    pub month: String,
    pub status: Status,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Overview {
    /// Mois qui ont des opérations, du plus récent au plus ancien.
    pub months: Vec<MonthStatus>,
    /// Au moins un mois validé : le compte est suivi (rappels).
    pub followed: bool,
    /// Prochain mois à rapprocher (celui qui suit le dernier validé, s'il a des opérations ou est terminé).
    pub next: Option<String>,
    /// Mois validés devenus « à revoir ».
    pub to_review: Vec<String>,
}

/// Compte suivi dont un mois attend (rappels de « À faire »).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReconcileDue {
    pub account_id: i64,
    pub account_name: String,
    /// Prochain mois terminé à rapprocher.
    pub next: Option<String>,
    /// Autres mois terminés en retard après `next`.
    pub late: usize,
    /// Mois validés devenus « à revoir ».
    pub to_review: Vec<String>,
}

/// « 2026-11 » → 1er novembre 2026.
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

/// Solde calculé par Thunes à la fin d'une journée (dernier point de l'encours).
pub fn balance_at(points: &[Point], d: NaiveDate) -> Option<Cents> {
    let i = points.partition_point(|p| p.date <= d);
    (i > 0).then(|| points[i - 1].value_cents)
}

/// Opérations cochées dans les mois validés avant `month`.
fn pointed_before(state: &AccountState, month: &str) -> HashSet<i64> {
    state
        .iter()
        .filter(|(m, s)| m.as_str() < month && s.validated_on.is_some())
        .flat_map(|(_, s)| s.pointed.iter().flatten().copied())
        .collect()
}

/// Opérations à examiner pour un mois : celles du mois, et celles des mois
/// d'avant restées hors relevé depuis le premier mois validé.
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

/// Solde de fin d'un relevé importé dans le mois (le dernier).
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

/// Montant au centime : un écart de rapprochement se joue souvent à quelques centimes.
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

/// Ce qui a changé dans un mois validé.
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

/// Vue d'un mois à rapprocher.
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

    // Solde de début : saisi, sinon fin du relevé précédent rapproché, sinon Thunes.
    let prev_key = month_key(start - Days::new(1));
    let prev = state.get(&prev_key).filter(|p| p.validated_on.is_some());
    // Avant le premier point de l'encours (veille de la première opération),
    // le solde est celui de ce premier point s'il précède les opérations du mois.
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
        (Some(o), _, _) => (Some(o), Some(OpeningFrom::Saisi)),
        (None, Some(c), _) => (Some(c), Some(OpeningFrom::MoisPrecedent)),
        (None, None, Some(t)) => (Some(t), Some(OpeningFrom::Thunes)),
        _ => (None, None),
    };
    let (closing, closing_from) = match (s.closing_cents, imported) {
        (Some(c), _) => (Some(c), Some(ClosingFrom::Saisi)),
        (None, Some((_, c))) => (Some(c), Some(ClosingFrom::Releve)),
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
    if let (Some(OpeningFrom::Saisi), Some(t)) = (opening_from, thunes_opening)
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
            Status::Rapproche
        } else {
            Status::ARevoir
        }
    } else if s != MonthState::default() {
        Status::EnCours
    } else {
        Status::ARapprocher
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

/// État de chaque mois d'un compte et prochain mois à rapprocher.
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
                .unwrap_or(Status::ARapprocher)
        } else {
            Status::ARapprocher
        };
        if status == Status::ARevoir {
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

/// Mois en retard après `next` (terminés, non validés), pour le rappel.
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

/// Valide un mois : l'écart doit être nul. Fige le solde de début, la date et
/// les opérations cochées, et note les opérations connues.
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

/// Opérations verrouillées : cochées dans un mois validé.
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
            origin: Origin::Calcule,
        }
    }

    /// Compte à 1 000 € fin octobre, −50 le 3/11, +200 le 20/11, −30 le 30/11.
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
        assert_eq!(v.status, Status::ARapprocher);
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
        assert_eq!(v.status, Status::EnCours);
        assert_eq!(v.gap_cents, Some(0));
        assert!(v.can_validate);
        let s = state.get_mut("2026-11").unwrap();
        validate(&v, s, d("2026-12-05")).unwrap();
        let v = month_view("2026-11", &ops, &points, &[], &state).unwrap();
        assert_eq!(v.status, Status::Rapproche);
        assert_eq!(locked_ops(&state).len(), 3);
    }

    #[test]
    fn missing_operation_is_explained() {
        let (ops, points) = sample();
        let mut state = AccountState::new();
        // Le relevé ne contient pas l'opération du 30/11 (passée le 1er décembre).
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
        // Décochée : l'écart tombe à zéro et elle passe au mois suivant.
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
        assert_eq!(dec.opening_from, Some(OpeningFrom::MoisPrecedent));
        let carried: Vec<i64> = dec
            .lines
            .iter()
            .filter(|l| l.carried)
            .map(|l| l.id)
            .collect();
        assert_eq!(carried, vec![3]);
        // −30 reporté et −10 : 1 150 − 40 = 1 110.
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
        assert_eq!(v.status, Status::ARevoir);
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
        assert_eq!(v.closing_from, Some(ClosingFrom::Releve));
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
