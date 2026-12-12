use super::boursobank::{DocKind, parse_positions_csv, parse_text};
use super::*;

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

#[test]
fn isin_checksum() {
    assert!(isin_valid("FR0010315770"));
    assert!(isin_valid("US0378331005"));
    assert!(isin_valid("IE00B4L5Y983"));
    assert!(!isin_valid("FR0010315771"));
    assert!(!isin_valid("FR001031577"));
    assert_eq!(normalize_isin(" fr00 1031 5770 ").unwrap(), "FR0010315770");
    assert!(
        normalize_isin("FR0010315771")
            .unwrap_err()
            .contains("contrôle")
    );
}

#[test]
fn every_catalog_entry_is_valid_and_classified() {
    let mut seen = std::collections::HashSet::new();
    for e in catalog::ENTRIES {
        assert!(
            isin_valid(e.isin),
            "invalid ISIN in the catalog: {}",
            e.isin
        );
        assert!(seen.insert(e.isin), "duplicate {}", e.isin);
        let s = e.security();
        let (c, sec, known) = catalog::breakdown(&s);
        assert!(known, "{} without breakdown", e.name);
        let total: f64 = c.iter().map(|x| x.1).sum::<f64>() + sec.iter().map(|x| x.1).sum::<f64>();
        assert!((total - 2.0).abs() < 1e-9);
    }
    assert_eq!(catalog::search("cw8", 5)[0].isin, "LU1681043599");
    assert!(
        catalog::search("monde", 10)
            .iter()
            .any(|e| e.isin == "FR001400U5Q4")
    );
    assert_eq!(catalog::search("oreal", 5)[0].name, "L'Oréal");
}

fn tx(date: &str, kind: TxKind, q: f64, net: Cents) -> SecTx {
    SecTx {
        id: 0,
        account_id: 1,
        isin: "LU1681043599".into(),
        name: "CW8".into(),
        date: d(date),
        kind,
        quantity: q,
        unit_price: None,
        gross_cents: None,
        fees_cents: 0,
        tax_cents: 0,
        net_cents: net,
        reference: format!("{date}{q}"),
        source: "test".into(),
    }
}

#[test]
fn weighted_average_cost_with_sales() {
    let txs = vec![
        tx("2024-01-08", TxKind::Buy, 7.0, 3_148_33),
        tx("2024-06-01", TxKind::Buy, 3.0, 1_500_00),
        tx("2024-09-01", TxKind::Sell, 5.0, 2_600_00),
        tx("2024-10-01", TxKind::Dividend, 5.0, 10_00),
    ];
    let h = holdings_from_txs(&txs)["LU1681043599"];
    assert_eq!(h.quantity, 5.0);
    // PRU (unit cost price) unchanged by the sale: (3,148.33 + 1,500) / 10
    assert!((h.unit_cost.unwrap() - 464.833).abs() < 1e-3);
    let all_sold = holdings_from_txs(&[
        tx("2024-01-08", TxKind::Buy, 2.0, 100_00),
        tx("2024-02-08", TxKind::Sell, 2.0, 120_00),
    ]);
    assert_eq!(
        all_sold["LU1681043599"],
        Holding {
            quantity: 0.0,
            unit_cost: None
        }
    );
}

const BUY_NOTICE: &str = "OPERATION DE BOURSE
le 08/01/2024
Références de votre compte titres
Compte PEA
11111 22222 33333333333
Résident Français
ACHAT COMPTANT
ACTION
Date et heure
locale d'exécution Quantité Informations sur la valeur Informations sur l'exécution
Référence : 123456789012
08/01/2024 7 AM.MSCI WORLD UCITS ETF EUR C
Type d'ordre : au marché
14:20:31
Code ISIN : LU1681043599 Cours exécuté : 447,5239 EUR
Lieu d'exécution : EURONEXT PARIS
Montant brut Commission Frais (¨) Montant net au débit de votre compte
3 132,67 EUR 15,66 EUR  3 148,33 EUR
Sous réserve de bonne fin.
";

const SELL_NOTICE: &str = "OPERATION DE BOURSE
le 29/09/2023
Références de votre compte titres
44444 55555 66666666666 Compte PEA
VENTE COMPTANT
ACTION
29/09/2023 42 AM.PEA MSCI EM.MKTS UC.ETF FCP Référence : 987654321098
12:36:04 Type d'ordre : à cours limiteCours demandé : 20,5500 EUR
Code ISIN : FR0013412020 Cours exécuté : 20,550 EUR
Montant brut Commission Frais (♦) Montant net au crédit de votre compte
863,10 EUR 4,32 EUR 858,78 EUR
Sous réserve de bonne fin.
";

