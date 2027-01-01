use super::profile::*;
use super::*;
use crate::realestate::{Loan, PropertyType};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn acc(id: i64, kind: AccountKind, institution: &str) -> Account {
    Account {
        id,
        name: format!("compte {id}"),
        institution: institution.into(),
        kind,
        currency: "EUR".into(),
        archived: false,
        created_at: String::new(),
        link_id: None,
    }
}

fn val(account_id: i64, date: &str, value: Cents, invested: Option<Cents>) -> Valuation {
    Valuation {
        id: 0,
        account_id,
        date: d(date),
        value_cents: value,
        source: "manual".into(),
        invested_cents: invested,
    }
}

fn income(
    person: Option<i64>,
    kind: IncomeKind,
    amount: Cents,
    frequency: Frequency,
) -> IncomeLine {
    IncomeLine {
        id: String::new(),
        person_id: person,
        label: String::new(),
        kind,
        amount_cents: amount,
        frequency,
        from_payslips: false,
        from_invoices: false,
    }
}

fn expense(kind: ExpenseKind, amount: Cents) -> ExpenseLine {
    ExpenseLine {
        id: String::new(),
        person_id: None,
        label: String::new(),
        kind,
        amount_cents: amount,
        frequency: Frequency::Monthly,
        essential: None,
    }
}

struct Fixture {
    accounts: Vec<Account>,
    valuations: Vec<Valuation>,
    properties: Vec<Property>,
    profile: FinanceProfile,
    weights: HashMap<i64, f64>,
    persons: Vec<i64>,
    household: Vec<i64>,
    age: Option<u32>,
    salary_taxable: BTreeMap<i64, Cents>,
    freelance_pro: BTreeMap<i64, Cents>,
    per_adults: Vec<i64>,
    per_match: BTreeMap<i64, Cents>,
    freelance_due: Cents,
    standing: Vec<crate::standing::StandingOrder>,
    reserved: BTreeMap<i64, Cents>,
    provisions: BTreeMap<i64, Cents>,
    provisions_unassigned: Cents,
    operations: Vec<categorize::Operation>,
    pensions: Vec<crate::retirement::PensionPlan>,
    holders: HashMap<i64, i64>,
    withholding: Cents,
    assumptions: BTreeMap<AccountKind, crate::projection::Assumption>,
    facts: HouseholdFacts,
}

impl Fixture {
    fn new() -> Self {
        Self {
            accounts: vec![],
            valuations: vec![],
            properties: vec![],
            profile: FinanceProfile::default(),
            weights: HashMap::new(),
            persons: vec![1],
            household: vec![1],
            age: None,
            salary_taxable: BTreeMap::new(),
            freelance_pro: BTreeMap::new(),
            per_adults: vec![],
            per_match: BTreeMap::new(),
            freelance_due: 0,
            standing: vec![],
            reserved: BTreeMap::new(),
            provisions: BTreeMap::new(),
            provisions_unassigned: 0,
            operations: vec![],
            pensions: vec![],
            holders: HashMap::new(),
            withholding: 0,
            assumptions: BTreeMap::new(),
            facts: HouseholdFacts::default(),
        }
    }

    fn add(&mut self, a: Account, vals: Vec<Valuation>) {
        self.weights.insert(a.id, 1.0);
        self.accounts.push(a);
        self.valuations.extend(vals);
    }

    fn run(&self) -> Indicators {
        indicators(&Inputs {
            accounts: &self.accounts,
            valuations: &self.valuations,
            properties: &self.properties,
            operations: &self.operations,
            profile: &self.profile,
            weights: &self.weights,
            flow_weights: &self.weights,
            ifi_weights: &HashMap::new(),
            persons: &self.persons,
            household: &self.household,
            household_weights: &self.weights,
            assumptions: &self.assumptions,
            age: self.age,
            today: d("2026-12-03"),
            salary_taxable: &self.salary_taxable,
            freelance_pro: &self.freelance_pro,
            per_adults: &self.per_adults,
            per_match: &self.per_match,
            msci_world: None,
            reserved: &self.reserved,
            provisions: &self.provisions,
            provisions_unassigned_cents: self.provisions_unassigned,
            freelance_due_cents: self.freelance_due,
            attribution: None,
            pensions: &self.pensions,
            holders: &self.holders,
            withholding_monthly_cents: self.withholding,
            line_fees: &BTreeMap::new(),
            standing: &self.standing,
            joint: None,
            household_facts: &self.facts,
        })
    }
}

#[test]
fn budget_savings_rates() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![
        income(Some(1), IncomeKind::Salary, 3_000_00, Frequency::Monthly),
        income(Some(1), IncomeKind::Bonus, 6_000_00, Frequency::Yearly),
    ];
    f.profile.expenses = vec![
        expense(ExpenseKind::Housing, 1_000_00),
        expense(ExpenseKind::Groceries, 500_00),
        expense(ExpenseKind::Leisure, 500_00),
    ];
    let b = f.run().budget;
    assert_eq!(b.income_monthly_cents, 3_500_00);
    assert_eq!(b.variable_income_monthly_cents, 500_00);
    assert_eq!(b.expenses_monthly_cents, 2_000_00);
    assert_eq!(b.essential_monthly_cents, 1_500_00);
    assert_eq!(b.savings_capacity_monthly_cents, 1_500_00);
    assert_eq!(b.remaining_to_live_monthly_cents, 2_000_00);
    assert!((b.savings_rate.unwrap() - 1_500.0 / 3_500.0).abs() < 1e-9);
    assert!((b.max_savings_rate.unwrap() - 2_000.0 / 3_500.0).abs() < 1e-9);
    assert!((b.savings_rate_without_bonus.unwrap() - 1_000.0 / 3_000.0).abs() < 1e-9);
}

