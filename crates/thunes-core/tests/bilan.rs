//! Bilan patrimonial (net-worth report): figures identical to the indicators, sections, readable PDF.

use chrono::{Months, NaiveDate};
use thunes_core::Store;
use thunes_core::bilan::{Audience, BilanOptions, ValueOrigin, render_pdf};
use thunes_core::life_insurance::{Contract, Union};
use thunes_core::model::{AccountKind, NewAccount};
use thunes_core::people::{NewPerson, Owner, Relation, Scope};
use thunes_core::realestate::{Loan, Property, PropertyType, Usage};
use thunes_core::vault::VaultPaths;

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn person(name: &str, relation: Relation, born: &str) -> NewPerson {
    NewPerson {
        name: name.into(),
        relation,
        birth_date: Some(d(born)),
        color: None,
        in_household: true,
        archived: false,
        death_date: None,
        parentage: Default::default(),
        disabled: false,
        sibling_exempt: false,
        family_side: None,
        parent_id: None,
    }
}

/// Two-person household: joint account, savings account (livret), assurance vie, apartment bought
/// on credit held 50/50, car loan.
fn household(dir: &std::path::Path, today: NaiveDate) -> Store {
    let s = Store::create(&VaultPaths::in_dir(dir), "motdepasse-test").unwrap();
    let me = s.me().unwrap();
    s.update_person(me, &person("Robin", Relation::Me, "1988-09-21"))
        .unwrap();
    let lea = s
        .create_person(&person("Léa", Relation::Spouse, "1990-09-02"))
        .unwrap()
        .id;
    s.create_person(&person("Emma", Relation::Child, "2016-05-20"))
        .unwrap();
    s.set_couple_union(Some(Union::CivilPartnership)).unwrap();

    let acc = |name: &str, inst: &str, kind| {
        s.create_account(&NewAccount {
            name: name.into(),
            institution: inst.into(),
            kind,
        })
        .unwrap()
    };
    let joint = acc(
        "Compte joint",
        "La Banque Postale",
        AccountKind::CurrentAccount,
    );
    s.set_account_owners(joint.id, &[Owner::full(me, 5_000), Owner::full(lea, 5_000)])
        .unwrap();
    let savings = acc("Livret A", "BoursoBank", AccountKind::LivretA);
    let av = acc("Assurance vie", "Yomoni", AccountKind::LifeInsurance);
    let car_loan = acc("Crédit auto", "Cetelem", AccountKind::Credit);
    for m in (0..=24).rev() {
        let date = today.checked_sub_months(Months::new(m)).unwrap();
        let k = (24 - m) as i64;
        s.set_valuation(joint.id, date, 2_000_00 + k * 50_00, "banque")
            .unwrap();
        s.set_valuation(savings.id, date, 10_000_00 + k * 200_00, "manual")
            .unwrap();
        s.set_valuation_with_invested(
            av.id,
            date,
            20_000_00 + k * 600_00,
            Some(20_000_00 + k * 500_00),
            "import",
        )
        .unwrap();
    }
    s.set_valuation(car_loan.id, today, -8_000_00, "manual")
        .unwrap();
    s.save_life_contract(&Contract {
        account_id: av.id,
        insured_id: me,
        clause_text: "Mon partenaire de PACS, à défaut mes enfants nés ou à naître".into(),
        premiums_before_70_cents: None,
        premiums_after_70_cents: None,
        premiums_before_1998_cents: None,
        reviewed_on: None,
        co_insured_id: None,
        unwind: Default::default(),
        uc_share_bp: None,
        beneficiaries: vec![],
    })
    .unwrap();

    let mut loan = Loan::simple(
        200_000_00,
        3.4,
        300,
        today.checked_sub_months(Months::new(24)).unwrap(),
    );
    loan.label = "Prêt principal".into();
    let prop = Property {
        account_id: 0,
        property_type: PropertyType::Apartment,
        usage: Usage::MainResidence,
        address: String::new(),
        commune_code: String::new(),
        commune_name: "Rennes".into(),
        surface_m2: Some(68.0),
        purchase_date: today.checked_sub_months(Months::new(24)).unwrap(),
        purchase_price_cents: 280_000_00,
        notary_fees_cents: 21_000_00,
        agency_fees_cents: 0,
        works_cents: 0,
        share_pct: 100.0,
        loans: vec![loan],
        acquisition: Default::default(),
    };
    let apartment = s.create_property("Appartement Rennes", "", &prop).unwrap();
    s.set_account_owners(
        apartment.account_id,
        &[Owner::full(me, 5_000), Owner::full(lea, 5_000)],
    )
    .unwrap();
    s
}

