use std::collections::HashMap;

use super::*;
use crate::finance::profile::{Frequency, IncomeLine};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn acc(id: i64, kind: AccountKind) -> Account {
    Account {
        id,
        name: format!("compte {id}"),
        institution: "Banque".into(),
        kind,
        currency: "EUR".into(),
        archived: false,
        created_at: String::new(),
        link_id: None,
    }
}

fn val(account_id: i64, date: &str, value: Cents) -> Valuation {
    Valuation {
        id: 0,
        account_id,
        date: d(date),
        value_cents: value,
        source: "manual".into(),
        invested_cents: None,
    }
}

fn op(account_id: i64, date: &str, label: &str, amount: Cents) -> Operation {
    Operation {
        account_id,
        date: d(date),
        label: label.into(),
        counterparty: None,
        amount_cents: amount,
        category: None,
        splits: vec![],
        split: None,
        exceptional: false,
    }
}

fn div(account_id: i64, date: &str, net: Cents, tax: Cents) -> SecTx {
    SecTx {
        id: 0,
        account_id,
        isin: "FR0000120271".into(),
        name: "TotalEnergies".into(),
        date: d(date),
        kind: TxKind::Dividend,
        quantity: 10.0,
        unit_price: None,
        gross_cents: Some(net + tax),
        fees_cents: 0,
        tax_cents: tax,
        net_cents: net,
        reference: String::new(),
        source: "test".into(),
    }
}

struct F {
    accounts: Vec<Account>,
    valuations: Vec<Valuation>,
    operations: Vec<Operation>,
    categories: Vec<OpCategory>,
    sec_txs: Vec<SecTx>,
    profile: FinanceProfile,
    weights: HashMap<i64, f64>,
    today: NaiveDate,
    expenses: Cents,
    tmi: f64,
}

impl F {
    fn new(today: &str) -> Self {
        Self {
            accounts: vec![],
            valuations: vec![],
            operations: vec![],
            categories: vec![],
            sec_txs: vec![],
            profile: FinanceProfile::default(),
            weights: HashMap::new(),
            today: d(today),
            expenses: 2_000_00,
            tmi: 0.0,
        }
    }
    fn account(&mut self, id: i64, kind: AccountKind) {
        self.accounts.push(acc(id, kind));
        self.weights.insert(id, 1.0);
    }
    fn op(&mut self, o: Operation, cat: OpCategory) {
        self.operations.push(o);
        self.categories.push(cat);
    }
    fn run(&self) -> Report {
        report(&Inputs {
            accounts: &self.accounts,
            valuations: &self.valuations,
            operations: &self.operations,
            categories: &self.categories,
            properties: &[],
            sec_txs: &self.sec_txs,
            profile: &self.profile,
            weights: &self.weights,
            persons: &[1],
            today: self.today,
            expenses_monthly_cents: self.expenses,
            fire_possible_monthly_cents: 0,
            fire_target_cents: 0,
            fire_progress: None,
            tmi: self.tmi,
        })
    }
}

fn year(r: &Report, y: i32) -> &Year {
    r.years.iter().find(|x| x.year == y).unwrap()
}

#[test]
fn livret_a_interest_follows_rate_changes_by_quinzaine() {
    let mut f = F::new("2026-03-10");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2024-12-31", 10_000_00));
    let r = f.run();
    // 2025: 2 quinzaines at 3%, 12 at 2.4%, 10 at 1.7%.
    let expected: f64 = 10_000_00.0 * (2.0 * 0.03 + 12.0 * 0.024 + 10.0 * 0.017) / 24.0;
    assert_eq!(
        year(&r, 2025).split.interest_cents,
        expected.round() as Cents
    );
    assert!(!year(&r, 2025).partial);
    // Next 12 months at today's rate (1.5% in March 2026).
    assert_eq!(r.next_12m.interest_cents, 150_00);
    assert_eq!(r.livrets[0].rate_source, RateSource::Regulated);
}

