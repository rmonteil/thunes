use super::*;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn bnc() -> Activity {
    Activity {
        id: 1,
        person_id: 1,
        name: "Conseil".into(),
        regime: Regime::MicroBnc,
        artisan: false,
        liberatoire: false,
        vat_liable: false,
        quarterly: false,
        started_on: Some(d("2024-03-01")),
        rate_override: None,
        expense_rate: None,
        archived: false,
        ..Default::default()
    }
}

fn inv(id: i64, issued: &str, ht: Cents, paid: Option<&str>) -> Invoice {
    Invoice {
        id,
        activity_id: 1,
        number: format!("2026-{id:03}"),
        client: "ACME SAS".into(),
        issued_on: Some(d(issued)),
        amount_ht_cents: ht,
        paid_on: paid.map(d),
        ..Default::default()
    }
}

#[test]
fn micro_contributions_2026() {
    let a = bnc();
    let s = split(&a, 1_000_00, jan1(2026));
    // 25.6 % + CFP 0.2 %
    assert_eq!(
        (
            s.social_cents,
            s.cfp_cents,
            s.liberatoire_cents,
            s.net_cents
        ),
        (256_00, 2_00, 0, 742_00)
    );
    let lib = Activity {
        liberatoire: true,
        ..a.clone()
    };
    assert_eq!(split(&lib, 1_000_00, jan1(2026)).liberatoire_cents, 22_00);
    // Scale of the year of collection
    assert_eq!(split(&a, 1_000_00, jan1(2025)).social_cents, 246_00);
    let sales = Activity {
        regime: Regime::MicroSales,
        artisan: true,
        ..a.clone()
    };
    let s = split(&sales, 1_000_00, jan1(2026));
    assert_eq!((s.social_cents, s.cfp_cents), (123_00, 3_00));
    // Custom rate (ACRE)
    let acre = Activity {
        rate_override: Some(0.128),
        ..a
    };
    assert_eq!(split(&acre, 1_000_00, jan1(2026)).social_cents, 128_00);
}

#[test]
fn taxable_income_and_per() {
    let a = bnc();
    // 34 % allowance
    assert_eq!(taxable(&a, 30_000_00, 2026), (19_800_00, 19_800_00));
    // minimum allowance of €305
    assert_eq!(taxable(&a, 400_00, 2026), (95_00, 95_00));
    // versement libératoire: nothing at the progressive scale, but professional income for the PER
    let lib = Activity {
        liberatoire: true,
        ..a.clone()
    };
    assert_eq!(taxable(&lib, 30_000_00, 2026), (0, 19_800_00));
    // real regime: revenue - expenses - contributions
    let real_regime = Activity {
        regime: Regime::Real,
        expense_rate: Some(0.2),
        ..a
    };
    let (t, _) = taxable(&real_regime, 100_000_00, 2026);
    assert_eq!(t, 80_000_00 - 24_800_00);
    // Madelin: 10 % + 15 % between 1 and 8 PASS; floor of 10 % of the PASS
    assert_eq!(madelin_ceiling(0, 2026), 4_806_00);
    assert_eq!(madelin_ceiling(100_000_00, 2026), 10_000_00 + 7_791_00);
    // prévoyance / health: 3.75 % of the profit + 7 % of the PASS (48 060 € in 2026),
    // at most 3 % of 8 PASS (BOI-BIC-CHG-40-50-40-20 § 90)
    assert_eq!(madelin_health_ceiling(56_000_00, 2026), 2_100_00 + 3_364_20);
    assert_eq!(madelin_health_ceiling(-4_500_00, 2026), 3_364_20);
    assert_eq!(madelin_health_ceiling(400_000_00, 2026), 11_534_40);
    // loss of business: 1.875 % of the profit, at least 2.5 % of the PASS
    assert_eq!(madelin_job_loss_ceiling(56_000_00, 2026), 1_201_50);
    assert_eq!(madelin_job_loss_ceiling(100_000_00, 2026), 1_875_00);
    // contributions come off the profit, within their ceilings
    let insured = Activity {
        madelin_health_cents: Some(9_000_00),
        madelin_job_loss_cents: Some(500_00),
        ..real_regime.clone()
    };
    let before = 80_000_00 - 24_800_00;
    let health = madelin_health_ceiling(before, 2026);
    assert_eq!(taxable(&insured, 100_000_00, 2026).0, before - health - 500_00);
    let d = madelin_deductions(&insured, before, 2026);
    assert_eq!(d.excess_cents(), 9_000_00 - health);
}

