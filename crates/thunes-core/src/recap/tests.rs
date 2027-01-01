use super::*;
use crate::finance::categorize::OpCategory;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn row(id: i64, date: &str, label: &str, amount: Cents, cat: Option<OpCategory>) -> OperationRow {
    OperationRow {
        id,
        account_id: 1,
        date: d(date),
        value_date: None,
        label: label.into(),
        counterparty: None,
        amount_cents: amount,
        source: "banque".into(),
        category: cat,
        custom: None,
        note: String::new(),
        splits: vec![],
        tags: vec![],
        native: None,
        exceptional: false,
    }
}

const GROCERIES: Option<OpCategory> = Some(OpCategory::Expense(ExpenseKind::Groceries));
const RENT: Option<OpCategory> = Some(OpCategory::Expense(ExpenseKind::Housing));
const TRAIN: Option<OpCategory> = Some(OpCategory::Expense(ExpenseKind::Transport));
const SALARY: Option<OpCategory> = Some(OpCategory::Income(
    crate::finance::profile::IncomeKind::Salary,
));

/// August to October: €3,000 salary, €900 rent, €400 groceries, €50 train.
/// November: groceries at €700, train at €200, a never-seen €600 purchase.
fn rows() -> Vec<OperationRow> {
    let mut v = vec![];
    let mut id = 0;
    let mut push = |date: &str, label: &str, amount: Cents, cat| {
        id += 1;
        v.push(row(id, date, label, amount, cat));
    };
    for m in ["08", "09", "10"] {
        push(&format!("2026-{m}-01"), "VIR SALAIRE ACME", 3000_00, SALARY);
        push(&format!("2026-{m}-03"), "PRLV LOYER", -900_00, RENT);
        push(&format!("2026-{m}-10"), "CARREFOUR", -400_00, GROCERIES);
        push(&format!("2026-{m}-15"), "SNCF", -50_00, TRAIN);
    }
    push("2026-11-01", "VIR SALAIRE ACME", 3000_00, SALARY);
    push("2026-11-03", "PRLV LOYER", -900_00, RENT);
    push("2026-11-10", "CARREFOUR", -700_00, GROCERIES);
    push("2026-11-15", "SNCF", -200_00, TRAIN);
    push(
        "2026-11-20",
        "MAGASIN ELECTROMENAGER",
        -600_00,
        Some(OpCategory::Expense(ExpenseKind::Shopping)),
    );
    push("2026-12-02", "CARREFOUR", -80_00, GROCERIES);
    v
}

fn weights() -> HashMap<i64, f64> {
    HashMap::from([(1, 1.0)])
}

fn worth(total: Cents) -> Worth {
    Worth {
        total_cents: total,
        by_category: BTreeMap::from([(Category::Cash, total)]),
    }
}

fn run(
    rows: &[OperationRow],
    planned: &[KindAmount<ExpenseKind>],
    measured: Option<Cents>,
) -> Recap {
    let w = weights();
    recap(&Inputs {
        attribution: None,
        month: d("2026-11-15"),
        today: d("2026-12-05"),
        rows,
        rules: &[],
        weights: &w,
        worth_start: Some(worth(20_000_00)),
        worth_end: Some(worth(20_600_00)),
        measured_savings_cents: measured,
        received_cents: 0,
        principal_cents: 0,
        planned,
    })
}

#[test]
fn month_flows_compared_with_previous_month_and_average() {
    let r = run(&rows(), &[], None);
    assert_eq!(r.month, "2026-11");
    assert_eq!(r.label, "novembre 2026");
    assert!(r.complete);
    assert_eq!(r.to, d("2026-11-30"));
    let f = r.flows.unwrap();
    assert_eq!(f.current.income_cents, 3000_00);
    assert_eq!(f.current.expense_cents, 2400_00);
    assert_eq!(f.current.left_cents, 600_00);
    assert_eq!(f.previous.as_ref().unwrap().expense_cents, 1350_00);
    assert_eq!(f.average.as_ref().unwrap().expense_cents, 1350_00);
    assert_eq!(f.average_months, 3);
    // The December operation is not counted in November.
    assert!(r.has_history);
}