#[test]
fn deposit_waits_for_next_quinzaine_and_withdrawal_loses_current_one() {
    let base = |deposit_day: &str, amount: Cents| {
        let mut f = F::new("2026-01-20");
        f.account(1, AccountKind::Ldds);
        f.valuations.push(val(1, "2025-12-31", 0));
        f.op(
            op(1, "2025-01-01", "VIR SOLDE INITIAL", 5_000_00),
            OpCategory::Internal,
        );
        f.op(op(1, deposit_day, "VIR", amount), OpCategory::Internal);
        // The anchor: the balance on 31/12/2025.
        f.valuations[0].value_cents = 5_000_00 + amount;
        f.run()
    };
    let on_15 = year(&base("2025-03-15", 2_400_00), 2025)
        .split
        .interest_cents;
    let on_16 = year(&base("2025-03-16", 2_400_00), 2025)
        .split
        .interest_cents;
    // One quinzaine apart: €2,400 × 2.4% ÷ 24 = €2.40.
    assert_eq!(on_15 - on_16, 2_40);
    let out_15 = year(&base("2025-03-15", -2_400_00), 2025)
        .split
        .interest_cents;
    let out_16 = year(&base("2025-03-16", -2_400_00), 2025)
        .split
        .interest_cents;
    // Withdrawing on the 16th rather than the 15th keeps the 1st–15th quinzaine.
    assert_eq!(out_16 - out_15, 2_40);
}

#[test]
fn bank_statement_interest_wins_over_estimate() {
    let mut f = F::new("2026-02-01");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2026-01-31", 10_215_00));
    f.op(op(1, "2024-12-01", "VIR", 10_000_00), OpCategory::Internal);
    f.op(
        op(1, "2025-12-31", "INTERETS 2025", 215_00),
        OpCategory::Unknown,
    );
    let r = f.run();
    let y = year(&r, 2025);
    assert_eq!(y.split.interest_cents, 215_00);
    assert!(y.interest_from_bank);
    assert_eq!(r.livrets[0].last_year_paid_cents, Some(215_00));
    // Months: the estimated shape, rescaled to the statement.
    let sum: Cents = r
        .months
        .iter()
        .filter(|m| m.month.starts_with("2025"))
        .map(|m| m.split.interest_cents)
        .sum();
    assert!((sum - 215_00).abs() <= 12);
}

#[test]
fn dividends_from_notices_are_not_counted_twice() {
    let mut f = F::new("2026-06-30");
    f.account(2, AccountKind::Pea);
    f.account(3, AccountKind::CurrentAccount);
    f.sec_txs.push(div(2, "2026-05-28", 85_00, 0));
    f.sec_txs.push(div(2, "2025-09-15", 40_00, 0));
    // The same dividend seen on the PEA statement: already counted.
    f.op(
        op(2, "2026-05-29", "DIVIDENDE TOTALENERGIES", 85_00),
        OpCategory::Income(IncomeKind::Dividends),
    );
    // A dividend on an account without notices: counted.
    f.op(
        op(3, "2026-04-10", "DIVIDENDE AIR LIQUIDE", 30_00),
        OpCategory::Income(IncomeKind::Dividends),
    );
    let r = f.run();
    assert_eq!(r.dividends.source, Source::Operations);
    assert_eq!(r.dividends.last_12m_cents, 155_00);
    assert_eq!(r.next_12m.dividends_cents, 155_00);
    // End of 2026 estimated using September 2025.
    assert_eq!(year(&r, 2026).split.dividends_cents, 85_00 + 30_00 + 40_00);
    assert_eq!(year(&r, 2026).done_cents, 115_00);
}

