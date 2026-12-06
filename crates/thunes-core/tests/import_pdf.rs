//! Lecture d'un vrai fichier PDF, de bout en bout.
#![allow(clippy::inconsistent_digit_grouping)]

use chrono::NaiveDate;
use thunes_core::import;

#[test]
fn reads_a_life_insurance_statement_pdf() {
    let bytes = include_bytes!("fixtures/releve-assurance-vie.pdf");
    let p = import::parse("releve.pdf", bytes).unwrap();
    assert_eq!(p.format, "PDF");
    assert_eq!(p.institution.as_deref(), Some("Yomoni"));
    assert_eq!(p.balances.len(), 1, "{:?}", p.balances);
    assert_eq!(p.balances[0].value_cents, 1234567);
    assert_eq!(
        p.balances[0].date,
        NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()
    );
    assert_eq!(p.invested[0].cents, 1000000);
}

#[test]
fn garbage_pdf_is_an_error_not_a_crash() {
    assert!(import::parse("x.pdf", b"%PDF-1.4 n'importe quoi").is_err());
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn check_balances(p: &import::Parsed) {
    use import::BalanceKind;
    let opening = p
        .balances
        .iter()
        .find(|b| b.kind == BalanceKind::Opening)
        .expect("ancien solde");
    let closing = p
        .balances
        .iter()
        .filter(|b| b.kind == BalanceKind::Closing)
        .max_by_key(|b| b.date)
        .expect("nouveau solde");
    let sum: i64 = p.operations.iter().map(|o| o.amount_cents).sum();
    assert_eq!(
        opening.value_cents + sum,
        closing.value_cents,
        "ancien solde + opérations = nouveau solde"
    );
}

#[test]
fn reads_operations_of_a_boursobank_statement() {
    let p = import::parse(
        "releve.pdf",
        include_bytes!("fixtures/releve-boursobank.pdf"),
    )
    .unwrap();
    assert_eq!(p.institution.as_deref(), Some("BoursoBank"));
    assert_eq!(
        p.account_hint.as_deref(),
        Some("FR7612345000010001234567899")
    );
    assert_eq!(
        p.operations.len(),
        27,
        "la ligne d'en-tête datée (RIB, période) n'est pas une opération"
    );
    check_balances(&p);
    let closing = p.balances.iter().max_by_key(|b| b.date).unwrap();
    assert_eq!(
        (closing.date, closing.date_guessed),
        (d("2026-11-30"), false),
        "« Nouveau solde en EUR » : fin de période"
    );
    let paypal = &p.operations[1];
    assert_eq!(paypal.amount_cents, -999);
    assert_eq!(
        paypal.label,
        "PRLV SEPA PayPal Europe S.a.r.l. et Cie 1000000000001/PAYPAL RUM TEST0000RUM"
    );
    assert_eq!(
        p.operations[2].amount_cents, 336238,
        "3.362,38 en colonne crédit"
    );
    assert_eq!(p.operations[0].date, d("2026-11-02"));
}

#[test]
fn reads_operations_of_a_banque_postale_statement() {
    let p = import::parse(
        "releve.pdf",
        include_bytes!("fixtures/releve-banque-postale.pdf"),
    )
    .unwrap();
    assert_eq!(
        p.institution.as_deref(),
        Some("La Banque Postale"),
        "malgré « depuis BoursoBank » dans un libellé"
    );
    assert_eq!(p.operations.len(), 25);
    assert_eq!(p.totals, Some((285881, 255049)));
    let debits: i64 = p
        .operations
        .iter()
        .filter(|o| o.amount_cents < 0)
        .map(|o| -o.amount_cents)
        .sum();
    assert_eq!(debits, 285881);
    check_balances(&p);
    let energy = p
        .operations
        .iter()
        .find(|o| o.label.starts_with("PRELEVEMENT DE TOTALENERGIES"))
        .unwrap();
    assert!(
        energy.label.ends_with("MANDAT : TEST000000000"),
        "{}",
        energy.label
    );
    assert_eq!((energy.date, energy.amount_cents), (d("2026-11-05"), -7300));
}

#[test]
fn splits_a_statement_with_several_accounts() {
    let all = import::parse_many(
        "releve.pdf",
        include_bytes!("fixtures/releve-multi-comptes.pdf"),
    )
    .unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].account_hint.as_deref(), Some("0011111A000"));
    assert_eq!(all[1].account_hint.as_deref(), Some("0022222B000"));
    assert_eq!(all[0].operations.len(), 4);
    assert_eq!(
        all[0].operations[0].date,
        d("2026-12-28"),
        "décembre de l'année précédant la fin de période"
    );
    assert_eq!(all[0].operations[2].date, d("2027-01-02"));
    assert_eq!(all[1].operations[0].amount_cents, 15000);
    for p in &all {
        check_balances(p);
    }
    // L'import simple prend le compte le plus fourni et le signale.
    let one = import::parse(
        "releve.pdf",
        include_bytes!("fixtures/releve-multi-comptes.pdf"),
    )
    .unwrap();
    assert_eq!(one.operations.len(), 4);
    assert!(one.notes.iter().any(|n| n.contains("2 comptes")));
}

