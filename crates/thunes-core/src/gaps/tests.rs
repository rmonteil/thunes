use super::*;
use crate::finance::profile::{AccountMeta, Frequency, IncomeLine};

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn acc(id: i64, kind: AccountKind) -> Account {
    Account {
        id,
        name: format!("compte {id}"),
        institution: String::new(),
        kind,
        currency: "EUR".into(),
        archived: false,
        created_at: String::new(),
        link_id: None,
    }
}

fn val(account_id: i64, date: &str, invested: Option<i64>) -> Valuation {
    Valuation {
        id: 0,
        account_id,
        date: d(date),
        value_cents: 100_000,
        source: "manual".into(),
        invested_cents: invested,
    }
}

fn person(id: i64, relation: Relation, birth: Option<&str>) -> Person {
    Person {
        id,
        name: format!("P{id}"),
        relation,
        birth_date: birth.map(d),
        color: None,
        in_household: true,
        archived: false,
        death_date: None,
    }
}

struct F {
    accounts: Vec<Account>,
    valuations: Vec<Valuation>,
    profile: FinanceProfile,
    persons: Vec<Person>,
    union: Option<Union>,
    ops: HashMap<i64, OpsCoverage>,
    last_backup: Option<NaiveDate>,
    dismissed: HashSet<String>,
    payslips: Vec<Payslip>,
    payslips_to_check: usize,
    activities: Vec<crate::freelance::Activity>,
    invoices: Vec<crate::freelance::Invoice>,
    drafts: Vec<String>,
    notice: Option<TaxNotice>,
    per_worth: Option<bool>,
    overdrafts: Vec<crate::finance::forecast::Overdraft>,
    today: NaiveDate,
}

impl F {
    fn new() -> Self {
        Self {
            accounts: vec![],
            valuations: vec![],
            profile: FinanceProfile::default(),
            persons: vec![person(1, Relation::Moi, Some("1985-04-02"))],
            union: None,
            ops: HashMap::new(),
            last_backup: Some(d("2026-11-20")),
            dismissed: HashSet::new(),
            payslips: vec![],
            payslips_to_check: 0,
            activities: vec![],
            invoices: vec![],
            drafts: vec![],
            notice: None,
            per_worth: None,
            overdrafts: vec![],
            today: d("2026-12-04"),
        }
    }
    fn run(&self) -> Report {
        let deps = HashSet::new();
        let issues = BTreeMap::new();
        report(&Inputs {
            today: self.today,
            accounts: &self.accounts,
            valuations: &self.valuations,
            profile: &self.profile,
            links: &[],
            persons: &self.persons,
            me: 1,
            union: self.union,
            contracts: &[],
            payslips: &self.payslips,
            payslips_to_check: self.payslips_to_check,
            activities: &self.activities,
            invoices: &self.invoices,
            invoices_to_check: 0,
            drafts: &self.drafts,
            tax_notice: self.notice.as_ref(),
            per_worth: self.per_worth,
            properties: &[],
            market_deps: &deps,
            ops: &self.ops,
            unknown_share: 0.0,
            crypto_txs: 0,
            crypto_issues: &issues,
            last_backup: self.last_backup,
            dossier_sealed: None,
            dismissed: &self.dismissed,
            retirement: &BTreeMap::new(),
            overdrafts: &self.overdrafts,
            reconcile: &[],
            line_fees: &BTreeMap::new(),
        })
    }
}

fn ids(r: &Report) -> Vec<String> {
    r.gaps.iter().map(|g| g.id.clone()).collect()
}