#[test]
fn household_bilan_matches_indicators_and_renders() {
    let dir = tempfile::tempdir().unwrap();
    let today = d("2026-12-06");
    let s = household(dir.path(), today);
    let scope = Scope::default();
    let ind = s.indicators(&scope, today).unwrap();
    let b = s
        .bilan(&scope, today, &ind, BilanOptions::default())
        .unwrap();

    // Same totals as the home screen, and rows that add up.
    assert_eq!(b.totals.net_cents, ind.wealth.net_cents);
    assert_eq!(
        b.totals.net_cents,
        b.totals.gross_cents - b.totals.debt_cents
    );
    let assets: i64 = b.properties.iter().map(|p| p.counted_cents).sum::<i64>()
        + b.groups.iter().map(|g| g.total_cents).sum::<i64>();
    assert!(
        (assets - b.totals.gross_cents).abs() <= 100,
        "assets {assets} vs {}",
        b.totals.gross_cents
    );
    let debts: i64 = b.debts.iter().map(|r| r.counted_cents).sum();
    assert!(
        (debts - b.totals.debt_cents).abs() <= 100,
        "liabilities {debts} vs {}",
        b.totals.debt_cents
    );
    assert_eq!(
        b.by_category.iter().map(|c| c.value_cents).sum::<i64>(),
        assets
    );

    assert_eq!(b.scope_label, "Foyer de Robin et Léa");
    let f = b.family.as_ref().unwrap();
    assert_eq!((f.members.len(), f.children), (3, 1));
    assert_eq!(f.union.as_deref(), Some("Pacsés"));

    // Property: gross value in assets, loan in liabilities with its monthly payment.
    let p = &b.properties[0];
    assert_eq!(p.description, "Appartement, 68 m² · Rennes");
    assert_eq!(p.owners, "Robin 50 %, Léa 50 %");
    let loan = b
        .debts
        .iter()
        .find(|r| r.label == "Prêt principal")
        .unwrap();
    assert!(loan.monthly_cents.unwrap() > 900_00 && loan.remaining_cents < 200_000_00);
    assert!(
        b.debts
            .iter()
            .any(|r| r.label == "Crédit auto" && r.remaining_cents == 8_000_00)
    );

    // Origin of values: synced, statement, declared.
    let rows: Vec<_> = b.groups.iter().flat_map(|g| &g.rows).collect();
    assert_eq!(
        rows.iter()
            .find(|r| r.name == "Compte joint")
            .unwrap()
            .origin,
        ValueOrigin::Synced
    );
    assert_eq!(
        rows.iter()
            .find(|r| r.name == "Assurance vie")
            .unwrap()
            .origin,
        ValueOrigin::Statement
    );
    assert_eq!(
        rows.iter().find(|r| r.name == "Livret A").unwrap().origin,
        ValueOrigin::Entered
    );
    assert!(b.verified_share > 0.0 && b.verified_share < 1.0);

    // Monthly history over 2 years, change over 12 months.
    assert!(b.history.len() >= 24);
    assert!(b.totals.change_12m_cents.unwrap() > 0);

    // Transmission: the assurance vie clause.
    let t = b.transmission.as_ref().unwrap();
    assert!(t.contracts[0].clause_text.contains("PACS"));

    let pdf = render_pdf(&b);
    assert!(pdf.starts_with(b"%PDF-"));
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
    for needle in [
        "Bilan patrimonial",
        "Foyer de Robin et Léa",
        "Situation familiale",
        "Pacsés",
        "Immobilier",
        "Appartement Rennes",
        "Passif",
        "Prêt principal",
        "Crédit auto",
        "Revenus, charges et endettement",
        "Transmission",
        "Méthode et sources",
        "€",
    ] {
        assert!(
            text.contains(needle),
            "\"{needle}\" missing from the PDF:\n{text}"
        );
    }
}

#[test]
fn bank_audience_leaves_out_transmission_and_person_scope_is_partial() {
    let dir = tempfile::tempdir().unwrap();
    let today = d("2026-12-06");
    let s = household(dir.path(), today);
    let me = s.me().unwrap();
    let scope = Scope {
        persons: vec![me],
        categories: vec![],
    };
    let ind = s.indicators(&scope, today).unwrap();
    let options = BilanOptions {
        audience: Audience::Bank,
        sections: Audience::Bank.defaults(),
    };
    let b = s.bilan(&scope, today, &ind, options).unwrap();
    assert_eq!(b.scope_label, "Patrimoine de Robin");
    assert_eq!(b.totals.net_cents, ind.wealth.net_cents);
    // Joint account at 50%: full value and counted share.
    let joint = b
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.name == "Compte joint")
        .unwrap();
    assert_eq!(joint.counted_cents * 2, joint.value_cents);
    let debts: i64 = b.debts.iter().map(|r| r.counted_cents).sum();
    assert!((debts - b.totals.debt_cents).abs() <= 100);

    let text = pdf_extract::extract_text_from_mem(&render_pdf(&b)).unwrap();
    assert!(text.contains("Retenu"));
    assert!(text.contains("banquier"));
    assert!(!text.contains("Bénéficiaires"));
    assert!(!text.contains("Évolution du patrimoine net"));
}
