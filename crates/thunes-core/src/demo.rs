//! Complete demo vault (household, accounts, assets, transactions, budget),
//! to try the app without one's real data. Created from the opening
//! screen ("Essayer avec un coffre de démonstration") or with
//! `cargo run --example demo_vault -- <folder>`.

#![allow(clippy::inconsistent_digit_grouping, clippy::unwrap_used)]

/// Password of demo vaults (shown on screen: nothing secret).
pub const PASSWORD: &str = "demo1234";

use crate::Store;
use crate::finance::categorize::OpCategory;
use crate::finance::profile::{ExpenseKind, ExpenseLine, Frequency, IncomeKind, IncomeLine};
use crate::joint::{JointSettings, SplitMode};
use crate::loan::{Borrower, Deferral, Insurance, InsuranceBase, LoanKind};
use crate::model::{AccountKind, NewAccount};
use crate::people::Right;
use crate::people::{NewPerson, Owner, Relation};
use crate::realestate::{Acquisition, Loan, Property, PropertyType, Usage};
use crate::store::BankOp;
use crate::transmission::{DonationKind, GiftDeed, GiftShare};
use chrono::{Datelike, Months, NaiveDate};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

/// Today's balance of the two current accounts.
const CHECKING_BALANCE: i64 = 3_400_00;
const JOINT_BALANCE: i64 = 2_300_00;

/// Demo vault volume: the one from the opening screen is light;
/// the performance audit inflates one to several years of history.
#[derive(Debug, Clone, Copy)]
pub struct Volume {
    /// Months of bank transactions.
    pub ops_months: u32,
    /// Extra card purchases each month (on top of groceries and outings).
    pub extra_card_ops: u32,
    /// Months of investment values.
    pub value_months: u32,
    /// Daily value of synced accounts (like a real sync).
    pub daily_values: bool,
}

impl Volume {
    /// Demo vault of the opening screen.
    pub const DEMO: Volume = Volume {
        ops_months: 14,
        extra_card_ops: 0,
        value_months: 30,
        daily_values: false,
    };

    /// A household that has used the app for `years` years, banks synced:
    /// about 1,500 transactions per year and one value per day for checking accounts.
    pub fn large(years: u32) -> Volume {
        Volume {
            ops_months: years * 12,
            extra_card_ops: 80,
            value_months: years * 12,
            daily_values: true,
        }
    }
}

/// Fills a new vault with the demo household, dated around `today`.
pub fn populate(s: &Store, today: NaiveDate) -> crate::Result<()> {
    populate_with(s, today, Volume::DEMO)?;
    conversations(s)
}