#[test]
fn status_and_checks() {
    let today = d("2026-06-15");
    let mut i = inv(1, "2026-04-01", 1_000_00, None);
    assert_eq!(i.status(today), InvoiceStatus::Late);
    i.due_on = Some(d("2026-07-01"));
    assert_eq!(i.status(today), InvoiceStatus::Pending);
    i.paid_on = Some(d("2026-06-01"));
    assert_eq!(i.status(today), InvoiceStatus::Paid);
    assert!(i.validate(today).is_ok());
    i.paid_on = Some(d("2026-07-01"));
    assert!(i.validate(today).is_err());
    let mut v = inv(2, "2026-04-01", 1_000_00, Some("2026-04-20"));
    v.vat_cents = 200_00;
    let checks = v.checks(Some(&bnc()), today);
    assert!(checks.iter().any(|c| c.contains("franchise")));
    v.vat_cents = 150_00;
    let vat = Activity {
        vat_liable: true,
        ..bnc()
    };
    assert!(
        v.checks(Some(&vat), today)
            .iter()
            .any(|c| c.contains("15,0 %"))
    );
}

#[test]
fn report_budget_and_alerts() {
    let today = d("2026-11-10");
    let a = bnc();
    let mut invoices = vec![];
    // €3,000 excl. tax collected every month of 2025 and 2026 (up to October)
    let mut id = 0;
    for y in [2025, 2026] {
        for m in 1..=12 {
            if y == 2026 && m > 10 {
                continue;
            }
            id += 1;
            invoices.push(inv(
                id,
                &format!("{y}-{m:02}-01"),
                3_000_00,
                Some(&format!("{y}-{m:02}-20")),
            ));
        }
    }
    // one late invoice
    invoices.push(inv(99, "2026-09-01", 5_000_00, None));
    let r = report(&[a.clone()], &invoices, &[1], today);
    let st = &r.activities[0];
    assert_eq!(st.revenue_ytd_cents, 30_000_00);
    assert_eq!(st.overdue_count, 1);
    assert_eq!(st.unpaid_cents, 5_000_00);
    assert_eq!(st.revenue_cap_cents, Some(83_600_00));
    // ≈ €36,000 projected: under the €37,500 VAT threshold
    assert!(st.revenue_projected_cents > 34_000_00 && st.revenue_projected_cents < 37_500_00);
    assert!(r.alerts.iter().any(|a| a.title.contains("retard")));
    // October declaration (closed) then November (current)
    assert_eq!(st.declarations.len(), 2);
    assert_eq!(st.declarations[0].label, "octobre 2026");
    assert_eq!(st.declarations[0].revenue_cents, 3_000_00);
    assert_eq!(st.declarations[0].due_cents, 774_00);
    assert_eq!(st.declarations[0].deadline, d("2026-11-30"));
    assert!(
        r.alerts
            .iter()
            .any(|a| a.title.contains("déclaration URSSAF"))
    );
    // Budget: last 12 months = Dec. 2025 to Nov. 2026, 11 collections
    let p = &r.persons[0];
    assert_eq!(p.months, 12);
    let expected_net = (split(&a, 3_000_00, jan1(2025)).net_cents
        + 10 * split(&a, 3_000_00, jan1(2026)).net_cents)
        / 12;
    assert!((p.net_monthly_cents - expected_net).abs() <= 1);
    // Activity opened before February 2025: income tax starts from 2025 (€36,000 × 66 %)
    assert_eq!(p.basis, "2025");
    assert_eq!(p.taxable_cents, 23_760_00);
    assert_eq!(
        linked_monthly(&[a], &invoices, 1, today),
        Some(p.net_monthly_cents)
    );
}