/// SCPI distributions are received gross and taxed as rental income.
#[test]
fn scpi_distributions_are_taxed_like_rents() {
    let mut f = F::new("2026-06-30");
    f.account(3, AccountKind::CurrentAccount);
    f.op(
        op(3, "2026-04-10", "VIR SCPI PIERRE T1", 100_00),
        OpCategory::Income(IncomeKind::Dividends),
    );
    f.tmi = 0.30;
    let r = f.run();
    assert_eq!(r.next_12m.dividends_cents, 100_00);
    assert_eq!(r.next_12m_after_tax.dividends_cents, 52_80);
}

#[test]
fn rents_from_operations_then_budget() {
    let mut f = F::new("2026-06-30");
    f.account(3, AccountKind::CurrentAccount);
    for m in 1..=6 {
        f.op(
            op(3, &format!("2026-{m:02}-05"), "VIR M DUPONT", 800_00),
            OpCategory::Income(IncomeKind::Rents),
        );
    }
    let r = f.run();
    assert_eq!(r.rents.source, Source::Operations);
    assert_eq!(r.rents.last_12m_cents, 4_800_00);
    assert_eq!(r.rents.monthly_cents, 400_00);
    assert_eq!(r.rents.lines[0].label, "VIR M DUPONT");
    // €400/month against €2,000 of expenses, gross.
    assert!((r.coverage_gross.unwrap() - 0.2).abs() < 1e-9);
    // After 20% charges and micro-foncier (0% bracket: 17.2% on 70%):
    // 400 × (0.8 − 0.7 × 0.172) = €271.84 per month
    assert!(
        (r.coverage.unwrap() - 271.84 / 2_000.0).abs() < 1e-4,
        "{:?}",
        r.coverage
    );
    // 30% bracket: 400 × (0.8 − 0.7 × 0.472) = €187.84 per month
    let mut t = F::new("2026-06-30");
    t.account(3, AccountKind::CurrentAccount);
    for m in 1..=6 {
        t.op(
            op(3, &format!("2026-{m:02}-05"), "VIR M DUPONT", 800_00),
            OpCategory::Income(IncomeKind::Rents),
        );
    }
    t.tmi = 0.30;
    let r30 = t.run();
    assert_eq!(
        r30.next_12m_after_tax.rents_cents,
        (4_800_00.0_f64 * (0.8 - 0.7 * 0.472)).round() as Cents
    );

    let mut g = F::new("2026-06-30");
    g.profile.incomes.push(IncomeLine {
        id: String::new(),
        person_id: None,
        label: "Studio".into(),
        kind: IncomeKind::Rents,
        amount_cents: 600_00,
        frequency: Frequency::Monthly,
        from_payslips: false,
        from_invoices: false,
    });
    let r = g.run();
    assert_eq!(r.rents.source, Source::Budget);
    assert_eq!(r.next_12m.rents_cents, 7_200_00);
    assert_eq!(year(&r, 2026).split.rents_cents, 7_200_00);
}

#[test]
fn scope_weight_applies_to_every_source() {
    let mut f = F::new("2026-03-10");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2025-12-31", 10_000_00));
    f.weights.insert(1, 0.5);
    let r = f.run();
    assert_eq!(r.livrets[0].balance_cents, 5_000_00);
    assert_eq!(r.next_12m.interest_cents, 75_00);
}

#[test]
fn quinzaine_dates_and_tips() {
    assert_eq!(next_quinzaine(d("2026-12-05")), d("2026-12-16"));
    assert_eq!(next_quinzaine(d("2026-12-16")), d("2027-01-01"));
    let mut f = F::new("2026-12-05");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2026-01-01", 1_000_00));
    let r = f.run();
    assert_eq!(r.deposit_by, d("2026-12-15"));
    assert!(r.tips[0].title.contains("15 décembre"));
}