/// Two past conversations with the assistant (shown only once it is turned on).
fn conversations(s: &Store) -> crate::Result<()> {
    use crate::store::{ChatTurn, Conversation};
    let answer = |text: &str, tool: &str, label: &str, view: &str, tab: &str| {
        serde_json::json!({
            "text": text, "ui": null, "unverified": [], "no_data": false, "seconds": 9,
            "sources": [{ "tool": tool, "label": label, "detail": null, "view": view, "tab": tab }],
        })
    };
    let now = chrono::Utc::now();
    let turn = |days: i64, q: &str, a: serde_json::Value| ChatTurn {
        question: q.into(),
        answer: a,
        error: None,
        stopped: false,
        asked_at: Some(
            (now - chrono::Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        ),
        for_whom: None,
    };
    for (id, title, turns) in [
        (
            "demo-epargne",
            "",
            vec![
                turn(
                    2,
                    "Quel est mon taux d'épargne ?",
                    answer(
                        "Sur les 12 derniers mois, tu mets de côté environ 40 % de ce qui rentre sur tes comptes, crédit remboursé compris. C'est au-dessus de la moyenne des ménages français.",
                        "budget",
                        "Budget et indicateurs",
                        "budget",
                        "flux",
                    ),
                ),
                turn(
                    2,
                    "Et qu'est-ce qui me coûte le plus chaque mois ?",
                    answer(
                        "Le logement arrive en tête (crédit et charges), puis les courses et les transports.",
                        "operations",
                        "Opérations",
                        "budget",
                        "operations",
                    ),
                ),
            ],
        ),
        (
            "demo-per",
            "Verser sur le PER cette année",
            vec![turn(
                12,
                "Combien je peux encore verser sur mon PER, et qu'est-ce que ça me ferait économiser ?",
                answer(
                    "Il te reste de la marge sous ton plafond de déduction. Chaque euro versé baisse ton revenu imposable : l'économie dépend de ta tranche d'impôt, visible dans Mon impôt.",
                    "conseil_per",
                    "Plafond et intérêt du PER",
                    "revenus",
                    "impot",
                ),
            )],
        ),
    ] {
        s.save_conversation(&Conversation {
            id: id.into(),
            title: title.into(),
            created_at: String::new(),
            updated_at: String::new(),
            turns,
        })?;
    }
    Ok(())
}

/// Like `populate`, with the desired volume.
pub fn populate_with(s: &Store, today: NaiveDate, volume: Volume) -> crate::Result<()> {
    let person = |name: &str, relation, born: &str| NewPerson {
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
    };
    let me = s.me()?;
    s.update_person(me, &person("Robin", Relation::Me, "1988-09-21"))?;
    let lea = s
        .create_person(&person("Léa", Relation::Spouse, "1990-09-02"))?
        .id;
    let emma = s
        .create_person(&person("Emma", Relation::Child, "2016-05-20"))?
        .id;
    let full = Owner::full;

    let acc = |name: &str, inst: &str, kind| {
        s.create_account(&NewAccount {
            name: name.into(),
            institution: inst.into(),
            kind,
        })
    };
    let checking = acc("Compte courant", "BoursoBank", AccountKind::CurrentAccount)?;
    let joint = acc(
        "Compte joint",
        "La Banque Postale",
        AccountKind::CurrentAccount,
    )?;
    s.set_account_owners(joint.id, &[full(me, 5_000), full(lea, 5_000)])?;
    let livret_a = acc("Livret A", "BoursoBank", AccountKind::LivretA)?;
    let ldds = acc("LDDS", "La Banque Postale", AccountKind::Ldds)?;
    let pea = acc("PEA", "BoursoBank", AccountKind::Pea)?;
    let life_ins = acc("Assurance vie", "Yomoni", AccountKind::LifeInsurance)?;
    let life_ins_lea = acc("Assurance vie Léa", "Yomoni", AccountKind::LifeInsurance)?;
    s.set_account_owners(life_ins_lea.id, &[full(lea, 10_000)])?;
    let pel = acc("PEL", "La Banque Postale", AccountKind::Pel)?;
    let crypto = acc("Coinbase", "Coinbase", AccountKind::Crypto)?;
    let livret_a_emma = acc("Livret A Emma", "La Banque Postale", AccountKind::LivretA)?;
    s.set_account_owners(livret_a_emma.id, &[full(emma, 10_000)])?;
    let car_loan = acc("Crédit auto", "Cetelem", AccountKind::Credit)?;
    // Dollar account (Wise): amounts in USD, converted at the ECB rate (downloaded on open).
    let wise = acc("Wise USD", "Wise", AccountKind::CurrentAccount)?;
    s.set_account_currency(wise.id, "USD", false)?;
    // Savings goals: the LDDS is dedicated to the trip, part of the Livret A to the
    // car, the house down payment noted without a specific account.
    use crate::projects::{Project, ProjectKind};
    let in_months = |m: u32| today.checked_add_months(Months::new(m)).unwrap();
    let ago = |m: u32| today.checked_sub_months(Months::new(m)).unwrap();
    // Amounts set aside month after month, so the trajectory has a past.
    let saved_since = |months: u32, first: i64, step: i64| -> Vec<crate::projects::SavedPoint> {
        (0..months)
            .map(|i| crate::projects::SavedPoint {
                date: ago(months - i),
                cents: first + step * i as i64,
            })
            .collect()
    };
    s.save_project(
        &Project {
            name: "Voyage au Japon".into(),
            kind: ProjectKind::Trip,
            target_cents: 14_000_00,
            target_date: Some(in_months(10)),
            account_id: Some(ldds.id),
            whole_account: true,
            created_on: Some(ago(6)),
            ..Default::default()
        },
        today,
    )?;
    s.save_project(
        &Project {
            name: "Voiture familiale".into(),
            kind: ProjectKind::Car,
            target_cents: 15_000_00,
            target_date: Some(in_months(18)),
            account_id: Some(livret_a.id),
            saved_cents: 6_000_00,
            monthly_cents: Some(400_00),
            created_on: Some(ago(8)),
            // A slow start: behind the steady path.
            history: saved_since(8, 3_000_00, 300_00),
            ..Default::default()
        },
        today,
    )?;
    s.save_project(
        &Project {
            name: "Apport maison".into(),
            kind: ProjectKind::DownPayment,
            target_cents: 40_000_00,
            target_date: Some(in_months(48)),
            account_id: Some(pea.id),
            saved_cents: 10_000_00,
            created_on: Some(ago(12)),
            history: saved_since(12, 3_500_00, 550_00),
            ..Default::default()
        },
        today,
    )?;
    // Standing orders: the property tax (annual) and home insurance
    // (annual) that the monthly detector does not see, the
    // confirmed salary; the other series remain suggested for confirmation.
    {
        use crate::finance::categorize::OpCategory;
        use crate::finance::profile::{ExpenseKind, IncomeKind};
        use crate::standing::{Frequency, StandingOrder};
        let on = |m: u32, d: u32| {
            let y = if m >= today.month() {
                today.year()
            } else {
                today.year() + 1
            };
            chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap()
        };
        let property_tax = s.save_standing_order(
            &StandingOrder {
                account_id: joint.id,
                label: "Taxe foncière".into(),
                amount_cents: -1_150_00,
                category: Some(OpCategory::Expense(ExpenseKind::Taxes)),
                frequency: Frequency::Yearly,
                first_date: on(10, 26),
                match_label: "TAXE FONCIERE".into(),
                ..Default::default()
            },
            today,
        )?;
        s.save_standing_order(
            &StandingOrder {
                account_id: joint.id,
                label: "Assurance habitation".into(),
                amount_cents: -384_00,
                frequency: Frequency::Yearly,
                first_date: today
                    .with_day(1)
                    .unwrap()
                    .checked_add_months(Months::new(1))
                    .unwrap()
                    .with_day(10)
                    .unwrap(),
                match_label: "MAIF".into(),
                ..Default::default()
            },
            today,
        )?;
        s.save_standing_order(
            &StandingOrder {
                account_id: checking.id,
                label: "Salaire".into(),
                amount_cents: 3_250_00,
                category: Some(OpCategory::Income(IncomeKind::Salary)),
                first_date: today.with_day(1).unwrap(),
                match_label: "EXEMPLE SAS".into(),
                ..Default::default()
            },
            today,
        )?;
        // Recurring expenses: the property tax (linked to its standing
        // order), the annual car insurance (envelope on the savings account) and
        // the boiler maintenance; the home insurance remains suggested.
        let provision = |name: &str, amount, due: (u32, u32), account, standing| Project {
            name: name.into(),
            kind: ProjectKind::Provision,
            target_cents: amount,
            period_months: 12,
            target_date: Some(on(due.0, due.1)),
            account_id: account,
            standing_id: standing,
            ..Default::default()
        };
        s.save_project(
            &provision("Taxe foncière", 0, (10, 26), None, Some(property_tax)),
            today,
        )?;
        s.save_project(
            &provision("Assurance auto", 720_00, (3, 1), Some(livret_a.id), None),
            today,
        )?;
        s.save_project(
            &provision("Entretien de la chaudière", 180_00, (9, 20), None, None),
            today,
        )?;
    }

    // Monthly values over 30 months: (account, first value, last value, noise,
    // (paid in at the start, paid in each month)). What goes in each month is what the
    // bank transactions below send: the net worth and the statements tell the same story.
    let months = volume.value_months;
    let steps = i64::from(months);
    let saving = |last: i64, monthly: i64| (last - monthly * steps).max(0);
    let series = [
        (livret_a.id, saving(22_950_00, 500_00), 22_950_00, 0.0, None),
        (ldds.id, saving(12_000_00, 150_00), 12_000_00, 0.0, None),
        (
            pea.id,
            31_500_00,
            46_000_00,
            0.08,
            Some((saving(39_840_00, 300_00), 300_00)),
        ),
        (
            life_ins.id,
            25_600_00,
            38_000_00,
            0.03,
            Some((saving(34_040_00, 300_00), 300_00)),
        ),
        (
            life_ins_lea.id,
            14_300_00,
            17_500_00,
            0.03,
            Some((saving(15_630_00, 50_00), 50_00)),
        ),
        (pel.id, saving(11_600_00, 45_00), 11_600_00, 0.0, None),
        (
            livret_a_emma.id,
            saving(4_300_00, 25_00),
            4_300_00,
            0.0,
            None,
        ),
        (checking.id, 2_100_00, CHECKING_BALANCE, 0.0, None),
        (joint.id, 900_00, JOINT_BALANCE, 0.0, None),
        (car_loan.id, -15_000_00, -6_200_00, 0.0, None),
        (wise.id, 4_000_00, 4_000_00, 0.0, None),
    ];
    for (i, (id, start, end, noise, invested)) in series.into_iter().enumerate() {
        // Synced accounts: one value per day, like the bank sync.
        if volume.daily_values && (id == checking.id || id == joint.id || id == livret_a.id) {
            let first = today.checked_sub_months(Months::new(months)).unwrap();
            let days = (today - first).num_days().max(1);
            let mut date = first;
            while date < today.checked_sub_months(Months::new(1)).unwrap() {
                let t = (date - first).num_days() as f64 / days as f64;
                let wobble = ((date - first).num_days() as f64 / 9.0 + i as f64).sin() * noise;
                let v = (start as f64 + (end - start) as f64 * t) * (1.0 + wobble * t);
                s.set_valuation(id, date, v.round() as i64, "sync")?;
                date = date.succ_opt().unwrap();
            }
        }
        for m in 0..=months {
            let date = today.checked_sub_months(Months::new(months - m)).unwrap();
            let t = m as f64 / months as f64;
            let wobble = (m as f64 * 1.7 + i as f64).sin() * noise;
            let v = (start as f64 + (end - start) as f64 * t) * (1.0 + wobble * t);
            let inv = invested.map(|(first, monthly)| first + monthly * i64::from(m));
            // Contributions not entered for 5 months on the life insurance: gain to be confirmed.
            let inv = if id == life_ins.id && m > months - 5 {
                None
            } else {
                inv
            };
            s.set_valuation_with_invested(id, date, v.round() as i64, inv, "manual")?;
        }
    }

    let prop = Property {
        account_id: 0,
        property_type: PropertyType::Apartment,
        usage: Usage::MainResidence,
        address: String::new(),
        commune_code: String::new(),
        commune_name: "Rennes".into(),
        surface_m2: Some(68.0),
        purchase_date: d("2023-03-01"),
        purchase_price_cents: 280_000_00,
        notary_fees_cents: 21_000_00,
        agency_fees_cents: 0,
        works_cents: 0,
        share_pct: 100.0,
        loans: vec![],
        acquisition: Default::default(),
    };
    // Bank loan with insurance (two borrowers at 100%) and a deferred PTZ (zero-rate loan).
    let mut bank = Loan::simple(200_000_00, 3.4, 300, d("2023-03-01"));
    bank.label = "Prêt principal".into();
    bank.fees_cents = 1_000_00;
    bank.guarantee_cents = 2_600_00;
    bank.insurance = Some(Insurance {
        rate_pct: 0.30,
        base: InsuranceBase::Initial,
        monthly_cents: None,
        borrowers: vec![
            Borrower {
                person_id: Some(me),
                quota_pct: 100.0,
            },
            Borrower {
                person_id: Some(lea),
                quota_pct: 100.0,
            },
        ],
    });
    let mut ptz = Loan::simple(30_000_00, 0.0, 240, d("2023-03-01"));
    ptz.label = "PTZ".into();
    ptz.kind = LoanKind::Ptz;
    ptz.deferral = Deferral::Total;
    ptz.deferral_months = 60;
    let prop = Property {
        loans: vec![bank, ptz],
        ..prop
    };
    let apartment = s.create_property("Appartement Rennes", "", &prop)?;
    s.set_account_owners(apartment.account_id, &[full(me, 5_000), full(lea, 5_000)])?;

    // Family house: the father gave the nue-propriété to his two sons and keeps the usufruit.
    let father = s
        .create_person(&NewPerson {
            in_household: false,
            family_side: Some(crate::people::FamilySide::Paternal),
            ..person("Papa", Relation::Parent, "1958-03-10")
        })?
        .id;
    // A grandmother on the mother's side: her gifts to Robin have the grandchild's
    // €31,865 allowance.
    s.create_person(&NewPerson {
        in_household: false,
        family_side: Some(crate::people::FamilySide::Maternal),
        ..person("Mamie Jeanne", Relation::Grandparent, "1936-05-02")
    })?;
    let hugo = s
        .create_person(&NewPerson {
            in_household: false,
            ..person("Hugo", Relation::Sibling, "1991-07-14")
        })?
        .id;
    let family_house = s.create_property(
        "Maison de Papa",
        "",
        &Property {
            property_type: PropertyType::House,
            usage: Usage::OccupiedByRelative,
            commune_name: "Vannes".into(),
            surface_m2: Some(120.0),
            purchase_date: d("2026-10-15"),
            purchase_price_cents: 420_000_00,
            notary_fees_cents: 14_300_00,
            share_pct: 100.0,
            loans: vec![],
            acquisition: Acquisition::Donation,
            ..prop.clone()
        },
    )?;
    let share = |p| GiftShare {
        person_id: p,
        share_bp: 5_000,
        kinship: None,
        duties_paid_cents: Some(3_394_35),
    };
    s.record_gift(&GiftDeed {
        date: d("2026-10-15"),
        donor_id: father,
        kind: DonationKind::DonationPartage,
        right: Right::BareOwnership,
        full_value_cents: 420_000_00,
        account_id: Some(family_house.account_id),
        donees: vec![share(me), share(hugo)],
        update_owners: true,
        outside_share: false,
        note: "Donation-partage, Me Le Goff".into(),
    })?;

    // Bank transactions over 14 months.
    let mut seed: u64 = 7;
    let mut rnd = |n: i64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as i64).rem_euclid(n)
    };
    let mut ops: Vec<(i64, BankOp)> = Vec::new();
    let mut push = |acc: i64, d: NaiveDate, label: &str, cents: i64| {
        let n = ops.len();
        ops.push((
            acc,
            BankOp {
                external_id: Some(format!("{acc}-{n}")),
                date: d,
                value_date: None,
                label: label.into(),
                counterparty: None,
                amount_cents: cents,
            },
        ));
    };
    let mut m = today
        .with_day(1)
        .unwrap()
        .checked_sub_months(Months::new(volume.ops_months))
        .unwrap();
    while m <= today {
        let day = |n: u32| m.with_day(n.min(28)).unwrap();
        let ok = |dd: NaiveDate| dd <= today;
        let mut p = |acc: i64, dd: NaiveDate, l: &str, c: i64| {
            if ok(dd) {
                push(acc, dd, l, c)
            }
        };
        p(
            checking.id,
            day(1),
            "VIR SEPA EXEMPLE SAS SALAIRE",
            3_250_00 + rnd(150_00),
        );
        p(checking.id, day(3), "VIR INST VERS COMPTE JOINT", -1_300_00);
        p(joint.id, day(4), "VIREMENT DE ROBIN", 1_300_00);
        p(joint.id, day(4), "VIREMENT DE LEA", 1_100_00);
        p(joint.id, day(5), "PRELEVEMENT ECHEANCE PRET", -1_148_00);
        p(
            joint.id,
            day(6),
            "PRELEVEMENT EDF ELECTRICITE",
            -82_00 - rnd(30_00),
        );
        p(joint.id, day(6), "PRLV FREE TELECOM", -34_99);
        p(checking.id, day(7), "PRLV CETELEM CREDIT AUTO", -320_00);
        p(checking.id, day(8), "PRLV SEPA SOSH", -15_99);
        p(checking.id, day(15), "CARTE NETFLIX.COM", -13_49);
        p(checking.id, day(15), "CARTE SPOTIFY", -11_12);
        p(checking.id, day(20), "VIR PERMANENT VERS LIVRET A", -500_00);
        p(checking.id, day(21), "VIR YOMONI ASSURANCE VIE", -300_00);
        p(checking.id, day(22), "VIR EPARGNE PEA", -300_00);
        p(joint.id, day(8), "VIR PERMANENT VERS LDDS", -150_00);
        p(joint.id, day(8), "VIR EPARGNE PEL", -45_00);
        p(joint.id, day(8), "VIR LIVRET A EMMA", -25_00);
        p(joint.id, day(9), "VIR YOMONI ASSURANCE VIE LEA", -50_00);
        for k in 0..(9 + rnd(5)) {
            let shops = [
                ("CARTE E.LECLERC", 55_00),
                ("CARTE AUCHAN", 35_00),
                ("CARTE CARREFOUR CITY", 18_00),
                ("CARTE BIOCOOP", 28_00),
            ];
            let (l, base) = shops[rnd(4) as usize];
            p(
                joint.id,
                day(2 + (k as u32 * 3) % 26),
                l,
                -(base + rnd(50_00)),
            );
        }
        for k in 0..(3 + rnd(4)) {
            let r = [
                ("CARTE BRASSERIE DU COIN", 28_00),
                ("CARTE PIZZERIA NAPOLI", 22_00),
                ("CARTE UBER EATS", 24_00),
                ("CARTE CINEMA PATHE", 12_00),
            ];
            let (l, base) = r[rnd(4) as usize];
            p(checking.id, day(7 + k as u32 * 5), l, -(base + rnd(30_00)));
        }
        p(
            checking.id,
            day(11),
            "CARTE SNCF CONNECT",
            -(40_00 + rnd(90_00)),
        );
        p(
            checking.id,
            day(13),
            "CARTE MAISON DECORATION",
            -(20_00 + rnd(60_00)),
        );
        if m.month() == 7 || m.month() == 8 {
            p(
                checking.id,
                day(10),
                "CARTE AIRBNB",
                -(700_00 + rnd(300_00)),
            );
        }
        if m.month().is_multiple_of(3) {
            p(
                checking.id,
                day(12),
                "CARTE AMAZON EU SARL",
                -(40_00 + rnd(150_00)),
            );
            p(
                checking.id,
                day(18),
                "CARTE PHARMACIE DU PARC",
                -(8_00 + rnd(25_00)),
            );
            p(
                checking.id,
                day(24),
                "CARTE GARAGE MARTIN",
                -(90_00 + rnd(300_00)),
            );
        }
        // Property tax debited on the due date (from October 26 in 2026).
        if m.month() == 10 {
            p(
                joint.id,
                day(26),
                "PRELEVEMENT DGFIP TAXE FONCIERE",
                -1_120_00,
            );
        }
        // Tax return guide: housekeeping declared via CESU, occasional donations.
        p(
            checking.id,
            day(9),
            "PRLV URSSAF CESU",
            -(160_00 + rnd(20_00)),
        );
        if m.month() == 12 || m.month() == 6 {
            p(checking.id, day(19), "PRLV DON RESTOS DU COEUR", -50_00);
            p(
                checking.id,
                day(19),
                "CARTE DON MEDECINS SANS FRONTIERES",
                -40_00,
            );
        }
        // Monthly review: a large purchase never seen last month.
        if m == today
            .with_day(1)
            .unwrap()
            .checked_sub_months(Months::new(1))
            .unwrap()
        {
            p(checking.id, day(17), "CARTE DARTY LAVE-LINGE", -649_00);
        }
        // Large volume (performance audit): extra everyday purchases.
        for k in 0..volume.extra_card_ops {
            let shops = [
                ("CARTE BOULANGERIE PAUL", 4_00),
                ("CARTE MONOP", 15_00),
                ("CARTE RATP NAVIGO", 2_10),
                ("CARTE FNAC", 30_00),
                ("CARTE DECATHLON", 35_00),
                ("CARTE STARBUCKS", 6_00),
                ("CARTE PICARD", 25_00),
                ("CARTE TOTAL ENERGIES STATION", 60_00),
                ("PAYPAL *EBAY", 20_00),
                ("CARTE LEROY MERLIN", 45_00),
            ];
            let (l, base) = shops[rnd(shops.len() as i64) as usize];
            let acc = if k % 3 == 0 { joint.id } else { checking.id };
            p(acc, day(1 + (k * 7) % 28), l, -(base + rnd(base.max(5_00))));
        }
        // A rented parking space: passive income (categorized as "Loyers" below).
        p(checking.id, day(5), "VIR LOCATION PARKING M DUPONT", 85_00);
        m = m.checked_add_months(Months::new(1)).unwrap();
    }
    for a in [checking.id, joint.id] {
        let list: Vec<BankOp> = ops
            .iter()
            .filter(|(x, _)| *x == a)
            .map(|(_, o)| o.clone())
            .collect();
        s.save_bank_operations(a, &list)?;
        // Past balances follow the transactions, back from today's.
        if !volume.daily_values {
            let last = if a == checking.id {
                CHECKING_BALANCE
            } else {
                JOINT_BALANCE
            };
            for m in 1..=months {
                let date = today.checked_sub_months(Months::new(m)).unwrap();
                let after: i64 = list
                    .iter()
                    .filter(|o| o.date > date)
                    .map(|o| o.amount_cents)
                    .sum();
                s.set_valuation(a, date, last - after, "historique")?;
            }
        }
    }
    // Learning categorization: transactions from the last 3 weeks are "À revoir" (to review),
    // and two decor purchases recategorized by hand make it suggest a rule.
    let rows = s.all_operation_rows()?;
    let recent = rows
        .iter()
        .filter(|r| (today - r.date).num_days() <= 21)
        .map(|r| r.id)
        .min()
        .unwrap_or(0);
    let old: Vec<String> = rows
        .iter()
        .filter(|r| r.id >= recent && (today - r.date).num_days() > 21)
        .map(|r| r.id.to_string())
        .collect();
    s.set_setting(
        "ops_review",
        &format!(
            r#"{{"since_id":{},"reviewed":[{}]}}"#,
            recent - 1,
            old.join(",")
        ),
    )?;
    let parking: Vec<i64> = rows
        .iter()
        .filter(|r| r.label == "VIR LOCATION PARKING M DUPONT")
        .map(|r| r.id)
        .collect();
    s.set_operations_category(&parking, Some(OpCategory::Income(IncomeKind::Rents)))?;
    // PEA dividends (coupon notices): passive income.
    {
        use crate::securities::{SecTx, TxKind};
        let div = |isin: &str, name: &str, date: NaiveDate, qty: f64, net: i64| SecTx {
            id: 0,
            account_id: pea.id,
            isin: isin.into(),
            name: name.into(),
            date,
            kind: TxKind::Dividend,
            quantity: qty,
            unit_price: None,
            gross_cents: Some(net),
            fees_cents: 0,
            tax_cents: 0,
            net_cents: net,
            reference: format!("demo-{isin}-{date}"),
            source: "demo".into(),
        };
        let mut txs = vec![];
        for back in [2u32, 5, 8, 11, 14, 17] {
            let dd = today.checked_sub_months(Months::new(back)).unwrap();
            txs.push(div("FR0000120271", "TotalEnergies", dd, 40.0, 40 * 85));
        }
        for back in [6u32, 18] {
            let dd = today.checked_sub_months(Months::new(back)).unwrap();
            txs.push(div("FR0000120073", "Air Liquide", dd, 15.0, 15 * 330));
        }
        s.save_sec_txs(pea.id, &txs)?;
    }
    let decor: Vec<i64> = rows
        .iter()
        .filter(|r| r.label == "CARTE MAISON DECORATION")
        .map(|r| r.id)
        .take(2)
        .collect();
    s.set_operations_category(&decor, Some(OpCategory::Expense(ExpenseKind::Shopping)))?;
    // Splits and tags: a grocery run with a purchase for the home,
    // and the expenses of the last Airbnb stay grouped under "Vacances".
    {
        use crate::finance::split::SplitPart;
        if let Some(r) = rows
            .iter()
            .find(|r| r.label == "CARTE E.LECLERC" && r.amount_cents <= -30_00)
        {
            let home = -(r.amount_cents.abs() / 3);
            s.set_operation_splits(
                r.id,
                Some(&[
                    SplitPart {
                        amount_cents: r.amount_cents - home,
                        category: OpCategory::Expense(ExpenseKind::Groceries),
                        custom: None,
                        note: String::new(),
                    },
                    SplitPart {
                        amount_cents: home,
                        category: OpCategory::Expense(ExpenseKind::Shopping),
                        custom: None,
                        note: "Linge de maison".into(),
                    },
                ]),
            )?;
        }
        if let Some(trip) = rows.iter().find(|r| r.label == "CARTE AIRBNB") {
            let month = trip.date.format("%Y-%m").to_string();
            let ids: Vec<i64> = rows
                .iter()
                .filter(|r| r.date.format("%Y-%m").to_string() == month)
                .filter(|r| {
                    [
                        "CARTE AIRBNB",
                        "CARTE SNCF CONNECT",
                        "CARTE BRASSERIE DU COIN",
                        "CARTE PIZZERIA NAPOLI",
                    ]
                    .contains(&r.label.as_str())
                })
                .map(|r| r.id)
                .collect();
            s.edit_operations_tags(&ids, &[format!("Vacances {}", trip.date.format("%Y"))], &[])?;
        }
        let garage: Vec<i64> = rows
            .iter()
            .filter(|r| r.label == "CARTE GARAGE MARTIN")
            .map(|r| r.id)
            .collect();
        s.edit_operations_tags(&garage, &["Voiture".into()], &[])?;
    }

    // Planned budget and account characteristics.
    let mut profile = s.finance_profile()?;
    let inc = |person, kind, amount, frequency| IncomeLine {
        id: format!("i{amount}"),
        person_id: Some(person),
        label: String::new(),
        kind,
        amount_cents: amount,
        frequency,
        from_payslips: false,
        from_invoices: false,
    };
    profile.incomes = vec![
        inc(me, IncomeKind::Salary, 3_300_00, Frequency::Monthly),
        inc(lea, IncomeKind::Salary, 2_600_00, Frequency::Monthly),
    ];
    let exp = |kind, amount| ExpenseLine {
        id: format!("e{amount}"),
        person_id: None,
        label: String::new(),
        kind,
        amount_cents: amount,
        frequency: Frequency::Monthly,
        essential: None,
    };
    profile.expenses = vec![
        exp(ExpenseKind::Groceries, 450_00),
        exp(ExpenseKind::Energy, 90_00),
        exp(ExpenseKind::Telecom, 60_00),
        exp(ExpenseKind::Restaurants, 120_00),
        exp(ExpenseKind::Subscriptions, 25_00),
        exp(ExpenseKind::Transport, 80_00),
        exp(ExpenseKind::Shopping, 60_00),
    ];
    profile.accounts.insert(
        life_ins.id,
        crate::finance::profile::AccountMeta {
            annual_fee: Some(0.016),
            opened_on: Some(d("2019-03-01")),
            ..Default::default()
        },
    );
    profile.accounts.insert(
        pea.id,
        crate::finance::profile::AccountMeta {
            annual_fee: None,
            opened_on: Some(d("2021-06-01")),
            ..Default::default()
        },
    );
    profile.accounts.insert(
        pel.id,
        crate::finance::profile::AccountMeta {
            annual_fee: None,
            opened_on: Some(d("2024-02-01")),
            ..Default::default()
        },
    );
    s.save_finance_profile(&profile)?;
    s.save_joint_settings(&JointSettings {
        account_id: Some(joint.id),
        persons: vec![me, lea],
        mode: SplitMode::Prorata,
        rounding_cents: 1000,
        cushion_cents: 300_00,
        deduct_balance: false,
        ..Default::default()
    })?;
    // standard beneficiary clause: Léa, failing her Emma, failing her my heirs
    let mut clause = s.life_contract(life_ins.id)?;
    clause.beneficiaries =
        crate::life_insurance::standard_clause(&s.get_person(me)?, &s.list_persons()?);
    clause.reviewed_on = Some(d("2019-03-01"));
    clause.uc_share_bp = Some(6_000);
    s.save_life_contract(&clause)?;
    s.set_couple_union(Some(crate::life_insurance::Union::CivilPartnership))?;
    // employer prévoyance: 300 % of the gross salary (from the payslips) + 100 % per
    // dependent child, the contract's default clause, an education annuity
    s.save_death_cover(&crate::death_cover::DeathCover {
        id: 0,
        insured_id: me,
        insurer: "Prévoyance Novalys".into(),
        kind: crate::death_cover::CoverKind::Group,
        capital_mode: crate::death_cover::CapitalMode::SalaryShare,
        capital_cents: None,
        salary_share_bp: Some(30_000),
        child_share_bp: Some(10_000),
        salary_cents: None,
        dependents: None,
        annual_premium_cents: None,
        ends_on: None,
        spouse_annuity_cents: None,
        education_annuity_cents: Some(2_400_00),
        education_until_age: Some(18),
        notes: "Arrêt de travail : 100 % du salaire net à partir du 91e jour.".into(),
        reviewed_on: Some(d("2023-09-01")),
        beneficiaries: vec![],
    })?;

    // Payslips since 2021: annual raises, bonus in March, profit-sharing (intéressement) invested.
    let mut month = d("2021-01-01");
    let mut base = 3_550_00_i64;
    while month < today.with_day(1).unwrap() {
        if month.month() == 1 && month.year() > 2021 {
            base = base * [102, 104, 101, 103, 102][(month.year() - 2022) as usize % 5] / 100;
        }
        let bonus = if month.month() == 3 { 3_000_00 } else { 0 };
        let gross = base + bonus;
        let net_before = gross * 78 / 100;
        let taxable = gross * 81 / 100;
        let rate = if month.year() >= 2024 { 0.068 } else { 0.061 };
        let tax = (taxable as f64 * rate).round() as i64;
        s.save_payslip(
            &crate::salary::Payslip {
                person_id: me,
                month: month.format("%Y-%m").to_string(),
                employer: if month.year() >= 2023 {
                    "NOVALYS SAS".into()
                } else {
                    "DATAPRISM SARL".into()
                },
                gross_cents: Some(gross),
                net_before_tax_cents: Some(net_before),
                net_taxable_cents: Some(taxable),
                tax_cents: Some(tax),
                tax_rate: Some(rate),
                net_paid_cents: net_before - tax - 90_00,
                bonus_cents: (bonus > 0).then_some(bonus),
                health_cents: Some(38_00),
                provident_cents: Some(21_00),
                meal_employee_cents: Some(90_00),
                meal_employer_cents: Some(110_00),
                employer_cost_cents: Some(gross * 142 / 100),
                note: String::new(),
                source: "pdf".into(),
                ..Default::default()
            },
            today,
        )?;
        month = month.checked_add_months(Months::new(1)).unwrap();
    }
    for (y, amount, placed) in [
        (2024, 1_800_00, true),
        (2025, 2_100_00, false),
        (2026, 2_300_00, false),
    ] {
        let date = d(&format!("{y}-05-15"));
        if date <= today {
            s.save_pay_extra(
                &crate::salary::PayExtra {
                    id: 0,
                    person_id: me,
                    date,
                    kind: crate::salary::ExtraKind::ProfitSharing,
                    amount_cents: amount,
                    placed,
                    to_per: false,
                    label: format!("Intéressement {}", y - 1),
                },
                today,
            )?;
        }
    }
    s.link_salary_budget(me, true, today)?;
    // Robin's career statement (info-retraite, March 2026): first job in 2011.
    s.save_retirement_record(&crate::retirement::Record {
        person_id: me,
        statement_date: Some(d("2026-03-12")),
        quarters: Some(60),
        agirc_arrco_points: Some(2_480.5),
        incomes: (2011..2021)
            .map(|y| crate::retirement::YearIncome {
                year: y,
                income_cents: 26_000_00 + (y as i64 - 2011) * 1_400_00,
                quarters: Some(4),
            })
            .collect(),
        ..Default::default()
    })?;
    // Léa: self-employed, supplementary pension entered from the simulator.
    s.save_retirement_record(&crate::retirement::Record {
        person_id: lea,
        status: crate::retirement::Status::SelfEmployed,
        career_start_year: Some(2013),
        annual_income_cents: Some(32_000_00),
        other: vec![crate::retirement::OtherPension {
            label: "Complémentaire des indépendants".into(),
            monthly_gross_cents: 210_00,
        }],
        ..Default::default()
    })?;
    demo_crypto(s, today)?;
    demo_crypto_accounts(s, crypto.id, today)?;
    demo_positions(s, pea.id, today)?;
    demo_dossier(s, life_ins.id, apartment.account_id)?;
    // Léa: graphic designer as a micro-entreprise alongside her salary, since 2025.
    let studio = s.save_activity(
        &crate::freelance::Activity {
            person_id: lea,
            name: "Studio Léa (graphisme)".into(),
            regime: crate::freelance::Regime::MicroBnc,
            artisan: false,
            liberatoire: true,
            vat_liable: false,
            quarterly: true,
            started_on: Some(d("2025-02-01")),
            ..Default::default()
        },
        today,
    )?;
    // Her first micro-entreprise, stopped in 2016: an activity of its own, with
    // its end date. Nothing is expected from it any more (no invoices, no URSSAF).
    let lessons = s.save_activity(
        &crate::freelance::Activity {
            person_id: lea,
            name: "Cours de dessin".into(),
            regime: crate::freelance::Regime::MicroBnc,
            quarterly: true,
            started_on: Some(d("2013-09-01")),
            ended_on: Some(d("2016-06-30")),
            archived: true,
            ..Default::default()
        },
        today,
    )?;
    for (i, (issued, amount)) in [
        ("2014-06-20", 1_800_00),
        ("2015-06-19", 2_100_00),
        ("2016-06-17", 1_950_00),
    ]
    .into_iter()
    .enumerate()
    {
        let issued = d(issued);
        s.save_invoice(
            &crate::freelance::Invoice {
                activity_id: lessons,
                number: format!("{}", i + 1),
                client: "Association Les Ateliers".into(),
                issued_on: Some(issued),
                amount_ht_cents: amount,
                paid_on: Some(issued + chrono::Days::new(10)),
                ..Default::default()
            },
            today,
        )?;
    }
    let clients = [
        "Boulangerie Dupont",
        "Agence Horizon",
        "Mairie de Villeurbanne",
        "Café des Arts",
    ];
    let mut month = d("2025-02-01");
    let mut n = 0;
    while month < today.with_day(1).unwrap() {
        n += 1;
        let amount = [650_00, 900_00, 1_200_00, 480_00][n % 4];
        let issued = month.with_day(8).unwrap();
        // the last two invoices are not paid yet
        let paid = (month.checked_add_months(Months::new(2)).unwrap() <= today)
            .then(|| issued + chrono::Days::new(18 + (n as u64 % 3) * 7));
        s.save_invoice(
            &crate::freelance::Invoice {
                activity_id: studio,
                number: format!("{}-{:03}", month.year(), n),
                client: clients[n % clients.len()].into(),
                issued_on: Some(issued),
                amount_ht_cents: amount,
                paid_on: paid,
                source: "pdf".into(),
                ..Default::default()
            },
            today,
        )?;
        month = month.checked_add_months(Months::new(1)).unwrap();
    }
    demo_consistent_balances(s)?;

    Ok(())
}