#[test]
fn vat_thresholds_and_prorated_ceiling() {
    let today = d("2026-09-30");
    let a = Activity {
        started_on: Some(d("2026-07-01")),
        ..bnc()
    };
    let invoices = vec![
        inv(1, "2026-07-01", 20_000_00, Some("2026-07-10")),
        inv(2, "2026-08-01", 2_000_00, Some("2026-08-10")),
    ];
    let r = report(&[a], &invoices, &[1], today);
    let st = &r.activities[0];
    // created on July 1st: 184 days out of 365
    assert_eq!(
        st.vat_threshold_cents,
        Some((37_500_00f64 * 184.0 / 365.0).round() as Cents)
    );
    // €22,000 is over the prorated increased threshold but under €41,250: to
    // check with the tax office, not announced as due (audit, 2026-10-01 case).
    assert!(r.alerts.iter().any(|x| x.level == "attention" && x.title.contains("à vérifier")));
    assert!(r.alerts.iter().all(|x| x.kind != "tva_due"));
    let big = vec![inv(1, "2026-07-01", 42_000_00, Some("2026-07-10"))];
    let a = Activity {
        started_on: Some(d("2026-07-01")),
        ..bnc()
    };
    let r = report(&[a], &big, &[1], today);
    assert!(r.alerts.iter().any(|x| x.level == "urgent" && x.kind == "tva_due"));
    // recent activity: income tax on the elapsed months, annualized
    assert!(r.persons[0].basis.contains("derniers mois"));
}

#[test]
fn quarterly() {
    let a = Activity {
        quarterly: true,
        ..bnc()
    };
    let today = d("2026-04-20");
    let invs = vec![
        inv(1, "2026-01-05", 1_000_00, Some("2026-02-01")),
        inv(2, "2026-04-05", 500_00, Some("2026-04-10")),
    ];
    let refs: Vec<&Invoice> = invs.iter().collect();
    let ds = declarations(&a, &refs, today);
    assert_eq!(ds[0].label, "1er trimestre 2026");
    assert_eq!(ds[0].deadline, d("2026-04-30"));
    assert_eq!(ds[0].revenue_cents, 1_000_00);
    assert_eq!(ds[1].label, "2e trimestre 2026");
    assert!(ds[1].running);
    // after April 30th, the 1st quarter is declared: only the current period remains
    let ds = declarations(&a, &refs, d("2026-05-02"));
    assert_eq!(ds.len(), 1);
    assert_eq!(ds[0].deadline, d("2026-07-31"));
}

#[test]
fn payment_matching() {
    let mut a = inv(1, "2026-03-01", 1_000_00, None);
    a.vat_cents = 200_00;
    let mut b = inv(2, "2026-03-05", 1_000_00, None);
    b.vat_cents = 200_00;
    b.client = "Globex".into();
    let credits = [
        Credit {
            id: 10,
            account_id: 5,
            date: d("2026-02-20"),
            label: "VIR ACME",
            amount_cents: 1_200_00,
        },
        Credit {
            id: 11,
            account_id: 5,
            date: d("2026-03-20"),
            label: "VIR SEPA GLOBEX CORP",
            amount_cents: 1_200_00,
        },
        Credit {
            id: 12,
            account_id: 5,
            date: d("2026-03-25"),
            label: "VIR SEPA ACME SAS",
            amount_cents: 1_200_00,
        },
    ];
    let m = match_payments(&[a, b], &credits);
    // before issue: discarded; the client's name breaks the tie
    assert_eq!(
        m.iter()
            .map(|x| (x.invoice_id, x.operation_id))
            .collect::<Vec<_>>(),
        [(1, 12), (2, 11)]
    );
}

#[test]
fn read_invoice_vat_exempt() {
    let text = "\
Jeanne Martin - Graphiste                         SIRET 123 456 789 00012
FACTURE N° 2026-014
Date de facture : 12/03/2026
Facturé à :
Boulangerie Dupont SARL
12 rue des Lilas 69000 Lyon
Désignation                     Quantité    Prix unitaire     Total
Création de logo                1           800,00            800,00
Déclinaison carte de visite     1           150,00            150,00
Total HT                                                      950,00
TVA non applicable, art. 293 B du CGI
Net à payer                                                   950,00 €
Date d'échéance : 11/04/2026
";
    let d0 = pdf::parse_lines(&pdf::lines_for_tests(text));
    assert_eq!(d0.invoice.number, "2026-014");
    assert_eq!(d0.invoice.client, "Boulangerie Dupont SARL");
    assert_eq!(d0.invoice.issued_on, Some(d("2026-03-12")));
    assert_eq!(d0.invoice.due_on, Some(d("2026-04-11")));
    assert_eq!(
        (d0.invoice.amount_ht_cents, d0.invoice.vat_cents),
        (950_00, 0)
    );
    assert!(d0.vat_exempt_mention);
    assert_eq!(d0.found, 4);
}

