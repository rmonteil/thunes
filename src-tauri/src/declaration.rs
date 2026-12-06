//! Guide de la déclaration de revenus (Revenus et impôt › Mon impôt) : rassemble
//! ce que Thunes sait de l'année (bulletins, factures, PER, loyers, dividendes,
//! cryptos, comptes, opérations, foyer) et le passe au moteur
//! `thunes_core::salary::declaration`. Les cases cochées (« c'est fait ») sont
//! gardées par année dans le réglage `declaration_checks`, sans migration.

use std::collections::{BTreeSet, HashMap};

use chrono::{Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::finance::categorize::{Categorizer, OpCategory};
use thunes_core::finance::profile::{ExpenseKind, IncomeKind};
use thunes_core::freelance::Regime;
use thunes_core::life_insurance::Union;
use thunes_core::model::{AccountKind, Cents};
use thunes_core::people::{Relation, Scope};
use thunes_core::realestate::Usage;
use thunes_core::salary::declaration::{
    self as decl, Child, CryptoYear, Declarant, ForeignAccount, Guide, Inputs, Micro, Rental, Spent,
};
use thunes_core::securities::TxKind;
use thunes_core::{Result, Store};

use crate::AppState;

const CHECKS_KEY: &str = "declaration_checks";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Checks {
    year: i32,
    done: BTreeSet<String>,
}

fn checks(s: &Store) -> Result<Checks> {
    Ok(s.get_setting(CHECKS_KEY)?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

/// Libellé bancaire lisible : sans « PRLV », « CARTE », dates ni numéros,
/// en minuscules avec majuscules initiales (« Restos du Coeur »).
fn short(label: &str) -> String {
    const NOISE: &[&str] = &[
        "PRLV",
        "PRELEVEMENT",
        "PRELEV",
        "CARTE",
        "CB",
        "VIR",
        "VIREMENT",
        "SEPA",
        "INST",
        "DON",
        "DE",
        "EUROPEEN",
        "FACTURE",
    ];
    const SMALL: &[&str] = &[
        "du", "de", "des", "la", "le", "les", "et", "sans", "pour", "aux", "au",
    ];
    let words: Vec<String> = label
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphabetic()) && !w.chars().any(|c| c.is_ascii_digit()))
        .skip_while(|w| NOISE.contains(&w.to_uppercase().as_str()))
        .take(4)
        .enumerate()
        .map(|(i, w)| {
            let l = w.to_lowercase();
            if i > 0 && SMALL.contains(&l.as_str()) {
                l
            } else if w.len() <= 4 && w.chars().all(|c| c.is_uppercase()) && i > 0 {
                w.to_owned()
            } else {
                let mut c = l.chars();
                c.next()
                    .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
            }
        })
        .collect();
    words.join(" ")
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn add(spent: &mut Spent, label: &str, amount: Cents) {
    spent.total_cents += amount;
    spent.count += 1;
    let l = short(label);
    if spent.labels.len() < 3 && !spent.labels.contains(&l) {
        spent.labels.push(l);
    }
}

pub(crate) fn inputs_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Inputs> {
    let year = decl::guide_year(today);
    let end = NaiveDate::from_ymd_opt(year, 12, 31).unwrap_or(today);
    let at = end.min(today);
    let ht = crate::salary::household_tax(s, scope, today)?;
    let people = s.list_persons()?;
    let profile = s.finance_profile()?;
    let accounts = s.list_accounts()?;
    let weights = s.owner_shares(scope)?;
    let w = |id: i64| weights.get(&id).copied().unwrap_or(0.0);
    let in_year = |d: NaiveDate| d.year() == year;

    // Plafonds et versements PER de l'année déclarée.
    let ind = crate::finance::indicators_for(s, scope, at)?;
    let slips = s.list_payslips()?;
    let activities = s.list_activities()?;
    let invoices = s.list_invoices()?;
    let retirement = s.retirement_records()?;
    let prefix = format!("{year}-");
    let declarants: Vec<Declarant> = ht
        .adults
        .iter()
        .filter_map(|id| people.iter().find(|p| p.id == *id))
        .map(|p| {
            let mine: Vec<_> = slips
                .iter()
                .filter(|x| x.person_id == p.id && x.month.starts_with(&prefix))
                .collect();
            let months: BTreeSet<&str> = mine.iter().map(|x| x.month.as_str()).collect();
            let taxable: Cents = mine.iter().filter_map(|x| x.net_taxable_cents).sum();
            let per = ind.ceilings.per.iter().find(|c| c.person_id == Some(p.id));
            let acts: Vec<_> = activities
                .iter()
                .filter(|a| a.person_id == p.id && !a.archived)
                .collect();
            let micro = acts
                .iter()
                .filter(|a| a.regime.is_micro())
                .map(|a| Micro {
                    activity: a.name.clone(),
                    regime: a.regime,
                    liberatoire: a.liberatoire,
                    ca_cents: invoices
                        .iter()
                        .filter(|i| i.activity_id == a.id && i.paid_on.is_some_and(in_year))
                        .map(|i| i.amount_ht_cents)
                        .sum(),
                })
                .collect();
            let pension = retirement
                .get(&p.id)
                .is_some_and(|r| r.status == thunes_core::retirement::Status::Retraite)
                || profile
                    .incomes
                    .iter()
                    .any(|l| l.kind == IncomeKind::Pension && l.person_id == Some(p.id));
            Declarant {
                person_id: p.id,
                name: p.name.clone(),
                salaries_cents: (taxable > 0).then_some(taxable),
                payslip_months: months.len() as u32,
                pension,
                per_paid_cents: per.map_or(0, |c| c.paid_this_year_cents),
                per_ceiling_cents: per.map(|c| c.ceiling_cents),
                // 70 ans jugés sur l'année des versements, pas à la date du jour.
                per_too_old: p.birth_date.is_some_and(|b| b.year() + 70 < year),
                per_turns_70: p.birth_date.is_some_and(|b| b.year() + 70 == year),
                birth_date: p.birth_date,
                micro,
                real_regime: acts.iter().any(|a| a.regime == Regime::Reel),
            }
        })
        .collect();

    // Enfants : à charge (comptés dans les parts) s'ils ont moins de 21 ans et vivent au foyer.
    let children: Vec<Child> = people
        .iter()
        .filter(|p| p.relation == Relation::Enfant && !p.archived && p.death_date.is_none())
        .map(|p| Child {
            person_id: p.id,
            name: p.name.clone(),
            birth_date: p.birth_date,
            counted: p.in_household
                && p.age_at(NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(today))
                    .is_none_or(|a| a < 21),
            in_household: p.in_household,
        })
        .collect();
    let has_partner = people.iter().any(|p| {
        p.relation == Relation::Conjoint && p.in_household && p.death_date.is_none() && !p.archived
    });
    let concubins = has_partner && s.couple_union()? == Some(Union::Concubin);
    let single_parent = ht.estimate.as_ref().is_some_and(|e| e.single_parent);

    // Opérations de l'année, sur les comptes du périmètre.
    let ops: Vec<_> = s
        .operations_since(NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(today))?
        .into_iter()
        .filter(|o| in_year(o.date))
        .collect();
    let cats = Categorizer::new(&profile.category_rules).categorize(&ops);
    let (mut donations, mut home_help, mut childcare, mut alimony) = (
        Spent::default(),
        Spent::default(),
        Spent::default(),
        Spent::default(),
    );
    let (mut alimony_received, mut union_dues) = (Spent::default(), Spent::default());
    let mut aid = 0;
    let mut home_help_advance = false;
    let mut foreign_interest = 0;
    let foreign_ids: BTreeSet<i64> = accounts
        .iter()
        .filter(|a| decl::is_foreign_bank(&a.institution, &a.name))
        .map(|a| a.id)
        .collect();
    let mut active_ids: BTreeSet<i64> = BTreeSet::new();
    for (o, c) in ops.iter().zip(&cats) {
        active_ids.insert(o.account_id);
        if w(o.account_id) <= 0.0 || *c == OpCategory::Interne || *c == OpCategory::Epargne {
            continue;
        }
        let label = o.full_label();
        if o.amount_cents > 0 {
            let amount = (o.amount_cents as f64 * w(o.account_id)).round() as Cents;
            if decl::is_alimony(&label) {
                add(&mut alimony_received, &label, amount);
            } else if foreign_ids.contains(&o.account_id)
                && thunes_core::finance::categorize::normalize(&label).contains("INTERET")
            {
                foreign_interest += amount;
            }
            continue;
        }
        let amount = (-o.amount_cents as f64 * w(o.account_id)).round() as Cents;
        if decl::is_union_dues(&label) {
            add(&mut union_dues, &label, amount);
            continue;
        }
        if decl::is_alimony(&label) {
            add(&mut alimony, &label, amount);
        } else if decl::is_childcare(&label) {
            add(&mut childcare, &label, amount);
        } else if decl::is_home_help(&label) {
            home_help_advance |=
                thunes_core::finance::categorize::normalize(&label).contains("AVANCE IMMEDIATE");
            add(&mut home_help, &label, amount);
        } else if *c == OpCategory::Depense(ExpenseKind::Dons) {
            if decl::is_aid_charity(&label) {
                aid += amount;
            }
            add(&mut donations, &label, amount);
        }
    }

    // Loyers de l'année (mêmes chiffres que Revenus du patrimoine) et intérêts d'emprunt des biens loués.
    let passive = crate::passive::report_for(s, scope, today)?;
    let rents_cents = passive
        .years
        .iter()
        .find(|y| y.year == year)
        .map_or(0, |y| y.split.rents_cents);
    let rents_from_budget = passive.rents.source == thunes_core::passive::Source::Budget;
    let rentals: Vec<Rental> = s
        .list_properties()?
        .iter()
        .filter(|p| p.usage == Usage::Locatif && w(p.account_id) > 0.0)
        .map(|p| {
            let rows: Vec<_> = p
                .loans
                .iter()
                .flat_map(|l| l.schedule())
                .filter(|r| in_year(r.date))
                .collect();
            let k = w(p.account_id);
            Rental {
                name: accounts
                    .iter()
                    .find(|a| a.id == p.account_id)
                    .map_or_else(String::new, |a| a.name.clone()),
                interest_cents: (rows.iter().map(|r| r.interest_cents).sum::<Cents>() as f64 * k)
                    .round() as Cents,
                insurance_cents: (rows.iter().map(|r| r.insurance_cents).sum::<Cents>() as f64 * k)
                    .round() as Cents,
            }
        })
        .collect();

    // Dividendes et coupons bruts sur compte-titres (le PEA n'a rien à déclarer).
    let kind_of: HashMap<i64, (AccountKind, bool)> = accounts
        .iter()
        .map(|a| {
            (
                a.id,
                (a.kind, decl::is_foreign_bank(&a.institution, &a.name)),
            )
        })
        .collect();
    let (mut div_fr, mut div_foreign, mut foreign_sales) = (0, 0, 0);
    for t in s.list_sec_txs(None)?.iter().filter(|t| in_year(t.date)) {
        let Some((kind, foreign)) = kind_of.get(&t.account_id) else {
            continue;
        };
        if *kind != AccountKind::Cto || w(t.account_id) <= 0.0 {
            continue;
        }
        if t.kind == TxKind::Vente {
            if *foreign {
                foreign_sales += 1;
            }
            continue;
        }
        if t.kind != TxKind::Dividende {
            continue;
        }
        let gross = (t.gross_cents.unwrap_or(t.net_cents + t.tax_cents) as f64 * w(t.account_id))
            .round() as Cents;
        if *foreign {
            div_foreign += gross
        } else {
            div_fr += gross
        }
    }

    // Cryptos : plus-values de l'année et plateformes étrangères (3916-bis).
    let (crypto, mut platforms) = match crate::crypto::compute(s) {
        Ok((report, _)) => (
            report
                .years
                .iter()
                .find(|y| y.year == year)
                .map(|y| CryptoYear {
                    gain_cents: y.box_3an_cents,
                    loss_cents: y.box_3bn_cents,
                    cessions: y.cessions.len(),
                    exempt: y.exempt,
                }),
            report
                .platforms
                .iter()
                .filter(|p| decl::is_foreign_crypto(p))
                .map(|p| title_case(p))
                .collect::<Vec<_>>(),
        ),
        Err(_) => (None, vec![]),
    };
    let live = |a: &&thunes_core::model::Account| !a.archived && w(a.id) > 0.0;
    for a in accounts
        .iter()
        .filter(live)
        .filter(|a| a.kind == AccountKind::Crypto)
    {
        let name = if a.institution.is_empty() {
            &a.name
        } else {
            &a.institution
        };
        if decl::is_foreign_crypto(name) && !platforms.iter().any(|p| p.eq_ignore_ascii_case(name))
        {
            platforms.push(name.clone());
        }
    }
    // Comptes fermés dans l'année : ils se déclarent aussi.
    let declared = |a: &&thunes_core::model::Account| {
        (!a.archived || active_ids.contains(&a.id)) && w(a.id) > 0.0
    };
    let foreign_accounts = accounts
        .iter()
        .filter(declared)
        .filter(|a| {
            !matches!(
                a.kind,
                AccountKind::Crypto | AccountKind::Immobilier | AccountKind::Credit
            )
        })
        // Un compte en devise est presque toujours tenu à l'étranger (Wise, Revolut…) :
        // en cas de doute, le déclarer ne coûte rien.
        .filter(|a| {
            decl::is_foreign_bank(&a.institution, &a.name) || decl::is_foreign_currency(&a.currency)
        })
        .map(|a| ForeignAccount {
            account_id: Some(a.id),
            name: a.name.clone(),
            institution: a.institution.clone(),
        })
        .collect();
    let holds = |kinds: &[AccountKind]| {
        accounts
            .iter()
            .filter(live)
            .any(|a| kinds.contains(&a.kind))
    };

    Ok(Inputs {
        year,
        today: Some(today),
        estimate: ht.estimate,
        declarants,
        children,
        concubins,
        single_parent,
        rents_cents,
        rents_from_budget,
        rentals,
        dividends_fr_cents: div_fr,
        dividends_foreign_cents: div_foreign,
        crypto,
        foreign_accounts,
        crypto_platforms: platforms,
        donations,
        aid_donations_cents: aid,
        home_help,
        home_help_advance,
        childcare,
        alimony,
        alimony_received,
        union_dues,
        foreign_interest_cents: foreign_interest,
        foreign_sales,
        holds_livrets: holds(&[
            AccountKind::LivretA,
            AccountKind::Ldds,
            AccountKind::Lep,
            AccountKind::LivretJeune,
        ]),
        holds_pea: holds(&[AccountKind::Pea, AccountKind::PeaPme]),
        holds_life_insurance: holds(&[AccountKind::AssuranceVie]),
    })
}

pub(crate) fn guide_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Guide> {
    let mut g = decl::guide(&inputs_for(s, scope, today)?);
    let c = checks(s)?;
    if c.year == g.year {
        for i in &mut g.items {
            i.done = c.done.contains(&i.id);
        }
    }
    Ok(g)
}

#[tauri::command]
pub fn declaration_guide(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Guide> {
    state.with_store(|s| guide_for(s, &scope.unwrap_or_default(), Local::now().date_naive()))
}

/// Coche ou décoche une case du guide (« c'est fait ») pour l'année du guide.
#[tauri::command]
pub fn declaration_check(state: State<'_, AppState>, id: String, done: bool) -> Result<()> {
    let year = decl::guide_year(Local::now().date_naive());
    state.with_store(|s| {
        let mut c = checks(s)?;
        if c.year != year {
            c = Checks {
                year,
                done: BTreeSet::new(),
            };
        }
        if done {
            c.done.insert(id.clone());
        } else {
            c.done.remove(&id);
        }
        s.set_setting(CHECKS_KEY, &serde_json::to_string(&c).unwrap_or_default())
    })
}