#[test]
fn household_lines_are_split_by_income_when_one_person_is_selected() {
    let mut f = Fixture::new();
    f.household = vec![1, 2];
    f.persons = vec![2];
    f.profile.incomes = vec![
        income(Some(1), IncomeKind::Salary, 3_000_00, Frequency::Monthly),
        income(Some(2), IncomeKind::Salary, 1_000_00, Frequency::Monthly),
    ];
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 2_000_00)];
    let b = f.run().budget;
    assert_eq!(b.income_monthly_cents, 1_000_00);
    // 25 % of the household's rent
    assert_eq!(b.expenses_monthly_cents, 500_00);
}

#[test]
fn measured_savings_ignore_market_gains() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        2_000_00,
        Frequency::Monthly,
    )];
    // Livret: +€200/month.
    f.add(
        acc(1, AccountKind::LivretA, "LBP"),
        vec![
            val(1, "2025-01-01", 1_000_00, None),
            val(1, "2026-10-15", 3_000_00, None),
            val(1, "2026-11-15", 3_200_00, None),
        ],
    );
    // PEA: +€100 paid in, +€500 market rise in November.
    f.add(
        acc(2, AccountKind::Pea, "Bourso"),
        vec![
            val(2, "2025-01-01", 10_000_00, Some(10_000_00)),
            val(2, "2026-11-20", 10_600_00, Some(10_100_00)),
        ],
    );
    // Crypto without a paid-in amount: excluded if its value moves.
    f.add(
        acc(3, AccountKind::Crypto, "Coinbase"),
        vec![
            val(3, "2025-01-01", 1_000_00, None),
            val(3, "2026-11-20", 1_500_00, None),
        ],
    );
    let m = f.run().measured;
    let nov = m.months.iter().find(|x| x.month == "2026-11").unwrap();
    assert_eq!(nov.savings_cents, 300_00);
    assert!((nov.rate.unwrap() - 0.15).abs() < 1e-9);
    assert_eq!(m.excluded_accounts, vec!["compte 3".to_string()]);
    assert_eq!(m.months_known, 12);
}

#[test]
fn new_accounts_are_not_counted_as_savings() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::CurrentAccount, ""),
        vec![val(1, "2026-11-10", 5_000_00, None)],
    );
    let m = f.run().measured;
    assert!(m.months.iter().all(|x| x.unknown));
    assert_eq!(m.monthly_avg_cents, None);
}

fn flat(account_id: i64, loan: Option<Loan>, usage: Usage) -> Property {
    Property {
        account_id,
        property_type: PropertyType::Apartment,
        usage,
        address: String::new(),
        commune_code: String::new(),
        commune_name: String::new(),
        surface_m2: Some(50.0),
        purchase_date: d("2020-01-01"),
        purchase_price_cents: 200_000_00,
        notary_fees_cents: 0,
        agency_fees_cents: 0,
        works_cents: 0,
        share_pct: 50.0,
        loans: loan.into_iter().collect(),
        acquisition: Default::default(),
    }
}

#[test]
fn debt_and_wealth_with_a_half_owned_mortgaged_flat() {
    let mut f = Fixture::new();
    let loan = Loan::simple(160_000_00, 1.2, 300, d("2020-01-01"));
    let payment = loan.payment_cents();
    let remaining = loan.remaining_cents(d("2026-12-03"));
    f.properties.push(flat(1, Some(loan), Usage::MainResidence));
    f.add(
        acc(1, AccountKind::RealEstate, ""),
        vec![
            val(1, "2020-01-01", 200_000_00, None),
            val(1, "2026-01-01", 240_000_00, None),
        ],
    );
    f.weights.insert(1, 0.5);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        2_500_00,
        Frequency::Monthly,
    )];
    let i = f.run();
    assert_eq!(i.wealth.gross_cents, 120_000_00);
    assert_eq!(i.wealth.debt_cents, c(remaining as f64 * 0.5));
    assert_eq!(i.wealth.main_residence_net_cents, i.wealth.net_cents);
    // The property's monthly payment is picked up automatically, at 50 %.
    assert_eq!(i.budget.auto_loan_monthly_cents, c(payment as f64 * 0.5));
    assert_eq!(i.debt.monthly_payments_cents, c(payment as f64 * 0.5));
    assert!((i.debt.ratio.unwrap() - (payment as f64 * 0.5).round() / 2_500_00.0).abs() < 1e-9);
    assert!(i.debt.loan_to_value.unwrap() > 0.0);
    // The principal repaid counts as savings in the rate.
    let principal = i.budget.loan_principal_monthly_cents;
    assert!(principal > 0 && principal < c(payment as f64 * 0.5));
    // Main residence excluded from the "FIRE" net worth.
    assert_eq!(i.fire.assets_cents, 0);
}

#[test]
fn xirr_matches_a_simple_annual_return() {
    let flows = [(d("2024-01-01"), -1_000.0), (d("2025-01-01"), 1_050.0)];
    assert!((xirr(&flows).unwrap() - 0.05).abs() < 1e-3);
    // Intermediate contribution.
    let flows = [
        (d("2024-01-01"), -1_000.0),
        (d("2025-01-01"), -1_000.0),
        (d("2026-01-01"), 2_200.0),
    ];
    let r = xirr(&flows).unwrap();
    assert!(r > 0.06 && r < 0.07, "{r}");
    assert_eq!(xirr(&[(d("2024-01-01"), 100.0)]), None);
}

#[test]
fn irr_per_account_needs_a_year_of_history() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::Pea, ""),
        vec![
            val(1, "2025-12-03", 10_000_00, Some(10_000_00)),
            val(1, "2026-12-01", 11_000_00, Some(10_000_00)),
        ],
    );
    f.add(
        acc(2, AccountKind::Cto, ""),
        vec![val(2, "2026-06-01", 1_000_00, Some(1_000_00))],
    );
    let r = f.run().returns;
    let pea = r.accounts.iter().find(|a| a.account_id == 1).unwrap();
    assert!((pea.irr.unwrap() - 0.10).abs() < 0.002);
    assert_eq!(
        r.accounts.iter().find(|a| a.account_id == 2).unwrap().irr,
        None
    );
    assert!(r.expected_nominal.unwrap() > 0.06);
}

