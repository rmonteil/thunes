use super::pdf::{lines_from_text, parse_lines};
use super::*;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn slip(person: i64, month: &str, net_before: Cents, tax: Cents) -> Payslip {
    Payslip {
        person_id: person,
        month: month.into(),
        employer: "ACME".into(),
        gross_cents: Some(net_before * 100 / 78),
        net_before_tax_cents: Some(net_before),
        net_taxable_cents: Some(net_before + net_before / 30),
        tax_cents: Some(tax),
        net_paid_cents: net_before - tax,
        ..Default::default()
    }
}

fn year(person: i64, y: i32, net_before: Cents) -> Vec<Payslip> {
    (1..=12)
        .map(|m| slip(person, &format!("{y}-{m:02}"), net_before, net_before / 20))
        .collect()
}

#[test]
fn change_and_inflation() {
    let mut slips = year(1, 2022, 2_500_00);
    slips.extend(year(1, 2023, 2_600_00));
    slips.extend(year(1, 2024, 2_650_00));
    let r = report(&slips, &[], &[1], d("2025-06-15"), 0.02);
    assert_eq!(r.years.len(), 3);
    let y23 = &r.years[1];
    assert!(y23.complete);
    assert_eq!(y23.monthly_net_cents, 2_600_00);
    assert!((y23.change.unwrap() - 0.04).abs() < 1e-9);
    // +4% salary, +4.9% inflation: purchasing power down
    assert!(y23.real_change.unwrap() < 0.0);
    let t = r.trend.unwrap();
    assert_eq!((t.from_year, t.to_year), (2022, 2024));
    assert!((t.nominal - 0.06).abs() < 1e-9);
    assert!((t.inflation - (1.049 * 1.02 - 1.0)).abs() < 1e-9);
    assert!(t.real < 0.0);
    assert!((y23.tax_rate.unwrap() - 0.05 / (1.0 + 1.0 / 30.0)).abs() < 0.001);
}

#[test]
fn twelve_month_average_and_per_ceiling() {
    let mut slips = year(1, 2025, 3_000_00);
    // a person outside the scope is not counted
    slips.extend(year(2, 2025, 9_000_00));
    let r = report(&slips, &[], &[1], d("2026-03-10"), 0.02);
    let p = &r.persons[0];
    assert_eq!(r.persons.len(), 1);
    // last 12 months: April 2025 to March 2026, 9 payslips from 2025
    assert_eq!(p.months_12m, 9);
    assert_eq!(p.net_paid_monthly_cents, 3_000_00 - 150_00);
    // 2026 PER ceiling: full 2025 income
    assert_eq!(p.taxable_year, Some(2025));
    let taxable = 12 * (3_000_00 + 100_00);
    assert_eq!(p.net_taxable_annual_cents, taxable);
    // 10% of €33,480 = €3,348, below the floor of 10% of the PASS
    assert_eq!(p.per_ceiling_cents, crate::rules::pass(2025) / 10);
    assert_eq!(per_ceiling(80_000_00, 2026), 7_200_00);
    assert_eq!(linked_monthly(&slips, 1, d("2026-03-10")), Some(2_850_00));
    assert_eq!(linked_monthly(&slips, 3, d("2026-03-10")), None);
    // Floor: 10% of the PASS
    assert_eq!(per_ceiling(1_000_00, 2026), crate::rules::pass(2025) / 10);
    // the employer's match on a PER collectif in 2025 comes off the ceiling; on a
    // PEE, or another year, it does not
    let matched = |to_per, date: &str| PayExtra {
        id: 0,
        person_id: 1,
        date: d(date),
        kind: ExtraKind::EmployerMatch,
        amount_cents: 1_000_00,
        placed: true,
        to_per,
        label: String::new(),
    };
    let extras = [matched(true, "2025-06-01"), matched(false, "2025-06-01"), matched(true, "2024-06-01")];
    let r = report(&slips, &extras, &[1], d("2026-03-10"), 0.02);
    assert_eq!(r.persons[0].per_match_cents, 1_000_00);
    assert_eq!(r.persons[0].per_ceiling_cents, crate::rules::pass(2025) / 10 - 1_000_00);
}

#[test]
fn consistency_checks() {
    let mut p = slip(1, "2026-01", 2_500_00, 125_00);
    p.tax_rate = Some(0.05);
    p.net_taxable_cents = Some(2_500_00);
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    p.net_paid_cents -= 300_00;
    assert!(p.checks()[0].contains("écart"));
    p.gross_cents = Some(2_000_00);
    assert!(p.checks().iter().any(|c| c.contains("dépasse le brut")));
    assert!(p.validate(d("2026-02-01")).is_ok());
    assert!(p.validate(d("2025-12-01")).is_err());
    p.month = "2026-13".into();
    assert!(p.validate(d("2027-01-01")).is_err());
}

fn single(net_taxable: Cents) -> Option<TaxEstimate> {
    estimate_tax(
        &TaxHousehold {
            income_year: 2025,
            adults: 1,
            children: 0,
            lives_alone: true,
            taxable_cents: tax::taxable_from_salaries(net_taxable, 2025),
            widowed: false,
            effective_rate_extra_cents: 0,
        },
        None,
    )
}

fn inputs() -> AdviceInputs {
    AdviceInputs {
        per_ceiling_estimate_cents: None,
        per_paid_last_year_cents: 0,
        other_income_monthly_cents: 0,
        expenses_monthly_cents: 2_000_00,
        essential_monthly_cents: 1_400_00,
        expenses_source: "operations".into(),
        actual_monthly_cents: Some(500_00),
        actual_source: "operations".into(),
        emergency_gap_cents: 3_000_00,
        emergency_target_cents: 12_000_00,
        tax: None,
        per_too_old: false,
        per_too_old_persons: vec![],
        per_paid_cents: 0,
        per_exit: None,
        has_pee: false,
        has_per: false,
        has_lep: false,
        rfr_cents: None,
        territory: Territory::Mainland,
        projects_monthly_cents: 0,
        provisions_monthly_cents: 0,
        provisions_count: 0,
        projects_count: 0,
        projects_late: 0,
    }
}