#[test]
fn regulated_rates() {
    assert_eq!(rates::lep_rate(d("2023-03-01")), 0.061);
    assert_eq!(rates::lep_rate(d("2026-12-01")), 0.025);
    // Past rates from the Banque de France series (Livret A + 0.5 point until 2020):
    // 1.75 % from August 2013, 1.50 % from August 2014, 1.25 % from August 2015.
    assert_eq!(rates::lep_rate(d("2014-01-15")), 0.0175);
    assert_eq!(rates::lep_rate(d("2014-09-01")), 0.015);
    assert_eq!(rates::lep_rate(d("2015-09-01")), 0.0125);
    assert_eq!(rates::lep_rate(d("2019-12-31")), 0.0125);
    assert_eq!(rates::lep_rate(d("2008-09-01")), 0.045);
    assert_eq!(rates::cel_rate(d("2023-03-01")), 0.02);
    let meta = crate::finance::profile::AccountMeta {
        opened_on: Some(d("2010-05-01")),
        ..Default::default()
    };
    assert_eq!(
        livret_rate(AccountKind::Pel, d("2026-01-01"), Some(&meta)),
        (0.025, RateSource::AtOpening)
    );
    let recent = crate::finance::profile::AccountMeta {
        opened_on: Some(d("2011-06-01")),
        ..Default::default()
    };
    // PEL over 15 years old: ordinary savings account, assumed bank rate and taxed interest
    assert_eq!(
        livret_rate(AccountKind::Pel, d("2026-07-01"), Some(&recent)),
        (rates::DEFAULT_OTHER_RATE, RateSource::Assumed)
    );
    assert_eq!(
        rates::tax_rate(AccountKind::Pel, Some(d("2011-06-01")), d("2026-07-01")),
        PFU_LIVRET
    );
    assert_eq!(
        rates::tax_rate(AccountKind::Pel, Some(d("2011-06-01")), d("2026-05-01")),
        PFU_PEL
    );
    assert_eq!(
        livret_rate(AccountKind::OtherSavingsAccount, d("2026-01-01"), None),
        (rates::DEFAULT_OTHER_RATE, RateSource::Assumed)
    );
    assert_eq!(
        rates::tax_rate(AccountKind::OtherSavingsAccount, None, d("2026-01-01")),
        PFU_LIVRET
    );
    assert_eq!(
        rates::tax_rate(AccountKind::Lep, None, d("2026-01-01")),
        0.0
    );
}

/// Official rates excluding the State premium (F16140) and the examples of the
/// professional audit of 01/01/2027.
#[test]
fn pel_rates_by_opening_date() {
    use rates::pel_rate;
    for (opened, rate) in [
        ("1999-07-01", 0.0261),
        ("2000-06-01", 0.0327),
        ("2003-07-31", 0.0327),
        ("2008-03-01", 0.025),
        ("2015-01-31", 0.025),
        ("2015-02-01", 0.02),
        ("2016-03-01", 0.015),
        ("2020-05-01", 0.01),
        ("2023-06-01", 0.02),
        ("2024-03-01", 0.0225),
        ("2025-03-01", 0.0175),
        ("2026-12-31", 0.02),
        ("2027-01-05", 0.025),
    ] {
        assert_eq!(pel_rate(d(opened)), Some(rate), "{opened}");
    }
    assert_eq!(pel_rate(d("1999-06-30")), None);
    let interest = |balance: f64, opened| balance * pel_rate(d(opened)).unwrap();
    assert_eq!(interest(10_000.0, "2027-01-05"), 250.0);
    assert_eq!(interest(30_000.0, "2008-03-01"), 750.0);
}

/// PEL opened before 2018: income tax from the 13th year.
#[test]
fn old_pel_pays_income_tax_after_twelve_years() {
    let tax = |opened, on| {
        let interest = 40_000.0 * rates::pel_rate(d(opened)).unwrap();
        interest * rates::tax_rate(AccountKind::Pel, Some(d(opened)), d(on))
    };
    assert!((tax("2009-04-01", "2027-01-01") - 300.0).abs() < 1e-9);
    assert!((tax("2009-04-01", "2021-03-31") - 172.0).abs() < 1e-9);
    assert!((tax("2009-04-01", "2021-04-01") - 300.0).abs() < 1e-9);
    // No such limit for a CEL.
    assert_eq!(rates::tax_rate(AccountKind::Cel, Some(d("2009-04-01")), d("2027-01-01")), 0.172);
}

