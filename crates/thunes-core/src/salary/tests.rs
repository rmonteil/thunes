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
fn evolution_et_inflation() {
    let mut slips = year(1, 2022, 2_500_00);
    slips.extend(year(1, 2023, 2_600_00));
    slips.extend(year(1, 2024, 2_650_00));
    let r = report(&slips, &[], &[1], d("2025-06-15"), 0.02);
    assert_eq!(r.years.len(), 3);
    let y23 = &r.years[1];
    assert!(y23.complete);
    assert_eq!(y23.monthly_net_cents, 2_600_00);
    assert!((y23.change.unwrap() - 0.04).abs() < 1e-9);
    // +4 % de salaire, +4,9 % d'inflation : pouvoir d'achat en baisse
    assert!(y23.real_change.unwrap() < 0.0);
    let t = r.trend.unwrap();
    assert_eq!((t.from_year, t.to_year), (2022, 2024));
    assert!((t.nominal - 0.06).abs() < 1e-9);
    assert!((t.inflation - (1.049 * 1.02 - 1.0)).abs() < 1e-9);
    assert!(t.real < 0.0);
    assert!((y23.tax_rate.unwrap() - 0.05 / (1.0 + 1.0 / 30.0)).abs() < 0.001);
}

#[test]
fn moyenne_12_mois_et_plafond_per() {
    let mut slips = year(1, 2025, 3_000_00);
    // une personne hors périmètre n'est pas comptée
    slips.extend(year(2, 2025, 9_000_00));
    let r = report(&slips, &[], &[1], d("2026-03-10"), 0.02);
    let p = &r.persons[0];
    assert_eq!(r.persons.len(), 1);
    // 12 derniers mois : avril 2025 à mars 2026, 9 bulletins de 2025
    assert_eq!(p.months_12m, 9);
    assert_eq!(p.net_paid_monthly_cents, 3_000_00 - 150_00);
    // Plafond PER 2026 : revenus 2025 complets
    assert_eq!(p.taxable_year, Some(2025));
    let taxable = 12 * (3_000_00 + 100_00);
    assert_eq!(p.net_taxable_annual_cents, taxable);
    // 10 % de 33 480 € = 3 348 €, sous le plancher de 10 % du PASS
    assert_eq!(
        p.per_ceiling_cents,
        crate::finance::PASS_PREVIOUS_CENTS / 10
    );
    assert_eq!(per_ceiling(80_000_00), 7_200_00);
    assert_eq!(linked_monthly(&slips, 1, d("2026-03-10")), Some(2_850_00));
    assert_eq!(linked_monthly(&slips, 3, d("2026-03-10")), None);
    // Plancher : 10 % du PASS
    assert_eq!(
        per_ceiling(1_000_00),
        crate::finance::PASS_PREVIOUS_CENTS / 10
    );
}

#[test]
fn controles_de_coherence() {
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
            adults: 1,
            children: 0,
            lives_alone: true,
            taxable_cents: tax::taxable_from_salaries(net_taxable),
            effective_rate_extra_cents: 0,
        },
        None,
    )
}

fn inputs() -> AdviceInputs {
    AdviceInputs {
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
        projects_monthly_cents: 0,
        provisions_monthly_cents: 0,
        provisions_count: 0,
        projects_count: 0,
        projects_late: 0,
    }
}

#[test]
fn conseils_dans_l_ordre() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.tax = single(r.persons[0].net_taxable_annual_cents);
    let extras = vec![PayExtra {
        id: 0,
        person_id: 1,
        date: d("2025-05-02"),
        kind: ExtraKind::Interessement,
        amount_cents: 2_000_00,
        placed: false,
        label: String::new(),
    }];
    let a = advice(&r, &inp, &extras, &[1], today);
    // Salaire net mensuel 12 mois : 4 275 €, dépenses 2 000 €.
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
    // intéressement perçu : 2 000 € × 30 %
    assert_eq!(a.steps[1].gain_cents, Some(600_00));
    // précaution remplie en 2 mois, puis le reste est investi
    assert!(a.steps[0].detail.contains("2 mois"));
    assert_eq!(a.steps[4].amount_cents, Some(2_275_00));
    assert!(a.steps[4].title.starts_with("Ensuite"));
}