#[test]
fn advice_in_order() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.tax = single(r.persons[0].net_taxable_annual_cents);
    let extras = vec![PayExtra {
        id: 0,
        person_id: 1,
        date: d("2025-05-02"),
        kind: ExtraKind::ProfitSharing,
        amount_cents: 2_000_00,
        placed: false,
        to_per: false,
        label: String::new(),
    }];
    let a = advice(&r, &inp, &extras, &[1], today);
    // 12-month net monthly salary: €4,275, expenses €2,000.
    assert_eq!(a.salary_monthly_cents, 4_275_00);
    assert_eq!(a.possible_monthly_cents, 2_275_00);
    assert_eq!(a.max_monthly_cents, 2_875_00);
    let keys: Vec<&str> = a.steps.iter().map(|s| s.key).collect();
    assert_eq!(
        keys,
        [
            "precaution",
            "interessement",
            "abondement",
            "per",
            "investir"
        ]
    );
    let tax = a.tax.unwrap();
    assert_eq!(tax.marginal_rate, 0.30);
    // intéressement received: €2,000 × 30%
    assert_eq!(a.steps[1].gain_cents, Some(600_00));
    // emergency fund filled in 2 months, then the rest is invested
    assert!(a.steps[0].detail.contains("2 mois"));
    assert_eq!(a.steps[4].amount_cents, Some(2_275_00));
    assert!(a.steps[4].title.starts_with("Ensuite"));
}

#[test]
fn recurring_expenses_take_nothing_from_investing() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    let before = advice(&r, &inp, &[], &[1], today);
    inp.provisions_monthly_cents = 150_00;
    inp.provisions_count = 2;
    let a = advice(&r, &inp, &[], &[1], today);
    let step = a.steps.iter().find(|s| s.key == "provisions").unwrap();
    assert!(step.title.contains("150"));
    assert!(step.detail.contains("2 dépenses espacées"));
    let invest = |x: &Advice| {
        x.steps
            .iter()
            .find(|s| s.key == "investir")
            .and_then(|s| s.amount_cents)
    };
    assert_eq!(invest(&a), invest(&before));
}

#[test]
fn projects_come_before_investing() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    inp.projects_monthly_cents = 775_00;
    inp.projects_count = 2;
    inp.projects_late = 1;
    let a = advice(&r, &inp, &[], &[1], today);
    let keys: Vec<&str> = a.steps.iter().map(|s| s.key).collect();
    assert_eq!(keys, ["precaution", "projets", "abondement", "investir"]);
    assert!(a.steps[1].title.contains("775"));
    assert!(a.steps[1].detail.contains("1 projet en retard"));
    // €2,275 possible − €775 for projects
    assert_eq!(a.steps[3].amount_cents, Some(1_500_00));

    inp.projects_monthly_cents = 3_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(a.steps[1].detail.contains("mais tu peux épargner"));
    assert!(!a.steps.iter().any(|s| s.key == "investir"));
}