#[test]
fn fire_target_and_date() {
    assert_eq!(months_to_target(100.0, 50.0, 0.05, 0.0), Some(0));
    assert_eq!(months_to_target(0.0, 1_200.0, 0.0, 100.0), Some(12));
    assert_eq!(months_to_target(0.0, 1e12, 0.0, 1.0), None);

    let mut f = Fixture::new();
    f.age = Some(40);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_000_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 2_000_00)];
    f.add(
        acc(1, AccountKind::Pea, ""),
        vec![val(1, "2026-01-01", 300_000_00, Some(200_000_00))],
    );
    let fire = f.run().fire;
    assert_eq!(fire.annual_spending_cents, 24_000_00);
    assert_eq!(fire.target_cents, 600_000_00);
    assert!((fire.progress.unwrap() - 0.5).abs() < 1e-9);
    assert_eq!(fire.passive_income_monthly_cents, 1_000_00);
    assert_eq!(fire.monthly_savings_cents, 2_000_00);
    assert_eq!(fire.savings_source, SavingsSource::Declared);
    let m = fire.months_to_fire.unwrap();
    assert!(m > 36 && m < 120, "{m}");
    assert!(fire.months_saved_per_100.unwrap() >= 0);
    assert!(fire.coast_target_cents.unwrap() < 600_000_00);
}

#[test]
fn fire_counts_the_state_pension() {
    use crate::retirement::{Confidence, PensionPlan, PensionStream};
    let mut f = Fixture::new();
    f.age = Some(40);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_000_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 2_000_00)];
    f.add(
        acc(1, AccountKind::Pea, ""),
        vec![val(1, "2026-01-01", 300_000_00, Some(200_000_00))],
    );
    let without = f.run().fire;
    let stream = |start: &str, monthly: Cents| PensionStream {
        person_id: 1,
        start: d(start),
        monthly_net_cents: monthly,
        age_months: 64 * 12,
        confidence: Confidence::Statement,
    };
    // Planned retirement in 2050 with €1,500/month; less if one stops before.
    f.pensions = vec![PensionPlan {
        person_id: 1,
        planned: stream("2050-01-01", 1_500_00),
        if_stopping: (2026..2050)
            .map(|y| (y, stream("2053-01-01", 1_500_00 * (y - 2000) as i64 / 50)))
            .collect(),
    }];
    let fire = f.run().fire;
    assert_eq!(fire.target_without_pension_cents, 600_000_00);
    assert_eq!(fire.pension_monthly_cents, Some(1_500_00));
    assert!(fire.target_cents < 600_000_00, "{}", fire.target_cents);
    assert!(fire.months_to_fire.unwrap() < without.months_to_fire.unwrap());
    assert!(fire.target_at_fire_cents.is_some());
    assert!(fire.pension_at_fire_monthly_cents.unwrap() < 1_500_00);
    assert!(fire.coast_target_cents.unwrap() < without.coast_target_cents.unwrap());
}

#[test]
fn fees_ceilings_and_maturities() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::LifeInsurance, "Yomoni"),
        vec![val(1, "2026-01-01", 50_000_00, Some(40_000_00))],
    );
    f.add(
        acc(2, AccountKind::LivretA, "LBP"),
        vec![val(2, "2026-01-01", 22_950_00, None)],
    );
    f.add(
        acc(3, AccountKind::Pea, "Bourso"),
        vec![val(3, "2026-01-01", 20_000_00, Some(15_000_00))],
    );
    f.profile.accounts.insert(
        1,
        AccountMeta {
            annual_fee: Some(0.016),
            opened_on: Some(d("2019-03-01")),
            ..Default::default()
        },
    );
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        3_000_00,
        Frequency::Monthly,
    )];
    let i = f.run();
    let av = i.fees.accounts.iter().find(|l| l.account_id == 1).unwrap();
    assert_eq!(av.annual_cents, 800_00);
    assert!(!av.estimated);
    assert!(av.cost_20y_cents > 800_00 * 20);
    let livret_a = i
        .ceilings
        .accounts
        .iter()
        .find(|l| l.account_id == 2)
        .unwrap();
    assert!((livret_a.fill - 1.0).abs() < 1e-9);
    let pea = i
        .ceilings
        .accounts
        .iter()
        .find(|l| l.account_id == 3)
        .unwrap();
    assert!(pea.from_invested && pea.room_cents == 135_000_00);
    let m = i
        .ceilings
        .maturities
        .iter()
        .find(|m| m.account_id == 1)
        .unwrap();
    assert_eq!(m.matures_on, Some(d("2027-03-01")));
    assert!(!m.mature);
    // PER: 36,000 × 0.9 × 10 % = €3,240, raised to the €4,710 floor.
    assert_eq!(i.ceilings.per[0].ceiling_cents, 4_710_00);
    assert!(!i.ceilings.per[0].from_payslips);
    // Payslips: €80,000 of taxable net replace the budget's salary.
    f.salary_taxable.insert(1, 80_000_00);
    let per = f.run().ceilings.per;
    assert_eq!(per.len(), 1);
    assert!(per[0].from_payslips);
    assert_eq!(per[0].ceiling_cents, 7_200_00);
    // Self-employment invoices: €60,000 of professional income replace the budget line.
    f.profile.incomes.push(income(
        Some(1),
        IncomeKind::SelfEmployed,
        1_000_00,
        Frequency::Monthly,
    ));
    f.freelance_pro.insert(1, 60_000_00);
    let per = f.run().ceilings.per;
    assert!(per[0].from_invoices);
    assert_eq!(per[0].professional_income_cents, 80_000_00 + 60_000_00);
    f.freelance_pro.clear();
    assert!(i.insights.iter().any(|x| x.title.contains("Frais élevés")));
    assert!(i.insights.iter().any(|x| x.title.contains("au plafond")));
    assert!(i.insights.iter().any(|x| x.title.contains("cap fiscal")));
}

