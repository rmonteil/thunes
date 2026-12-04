//! Lecture d'un vrai fichier PDF, de bout en bout.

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
    assert_eq!(p.balances[0].date, NaiveDate::from_ymd_opt(2026, 6, 30).unwrap());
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
    let opening = p.balances.iter().find(|b| b.kind == BalanceKind::Opening).expect("ancien solde");
    let closing = p.balances.iter().filter(|b| b.kind == BalanceKind::Closing).max_by_key(|b| b.date).expect("nouveau solde");
    let sum: i64 = p.operations.iter().map(|o| o.amount_cents).sum();
    assert_eq!(opening.value_cents + sum, closing.value_cents, "ancien solde + opérations = nouveau solde");
}

#[test]
fn reads_operations_of_a_boursobank_statement() {
    let p = import::parse("releve.pdf", include_bytes!("fixtures/releve-boursobank.pdf")).unwrap();
    assert_eq!(p.institution.as_deref(), Some("BoursoBank"));
    assert_eq!(p.account_hint.as_deref(), Some("FR7612345000010001234567899"));
    assert_eq!(p.operations.len(), 27, "la ligne d'en-tête datée (RIB, période) n'est pas une opération");
    check_balances(&p);
    let closing = p.balances.iter().max_by_key(|b| b.date).unwrap();
    assert_eq!((closing.date, closing.date_guessed), (d("2026-11-30"), false), "« Nouveau solde en EUR » : fin de période");
    let paypal = &p.operations[1];
    assert_eq!(paypal.amount_cents, -999);
    assert_eq!(paypal.label, "PRLV SEPA PayPal Europe S.a.r.l. et Cie 1000000000001/PAYPAL RUM TEST0000RUM");
    assert_eq!(p.operations[2].amount_cents, 336238, "3.362,38 en colonne crédit");
    assert_eq!(p.operations[0].date, d("2026-11-02"));
}

#[test]
fn reads_operations_of_a_banque_postale_statement() {
    let p = import::parse("releve.pdf", include_bytes!("fixtures/releve-banque-postale.pdf")).unwrap();
    assert_eq!(p.institution.as_deref(), Some("La Banque Postale"), "malgré « depuis BoursoBank » dans un libellé");
    assert_eq!(p.operations.len(), 25);
    assert_eq!(p.totals, Some((285881, 255049)));
    let debits: i64 = p.operations.iter().filter(|o| o.amount_cents < 0).map(|o| -o.amount_cents).sum();
    assert_eq!(debits, 285881);
    check_balances(&p);
    let energy = p.operations.iter().find(|o| o.label.starts_with("PRELEVEMENT DE TOTALENERGIES")).unwrap();
    assert!(energy.label.ends_with("MANDAT : TEST000000000"), "{}", energy.label);
    assert_eq!((energy.date, energy.amount_cents), (d("2026-11-05"), -7300));
}

#[test]
fn splits_a_statement_with_several_accounts() {
    let all = import::parse_many("releve.pdf", include_bytes!("fixtures/releve-multi-comptes.pdf")).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].account_hint.as_deref(), Some("0011111A000"));
    assert_eq!(all[1].account_hint.as_deref(), Some("0022222B000"));
    assert_eq!(all[0].operations.len(), 4);
    assert_eq!(all[0].operations[0].date, d("2026-12-28"), "décembre de l'année précédant la fin de période");
    assert_eq!(all[0].operations[2].date, d("2027-01-02"));
    assert_eq!(all[1].operations[0].amount_cents, 15000);
    for p in &all {
        check_balances(p);
    }
    // L'import simple prend le compte le plus fourni et le signale.
    let one = import::parse("releve.pdf", include_bytes!("fixtures/releve-multi-comptes.pdf")).unwrap();
    assert_eq!(one.operations.len(), 4);
    assert!(one.notes.iter().any(|n| n.contains("2 comptes")));
}