#[test]
fn boursobank_trade_notices() {
    let doc = parse_text("avis.pdf", BUY_NOTICE);
    assert!(doc.notes.is_empty(), "{:?}", doc.notes);
    assert_eq!(doc.kind, DocKind::Operations);
    assert_eq!(doc.envelope.as_deref(), Some("PEA"));
    let t = &doc.txs[0];
    assert_eq!(
        (t.kind, t.date, t.quantity, t.isin.as_str()),
        (TxKind::Buy, d("2024-01-08"), 7.0, "LU1681043599")
    );
    assert_eq!(t.name, "AM.MSCI WORLD UCITS ETF EUR C");
    assert_eq!(
        (t.gross_cents, t.fees_cents, t.net_cents),
        (Some(3_132_67), 15_66, 3_148_33)
    );
    assert_eq!(t.reference, "ordre:123456789012");
    assert!((t.unit_price.unwrap() - 447.5239).abs() < 1e-9);

    let doc = parse_text("vente.pdf", SELL_NOTICE);
    assert!(doc.notes.is_empty(), "{:?}", doc.notes);
    let t = &doc.txs[0];
    assert_eq!(
        (t.kind, t.quantity, t.net_cents, t.fees_cents),
        (TxKind::Sell, 42.0, 858_78, 4_32)
    );
    assert_eq!(t.name, "AM.PEA MSCI EM.MKTS UC.ETF FCP");

    // Two confirmations in the same file.
    let both = parse_text("deux.pdf", &format!("{BUY_NOTICE}\n{SELL_NOTICE}"));
    assert_eq!(both.txs.len(), 2);
}

#[test]
fn notice_with_inconsistent_amount_is_flagged() {
    let bad = BUY_NOTICE.replace("Cours exécuté : 447,5239", "Cours exécuté : 47,5239");
    let doc = parse_text("avis.pdf", &bad);
    assert!(doc.txs.is_empty());
    assert!(doc.notes[0].contains("à vérifier"), "{:?}", doc.notes);
}

#[test]
fn boursobank_coupons() {
    let text = "COUPONS REMBOURSEMENTS : MAI 2026
le 29/05/2026
Références de votre compte titres
12345 12345 12345678901 Compte PEA
 DETAIL COUPONS
coupon Quantité Nom de la valeur (code) EUR EUR EUR EUR EUR EUR
04/05/2026 6 AXA (FR0000120628) 13,92 13,92 13,92
revenus d'actions et opc français ouvrant droit à
15/02/2024 248 ISHS DEV MK PRO US (IE00B1FZS350) 40,33 12,09 28,24 28,24
TOTAL EUR 0,00 12,09 28,24 0,00 28,24
";
    let doc = parse_text("coupons.pdf", text);
    assert_eq!(doc.kind, DocKind::Operations);
    assert_eq!(doc.txs.len(), 2);
    let axa = &doc.txs[0];
    assert_eq!(
        (axa.kind, axa.quantity, axa.net_cents, axa.tax_cents),
        (TxKind::Dividend, 6.0, 13_92, 0)
    );
    let us = &doc.txs[1];
    assert_eq!(
        (us.gross_cents, us.net_cents, us.tax_cents),
        (Some(40_33), 28_24, 12_09)
    );
    assert_eq!(us.name, "ISHS DEV MK PRO US");
}

#[test]
fn positions_csv_french_and_english_headers() {
    let fr = "Nom;Code ISIN;Quantité;PRU;Cours\nAmundi PEA Monde;FR001400U5Q4;120;5,1234;5,60\nFaux;FR0000000001;1;1;1\n";
    let doc = parse_positions_csv("pea.csv", fr);
    assert_eq!(doc.kind, DocKind::Positions);
    assert_eq!(doc.positions.len(), 1);
    assert_eq!(doc.positions[0].quantity, 120.0);
    assert!((doc.positions[0].unit_cost.unwrap() - 5.1234).abs() < 1e-9);
    assert_eq!(doc.notes.len(), 1);
    let en = "name;isin;quantity;buyingPrice;lastPrice\n\"TOTALENERGIES\";\"FR0000120271\";\"10\";\"55.20\";\"60.10\"\n";
    let doc = parse_positions_csv("export.csv", en);
    assert_eq!(doc.positions[0].isin, "FR0000120271");
    assert_eq!(doc.positions[0].price, Some(60.10));
}