#[test]
fn emergency_runway_health_and_peers() {
    let mut f = Fixture::new();
    f.age = Some(35);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        3_000_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![
        expense(ExpenseKind::Housing, 1_000_00),
        expense(ExpenseKind::Leisure, 1_000_00),
    ];
    f.add(
        acc(1, AccountKind::CurrentAccount, "Bourso"),
        vec![val(1, "2026-01-01", 4_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::Pel, "Bourso"),
        vec![val(2, "2026-01-01", 10_000_00, None)],
    );
    let i = f.run();
    // PEL excluded from liquid assets.
    assert_eq!(i.emergency.liquid_cents, 4_000_00);
    assert!((i.emergency.months.unwrap() - 2.0).abs() < 1e-9);
    assert_eq!(i.emergency.gap_cents, 8_000_00);
    assert!((i.runway.financial_months.unwrap() - 14.0).abs() < 1e-9);
    let p = i.peers.unwrap();
    assert_eq!(p.bracket, "30 à 39 ans");
    assert!(i.health.score.is_some());
    assert!(
        i.insights
            .iter()
            .any(|x| x.title.contains("précaution trop faible"))
    );
}

#[test]
fn provision_envelopes_are_neither_emergency_nor_available() {
    let mut f = Fixture::new();
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 1_000_00)];
    f.add(
        acc(1, AccountKind::CurrentAccount, ""),
        vec![val(1, "2026-12-01", 2_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::LivretA, ""),
        vec![val(2, "2026-01-01", 5_000_00, None)],
    );
    // €300 of envelope on the savings account, €500 without a specific account (current account),
    // and €200 of the current account reserved for a project.
    f.provisions.insert(2, 300_00);
    f.provisions_unassigned = 500_00;
    f.reserved.insert(1, 200_00);
    let i = f.run();
    assert_eq!(i.emergency.provisions_cents, 800_00);
    assert_eq!(i.emergency.reserved_cents, 200_00);
    assert_eq!(i.emergency.liquid_cents, 7_000_00 - 1_000_00);
    assert_eq!(i.available.balance_cents, 2_000_00);
    assert_eq!(i.available.provisions_cents, 500_00);
    assert_eq!(i.available.projects_cents, 200_00);
    assert_eq!(i.available.available_cents, 1_300_00);
    assert_eq!(i.available.all_provisions_cents, 800_00);
}

#[test]
fn true_available_removes_outflows_due_this_month_and_urssaf() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::CurrentAccount, ""),
        vec![val(1, "2026-12-01", 2_000_00, None)],
    );
    // December 3rd: €900 rent on the 5th (upcoming) and €2,500 salary on the 28th:
    // only the outflow counts, not the expected inflow.
    let order = |label: &str, amount, day| crate::standing::StandingOrder {
        account_id: 1,
        label: label.into(),
        amount_cents: amount,
        first_date: d(&format!("2026-12-{day:02}")),
        ..Default::default()
    };
    f.standing = vec![order("Loyer", -900_00, 5), order("Salaire", 2_500_00, 28)];
    f.freelance_due = 150_00;
    let i = f.run();
    assert_eq!(i.available.balance_cents, 2_000_00);
    assert_eq!(i.available.upcoming_out_cents, 900_00);
    assert_eq!(i.available.urssaf_cents, 150_00);
    assert_eq!(i.available.available_cents, 2_000_00 - 900_00 - 150_00);
}

#[test]
fn money_reserved_for_projects_is_not_emergency_savings() {
    let mut f = Fixture::new();
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 1_000_00)];
    f.add(
        acc(1, AccountKind::LivretA, ""),
        vec![val(1, "2026-01-01", 5_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::Pel, ""),
        vec![val(2, "2026-01-01", 9_000_00, None)],
    );
    f.weights.insert(1, 0.5);
    f.reserved.insert(1, 2_000_00);
    f.reserved.insert(2, 9_000_00);
    let i = f.run();
    // Half of the savings account in scope: €2,500, of which €1,000 reserved; the PEL was not counted.
    assert_eq!(i.emergency.reserved_cents, 1_000_00);
    assert_eq!(i.emergency.liquid_cents, 1_500_00);
    assert_eq!(i.wealth.liquid_cents, 2_500_00);
}

#[test]
fn excluded_accounts_have_no_weight() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::CurrentAccount, ""),
        vec![val(1, "2026-01-01", 4_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::CurrentAccount, ""),
        vec![val(2, "2026-01-01", 6_000_00, None)],
    );
    f.weights.insert(2, 0.0);
    assert_eq!(f.run().wealth.net_cents, 4_000_00);
}

#[test]
fn euro_formatting() {
    assert_eq!(euros(1_234_567_89), "1\u{202f}234\u{202f}568 €");
    assert_eq!(euros(-50_00), "-50 €");
}

#[test]
fn profile_serde_defaults() {
    let p: FinanceProfile = serde_json::from_str("{}").unwrap();
    assert_eq!(p.withdrawal_rate, 0.04);
    assert_eq!(p.emergency_target_months, 6.0);
    p.validate().unwrap();
    let mut bad = p.clone();
    bad.withdrawal_rate = 0.5;
    assert!(bad.validate().is_err());
}

#[test]
fn every_account_kind_has_a_role() {
    // Every envelope is either bank savings, a market investment,
    // or real estate or a debt: none is forgotten by the indicators.
    for k in AccountKind::ALL {
        let roles = [
            k.is_cash(),
            k.is_market(),
            k == AccountKind::RealEstate,
            k == AccountKind::Credit,
        ];
        assert_eq!(roles.iter().filter(|r| **r).count(), 1, "{k:?}");
        if k.is_liquid() {
            assert!(k.is_cash(), "{k:?}");
        }
    }
    assert!(AccountKind::LivretJeune.is_liquid());
    assert!(!AccountKind::Pel.is_liquid());
    assert!(AccountKind::Scpi.is_market());
}

