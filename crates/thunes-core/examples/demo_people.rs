//! Demo household (people, joint accounts, donation-partage) in
//! JSON format, to test the UI: `cargo run --example demo_people`.

#![allow(clippy::inconsistent_digit_grouping)]

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use serde_json::{Value, json};
use thunes_core::Store;
use thunes_core::model::{AccountKind, Category, NewAccount};
use thunes_core::people::{NewPerson, Owner, Relation, Right, Scope};
use thunes_core::realestate::{Loan, Property, PropertyType, Usage};
use thunes_core::transmission::{self, Donation, DonationKind, Kinship};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn main() -> thunes_core::Result<()> {
    let s = Store::in_memory()?;
    let today = d("2026-12-03");
    let person = |name: &str, relation, born: &str, in_household| NewPerson {
        name: name.into(),
        relation,
        birth_date: Some(d(born)),
        color: None,
        in_household,
        archived: false,
        death_date: None,
        parentage: Default::default(),
        disabled: false,
        sibling_exempt: false,
        family_side: None,
        parent_id: None,
    };
    let me = s.me()?;
    s.update_person(me, &person("Robin", Relation::Me, "1988-09-21", true))?;
    let lea = s
        .create_person(&person("Léa", Relation::Spouse, "1990-09-02", true))?
        .id;
    let emma = s
        .create_person(&person("Emma", Relation::Child, "2016-05-20", true))?
        .id;
    let hugo = s
        .create_person(&person("Hugo", Relation::Child, "2019-11-08", true))?
        .id;
    let jean = s
        .create_person(&person("Jean", Relation::Parent, "1957-02-14", false))?
        .id;

    let full = Owner::full;
    let accounts = [
        (
            "Livret A",
            "BoursoBank",
            AccountKind::LivretA,
            15_000_00,
            22_950_00,
            0.0,
            vec![full(me, 10_000)],
        ),
        (
            "Compte joint",
            "La Banque Postale",
            AccountKind::CurrentAccount,
            2_500_00,
            4_100_00,
            0.15,
            vec![full(me, 5_000), full(lea, 5_000)],
        ),
        (
            "PEA",
            "BoursoBank",
            AccountKind::Pea,
            8_000_00,
            31_000_00,
            0.06,
            vec![full(me, 10_000)],
        ),
        (
            "Assurance vie Léa",
            "Yomoni",
            AccountKind::LifeInsurance,
            12_000_00,
            26_400_00,
            0.03,
            vec![full(lea, 10_000)],
        ),
        (
            "Livret A Emma",
            "La Banque Postale",
            AccountKind::LivretA,
            1_000_00,
            6_200_00,
            0.0,
            vec![full(emma, 10_000)],
        ),
        (
            "Livret A Hugo",
            "La Banque Postale",
            AccountKind::LivretA,
            500_00,
            3_900_00,
            0.0,
            vec![full(hugo, 10_000)],
        ),
        (
            "Coinbase",
            "Coinbase",
            AccountKind::Crypto,
            1_500_00,
            6_800_00,
            0.25,
            vec![full(me, 10_000)],
        ),
    ];
    for (i, (name, inst, kind, start, end, noise, owners)) in accounts.into_iter().enumerate() {
        let a = s.create_account(&NewAccount {
            name: name.into(),
            institution: inst.into(),
            kind,
        })?;
        s.set_account_owners(a.id, &owners)?;
        let months = 24;
        for m in 0..=months {
            let date = today
                .checked_sub_days(Days::new((months - m) * 30 + i as u64))
                .unwrap();
            let t = m as f64 / months as f64;
            let wobble = (m as f64 * 1.7 + i as f64).sin() * noise;
            let v = (start as f64 + (end - start) as f64 * t) * (1.0 + wobble * t);
            let invested = matches!(
                kind,
                AccountKind::Pea | AccountKind::LifeInsurance | AccountKind::Crypto
            )
            .then(|| (start as f64 + (end - start) as f64 * 0.8 * t).round() as i64);
            s.set_valuation_with_invested(a.id, date, v.round() as i64, invested, "demo")?;
        }
    }
    let prop = |price, date: &str, usage, loan| Property {
        account_id: 0,
        property_type: PropertyType::Apartment,
        usage,
        address: String::new(),
        commune_code: String::new(),
        commune_name: "Rennes".into(),
        surface_m2: Some(68.0),
        purchase_date: d(date),
        purchase_price_cents: price,
        notary_fees_cents: 0,
        agency_fees_cents: 0,
        works_cents: 0,
        share_pct: 100.0,
        loans: loan,
        acquisition: Default::default(),
    };
    let apartment = s.create_property(
        "Appartement Rennes",
        "",
        &prop(
            280_000_00,
            "2025-03-01",
            Usage::MainResidence,
            vec![Loan::simple(220_000_00, 3.4, 300, d("2025-03-01"))],
        ),
    )?;
    s.set_account_owners(apartment.account_id, &[full(me, 5_000), full(lea, 5_000)])?;
    let family_house = s.create_property(
        "Maison de famille",
        "",
        &prop(240_000_00, "2022-06-15", Usage::SecondaryResidence, vec![]),
    )?;
    // donation-partage from Jean to his two children (Robin and his sister, not tracked), usufruit reserved
    s.set_account_owners(
        family_house.account_id,
        &[
            Owner {
                person_id: jean,
                share_bp: 10_000,
                right: Right::Usufruct,
            },
            Owner {
                person_id: me,
                share_bp: 5_000,
                right: Right::BareOwnership,
            },
        ],
    )?;
    let gift = |date: &str, donor, donee, kind, kinship, value, right, account_id| Donation {
        id: 0,
        date: d(date),
        donor_id: donor,
        donee_id: donee,
        kind,
        kinship,
        value_cents: value,
        right,
        account_id,
        duties_paid_cents: None,
        note: String::new(),
        outside_share: false,
    };
    s.save_donation(&gift(
        "2022-06-15",
        jean,
        me,
        DonationKind::DonationPartage,
        Kinship::DirectLine,
        60_000_00,
        Right::BareOwnership,
        Some(family_house.account_id),
    ))?;
    s.save_donation(&gift(
        "2024-12-20",
        me,
        emma,
        DonationKind::ManualGift,
        Kinship::DirectLine,
        5_000_00,
        Right::FullOwnership,
        None,
    ))?;
    s.save_donation(&gift(
        "2025-12-20",
        me,
        hugo,
        DonationKind::ManualGift,
        Kinship::DirectLine,
        3_000_00,
        Right::FullOwnership,
        None,
    ))?;

    let persons = s.list_persons()?;
    let ids: Vec<i64> = persons.iter().map(|p| p.id).collect();
    let mut dashboards = BTreeMap::new();
    let cats: Vec<Vec<Category>> = std::iter::once(vec![])
        .chain(
            [
                Category::Cash,
                Category::RegulatedSavings,
                Category::Stocks,
                Category::InsuranceAndRetirement,
                Category::Crypto,
                Category::RealEstate,
            ]
            .map(|c| vec![c]),
        )
        .collect();
    for mask in 0..(1u32 << ids.len()) {
        let sel: Vec<i64> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, id)| *id)
            .collect();
        let mut sorted = sel.clone();
        sorted.sort();
        for c in &cats {
            let scope = Scope {
                persons: sorted.clone(),
                categories: c.clone(),
            };
            let key = serde_json::to_string(&scope).unwrap();
            dashboards.insert(
                key,
                serde_json::to_value(s.dashboard(&scope, today)?).unwrap(),
            );
        }
    }
    let owners: BTreeMap<i64, Value> = s
        .list_accounts()?
        .iter()
        .map(|a| {
            (
                a.id,
                serde_json::to_value(s.account_owners(a.id).unwrap()).unwrap(),
            )
        })
        .collect();
    let donations = s.list_donations()?;
    let mut sims = BTreeMap::new();
    for a in &ids {
        for b in &ids {
            if a == b {
                continue;
            }
            let pair: Vec<&Donation> = donations
                .iter()
                .filter(|g| g.donor_id == *a && g.donee_id == *b)
                .collect();
            for v in [0, 150_000_00] {
                sims.insert(
                    format!("{a}-{b}-{v}"),
                    json!({
                        "status": transmission::status(*a, *b, Kinship::DirectLine, &pair, &persons, today, Default::default()),
                        "simulation": transmission::simulate(Kinship::DirectLine, DonationKind::ManualGift, &pair, v, today, *a, *b, &persons, Default::default()),
                    }),
                );
            }
        }
    }
    let out = json!({
        "persons": persons,
        "accounts": s.list_accounts()?,
        "properties": s.list_properties()?,
        "owners": owners,
        "dashboards": dashboards,
        "transmission": {
            "donations": donations,
            "allowances": transmission::allowances(&donations, &persons, today),
        },
        "sims": sims,
    });
    println!("{}", serde_json::to_string(&out).unwrap());
    Ok(())
}