/// Checking accounts driven by their transactions: only today's balance, those
/// before the first transaction and the ones computed from the transactions remain, so that the history, the
/// reconciliation and "Solde mois par mois" agree (no
/// "soldes qui ne collent pas" (mismatched balances) in the demo).
fn demo_consistent_balances(s: &Store) -> crate::Result<()> {
    for a in s.list_accounts()? {
        if a.kind != AccountKind::CurrentAccount {
            continue;
        }
        let Some(first) = s.account_ops(a.id)?.iter().map(|o| o.date).min() else {
            continue;
        };
        let vals = s.list_valuations(a.id)?;
        let Some(last) = vals.iter().map(|v| v.date).max() else {
            continue;
        };
        for v in vals {
            if v.date >= first && v.date < last && v.source != "historique" {
                s.delete_valuation(v.id)?;
            }
        }
    }
    Ok(())
}

/// A one-page PDF, barely readable, for the demo documents.
fn tiny_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 18 Tf 60 760 Td ({text}) Tj ET");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// Dossier pour mes proches: contacts, instructions, a few documents.
fn demo_dossier(s: &Store, life_ins: i64, apartment: i64) -> crate::Result<()> {
    use crate::dossier::{Contact, ContactRole, DossierInput, Wishes};
    use crate::store::{DocKind, NewDocument};
    s.save_dossier_input(&DossierInput {
        contacts: vec![
            Contact { role: ContactRole::Notary, name: "Me Claire Durand".into(), organisation: "Étude Durand & associés, Rennes".into(), phone: "02 99 00 00 00".into(), email: "etude.durand@exemple.fr".into(), note: "A l'acte de l'appartement".into() },
            Contact { role: ContactRole::Banker, name: "Julien Morel".into(), organisation: "La Banque Postale, Rennes Centre".into(), phone: "02 99 11 11 11".into(), ..Default::default() },
            Contact { role: ContactRole::TrustedRelative, name: "Hugo".into(), phone: "06 00 00 00 00".into(), note: "Mon frère, connaît le code du téléphone".into(), ..Default::default() },
        ],
        wishes: Wishes {
            message: "Tout est rangé ici. Prenez le temps : à part les quelques points « à faire vite », rien ne presse.".into(),
            will: "Pas de testament pour l'instant.".into(),
            originals: "Classeur bleu, 2e tiroir du bureau : actes, livret de famille, contrats.".into(),
            digital: "Mots de passe dans Bitwarden ; le code maître est sous enveloppe chez Me Durand.".into(),
            urgent: "Résilier la box et la salle de sport. Le chat va chez Hugo.".into(),
            ..Default::default()
        },
        password_hint: "L'enveloppe chez Me Durand".into(),
        sealed_on: None,
    })?;
    let docs: [(&str, Option<i64>, Option<DocKind>); 4] = [
        ("Conditions générales Yomoni Vie.pdf", Some(life_ins), None),
        ("Acte d'achat appartement Rennes.pdf", Some(apartment), None),
        ("Offre de prêt Crédit Agricole.pdf", Some(apartment), None),
        ("Livret de famille.pdf", None, Some(DocKind::Identity)),
    ];
    for (name, account, kind) in docs {
        s.add_document(
            &NewDocument {
                file_name: name.into(),
                mime: None,
                account_id: account,
                title: String::new(),
                kind,
            },
            &tiny_pdf(name.trim_end_matches(".pdf")),
        )?;
    }
    Ok(())
}