#[test]
fn consumer_credit_is_a_debt_not_a_negative_asset() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::LivretA, ""),
        vec![val(1, "2026-01-01", 10_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::Credit, ""),
        vec![val(2, "2026-01-01", -3_000_00, None)],
    );
    let w = f.run().wealth;
    assert_eq!(w.gross_cents, 10_000_00);
    assert_eq!(w.debt_cents, 3_000_00);
    assert_eq!(w.net_cents, 7_000_00);
}

#[test]
fn new_envelopes_count_in_savings_and_liquidity() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        3_000_00,
        Frequency::Monthly,
    )];
    let mut vals = vec![];
    for m in 1..=11 {
        vals.push(val(
            1,
            &format!("2026-{m:02}-01"),
            m as Cents * 100_00,
            None,
        ));
    }
    f.add(acc(1, AccountKind::LivretJeune, ""), vals);
    let ind = f.run();
    assert_eq!(ind.wealth.liquid_cents, 1_100_00);
    // €100 paid in each month on the Livret Jeune: measured savings.
    assert_eq!(ind.measured.monthly_avg_cents, Some(100_00));
    assert_eq!(ind.savings.source, Source::NetWorth);
    assert_eq!(ind.savings.monthly_cents, 100_00);
}

#[test]
fn savings_rate_falls_back_to_budget() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_000_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::Housing, 3_000_00)];
    let ind = f.run();
    assert_eq!(ind.savings.source, Source::Budget);
    assert!((ind.savings.rate.unwrap() - 0.25).abs() < 1e-9);
    assert_eq!(ind.expenses.source, Source::Budget);
    assert_eq!(ind.expenses.monthly_cents, 3_000_00);
}

#[test]
fn loan_interest_and_insurance_are_costs_principal_is_savings() {
    use crate::loan::{Insurance, InsuranceBase};
    let mut f = Fixture::new();
    let mut loan = Loan::simple(220_000_00, 3.4, 300, d("2025-03-05"));
    loan.insurance = Some(Insurance {
        rate_pct: 0.30,
        base: InsuranceBase::Initial,
        monthly_cents: None,
        borrowers: vec![],
    });
    let month = loan.month_at(d("2026-12-03"));
    // start of the loan: interest + insurance > principal repaid
    assert!(month.cost_cents() > month.principal_cents);
    f.properties.push(flat(1, Some(loan), Usage::MainResidence));
    f.add(
        acc(1, AccountKind::RealEstate, ""),
        vec![val(1, "2025-03-05", 260_000_00, None)],
    );
    f.weights.insert(1, 1.0);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_000_00,
        Frequency::Monthly,
    )];
    let i = f.run();
    // budget: the picked-up payment includes insurance; the principal goes back to savings
    assert_eq!(i.budget.auto_loan_monthly_cents, month.total_cents());
    assert_eq!(i.budget.loan_insurance_monthly_cents, 55_00);
    assert_eq!(i.budget.loan_interest_monthly_cents, month.interest_cents);
    let rate = i.budget.savings_rate.unwrap();
    let expected = (4_000_00 - month.total_cents() + i.budget.loan_principal_monthly_cents) as f64
        / 4_000_00.0;
    assert!((rate - expected).abs() < 1e-3, "{rate} {expected}");
    assert!((i.budget.loan_principal_monthly_cents - month.principal_cents).abs() <= 1);
    assert_eq!(i.debt.loans[0].insurance_cents, 55_00);

    // statements: the debited payment is an expense, but its principal part is added back
    f.add(
        acc(2, AccountKind::CurrentAccount, ""),
        vec![val(2, "2026-01-01", 1_000_00, None)],
    );
    for m in 6..=11 {
        let day = NaiveDate::from_ymd_opt(2026, m, 5).unwrap();
        f.operations.push(categorize::Operation {
            account_id: 2,
            date: day,
            label: "VIR SALAIRE".into(),
            counterparty: None,
            amount_cents: 4_000_00,
            category: None,
            splits: vec![],
            split: None,
            exceptional: false,
        });
        f.operations.push(categorize::Operation {
            account_id: 2,
            date: day,
            label: "ECHEANCE PRET 0012345".into(),
            counterparty: None,
            amount_cents: -month.total_cents(),
            category: None,
            splits: vec![],
            split: None,
            exceptional: false,
        });
    }
    let i = f.run();
    assert_eq!(i.savings.source, Source::Operations);
    assert!(i.savings.loan_principal_cents > 0);
    assert_eq!(
        i.savings.monthly_cents,
        4_000_00 - month.total_cents() + i.savings.loan_principal_cents
    );
}

#[test]
fn principal_repaid_on_a_home_left_out_does_not_feed_the_fire_assets() {
    let mut f = Fixture::new();
    f.age = Some(40);
    let loan = Loan::simple(220_000_00, 3.4, 300, d("2025-03-05"));
    let month = loan.month_at(d("2026-12-03"));
    f.properties.push(flat(1, Some(loan), Usage::MainResidence));
    f.add(
        acc(1, AccountKind::RealEstate, ""),
        vec![val(1, "2025-03-05", 260_000_00, None)],
    );
    f.weights.insert(1, 1.0);
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_000_00,
        Frequency::Monthly,
    )];
    // Savings of the budget: 4 000 − payment, plus the principal repaid.
    f.profile.savings_source = SavingsSource::Declared;
    let i = f.run();
    let principal = i.budget.loan_principal_monthly_cents;
    assert!((principal - month.principal_cents).abs() <= 1 && principal > 300_00);
    assert_eq!(
        i.budget.savings_capacity_monthly_cents,
        4_000_00 - month.total_cents()
    );
    // The home is not in the assets: what goes into it each month isn't either.
    assert_eq!(i.fire.assets_cents, 0);
    assert_eq!(i.fire.home_principal_monthly_cents, principal);
    assert_eq!(i.fire.monthly_savings_cents, 4_000_00 - month.total_cents());
    // Counted in the assets, its principal is savings like the rest.
    f.profile.fire_include_main_residence = true;
    let i = f.run();
    assert_eq!(i.fire.home_principal_monthly_cents, 0);
    assert_eq!(
        i.fire.monthly_savings_cents,
        4_000_00 - month.total_cents() + principal
    );
}

