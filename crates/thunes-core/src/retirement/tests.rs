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
    assert_eq!(e.confidence, Confidence::Approximative);
    // Carrière commencée à 23 ans : 172 trimestres vers 65 ans (4 trimestres validés dès mars).
    assert!(
        e.full_rate_age_months >= 64 * 12 && e.full_rate_age_months <= 67 * 12,
        "{}",
        e.full_rate_age_months
    );
    assert!(e.chosen.full_rate);
    // 45 000 € brut : de l'ordre de 2 000 à 2 600 € nets par mois.
    assert!(
        (1_900_00..=2_700_00).contains(&e.chosen.net_cents),
        "{}",
        e.chosen.net_cents
    );
    assert!(e.chosen.complementary_gross_cents > 0);
    // Base plafonnée à 50 % du PASS.
    assert!(e.chosen.base_gross_cents <= 48_060_00 / 2 / 12 + 1);
    let r = e.replacement_rate.unwrap();
    assert!((0.55..0.9).contains(&r), "{r}");
    // Départ à l'âge légal : décote, et moins qu'au taux plein.
    let at_legal = &e.claims[0];
    assert_eq!(at_legal.age_months, 64 * 12);
    assert!(at_legal.decote_quarters > 0);
    assert!(at_legal.net_cents < e.chosen.net_cents);
    // Partir plus tard (surcote) rapporte plus.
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
    // 88 au relevé (jusqu'à fin 2024) + 4 pour 2025 (bulletins).
    assert_eq!(e.quarters_now, 92);
    assert_eq!(e.quarters_source, "relevé");
    let pts = e.agirc_arrco_points_now.unwrap();
    assert!(pts > 4_200.0 && pts < 4_400.0, "{pts}");
    assert_eq!(e.confidence, Confidence::Releve);
    assert!(e.missing.iter().all(|m| m.field != "statement"));
}

#[test]
fn stopping_early_costs_decote() {
    let c = ctx(d(1966, 5, 20));
    let rec = Record {
        person_id: 1,
        status: Status::SansActivite,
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
    // 32 trimestres manquants, mais 15 seulement jusqu'à 67 ans.
    assert_eq!(first.decote_quarters, 15);
    // Sans plus rien acquérir, le taux plein n'arrive qu'à 67 ans.
    assert_eq!(e.full_rate_age_months, 67 * 12);
    assert!(e.chosen.full_rate);
    // Agirc-Arrco : 6 000 points × 1,4587 €.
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
    assert_eq!(e.confidence, Confidence::Officielle);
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
        status: Status::Fonctionnaire,
        quarters: Some(124),
        statement_date: Some(d(2026, 1, 1)),
        civil_servant_monthly_cents: Some(3_000_00),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert!(e.chosen.full_rate);
    // 75 % de 3 000 € au taux plein, durée complète (avec surcote éventuelle).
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
        status: Status::Retraite,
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
    // L'ancienne saisie de la page Retraite cède la place au budget.
    let rec = Record {
        person_id: 1,
        status: Status::Retraite,
        current_pension_cents: Some(1_650_00),
        ..Record::default()
    };
    let e = estimate(&rec, &c).unwrap();
    assert_eq!(e.chosen.net_cents, 1_970_00);
    assert_eq!(e.pension_source, PensionSource::Budget);
    assert!(e.missing.is_empty());
    // Sans budget : l'ancienne saisie, signalée pour être reportée au budget.
    c.budget_pension_monthly = None;
    assert_eq!(
        estimate(&rec, &c).unwrap().pension_source,
        PensionSource::Saisie
    );
    // Rien du tout : le montant est demandé.
    let bare = Record {
        person_id: 1,
        status: Status::Retraite,
        ..Record::default()
    };
    let e = estimate(&bare, &c).unwrap();
    assert_eq!(e.pension_source, PensionSource::Inconnue);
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
    // Après un arrêt précoce, on attend 67 ans pour le taux plein.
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
        confidence: Confidence::Releve,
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
    // 10 ans de dépenses entières (~270 k€) + moitié des dépenses en rente (375 k€ actualisés ~308 k€).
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
fn surcote_au_dessus_du_maximum_de_la_pension_de_base() {
    // Salaire au plafond toute la carrière : la base atteint 50 % du PASS, et la
    // surcote s'ajoute au-dessus (8 trimestres : + 10 %).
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
        .expect("départ avec surcote");
    let expected = (48_060_00_f64 * 0.5 * (1.0 + 0.0125 * late.surcote_quarters as f64) / 12.0)
        .round() as Cents;
    assert!(
        late.base_gross_cents > max_monthly,
        "{} <= {max_monthly}",
        late.base_gross_cents
    );
    // Au plus : 50 % du PASS majoré de la surcote (salaire moyen revalorisé un peu sous le PASS)
    assert!(
        late.base_gross_cents <= expected + 1,
        "{} vs {expected}",
        late.base_gross_cents
    );
    // Plus de note sur un malus Agirc-Arrco disparu
    assert!(e.notes.iter().all(|n| !n.contains("retient 10 %")));
}

#[test]
fn trimestres_avant_2014_a_200_heures_au_smic() {
    // Temps partiel : 4 % du PASS dans l'année. Avant 2014, il fallait environ
    // 5 % du PASS (200 h au Smic) par trimestre : 0 trimestre ; depuis, 3,75 %
    // (150 h) : 1 trimestre.
    let p = 40_000_00.0;
    assert_eq!(quarters_for(0.04 * p, p, 2010), 0);
    assert_eq!(quarters_for(0.04 * p, p, 2014), 1);
    assert_eq!(quarters_for(0.20 * p, p, 2013), 4);
    assert_eq!(quarters_for(0.15 * p, p, 2013), 3);
    assert_eq!(quarters_for(0.15 * p, p, 2020), 4);
}
