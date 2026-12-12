//! Samples from the ANTS specification (v3.3.2, annex 16), signed with the
//! ANTS test certificate FR00 / 0001: they exercise the parser and the
//! signature check without any real person's data.

use super::*;

/// Public key of the ANTS test certificate (CA FR00, certificate 0001).
const TEST_KEY: &str = "04a98f0d7ccd62808893bec4d436e79d1834a1d6e001d70f1c4cdccd9d9e2fe229f7240514e8ddc0ca98d0c7440c9cc492849a0fbda73fc392f4da0ae07f84c23c";

/// « 04 – Avis d'impôt sur les revenus », specification page 201.
const NOTICE: &str = "DC04FR000001FFFF1FB60401FR432,75\u{1d}44227801234567845202146RETI PATRICK\u{1d}4A310720224163198\u{1d}47300112345678948RETI SOPHIE\u{1d}490701987765432\u{1f}QHA4A6QOV6AZJEBTIUNR7QOBXINNTMZTD5COQH6VN24NCZTXA7MYXB6SNSNTWAQRYK3ZFP4ZWBGLTJ6SDSPMURF7YFILKQFIAJY7NTI";

/// « 24 – Avis de situation déclarative (V2) », specification page 213.
const SITUATION: &str = "DC04FR000001FFFF226C2401FR432,75\u{1d}44227801234567845202146RETI PATRICK\u{1d}4B300420224V3542\u{1d}4163198\u{1d}47300112345678948RETI SOPHIE\u{1d}4907019877654324W-182\u{1d}4X3724\u{1d}\u{1f}RKIW7GRIXOMQ422K6SLJW6MU57M2U2NHIQWXZ767XTEQURJYUCKTUHWMMUADLJGB3MEJTNGON5DFTOG6L6EJ3BAMHFTXRWR3ITDBVMY";

#[test]
fn parses_the_tax_notice_sample() {
    let c = parse(NOTICE).unwrap();
    assert_eq!(c.version, 4);
    assert_eq!(
        (c.authority.as_str(), c.certificate.as_str()),
        ("FR00", "0001")
    );
    assert_eq!(c.issued_on, None);
    assert_eq!(c.signed_on, NaiveDate::from_ymd_opt(2022, 3, 24));
    assert_eq!(
        (
            c.doc_type.as_str(),
            c.perimeter.as_str(),
            c.country.as_str()
        ),
        ("04", "01", "FR")
    );
    let get = |id| c.field(id).unwrap();
    assert_eq!(get("43"), "2,75");
    assert_eq!(get("44"), "2278012345678");
    assert_eq!(get("45"), "2021");
    assert_eq!(get("46"), "RETI PATRICK");
    assert_eq!(get("4A"), "31072022");
    assert_eq!(get("41"), "63198");
    assert_eq!(get("47"), "3001123456789");
    assert_eq!(get("48"), "RETI SOPHIE");
    assert_eq!(get("49"), "0701987765432");
    assert_eq!(c.fields.len(), 9);
    assert_eq!(c.signature.len(), 64);
    assert_eq!(&c.signature[..4], &[0x81, 0xC1, 0xC0, 0x7A]);
    assert!(c.signed_data.ends_with(b"490701987765432"));
}

#[test]
fn parses_the_declarative_situation_sample() {
    let c = parse(SITUATION).unwrap();
    assert_eq!(c.doc_type, "24");
    assert_eq!(c.field("4V"), Some("3542"));
    assert_eq!(c.field("4W"), Some("-182"));
    assert_eq!(c.field("4X"), Some("3724"));
    assert_eq!(c.field("41"), Some("63198"));
    // The signed data keep the last <GS> before <US>.
    assert!(c.signed_data.ends_with(b"4X3724\x1d"));
}

#[test]
fn checks_the_signatures_with_the_test_key() {
    for raw in [NOTICE, SITUATION] {
        let c = parse(raw).unwrap();
        assert!(check(TEST_KEY, &c.signed_data, &c.signature));
        // A single changed digit breaks the signature.
        let mut forged = c.signed_data.clone();
        let at = forged.windows(5).position(|w| w == b"63198").unwrap();
        forged[at] = b'9';
        assert!(!check(TEST_KEY, &forged, &c.signature));
    }
}

#[test]
fn test_certificates_are_not_trusted() {
    // FR00 is the ANTS test authority: never among the embedded keys.
    assert_eq!(verify(&parse(NOTICE).unwrap()), Seal::UnknownKey);
}

#[test]
fn embedded_dgfip_keys_are_valid_points() {
    assert!(keys::DGFIP.len() >= 10);
    for (ca, cert, from, until, point) in keys::DGFIP {
        assert!(
            p256::ecdsa::VerifyingKey::from_sec1_bytes(&hex::decode(point).unwrap()).is_ok(),
            "{ca} {cert}"
        );
        assert!(from < until);
    }
}

#[test]
fn reads_text_before_the_marker_and_rejects_other_content() {
    assert!(parse(&format!("]d2{NOTICE}")).is_ok());
    assert!(parse("https://example.org").is_err());
    assert!(parse("DC04FR000001FFFF1FB60401FR432,75").is_err());
}

#[test]
fn base32_matches_rfc_4648() {
    assert_eq!(base32("MZXW6YTBOI").unwrap(), b"foobar");
    assert_eq!(base32("MZXW6YQ=").unwrap(), b"foob");
    assert!(base32("mzxw").is_none());
}

#[test]
fn hex_dates_count_days_from_2000() {
    assert_eq!(
        hex_date("111E").unwrap(),
        NaiveDate::from_ymd_opt(2011, 12, 31)
    );
    assert_eq!(hex_date("FFFF").unwrap(), None);
}