#[test]
fn ifi_scale_and_reduction() {
    use super::ifi_duty;
    assert_eq!(ifi_duty(1_200_000_00), 0);
    // due above €1,300,000 only (F138)
    assert_eq!(ifi_duty(1_300_000_00), 0);
    // €1,350,000: 2,500 + 350 − (17,500 − 16,875) = €2,225
    assert_eq!(ifi_duty(1_350_000_00), 2_225_00);
    // €2,000,000: 2,500 + 700,000 × 0.7 % = €7,400
    assert_eq!(ifi_duty(2_000_000_00), 7_400_00);
}

#[test]
fn pea_ceiling_on_highest_cumulative_and_global_per_holder() {
    let mut f = Fixture::new();
    // €120,000 paid in, then €30,000 withdrawn: €30,000 of room left, not €60,000
    f.add(
        acc(1, AccountKind::Pea, "Bourso"),
        vec![
            val(1, "2020-01-01", 130_000_00, Some(120_000_00)),
            val(1, "2026-01-01", 100_000_00, Some(90_000_00)),
        ],
    );
    let i = f.run();
    let pea = i
        .ceilings
        .accounts
        .iter()
        .find(|l| l.account_id == 1)
        .unwrap();
    assert_eq!(pea.used_cents, 120_000_00);
    assert_eq!(pea.room_cents, 30_000_00);
    // Full PEA and €50,000 PEA-PME for the same holder: €25,000 of room
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::Pea, "Bourso"),
        vec![val(1, "2026-01-01", 160_000_00, Some(150_000_00))],
    );
    f.add(
        acc(2, AccountKind::PeaPme, "Bourso"),
        vec![val(2, "2026-01-01", 55_000_00, Some(50_000_00))],
    );
    f.holders.insert(1, 1);
    f.holders.insert(2, 1);
    let i = f.run();
    let pme = i
        .ceilings
        .accounts
        .iter()
        .find(|l| l.account_id == 2)
        .unwrap();
    assert_eq!(pme.room_cents, 25_000_00);
    // Different holders: each has their own global ceiling
    f.holders.insert(2, 2);
    let i = f.run();
    let pme = i
        .ceilings
        .accounts
        .iter()
        .find(|l| l.account_id == 2)
        .unwrap();
    assert_eq!(pme.room_cents, 175_000_00);
}

#[test]
fn per_contributions_of_the_year_deducted_from_ceiling() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        3_000_00,
        Frequency::Monthly,
    )];
    f.add(
        acc(1, AccountKind::Per, "Linxea"),
        vec![
            val(1, "2025-12-31", 10_000_00, Some(10_000_00)),
            val(1, "2026-10-01", 13_000_00, Some(13_000_00)),
        ],
    );
    f.holders.insert(1, 1);
    let per = f.run().ceilings.per;
    assert_eq!(per[0].ceiling_cents, 4_710_00);
    assert_eq!(per[0].paid_this_year_cents, 3_000_00);
    assert_eq!(per[0].room_cents, 1_710_00);
}

/// A spouse without professional income keeps the floor (F34982): €5,400 on
/// €60,000 of taxable net, plus the floor, usable together by the couple.
#[test]
fn per_ceiling_of_a_spouse_without_income() {
    let mut f = Fixture::new();
    f.profile.incomes.clear();
    f.salary_taxable.insert(1, 60_000_00);
    f.persons = vec![1, 2];
    f.per_adults = vec![1, 2];
    let per = f.run().ceilings.per;
    let total: Cents = per.iter().map(|p| p.ceiling_cents).sum();
    assert_eq!(total, 5_400_00 + crate::rules::per_bounds(2026).0);
    // 2027 contributions: €5,400 + €4,806 = €10,206.
    let y2027 = crate::salary::per_ceiling(60_000_00, 2027) + crate::salary::per_ceiling(0, 2027);
    assert_eq!(y2027, 10_206_00);
    // The employer's match on a PER collectif is deducted from the ceiling.
    f.per_match.insert(1, 1_000_00);
    assert_eq!(f.run().ceilings.per[0].ceiling_cents, 4_400_00);
}

/// Above €148,750 the 10 % allowance is capped: one formula for every screen.
#[test]
fn per_ceiling_is_the_same_from_payslips_and_budget() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        15_000_00,
        Frequency::Monthly,
    )];
    let per = f.run().ceilings.per;
    let taxable = per[0].professional_income_cents;
    assert!(taxable > 148_750_00);
    assert_eq!(
        per[0].ceiling_cents,
        crate::salary::per_ceiling(taxable, 2026)
    );
}

#[test]
fn debt_ratio_computed_like_the_banks() {
    let mut f = Fixture::new();
    // €4,200 net paid, €300 withholding tax, €1,550 of monthly payments
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        4_200_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::Mortgage, 1_550_00)];
    f.withholding = 300_00;
    let d = f.run().debt;
    assert_eq!(d.income_monthly_cents, 4_500_00);
    assert!((d.ratio.unwrap() - 1_550.0 / 4_500.0).abs() < 1e-9);
    assert!(d.income_basis.contains("comme les banques"));
    // Rents counted at 70 %
    f.withholding = 0;
    f.profile.incomes.push(income(
        Some(1),
        IncomeKind::Rents,
        1_000_00,
        Frequency::Monthly,
    ));
    assert_eq!(f.run().debt.income_monthly_cents, 4_200_00 + 700_00);
}

#[test]
fn livrets_show_their_rate_not_an_irr() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::LivretA, "LBP"),
        vec![val(1, "2026-01-01", 10_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::CurrentAccount, "LBP"),
        vec![val(2, "2026-01-01", 1_000_00, None)],
    );
    f.add(
        acc(3, AccountKind::Pea, "Bourso"),
        vec![val(3, "2026-01-01", 1_000_00, Some(1_000_00))],
    );
    let r = f.run().returns;
    assert_eq!(
        r.livret_rates.len(),
        1,
        "neither current account nor PEA: {:?}",
        r.livret_rates
    );
    let l = &r.livret_rates[0];
    assert_eq!(l.account_id, 1);
    assert_eq!(
        l.rate,
        crate::passive::rates::livret_rate(AccountKind::LivretA, d("2026-12-03"), None).0
    );
    assert_eq!(l.source, crate::passive::rates::RateSource::Regulated);
}