#[test]
fn investment_account_without_fee_or_invested() {
    let mut f = F::new();
    f.accounts.push(acc(7, AccountKind::AssuranceVie));
    f.valuations.push(val(7, "2026-11-30", None));
    let r = f.run();
    let ids = super::tests::ids(&r);
    assert!(ids.contains(&"fee:7".to_string()));
    assert!(ids.contains(&"invested:7".to_string()));
    assert!(ids.contains(&"opened:7".to_string()));
    assert!(!ids.contains(&"stale:7".to_string()));
    let fee = r.gaps.iter().find(|g| g.id == "fee:7").unwrap();
    assert!(fee.why.contains("0,75 %"), "{}", fee.why);
    assert_eq!(fee.fix.as_ref().unwrap().field.as_deref(), Some("fee"));

    f.profile.accounts.insert(
        7,
        AccountMeta {
            annual_fee: Some(0.005),
            opened_on: Some(d("2012-03-01")),
            ..Default::default()
        },
    );
    let r = f.run();
    let ids = super::tests::ids(&r);
    assert!(!ids.contains(&"fee:7".to_string()));
    // ouvert en 2012, valeur connue seulement depuis 2026 : historique incomplet
    assert!(ids.contains(&"history:7".to_string()));
}

#[test]
fn stale_and_missing_values() {
    let mut f = F::new();
    f.accounts.push(acc(1, AccountKind::LivretA));
    f.accounts.push(acc(2, AccountKind::Ldds));
    f.valuations.push(val(1, "2026-01-31", None));
    let ids = ids(&f.run());
    assert!(ids.contains(&"stale:1".to_string()));
    assert!(ids.contains(&"value:2".to_string()));
}

#[test]
fn operations_holes_recent_and_depth() {
    let mut f = F::new();
    f.accounts.push(acc(3, AccountKind::CompteCourant));
    f.valuations.push(val(3, "2026-12-01", None));
    let mut cov = OpsCoverage {
        first: Some(d("2026-03-02")),
        last: Some(d("2026-09-28")),
        ..Default::default()
    };
    for m in ["2026-03", "2026-04", "2026-06", "2026-07", "2026-09"] {
        cov.months.insert(m.into());
    }
    f.ops.insert(3, cov);
    let r = f.run();
    let holes = r.gaps.iter().find(|g| g.id == "holes:3").expect("trous");
    assert!(holes.title.starts_with("2 mois"), "{}", holes.title);
    assert!(
        holes.why.contains("mai 2026") && holes.why.contains("août 2026"),
        "{}",
        holes.why
    );
    assert!(ids(&r).contains(&"recent:3".to_string()));
    assert!(ids(&r).contains(&"depth:3".to_string()));
}

#[test]
fn months_without_statement_are_not_reported() {
    let mut f = F::new();
    f.accounts.push(acc(3, AccountKind::CompteCourant));
    f.valuations.push(val(3, "2026-12-01", None));
    let mut cov = OpsCoverage {
        first: Some(d("2026-03-02")),
        last: Some(d("2026-09-28")),
        ..Default::default()
    };
    for m in ["2026-03", "2026-04", "2026-06", "2026-07", "2026-09"] {
        cov.months.insert(m.into());
    }
    // Mai noté « sans relevé » : seul août reste signalé.
    cov.quiet.insert("2026-05".into());
    f.ops.insert(3, cov.clone());
    let holes = f
        .run()
        .gaps
        .into_iter()
        .find(|g| g.id == "holes:3")
        .expect("trous");
    assert!(holes.title.starts_with("1 mois"), "{}", holes.title);
    assert!(!holes.why.contains("mai 2026"), "{}", holes.why);
    // Les deux notés : plus rien.
    cov.quiet.insert("2026-08".into());
    f.ops.insert(3, cov);
    assert!(!ids(&f.run()).contains(&"holes:3".to_string()));
}