#[test]
fn unusual_categories_and_expenses() {
    let r = run(&rows(), &[], None);
    let groceries = r
        .expenses
        .iter()
        .find(|l| l.key == "depense:alimentation")
        .unwrap();
    assert_eq!(groceries.amount_cents, 700_00);
    assert_eq!(groceries.average_cents, Some(400_00));
    assert!(groceries.unusual);
    let rent = r
        .expenses
        .iter()
        .find(|l| l.key == "depense:logement")
        .unwrap();
    assert!(!rent.unusual);
    // Train: €200 instead of €50; never-seen €600 purchase.
    let ops: Vec<(&str, Cents, Option<Cents>)> = r
        .unusual_ops
        .iter()
        .map(|o| (o.label.as_str(), o.amount_cents, o.usual_cents))
        .collect();
    // Groceries at €700 instead of €400: less than double, the category flag is enough.
    assert_eq!(
        ops,
        [
            ("MAGASIN ELECTROMENAGER", 600_00, None),
            ("SNCF", 200_00, Some(50_00))
        ]
    );
    let shopping = r
        .expenses
        .iter()
        .find(|l| l.key == "depense:shopping")
        .unwrap();
    assert!(!shopping.unusual);
    assert!(
        r.highlights
            .iter()
            .any(|h| h.starts_with("Poste en hausse : courses")),
        "{:?}",
        r.highlights
    );
    assert!(
        r.highlights
            .iter()
            .any(|h| h.contains("MAGASIN ELECTROMENAGER") && h.contains("nouvelle dépense")),
        "{:?}",
        r.highlights
    );
}

#[test]
fn without_history_nothing_is_unusual() {
    let only_nov: Vec<OperationRow> = rows()
        .into_iter()
        .filter(|r| r.date >= d("2026-11-01"))
        .collect();
    let r = run(&only_nov, &[], None);
    assert!(!r.has_history);
    assert!(r.unusual_ops.is_empty());
    assert!(r.expenses.iter().all(|l| !l.unusual));
    assert!(r.flows.unwrap().previous.is_none());
}

#[test]
fn net_worth_splits_savings_and_markets() {
    let r = run(&rows(), &[], Some(450_00));
    let w = r.worth.unwrap();
    assert_eq!(w.delta_cents, 600_00);
    assert_eq!(w.savings_cents, Some(450_00));
    assert_eq!(w.market_cents, Some(150_00));
    assert!((w.pct.unwrap() - 0.03).abs() < 1e-9);
    assert!(
        r.highlights[0].starts_with("Ton patrimoine net a gagné 600"),
        "{}",
        r.highlights[0]
    );
    assert!(
        r.highlights[0].contains("de versements et de crédit remboursé"),
        "{}",
        r.highlights[0]
    );
}

#[test]
fn planned_vs_actual_budget() {
    let planned = [
        KindAmount {
            kind: ExpenseKind::Groceries,
            amount_cents: 450_00,
        },
        KindAmount {
            kind: ExpenseKind::Housing,
            amount_cents: 900_00,
        },
    ];
    let r = run(&rows(), &planned, None);
    let b = r.budget.unwrap();
    assert_eq!(b.planned_cents, 1350_00);
    assert_eq!(b.over, vec![("depense:alimentation".to_string(), 250_00)]);
    assert!(
        r.highlights
            .iter()
            .any(|h| h.starts_with("Budget dépassé sur 1 poste")),
        "{:?}",
        r.highlights
    );
}

#[test]
fn partial_current_month() {
    let w = weights();
    let rows = rows();
    let r = recap(&Inputs {
        attribution: None,
        month: d("2026-12-01"),
        today: d("2026-12-05"),
        rows: &rows,
        rules: &[],
        weights: &w,
        worth_start: None,
        worth_end: None,
        measured_savings_cents: Some(1),
        received_cents: 0,
        principal_cents: 0,
        planned: &[],
    });
    assert!(!r.complete);
    assert_eq!(r.to, d("2026-12-05"));
    assert_eq!(r.flows.as_ref().unwrap().current.expense_cents, 80_00);
    assert!(r.unusual_ops.is_empty());
    assert!(
        r.highlights
            .iter()
            .any(|h| h.contains("depuis le début du mois"))
    );
}

