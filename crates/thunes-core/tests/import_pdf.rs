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