#[test]
fn exceptional_expenses_stay_out_of_usual_spending() {
    let op = |date: &str, label: &str, cents: Cents, exceptional: bool| categorize::Operation {
        account_id: 1,
        date: d(date),
        label: label.into(),
        counterparty: None,
        amount_cents: cents,
        category: Some(categorize::OpCategory::Expense(ExpenseKind::Groceries)),
        splits: vec![],
        split: None,
        exceptional,
    };
    let mut ops: Vec<_> = ["2026-08-05", "2026-09-10", "2026-10-10", "2026-11-10"]
        .iter()
        .map(|d| op(d, "CARREFOUR", -500_00, false))
        .collect();
    ops.push(op("2026-11-20", "DARTY", -3_000_00, true));
    let w: std::collections::HashMap<i64, f64> = [(1, 1.0)].into();
    let s = categorize::spending(&ops, &w, &[], d("2026-12-05"), 6);
    assert_eq!(s.avg_expense_cents, 500_00);
    assert_eq!(s.avg_exceptional_cents, 750_00);
    let nov = s.months.iter().find(|m| m.month == "2026-11").unwrap();
    assert_eq!(nov.expense_cents, 500_00);
    assert_eq!(nov.exceptional_cents, 3_000_00);
}

/// Transaction on account 1 with its category already known.
fn sorted_op(date: &str, cents: Cents, cat: categorize::OpCategory) -> categorize::Operation {
    categorize::Operation {
        account_id: 1,
        date: d(date),
        label: "OPERATION".into(),
        counterparty: None,
        amount_cents: cents,
        category: Some(cat),
        splits: vec![],
        split: None,
        exceptional: false,
    }
}

fn months_2026() -> impl Iterator<Item = (i32, u32)> {
    std::iter::once((2025, 12)).chain((1..=11).map(|m| (2026, m)))
}

#[test]
fn exceptional_expenses_lower_the_savings_rate() {
    let salary = categorize::OpCategory::Income(IncomeKind::Salary);
    let food = categorize::OpCategory::Expense(ExpenseKind::Groceries);
    let mut f = Fixture::new();
    f.add(acc(1, AccountKind::CurrentAccount, ""), vec![]);
    for (y, m) in months_2026() {
        f.operations
            .push(sorted_op(&format!("{y}-{m:02}-02"), 3_000_00, salary));
        f.operations
            .push(sorted_op(&format!("{y}-{m:02}-10"), -2_000_00, food));
    }
    f.operations.push(categorize::Operation {
        exceptional: true,
        ..sorted_op("2026-06-15", -6_000_00, food)
    });
    let ind = f.run();
    // (36 000 − 24 000 − 6 000) / 36 000 = 16.7 %.
    assert_eq!(ind.savings.monthly_cents, 500_00);
    assert!((ind.savings.rate.unwrap() - 1.0 / 6.0).abs() < 1e-9);
    assert_eq!(ind.savings.exceptional_monthly_cents, 500_00);
    // A usual month is unchanged.
    assert_eq!(ind.expenses.monthly_cents, 2_000_00);
}

#[test]
fn history_starting_mid_month_does_not_lower_the_averages() {
    let food = categorize::OpCategory::Expense(ExpenseKind::Groceries);
    let mut ops = vec![sorted_op("2026-07-28", -100_00, food)];
    for m in 8..=11 {
        ops.push(sorted_op(&format!("2026-{m:02}-10"), -1_000_00, food));
    }
    let w: HashMap<i64, f64> = [(1, 1.0)].into();
    let s = categorize::spending(&ops, &w, &[], d("2026-12-05"), 12);
    assert_eq!(s.months.len(), 4);
    assert_eq!(s.avg_expense_cents, 1_000_00);
}

#[test]
fn debt_ratio_counts_a_consumer_credit_seen_in_the_transactions() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        6_353_15,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::Mortgage, 1_090_55)];
    f.add(acc(1, AccountKind::CurrentAccount, ""), vec![]);
    f.add(
        acc(2, AccountKind::Credit, ""),
        vec![val(2, "2026-01-01", -6_200_00, None)],
    );
    let credit = categorize::OpCategory::Expense(ExpenseKind::ConsumerCredit);
    for (y, m) in months_2026() {
        f.operations
            .push(sorted_op(&format!("{y}-{m:02}-05"), -320_00, credit));
    }
    let debt = f.run().debt;
    assert_eq!(debt.consumer_monthly_cents, 320_00);
    assert_eq!(debt.monthly_payments_cents, 1_410_55);
    // (1 090.55 + 320) / 6 353.15 = 22.2 %, €813 left under 35 %.
    assert!((debt.ratio.unwrap() - 0.222).abs() < 1e-3);
    assert_eq!(debt.extra_capacity_monthly_cents, Some(813_05));
    // All the debts, as in the net worth.
    assert_eq!(debt.remaining_cents, 6_200_00);
    let line = debt.loans.iter().find(|l| l.account_id == 2).unwrap();
    assert_eq!(line.monthly_cents, 320_00);
    // 6 200 / 320: 20 payments left.
    assert_eq!(line.end_date, Some(d("2028-08-03")));
}