#[test]
fn calendar_of_upcoming_income() {
    let mut f = F::new("2026-03-10");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2025-12-31", 10_000_00));
    f.account(2, AccountKind::Pea);
    f.sec_txs.push(div(2, "2025-06-02", 120_00, 0));
    // Older than 12 months: not expected again.
    f.sec_txs.push(div(2, "2024-06-03", 100_00, 0));
    f.account(3, AccountKind::CurrentAccount);
    for m in ["2025-12-05", "2026-01-05", "2026-02-05", "2026-03-05"] {
        f.op(
            op(3, m, "LOYER PARKING", 85_00),
            OpCategory::Income(IncomeKind::Rents),
        );
    }
    let r = f.run();
    let kinds: Vec<(UpcomingKind, NaiveDate, Cents, bool)> = r
        .upcoming
        .iter()
        .map(|u| (u.kind, u.date, u.amount_cents, u.monthly))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (UpcomingKind::Rent, d("2026-04-05"), 85_00, true),
            (UpcomingKind::Dividend, d("2026-06-02"), 120_00, false),
            (
                UpcomingKind::Interest,
                d("2026-12-31"),
                r.livrets[0].this_year_cents,
                false
            ),
        ]
    );
    assert!(r.livrets[0].this_year_cents > 0);
}

#[test]
fn calendar_interest_is_net_of_tax_for_a_pel() {
    let mut f = F::new("2026-03-10");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2025-12-31", 10_000_00));
    f.account(2, AccountKind::Pel);
    f.valuations.push(val(2, "2025-12-31", 10_000_00));
    let r = f.run();
    let gross: Cents = r.livrets.iter().map(|l| l.this_year_cents).sum();
    let pel = r
        .livrets
        .iter()
        .find(|l| l.kind == AccountKind::Pel)
        .unwrap();
    assert!(pel.tax_rate > 0.0);
    let line = r
        .upcoming
        .iter()
        .find(|u| u.kind == UpcomingKind::Interest)
        .unwrap();
    let expected = gross - (pel.this_year_cents as f64 * pel.tax_rate).round() as Cents;
    assert!((line.amount_cents - expected).abs() <= 1);
}

#[test]
fn projection_follows_calendar_years() {
    // 1 January: nothing earned yet, the whole year is ahead.
    let mut f = F::new("2027-01-01");
    f.account(1, AccountKind::LivretA);
    f.valuations.push(val(1, "2026-06-01", 50_000_00));
    f.account(3, AccountKind::CurrentAccount);
    for m in 1..=12 {
        f.op(
            op(3, &format!("2026-{m:02}-05"), "VIR M DUPONT", 85_00),
            OpCategory::Income(IncomeKind::Rents),
        );
    }
    let r = f.run();
    assert_eq!(r.livrets[0].earned_ytd_cents, 0);
    // January's rent has not come in yet: twelve rents are still expected.
    assert_eq!(year(&r, 2027).split.rents_cents, 1_020_00);
    let this_year = r.livrets[0].this_year_cents;
    let next = r.projection[0].split;
    assert_eq!(r.projection[0].year, 2028);
    // Interest credited on 31 December 2027 earns interest in 2028.
    let expected = (50_000_00 + this_year) as f64 * r.livrets[0].rate;
    assert!((next.interest_cents as f64 - expected).abs() <= 1.0);
    // Rents follow inflation from the first projected year.
    let rents = 1_020_00.0 * (1.0 + r.inflation);
    assert!((next.rents_cents as f64 - rents).abs() <= 1.0);
}