#[test]
fn valuation_and_allocation() {
    let mut secs = HashMap::new();
    secs.insert(
        "FR001400U5Q4".to_owned(),
        catalog::entry("FR001400U5Q4").unwrap().security(),
    );
    secs.insert(
        "FR0000120271".to_owned(),
        catalog::entry("FR0000120271").unwrap().security(),
    );
    let positions = vec![
        Position {
            id: 1,
            account_id: 1,
            isin: "FR001400U5Q4".into(),
            quantity: 1000.0,
            unit_cost: Some(5.0),
            source: "saisie".into(),
        },
        Position {
            id: 2,
            account_id: 1,
            isin: "FR0000120271".into(),
            quantity: 10.0,
            unit_cost: None,
            source: "saisie".into(),
        },
    ];
    let mut prices = Prices::default();
    prices
        .by_isin
        .entry("FR001400U5Q4".into())
        .or_default()
        .insert(d("2026-12-04"), (6.0, "marche".into()));
    let v = value_positions(1, &positions, &secs, &prices, 500_00, &[], d("2026-12-05"));
    assert_eq!(v.total_cents, 6_000_00 + 500_00);
    assert_eq!(v.missing_prices, vec!["FR0000120271".to_owned()]);
    assert_eq!(v.lines[0].gain_cents, Some(1_000_00));
    assert_eq!(v.cost_cents, None);

    let a = allocation(&v.lines.iter().map(|l| (1.0, l)).collect::<Vec<_>>(), 1);
    assert_eq!(a.total_cents, 6_000_00);
    assert_eq!(a.countries[0].code, "US");
    assert!((a.fees.weighted_ter.unwrap() - 0.002).abs() < 1e-9);
    assert_eq!(a.fees.annual_cents, 12_00);
    assert!(a.regions.iter().any(|r| r.code == "na"));

    // Account fees from its holdings: the fund (0.2 %) weighs 6,000 out of €6,500,
    // the stock and the cash cost nothing each year.
    let fee = line_fee(&v).unwrap();
    assert!((fee - 0.002 * 6_000.0 / 6_500.0).abs() < 1e-9, "{fee}");
    // A fund with unknown fees: no estimate from holdings.
    let mut unknown = v.clone();
    unknown.lines[0].security.ter = None;
    assert_eq!(line_fee(&unknown), None);
}

#[test]
fn dollar_line_shows_native_price_and_fx_effect() {
    let mut sec = Security::unknown("LU1681043599", "Titre en dollars");
    sec.currency = "USD".into();
    let secs = HashMap::from([(sec.isin.clone(), sec)]);
    let pos = Position {
        id: 1,
        account_id: 1,
        isin: "LU1681043599".into(),
        quantity: 10.0,
        unit_cost: Some(80.0),
        source: "saisie".into(),
    };
    let mut prices = Prices::default();
    // $100 on 01/12, at $1 = €1: €100.
    prices.by_isin.insert(
        "LU1681043599".into(),
        BTreeMap::from([(d("2026-12-01"), (100.0, "marche".to_owned()))]),
    );
    let mut fx = crate::fx::FxTable::default();
    fx.insert("USD", d("2026-01-02"), 1.25);
    fx.insert("USD", d("2026-12-01"), 1.0);
    let txs = vec![tx("2026-01-05", TxKind::Buy, 10.0, 800_00)];
    let mut view = value_positions(1, &[pos], &secs, &prices, 0, &txs, d("2026-12-06"));
    apply_fx(&mut view, &txs, &fx);
    let l = &view.lines[0];
    assert_eq!(l.native_price, Some(100.0));
    // $1,000 bought when $1 = €0.80, now worth €1,000: +€200 due to exchange rates.
    assert_eq!(l.fx_effect_cents, Some(200_00));
}

#[test]
fn partial_sale_gain_uses_the_weighted_average_cost() {
    // Example of the 2074 notice: 100 at 95 € and 200 at 110 € → average 105 €.
    let txs = vec![
        tx("2024-01-08", TxKind::Buy, 100.0, 9_500_00),
        tx("2024-06-01", TxKind::Buy, 200.0, 22_000_00),
        tx("2025-03-01", TxKind::Sell, 150.0, 18_000_00),
        tx("2025-09-01", TxKind::Sell, 150.0, 15_000_00),
        // More than what is known: cost unknown.
        tx("2026-01-05", TxKind::Sell, 10.0, 1_000_00),
    ];
    let r = realized_gains(&txs);
    assert_eq!(r.len(), 3);
    let first = r.iter().find(|x| x.date == d("2025-03-01")).unwrap();
    assert_eq!(first.cost_cents, Some(15_750_00));
    assert_eq!(first.gain_cents, Some(2_250_00));
    let second = r.iter().find(|x| x.date == d("2025-09-01")).unwrap();
    // The first sale does not change the average cost of the shares left.
    assert_eq!(second.gain_cents, Some(-750_00));
    assert_eq!(r[0].cost_cents, None);
}