#[test]
fn statement_holes_single_engine() {
    let months: std::collections::BTreeSet<String> = ["2021-01", "2021-04"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let quiet: std::collections::BTreeSet<String> = ["2021-03".to_string()].into();
    let (holes, marked) = super::statement_holes(
        d("2021-01-05"),
        d("2021-04-20"),
        |m| months.contains(m),
        Some(&quiet),
    );
    assert_eq!(holes, ["2021-02"]);
    assert_eq!(marked, ["2021-03"]);
    assert!(super::is_month_key("2021-03"));
    assert!(
        !super::is_month_key("2021-13")
            && !super::is_month_key("21-03")
            && !super::is_month_key("2021/03")
    );
}

#[test]
fn family_union_and_birth_dates() {
    let mut f = F::new();
    f.persons[0].birth_date = None;
    f.persons.push(person(2, Relation::Conjoint, None));
    f.persons
        .push(person(3, Relation::Enfant, Some("2015-01-01")));
    let r = f.run();
    let ids = super::tests::ids(&r);
    assert!(ids.contains(&"birth:me".to_string()));
    assert!(ids.contains(&"birth:2".to_string()));
    assert!(!ids.contains(&"birth:3".to_string()));
    assert!(ids.contains(&"union".to_string()));
    assert!(!ids.contains(&"family".to_string()));
    // les points essentiels d'abord
    assert_eq!(r.gaps[0].weight, Weight::Essentiel);
    f.union = Some(Union::Pacse);
    assert!(!super::tests::ids(&f.run()).contains(&"union".to_string()));
}

#[test]
fn statut_du_couple_ne_s_ignore_pas() {
    let mut f = F::new();
    f.persons
        .push(person(2, Relation::Conjoint, Some("1990-01-01")));
    f.dismissed.insert("union".into());
    let r = f.run();
    let g = r
        .gaps
        .iter()
        .find(|g| g.id == "union")
        .expect("le point reste ouvert");
    assert!(!g.dismissable());
    assert!(r.dismissed.iter().all(|g| g.id != "union"));
    let json = serde_json::to_value(g).unwrap();
    assert_eq!(json["dismissable"], false);
    assert!(json["why"].as_str().unwrap().contains("mariés"));
    let other = r.gaps.iter().find(|g| g.id != "union").unwrap();
    assert_eq!(serde_json::to_value(other).unwrap()["dismissable"], true);
}

#[test]
fn dismissed_points_count_as_done() {
    let mut f = F::new();
    let before = f.run();
    assert!(ids(&before).contains(&"home".to_string()));
    f.dismissed.insert("home".into());
    let after = f.run();
    assert!(!ids(&after).contains(&"home".to_string()));
    assert_eq!(after.dismissed.len(), 1);
    assert!(after.score > before.score);
}

#[test]
fn backup_and_tax_notice() {
    let mut f = F::new();
    f.last_backup = None;
    f.profile.incomes.push(IncomeLine {
        id: "a".into(),
        person_id: Some(1),
        label: "Salaire".into(),
        kind: IncomeKind::Salaire,
        amount_cents: 300_000,
        frequency: Frequency::Mensuel,
        from_payslips: false,
        from_invoices: false,
    });
    let r = f.run();
    assert_eq!(r.gaps[0].id, "backup");
    let ids1 = ids(&r);
    assert!(ids1.contains(&"tax_notice".to_string()));
    assert!(ids1.contains(&"payslips:1".to_string()));
    f.notice = Some(TaxNotice {
        year: Some(2023),
        taxable_cents: Some(4_000_000),
        parts: Some(1.0),
        ..Default::default()
    });
    let ids2 = ids(&f.run());
    assert!(ids2.contains(&"tax_notice_old:2025".to_string()));
}

#[test]
fn month_labels() {
    assert_eq!(month_label("2024-02"), "févr. 2024");
    assert_eq!(
        list_months(&["2024-01".into(), "2024-02".into()]),
        "janv. 2024, févr. 2024"
    );
}

#[test]
fn deposits_only_and_invested_that_drops() {
    let mut f = F::new();
    f.accounts = vec![acc(3, AccountKind::Pea)];
    let mut dep = val(3, "2026-11-20", Some(50_000));
    dep.source = deposits::SOURCE.into();
    f.valuations = vec![val(3, "2026-01-10", Some(100_000)), dep];
    let r = f.run();
    let ids = ids(&r);
    // La dernière valeur connue date de janvier : le versement de novembre ne la rafraîchit pas.
    assert!(ids.contains(&"stale:3".to_string()));
    assert!(ids.contains(&"invested_drop:3".to_string()));

    f.valuations[1].invested_cents = Some(150_000);
    f.valuations[0].source = deposits::SOURCE.into();
    let ids = ids_of(&f);
    assert!(
        ids.contains(&"stale:3".to_string()),
        "valeur jamais connue : estimée"
    );
    assert!(!ids.contains(&"invested_drop:3".to_string()));
}

fn ids_of(f: &F) -> Vec<String> {
    ids(&f.run())
}

#[test]
fn factures_d_independant() {
    use crate::freelance::{Activity, Invoice, Regime};
    let mut f = F::new();
    f.profile.incomes.push(IncomeLine {
        id: "i".into(),
        person_id: Some(1),
        label: String::new(),
        kind: IncomeKind::Independant,
        amount_cents: 200_000,
        frequency: Frequency::Mensuel,
        from_payslips: false,
        from_invoices: false,
    });
    assert!(ids(&f.run()).contains(&"invoices:1".to_string()));
    f.activities.push(Activity {
        id: 7,
        person_id: 1,
        name: "Conseil".into(),
        regime: Regime::MicroBnc,
        artisan: false,
        liberatoire: false,
        vat_liable: false,
        quarterly: false,
        started_on: None,
        rate_override: None,
        expense_rate: None,
        archived: false,
    });
    f.invoices.push(Invoice {
        id: 1,
        activity_id: 7,
        number: "1".into(),
        issued_on: Some(d("2026-05-01")),
        amount_ht_cents: 100_00,
        ..Default::default()
    });
    let got = ids(&f.run());
    assert!(!got.contains(&"invoices:1".to_string()));
    // échue depuis plus de 2 mois sans encaissement, et plus rien depuis mai
    assert!(got.contains(&"invoiceunpaid:7:1".to_string()));
    assert!(got.contains(&"invoicerecent:7:2026-05".to_string()));
}

#[test]
fn travaux_commences_a_reprendre() {
    let mut f = F::new();
    assert!(!ids_of(&f).contains(&"drafts".to_string()));
    f.drafts = vec!["Import de 12 relevés".into(), "Nouveau bien".into()];
    let r = f.run();
    let g = r
        .gaps
        .iter()
        .find(|g| g.id == "drafts")
        .expect("point « à reprendre »");
    assert!(g.title.starts_with("2 travaux"));
    assert!(g.why.contains("Import de 12 relevés"));
    assert_eq!(
        g.fix.as_ref().and_then(|x| x.field.as_deref()),
        Some("pending")
    );
}

#[test]
fn echeances_per_et_anniversaires_hors_du_score() {
    let mut f = F::new();
    f.accounts.push(acc(3, AccountKind::Per));
    f.accounts.push(acc(4, AccountKind::AssuranceVie));
    f.profile.accounts.insert(
        4,
        AccountMeta {
            annual_fee: Some(0.005),
            opened_on: Some(d("2019-01-20")),
            ..Default::default()
        },
    );
    f.valuations.push(val(3, "2026-11-30", Some(50_000)));
    f.valuations.push(val(4, "2026-11-30", Some(50_000)));
    let r = f.run();
    let per = r
        .gaps
        .iter()
        .find(|g| g.id == "per:2026")
        .expect("rappel PER");
    assert_eq!(per.area, Area::Echeances);
    assert!(per.title.contains("28 jours"), "{}", per.title);
    assert_eq!(
        per.due,
        Some(d("2026-12-31")),
        "date limite pour « À faire › Bientôt »"
    );
    assert_eq!(
        serde_json::to_value(per).unwrap()["due"],
        "2026-12-31",
        "envoyée à l'écran"
    );
    let av = r
        .gaps
        .iter()
        .find(|g| g.id == "anniversary:4:2027")
        .expect("8 ans proches");
    assert_eq!(av.due, Some(d("2027-01-20")));
    assert!(
        r.gaps
            .iter()
            .filter(|g| g.area != Area::Echeances)
            .all(|g| g.due.is_none())
    );
    assert!(
        av.title.contains("aura 8 ans le 20 janv. 2027"),
        "{}",
        av.title
    );

    // Les échéances ne changent pas le taux de complétude.
    let mut g = F::new();
    g.today = d("2026-10-01");
    g.accounts = f.accounts.clone();
    g.valuations = f.valuations.clone();
    g.profile = f.profile.clone();
    g.last_backup = Some(d("2026-09-20"));
    f.last_backup = Some(d("2026-11-20"));
    let without = g.run();
    assert!(
        !ids(&without)
            .iter()
            .any(|i| i.starts_with("per:") || i.starts_with("anniversary:"))
    );
    assert_eq!(without.score, r.score);

    // Ignorée, l'échéance revient l'année suivante (identifiant daté).
    f.dismissed.insert("per:2026".into());
    assert!(!ids(&f.run()).contains(&"per:2026".to_string()));
    f.today = d("2027-11-02");
    assert!(ids(&f.run()).contains(&"per:2027".to_string()));
}

#[test]
fn echeance_declaration() {
    let mut f = F::new();
    f.today = d("2027-05-02");
    f.accounts.push(acc(5, AccountKind::Crypto));
    f.valuations.push(val(5, "2027-05-01", None));
    let r = f.run();
    let c = r
        .gaps
        .iter()
        .find(|g| g.id == "crypto_decl:2027")
        .expect("déclaration crypto");
    assert!(
        c.why.contains("2086") && c.why.contains("2026"),
        "{}",
        c.why
    );
    f.today = d("2027-07-01");
    assert!(!ids(&f.run()).iter().any(|i| i.starts_with("crypto_decl")));
}

#[test]
fn total_verse_connu_sur_une_ligne_plus_ancienne() {
    // La dernière valeur vient des lignes de bourse, sans total versé : celui-ci
    // n'est pas manquant pour autant.
    let mut f = F::new();
    f.accounts.push(acc(7, AccountKind::Pea));
    f.valuations.push(val(7, "2026-10-01", Some(50_000)));
    f.valuations.push(val(7, "2026-11-30", None));
    assert!(!ids_of(&f).contains(&"invested:7".to_string()));
    f.valuations[0].invested_cents = None;
    assert!(ids_of(&f).contains(&"invested:7".to_string()));
}

#[test]
fn rappel_per_apres_les_versements_de_l_annee() {
    let mut f = F::new();
    f.accounts.push(acc(3, AccountKind::Per));
    f.valuations.push(val(3, "2025-12-31", Some(10_000_00)));
    f.valuations.push(val(3, "2026-10-01", Some(12_000_00)));
    f.notice = Some(TaxNotice {
        per_room_cents: Some(5_000_00),
        ..Default::default()
    });
    let per = f
        .run()
        .gaps
        .into_iter()
        .find(|g| g.id == "per:2026")
        .expect("rappel PER");
    assert!(
        per.why.contains(&crate::salary::euros(3_000_00)),
        "{}",
        per.why
    );
    assert!(per.why.contains("déjà versés"));
    // Plafond atteint : plus de rappel
    f.valuations.push(val(3, "2026-11-15", Some(15_000_00)));
    assert!(!ids_of(&f).contains(&"per:2026".to_string()));
    // Le moteur PER juge le versement inintéressant : pas de rappel non plus
    f.valuations.pop();
    f.per_worth = Some(false);
    assert!(!ids_of(&f).contains(&"per:2026".to_string()));
    f.per_worth = Some(true);
    assert!(ids_of(&f).contains(&"per:2026".to_string()));
}

#[test]
fn echeances_urssaf_tva_et_decouvert() {
    use crate::finance::forecast::Overdraft;
    use crate::freelance::{Activity, Invoice, Regime};
    let mut f = F::new();
    f.today = d("2026-11-25");
    f.activities.push(Activity {
        id: 7,
        person_id: 1,
        name: "Conseil".into(),
        regime: Regime::MicroBnc,
        artisan: false,
        liberatoire: false,
        vat_liable: false,
        quarterly: false,
        started_on: Some(d("2024-01-01")),
        rate_override: None,
        expense_rate: None,
        archived: false,
    });
    // Octobre : 3 000 € encaissés, à déclarer avant le 30 novembre ; 2025 au-delà du seuil de TVA
    f.invoices.push(Invoice {
        id: 1,
        activity_id: 7,
        number: "1".into(),
        issued_on: Some(d("2026-10-01")),
        amount_ht_cents: 3_000_00,
        paid_on: Some(d("2026-10-10")),
        ..Default::default()
    });
    f.invoices.push(Invoice {
        id: 2,
        activity_id: 7,
        number: "2".into(),
        issued_on: Some(d("2025-03-01")),
        amount_ht_cents: 39_000_00,
        paid_on: Some(d("2025-03-10")),
        ..Default::default()
    });
    f.overdrafts.push(Overdraft {
        account_id: 2,
        account_name: "Compte joint".into(),
        date: d("2026-12-08"),
        lowest_cents: -320_00,
        lowest_date: d("2026-12-10"),
        top_up_cents: 350_00,
        cause: Some("LOYER".into()),
    });
    let r = f.run();
    let u = r
        .gaps
        .iter()
        .find(|g| g.id == "urssaf:7:2026-10-31")
        .expect("déclaration URSSAF");
    assert_eq!(u.area, Area::Echeances);
    assert!(u.title.contains("avant le 30/11"), "{}", u.title);
    assert_eq!(u.due, Some(d("2026-11-30")));
    assert!(r.gaps.iter().any(|g| g.id == "vat:7:2026"));
    let o = r
        .gaps
        .iter()
        .find(|g| g.id == "overdraft:2:2026-12-08")
        .expect("découvert prévu");
    assert!(o.why.contains("LOYER"));
    assert_eq!(o.due, Some(d("2026-12-08")));
    for g in &r.gaps {
        if g.id.starts_with("urssaf:") || g.id.starts_with("vat:") || g.id.starts_with("overdraft:")
        {
            assert!(crate::reminders::notifiable(g), "{}", g.id);
        }
    }
    // Plus de 10 jours avant la date limite : pas encore de rappel URSSAF
    f.today = d("2026-11-10");
    assert!(!ids_of(&f).iter().any(|i| i.starts_with("urssaf:")));
}

#[test]
fn bilan_du_mois_les_dix_premiers_jours() {
    let mut f = F::new();
    f.accounts.push(acc(3, AccountKind::CompteCourant));
    let mut cov = OpsCoverage {
        first: Some(d("2026-10-02")),
        last: Some(d("2026-11-28")),
        ..Default::default()
    };
    cov.months.insert("2026-10".into());
    cov.months.insert("2026-11".into());
    f.ops.insert(3, cov);
    f.today = d("2026-12-01");
    let r = f.run();
    let g = r
        .gaps
        .iter()
        .find(|g| g.id == "recap:2026-11")
        .expect("bilan de novembre");
    assert_eq!(g.area, Area::Echeances);
    assert_eq!(g.title, "Ton bilan de novembre est prêt");
    assert_eq!(g.due, Some(d("2026-12-10")));
    assert_eq!(
        crate::reminders::family(g),
        Some(crate::reminders::Family::Bilan)
    );
    // Après le 10, ou une fois lu, il disparaît.
    f.today = d("2026-12-11");
    assert!(!ids_of(&f).iter().any(|i| i.starts_with("recap:")));
    f.today = d("2026-12-05");
    f.dismissed.insert("recap:2026-11".into());
    assert!(!ids_of(&f).iter().any(|i| i.starts_with("recap:")));
    // Rien en octobre : pas de bilan à annoncer le 1er novembre.
    f.ops.get_mut(&3).unwrap().months.remove("2026-10");
    f.today = d("2026-11-01");
    assert!(!ids_of(&f).iter().any(|i| i.starts_with("recap:")));
    // Une valeur saisie à la main pendant le mois suffit.
    f.valuations.push(val(3, "2026-10-15", None));
    assert!(ids_of(&f).contains(&"recap:2026-10".to_string()));
}
