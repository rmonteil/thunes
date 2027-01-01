//! Income tax return guide (Revenus et impôt › Mon impôt): gathers
//! what Thunes knows about the year (payslips, invoices, PER, rent, dividends,
//! crypto, accounts, transactions, household) and passes it to the
//! `thunes_core::salary::declaration` engine. Ticked boxes (« c'est fait », "done") are
//! kept per year in the `declaration_checks` setting, without migration.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::finance::categorize::{Categorizer, OpCategory};
use thunes_core::finance::profile::IncomeKind;
use thunes_core::freelance::Regime;
use thunes_core::life_insurance::Union;
use thunes_core::model::{AccountKind, Cents};
use thunes_core::people::{Relation, Scope};
use thunes_core::realestate::Usage;
use thunes_core::salary::declaration::{
    self as decl, Bucket, Child, Correction, CryptoYear, Declarant, ForeignAccount, Guide, Inputs,
    Micro, OpRef, Rental, Spent,
};
use thunes_core::securities::TxKind;
use thunes_core::{Result, Store};

use crate::AppState;

const CHECKS_KEY: &str = "declaration_checks";
/// Transactions corrected in the guide: id → chosen box (`null` = counted
/// nowhere). Without migration; a deleted transaction leaves an inert entry.
const OPS_KEY: &str = "declaration_ops";

type OpChoices = BTreeMap<i64, Option<Bucket>>;