#[test]
fn read_invoice_with_vat() {
    let text = "\
ACME CONSEIL EURL                  N° TVA intracommunautaire : FR12 123456789
Facture                            F-0042
Client : Globex Corporation
Date : 05/10/2026
Mission de conseil octobre         10 jours     500,00      5 000,00
Total HT                                                    5 000,00
TVA 20 %                                                    1 000,00
Total TTC                                                   6 000,00
Facture acquittée le 20/10/2026
";
    let d0 = pdf::parse_lines(&pdf::lines_for_tests(text));
    assert_eq!(d0.invoice.number, "F-0042");
    assert_eq!(d0.invoice.client, "Globex Corporation");
    assert_eq!(d0.invoice.issued_on, Some(d("2026-10-05")));
    assert_eq!(d0.invoice.paid_on, Some(d("2026-10-20")));
    assert_eq!(
        (d0.invoice.amount_ht_cents, d0.invoice.vat_cents),
        (5_000_00, 1_000_00)
    );
    assert!(d0.notes.is_empty(), "{:?}", d0.notes);
}

#[test]
fn vat_due_from_january_1st_after_exceeding_last_year() {
    let today = d("2026-06-15");
    let a = bnc();
    // €39,000 collected in 2025, €15,000 in 2026: under the threshold this year
    let invoices = vec![
        inv(1, "2025-03-01", 39_000_00, Some("2025-03-20")),
        inv(2, "2026-03-01", 15_000_00, Some("2026-03-20")),
    ];
    let r = report(std::slice::from_ref(&a), &invoices, &[1], today);
    let alert = r
        .alerts
        .iter()
        .find(|x| x.kind == "tva_due")
        .expect("alerte TVA");
    assert_eq!(alert.level, "urgent");
    assert!(
        alert.title.contains("depuis le 1er janvier"),
        "{}",
        alert.title
    );
    assert!(alert.text.contains(&euros(39_000_00)), "{}", alert.text);
    // Under the threshold last year: nothing
    let invoices = vec![
        inv(1, "2025-03-01", 30_000_00, Some("2025-03-20")),
        inv(2, "2026-03-01", 15_000_00, Some("2026-03-20")),
    ];
    assert!(
        report(std::slice::from_ref(&a), &invoices, &[1], today)
            .alerts
            .iter()
            .all(|x| x.kind != "tva_due")
    );
    // Already liable for VAT: no alert
    let liable = Activity {
        vat_liable: true,
        ..a
    };
    let invoices = vec![inv(1, "2025-03-01", 39_000_00, Some("2025-03-20"))];
    assert!(
        report(&[liable], &invoices, &[1], today)
            .alerts
            .iter()
            .all(|x| !x.kind.starts_with("tva"))
    );
}

#[test]
fn thresholds_assessed_per_person() {
    let today = d("2026-12-01");
    let a = bnc();
    let b = Activity {
        id: 2,
        name: "Formation".into(),
        ..bnc()
    };
    // Two BNC activities of €25,000 each: €50,000 for the same person
    let mut invoices = vec![inv(1, "2026-03-01", 25_000_00, Some("2026-03-20"))];
    let mut other = inv(2, "2026-04-01", 25_000_00, Some("2026-04-20"));
    other.activity_id = 2;
    invoices.push(other);
    let r = report(&[a.clone(), b.clone()], &invoices, &[1], today);
    assert!(
        r.alerts
            .iter()
            .any(|x| x.kind == "tva_due" && x.title.contains("Conseil + Formation")),
        "{:?}",
        r.alerts
    );
    // Each activity keeps its own figures
    assert_eq!(r.activities.len(), 2);
    assert_eq!(r.activities[0].revenue_ytd_cents, 25_000_00);
    // Two different people: each under the threshold
    let b2 = Activity { person_id: 2, ..b };
    let r = report(&[a, b2], &invoices, &[1, 2], today);
    assert!(
        r.alerts.iter().all(|x| !x.kind.starts_with("tva")),
        "{:?}",
        r.alerts
    );
}