#[test]
fn les_depenses_qui_reviennent_ne_retirent_rien_a_investir() {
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
fn les_projets_passent_avant_d_investir() {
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
    // 2 275 € possibles − 775 € pour les projets
    assert_eq!(a.steps[3].amount_cents, Some(1_500_00));

    inp.projects_monthly_cents = 3_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(a.steps[1].detail.contains("mais tu peux épargner"));
    assert!(!a.steps.iter().any(|s| s.key == "investir"));
}

#[test]
fn per_peu_interessant_a_11_pour_cent() {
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
        per.gain_cents.is_none() || a.per.as_ref().unwrap().verdict == super::per::Verdict::Neutre
    );
    assert!(per.action.is_none());
    assert!(a.steps[0].done);
}

const BULLETIN: &str = "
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
fn lecture_d_un_bulletin_clarifie() {
    let lines = lines_from_text(BULLETIN);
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
    // colonnes salarié / employeur
    assert_eq!(p.health_cents, Some(36_00));
    assert_eq!(p.provident_cents, Some(22_50));
    assert_eq!(p.meal_employee_cents, Some(90_00));
    assert_eq!(p.meal_employer_cents, Some(110_00));
    assert!(d.notes.is_empty(), "{:?}", d.notes);
    assert!(d.evidence["net_paid"].contains("NET PAYÉ"));
    // 3 420 − 270,75 − 90 = 3 059,25 : cohérent
    assert!(p.checks().is_empty(), "{:?}", p.checks());
}