#[test]
fn a_property_received_is_not_savings() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        3_000_00,
        Frequency::Monthly,
    )];
    f.add(
        acc(1, AccountKind::LivretA, ""),
        vec![
            val(1, "2025-12-01", 1_000_00, None),
            val(1, "2026-10-20", 1_700_00, None),
        ],
    );
    f.add(
        acc(5, AccountKind::RealEstate, ""),
        vec![val(5, "2026-10-12", 126_000_00, None)],
    );
    let mut p = flat(5, None, Usage::MainResidence);
    p.purchase_date = d("2026-10-12");
    p.purchase_price_cents = 126_000_00;
    p.acquisition = crate::realestate::Acquisition::Donation;
    f.properties.push(p);
    let m = f.run().measured;
    let oct = m.months.iter().find(|m| m.month == "2026-10").unwrap();
    assert_eq!(oct.savings_cents, 700_00);
    assert_eq!(oct.received_cents, 126_000_00);
    assert_eq!(m.last_12m_cents, 700_00);
}

#[test]
fn a_deferred_loan_adds_up_with_the_consumer_credit() {
    let mut f = Fixture::new();
    f.profile.incomes = vec![income(
        Some(1),
        IncomeKind::Salary,
        6_000_00,
        Frequency::Monthly,
    )];
    f.profile.expenses = vec![expense(ExpenseKind::ConsumerCredit, 320_00)];
    f.add(
        acc(1, AccountKind::RealEstate, ""),
        vec![val(1, "2025-12-01", 200_000_00, None)],
    );
    // €30 000 at 0 % over 20 years, 5 of them deferred: 180 payments of €166.67.
    let mut ptz = crate::loan::Loan::simple(30_000_00, 0.0, 240, d("2025-12-01"));
    ptz.deferral = crate::loan::Deferral::Total;
    ptz.deferral_months = 60;
    let mut p = flat(1, None, Usage::MainResidence);
    p.loans = vec![ptz];
    f.properties.push(p);
    let debt = f.run().debt;
    assert_eq!(debt.monthly_payments_cents, 320_00);
    assert_eq!(debt.deferred[0].monthly_cents, 166_67);
    assert_eq!(debt.peak_payments_cents, 486_67);
    assert_eq!(debt.extra_capacity_monthly_cents, Some(2_100_00 - 486_67));
    // Today 320 / 6 000 = 5.3 %; once the PTZ is repaid, 486.67 / 6 000 = 8.1 %.
    assert!((debt.ratio.unwrap() - 320.0 / 6_000.0).abs() < 1e-9);
    assert!((debt.peak_ratio.unwrap() - 486.67 / 6_000.0).abs() < 1e-9);
}

/// One life-insurance allowance per tax household, shared between its contracts.
#[test]
fn life_insurance_allowance_is_shared_by_the_contracts() {
    let mut f = Fixture::new();
    for id in [1, 2] {
        f.add(
            acc(id, AccountKind::LifeInsurance, "Assureur"),
            vec![val(id, "2026-01-01", 50_000_00, Some(40_000_00))],
        );
        f.holders.insert(id, 1);
        f.profile.accounts.insert(
            id,
            AccountMeta {
                opened_on: Some(d("2015-03-01")),
                ..Default::default()
            },
        );
    }
    let w = f.run().ceilings.life_insurance;
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].withdrawal_cents, w[0].gains_cents), (23_000_00, 4_600_00));
    // Joint taxation: €9,200 for both spouses' contracts together.
    f.persons = vec![1, 2];
    f.household = vec![1, 2];
    f.holders.insert(2, 2);
    f.facts.tax_household = HashMap::from([(2, 1)]);
    f.facts.joint_household = Some(1);
    let w = f.run().ceilings.life_insurance;
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].withdrawal_cents, w[0].gains_cents), (46_000_00, 9_200_00));
    // Unmarried couple: an allowance each.
    f.facts = HouseholdFacts::default();
    let w = f.run().ceilings.life_insurance;
    assert_eq!(w.len(), 2);
    assert!(w.iter().all(|w| w.withdrawal_cents == 23_000_00 && !w.joint));
}

/// Deposit guarantee: €100,000 per person and per bank, joint accounts split equally.
#[test]
fn deposit_guarantee_is_counted_per_person() {
    let over = |f: &Fixture| f.run().diversification.institutions[0].over_guarantee;
    let mut f = Fixture::new();
    f.persons = vec![1, 2];
    f.household = vec![1, 2];
    f.add(
        acc(1, AccountKind::OtherSavingsAccount, "Banque"),
        vec![val(1, "2026-01-01", 150_000_00, None)],
    );
    f.facts.owners.insert(1, vec![1, 2]);
    assert!(!over(&f));
    // The same amount held by one person.
    f.facts.owners.insert(1, vec![1]);
    assert!(over(&f));
    assert!(f.run().insights.iter().any(|i| i.title.contains("par personne")));
    // €75,000 each, plus €30,000 of cash on one's PEA in the same bank.
    f.facts.owners.insert(1, vec![1, 2]);
    f.add(
        acc(2, AccountKind::Pea, "Banque"),
        vec![val(2, "2026-01-01", 60_000_00, Some(50_000_00))],
    );
    f.facts.owners.insert(2, vec![1]);
    assert!(!over(&f));
    f.facts.cash.insert(2, 30_000_00);
    assert!(over(&f));
    // Livret A, LDDS, LEP: their own guarantee.
    let mut f = Fixture::new();
    f.holders = HashMap::from([(1, 1), (2, 1)]);
    f.add(
        acc(1, AccountKind::CurrentAccount, "Banque"),
        vec![val(1, "2026-01-01", 90_000_00, None)],
    );
    f.add(
        acc(2, AccountKind::LivretA, "Banque"),
        vec![val(2, "2026-01-01", 23_000_00, None)],
    );
    assert!(!over(&f));
}

/// PEA of an adult child attached to their parents' tax household: €20,000.
#[test]
fn pea_of_an_attached_child() {
    let mut f = Fixture::new();
    f.add(
        acc(1, AccountKind::Pea, "Banque"),
        vec![val(1, "2026-01-01", 16_000_00, Some(15_000_00))],
    );
    f.holders.insert(1, 7);
    f.facts.attached_children.insert(7);
    let c = &f.run().ceilings.accounts[0];
    assert_eq!((c.limit_cents, c.room_cents, c.attached_child), (20_000_00, 5_000_00, true));
}