#[test]
fn effective_rate_basis_with_versement_liberatoire() {
    let today = d("2026-11-10");
    let a = Activity {
        liberatoire: true,
        ..bnc()
    };
    let invoices: Vec<Invoice> = (1..=12)
        .map(|m| {
            inv(
                m,
                &format!("2025-{m:02}-01"),
                3_000_00,
                Some(&format!("2025-{m:02}-10")),
            )
        })
        .collect();
    let p = &report(&[a], &invoices, &[1], today).persons[0];
    // €36,000 × 66 %: outside the progressive scale, but used for the effective rate
    assert_eq!(p.taxable_cents, 0);
    assert_eq!(p.liberatoire_base_cents, 23_760_00);
}

#[test]
fn contributions_due_not_paid() {
    let a = bnc();
    let invs = vec![
        inv(1, "2026-10-20", 1_000_00, Some("2026-11-05")),
        inv(2, "2026-12-01", 2_000_00, Some("2026-12-03")),
    ];
    let today = d("2026-12-07");
    let rate = a.urssaf_rate_on(d("2026-06-01"));
    let due = |c: Cents| (c as f64 * rate).round() as Cents;
    // November (closed, to be paid before December 31st) + December (current)
    let all = unpaid_dues(std::slice::from_ref(&a), &invs, &[1], &[], today);
    assert_eq!(all, due(1_000_00) + due(2_000_00));
    // an URSSAF direct debit since November 30th: November is paid
    let paid = [(d("2026-12-04"), "PRLV URSSAF MICRO")];
    assert_eq!(
        unpaid_dues(std::slice::from_ref(&a), &invs, &[1], &paid, today),
        due(2_000_00)
    );
    // CESU is not a self-employed contribution
    let cesu = [(d("2026-12-04"), "PRLV URSSAF CESU")];
    assert_eq!(
        unpaid_dues(std::slice::from_ref(&a), &invs, &[1], &cesu, today),
        all
    );
    // another person in the household: nothing
    assert_eq!(
        unpaid_dues(std::slice::from_ref(&a), &invs, &[2], &[], today),
        0
    );
}

// ------------------------------------------------- activity periods (resumed micro-entreprise)

#[test]
fn acre_runs_to_the_end_of_the_third_following_quarter() {
    // Example of entreprendre.service-public.gouv.fr: start on 3 September 2026, end on 30 June 2027.
    let a = Activity {
        started_on: Some(d("2026-09-03")),
        acre: true,
        ..bnc()
    };
    assert_eq!(a.acre_until(), Some(d("2027-06-30")));
    // From 1 July 2026: contributions at 75 % of the normal rate.
    assert!((a.social_rate_on(d("2026-10-15")) - 0.256 * 0.75).abs() < 1e-9);
    assert!((a.social_rate_on(d("2027-06-30")) - 0.256 * 0.75).abs() < 1e-9);
    assert!((a.social_rate_on(d("2027-07-01")) - 0.256).abs() < 1e-9);
    // Created before 1 July 2026: 50 %.
    let early = Activity {
        started_on: Some(d("2026-03-15")),
        ..a.clone()
    };
    assert_eq!(early.acre_until(), Some(d("2026-12-31")));
    assert_eq!(
        split(&early, 1_000_00, d("2026-05-01")).social_cents,
        128_00
    );
    // CFP and versement libératoire are not reduced.
    assert_eq!(split(&early, 1_000_00, d("2026-05-01")).cfp_cents, 2_00);
    // A custom rate replaces everything.
    let custom = Activity {
        rate_override: Some(0.1),
        ..a.clone()
    };
    assert_eq!(custom.acre_until(), None);
    // ACRE needs a start date, and the micro regime.
    assert!(
        Activity {
            started_on: None,
            ..a.clone()
        }
        .validate()
        .is_err()
    );
    assert!(
        Activity {
            regime: Regime::Real,
            ..a
        }
        .validate()
        .is_err()
    );
}

