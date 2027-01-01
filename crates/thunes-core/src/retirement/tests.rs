use std::collections::BTreeMap;

use chrono::NaiveDate;

use super::*;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn ctx(birth: NaiveDate) -> Context {
    Context {
        birth: Some(birth),
        today: d(2026, 12, 5),
        inflation: 0.02,
        ..Context::default()
    }
}

fn salaried_since(ctx: &mut Context, from: i32, gross: i64) {
    for y in from..2026 {
        ctx.payslip_years.insert(y, (gross, 12));
    }
    ctx.payslip_trailing_gross = Some(gross);
}

#[test]
fn young_employee_from_payslips() {
    let mut c = ctx(d(1990, 6, 15));
    salaried_since(&mut c, 2013, 45_000_00);
    let rec = Record {
        person_id: 1,
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert_eq!(e.legal_age_months, 64 * 12);
    assert_eq!(e.required_quarters, 172);
    assert_eq!(e.quarters_now, 13 * 4);
    assert_eq!(e.quarters_source, "bulletins");
    assert_eq!(e.confidence, Confidence::Approximate);
    // Career started at 23: 172 quarters around 65 (4 quarters credited from March).
    assert!(
        e.full_rate_age_months >= 64 * 12 && e.full_rate_age_months <= 67 * 12,
        "{}",
        e.full_rate_age_months
    );
    assert!(e.chosen.full_rate);
    // €45,000 gross: roughly €2,000 to €2,600 net per month.
    assert!(
        (1_900_00..=2_700_00).contains(&e.chosen.net_cents),
        "{}",
        e.chosen.net_cents
    );
    assert!(e.chosen.complementary_gross_cents > 0);
    // Basic pension capped at 50% of the PASS.
    assert!(e.chosen.base_gross_cents <= 48_060_00 / 2 / 12 + 1);
    let r = e.replacement_rate.unwrap();
    assert!((0.55..0.9).contains(&r), "{r}");
    // Retiring at the legal age: décote, and less than at the full rate.
    let at_legal = &e.claims[0];
    assert_eq!(at_legal.age_months, 64 * 12);
    assert!(at_legal.decote_quarters > 0);
    assert!(at_legal.net_cents < e.chosen.net_cents);
    // Retiring later (surcote) pays more.
    let at_67 = e.claims.iter().find(|c| c.age_months == 67 * 12).unwrap();
    assert!(at_67.net_cents > e.chosen.net_cents);
}

#[test]
fn statement_quarters_and_points_take_over() {
    let mut c = ctx(d(1980, 3, 1));
    salaried_since(&mut c, 2024, 40_000_00);
    let rec = Record {
        person_id: 1,
        statement_date: Some(d(2025, 4, 10)),
        quarters: Some(88),
        agirc_arrco_points: Some(4_200.0),
        incomes: (2003..2025)
            .map(|y| YearIncome {
                year: y,
                income_cents: 30_000_00,
                quarters: Some(4),
            })
            .collect(),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    // 88 on the statement (up to end of 2024) + 4 for 2025 (payslips).
    assert_eq!(e.quarters_now, 92);
    assert_eq!(e.quarters_source, "relevé");
    let pts = e.agirc_arrco_points_now.unwrap();
    assert!(pts > 4_200.0 && pts < 4_400.0, "{pts}");
    assert_eq!(e.confidence, Confidence::Statement);
    assert!(e.missing.iter().all(|m| m.field != "statement"));
}

#[test]
fn stopping_early_costs_decote() {
    let c = ctx(d(1966, 5, 20));
    let rec = Record {
        person_id: 1,
        status: Status::NotWorking,
        statement_date: Some(d(2026, 2, 1)),
        quarters: Some(140),
        incomes: (1990..2022)
            .map(|y| YearIncome {
                year: y,
                income_cents: 25_000_00,
                quarters: Some(4),
            })
            .collect(),
        agirc_arrco_points: Some(6_000.0),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert_eq!(e.legal_age_months, 63 * 12 + 3);
    let first = &e.claims[0];
    assert_eq!(first.age_months, 63 * 12 + 3);
    // 32 quarters missing, but only 15 until age 67.
    assert_eq!(first.decote_quarters, 15);
    // Without earning anything more, the full rate only comes at 67.
    assert_eq!(e.full_rate_age_months, 67 * 12);
    assert!(e.chosen.full_rate);
    // Agirc-Arrco: 6,000 points × €1.4587.
    assert_eq!(
        e.chosen.complementary_gross_cents,
        (6_000.0 * AGIRC_ARRCO_POINT_VALUE / 12.0 * 100.0).round() as i64
    );
}

#[test]
fn official_estimate_calibrates_other_ages() {
    let mut c = ctx(d(1970, 1, 10));
    salaried_since(&mut c, 1994, 38_000_00);
    let base = Record {
        person_id: 1,
        quarters: Some(124),
        statement_date: Some(d(2026, 1, 15)),
        ..Record::default()
    };
    let plain = estimate(&base, &c).unwrap();
    let rec = Record {
        official: vec![OfficialEstimate {
            age_months: 64 * 12,
            monthly_cents: 2_100_00,
            gross: false,
        }],
        ..base
    };
    let e = estimate(&rec, &c).unwrap();
    let at64 = e.claims.iter().find(|c| c.age_months == 64 * 12).unwrap();
    assert_eq!(at64.net_cents, 2_100_00);
    assert!(at64.official);
    assert_eq!(e.confidence, Confidence::Official);
    let k = e.calibration.unwrap();
    let plain67 = plain
        .claims
        .iter()
        .find(|c| c.age_months == 67 * 12)
        .unwrap()
        .net_cents as f64;
    let cal67 = e
        .claims
        .iter()
        .find(|c| c.age_months == 67 * 12)
        .unwrap()
        .net_cents as f64;
    assert!((cal67 / plain67 - k).abs() < 0.01);
}

#[test]
fn civil_servant_base() {
    let c = ctx(d(1975, 9, 1));
    let rec = Record {
        person_id: 1,
        status: Status::CivilServant,
        quarters: Some(124),
        statement_date: Some(d(2026, 1, 1)),
        civil_servant_monthly_cents: Some(3_000_00),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert!(e.chosen.full_rate);
    // 75% of €3,000 at the full rate, full duration (with possible surcote).
    assert!(
        e.chosen.base_gross_cents >= 2_250_00 && e.chosen.base_gross_cents < 2_600_00,
        "{}",
        e.chosen.base_gross_cents
    );
    assert_eq!(e.chosen.complementary_gross_cents, 0);
}

#[test]
fn already_retired_uses_paid_pension() {
    let c = ctx(d(1955, 1, 1));
    let rec = Record {
        person_id: 1,
        status: Status::Retired,
        current_pension_cents: Some(1_650_00),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert!(e.already_retired);
    assert_eq!(e.chosen.net_cents, 1_650_00);
    assert_eq!(e.chosen.date, c.today);
}

#[test]
fn retired_pension_comes_from_the_budget() {
    let mut c = ctx(d(1955, 1, 1));
    c.budget_pension_monthly = Some(1_970_00);
    // The legacy input from the Retraite page gives way to the budget.
    let rec = Record {
        person_id: 1,
        status: Status::Retired,
        current_pension_cents: Some(1_650_00),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert_eq!(e.chosen.net_cents, 1_970_00);
    assert_eq!(e.pension_source, PensionSource::Budget);
    assert!(e.missing.is_empty());
    // Without a budget: the legacy input, flagged to be moved into the budget.
    c.budget_pension_monthly = None;
    assert_eq!(
        estimate(&rec, &c).unwrap().pension_source,
        PensionSource::Entered
    );
    // Nothing at all: the amount is requested.
    let bare = Record {
        person_id: 1,
        status: Status::Retired,
        ..Record::default()
    };
    let e = estimate(&bare, &c).unwrap();
    assert_eq!(e.pension_source, PensionSource::Unknown);
    assert_eq!(e.missing[0].field, "current_pension");
}

#[test]
fn no_birth_no_estimate() {
    let c = Context {
        today: d(2026, 12, 5),
        ..Context::default()
    };
    assert!(estimate(&Record::default(), &c).is_none());
}

#[test]
fn stopping_earlier_lowers_the_pension() {
    let mut c = ctx(d(1990, 6, 15));
    salaried_since(&mut c, 2013, 45_000_00);
    let rec = Record {
        person_id: 1,
        ..Record::default()
    };
    let p = plan(&rec, &c).unwrap();
    let early = p.stopping_in(2036);
    let late = p.stopping_in(2050);
    assert!(early.monthly_net_cents < late.monthly_net_cents);
    // After stopping early, we wait until 67 for the full rate.
    assert_eq!(early.age_months, 67 * 12);
    assert_eq!(p.stopping_in(2099), &p.planned);
}

#[test]
fn required_capital_with_pensions() {
    let today = d(2026, 12, 5);
    let none = required_capital(30_000_00.0, 0.04, 0.02, today, &[]);
    assert!((none - 750_000_00.0).abs() < 1.0);
    let now = PensionStream {
        person_id: 1,
        start: today,
        monthly_net_cents: 2_500_00,
        age_months: 0,
        confidence: Confidence::Statement,
    };
    assert_eq!(
        required_capital(30_000_00.0, 0.04, 0.02, today, &[&now]),
        0.0
    );
    let later = PensionStream {
        start: d(2036, 12, 5),
        monthly_net_cents: 1_250_00,
        ..now.clone()
    };
    let r = required_capital(30_000_00.0, 0.04, 0.02, today, &[&later]);
    // 10 years of full spending (~€270k) + half the spending as an annuity (€375k discounted ~€308k).
    assert!(r > 500_000_00.0 && r < 650_000_00.0, "{r}");
}

#[test]
fn statement_text_is_read() {
    let lines: Vec<String> = [
        "Relevé de situation individuelle",
        "Robin MARTIN  né le 15/06/1990",
        "Situation au 12/03/2026",
        "Régime général de la Sécurité sociale (Assurance retraite)",
        "Année  Employeur  Revenus  Trimestres",
        "2013  ACME SA  18 250,00 €  4",
        "2014  ACME SA  31 400,00 €  4",
        "2015  ACME SA  20 000,00 €  2",
        "2015  BETA SAS  12 000,00 €  2",
        "Total des trimestres retenus tous régimes  48",
        "Agirc-Arrco",
        "Nombre total de points  3 256,42",
        "Ircantec",
        "Total des points acquis  120,50",
        "Estimation indicative globale",
        "Départ à 64 ans  montant mensuel brut estimé  2 310 €",
        "Départ à 66 ans et 6 mois  montant mensuel brut estimé  2 740 €",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let draft = pdf::parse_text(&lines, d(2026, 12, 5));
    assert_eq!(draft.birth_date, Some(d(1990, 6, 15)));
    assert_eq!(draft.record.statement_date, Some(d(2026, 3, 12)));
    assert_eq!(draft.record.quarters, Some(48));
    assert_eq!(draft.record.agirc_arrco_points, Some(3_256.42));
    let y: BTreeMap<i32, (i64, Option<u32>)> = draft
        .record
        .incomes
        .iter()
        .map(|x| (x.year, (x.income_cents, x.quarters)))
        .collect();
    assert_eq!(y[&2013], (18_250_00, Some(4)));
    assert_eq!(y[&2015], (32_000_00, Some(4)));
    assert_eq!(draft.record.official.len(), 2);
    assert_eq!(draft.record.official[0].age_months, 64 * 12);
    assert_eq!(draft.record.official[0].monthly_cents, 2_310_00);
    assert!(draft.record.official[0].gross);
    assert_eq!(draft.record.official[1].age_months, 66 * 12 + 6);
    assert!(
        draft
            .notes
            .iter()
            .any(|n| n.contains("Ircantec") || n.contains("120,50"))
    );
    assert!(draft.evidence.contains_key("quarters"));
    assert_eq!(draft.found, 4);
}

#[test]
fn surcote_above_the_basic_pension_maximum() {
    // Salary at the ceiling for the whole career: the basic pension reaches 50% of
    // the PASS, and the surcote is added on top (8 quarters: +10%).
    let mut c = ctx(d(1962, 1, 10));
    salaried_since(&mut c, 1982, 150_000_00);
    let rec = Record {
        person_id: 1,
        quarters: Some(200),
        statement_date: Some(d(2026, 1, 10)),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    let max_monthly = 48_060_00 / 2 / 12;
    let late = e
        .claims
        .iter()
        .find(|cl| cl.surcote_quarters >= 8)
        .expect("retirement with surcote");
    let expected = (48_060_00_f64 * 0.5 * (1.0 + 0.0125 * late.surcote_quarters as f64) / 12.0)
        .round() as Cents;
    assert!(
        late.base_gross_cents > max_monthly,
        "{} <= {max_monthly}",
        late.base_gross_cents
    );
    // At most: 50% of the PASS increased by the surcote (uprated average salary slightly below the PASS)
    assert!(
        late.base_gross_cents <= expected + 1,
        "{} vs {expected}",
        late.base_gross_cents
    );
    // No more note about an Agirc-Arrco penalty that no longer exists
    assert!(e.notes.iter().all(|n| !n.contains("retient 10 %")));
}

#[test]
fn quarter_income_by_year() {
    // Before 2014: 200 h at the Smic, about 5% of the PASS.
    assert_eq!(quarter_income(2013), 0.05 * 37_032_00.0);
    // Since: 150 h at the Smic of 1 January.
    assert_eq!(quarter_income(2026), 1_803_00.0);
    assert_eq!(quarter_income(2027), 1_876_50.0);
    // €7,400 in 2027: 3 quarters, €7,506 is needed for 4.
    assert_eq!(quarters_for(7_400_00.0, quarter_income(2027)), 3);
    assert_eq!(quarters_for(7_506_00.0, quarter_income(2027)), 4);
    assert!(quarter_income(2030) > quarter_income(2027));
}

fn jan_2027(birth: NaiveDate) -> Context {
    Context {
        today: d(2027, 1, 1),
        ..ctx(birth)
    }
}

#[test]
fn csg_follows_the_household_income() {
    let single = jan_2027(d(1962, 1, 1));
    // Low pension: zero rate, nothing withheld.
    let (net, rate) = net_of(673_22.0, 291_74.0, &single);
    assert_eq!((c(net), rate), (964_96, 0.0));
    // €1,000 basic + €500 supplementary: reduced rate.
    assert_eq!(c(net_of(1_000_00.0, 500_00.0, &single).0), 1_430_50);
    // €2,000: median; €3,000: standard.
    assert_eq!(net_of(2_000_00.0, 0.0, &single).1, 0.074);
    assert_eq!(net_of(3_000_00.0, 0.0, &single).1, 0.091);
    // Couple: both pensions, two shares.
    let couple = Context {
        spouse_pension_annual: Some(0),
        ..single.clone()
    };
    assert_eq!(net_of(1_500_00.0, 0.0, &couple).1, 0.0);
    let couple = Context {
        spouse_pension_annual: Some(36_000_00),
        ..single
    };
    assert_eq!(net_of(1_500_00.0, 0.0, &couple).1, 0.091);
}

#[test]
fn points_above_the_ceiling_survive_the_statement() {
    let mut c = jan_2027(d(1975, 6, 1));
    c.payslip_years.insert(2026, (80_000_00, 12));
    let rec = Record {
        person_id: 1,
        statement_date: Some(d(2026, 3, 1)),
        quarters: Some(100),
        agirc_arrco_points: Some(6_000.0),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert!((e.agirc_arrco_points_now.unwrap() - 6_416.6).abs() < 0.1);
}

#[test]
fn minimum_contributif_official_examples() {
    // Born in 1964, 170 quarters, all paid for.
    assert_eq!(c(minimum_contributif(170, 170, 170)), 940_81);
    // 135 of them paid for.
    assert_eq!(c(minimum_contributif(170, 135, 170)), 909_17);
    assert_eq!(c(minimum_contributif(170, 119, 170)), 787_14);
    // At 67 with 140 quarters.
    assert_eq!(c(minimum_contributif(140, 140, 170)), 648_23);
    // Civil service: 35 years, then 13 years out of 170 quarters.
    assert_eq!(c(civil_minimum(35 * 4, 170)), 1_356_17);
    assert_eq!(c(civil_minimum(52, 170)), 425_46);
    assert_eq!(c(civil_minimum(160, 170)), 1_390_94);
}

/// Low salary over a complete career: the basic pension is raised.
fn low_salary(birth: NaiveDate) -> Record {
    Record {
        person_id: 1,
        status: Status::NotWorking,
        statement_date: Some(d(2027, 1, 1)),
        quarters: Some(172),
        incomes: (1984..2027)
            .map(|y| YearIncome {
                year: y,
                income_cents: c(pass(y) as f64 * 0.33),
                quarters: Some(4),
            })
            .collect(),
        agirc_arrco_points: Some(2_400.0),
        ..Record {
            claim_age_months: Some(generation(birth).0),
            ..Record::default()
        }
    }
}

#[test]
fn minimum_contributif_raises_a_low_pension() {
    let birth = d(1964, 6, 1);
    let ctx = jan_2027(birth);
    let e = estimate(&low_salary(birth), &ctx).unwrap();
    assert!(e.chosen.full_rate && e.chosen.minimum);
    assert_eq!(e.chosen.base_gross_cents, 940_81);
    assert!(e.notes.iter().any(|n| n.contains("minimum contributif")));
    // Never above €1,468 for all pensions.
    let other = OtherPension {
        label: "Ircantec".into(),
        monthly_gross_cents: 400_00,
    };
    let rec = Record {
        other: vec![other],
        ..low_salary(birth)
    };
    let e = estimate(&rec, &ctx).unwrap();
    assert_eq!(e.chosen.gross_cents, 1_468_00);
    // Few quarters paid for: no increase.
    let rec = Record {
        contributed_quarters: Some(100),
        ..low_salary(birth)
    };
    let e = estimate(&rec, &ctx).unwrap();
    assert_eq!(e.chosen.base_gross_cents, 787_14);
}

#[test]
fn child_quarters_shorten_the_average() {
    assert_eq!(best_years(0, 3), 25);
    assert_eq!(best_years(8, 1), 24);
    assert_eq!(best_years(8, 2), 23);
    let birth = d(1970, 6, 1);
    let ctx = jan_2027(birth);
    let plain = estimate(&low_salary(birth), &ctx).unwrap();
    let parent = Record {
        children: Some(2),
        child_quarters: Some(16),
        ..low_salary(birth)
    };
    let parent = estimate(&parent, &ctx).unwrap();
    assert_eq!((plain.years_counted, parent.years_counted), (25, 23));
}

#[test]
fn parental_surcote_before_the_legal_age() {
    let birth = d(1970, 6, 1); // legal age 64
    let mut ctx = jan_2027(birth);
    ctx.payslip_trailing_gross = Some(40_000_00);
    let rec = Record {
        person_id: 1,
        statement_date: Some(d(2027, 1, 1)),
        quarters: Some(160), // 172 reached in 2029, legal age in 2034
        children: Some(1),
        ..Record::default()
    };
    let at_legal = |r: &Record| estimate(r, &ctx).unwrap().claims[0].clone();
    assert_eq!(at_legal(&rec).surcote_quarters, 0);
    let parent = Record {
        child_quarters: Some(8),
        ..rec
    };
    // Legal age on 1 June 2034: the quarter of the legal age is not complete
    // yet, so three whole quarters (July 2033 to March 2034).
    assert_eq!(at_legal(&parent).surcote_quarters, 3);
    // Leaving one month later, on 1 July 2034: the four quarters, 5 % at most.
    let later = Record {
        claim_age_months: Some(64 * 12 + 1),
        ..parent
    };
    assert_eq!(estimate(&later, &ctx).unwrap().chosen.surcote_quarters, 4);
}

#[test]
fn civil_servant_with_five_children_and_two_schemes() {
    let birth = d(1964, 6, 1);
    let ctx = jan_2027(birth);
    let rec = Record {
        person_id: 1,
        status: Status::CivilServant,
        civil_servant_monthly_cents: Some(3_000_00),
        statement_date: Some(d(2027, 1, 1)),
        quarters: Some(170),
        stop_age_months: Some(62 * 12 + 7),
        children: Some(5),
        ..Record::default()
    };
    // 75% × 1.20
    let e = estimate(&rec, &ctx).unwrap();
    assert_eq!(e.chosen.base_gross_cents, 2_700_00);
    // Half of the career elsewhere: half of the pension, on the same full rate.
    let rec = Record {
        scheme_quarters: Some(85),
        children: Some(0),
        ..rec
    };
    let e = estimate(&rec, &ctx).unwrap();
    assert!(e.chosen.full_rate);
    assert_eq!(e.chosen.base_gross_cents, 1_125_00);
}

#[test]
fn liberal_profession_is_not_computed_like_an_employee() {
    let ctx = jan_2027(d(1980, 6, 1));
    let rec = Record {
        person_id: 1,
        status: Status::Liberal,
        quarters: Some(60),
        annual_income_cents: Some(60_000_00),
        ..Record::default()
    };
    let e = estimate(&rec, &ctx).unwrap();
    assert_eq!(e.chosen.base_gross_cents, 0);
    assert!(e.missing.iter().any(|m| m.field == "other"));
}

/// Career at a constant wage, statement up to the end of 2026.
fn steady(status: Status, quarters: u32, wage: Cents) -> Record {
    Record {
        person_id: 1,
        status,
        statement_date: Some(d(2027, 1, 1)),
        quarters: Some(quarters),
        incomes: (2001..2027)
            .map(|y| YearIncome {
                year: y,
                income_cents: wage,
                quarters: Some(4),
            })
            .collect(),
        agirc_arrco_points: Some(5_000.0),
        ..Record::default()
    }
}

/// Basic pension = average × rate × quarters / required (service-public F21552),
/// Agirc-Arrco = points × value × coefficient (F15396), CSG from the household
/// reference income (F2971).
#[test]
fn early_claim_recomputed_by_hand() {
    let birth = d(1964, 6, 15); // legal age 62 years 9 months, 170 quarters
    let ctx = jan_2027(birth);
    let e = estimate(&steady(Status::NotWorking, 160, 30_000_00), &ctx).unwrap();
    let sam = e.average_income_cents as f64;
    let at = |age: u32| e.claims.iter().find(|c| c.age_months == age).unwrap();
    // At the legal age: 10 quarters missing, rate 50 − 10 × 0.625 = 43.75 %.
    let legal = at(62 * 12 + 9);
    assert_eq!(legal.decote_quarters, 10);
    assert_eq!(legal.base_gross_cents, c(sam * 0.4375 * 160.0 / 170.0 / 12.0));
    // 5,000 points × €1.4587 / 12 = €607.79, minus 1 % per missing quarter.
    assert_eq!(legal.complementary_gross_cents, 547_01);
    // At 65: 8 quarters to 67, fewer than the 10 missing: 45 % and −8 %.
    let at_65 = at(65 * 12);
    assert_eq!(at_65.decote_quarters, 8);
    assert_eq!(at_65.base_gross_cents, c(sam * 0.45 * 160.0 / 170.0 / 12.0));
    assert_eq!(at_65.complementary_gross_cents, 559_17);
    // At 67: full rate, still prorated; no minimum above the €1,468 cap.
    let at_67 = at(67 * 12);
    assert!(at_67.full_rate && !at_67.minimum);
    assert_eq!(at_67.base_gross_cents, c(sam * 0.5 * 160.0 / 170.0 / 12.0));
    assert_eq!(at_67.complementary_gross_cents, 607_79);
    // About €22,000 a year alone: median rate, 7.4 % and 8.4 %.
    assert_eq!(legal.social_rate, 0.074);
    let net = legal.base_gross_cents as f64 * 0.926 + 547_01.0 * 0.916;
    assert!((legal.net_cents as f64 - net).abs() <= 1.0);
}

/// Official example of service-public F19643: born on 15 April 1965, 171
/// quarters at 63, working until 30 June 2029: 2 quarters in 2028 and 2 in
/// 2029, 5 % more.
#[test]
fn surcote_counts_whole_calendar_quarters() {
    let birth = d(1965, 4, 15);
    let ctx = jan_2027(birth);
    let rec = Record {
        annual_income_cents: Some(40_000_00),
        ..steady(Status::Employee, 166, 40_000_00)
    };
    let at = |age: u32| {
        let r = Record {
            claim_age_months: Some(age),
            ..rec.clone()
        };
        estimate(&r, &ctx).unwrap().chosen
    };
    // At 63 (15 April 2028): 166 + 4 in 2027 + the first quarter of 2028, the
    // only whole one in the year of the retirement (F1761).
    let legal = at(63 * 12);
    assert_eq!((legal.quarters, legal.surcote_quarters), (171, 0));
    // 15 April 2029: July 2028 to March 2029; 15 July 2029: one more.
    assert_eq!(at(64 * 12).surcote_quarters, 3);
    let july = at(64 * 12 + 3);
    assert_eq!(july.surcote_quarters, 4);
    assert_eq!(july.base_gross_cents, c(legal.base_gross_cents as f64 * 1.05));
}

/// Already past the legal age with more quarters than required and still
/// working: the surcote earned before this year is kept.
#[test]
fn surcote_already_earned_is_kept() {
    let birth = d(1963, 1, 10); // legal age on 10 October 2025, 170 quarters
    let ctx = jan_2027(birth);
    let rec = Record {
        annual_income_cents: Some(40_000_00),
        ..steady(Status::Employee, 176, 40_000_00)
    };
    let e = estimate(&rec, &ctx).unwrap();
    // The four quarters of 2026, among the 6 beyond the required duration.
    assert_eq!(e.claims[0].surcote_quarters, 4);
    let at_65 = e.claims.iter().find(|c| c.age_months == 65 * 12).unwrap();
    assert_eq!(at_65.surcote_quarters, 8);
    // Only 2 quarters beyond the duration: no more than 2.
    let e = estimate(&Record { quarters: Some(172), ..rec }, &ctx).unwrap();
    assert_eq!(e.claims[0].surcote_quarters, 2);
}

/// 2027 example of service-public F15396 (€75,500): 48,900 × 6.20 % + 26,600 ×
/// 17 % = 7,553.80, i.e. 374.18 points at €20.1877. The page still prints the
/// 2026 total (7,644.52, 378.67 points), computed with the 2026 ceiling.
#[test]
fn agirc_arrco_points_of_a_year() {
    let points = points_for(75_500_00.0, pass(2027) as f64);
    assert!((points - 374.18).abs() < 0.005, "{points}");
    let last_year = points_for(75_500_00.0, pass(2026) as f64);
    assert!((last_year - 378.67).abs() < 0.005, "{last_year}");
}