#[test]
fn per_barely_worthwhile_at_11_percent() {
    let slips = year(1, 2025, 1_900_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.tax = single(r.persons[0].net_taxable_annual_cents);
    inp.emergency_gap_cents = -1_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert!(!per.done && per.skipped, "{:?}", a.per);
    assert!(
        per.gain_cents.is_none() || a.per.as_ref().unwrap().verdict == super::per::Verdict::Neutral
    );
    assert!(per.action.is_none());
    assert!(a.steps[0].done);
}

const PAYSLIP: &str = "
ACME INDUSTRIES SAS
12 rue des Lilas 69000 Lyon      Siret 123 456 789 00012
BULLETIN DE PAIE      Période du 01/03/2026 au 31/03/2026
Robin DURAND      Ingénieur
Éléments de paie                         Base        Taux     Part salarié       Taux    Part employeur
Salaire de base                        151,67      26,3750      4 000,00
Prime exceptionnelle                                              500,00
SALAIRE BRUT                                                    4 500,00
SANTÉ
Sécurité sociale - Maladie Maternité Invalidité Décès    4 500,00                          7,00      315,00
Complémentaire santé                  4 500,00       0,80         36,00        1,20         54,00
Complémentaire Incapacité Invalidité Décès  4 500,00  0,50        22,50        0,90         40,50
Titres-restaurant                         20,00       4,50         90,00        5,50        110,00
Net à payer avant impôt sur le revenu                           3 420,00
Montant net imposable                                           3 610,00      10 830,00
Impôt sur le revenu prélevé à la source - Taux personnalisé   3 610,00   7,50 %   270,75
NET PAYÉ EN EUROS                                               3 059,25
Total versé par l'employeur                                     6 300,00
Cumuls  Brut  13 500,00  Net imposable  10 830,00
";

#[test]
fn reading_a_clarified_payslip() {
    let lines = lines_from_text(PAYSLIP);
    let persons = vec![(1, "Robin".to_string()), (2, "Camille".to_string())];
    let d = parse_lines(&lines, &persons);
    let p = &d.payslip;
    assert_eq!(p.month, "2026-03");
    assert_eq!(p.employer, "ACME INDUSTRIES SAS");
    assert_eq!(p.person_id, 1);
    assert!(d.person_guessed);
    assert_eq!(p.gross_cents, Some(4_500_00));
    assert_eq!(p.net_before_tax_cents, Some(3_420_00));
    assert_eq!(p.net_taxable_cents, Some(3_610_00));
    assert_eq!(p.tax_cents, Some(270_75));
    assert_eq!(p.tax_rate, Some(0.075));
    assert_eq!(p.net_paid_cents, 3_059_25);
    assert_eq!(p.employer_cost_cents, Some(6_300_00));
    assert_eq!(p.bonus_cents, Some(500_00));
    // employee / employer columns
    assert_eq!(p.health_cents, Some(36_00));
    assert_eq!(p.provident_cents, Some(22_50));
    assert_eq!(p.meal_employee_cents, Some(90_00));
    assert_eq!(p.meal_employer_cents, Some(110_00));
    assert!(d.notes.is_empty(), "{:?}", d.notes);
    assert!(d.evidence["net_paid"].contains("NET PAYÉ"));
    // 3,420 − 270.75 − 90 = 3,059.25: consistent
    assert!(p.checks().is_empty(), "{:?}", p.checks());
}

#[test]
fn incomplete_payslip() {
    let text = "
Bulletin de salaire mars 2026
Salaire brut      2 000,00
Net à payer       1 560,00
";
    let d = parse_lines(&lines_from_text(text), &[]);
    assert_eq!(d.payslip.month, "2026-03");
    assert_eq!(d.payslip.net_paid_cents, 1_560_00);
    assert_eq!(d.payslip.person_id, 0);
    assert!(d.notes.iter().any(|n| n.contains("net imposable")));
    assert!(d.notes.iter().any(|n| n.contains("impôt")));
}

#[test]
fn inflation_table() {
    assert_eq!(inflation_of(2023, 0.02), (0.049, false));
    assert_eq!(inflation_of(2026, 0.018), (0.018, true));
}

/// Real PDF (proportional font, right-aligned amounts, header on two
/// lines "Part salarié : Taux / À déduire / À payer").
#[test]
fn reading_a_real_pdf() {
    let bytes = include_bytes!("testdata/bulletin-clarifie.pdf");
    let drafts = pdf::parse(bytes, &[(7, "Camille Martin".into())]).unwrap();
    assert_eq!(drafts.len(), 1);
    let d = &drafts[0];
    assert!(!d.ocr);
    let p = &d.payslip;
    assert_eq!(p.month, "2026-10");
    assert_eq!(p.employer, "NOVALYS SAS");
    assert_eq!(p.person_id, 7);
    assert_eq!(p.gross_cents, Some(5_300_00));
    assert_eq!(p.net_before_tax_cents, Some(4_135_68));
    // the CSG "déductible de l'impôt sur le revenu" is not the tax withheld
    assert_eq!(p.tax_cents, Some(312_01));
    assert_eq!(p.tax_rate, Some(0.072));
    assert_eq!(p.net_taxable_cents, Some(4_333_51));
    assert!(d.evidence["net_taxable"].contains("Montant net imposable"));
    assert_eq!(p.net_paid_cents, 3_732_47);
    assert_eq!(p.employer_cost_cents, Some(7_510_15));
    assert_eq!(p.bonus_cents, Some(1_200_00));
    assert_eq!(p.health_cents, Some(41_20));
    assert_eq!(p.provident_cents, Some(24_03));
    assert_eq!(p.meal_employee_cents, Some(91_20));
    assert_eq!(p.meal_employer_cents, Some(98_80));
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // a bank statement is not a payslip
    assert!(pdf::parse(b"pas un pdf", &[]).is_err());
}

#[test]
fn tax_notice_takes_precedence() {
    let h = TaxHousehold {
        income_year: 2025,
        adults: 2,
        children: 2,
        lives_alone: false,
        taxable_cents: 50_000_00,
        widowed: false,
        effective_rate_extra_cents: 0,
    };
    let est = estimate_tax(&h, None).unwrap();
    assert_eq!(est.parts, 3.0);
    assert!(!est.from_notice);
    // The notice: €80,000 taxable, quotient familial cap, 30% bracket
    let notice = TaxNotice {
        taxable_cents: Some(80_000_00),
        parts: Some(3.0),
        per_room_cents: Some(12_000_00),
        ..Default::default()
    };
    let t = estimate_tax(&h, Some(&notice)).unwrap();
    assert!(t.from_notice && t.qf_capped);
    assert_eq!(t.marginal_rate, 0.30);
    assert_eq!(t.per_room_cents, Some(12_000_00));
    // Empty notice: ignored
    assert!(
        !estimate_tax(&h, Some(&TaxNotice::default()))
            .unwrap()
            .from_notice
    );
}

#[test]
fn per_no_longer_deductible_after_70() {
    let slips = year(1, 2025, 6_000_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.tax = single(r.persons[0].net_taxable_annual_cents);
    inp.per_too_old = true;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert!(per.skipped && per.gain_cents.is_none());
    // The notice's ceiling replaces the estimate, saving computed bracket by bracket
    inp.per_too_old = false;
    let mut t = inp.tax.clone().unwrap();
    t.per_room_cents = Some(20_000_00);
    t.per_room_year = 2026;
    inp.tax = Some(t.clone());
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert_eq!(per.amount_cents, Some(20_000_00));
    assert_eq!(per.gain_cents, Some(t.saving(20_000_00)));
    assert!(per.gain_cents.unwrap() < (20_000_00.0 * t.marginal_rate) as Cents + 1);
}

#[test]
fn payslip_amounts() {
    let a = |t: &str| super::pdf::amounts_for_tests(t);
    assert_eq!(
        a("Salaire de base  151.67  27.6917  4 200.00"),
        vec![15167, 2769, 420000]
    );
    assert_eq!(a("Net payé : 2 900,26 euros"), vec![290026]);
    assert_eq!(
        a("PAS  3 432.86  - 9.3000  319.26"),
        vec![343286, -930, 31926]
    );
    assert_eq!(a("Brut 4.200,00"), vec![420000]);
    assert_eq!(a("Entrée : 01.06.2012  APEC 0,024"), vec![2]);
    assert_eq!(a("Matricule A12.50"), Vec::<i64>::new());
}

/// Silae payslip (2019 to today): decimals with a dot, monthly totals
/// in a column table at the bottom of the page.
#[test]
fn silae_payslip() {
    let text = "
                                     BULLETIN DE SALAIRE
                                     Période : Octobre 2026
GROUPE ALLO-MEDIA
Siret : 53116321000051  Code Naf : 7021Z
         Eléments de paie                                Base       Taux      A déduire     A payer      Charges patronales
         Salaire de base                                 151.67     32.1092                 4 870.00
         Salaire brut                                                                       4 889.12
         Complémentaire - Santé                          4 005.00   1.2500    50.06                      4 005.00   1.2500    50.06
         CSG déduct. de l'impôt sur le revenu            4 931.08   6.8000    335.31
         Total des cotisations et contributions                               1 088.21                                         2 247.09
         Titres-restaurant                               22.00      4.7500    104.50                     22.00      4.7500    104.50
         Net à payer avant impôt sur le revenu                                              3 741.81
         Impôt sur le revenu prélevé à la source - PAS   3 993.97   - 9.5000  379.43
         Impôt sur le revenu : cumul PAS annuel                                             2 790.12
         Net payé                                                                           3 362.38
       Heures     Heures suppl.    Brut        Plafond S.S.   Net imposable   Ch. patronales   Coût Global   Total versé   Allègements
Mensuel  151.67                    4 889.12    4 005.00       3 993.97        2 351.59         7 286.11      7 136.21      112.52
Annuel   1 516.70                  49 595.07   40 050.00      40 519.44       23 654.70        73 703.77     72 380.52     1 096.05
";
    let d = parse_lines(&lines_from_text(text), &[]);
    let p = &d.payslip;
    assert_eq!(p.month, "2026-10");
    assert_eq!(p.gross_cents, Some(4_889_12));
    assert_eq!(p.net_before_tax_cents, Some(3_741_81));
    assert_eq!(p.tax_cents, Some(379_43));
    assert_eq!(p.tax_rate, Some(0.095));
    assert_eq!(p.net_paid_cents, 3_362_38);
    assert_eq!(p.net_taxable_cents, Some(3_993_97));
    assert_eq!(p.employer_cost_cents, Some(7_286_11));
    assert_eq!(p.health_cents, Some(50_06));
    assert_eq!(p.meal_employee_cents, Some(104_50));
}

/// Old scanned payslip (2012-2017), read by OCR: decimals with a dot,
/// gross = hours × hourly rate, one misread letter in a label.
#[test]
fn old_scanned_payslip() {
    let text = "
GROUPE ALLO-MEDIA                     BULLETIN DE PAYE
3 VILLA POITOU
95150  TAVERNY
Etablissement :Etablissement principal     Période de paie du 01/08/2012 au  31/08/2012
SIRET 5311632010     NACE     Paiement : Par Virement  le 01/09/2012
SALAIRE DE BASE                      151.67     21.060      3194.13
SALATRE BRUT                         151.67     21.060      3194.13
C115  CSG+CRDS non déductibles       3182.91     2.900      -92.30
C140  Vieillesse déplafonnée         3194.13     0.100      -3.19      1.600     -51.11
TOTAL RETENUES                                              -694.13              -1360.68
NET IMPOSABLE                                               2592.30
NET A PAYER                                                 2549.05
";
    let d = parse_lines(&lines_from_text(text), &[]);
    let p = &d.payslip;
    assert_eq!(p.month, "2012-08");
    assert_eq!(p.employer, "GROUPE ALLO-MEDIA");
    assert_eq!(p.gross_cents, Some(3_194_13));
    assert_eq!(p.net_taxable_cents, Some(2_592_30));
    assert_eq!(p.net_paid_cents, 2_549_05);
    // Before 2019, no withholding tax: nothing to flag.
    assert!(
        !d.notes.iter().any(|n| n.contains("impôt")),
        "{:?}",
        d.notes
    );
}

/// Fake bold: each word written twice at the same place; gross missing, derived
/// from the uncapped base; net paid written below its label.
#[test]
fn net_below_label_and_gross_derived() {
    let text = "
Rubriques                            Base       Taux salarial  Montant salarial
SALAIRE DE BASE                      151.67     27.6917        4200.00
Sécu.Soc Déplafonnée                 4200.00    0.4000         16.80
NET IMPOSABLE                                                  3446.00
Impôt sur le revenu prélevé à la source     3446.00    14.00   482.44
                                                     Net payé en euros
                                                     2800.75
";
    let d = parse_lines(&lines_from_text(text), &[]);
    let p = &d.payslip;
    assert_eq!(p.gross_cents, Some(4_200_00));
    assert!(d.evidence["gross"].contains("assiette"));
    assert_eq!(p.net_paid_cents, 2_800_75);
    assert_eq!(p.tax_cents, Some(482_44));
}

#[test]
fn misread_employer() {
    let known = vec!["GROUPE ALLO-MEDIA".to_string(), "NOVALYS SAS".to_string()];
    assert_eq!(
        pdf::closest_employer("GROY/PE ALLO-MEDIA", &known).as_deref(),
        Some("GROUPE ALLO-MEDIA")
    );
    assert_eq!(
        pdf::closest_employer("GROU", &known).as_deref(),
        Some("GROUPE ALLO-MEDIA")
    );
    assert_eq!(
        pdf::closest_employer("Novalys", &known).as_deref(),
        Some("NOVALYS SAS")
    );
    assert_eq!(pdf::closest_employer("GROUPE ALLO-MEDIA", &known), None);
    assert_eq!(pdf::closest_employer("Boulangerie Martin", &known), None);
}

/// A PDF grouping several months (scan of the year) yields one payslip per month.
#[test]
fn several_payslips_in_one_pdf() {
    let mut lines = vec![];
    for (page, month) in [
        (1, "01/02/2018 au 28/02/2018"),
        (2, ""),
        (3, "01/01/2018 au 31/01/2018"),
    ] {
        let text = format!("Période du {month}\nSALAIRE BRUT   4200.00\nNET A PAYER   3200.54\n");
        let text = if month.is_empty() {
            "Suite du bulletin\nTotal des retenues  694.13\n".to_string()
        } else {
            text
        };
        for mut l in lines_from_text(&text) {
            l.page = page;
            lines.push(l);
        }
    }
    let docs = super::pdf::split_for_tests(&lines);
    assert_eq!(docs, vec![2, 1]);
}

/// Before January 2019: no withholding tax, nothing should ask for it.
#[test]
fn payslip_before_withholding_tax() {
    let mut p = Payslip {
        person_id: 1,
        month: "2014-06".into(),
        gross_cents: Some(3_000_00),
        net_taxable_cents: Some(2_420_00),
        net_paid_cents: 2_330_00,
        ..Default::default()
    };
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // Net pay entered as net before tax: consistent without tax.
    p.net_before_tax_cents = Some(2_330_00);
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // A "tax" entered on a 2014 payslip is necessarily another line.
    p.tax_cents = Some(80_00);
    assert!(
        p.checks().iter().any(|c| c.contains("janvier 2019")),
        "{:?}",
        p.checks()
    );
    // The same payslip in 2019 must state the tax.
    let mut q = p.clone();
    q.month = "2019-06".into();
    q.tax_cents = None;
    assert!(q.checks().iter().any(|c| c.contains("non renseigné")));
    assert!(!p.era().withholding && q.era().withholding);
}

/// End of 2018: the tax "that would have been withheld" is shown but not withheld.
#[test]
fn tax_simulation_end_of_2018() {
    let text = "
Période du 01/11/2018 au 30/11/2018
Salaire de base                         3000.00
SALAIRE BRUT                            3000.00
NET IMPOSABLE                           2420.00
Impôt sur le revenu prélevé à la source     2420.00    5.00   121.00
NET A PAYER                             2330.00
";
    let d = parse_lines(&lines_from_text(text), &[]);
    let p = &d.payslip;
    assert_eq!(p.month, "2018-11");
    assert_eq!(p.tax_cents, None);
    assert_eq!(p.tax_rate, None);
    assert_eq!(p.net_paid_cents, 2_330_00);
    assert!(
        d.notes.iter().any(|n| n.contains("écartée")),
        "{:?}",
        d.notes
    );
    assert!(p.checks().is_empty(), "{:?}", p.checks());
}

#[test]
fn years_without_withholding_tax() {
    let mut slips = year(1, 2018, 2_500_00);
    slips.extend(year(1, 2019, 2_600_00));
    for s in slips.iter_mut().filter(|s| s.year() == 2018) {
        s.tax_cents = None;
        s.net_paid_cents = s.net_before_tax_cents.unwrap();
    }
    let r = report(&slips, &[], &[1], d("2020-06-01"), 0.02);
    let y18 = r.years.iter().find(|y| y.year == 2018).unwrap();
    let y19 = r.years.iter().find(|y| y.year == 2019).unwrap();
    assert!(!y18.withholding && y18.tax_rate.is_none());
    assert!(y19.withholding && y19.tax_rate.is_some());
}

#[test]
fn per_remaining_deductible_after_this_years_contributions() {
    let slips = year(1, 2025, 6_000_00);
    let today = d("2026-12-05");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    let mut t = single(r.persons[0].net_taxable_annual_cents).unwrap();
    t.per_room_cents = Some(5_000_00);
    t.per_room_year = 2026;
    inp.tax = Some(t.clone());
    // €2,000 already contributed: €3,000 remain, saving computed on the remainder
    inp.per_paid_cents = 2_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert_eq!(per.amount_cents, Some(3_000_00), "{:?}", a.per);
    assert_eq!(per.gain_cents, Some(t.saving(3_000_00)));
    assert!(per.detail.contains("déjà versés"));
    // Ceiling reached: nothing more to deduct
    inp.per_paid_cents = 5_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert!(per.done && per.gain_cents.is_none());
    assert!(per.title.contains("atteint"));
}

#[test]
fn per_after_70_per_person() {
    // Two employees; the first is over 70: only the second's ceiling counts
    let mut slips = year(1, 2025, 6_000_00);
    slips.extend(year(2, 2025, 6_000_00));
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1, 2], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    inp.tax = estimate_tax(
        &TaxHousehold {
            income_year: 2025,
            adults: 2,
            children: 0,
            lives_alone: false,
            taxable_cents: 120_000_00,
            widowed: false,
            effective_rate_extra_cents: 0,
        },
        None,
    );
    inp.per_too_old_persons = vec![1];
    let a = advice(&r, &inp, &[], &[1, 2], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    let second = r
        .persons
        .iter()
        .find(|p| p.person_id == 2)
        .unwrap()
        .per_ceiling_cents;
    assert_eq!(per.amount_cents, Some(second));
    assert!(per.detail.contains("70 ans"));
}

#[test]
fn emergency_fund_before_projects_and_lep_first() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    // €2,275 left, €3,000 of emergency fund missing, €500 per month of projects
    inp.projects_monthly_cents = 500_00;
    inp.projects_count = 1;
    let a = advice(&r, &inp, &[], &[1], today);
    let projects = a.steps.iter().find(|s| s.key == "projets").unwrap();
    assert!(
        projects.detail.contains("précaution passe d'abord"),
        "{}",
        projects.detail
    );
    let precaution = &a.steps[0];
    assert!(precaution.detail.starts_with("Sur un Livret A"));
    // With a LEP, or a revenu fiscal de référence that makes one eligible
    inp.has_lep = true;
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(
        a.steps[0].detail.starts_with("Le LEP (2,5 %"),
        "{}",
        a.steps[0].detail
    );
    inp.has_lep = false;
    inp.rfr_cents = Some(20_000_00);
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(a.steps[0].detail.contains("LEP"));
    // The rates shown are those in force that day.
    assert!(a.steps[0].detail.contains("2,5"), "{}", a.steps[0].detail);
}

/// Table of service-public.gouv.fr F2367 (2026), quarters of part included.
#[test]
fn lep_income_ceilings_by_quarter_and_territory() {
    use Territory::*;
    for (parts, mainland, west_indies, guiana) in [
        (1.0, 23_028, 27_251, 28_489),
        (1.25, 26_103, 30_505, 32_410),
        (1.5, 29_177, 33_758, 36_330),
        (1.75, 32_252, 37_012, 40_251),
        (2.0, 35_326, 39_907, 42_479),
        (2.25, 38_401, 43_161, 46_400),
        (3.0, 47_624, 52_205, 54_777),
    ] {
        assert_eq!(lep_rfr_limit(parts, Mainland), mainland * 100, "{parts}");
        assert_eq!(lep_rfr_limit(parts, WestIndiesReunion), west_indies * 100, "{parts}");
        assert_eq!(lep_rfr_limit(parts, GuianaMayotte), guiana * 100, "{parts}");
    }
}

/// The match of the PER collectif does not count towards the PEE ceiling, and both
/// run over the calendar year.
#[test]
fn employer_match_ceilings_per_plan_person_and_year() {
    let today = d("2026-12-05");
    let r = report(&[], &[], &[1], today, 0.02);
    let given = |to_per, date: &str, amount| PayExtra {
        id: 0,
        person_id: 1,
        date: d(date),
        kind: ExtraKind::EmployerMatch,
        amount_cents: amount,
        placed: true,
        to_per,
        label: String::new(),
    };
    let step = |extras: &[PayExtra]| {
        advice(&r, &inputs(), extras, &[1], today)
            .steps
            .into_iter()
            .find(|s| s.key == "abondement")
            .unwrap()
    };
    // €2,000 on each plan: above the PEE cap together, not separately.
    let s = step(&[given(false, "2026-03-01", 2_000_00), given(true, "2026-03-01", 2_000_00)]);
    assert!(!s.done);
    assert_eq!(s.amount_cents, Some(4_000_00));
    // Last December's match belongs to last year's ceiling.
    assert!(!step(&[given(false, "2025-12-20", 2_000_00), given(false, "2026-03-01", 2_000_00)]).done);
    assert!(step(&[given(false, "2026-03-01", 3_844_80)]).done);
}

/// Exemption of the profit-sharing invested: 75 % of the PASS a year.
#[test]
fn profit_sharing_exemption_is_capped() {
    assert_eq!(profit_sharing_exemption_cap(2026), 36_045_00);
    assert_eq!(profit_sharing_exemption_cap(2027), 36_675_00);
}

#[test]
fn estimated_tax_with_pensions_and_rents() {
    // Retired couple: €5,000 of net pensions per month, × 1.10 at taxable net
    let pension = 30_000_00 + 3_000_00;
    let household = [
        PersonIncome {
            pensions_cents: pension,
            ..Default::default()
        },
        PersonIncome {
            pensions_cents: pension,
            ..Default::default()
        },
    ];
    let taxable = household_taxable(&household, 2025);
    assert_eq!(
        taxable,
        66_000_00 - crate::rules::income_tax(2025).pension_allowance_cap_cents
    );
    let t = estimate_tax(
        &TaxHousehold {
            income_year: 2025,
            adults: 2,
            children: 0,
            lives_alone: false,
            taxable_cents: taxable,
            widowed: false,
            effective_rate_extra_cents: 0,
        },
        None,
    )
    .unwrap();
    assert_eq!(t.marginal_rate, 0.30);
    assert!((t.tax_cents - 4_700_00).abs() < 200_00, "{}", t.tax_cents);
    // Employee + studio let at €750 per month: €6,300 extra taxable (micro-foncier)
    let employee = [PersonIncome {
        salaries_cents: 60_000_00,
        other_cents: (9_000_00_f64 * 0.70) as Cents,
        ..Default::default()
    }];
    assert_eq!(
        household_taxable(&employee, 2025),
        tax::taxable_from_salaries(60_000_00, 2025) + 6_300_00
    );
}

/// Real payslips (Silae, 2019-2026): meal vouchers are already deducted
/// before "Net à payer avant impôt". Net paid = net before tax − tax must
/// not suggest a gap, nor send the payslip to review.
#[test]
fn meal_vouchers_already_deducted_before_net() {
    let mut p = Payslip {
        person_id: 1,
        month: "2026-03".into(),
        employer: "GROUPE ALLO-MEDIA".into(),
        gross_cents: Some(4_909_63),
        net_before_tax_cents: Some(3_763_48),
        net_taxable_cents: Some(4_011_29),
        tax_cents: Some(264_75),
        tax_rate: Some(0.066),
        net_paid_cents: 3_498_73,
        health_cents: Some(50_06),
        meal_employee_cents: Some(99_75),
        meal_employer_cents: Some(99_75),
        employer_cost_cents: Some(7_306_46),
        ..Default::default()
    };
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    assert!(p.to_check(d("2026-04-01")).is_empty());
    // Classic layout: meal vouchers deducted after net before tax.
    p.net_paid_cents -= 99_75;
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // A real gap is still flagged and blocks direct saving.
    p.net_paid_cents -= 300_00;
    assert!(p.checks()[0].contains("écart"));
    assert!(!p.to_check(d("2026-04-01")).is_empty());
}

/// Only an optional detail is missing (health insurance, employer cost): the
/// payslip is saved directly, the detail gets filled in later.
#[test]
fn missing_optional_never_needs_review() {
    let mut p = slip(1, "2024-05", 2_500_00, 125_00);
    p.tax_rate = Some(0.05);
    p.net_taxable_cents = Some(2_500_00);
    assert_eq!(
        p.missing_details(),
        vec!["la mutuelle", "le coût employeur"]
    );
    assert!(
        p.to_check(d("2024-06-01")).is_empty(),
        "{:?}",
        p.to_check(d("2024-06-01"))
    );
}

/// Short-time work or daily sickness allowances: net exceeds gross,
/// but net paid adds up. Warning shown, no forced review.
#[test]
fn net_above_gross_explained() {
    let mut p = Payslip {
        person_id: 1,
        month: "2020-04".into(),
        employer: "ACME".into(),
        gross_cents: Some(2_195_46),
        net_before_tax_cents: Some(3_131_45),
        net_taxable_cents: Some(3_264_56),
        tax_cents: Some(293_81),
        tax_rate: Some(0.09),
        net_paid_cents: 283_764,
        ..Default::default()
    };
    assert!(
        p.checks().iter().any(|c| c.contains("indemnités")),
        "{:?}",
        p.checks()
    );
    assert!(
        p.to_check(d("2020-05-01")).is_empty(),
        "{:?}",
        p.to_check(d("2020-05-01"))
    );
    // Inconsistent net paid: gross may be misread, so we show it.
    p.net_paid_cents = 2_500_00;
    assert!(
        p.to_check(d("2020-05-01"))
            .iter()
            .any(|c| c.contains("vérifie les deux montants"))
    );
}

#[test]
fn notice_is_computed_with_the_scale_of_its_year() {
    let h = TaxHousehold {
        income_year: 2026,
        adults: 1,
        children: 0,
        lives_alone: false,
        taxable_cents: 40_000_00,
        widowed: false,
        effective_rate_extra_cents: 0,
    };
    let estimate = estimate_tax(&h, None).unwrap();
    assert_eq!(estimate.income_year, 2026);
    assert_eq!(estimate.rules_status, crate::rules::Status::Official);
    assert!(estimate.rules_note.is_none());
    let notice = TaxNotice {
        year: Some(2024),
        taxable_cents: Some(40_000_00),
        ..Default::default()
    };
    let from_notice = estimate_tax(&h, Some(&notice)).unwrap();
    assert_eq!(from_notice.income_year, 2024);
    assert!(from_notice.rules_note.is_none());
    assert_eq!(from_notice.qf_half_part_cap_cents, 1_791_00);
    assert!(from_notice.tax_cents > estimate.tax_cents);
}

fn house(taxable_cents: Cents, year: i32) -> TaxHousehold {
    TaxHousehold {
        income_year: year,
        adults: 1,
        children: 0,
        lives_alone: false,
        widowed: false,
        taxable_cents,
        effective_rate_extra_cents: 0,
    }
}

/// The 2026 notice gives €8,610 for 2026 contributions, all used in 2026: in
/// 2027 the ceiling is the new yearly one, €4,806 at least, not €8,610 again.
#[test]
fn per_ceiling_of_the_notice_is_for_its_year_only() {
    let notice = TaxNotice {
        year: Some(2025),
        taxable_cents: Some(45_000_00),
        per_room_cents: Some(8_610_00),
        ..Default::default()
    };
    let r = report(&[], &[], &[1], d("2026-06-15"), 0.02);
    let per = |today: &str, paid: Cents, paid_last: Cents| {
        let mut inp = inputs();
        inp.tax = estimate_tax(&house(45_000_00, d(today).year()), Some(&notice));
        inp.per_ceiling_estimate_cents = Some(4_806_00);
        inp.per_paid_cents = paid;
        inp.per_paid_last_year_cents = paid_last;
        advice(&r, &inp, &[], &[1], d(today)).per.unwrap()
    };
    let p = per("2026-06-15", 0, 0);
    assert!(p.ceiling_from_notice);
    assert_eq!(p.ceiling_cents, 8_610_00);
    let p = per("2027-01-02", 0, 8_610_00);
    assert!(!p.ceiling_from_notice);
    assert_eq!(p.ceiling_cents, 4_806_00);
    // €6,000 used in 2026: what is left comes on top, as an estimate.
    let p = per("2027-01-02", 0, 6_000_00);
    assert_eq!(p.ceiling_cents, 4_806_00 + 2_610_00);
}

/// Born on 15/03/2006: 20 on 1 January 2027, attached for the whole year 2027.
#[test]
fn a_child_counts_by_age_on_1_january() {
    assert!(counted_child(Some(d("2006-03-15")), 2027));
    assert!(!counted_child(Some(d("2006-03-15")), 2028));
    assert!(!counted_child(Some(d("2006-01-01")), 2027));
    // Born during the year: counted for the whole year.
    assert!(counted_child(Some(d("2027-11-30")), 2027));
    assert!(!counted_child(Some(d("2028-02-01")), 2027));
    assert!(counted_child(None, 2027));
    // Couple, €60,000: €3,338 with the child, €3,992 without (scale of the report).
    let with = |children| {
        let h = TaxHousehold {
            adults: 2,
            children,
            ..house(60_000_00, 2025)
        };
        estimate_tax(&h, None).unwrap().tax_cents
    };
    assert!(with(0) - with(1) > 600_00);
}

#[test]
fn contribution_on_high_incomes() {
    let notice = TaxNotice {
        year: Some(2026),
        taxable_cents: Some(390_000_00),
        rfr_cents: Some(400_000_00),
        ..Default::default()
    };
    let e = estimate_tax(&house(0, 2027), Some(&notice)).unwrap();
    assert_eq!(e.high_income_cents, 4_500_00);
    assert!(e.high_income_note.unwrap().contains("différentielle"));
    let e = estimate_tax(&house(60_000_00, 2026), None).unwrap();
    assert_eq!(e.high_income_cents, 0);
    assert!(e.high_income_note.is_none());
    // No reference income entered: the taxable income gives a minimum, and the
    // screen says so. (300,000 − 250,000) × 3 % = €1,500 (F31130).
    let e = estimate_tax(&house(300_000_00, 2026), None).unwrap();
    assert_eq!(e.high_income_cents, 1_500_00);
    assert!(e.high_income_note.unwrap().contains("un minimum"));
    // The differential contribution did not exist for 2024 income.
    let old = TaxNotice {
        year: Some(2024),
        ..notice
    };
    let e = estimate_tax(&house(0, 2027), Some(&old)).unwrap();
    assert_eq!(e.high_income_cents, 4_500_00);
    assert!(!e.high_income_note.unwrap().contains("différentielle"));
}

#[test]
fn extra_parts_of_the_notice_use_their_own_cap() {
    let mut notice = TaxNotice {
        year: Some(2026),
        taxable_cents: Some(200_000_00),
        parts: Some(1.5),
        ..Default::default()
    };
    let h = house(0, 2027);
    let tax = |n: &TaxNotice| estimate_tax(&h, Some(n)).unwrap();
    let full = estimate_tax(&house(200_000_00, 2026), None).unwrap().tax_cents;
    // Unknown reason: general cap, and the screen says so.
    let e = tax(&notice);
    assert_eq!(full - e.tax_cents, 1_847_00);
    assert!(e.parts_note.is_some());
    notice.extra_part = Some(tax::ExtraPart::RaisedAlone);
    let e = tax(&notice);
    assert_eq!(full - e.tax_cents, 1_103_00);
    assert!(e.parts_note.is_none());
    notice.extra_part = Some(tax::ExtraPart::DisabledOrVeteran);
    assert_eq!(full - tax(&notice).tax_cents, 3_688_00);
    // Widowed with one child: same parts as a couple (2.5), no box T.
    let w = TaxHousehold {
        children: 1,
        lives_alone: true,
        widowed: true,
        ..house(60_000_00, 2026)
    };
    let e = estimate_tax(&w, None).unwrap();
    assert_eq!(e.parts, 2.5);
    assert!(!e.single_parent);
}

#[test]
fn pension_cap_exemption_and_senior_allowance() {
    let untaxed = TaxNotice {
        year: Some(2025),
        taxable_cents: Some(15_000_00),
        ..Default::default()
    };
    assert!(untaxed_notice(&house(0, 2026), &untaxed, 2025));
    assert!(!untaxed_notice(&house(0, 2026), &untaxed, 2026));
    let taxed = TaxNotice {
        taxable_cents: Some(30_000_00),
        ..untaxed
    };
    assert!(!untaxed_notice(&house(0, 2026), &taxed, 2025));
    let pension = |cents| {
        [PersonIncome {
            pensions_cents: cents,
            ..Default::default()
        }]
    };
    assert_eq!(household_taxable_with(&pension(30_000_00), 2026, false, 0), 29_000_00);
    assert_eq!(household_taxable_with(&pension(30_000_00), 2026, true, 0), 27_000_00);
    // 65 or over (F34328): €2,884 up to €18,059, €1,442 up to €29,055.
    assert_eq!(household_taxable_with(&pension(19_000_00), 2026, false, 1), 18_000_00 - 2_884_00);
    assert_eq!(household_taxable_with(&pension(30_000_00), 2026, false, 1), 29_000_00 - 1_442_00);
    assert_eq!(household_taxable_with(&pension(40_000_00), 2026, false, 1), 39_000_00);
}

/// The PEE and PER collectif matches have separate caps, per calendar year.
#[test]
fn employer_match_caps_are_separate() {
    let today = d("2027-03-01");
    let r = report(&[], &[], &[1], today, 0.02);
    let extra = |date: &str, amount_cents, to_per| PayExtra {
        person_id: 1,
        date: d(date),
        kind: ExtraKind::EmployerMatch,
        amount_cents,
        to_per,
        id: 0,
        placed: true,
        label: String::new(),
    };
    let step = |extras: &[PayExtra]| {
        let a = advice(&r, &inputs(), extras, &[1], today);
        a.steps.into_iter().find(|s| s.key == "abondement").unwrap()
    };
    // €3,000 on each: neither cap (€3,912 and €7,824) is reached.
    assert!(!step(&[extra("2027-01-10", 3_000_00, false), extra("2027-01-10", 3_000_00, true)]).done);
    // Spread over two calendar years: not reached either.
    assert!(!step(&[extra("2026-12-10", 2_000_00, false), extra("2027-01-10", 2_000_00, false)]).done);
    assert!(step(&[extra("2027-01-10", 3_912_00, false)]).done);
}

/// An apprentice's net is close to the gross: shown, not treated as an error.
#[test]
fn apprentice_payslip_is_not_blocked() {
    let mut p = slip(1, "2026-11", 1_200_00, 0);
    p.gross_cents = Some(1_250_00);
    p.net_taxable_cents = None;
    let alerts = p.alerts();
    let a = alerts.iter().find(|a| a.text.contains("apprenti")).unwrap();
    assert!(!a.blocking);
}