/// Crypto history: purchases on Binance (2020-2021), transfer to Coinbase, purchases and a
/// sale on Coinbase, staking, and a transfer to a personal wallet. Synthetic prices.
fn demo_crypto(s: &Store, today: NaiveDate) -> crate::Result<()> {
    use crate::crypto::csv::parse;
    let binance = "User_ID,UTC_Time,Account,Operation,Coin,Change,Remark
1,2020-03-02 10:00:00,Spot,Deposit,EUR,1500,
1,2020-03-02 10:05:00,Spot,Buy,BTC,0.2,
1,2020-03-02 10:05:00,Spot,Buy,EUR,-1500,
1,2020-03-02 10:05:00,Spot,Fee,BTC,-0.0002,
1,2021-01-10 09:00:00,Spot,Deposit,EUR,2000,
1,2021-01-10 09:01:00,Spot,Buy,ETH,2,
1,2021-01-10 09:01:00,Spot,Buy,EUR,-2000,
1,2021-05-03 18:00:00,Spot,Transaction Spend,ETH,-0.5,
1,2021-05-03 18:00:00,Spot,Transaction Buy,SOL,20,
1,2022-02-01 12:00:00,Spot,Withdraw,BTC,-0.1998,
1,2022-02-01 12:00:00,Spot,Withdraw,ETH,-1.5,
";
    let coinbase = "ID,Timestamp,Transaction Type,Asset,Quantity Transacted,Price Currency,Price at Transaction,Subtotal,Total (inclusive of fees and/or spread),Fees and/or Spread,Notes
c1,2021-11-15 10:00:00 UTC,Buy,BTC,0.02,EUR,€55000.00,€1100.00,€1116.50,€16.50,Bought 0.02 BTC for €1116.50 EUR
c2,2022-02-01 12:40:00 UTC,Receive,BTC,0.1995,EUR,€33000.00,€6583.50,€6583.50,€0.00,
c3,2022-02-01 12:45:00 UTC,Receive,ETH,1.497,EUR,€2400.00,€3592.80,€3592.80,€0.00,
c4,2023-06-01 10:00:00 UTC,Staking Income,ETH,0.03,EUR,€1700.00,€51.00,€51.00,€0.00,
c5,2024-03-10 10:00:00 UTC,Send,ETH,-0.5,EUR,€3500.00,€1750.00,€1750.00,€0.00,
c6,2025-03-14 15:00:00 UTC,Sell,BTC,-0.05,EUR,€78000.00,€3900.00,€3876.60,€23.40,Sold 0.05 BTC for €3876.60 EUR
c7,2025-09-02 08:00:00 UTC,Buy,SOL,5,EUR,€180.00,€900.00,€913.50,€13.50,Bought 5 SOL for €913.50 EUR
";
    for text in [binance, coinbase] {
        let f = parse(text.as_bytes())?;
        s.save_crypto_txs(&f.platform, "csv", &f.txs)?;
    }
    // Synthetic prices, one value per week (linear interpolation between markers).
    let marks: [(&str, &[(&str, f64)]); 3] = [
        (
            "BTC",
            &[
                ("2020-01-01", 6500.0),
                ("2021-04-01", 50000.0),
                ("2021-11-01", 58000.0),
                ("2022-06-15", 20000.0),
                ("2023-01-01", 16000.0),
                ("2024-03-10", 64000.0),
                ("2025-03-14", 78000.0),
                ("2025-10-01", 100000.0),
                ("2026-12-31", 82000.0),
            ],
        ),
        (
            "ETH",
            &[
                ("2020-01-01", 120.0),
                ("2021-05-01", 2800.0),
                ("2022-02-01", 2400.0),
                ("2022-06-15", 1000.0),
                ("2023-06-01", 1700.0),
                ("2024-03-10", 3500.0),
                ("2025-06-01", 2200.0),
                ("2026-12-31", 2900.0),
            ],
        ),
        (
            "SOL",
            &[
                ("2020-04-01", 0.6),
                ("2021-05-01", 40.0),
                ("2021-11-01", 200.0),
                ("2022-12-31", 10.0),
                ("2024-03-01", 150.0),
                ("2025-09-01", 180.0),
                ("2026-12-31", 140.0),
            ],
        ),
    ];
    for (asset, pts) in marks {
        let pts: Vec<(NaiveDate, f64)> = pts.iter().map(|(x, p)| (d(x), *p)).collect();
        let mut out = Vec::new();
        let mut day = pts[0].0;
        while day <= today {
            let i = pts.iter().rposition(|(x, _)| *x <= day).unwrap_or(0);
            let (d0, p0) = pts[i];
            let (d1, p1) = pts.get(i + 1).copied().unwrap_or((d0, p0));
            let t = if d1 > d0 {
                (day - d0).num_days() as f64 / (d1 - d0).num_days() as f64
            } else {
                0.0
            };
            out.push((day, p0 + (p1 - p0) * t));
            day = if day + chrono::Days::new(7) > today && day < today {
                today
            } else {
                day + chrono::Days::new(7)
            };
        }
        s.save_crypto_prices(asset, &out, "marche")?;
    }
    // 3916-bis info.
    s.set_crypto_platform(&crate::store::PlatformInfo {
        platform: "coinbase".into(),
        entity: "Coinbase Luxembourg S.A.".into(),
        address: "22-24 boulevard Royal, L-2449 Luxembourg".into(),
        country: "Luxembourg".into(),
        account_ref: "robin@exemple.fr".into(),
        opened_on: Some(d("2021-11-15")),
        closed_on: None,
    })?;
    Ok(())
}