fn op_choices(s: &Store) -> Result<OpChoices> {
    Ok(s.get_setting(OPS_KEY)?
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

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

/// Readable bank label: without « PRLV », « CARTE », dates or numbers,
/// in lowercase with initial capitals (« Restos du Coeur »).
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

fn add(spent: &mut Spent, label: &str, amount: Cents, op: OpRef) {
    spent.total_cents += amount;
    spent.count += 1;
    spent.ops.push(op);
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

    // PER ceilings and contributions for the declared year.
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
                    revenue_cents: invoices
                        .iter()
                        .filter(|i| i.activity_id == a.id && i.paid_on.is_some_and(in_year))
                        .map(|i| i.amount_ht_cents)
                        .sum(),
                })
                .collect();
            let pension = retirement
                .get(&p.id)
                .is_some_and(|r| r.status == thunes_core::retirement::Status::Retired)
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
                // Age 70 assessed on the year of the contributions, not on today's date.
                per_too_old: p.birth_date.is_some_and(|b| b.year() + 70 < year),
                per_turns_70: p.birth_date.is_some_and(|b| b.year() + 70 == year),
                birth_date: p.birth_date,
                micro,
                real_regime: acts.iter().any(|a| a.regime == Regime::Real),
            }
        })
        .collect();

    // Children: dependent (counted in the tax shares) if under 21 and living in the household.
    let children: Vec<Child> = people
        .iter()
        .filter(|p| p.relation == Relation::Child && !p.archived && p.death_date.is_none())
        .map(|p| Child {
            person_id: p.id,
            name: p.name.clone(),
            birth_date: p.birth_date,
            counted: p.in_household
                && thunes_core::salary::counted_child(p.birth_date, year),
            in_household: p.in_household,
        })
        .collect();
    let answer = |a: &thunes_core::model::Account| profile.accounts.get(&a.id).and_then(|m| m.held_abroad);
    let abroad = |a: &thunes_core::model::Account| decl::held_abroad(a, answer(a));
    let crypto_abroad = |a: &thunes_core::model::Account| {
        answer(a).unwrap_or_else(|| {
            decl::is_foreign_crypto(if a.institution.is_empty() {
                &a.name
            } else {
                &a.institution
            })
        })
    };
    let has_partner = people.iter().any(|p| {
        p.relation == Relation::Spouse && p.in_household && p.death_date.is_none() && !p.archived
    });
    let cohabiting = has_partner && s.couple_union()? == Some(Union::Cohabiting);
    let single_parent = ht.estimate.as_ref().is_some_and(|e| e.single_parent);

    // The year's transactions, on the accounts in the scope.
    let (ids, ops): (Vec<i64>, Vec<_>) = s
        .operations_with_ids_since(NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(today))?
        .into_iter()
        .filter(|(_, o)| in_year(o.date))
        .unzip();
    let cats = Categorizer::new(&profile.category_rules).categorize(&ops);
    let choices = op_choices(s)?;
    let mut spent: HashMap<Bucket, Spent> = HashMap::new();
    let mut corrections: Vec<Correction> = vec![];
    let mut aid = 0;
    let mut home_help_advance = false;
    let mut foreign_interest = 0;
    let foreign_ids: BTreeSet<i64> = accounts
        .iter()
        .filter(|a| abroad(a))
        .map(|a| a.id)
        .collect();
    let mut active_ids: BTreeSet<i64> = BTreeSet::new();
    for ((o, c), &id) in ops.iter().zip(&cats).zip(&ids) {
        active_ids.insert(o.account_id);
        if w(o.account_id) <= 0.0 {
            continue;
        }
        let label = o.full_label();
        let amount = (o.amount_cents.abs() as f64 * w(o.account_id)).round() as Cents;
        let detected = decl::detect(&label, o.amount_cents, c);
        let op = |by_user| OpRef {
            id,
            date: o.date,
            label: label.clone(),
            amount_cents: amount,
            by_user,
        };
        let bucket = match choices.get(&id) {
            Some(chosen) => {
                // A split transaction is shown only once.
                if corrections.last().is_none_or(|x| x.op.id != id) {
                    corrections.push(Correction {
                        op: op(chosen.is_some()),
                        detected,
                        chosen: *chosen,
                    });
                }
                // An expense box doesn't take a credit, nor the reverse.
                chosen.filter(|b| b.is_income() == (o.amount_cents > 0))
            }
            None => detected,
        };
        if o.amount_cents > 0
            && bucket.is_none()
            && *c != OpCategory::Internal
            && *c != OpCategory::Savings
            && foreign_ids.contains(&o.account_id)
            && thunes_core::finance::categorize::normalize(&label).contains("INTERET")
        {
            foreign_interest += amount;
        }
        let Some(b) = bucket else {
            continue;
        };
        match b {
            Bucket::HomeHelp => {
                home_help_advance |= thunes_core::finance::categorize::normalize(&label)
                    .contains("AVANCE IMMEDIATE");
            }
            Bucket::Donations if decl::is_aid_charity(&label) => aid += amount,
            _ => {}
        }
        let by_user = choices.contains_key(&id);
        add(spent.entry(b).or_default(), &label, amount, op(by_user));
    }
    let mut take = |b: Bucket| spent.remove(&b).unwrap_or_default();
    let (donations, home_help, childcare) = (
        take(Bucket::Donations),
        take(Bucket::HomeHelp),
        take(Bucket::Childcare),
    );
    let (alimony, alimony_received, union_dues) = (
        take(Bucket::AlimonyPaid),
        take(Bucket::AlimonyReceived),
        take(Bucket::UnionDues),
    );

    // The year's rent (same figures as Revenus du patrimoine) and loan interest on rented properties.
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
        .filter(|p| p.usage == Usage::Rental && w(p.account_id) > 0.0)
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

    // Gross dividends and coupons on a securities account (the PEA has nothing to declare).
    let kind_of: HashMap<i64, (AccountKind, bool)> = accounts
        .iter()
        .map(|a| {
            (
                a.id,
                (a.kind, abroad(a)),
            )
        })
        .collect();
    let (mut div_fr, mut div_foreign, mut foreign_sales) = (0, 0, 0);
    let all_sec_txs = s.list_sec_txs(None)?;
    // Gains of the year's sales on foreign securities accounts (weighted average cost).
    let mut foreign_gain_cents: Option<Cents> = Some(0);
    let mut foreign_gain_shared: Vec<String> = vec![];
    for (id, (kind, foreign)) in &kind_of {
        if *kind != AccountKind::Cto || !*foreign || w(*id) <= 0.0 {
            continue;
        }
        let txs: Vec<_> = all_sec_txs.iter().filter(|t| t.account_id == *id).cloned().collect();
        let sold: Vec<_> = thunes_core::securities::realized_gains(&txs)
            .into_iter()
            .filter(|r| in_year(r.date))
            .collect();
        if !sold.is_empty() {
            let others = s.isins_of_other_securities_accounts(*id)?;
            for name in thunes_core::securities::sold_also_elsewhere(&sold, &others) {
                if !foreign_gain_shared.contains(&name) {
                    foreign_gain_shared.push(name);
                }
            }
        }
        for r in sold {
            foreign_gain_cents = match (foreign_gain_cents, r.gain_cents) {
                (Some(acc), Some(g)) => Some(acc + (g as f64 * w(*id)).round() as Cents),
                _ => None,
            };
        }
    }
    for t in all_sec_txs.iter().filter(|t| in_year(t.date)) {
        let Some((kind, foreign)) = kind_of.get(&t.account_id) else {
            continue;
        };
        if *kind != AccountKind::Cto || w(t.account_id) <= 0.0 {
            continue;
        }
        if t.kind == TxKind::Sell {
            if *foreign {
                foreign_sales += 1;
            }
            continue;
        }
        if t.kind != TxKind::Dividend {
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

    // Crypto: the year's capital gains and foreign platforms (3916-bis).
    let (crypto, mut platforms) = match crate::crypto::compute(s) {
        Ok((report, _)) => (
            report
                .years
                .iter()
                .find(|y| y.year == year)
                .map(|y| CryptoYear {
                    gain_cents: y.box_3an_cents,
                    loss_cents: y.box_3bn_cents,
                    disposals: y.cessions.len(),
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
        if crypto_abroad(a) && !platforms.iter().any(|p| p.eq_ignore_ascii_case(name))
        {
            platforms.push(name.clone());
        }
    }
    // Their highest value during the year: the fine doubles above €50,000.
    let foreign_crypto: BTreeSet<i64> = accounts
        .iter()
        .filter(|a| a.kind == AccountKind::Crypto && crypto_abroad(a))
        .map(|a| a.id)
        .collect();
    let crypto_foreign_peak_cents = yearly_peak(
        s.all_valuations()?
            .into_iter()
            .filter(|v| foreign_crypto.contains(&v.account_id)),
        year,
    );
    // Accounts closed during the year: they must be declared too.
    let declared = |a: &&thunes_core::model::Account| {
        (!a.archived || active_ids.contains(&a.id)) && w(a.id) > 0.0
    };
    let foreign_accounts = accounts
        .iter()
        .filter(declared)
        .filter(|a| {
            !matches!(
                a.kind,
                AccountKind::Crypto | AccountKind::RealEstate | AccountKind::Credit
            )
        })
        .filter(|a| abroad(a))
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
        cohabiting: cohabiting,
        single_parent,
        rents_cents,
        rents_from_budget,
        rentals,
        dividends_fr_cents: div_fr,
        dividends_foreign_cents: div_foreign,
        crypto,
        foreign_accounts,
        crypto_platforms: platforms,
        crypto_foreign_peak_cents,
        donations,
        aid_donations_cents: aid,
        home_help,
        home_help_advance,
        childcare,
        alimony,
        alimony_received,
        union_dues,
        foreign_interest_cents: foreign_interest,
        corrections,
        foreign_sales,
        foreign_gain_cents,
        foreign_gain_shared,
        holds_livrets: holds(&[
            AccountKind::LivretA,
            AccountKind::Ldds,
            AccountKind::Lep,
            AccountKind::LivretJeune,
        ]),
        holds_pea: holds(&[AccountKind::Pea, AccountKind::PeaPme]),
        holds_life_insurance: holds(&[AccountKind::LifeInsurance]),
    })
}

/// Highest total of the accounts at any date of the year, from their recorded values.
fn yearly_peak(
    valuations: impl Iterator<Item = thunes_core::model::Valuation>,
    year: i32,
) -> Option<Cents> {
    let mut by_date: Vec<_> = valuations.filter(|v| v.date.year() <= year).collect();
    by_date.sort_by_key(|v| v.date);
    let mut latest: HashMap<i64, Cents> = HashMap::new();
    let mut before = None;
    let mut peak = None;
    for day in by_date.chunk_by(|a, b| a.date == b.date) {
        for v in day {
            latest.insert(v.account_id, v.value_cents);
        }
        let total: Cents = latest.values().sum();
        if day[0].date.year() < year {
            before = Some(total);
        } else {
            peak = peak.max(Some(total));
        }
    }
    peak.max(before)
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

#[tauri::command(async)]
pub fn declaration_guide(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Guide> {
    state.with_reader(|s| guide_for(s, &scope.unwrap_or_default(), Local::now().date_naive()))
}

/// Corrects a transaction in the guide: `bucket` = identifier of the line where
/// to count it, `"aucune"` to count it nowhere, `null` to go back to
/// what Thunes detects on its own.
#[tauri::command(async)]
pub fn declaration_set_op(
    state: State<'_, AppState>,
    id: i64,
    bucket: Option<String>,
) -> Result<()> {
    state.with_store(|s| set_op(s, id, bucket.as_deref()))
}

fn set_op(s: &Store, id: i64, bucket: Option<&str>) -> Result<()> {
    let choice = match bucket {
        None => None,
        Some("aucune") => Some(None),
        Some(b) => Some(Some(Bucket::from_item_id(b).ok_or_else(|| {
            thunes_core::Error::Invalid(format!("Ligne du guide inconnue : {b}"))
        })?)),
    };
    let mut c = op_choices(s)?;
    match choice {
        None => c.remove(&id),
        Some(v) => c.insert(id, v),
    };
    s.set_setting(OPS_KEY, &serde_json::to_string(&c).unwrap_or_default())
}

/// Ticks or unticks a guide box (« c'est fait », "done") for the guide's year.
#[tauri::command(async)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use thunes_core::model::NewAccount;
    use thunes_core::store::BankOp;
    use thunes_core::vault::VaultPaths;

    fn op(day: u32, label: &str, amount_cents: Cents) -> BankOp {
        BankOp {
            external_id: None,
            date: NaiveDate::from_ymd_opt(2026, 3, day).unwrap(),
            value_date: None,
            label: label.into(),
            counterparty: None,
            amount_cents,
        }
    }

    /// The motorway toll is no longer a union due; a removed or
    /// moved transaction follows your choice, and « Annuler » (undo) hands control back to Thunes.
    #[test]
    fn highest_total_of_the_year() {
        let v = |id, date: &str, value| thunes_core::model::Valuation {
            id: 0,
            account_id: id,
            date: date.parse().unwrap(),
            value_cents: value,
            source: String::new(),
            invested_cents: None,
        };
        let all = [
            v(1, "2025-12-31", 40_000_00),
            v(2, "2026-03-01", 20_000_00),
            v(1, "2026-06-01", 10_000_00),
            v(1, "2027-01-05", 90_000_00),
        ];
        assert_eq!(yearly_peak(all.iter().cloned(), 2026), Some(60_000_00));
        // Nothing recorded in the year: the value carried over.
        assert_eq!(yearly_peak(all.into_iter().take(1), 2026), Some(40_000_00));
        assert_eq!(yearly_peak(std::iter::empty(), 2026), None);
    }

    #[test]
    fn toll_ignored_and_corrections_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        let s = Store::create(&paths, "test1234").unwrap();
        let acc = s
            .create_account(&NewAccount {
                name: "Compte courant".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        s.save_bank_operations(
            acc.id,
            &[
                op(2, "PRLV SEPA AUTOROUTES DU SUD LA", -31_20),
                op(3, "PRLV SEPA CFDT COTISATION", -15_00),
                op(4, "VIR MME DUPONT MENAGE", -60_00),
            ],
        )
        .unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        let scope = Scope::default();
        let inp = inputs_for(&s, &scope, today).unwrap();
        assert_eq!(inp.union_dues.total_cents, 15_00);
        assert_eq!(inp.union_dues.ops.len(), 1);
        let cfdt = inp.union_dues.ops[0].id;
        let housekeeping = s
            .operations_with_ids_since(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())
            .unwrap()
            .into_iter()
            .find(|(_, o)| o.label.contains("MENAGE"))
            .unwrap()
            .0;

        // Removed from the line: counted nowhere, shown in the corrections.
        set_op(&s, cfdt, Some("aucune")).unwrap();
        // Added by hand to household employment.
        set_op(&s, housekeeping, Some("emploi_domicile")).unwrap();
        let inp = inputs_for(&s, &scope, today).unwrap();
        assert_eq!(inp.union_dues.total_cents, 0);
        assert_eq!(inp.home_help.total_cents, 60_00);
        assert!(inp.home_help.ops[0].by_user);
        assert_eq!(inp.corrections.len(), 2);
        let c = inp.corrections.iter().find(|c| c.op.id == cfdt).unwrap();
        assert_eq!((c.detected, c.chosen), (Some(Bucket::UnionDues), None));

        // An expense doesn't go into alimony received (a credit).
        set_op(&s, housekeeping, Some("pension_recue")).unwrap();
        assert_eq!(
            inputs_for(&s, &scope, today)
                .unwrap()
                .alimony_received
                .total_cents,
            0
        );
        assert!(set_op(&s, housekeeping, Some("inconnue")).is_err());

        // Undo: back to what Thunes detects.
        set_op(&s, cfdt, None).unwrap();
        set_op(&s, housekeeping, None).unwrap();
        let inp = inputs_for(&s, &scope, today).unwrap();
        assert_eq!(inp.union_dues.total_cents, 15_00);
        assert_eq!(inp.home_help.total_cents, 0);
        assert!(inp.corrections.is_empty());
    }
}
