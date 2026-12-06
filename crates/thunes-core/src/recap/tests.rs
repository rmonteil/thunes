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
    }
}

const COURSES: Option<OpCategory> = Some(OpCategory::Depense(ExpenseKind::Alimentation));
const LOYER: Option<OpCategory> = Some(OpCategory::Depense(ExpenseKind::Logement));
const TRAIN: Option<OpCategory> = Some(OpCategory::Depense(ExpenseKind::Transport));
const SALAIRE: Option<OpCategory> = Some(OpCategory::Revenu(
    crate::finance::profile::IncomeKind::Salaire,
));

/// Août à octobre : 3 000 € de salaire, 900 € de loyer, 400 € de courses, 50 € de train.
/// Novembre : courses à 700 €, train à 200 €, un achat jamais vu de 600 €.
fn rows() -> Vec<OperationRow> {
    let mut v = vec![];
    let mut id = 0;
    let mut push = |date: &str, label: &str, amount: Cents, cat| {
        id += 1;
        v.push(row(id, date, label, amount, cat));
    };
    for m in ["08", "09", "10"] {
        push(
            &format!("2026-{m}-01"),
            "VIR SALAIRE ACME",
            3000_00,
            SALAIRE,
        );
        push(&format!("2026-{m}-03"), "PRLV LOYER", -900_00, LOYER);
        push(&format!("2026-{m}-10"), "CARREFOUR", -400_00, COURSES);
        push(&format!("2026-{m}-15"), "SNCF", -50_00, TRAIN);
    }
    push("2026-11-01", "VIR SALAIRE ACME", 3000_00, SALAIRE);
    push("2026-11-03", "PRLV LOYER", -900_00, LOYER);
    push("2026-11-10", "CARREFOUR", -700_00, COURSES);
    push("2026-11-15", "SNCF", -200_00, TRAIN);
    push(
        "2026-11-20",
        "MAGASIN ELECTROMENAGER",
        -600_00,
        Some(OpCategory::Depense(ExpenseKind::Shopping)),
    );
    push("2026-12-02", "CARREFOUR", -80_00, COURSES);
    v
}

fn weights() -> HashMap<i64, f64> {
    HashMap::from([(1, 1.0)])
}

fn worth(total: Cents) -> Worth {
    Worth {
        total_cents: total,
        by_category: BTreeMap::from([(Category::Liquidites, total)]),
    }
}

fn run(
    rows: &[OperationRow],
    planned: &[KindAmount<ExpenseKind>],
    measured: Option<Cents>,
) -> Recap {
    let w = weights();
    recap(&Inputs {
        month: d("2026-11-15"),
        today: d("2026-12-05"),
        rows,
        rules: &[],
        weights: &w,
        worth_start: Some(worth(20_000_00)),
        worth_end: Some(worth(20_600_00)),
        measured_savings_cents: measured,
        planned,
    })
}

#[test]
fn flux_du_mois_compares_au_mois_precedent_et_a_la_moyenne() {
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
    // L'opération de décembre n'entre pas dans novembre.
    assert!(r.has_history);
}

#[test]
fn postes_et_depenses_inhabituels() {
    let r = run(&rows(), &[], None);
    let courses = r
        .expenses
        .iter()
        .find(|l| l.key == "depense:alimentation")
        .unwrap();
    assert_eq!(courses.amount_cents, 700_00);
    assert_eq!(courses.average_cents, Some(400_00));
    assert!(courses.unusual);
    let loyer = r
        .expenses
        .iter()
        .find(|l| l.key == "depense:logement")
        .unwrap();
    assert!(!loyer.unusual);
    // Train : 200 € au lieu de 50 € ; achat jamais vu de 600 €.
    let ops: Vec<(&str, Cents, Option<Cents>)> = r
        .unusual_ops
        .iter()
        .map(|o| (o.label.as_str(), o.amount_cents, o.usual_cents))
        .collect();
    // Courses à 700 € au lieu de 400 € : moins du double, le poste suffit.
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
fn sans_historique_rien_n_est_inhabituel() {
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
fn patrimoine_separe_epargne_et_marches() {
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
    assert!(r.highlights[0].contains("d'épargne"), "{}", r.highlights[0]);
}

#[test]
fn budget_prevu_contre_reel() {
    let planned = [
        KindAmount {
            kind: ExpenseKind::Alimentation,
            amount_cents: 450_00,
        },
        KindAmount {
            kind: ExpenseKind::Logement,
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
fn mois_en_cours_partiel() {
    let w = weights();
    let rows = rows();
    let r = recap(&Inputs {
        month: d("2026-12-01"),
        today: d("2026-12-05"),
        rows: &rows,
        rules: &[],
        weights: &w,
        worth_start: None,
        worth_end: None,
        measured_savings_cents: Some(1),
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
fn revenus_par_poste() {
    let r = run(&rows(), &[], None);
    assert_eq!(r.incomes.len(), 1);
    assert_eq!(r.incomes[0].key, "revenu:salaire");
    assert_eq!(r.incomes[0].previous_cents, Some(3000_00));
}

#[test]
fn une_operation_ventilee_compte_par_parts() {
    use crate::finance::split::SplitPart;
    let mut v = rows();
    // 600 € ventilés : 500 € d'électroménager, 100 € de courses.
    let big = v
        .iter_mut()
        .find(|r| r.label == "MAGASIN ELECTROMENAGER")
        .unwrap();
    big.category = None;
    big.splits = vec![
        SplitPart {
            amount_cents: -500_00,
            category: OpCategory::Depense(ExpenseKind::Shopping),
            custom: None,
            note: String::new(),
        },
        SplitPart {
            amount_cents: -100_00,
            category: OpCategory::Depense(ExpenseKind::Alimentation),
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
fn noms_de_mois() {
    assert_eq!(of_month(d("2026-10-01")), "d'octobre");
    assert_eq!(of_month(d("2026-11-01")), "de novembre");
    assert_eq!(default_month(d("2026-01-03")), d("2025-12-01"));
    assert_eq!(pct_str(0.0274), "2,7 %");
    assert_eq!(pct_str(-0.28), "28 %");
    assert_eq!(last_day(d("2028-02-10")), d("2028-02-29"));
}