/// Crypto accounts derived from the history, as the app does on each
/// import (crypto.rs `apply_to_accounts`): one value per snapshot, source
/// "crypto_historique", cost basis allocated at transaction dates.
fn demo_crypto_accounts(s: &Store, coinbase: i64, today: NaiveDate) -> crate::Result<()> {
    use crate::crypto::{PERSONAL, tax};
    use std::collections::BTreeMap;
    let txs = s.list_crypto_txs()?;
    let report = tax::analyze(&txs, &s.crypto_prices()?, today);
    let mut accounts: BTreeMap<String, i64> = BTreeMap::from([("coinbase".to_string(), coinbase)]);
    for (platform, name, institution) in [
        ("binance", "Binance", "Binance"),
        (
            PERSONAL,
            "Portefeuille crypto personnel",
            "Portefeuille personnel",
        ),
    ] {
        let a = s.create_account(&NewAccount {
            name: name.into(),
            institution: institution.into(),
            kind: AccountKind::Crypto,
        })?;
        accounts.insert(platform.to_string(), a.id);
    }
    for (snap, alloc) in report
        .history
        .iter()
        .zip(tax::location_costs(&report, &txs))
    {
        for (loc, value) in &snap.by_location {
            if let Some(id) = accounts.get(loc) {
                s.set_valuation_with_invested(
                    *id,
                    snap.date,
                    *value,
                    Some(alloc.get(loc).copied().unwrap_or(0)),
                    "crypto_historique",
                )?;
            }
        }
    }
    Ok(())
}