#[test]
fn siret_and_dates_are_checked() {
    assert!(siret_is_valid("732 829 320 00074"));
    assert!(!siret_is_valid("73282932000075"));
    assert!(!siret_is_valid("7328293200007"));
    let a = Activity {
        siret: "73282932000075".into(),
        ..bnc()
    };
    assert!(a.validate().is_err());
    let a = Activity {
        started_on: Some(d("2026-10-01")),
        ended_on: Some(d("2016-06-30")),
        ..bnc()
    };
    assert!(a.validate().is_err());
}

/// Léa ran a micro-entreprise from 2013 to 2016, and started a new one on 1 October 2026.
fn old_and_new() -> (Vec<Activity>, Vec<Invoice>) {
    let old = Activity {
        id: 1,
        started_on: Some(d("2013-09-01")),
        ended_on: Some(d("2016-06-30")),
        archived: true,
        ..bnc()
    };
    let new = Activity {
        id: 2,
        name: "Conseil (2026)".into(),
        started_on: Some(d("2026-10-01")),
        ..bnc()
    };
    let mut invoices = vec![
        inv(1, "2014-06-02", 2_000_00, Some("2014-06-20")),
        inv(2, "2016-05-02", 2_000_00, Some("2016-05-20")),
        // never paid, ten years ago
        inv(3, "2016-06-15", 900_00, None),
    ];
    for i in [
        inv(11, "2026-10-05", 3_000_00, Some("2026-10-20")),
        inv(12, "2026-11-05", 3_000_00, Some("2026-11-20")),
    ] {
        invoices.push(Invoice {
            activity_id: 2,
            ..i
        });
    }
    (vec![old, new], invoices)
}

#[test]
fn a_micro_stopped_ten_years_ago_does_not_weigh_on_the_new_one() {
    let (acts, invoices) = old_and_new();
    let today = d("2026-12-07");
    let r = report(&acts, &invoices, &[1], today);
    let p = &r.persons[0];
    // Average over the 3 months of the new activity, not over 12 months.
    assert_eq!(p.months, 3);
    assert_eq!(p.basis, "3 derniers mois, ramenés à l'année");
    assert_eq!(p.net_monthly_cents, 2 * 3 * 742_00 / 3);
    // Taxable: €6,000 over 3 months, annualized (× 4), after the 34 % allowance.
    assert_eq!(p.taxable_cents, 24_000_00 * 66 / 100);
    // The old unpaid invoice is neither late nor to collect.
    assert!(!r.alerts.iter().any(|a| a.kind == "retard"));
    let old = r.activities.iter().find(|s| s.activity_id == 1).unwrap();
    assert_eq!((old.unpaid_cents, old.overdue_count), (0, 0));
    assert!(old.declarations.is_empty());
    // The new activity: ceiling prorated from 1 October (92 days out of 365).
    let new = r.activities.iter().find(|s| s.activity_id == 2).unwrap();
    assert_eq!(
        new.revenue_cap_cents,
        Some((83_600_00_f64 * 92.0 / 365.0).round() as Cents)
    );
    // Nothing due to URSSAF for the old one.
    assert_eq!(
        unpaid_dues(&acts, &invoices, &[1], &[], today),
        declarations(
            &acts[1],
            &invoices
                .iter()
                .filter(|i| i.activity_id == 2)
                .collect::<Vec<_>>(),
            today
        )
        .iter()
        .map(|d| d.due_cents)
        .sum::<Cents>()
    );
}

#[test]
fn an_activity_resumed_under_the_same_name_restarts_its_average() {
    // Same activity reused for the new period, without dates.
    let (acts, invoices) = old_and_new();
    let reused = Activity {
        id: 1,
        started_on: Some(d("2013-09-01")),
        ..bnc()
    };
    let invoices: Vec<Invoice> = invoices
        .into_iter()
        .filter(|i| i.paid_on.is_some())
        .map(|i| Invoice {
            activity_id: 1,
            ..i
        })
        .collect();
    let r = report(&[reused], &invoices, &[1], d("2026-12-07"));
    assert_eq!(r.persons[0].months, 3);
    drop(acts);
}

