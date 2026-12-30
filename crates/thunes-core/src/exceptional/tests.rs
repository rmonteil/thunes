use super::*;
use crate::finance::categorize::OpCategory;
use crate::finance::profile::IncomeKind;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn row(id: i64, date: &str, label: &str, amount: Cents, cat: OpCategory) -> OperationRow {
    OperationRow {
        id,
        account_id: 1,
        date: d(date),
        value_date: None,
        label: label.into(),
        counterparty: None,
        amount_cents: amount,
        source: "banque".into(),
        category: Some(cat),
        custom: None,
        note: String::new(),
        splits: vec![],
        tags: vec![],
        native: None,
        exceptional: false,
    }
}

const GROCERIES: OpCategory = OpCategory::Expense(ExpenseKind::Groceries);
const RENT: OpCategory = OpCategory::Expense(ExpenseKind::Housing);
const SHOPPING: OpCategory = OpCategory::Expense(ExpenseKind::Shopping);

/// June to October: €900 rent, €500 groceries, a €3,000 salary.
/// November: a never-seen €1,200 washing machine, a €350 groceries run.
fn rows() -> Vec<OperationRow> {
    let mut v = vec![];
    for (i, m) in ["06", "07", "08", "09", "10"].iter().enumerate() {
        let i = i as i64 * 10;
        v.push(row(
            i + 1,
            &format!("2026-{m}-01"),
            "SALAIRE",
            300_000,
            OpCategory::Income(IncomeKind::Salary),
        ));
        v.push(row(i + 2, &format!("2026-{m}-05"), "LOYER", -90_000, RENT));
        v.push(row(
            i + 3,
            &format!("2026-{m}-12"),
            "CARREFOUR",
            -50_000,
            GROCERIES,
        ));
    }
    v.push(row(
        100,
        "2026-11-08",
        "CB DARTY LAVE-LINGE",
        -120_000,
        SHOPPING,
    ));
    v.push(row(101, "2026-11-15", "CARREFOUR", -35_000, GROCERIES));
    v.push(row(102, "2026-11-05", "LOYER", -90_000, RENT));
    v
}

fn all() -> HashMap<i64, f64> {
    [(1, 1.0)].into()
}

#[test]
fn suggests_a_large_never_seen_expense() {
    let s = suggestions(
        &rows(),
        &[],
        &all(),
        None,
        &[],
        &State::default(),
        d("2026-12-03"),
    );
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0].id, 100);
    assert_eq!(s[0].amount_cents, 120_000);
    assert_eq!(s[0].usual_month_cents, 140_000);
    assert_eq!(s[0].usual_cents, None);
    assert_eq!(s[0].category_key, "depense:shopping");
}

#[test]
fn usual_payees_and_small_amounts_are_not_suggested() {
    let mut r = rows();
    // Rent doubled (two months at once): same payee, less than 3 times its usual amount.
    r.push(row(103, "2026-11-06", "LOYER", -90_000, RENT));
    // €250: under the minimum.
    r.push(row(104, "2026-11-20", "FNAC", -25_000, SHOPPING));
    let s = suggestions(
        &r,
        &[],
        &all(),
        None,
        &[],
        &State::default(),
        d("2026-12-03"),
    );
    assert_eq!(s.iter().map(|x| x.id).collect::<Vec<_>>(), vec![100]);
}

#[test]
fn marked_dismissed_and_out_of_scope_operations_are_left_out() {
    let mut r = rows();
    r[15].exceptional = true;
    assert!(
        suggestions(
            &r,
            &[],
            &all(),
            None,
            &[],
            &State::default(),
            d("2026-12-03")
        )
        .is_empty()
    );
    let state = State {
        ids: vec![],
        dismissed: vec![100],
    };
    assert!(suggestions(&rows(), &[], &all(), None, &[], &state, d("2026-12-03")).is_empty());
    let other: HashMap<i64, f64> = [(2, 1.0)].into();
    assert!(
        suggestions(
            &rows(),
            &[],
            &other,
            None,
            &[],
            &State::default(),
            d("2026-12-03")
        )
        .is_empty()
    );
    // Too old: outside the last 3 months.
    assert!(
        suggestions(
            &rows(),
            &[],
            &all(),
            None,
            &[],
            &State::default(),
            d("2027-04-03")
        )
        .is_empty()
    );
}

#[test]
fn needs_some_history() {
    let r: Vec<OperationRow> = rows()
        .into_iter()
        .filter(|r| r.date >= d("2026-11-01"))
        .collect();
    assert!(
        suggestions(
            &r,
            &[],
            &all(),
            None,
            &[],
            &State::default(),
            d("2026-12-03")
        )
        .is_empty()
    );
}

#[test]
fn ceiling_brings_back_a_far_month() {
    assert_eq!(usual_ceiling(&[1.0, 2.0]), None);
    let c = usual_ceiling(&[1400.0, 1500.0, 1450.0, 3200.0]).unwrap();
    assert!(c > 1475.0 * 1.34 && c < 2100.0, "{c}");
    // Steady months: 35 % above the median.
    let c = usual_ceiling(&[1000.0, 1000.0, 1000.0]).unwrap();
    assert!((c - 1350.0).abs() < 1e-6);
}