#[test]
fn income_by_category() {
    let r = run(&rows(), &[], None);
    assert_eq!(r.incomes.len(), 1);
    assert_eq!(r.incomes[0].key, "revenu:salaire");
    assert_eq!(r.incomes[0].previous_cents, Some(3000_00));
}

#[test]
fn split_operation_counts_by_piece() {
    use crate::finance::split::SplitPart;
    let mut v = rows();
    // €600 split: €500 of appliances, €100 of groceries.
    let big = v
        .iter_mut()
        .find(|r| r.label == "MAGASIN ELECTROMENAGER")
        .unwrap();
    big.category = None;
    big.splits = vec![
        SplitPart {
            amount_cents: -500_00,
            category: OpCategory::Expense(ExpenseKind::Shopping),
            custom: None,
            note: String::new(),
        },
        SplitPart {
            amount_cents: -100_00,
            category: OpCategory::Expense(ExpenseKind::Groceries),
            custom: None,
            note: String::new(),
        },
    ];
    let r = run(&v, &[], None);
    let shop: Vec<Cents> = r
        .unusual_ops
        .iter()
        .filter(|o| o.label == "MAGASIN ELECTROMENAGER")
        .map(|o| o.amount_cents)
        .collect();
    assert_eq!(shop, [500_00]);
    assert_eq!(r.flows.unwrap().current.expense_cents, 2400_00);
}

#[test]
fn month_names() {
    assert_eq!(of_month(d("2026-10-01")), "d'octobre");
    assert_eq!(of_month(d("2026-11-01")), "de novembre");
    assert_eq!(default_month(d("2026-01-03")), d("2025-12-01"));
    assert_eq!(pct_str(0.0274), "2,7 %");
    assert_eq!(pct_str(-0.28), "28 %");
    assert_eq!(last_day(d("2028-02-10")), d("2028-02-29"));
}

#[test]
fn a_month_just_begun_draws_no_conclusion() {
    let salary = OpCategory::Income(crate::finance::profile::IncomeKind::Salary);
    let mut rs = rows();
    let mut first = rs[0].clone();
    first.id = 999;
    first.date = d("2027-01-01");
    first.amount_cents = 3_252_84;
    first.category = Some(salary);
    rs.push(first);
    let w = weights();
    let r = recap(&Inputs {
        attribution: None,
        month: d("2027-01-01"),
        today: d("2027-01-01"),
        rows: &rs,
        rules: &[],
        weights: &w,
        worth_start: Some(worth(20_000_00)),
        worth_end: Some(worth(20_600_00)),
        measured_savings_cents: None,
        received_cents: 0,
        principal_cents: 0,
        planned: &[],
    });
    assert!(!r.complete);
    assert_eq!(r.flows.as_ref().unwrap().current.rate, None);
    assert!(
        !r.highlights.iter().any(|h| h.contains("mis de côté")),
        "{:?}",
        r.highlights
    );
}

#[test]
fn a_gift_is_neither_savings_nor_markets() {
    let w = weights();
    let rs = rows();
    let r = recap(&Inputs {
        attribution: None,
        month: d("2026-11-15"),
        today: d("2026-12-05"),
        rows: &rs,
        rules: &[],
        weights: &w,
        worth_start: Some(worth(231_800_00)),
        worth_end: Some(worth(355_833_00)),
        measured_savings_cents: Some(6_838_00),
        received_cents: 126_000_00,
        principal_cents: 0,
        planned: &[],
    });
    let worth = r.worth.unwrap();
    assert_eq!(worth.received_cents, 126_000_00);
    assert_eq!(worth.market_cents, Some(124_033_00 - 126_000_00 - 6_838_00));
    assert!(
        r.highlights[0].contains("reçus par donation ou succession"),
        "{}",
        r.highlights[0]
    );
    // €600 left in the month for €6,838 invested: the gap is told.
    assert_eq!(worth.savings_by_operations_cents, Some(600_00));
}
