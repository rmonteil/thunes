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
    let s = split(&a, 1_000_00, 2026);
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
    assert_eq!(split(&lib, 1_000_00, 2026).liberatoire_cents, 22_00);
    // Scale of the year of collection
    assert_eq!(split(&a, 1_000_00, 2025).social_cents, 246_00);
    let sales = Activity {
        regime: Regime::MicroVente,
        artisan: true,
        ..a.clone()
    };
    let s = split(&sales, 1_000_00, 2026);
    assert_eq!((s.social_cents, s.cfp_cents), (123_00, 3_00));
    // Custom rate (ACRE)
    let acre = Activity {
        rate_override: Some(0.128),
        ..a
    };
    assert_eq!(split(&acre, 1_000_00, 2026).social_cents, 128_00);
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
        regime: Regime::Reel,
        expense_rate: Some(0.2),
        ..a
    };
    let (t, _) = taxable(&real_regime, 100_000_00, 2026);
    assert_eq!(t, 80_000_00 - 24_800_00);
    // Madelin: 10 % + 15 % between 1 and 8 PASS; floor of 10 % of the PASS
    assert_eq!(madelin_ceiling(0), 4_806_00);
    assert_eq!(madelin_ceiling(100_000_00), 10_000_00 + 7_791_00);
}

#[test]
fn status_and_checks() {
    let today = d("2026-06-15");
    let mut i = inv(1, "2026-04-01", 1_000_00, None);
    assert_eq!(i.status(today), InvoiceStatus::EnRetard);
    i.due_on = Some(d("2026-07-01"));
    assert_eq!(i.status(today), InvoiceStatus::EnAttente);
    i.paid_on = Some(d("2026-06-01"));
    assert_eq!(i.status(today), InvoiceStatus::Payee);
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
    assert_eq!(st.ca_cap_cents, Some(83_600_00));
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
    let expected_net =
        (split(&a, 3_000_00, 2025).net_cents + 10 * split(&a, 3_000_00, 2026).net_cents) / 12;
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
    assert!(
        r.alerts
            .iter()
            .any(|x| x.level == "urgent" && x.title.contains("TVA"))
    );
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
    let rate = a.urssaf_rate(2026);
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