#[test]
fn declarations_stop_after_the_end_date() {
    let a = Activity {
        started_on: Some(d("2024-01-01")),
        ended_on: Some(d("2026-10-31")),
        archived: true,
        ..bnc()
    };
    let invoices = [inv(1, "2026-10-05", 1_000_00, Some("2026-10-20"))];
    let mine: Vec<&Invoice> = invoices.iter().collect();
    // November 10: October still to declare (before 30 November), nothing for November.
    let ds = declarations(&a, &mine, d("2026-11-10"));
    assert_eq!(ds.len(), 1);
    assert_eq!((ds[0].revenue_cents, ds[0].running), (1_000_00, false));
    assert!(a.followed(d("2026-11-30")) && !a.followed(d("2026-12-01")));
    assert!(declarations(&a, &mine, d("2026-12-05")).is_empty());
}

#[test]
fn imported_invoices_go_to_the_activity_of_their_date_or_siret() {
    let (mut acts, _) = old_and_new();
    // Chosen: the old one; issued in 2026: the new one.
    assert_eq!(best_activity(&acts, 1, &[], Some(d("2026-11-02"))), 2);
    // Issued in 2015: stays in the old one.
    assert_eq!(best_activity(&acts, 1, &[], Some(d("2015-11-02"))), 1);
    // The SIRET printed on the invoice wins.
    acts[0].siret = "73282932000074".into();
    assert_eq!(
        best_activity(&acts, 2, &["73282932000074".into()], Some(d("2026-11-02"))),
        1
    );
    // An invoice outside the period of its activity is flagged.
    let i = inv(1, "2026-11-02", 1_000_00, None);
    assert!(
        i.to_check(Some(&acts[0]), d("2026-12-07"))
            .iter()
            .any(|m| m.contains("hors de la période"))
    );
    assert!(i.to_check(Some(&acts[1]), d("2026-12-07")).is_empty());
}

/// Official examples of entreprendre.service-public.gouv.fr F23257.
#[test]
fn first_declaration_of_a_new_activity() {
    let monthly = Activity {
        started_on: Some(d("2026-03-06")),
        ..bnc()
    };
    let paid = [
        inv(1, "2026-03-10", 1_000_00, Some("2026-03-20")),
        inv(2, "2026-06-10", 500_00, Some("2026-06-20")),
    ];
    let paid: Vec<&Invoice> = paid.iter().collect();
    // In April, nothing to declare yet: one running period.
    let ds = declarations(&monthly, &paid, d("2026-04-10"));
    assert_eq!(ds.len(), 1);
    assert!(ds[0].running);
    assert_eq!(ds[0].deadline, d("2026-07-31"));
    let ds = declarations(&monthly, &paid, d("2026-07-05"));
    assert_eq!(ds[0].label, "mars à juin 2026");
    assert_eq!(ds[0].deadline, d("2026-07-31"));
    assert_eq!(ds[0].revenue_cents, 1_500_00);
    assert_eq!(ds[1].label, "juillet 2026");
    // Then every month.
    let ds = declarations(&monthly, &paid, d("2026-08-05"));
    assert_eq!(ds[0].label, "juillet 2026");
    assert_eq!(ds[0].deadline, d("2026-08-31"));
    let quarterly = Activity {
        started_on: Some(d("2026-04-12")),
        quarterly: true,
        ..bnc()
    };
    let ds = declarations(&quarterly, &[], d("2026-10-02"));
    assert_eq!(ds[0].label, "avril à septembre 2026");
    assert_eq!(ds[0].deadline, d("2026-10-31"));
    // Stopped before: declared the month after the end.
    let stopped = Activity {
        ended_on: Some(d("2026-04-15")),
        ..monthly
    };
    let ds = declarations(&stopped, &paid, d("2026-05-02"));
    assert_eq!((ds[0].from, ds[0].deadline), (d("2026-03-06"), d("2026-05-31")));
}