fn demo_positions(s: &Store, pea: i64, today: NaiveDate) -> crate::Result<()> {
    // PEA holdings: today's price, and monthly MSCI World for comparisons.
    for (isin, q, avg_cost, px) in [
        ("FR001400U5Q4", 4000.0, 5.1, 6.2),
        ("FR0011871128", 200.0, 45.0, 55.0),
        ("FR0000120271", 60.0, 52.0, 58.0),
        ("FR0000120073", 30.0, 150.0, 175.0),
    ] {
        s.ensure_security(isin, "")?;
        s.save_position(pea, isin, q, Some(avg_cost), "saisie")?;
        s.save_security_prices(isin, &[(today, px)], "marche")?;
    }
    s.set_securities_cash(pea, 600_00)?;
    if let Some(v) = s
        .list_valuations(pea)?
        .into_iter()
        .find(|v| v.date == today)
    {
        s.delete_valuation(v.id)?;
    }
    s.refresh_positions_value(pea, today)?;
    // Back to before the first crypto purchase (2020), so that every deposit
    // compared with the MSCI World has a price, as with the real download.
    let first = NaiveDate::from_ymd_opt(2019, 12, 1).expect("date");
    let span = ((today.year() - first.year()) * 12 + today.month() as i32 - first.month() as i32)
        .max(40) as u32;
    let msci: Vec<(NaiveDate, f64)> = (0..=span)
        .map(|m| {
            let date = today.checked_sub_months(Months::new(span - m)).unwrap();
            (
                date,
                80.0 * 1.009f64.powi(m as i32) * (1.0 + (m as f64 * 0.9).sin() * 0.03),
            )
        })
        .collect();
    s.save_security_prices(crate::securities::MSCI_WORLD, &msci, "marche")?;
    s.set_setting("securities.quotes_at", &today.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::vault::VaultPaths;

    #[test]
    fn demo_vault_fills_and_reopens() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(tmp.path());
        let s = crate::Store::create(&paths, super::PASSWORD).unwrap();
        super::populate(&s, chrono::Local::now().date_naive()).unwrap();
        assert!(s.list_accounts().unwrap().len() > 5);
        drop(s);
        assert!(crate::Store::open(&paths, super::PASSWORD).is_ok());
    }
}