#[test]
fn reads_a_bank_amortization_table_pdf() {
    use thunes_core::loan::{Deferral, InsuranceBase};
    let bytes = include_bytes!("fixtures/tableau-amortissement.pdf");
    let t = thunes_core::loan_table::parse("tableau.pdf", bytes, d("2000-01-01")).unwrap();
    assert!(t.anomalies.is_empty(), "{:?}", t.anomalies);
    assert_eq!(t.months, 300);
    assert_eq!(t.amount_cents, 220_000_00);
    assert!(t.dates_found);
    assert_eq!(t.first_due, d("2025-04-05"));
    assert_eq!(t.rate_pct, Some(3.4));
    assert_eq!(t.deferral, Deferral::Partiel);
    assert_eq!(t.deferral_months, 3);
    let ins = t.insurance.unwrap();
    assert_eq!(ins.base, InsuranceBase::Initial);
    assert_eq!(ins.monthly_cents, Some(110_00));
    assert_eq!(t.rows[0].principal_cents, 0);
    assert_eq!(t.rows[0].interest_cents, 623_33);
    assert_eq!(t.rows.last().unwrap().remaining_cents, 0);
    // en début de prêt, intérêts + assurance dépassent largement le capital remboursé
    let r = &t.rows[3];
    assert!(r.interest_cents + r.insurance_cents > r.principal_cents);
}

/// Relevé fictif dont la police n'a pas d'`/Encoding` et une table
/// `/ToUnicode` incomplète (le « ¤ » des en-têtes n'y est pas), comme les
/// polices « EX_CFF_… » de certains relevés La Banque Postale : la lecture
/// paniquait (« mise en page non prise en charge »).
fn statement_with_incomplete_font_map() -> Vec<u8> {
    use pdf_extract::{Dictionary, Object, Stream, dictionary};
    let mut doc = pdf_extract::Document::with_version("1.4");
    // ToUnicode : seulement l'ASCII imprimable, pas l'octet 0xA4.
    let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
        /CMapName /Test def 1 begincodespacerange <00> <FF> endcodespacerange\n\
        1 beginbfrange <20> <7E> <0020> endbfrange\n\
        endcmap CMapName currentdict /CMap defineresource pop end end";
    let tu = doc.add_object(Stream::new(Dictionary::new(), cmap.as_bytes().to_vec()));
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "EX_CFF_Fictive",
        "FirstChar" => 32, "LastChar" => 255,
        "Widths" => vec![Object::Integer(500); 224],
        "FontDescriptor" => dictionary! {
            "Type" => "FontDescriptor", "FontName" => "EX_CFF_Fictive", "Flags" => 32,
        },
        "ToUnicode" => tu,
    });
    let rows: [(f64, f64, &[u8]); 9] = [
        (40.0, 800.0, b"La Banque Postale"),
        (40.0, 780.0, b"Releve de votre CCP n 12 345 67 A 000"),
        (40.0, 700.0, b"Date"),
        (90.0, 700.0, b"Operation"),
        (400.0, 700.0, b"Debit (\xa4)"),
        (480.0, 700.0, b"Credit (\xa4)"),
        (200.0, 680.0, b"Ancien solde au 30/06/2026"),
        (490.0, 680.0, b"100,00"),
        (40.0, 660.0, b"02/07"),
    ];
    let mut ops = String::new();
    let add = |x: f64, y: f64, t: &[u8], ops: &mut String| {
        let esc: String = t
            .iter()
            .map(|&b| match b {
                b'(' | b')' | b'\\' => format!("\\{}", b as char),
                0x20..=0x7e => (b as char).to_string(),
                _ => format!("\\{:03o}", b),
            })
            .collect();
        ops.push_str(&format!("BT /F1 9 Tf {x} {y} Td ({esc}) Tj ET\n"));
    };
    for (x, y, t) in rows {
        add(x, y, t, &mut ops);
    }
    add(90.0, 660.0, b"ACHAT CB BOULANGERIE", &mut ops);
    add(410.0, 660.0, b"10,00", &mut ops);
    add(200.0, 640.0, b"Nouveau solde au 31/07/2026", &mut ops);
    add(490.0, 640.0, b"90,00", &mut ops);
    let content = doc.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
    let pages = doc.new_object_id();
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

#[test]
fn reads_a_statement_whose_font_map_is_incomplete() {
    let bytes = statement_with_incomplete_font_map();
    let p = import::parse("releve.pdf", &bytes).expect("relevé lisible");
    assert_eq!(p.institution.as_deref(), Some("La Banque Postale"));
    assert_eq!(p.operations.len(), 1, "{:?}", p.operations);
    assert_eq!(p.operations[0].amount_cents, -1000);
    check_balances(&p);
}