/// Rates changed on 1 October 2022 and 1 July 2024, not on 1 January.
#[test]
fn past_rates_are_dated_to_the_day() {
    let a = Activity {
        started_on: Some(d("2020-01-01")),
        ..bnc()
    };
    assert_eq!(split(&a, 30_000_00, d("2023-06-01")).social_cents, 6_330_00);
    for (regime, day, rate) in [
        (Regime::MicroBnc, "2022-09-30", 0.22),
        (Regime::MicroBnc, "2022-10-01", 0.211),
        (Regime::MicroBnc, "2024-06-30", 0.211),
        (Regime::MicroBnc, "2024-07-01", 0.231),
        (Regime::MicroCipav, "2024-03-01", 0.212),
        (Regime::MicroCipav, "2024-07-01", 0.232),
        (Regime::MicroSales, "2022-11-01", 0.123),
        (Regime::MicroServices, "2022-11-01", 0.212),
        (Regime::MicroBnc, "2027-01-01", 0.256),
    ] {
        assert_eq!(regime.social_rate(d(day)), rate, "{regime:?} {day}");
    }
}

/// Chamber tax of a craftsman: 0.48 % of services, only above €5,000 a year.
#[test]
fn chamber_tax_of_craftsmen() {
    let a = Activity {
        regime: Regime::MicroServices,
        artisan: true,
        ..bnc()
    };
    let day = d("2026-06-01");
    let without = split(&a, 4_000_00, day);
    assert_eq!(split_in_year(&a, 4_000_00, day, 4_000_00), without);
    let with = split_in_year(&a, 4_000_00, day, 40_000_00);
    assert_eq!(with.cfp_cents - without.cfp_cents, 19_20);
    assert_eq!(without.net_cents - with.net_cents, 19_20);
    assert_eq!(split_in_year(&bnc(), 4_000_00, day, 40_000_00), split(&bnc(), 4_000_00, day));
}

#[test]
fn creation_deadlines() {
    assert_eq!(acre_request_deadline(d("2026-11-01")), d("2026-12-31"));
    // Example of entreprendre.service-public.gouv.fr: September 2026 → 30 December 2026.
    assert_eq!(
        liberatoire_option_deadline(d("2026-09-14")),
        d("2026-12-30")
    );
    assert_eq!(
        liberatoire_option_deadline(d("2026-11-01")),
        d("2027-02-27")
    );
    assert_eq!(cfe_return_deadline(d("2026-11-01")), d("2026-12-31"));
}

#[test]
fn read_invoice_siret() {
    let text = "\
Jeanne Martin - Graphiste                         SIRET : 732 829 320 00074
FACTURE N° 2026-015
Date de facture : 12/03/2026
Client : ACME SAS, Siret 123 456 789 00012
Total HT                                                      950,00
";
    let d0 = pdf::parse_lines(&pdf::lines_for_tests(text));
    // Only valid numbers are kept.
    assert_eq!(d0.sirets, ["73282932000074"]);
}

/// €10,000 collected in February 2027, by hand: 12.3 %, 21.2 % and 25.6 % of
/// revenue (entreprendre.service-public.gouv.fr F36232), training contribution
/// of 0.1 %, 0.3 % or 0.2 %, and 75 % of the rate during the ACRE (F11677:
/// 15.9 % instead of 21.2 % for services).
#[test]
fn micro_contributions_2027_by_hand() {
    let day = d("2027-02-01");
    let started = Some(d("2026-09-03")); // ACRE until 30 June 2027
    for (regime, artisan, social, cfp, with_acre) in [
        (Regime::MicroSales, false, 1_230_00, 10_00, 922_50),
        (Regime::MicroServices, true, 2_120_00, 30_00, 1_590_00),
        (Regime::MicroBnc, false, 2_560_00, 20_00, 1_920_00),
    ] {
        let a = Activity {
            regime,
            artisan,
            started_on: started,
            ..bnc()
        };
        let s = split(&a, 10_000_00, day);
        assert_eq!((s.social_cents, s.cfp_cents), (social, cfp), "{regime:?}");
        assert_eq!(s.net_cents, 10_000_00 - social - cfp);
        let acre = Activity { acre: true, ..a };
        assert_eq!(acre.acre_until(), Some(d("2027-06-30")));
        assert_eq!(split(&acre, 10_000_00, day).social_cents, with_acre, "{regime:?}");
        // Back to the full rate the day after.
        assert_eq!(split(&acre, 10_000_00, d("2027-07-01")).social_cents, social);
    }
    // Versement libératoire: 2.2 % of liberal revenue on top.
    let lib = Activity {
        liberatoire: true,
        ..bnc()
    };
    assert_eq!(split(&lib, 10_000_00, day).liberatoire_cents, 220_00);
}