#[test]
fn bulletin_incomplet() {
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
fn tableau_de_l_inflation() {
    assert_eq!(inflation_of(2023, 0.02), (0.049, false));
    assert_eq!(inflation_of(2026, 0.018), (0.018, true));
}

/// Vrai PDF (police proportionnelle, montants alignés à droite, en-tête sur deux
/// lignes « Part salarié : Taux / À déduire / À payer »).
#[test]
fn lecture_d_un_vrai_pdf() {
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
    // la CSG « déductible de l'impôt sur le revenu » n'est pas l'impôt prélevé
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
    // un relevé bancaire n'est pas un bulletin
    assert!(pdf::parse(b"pas un pdf", &[]).is_err());
}

#[test]
fn avis_d_impot_fait_foi() {
    let h = TaxHousehold {
        adults: 2,
        children: 2,
        lives_alone: false,
        taxable_cents: 50_000_00,
        effective_rate_extra_cents: 0,
    };
    let est = estimate_tax(&h, None).unwrap();
    assert_eq!(est.parts, 3.0);
    assert!(!est.from_notice);
    // L'avis : 80 000 € imposables, plafonnement du quotient familial, tranche 30 %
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
    // Avis vide : ignoré
    assert!(
        !estimate_tax(&h, Some(&TaxNotice::default()))
            .unwrap()
            .from_notice
    );
}

#[test]
fn per_plus_deductible_apres_70_ans() {
    let slips = year(1, 2025, 6_000_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.tax = single(r.persons[0].net_taxable_annual_cents);
    inp.per_too_old = true;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert!(per.skipped && per.gain_cents.is_none());
    // Le plafond de l'avis remplace l'estimation, gain calculé tranche par tranche
    inp.per_too_old = false;
    let mut t = inp.tax.clone().unwrap();
    t.per_room_cents = Some(20_000_00);
    inp.tax = Some(t.clone());
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert_eq!(per.amount_cents, Some(20_000_00));
    assert_eq!(per.gain_cents, Some(t.saving(20_000_00)));
    assert!(per.gain_cents.unwrap() < (20_000_00.0 * t.marginal_rate) as Cents + 1);
}

#[test]
fn montants_de_bulletin() {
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

/// Bulletin Silae (2019 à aujourd'hui) : décimales avec un point, totaux du mois
/// dans un tableau en colonnes en bas de page.
#[test]
fn bulletin_silae() {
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

/// Ancien bulletin scanné (2012-2017), lu par OCR : décimales avec un point,
/// brut = heures × taux horaire, une lettre mal lue dans un intitulé.
#[test]
fn ancien_bulletin_scanne() {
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
    // Avant 2019, pas de prélèvement à la source : rien à signaler.
    assert!(
        !d.notes.iter().any(|n| n.contains("impôt")),
        "{:?}",
        d.notes
    );
}

/// Faux gras : chaque mot écrit deux fois au même endroit ; brut absent, déduit
/// de l'assiette déplafonnée ; net payé écrit sous son intitulé.
#[test]
fn net_sous_l_intitule_et_brut_deduit() {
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
fn employeur_mal_lu() {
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

/// Un PDF qui regroupe plusieurs mois (scan de l'année) donne un bulletin par mois.
#[test]
fn plusieurs_bulletins_dans_un_pdf() {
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

/// Avant janvier 2019 : pas d'impôt à la source, rien ne doit le réclamer.
#[test]
fn bulletin_d_avant_le_prelevement_a_la_source() {
    let mut p = Payslip {
        person_id: 1,
        month: "2014-06".into(),
        gross_cents: Some(3_000_00),
        net_taxable_cents: Some(2_420_00),
        net_paid_cents: 2_330_00,
        ..Default::default()
    };
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // Le net à payer saisi comme net avant impôt : cohérent sans impôt.
    p.net_before_tax_cents = Some(2_330_00);
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // Un « impôt » saisi sur un bulletin de 2014 est forcément une autre ligne.
    p.tax_cents = Some(80_00);
    assert!(
        p.checks().iter().any(|c| c.contains("janvier 2019")),
        "{:?}",
        p.checks()
    );
    // Le même bulletin en 2019 doit indiquer l'impôt.
    let mut q = p.clone();
    q.month = "2019-06".into();
    q.tax_cents = None;
    assert!(q.checks().iter().any(|c| c.contains("non renseigné")));
    assert!(!p.era().withholding && q.era().withholding);
}

/// Fin 2018 : l'impôt « qui aurait été prélevé » est affiché mais pas retenu.
#[test]
fn simulation_d_impot_fin_2018() {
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
fn annees_sans_prelevement_a_la_source() {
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
fn per_reste_deductible_apres_les_versements_de_l_annee() {
    let slips = year(1, 2025, 6_000_00);
    let today = d("2026-12-05");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    let mut t = single(r.persons[0].net_taxable_annual_cents).unwrap();
    t.per_room_cents = Some(5_000_00);
    inp.tax = Some(t.clone());
    // 2 000 € déjà versés : il reste 3 000 €, économie calculée sur le reste
    inp.per_paid_cents = 2_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert_eq!(per.amount_cents, Some(3_000_00), "{:?}", a.per);
    assert_eq!(per.gain_cents, Some(t.saving(3_000_00)));
    assert!(per.detail.contains("déjà versés"));
    // Plafond atteint : rien de plus à déduire
    inp.per_paid_cents = 5_000_00;
    let a = advice(&r, &inp, &[], &[1], today);
    let per = a.steps.iter().find(|s| s.key == "per").unwrap();
    assert!(per.done && per.gain_cents.is_none());
    assert!(per.title.contains("atteint"));
}

#[test]
fn per_apres_70_ans_par_personne() {
    // Deux salariés ; le premier a passé 70 ans : seul le plafond du second compte
    let mut slips = year(1, 2025, 6_000_00);
    slips.extend(year(2, 2025, 6_000_00));
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1, 2], today, 0.02);
    let mut inp = inputs();
    inp.emergency_gap_cents = -1_000_00;
    inp.tax = estimate_tax(
        &TaxHousehold {
            adults: 2,
            children: 0,
            lives_alone: false,
            taxable_cents: 120_000_00,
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
fn precaution_avant_les_projets_et_lep_d_abord() {
    let slips = year(1, 2025, 4_500_00);
    let today = d("2026-02-10");
    let r = report(&slips, &[], &[1], today, 0.02);
    let mut inp = inputs();
    // 2 275 € de reste, 3 000 € de précaution manquante, 500 € par mois de projets
    inp.projects_monthly_cents = 500_00;
    inp.projects_count = 1;
    let a = advice(&r, &inp, &[], &[1], today);
    let projets = a.steps.iter().find(|s| s.key == "projets").unwrap();
    assert!(
        projets.detail.contains("précaution passe d'abord"),
        "{}",
        projets.detail
    );
    let precaution = &a.steps[0];
    assert!(precaution.detail.starts_with("Sur un Livret A"));
    // Avec un LEP, ou un revenu fiscal de référence qui y donne droit
    inp.has_lep = true;
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(
        a.steps[0].detail.starts_with("D'abord sur ton LEP"),
        "{}",
        a.steps[0].detail
    );
    inp.has_lep = false;
    inp.rfr_cents = Some(20_000_00);
    let a = advice(&r, &inp, &[], &[1], today);
    assert!(a.steps[0].detail.contains("LEP"));
    assert_eq!(lep_rfr_limit(1.0), 23_028_00);
    assert_eq!(lep_rfr_limit(2.0), 23_028_00 + 2 * 6_149_00);
}

#[test]
fn impot_estime_avec_pensions_et_loyers() {
    // Couple de retraités : 5 000 € de pensions nettes par mois, × 1,10 au net imposable
    let pension = 30_000_00 + 3_000_00;
    let foyer = [
        PersonIncome {
            pensions_cents: pension,
            ..Default::default()
        },
        PersonIncome {
            pensions_cents: pension,
            ..Default::default()
        },
    ];
    let taxable = household_taxable(&foyer);
    assert_eq!(taxable, 66_000_00 - tax::PENSION_ALLOWANCE_CAP_CENTS);
    let t = estimate_tax(
        &TaxHousehold {
            adults: 2,
            children: 0,
            lives_alone: false,
            taxable_cents: taxable,
            effective_rate_extra_cents: 0,
        },
        None,
    )
    .unwrap();
    assert_eq!(t.marginal_rate, 0.30);
    assert!((t.tax_cents - 4_700_00).abs() < 200_00, "{}", t.tax_cents);
    // Salarié + studio loué 750 € par mois : 6 300 € imposables en plus (micro-foncier)
    let salarie = [PersonIncome {
        salaries_cents: 60_000_00,
        other_cents: (9_000_00_f64 * 0.70) as Cents,
        ..Default::default()
    }];
    assert_eq!(
        household_taxable(&salarie),
        tax::taxable_from_salaries(60_000_00) + 6_300_00
    );
}

/// Bulletins réels (Silae, 2019-2026) : les titres-restaurant sont déjà retirés
/// avant « Net à payer avant impôt ». Le net payé = net avant impôt − impôt ne
/// doit pas faire croire à un écart, ni envoyer le bulletin en vérification.
#[test]
fn titres_restaurant_deja_retires_avant_le_net() {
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
    // Mise en page classique : titres-restaurant retirés après le net avant impôt.
    p.net_paid_cents -= 99_75;
    assert!(p.checks().is_empty(), "{:?}", p.checks());
    // Un vrai écart reste signalé et bloque l'enregistrement direct.
    p.net_paid_cents -= 300_00;
    assert!(p.checks()[0].contains("écart"));
    assert!(!p.to_check(d("2026-04-01")).is_empty());
}

/// Seul un détail facultatif manque (mutuelle, coût employeur) : le bulletin
/// s'enregistre directement, le détail se complète plus tard.
#[test]
fn facultatif_manquant_jamais_a_verifier() {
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

/// Activité partielle ou indemnités journalières : le net dépasse le brut,
/// mais le net payé tombe juste. Alerte affichée, pas de vérification forcée.
#[test]
fn net_superieur_au_brut_explique() {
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
    // Net payé incohérent : le brut est peut-être mal lu, on le montre.
    p.net_paid_cents = 2_500_00;
    assert!(
        p.to_check(d("2020-05-01"))
            .iter()
            .any(|c| c.contains("vérifie les deux montants"))
    );
}
