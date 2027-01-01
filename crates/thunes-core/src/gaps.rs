//! "What's missing": the inventory of absent, outdated or incomplete data
//! that make a figure approximate, with the place to fill them in.
//! Single source: the Net worth card and the detailed panel
//! read this report; nothing else lists these gaps.
//!
//! Each check counts in the completeness rate according to its weight, even
//! when it is satisfied: we measure the share of what is known.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::deposits;
use crate::finance::profile::{FinanceProfile, IncomeKind};
use crate::freelance::{Activity, Invoice};
use crate::life_insurance::{Contract, Union};
use crate::model::{Account, AccountKind, Link, LinkStatus, Valuation};
use crate::people::{Person, Relation};
use crate::realestate::{Property, Usage};
use crate::salary::{Payslip, TaxNotice};

/// Section of a gap (on-screen grouping).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    #[serde(rename = "securite")]
    Security,
    /// Things to do before a date (PER contribution, tax return, 8 years of a
    /// life insurance…): reminders, outside the completeness rate.
    #[serde(rename = "echeances")]
    Deadlines,
    #[serde(rename = "comptes")]
    Accounts,
    #[serde(rename = "historique")]
    History,
    #[serde(rename = "famille")]
    Family,
    Budget,
    #[serde(rename = "impots")]
    Taxes,
    Transmission,
    #[serde(rename = "immobilier")]
    RealEstate,
    Crypto,
    #[serde(rename = "retraite")]
    Retirement,
}

/// Importance: what skews the big numbers first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// Skews net worth or the budget, or protects the data.
    #[serde(rename = "essentiel")]
    Essential,
    /// Makes a computation approximate (fees, taxation, estate transfer…).
    #[serde(rename = "utile")]
    Useful,
    /// Refines a detail.
    Bonus,
}

impl Weight {
    fn points(self) -> f64 {
        match self {
            Self::Essential => 3.0,
            Self::Useful => 2.0,
            Self::Bonus => 1.0,
        }
    }
}

/// Where to fill in: an account's page (and the field), a person's, a screen…
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixKind {
    Account,
    Person,
    LifeClause,
    View,
    BudgetEditor,
    Import,
    Crypto,
    Backup,
    AddAccount,
    AddProperty,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fix {
    pub label: String,
    pub kind: FixKind,
    /// Account, person or contract concerned.
    pub id: Option<i64>,
    /// Field of the account page: value, invested, fee, opened.
    pub field: Option<String>,
    /// Screen and tab (kind = view, crypto).
    pub view: Option<String>,
    pub tab: Option<String>,
}

impl Fix {
    fn new(kind: FixKind, label: &str) -> Self {
        Self {
            label: label.into(),
            kind,
            id: None,
            field: None,
            view: None,
            tab: None,
        }
    }
    fn account(id: i64, field: &str, label: &str) -> Self {
        Self {
            id: Some(id),
            field: Some(field.into()),
            ..Self::new(FixKind::Account, label)
        }
    }
    fn person(id: i64, label: &str) -> Self {
        Self {
            id: Some(id),
            ..Self::new(FixKind::Person, label)
        }
    }
    fn view(view: &str, tab: Option<&str>, label: &str) -> Self {
        Self {
            view: Some(view.into()),
            tab: tab.map(Into::into),
            ..Self::new(FixKind::View, label)
        }
    }
    /// Page that immediately opens a form (`field`: payslip, tax_notice,
    /// new_person) or a filter (uncategorized).
    fn open(view: &str, tab: &str, what: &str, label: &str) -> Self {
        Self {
            field: Some(what.into()),
            ..Self::view(view, Some(tab), label)
        }
    }
}

/// Items that cannot be ignored: the answer changes entire computations
/// (couple status: joint taxation, inheritance, life insurance).
pub const NOT_DISMISSABLE: &[&str] = &["union"];

#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    /// Stable identifier ("fee:12", "birth:3"…): used to dismiss an item.
    pub id: String,
    pub area: Area,
    pub weight: Weight,
    pub title: String,
    /// What this gap skews, and what to do.
    pub why: String,
    pub fix: Option<Fix>,
    /// Account concerned, for grouping or filtering.
    pub account_id: Option<i64>,
    /// Deadline of a due item ("À faire bientôt" section): sorts the
    /// "Bientôt" section of "À faire" and feeds the "Prochaine
    /// échéance" tile on the Home screen. None for data to fill in.
    pub due: Option<NaiveDate>,
}

impl Gap {
    /// "Ignorer" (dismiss) is offered except for items that change the whole computation.
    pub fn dismissable(&self) -> bool {
        !NOT_DISMISSABLE.contains(&self.id.as_str())
    }
}

// Serialized by hand to expose `dismissable`, computed from the identifier.
impl Serialize for Gap {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = ser.serialize_struct("Gap", 9)?;
        st.serialize_field("id", &self.id)?;
        st.serialize_field("area", &self.area)?;
        st.serialize_field("weight", &self.weight)?;
        st.serialize_field("title", &self.title)?;
        st.serialize_field("why", &self.why)?;
        st.serialize_field("fix", &self.fix)?;
        st.serialize_field("account_id", &self.account_id)?;
        st.serialize_field("due", &self.due)?;
        st.serialize_field("dismissable", &self.dismissable())?;
        st.end()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// Share of checks satisfied (weighted), from 0 to 100.
    pub score: u32,
    /// Number of checks performed.
    pub checks: u32,
    /// Open gaps, most important first.
    pub gaps: Vec<Gap>,
    /// Gaps the user chose to dismiss ("je n'en ai pas"…).
    pub dismissed: Vec<Gap>,
}

/// Known transactions of an account: months present, first and last date.
#[derive(Debug, Clone, Default)]
pub struct OpsCoverage {
    pub months: BTreeSet<String>,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    /// Months marked "sans relevé" (no statement) by the user (no activity that month).
    pub quiet: BTreeSet<String>,
}

/// Months marked "sans relevé", by account (setting `months_without_statement`).
pub type QuietMonths = BTreeMap<i64, BTreeSet<String>>;

/// Single engine for missing statements (À faire and the Opérations alert): the
/// months with no transaction at all between an account's first and last one.
/// Returns (holes to report, holes marked "sans relevé" by the user).
pub fn statement_holes(
    first: NaiveDate,
    last: NaiveDate,
    has_ops: impl Fn(&str) -> bool,
    quiet: Option<&BTreeSet<String>>,
) -> (Vec<String>, Vec<String>) {
    months_between(first, last)
        .into_iter()
        .filter(|m| !has_ops(m))
        .partition(|m| quiet.is_none_or(|q| !q.contains(m)))
}

/// "2021-03": a valid month.
pub fn is_month_key(m: &str) -> bool {
    m.len() == 7
        && m.as_bytes()[4] == b'-'
        && m[..4]
            .parse::<i32>()
            .is_ok_and(|y| (1900..=2200).contains(&y))
        && m[5..].parse::<u32>().is_ok_and(|x| (1..=12).contains(&x))
}

pub struct Inputs<'a> {
    pub today: NaiveDate,
    pub accounts: &'a [Account],
    pub valuations: &'a [Valuation],
    pub profile: &'a FinanceProfile,
    pub links: &'a [Link],
    pub persons: &'a [Person],
    pub me: i64,
    pub union: Option<Union>,
    pub contracts: &'a [Contract],
    pub payslips: &'a [Payslip],
    /// Imported payslips waiting to be checked.
    pub payslips_to_check: usize,
    pub activities: &'a [Activity],
    pub invoices: &'a [Invoice],
    /// Imported invoices waiting to be checked.
    pub invoices_to_check: usize,
    /// Work started and kept as a draft (titles): import, property entry…
    pub drafts: &'a [String],
    pub tax_notice: Option<&'a TaxNotice>,
    /// Verdict of the PER engine (salary::per): is a contribution worthwhile?
    /// None if the tax is unknown (the reminder then stays generic).
    pub per_worth: Option<bool>,
    pub properties: &'a [Property],
    /// Départements whose market prices are downloaded.
    pub market_deps: &'a HashSet<String>,
    pub ops: &'a HashMap<i64, OpsCoverage>,
    /// Share of expenses without a category (last 12 months).
    pub unknown_share: f64,
    pub crypto_txs: usize,
    /// Items to check in the crypto history, by code.
    pub crypto_issues: &'a BTreeMap<String, usize>,
    pub last_backup: Option<NaiveDate>,
    /// Last encrypted file handed to relatives (Famille › Dossier pour mes proches).
    pub dossier_sealed: Option<NaiveDate>,
    pub dismissed: &'a HashSet<String>,
    /// What is entered of each person's mandatory pension.
    pub retirement: &'a BTreeMap<i64, crate::retirement::Record>,
    /// Overdrafts announced by the forecast balance of current accounts (computed at
    /// the real date: replayed at another date, only those still to come count).
    pub overdrafts: &'a [crate::finance::forecast::Overdraft],
    /// Average fees of each account's holdings (`Store::line_fees`).
    pub line_fees: &'a BTreeMap<i64, f64>,
    /// Accounts reconciled every month that are waiting for the next statement or a
    /// check (`Store::reconcile_dues`).
    pub reconcile: &'a [crate::reconcile::ReconcileDue],
    /// Official figures that changed (Livret A rate, PASS, tax scale), not read yet.
    pub rule_changes: &'a [crate::rules::changes::RuleChange],
}

const MONTHS_FR: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// "2024-03" → "mars 2024".
pub fn month_label(m: &str) -> String {
    let mut it = m.split('-');
    match (
        it.next().and_then(|y| y.parse::<i32>().ok()),
        it.next().and_then(|x| x.parse::<usize>().ok()),
    ) {
        (Some(y), Some(mo)) if (1..=12).contains(&mo) => format!("{} {y}", MONTHS_FR[mo - 1]),
        _ => m.to_string(),
    }
}

fn date_label(d: NaiveDate) -> String {
    format!(
        "{} {}",
        d.day(),
        month_label(&format!("{:04}-{:02}", d.year(), d.month()))
    )
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn months_between(a: NaiveDate, b: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut m = a.with_day(1).unwrap_or(a);
    while m <= b {
        out.push(month_key(m));
        m = m
            .checked_add_months(Months::new(1))
            .unwrap_or(b + chrono::Duration::days(1));
    }
    out
}

fn list_months(months: &[String]) -> String {
    let shown: Vec<String> = months.iter().take(6).map(|m| month_label(m)).collect();
    let more = months.len().saturating_sub(6);
    if more > 0 {
        format!(
            "{} et {more} autre{}",
            shown.join(", "),
            if more > 1 { "s" } else { "" }
        )
    } else {
        shown.join(", ")
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n > 1 { many } else { one })
}

/// Invested wrappers: fees and total contributed matter.
fn invested_kind(k: AccountKind) -> bool {
    matches!(
        k,
        AccountKind::Pea
            | AccountKind::PeaPme
            | AccountKind::Cto
            | AccountKind::LifeInsurance
            | AccountKind::Per
            | AccountKind::EmployeeSavings
            | AccountKind::Scpi
    )
}

struct Checker<'a> {
    dismissed: &'a HashSet<String>,
    total: f64,
    ok: f64,
    checks: u32,
    gaps: Vec<Gap>,
    ignored: Vec<Gap>,
}

impl Checker<'_> {
    /// A check: `missing` is `Some(gap)` if something is missing.
    fn check(&mut self, weight: Weight, missing: Option<Gap>) {
        self.checks += 1;
        self.total += weight.points();
        match missing {
            None => self.ok += weight.points(),
            Some(g) if self.dismissed.contains(&g.id) && g.dismissable() => {
                self.ok += weight.points();
                self.ignored.push(g);
            }
            Some(g) => self.gaps.push(g),
        }
    }

    /// A calendar deadline: listed (and reminded) but with no effect on the
    /// completeness rate, which measures what is known, not what is to do.
    fn remind(&mut self, due: Option<Gap>) {
        match due {
            Some(g) if self.dismissed.contains(&g.id) && g.dismissable() => self.ignored.push(g),
            Some(g) => self.gaps.push(g),
            None => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn gap(
    id: String,
    area: Area,
    weight: Weight,
    title: String,
    why: String,
    fix: Option<Fix>,
    account_id: Option<i64>,
) -> Option<Gap> {
    Some(Gap {
        id,
        area,
        weight,
        title,
        why,
        fix,
        account_id,
        due: None,
    })
}

pub fn report(inp: &Inputs) -> Report {
    let today = inp.today;
    let mut c = Checker {
        dismissed: inp.dismissed,
        total: 0.0,
        ok: 0.0,
        checks: 0,
        gaps: vec![],
        ignored: vec![],
    };
    let accounts: Vec<&Account> = inp.accounts.iter().filter(|a| !a.archived).collect();
    let mut vals: HashMap<i64, Vec<&Valuation>> = HashMap::new();
    for v in inp.valuations {
        vals.entry(v.account_id).or_default().push(v);
    }
    for v in vals.values_mut() {
        v.sort_by_key(|v| v.date);
    }
    let property_ids: HashSet<i64> = inp.properties.iter().map(|p| p.account_id).collect();
    let person = |id: i64| inp.persons.iter().find(|p| p.id == id);

    // ------------------------------------------------------------ backup
    {
        let w = Weight::Essential;
        let age = inp.last_backup.map(|d| (today - d).num_days());
        let missing = match age {
            Some(d) if d <= 30 => None,
            Some(d) => gap("backup".into(), Area::Security, w, "Sauvegarde à refaire".into(),
                format!("La dernière date de {d} jours. Une panne de disque ou un mot de passe oublié, et tout ce qui a été saisi depuis est perdu."),
                Some(Fix::new(FixKind::Backup, "Sauvegarder maintenant")), None),
            None => gap("backup".into(), Area::Security, w, "Aucune sauvegarde".into(),
                format!("Tes données n'existent que sur {}. Une copie chiffrée prend deux secondes ; garde-la {}.", crate::system::THIS_DEVICE,
                    if crate::system::OS == crate::system::Os::Android { "dans ton cloud ou sur ton ordinateur" } else { "sur une clé USB ou ton cloud" }),
                Some(Fix::new(FixKind::Backup, "Sauvegarder maintenant")), None),
        };
        c.check(w, missing);
    }

    // ------------------------------------------------------------ connections
    for l in inp.links {
        let label = &l.label;
        let fix = Some(Fix::view(
            "reglages",
            Some("sources"),
            "Ouvrir les connexions",
        ));
        c.check(Weight::Essential, match l.status {
            LinkStatus::Active => None,
            LinkStatus::Expired => gap(format!("link:{}", l.id), Area::Accounts, Weight::Essential, format!("Connexion « {label} » expirée"),
                "La banque demande de renouveler ton accord : les soldes et opérations ne se mettent plus à jour.".into(), fix.clone(), None),
            LinkStatus::Error => gap(format!("link:{}", l.id), Area::Accounts, Weight::Essential, format!("Connexion « {label} » en erreur"),
                format!("La dernière synchronisation a échoué{} : les chiffres de ces comptes peuvent dater.", l.last_error.as_deref().map(|e| format!(" ({e})")).unwrap_or_default()),
                fix.clone(), None),
        });
        if l.status == LinkStatus::Active {
            let last = l
                .last_sync_at
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok());
            c.check(Weight::Useful, match last {
                Some(d) if (today - d).num_days() > 10 => gap(format!("linksync:{}", l.id), Area::Accounts, Weight::Useful,
                    format!("« {label} » non synchronisé depuis {} jours", (today - d).num_days()),
                    "Lance une synchronisation pour remettre les soldes et les opérations à jour.".into(), fix.clone(), None),
                _ => None,
            });
            if let Some(exp) = l
                .expires_at
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok())
            {
                let left = (exp - today).num_days();
                c.check(Weight::Useful, (0..=15).contains(&left).then(|| Gap {
                    id: format!("consent:{}", l.id),
                    area: Area::Accounts,
                    weight: Weight::Useful,
                    title: format!("Accord bancaire « {label} » à renouveler"),
                    why: format!("Il expire le {} : renouvelle-le avant pour ne pas perdre de jours d'opérations.", date_label(exp)),
                    fix: fix.clone(),
                    account_id: None,
                    due: Some(exp),
                }));
            }
        }
    }

    // ------------------------------------------------------------ accounts
    let has = |k: AccountKind| accounts.iter().any(|a| a.kind == k);
    c.check(Weight::Bonus, (!has(AccountKind::CurrentAccount)).then(|| Gap {
        id: "checking".into(),
        area: Area::Accounts,
        weight: Weight::Bonus,
        title: "Aucun compte courant".into(),
        why: "Le compte où arrive ton salaire donne tes vraies dépenses et ton taux d'épargne mesuré.".into(),
        fix: Some(Fix::new(FixKind::AddAccount, "Ajouter un compte")),
        account_id: None,
        due: None,
    }));
    let has_home = inp
        .properties
        .iter()
        .any(|p| p.usage == Usage::MainResidence);
    c.check(Weight::Bonus, (!has_home).then(|| Gap {
        id: "home".into(),
        area: Area::RealEstate,
        weight: Weight::Bonus,
        title: "Ta résidence principale".into(),
        why: "Souvent la plus grosse part du patrimoine, avec son crédit. Locataire ou logé : ignore ce point.".into(),
        fix: Some(Fix::new(FixKind::AddProperty, "Ajouter mon logement")),
        account_id: None,
        due: None,
    }));

    let fees = &inp.profile.accounts;
    for a in &accounts {
        if property_ids.contains(&a.id) {
            continue;
        }
        let id = a.id;
        let name = &a.name;
        let v = vals.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        let synced = a.link_id.is_some();
        let crypto_auto = a.kind == AccountKind::Crypto && (synced || inp.crypto_txs > 0);
        let meta = fees.get(&id).cloned().unwrap_or_default();

        // Value: never entered, or outdated.
        c.check(
            Weight::Essential,
            v.is_empty().then(|| Gap {
                id: format!("value:{id}"),
                area: Area::Accounts,
                weight: Weight::Essential,
                title: format!("Valeur de « {name} » jamais saisie"),
                why: "Ce compte compte pour 0 € dans ton patrimoine.".into(),
                fix: Some(Fix::account(id, "value", "Saisir la valeur")),
                account_id: Some(id),
                due: None,
            }),
        );
        if let Some(last) = v.last().filter(|_| !synced && !crypto_auto) {
            // Contributions entered without a value only give an estimate.
            let known = v.iter().rev().find(|x| x.source != deposits::SOURCE);
            let days = (today - known.map_or(last.date, |k| k.date)).num_days();
            let why = match known {
                None => "Sa valeur est estimée d'après tes versements seulement. Saisis sa valeur d'aujourd'hui (elle est sur ton appli bancaire) : Thunes en déduira aussi les valeurs passées.".to_string(),
                Some(k) => format!("Dernière valeur connue le {}, il y a {} mois : ton patrimoine d'aujourd'hui est approximatif.", date_label(k.date), days / 30),
            };
            c.check(
                Weight::Useful,
                (known.is_none() || days > 92).then(|| Gap {
                    id: format!("stale:{id}"),
                    area: Area::Accounts,
                    weight: Weight::Useful,
                    title: format!("Valeur de « {name} » à mettre à jour"),
                    why,
                    fix: Some(Fix::account(id, "value", "Mettre à jour")),
                    account_id: Some(id),
                    due: None,
                }),
            );
        }

        // Opening date: taxation of life insurance, PEA, PEL.
        let opened_why = match a.kind {
            AccountKind::LifeInsurance => Some(
                "Après 8 ans, les gains retirés profitent d'un abattement de 4 600 € par an (9 200 € en imposition commune), tous contrats réunis.",
            ),
            AccountKind::Pea | AccountKind::PeaPme => Some(
                "Après 5 ans, les retraits ne paient plus que les prélèvements sociaux, sans clôturer le plan.",
            ),
            AccountKind::Pel => Some(
                "Sans elle, Thunes suppose le taux d'un PEL ouvert aujourd'hui et 30 % d'impôt. Les deux dépendent de la date d'ouverture ; après 15 ans, le PEL devient un livret ordinaire, rémunéré au taux de la banque et imposé.",
            ),
            AccountKind::Per => Some(
                "Elle date ton effort d'épargne retraite et sert de point de départ à son historique.",
            ),
            _ => None,
        };
        if let Some(why) = opened_why {
            let w = if a.kind == AccountKind::Per {
                Weight::Bonus
            } else {
                Weight::Useful
            };
            c.check(
                w,
                meta.opened_on.is_none().then(|| Gap {
                    id: format!("opened:{id}"),
                    area: Area::Accounts,
                    weight: w,
                    title: format!("Date d'ouverture de « {name} »"),
                    why: why.into(),
                    fix: Some(Fix::account(id, "opened", "Indiquer la date")),
                    account_id: Some(id),
                    due: None,
                }),
            );
        }

        if invested_kind(a.kind) {
            // Same estimate as Mes comptes and the account page.
            let est = crate::finance::fee::for_account(a, inp.profile, inp.line_fees);
            c.check(Weight::Useful, meta.annual_fee.is_none().then(|| Gap {
                id: format!("fee:{id}"),
                area: Area::Accounts,
                weight: Weight::Useful,
                title: format!("Frais de « {name} »"),
                why: if est.rate > 0.0 {
                    format!("Thunes suppose {} par an ({}) : coût des frais et projections sont approximatifs. Le taux est sur le relevé annuel.", format!("{:.2} %", est.rate * 100.0).replace('.', ","), est.label)
                } else {
                    "Sans eux, le coût des frais et les projections ignorent ce que prélève l'enveloppe. Le taux est sur le relevé annuel.".into()
                },
                fix: Some(Fix::account(id, "fee", "Saisir les frais")),
                account_id: Some(id),
                due: None,
            }));
            // Last known total contributed: the last value may come from the
            // brokerage holdings, without a total contributed, without it being missing.
            if !v.is_empty() {
                let known_invested = v.iter().rev().find_map(|x| x.invested_cents);
                c.check(Weight::Useful, known_invested.is_none().then(|| Gap {
                    id: format!("invested:{id}"),
                    area: Area::Accounts,
                    weight: Weight::Useful,
                    title: format!("Total versé sur « {name} »"),
                    why: "Sans lui, impossible de séparer tes versements de tes gains : plus-value, performance et fiscalité des retraits restent inconnues.".into(),
                    fix: Some(Fix::account(id, "invested", "Saisir le total versé")),
                    account_id: Some(id),
                    due: None,
                }));
            }
            // Total contributed that drops: a single day's contribution entered instead of the cumulative total.
            let invested: Vec<_> = v.iter().map(|x| x.invested_cents).collect();
            c.check(Weight::Essential, deposits::invested_drops(&invested).then(|| Gap {
                id: format!("invested_drop:{id}"),
                area: Area::History,
                weight: Weight::Essential,
                title: format!("Total versé qui baisse sur « {name} »"),
                why: "Le total versé est le cumul de tes versements depuis l'ouverture : il ne baisse qu'après un retrait. Sinon, ce sont sans doute des versements du jour, que Thunes peut additionner en un clic.".into(),
                fix: Some(Fix::account(id, "history", "Vérifier l'historique")),
                account_id: Some(id),
                due: None,
            }));
        }

        // Value history: charts and performance start at the first value.
        if !matches!(a.kind, AccountKind::CurrentAccount | AccountKind::Credit)
            && !crypto_auto
            && let Some(first) = v.first()
        {
            if let Some(opened) = meta.opened_on {
                let late = (first.date - opened).num_days() > 400;
                c.check(Weight::Useful, late.then(|| Gap {
                        id: format!("history:{id}"),
                        area: Area::History,
                        weight: Weight::Useful,
                        title: format!("Historique de « {name} » incomplet"),
                        why: format!(
                            "Ouvert en {}, mais sa valeur n'est connue que depuis {} : courbes et performance démarrent là. Les relevés annuels de l'établissement donnent la valeur au 31 décembre de chaque année.",
                            opened.year(),
                            month_label(&month_key(first.date))
                        ),
                        fix: Some(Fix::account(id, "value", "Ajouter des valeurs passées")),
                        account_id: Some(id),
                        due: None,
                    }));
            } else if !synced {
                let single = v.len() == 1 && (today - first.date).num_days() > 30;
                c.check(Weight::Bonus, single.then(|| Gap {
                        id: format!("history:{id}"),
                        area: Area::History,
                        weight: Weight::Bonus,
                        title: format!("Une seule valeur connue pour « {name} »"),
                        why: "Ajoute quelques valeurs passées (relevés annuels) pour voir son évolution et sa performance.".into(),
                        fix: Some(Fix::account(id, "value", "Ajouter des valeurs passées")),
                        account_id: Some(id),
                        due: None,
                    }));
            }
        }

        // Current-account transactions: real budget, measured savings rate.
        if a.kind == AccountKind::CurrentAccount {
            let cov = inp.ops.get(&id);
            let import_fix = if synced {
                Fix::view("reglages", Some("sources"), "Récupérer l'historique")
            } else {
                Fix::new(FixKind::Import, "Importer des relevés")
            };
            c.check(Weight::Useful, cov.is_none_or(|c| c.months.is_empty()).then(|| Gap {
                id: format!("ops:{id}"),
                area: Area::History,
                weight: Weight::Useful,
                title: format!("Aucune opération sur « {name} »"),
                why: "Tes dépenses réelles, leur classement et ton taux d'épargne mesuré viennent des opérations. Un relevé PDF ou CSV de ta banque suffit.".into(),
                fix: Some(import_fix.clone()),
                account_id: Some(id),
                due: None,
            }));
            if let Some(cov) = cov.filter(|c| !c.months.is_empty())
                && let (Some(first), Some(last)) = (cov.first, cov.last)
            {
                let (holes, _) =
                    statement_holes(first, last, |m| cov.months.contains(m), Some(&cov.quiet));
                c.check(Weight::Useful, (!holes.is_empty()).then(|| Gap {
                        id: format!("holes:{id}"),
                        area: Area::History,
                        weight: Weight::Useful,
                        title: format!("{} sur « {name} »", plural(holes.len(), "mois sans opération", "mois sans opération")),
                        why: format!("Manque : {}. Ces trous faussent les moyennes de dépenses ; il s'agit souvent d'un relevé oublié. Aucun mouvement ces mois-là ? Note-les « sans relevé ».", list_months(&holes)),
                        fix: Some(import_fix.clone()),
                        account_id: Some(id),
                        due: None,
                    }));
                if !synced {
                    let days = (today - last).num_days();
                    c.check(Weight::Useful, (days > 45).then(|| Gap {
                            id: format!("recent:{id}"),
                            area: Area::History,
                            weight: Weight::Useful,
                            title: format!("Relevés récents de « {name} »"),
                            why: format!("Les opérations s'arrêtent le {} : importe les relevés suivants pour suivre le budget des derniers mois.", date_label(last)),
                            fix: Some(import_fix.clone()),
                            account_id: Some(id),
                            due: None,
                        }));
                }
                let known = months_between(first, today).len();
                c.check(Weight::Bonus, (known < 12).then(|| Gap {
                        id: format!("depth:{id}"),
                        area: Area::History,
                        weight: Weight::Bonus,
                        title: format!("Moins d'un an d'opérations sur « {name} »"),
                        why: format!("Opérations connues depuis {} : 12 mois lissent les dépenses de l'année (impôts, vacances, assurances).", month_label(&month_key(first))),
                        fix: Some(import_fix),
                        account_id: Some(id),
                        due: None,
                    }));
            }
        }
    }

    // ------------------------------------------------------------ family
    let alive: Vec<&Person> = inp
        .persons
        .iter()
        .filter(|p| !p.archived && p.alive_at(today))
        .collect();
    if let Some(me) = person(inp.me) {
        c.check(Weight::Essential, me.birth_date.is_none().then(|| Gap {
            id: "birth:me".into(),
            area: Area::Family,
            weight: Weight::Essential,
            title: "Ta date de naissance".into(),
            why: "Elle fixe l'horizon des projections et de la retraite, la comparaison avec les ménages de ton âge et la fiscalité de l'assurance vie (70 ans).".into(),
            fix: Some(Fix::person(me.id, "Compléter ma fiche")),
            account_id: None,
            due: None,
        }));
    }
    for p in alive.iter().filter(|p| p.id != inp.me) {
        let (w, why) = match p.relation {
            Relation::Spouse => (
                Weight::Useful,
                "Elle sert à la succession, à l'assurance vie et aux projections du couple.",
            ),
            Relation::Child | Relation::Grandchild => (
                Weight::Useful,
                "Elle dit s'il est à charge (parts fiscales) et s'il peut recevoir un don d'argent exonéré (18 ans).",
            ),
            Relation::Parent => (
                Weight::Bonus,
                "L'âge d'un usufruitier fixe la valeur de la nue-propriété (barème fiscal).",
            ),
            _ if p.in_household => (
                Weight::Bonus,
                "Elle affine la transmission et les projections.",
            ),
            _ => continue,
        };
        c.check(
            w,
            p.birth_date.is_none().then(|| Gap {
                id: format!("birth:{}", p.id),
                area: Area::Family,
                weight: w,
                title: format!("Date de naissance de {}", p.name),
                why: why.into(),
                fix: Some(Fix::person(p.id, "Compléter sa fiche")),
                account_id: None,
                due: None,
            }),
        );
    }
    let spouse = alive
        .iter()
        .find(|p| p.relation == Relation::Spouse && p.in_household);
    if let Some(sp) = spouse {
        c.check(Weight::Essential, inp.union.is_none().then(|| Gap {
            id: "union".into(),
            area: Area::Family,
            weight: Weight::Essential,
            title: format!("Ton statut avec {} : marié, pacsé, concubin ?", sp.name),
            why: "Impôt commun ou non, droits de succession, exonération de l'assurance vie : tout en dépend. En attendant, Thunes calcule comme si vous étiez mariés ; en concubinage, ton conjoint n'hériterait de rien sans testament.".into(),
            fix: Some(Fix::person(sp.id, "Préciser le statut")),
            account_id: None,
            due: None,
        }));
    }
    c.check(Weight::Bonus, (alive.len() <= 1).then(|| Gap {
        id: "family".into(),
        area: Area::Family,
        weight: Weight::Bonus,
        title: "Ton foyer : conjoint, enfants ?".into(),
        why: "Parts fiscales, transmission et compte commun en dépendent. Si tu vis seul, ignore ce point.".into(),
        fix: Some(Fix::open("famille", "foyer", "new_person", "Ajouter une personne")),
        account_id: None,
        due: None,
    }));

    // ------------------------------------------------------------ retirement
    // Working adults of the household (me, spouse): the pension weighs on FIRE and the projections.
    for p in alive
        .iter()
        .filter(|p| p.in_household && matches!(p.relation, Relation::Me | Relation::Spouse))
    {
        let Some(age) = p.age_at(today) else { continue };
        if !(25..67).contains(&age) {
            continue;
        }
        let rec = inp.retirement.get(&p.id);
        let known = rec.is_some_and(|r| {
            r.quarters.is_some()
                || !r.incomes.is_empty()
                || !r.official.is_empty()
                || r.status == crate::retirement::Status::Retired
        });
        let who = if p.id == inp.me {
            "Ta retraite".to_string()
        } else {
            format!("La retraite de {}", p.name)
        };
        c.check(Weight::Useful, (!known).then(|| Gap {
            id: format!("retirement:{}", p.id),
            area: Area::Retirement,
            weight: Weight::Useful,
            title: format!("{who} : relevé de carrière"),
            why: "Trimestres et points acquis : sans eux, la pension est estimée à partir des bulletins de paie seulement, et l'indépendance financière ou les projections en dépendent. Le relevé se télécharge en 2 minutes sur info-retraite.fr.".into(),
            fix: Some(Fix::open("objectifs", "retraite", "retirement_import", "Importer mon relevé")),
            account_id: None,
            due: None,
        }));
    }

    // ------------------------------------------------------------ budget and income
    let profile = inp.profile;
    let has_ops = inp.ops.values().any(|c| !c.months.is_empty());
    c.check(Weight::Essential, profile.incomes.is_empty().then(|| Gap {
        id: "incomes".into(),
        area: Area::Budget,
        weight: Weight::Essential,
        title: "Tes revenus".into(),
        why: "Salaire, primes, pensions… Sans eux, pas de taux d'épargne, de taux d'endettement ni d'estimation d'impôt.".into(),
        fix: Some(Fix::new(FixKind::BudgetEditor, "Ouvrir mon budget")),
        account_id: None,
        due: None,
    }));
    if !has_ops {
        c.check(Weight::Useful, profile.expenses.is_empty().then(|| Gap {
            id: "expenses".into(),
            area: Area::Budget,
            weight: Weight::Useful,
            title: "Tes grandes dépenses".into(),
            why: "Loyer, crédit, courses… Sans dépenses ni opérations importées, l'épargne de précaution et l'indépendance financière sont calculées à l'aveugle.".into(),
            fix: Some(Fix::new(FixKind::BudgetEditor, "Ouvrir mon budget")),
            account_id: None,
            due: None,
        }));
    } else {
        c.check(Weight::Useful, (inp.unknown_share > 0.15).then(|| Gap {
            id: "uncategorized".into(),
            area: Area::Budget,
            weight: Weight::Useful,
            title: format!("{} % de tes dépenses sans catégorie", (inp.unknown_share * 100.0).round()),
            why: "Le détail des dépenses et les comparaisons au budget en sont faussés. Une règle par libellé fréquent règle aussi les mois à venir.".into(),
            fix: Some(Fix::open("budget", "operations", "uncategorized", "Classer mes opérations")),
            account_id: None,
            due: None,
        }));
    }

    // Imported payslips, check started but not finished: they don't count yet.
    if inp.payslips_to_check > 0 {
        let n = inp.payslips_to_check;
        c.check(Weight::Useful, gap(
            "slipqueue".into(), Area::Budget, Weight::Useful,
            format!("{} à vérifier", plural(n, "bulletin importé", "bulletins importés")),
            "Ils sont gardés là où tu t'es arrêté, mais ne comptent dans ton salaire, ton budget et ton plafond PER qu'une fois validés.".into(),
            Some(Fix::open("revenus", "salaire", "payslip_queue", "Reprendre la vérification")), None));
    }

    // Imported payslips saved directly: optional details (health insurance,
    // employer cost) to fill in later. Never blocking.
    let incomplete: Vec<&Payslip> = inp
        .payslips
        .iter()
        .filter(|p| p.source != "saisie" && !p.missing_details().is_empty())
        .collect();
    if !incomplete.is_empty() {
        let n = incomplete.len();
        let mut fields: Vec<&str> = incomplete
            .iter()
            .flat_map(|p| p.missing_details())
            .collect();
        fields.sort();
        fields.dedup();
        c.check(Weight::Bonus, gap(
            "slipdetails".into(), Area::Budget, Weight::Bonus,
            format!("Compléter {}", plural(n, "bulletin importé", "bulletins importés")),
            format!(
                "Il manque {} (facultatif). Utile pour suivre ce que te coûte ta mutuelle et ce que tu coûtes vraiment à ton employeur. Sans ligne de mutuelle sur ton bulletin (dispense), ignore ce point.",
                crate::salary::join_fr(&fields)
            ),
            Some(Fix::open("revenus", "salaire", "payslip_details", "Compléter les bulletins")), None));
    }

    // Work started (bulk import, property entry, clause…): nothing is lost,
    // but nothing counts until it is finished.
    if !inp.drafts.is_empty() {
        let n = inp.drafts.len();
        let shown: Vec<&str> = inp.drafts.iter().take(3).map(String::as_str).collect();
        let more = if n > 3 {
            format!(" et {} autre(s)", n - 3)
        } else {
            String::new()
        };
        c.check(Weight::Useful, gap(
            "drafts".into(), Area::History, Weight::Useful,
            format!("{} à reprendre", plural(n, "travail commencé", "travaux commencés")),
            format!("{}{more}. Tout est gardé là où tu t'es arrêté, mais rien ne compte tant que ce n'est pas terminé.", shown.join(" · ")),
            Some(Fix::open("accueil", "", "pending", "Voir ce qui reste à reprendre")), None));
    }

    // Payslips: salary declared in the budget without a payslip, or missing months.
    let mut slips: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    for s in inp.payslips {
        slips
            .entry(s.person_id)
            .or_default()
            .insert(s.month.clone());
    }
    let salaried: BTreeSet<i64> = profile
        .incomes
        .iter()
        .filter(|l| l.kind == IncomeKind::Salary)
        .filter_map(|l| l.person_id.or(Some(inp.me)))
        .collect();
    let with_slips: BTreeSet<i64> = slips.keys().copied().collect();
    for pid in salaried.union(&with_slips) {
        let Some(p) = person(*pid).filter(|p| !p.archived) else {
            continue;
        };
        let who = if p.id == inp.me {
            "tes bulletins de paie".to_string()
        } else {
            format!("les bulletins de paie de {}", p.name)
        };
        match slips.get(pid) {
            None => c.check(Weight::Bonus, gap(
                format!("payslips:{pid}"), Area::Budget, Weight::Bonus,
                format!("Ajouter {who}"),
                "Un PDF par mois suffit : évolution du salaire face à l'inflation, plafond PER et impôt calculés au plus juste. Indépendant ou retraité : ignore ce point.".into(),
                Some(Fix::open("revenus", "salaire", "payslip", "Ajouter un bulletin")), None)),
            Some(months) => {
                let first = months.iter().next().cloned().unwrap_or_default();
                let last = months.iter().next_back().cloned().unwrap_or_default();
                let window_start = month_key(today.checked_sub_months(Months::new(24)).unwrap_or(today));
                let parse = |m: &str| NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d").ok();
                if let (Some(f), Some(l)) = (parse(first.max(window_start).as_str()), parse(&last)) {
                    let holes: Vec<String> = months_between(f, l).into_iter().filter(|m| !months.contains(m)).collect();
                    c.check(Weight::Bonus, (!holes.is_empty()).then(|| Gap {
                        id: format!("slipholes:{pid}"),
                        area: Area::Budget,
                        weight: Weight::Bonus,
                        title: format!("{} ({})", plural(holes.len(), "bulletin manquant", "bulletins manquants"), p.name),
                        why: format!("Manque : {}. Les moyennes sur 12 mois et le salaire reporté au budget en tiennent compte.", list_months(&holes)),
                        fix: Some(Fix::open("revenus", "salaire", "payslip", "Ajouter les bulletins")),
                        account_id: None,
                        due: None,
                    }));
                    let behind = months_between(l, today).len() as i64 - 1;
                    c.check(Weight::Bonus, (behind > 2).then(|| Gap {
                        id: format!("sliprecent:{pid}:{last}"),
                        area: Area::Budget,
                        weight: Weight::Bonus,
                        title: format!("Derniers bulletins de {}", p.name),
                        why: format!("Le dernier date de {} : ajoute les suivants pour garder le salaire du budget à jour. Changement de situation : ignore ce point.", month_label(&last)),
                        fix: Some(Fix::open("revenus", "salaire", "payslip", "Ajouter les bulletins")),
                        account_id: None,
                        due: None,
                    }));
                }
            }
        }
    }

    // Freelance invoices: to check, absent, without payment received or no longer up to date.
    if inp.invoices_to_check > 0 {
        let n = inp.invoices_to_check;
        c.check(Weight::Useful, gap(
            "invoicequeue".into(), Area::Budget, Weight::Useful,
            format!("{} à vérifier", plural(n, "facture importée", "factures importées")),
            "Elles sont gardées là où tu t'es arrêté, mais ne comptent dans ton chiffre d'affaires, ton budget et ton impôt qu'une fois validées.".into(),
            Some(Fix::open("revenus", "factures", "invoice_queue", "Reprendre la vérification")), None));
    }
    let with_activity: BTreeSet<i64> = inp.activities.iter().map(|a| a.person_id).collect();
    let freelancers: BTreeSet<i64> = profile
        .incomes
        .iter()
        .filter(|l| l.kind == IncomeKind::SelfEmployed && !l.from_invoices)
        .filter_map(|l| l.person_id.or(Some(inp.me)))
        .collect();
    for pid in freelancers.difference(&with_activity) {
        let Some(p) = person(*pid).filter(|p| !p.archived) else {
            continue;
        };
        let who = if p.id == inp.me {
            "tes factures d'indépendant".to_string()
        } else {
            format!("les factures d'indépendant de {}", p.name)
        };
        c.check(Weight::Bonus, gap(
            format!("invoices:{pid}"), Area::Budget, Weight::Bonus,
            format!("Suivre {who}"),
            "Ton revenu d'indépendant est saisi à la main. Avec tes factures, Thunes calcule ce qui part à l'URSSAF, ce qu'il te reste, ton impôt et ton plafond PER, et te prévient avant les seuils de TVA et de la micro-entreprise.".into(),
            Some(Fix::open("revenus", "factures", "invoice", "Ajouter mes factures")), None));
    }
    for a in inp.activities.iter().filter(|a| !a.ended(today)) {
        let mine: Vec<&Invoice> = inp
            .invoices
            .iter()
            .filter(|i| i.activity_id == a.id)
            .collect();
        let unpaid_old = mine
            .iter()
            .filter(|i| {
                i.paid_on.is_none()
                    && i.due().is_some_and(|d| {
                        d.checked_add_days(chrono::Days::new(60))
                            .is_some_and(|x| x < today)
                    })
            })
            .count();
        c.check(Weight::Useful, (unpaid_old > 0).then(|| Gap {
            id: format!("invoiceunpaid:{}:{unpaid_old}", a.id),
            area: Area::Budget,
            weight: Weight::Useful,
            title: format!("{} sans date d'encaissement ({})", plural(unpaid_old, "facture", "factures"), a.name.trim()),
            why: "Échues depuis plus de deux mois. Si tu as été payé, indique la date : sans elle, la facture ne compte ni dans ton chiffre d'affaires, ni dans ton budget, ni dans ta déclaration URSSAF.".into(),
            fix: Some(Fix::open("revenus", "factures", "invoices_unpaid", "Voir les factures")),
            account_id: None,
            due: None,
        }));
        let last = mine.iter().filter_map(|i| i.issued_on).max();
        if let Some(l) = last {
            let behind = months_between(l, today).len() as i64 - 1;
            c.check(Weight::Bonus, (behind > 3).then(|| Gap {
                id: format!("invoicerecent:{}:{}", a.id, month_key(l)),
                area: Area::Budget,
                weight: Weight::Bonus,
                title: format!("Dernières factures ({})", a.name.trim()),
                why: format!("La dernière date de {} : ajoute les suivantes pour garder ton revenu à jour. Activité arrêtée : archive-la.", month_label(&month_key(l))),
                fix: Some(Fix::open("revenus", "factures", "invoice", "Ajouter une facture")),
                account_id: None,
                due: None,
            }));
        }
    }

    // ------------------------------------------------------------ taxes
    let earns = !profile.incomes.is_empty() || !inp.payslips.is_empty() || !inp.invoices.is_empty();
    if earns {
        let notice = inp.tax_notice.filter(|n| !n.is_empty());
        let expected = if today.month() >= 9 {
            today.year() - 1
        } else {
            today.year() - 2
        };
        let missing = match notice {
            None => gap("tax_notice".into(), Area::Taxes, Weight::Useful, "Ton avis d'impôt".into(),
                "Revenu imposable, parts et plafond PER : avec eux, ta tranche d'imposition est exacte au lieu d'être estimée. Elle sert au calcul du PER et à la fiscalité des retraits. Dépose le PDF de l'avis : Thunes le lit et vérifie son code 2D-Doc.".into(),
                Some(Fix::open("revenus", "impot", "tax_notice", "Ajouter mon avis")), None),
            Some(n) if n.year.is_some_and(|y| y < expected) => gap(format!("tax_notice_old:{expected}"), Area::Taxes, Weight::Useful,
                "Avis d'impôt à mettre à jour".into(),
                format!("Celui saisi porte sur les revenus {} ; l'avis sur les revenus {expected} est disponible dans ton espace impots.gouv.fr.", n.year.unwrap_or_default()),
                Some(Fix::open("revenus", "impot", "tax_notice", "Mettre à jour l'avis")), None),
            Some(_) => None,
        };
        c.check(Weight::Useful, missing);
    }

    // ------------------------------------------------------------ estate transfer
    for ct in inp.contracts {
        let Some(a) = accounts.iter().find(|a| a.id == ct.account_id) else {
            continue;
        };
        let id = a.id;
        let fix = Some(Fix {
            id: Some(id),
            ..Fix::new(FixKind::LifeClause, "Ouvrir la clause")
        });
        c.check(Weight::Useful, ct.beneficiaries.is_empty().then(|| Gap {
            id: format!("clause:{id}"),
            area: Area::Transmission,
            weight: Weight::Useful,
            title: format!("Clause bénéficiaire de « {} »", a.name),
            why: "Sans elle, Thunes ne peut pas dire qui touchera ce contrat ni estimer les droits au décès. Elle figure dans ton contrat ou ton espace client.".into(),
            fix: fix.clone(),
            account_id: Some(id),
            due: None,
        }));
        if a.kind == AccountKind::LifeInsurance && !ct.beneficiaries.is_empty() {
            let insured_70 = [Some(ct.insured_id), ct.co_insured_id]
                .into_iter()
                .flatten()
                .filter_map(person)
                .any(|p| p.age_at(today).is_some_and(|x| x >= 70));
            if insured_70 {
                c.check(Weight::Useful, ct.premiums_after_70_cents.is_none().then(|| Gap {
                    id: format!("after70:{id}"),
                    area: Area::Transmission,
                    weight: Weight::Useful,
                    title: format!("Versements après 70 ans sur « {} »", a.name),
                    why: "Ils suivent une autre fiscalité au décès (abattement global de 30 500 €) : Thunes les estime à partir des versements cumulés. Ton assureur peut te donner le montant.".into(),
                    fix: fix.clone(),
                    account_id: Some(id),
                    due: None,
                }));
            }
        }
        if let Some(d) = ct.reviewed_on {
            let years = (today - d).num_days() / 365;
            c.check(Weight::Bonus, (years >= 5).then(|| Gap {
                id: format!("review:{id}"),
                area: Area::Transmission,
                weight: Weight::Bonus,
                title: format!("Clause de « {} » relue il y a {years} ans", a.name),
                why: "Mariage, naissance, séparation, décès : une clause ancienne peut ne plus correspondre à ta famille.".into(),
                fix,
                account_id: Some(id),
                due: None,
            }));
        }
    }

    // Dossier pour mes proches (file for relatives): as soon as there is a family and accounts to find.
    let has_family = inp
        .persons
        .iter()
        .any(|p| p.id != inp.me && !p.archived && p.death_date.is_none());
    if has_family && !accounts.is_empty() {
        let fix = Some(Fix::view("famille", Some("dossier"), "Préparer le dossier"));
        let missing = match inp.dossier_sealed {
            Some(d) if (today - d).num_days() <= 365 => None,
            Some(d) => gap("dossier".into(), Area::Transmission, Weight::Useful, "Dossier pour tes proches à refaire".into(),
                format!("Le fichier remis à tes proches date du {} : comptes, contrats et contacts ont pu changer.", date_label(d)), fix, None),
            None => gap("dossier".into(), Area::Transmission, Weight::Useful, "Dossier pour tes proches".into(),
                "S'il t'arrivait quelque chose, sauraient-ils où sont tes comptes, tes contrats et qui appeler ? Thunes rassemble tout dans un fichier chiffré à leur confier.".into(), fix, None),
        };
        c.check(Weight::Useful, missing);
    }

    // ------------------------------------------------------------ real estate
    for p in inp.properties {
        let Some(a) = accounts.iter().find(|a| a.id == p.account_id) else {
            continue;
        };
        let id = a.id;
        let has_surface = p.surface_m2.is_some_and(|s| s > 0.0);
        let has_commune = !p.commune_code.is_empty();
        let located = has_surface && has_commune;
        let what = match (has_surface, has_commune) {
            (false, false) => "Surface et commune",
            (false, true) => "Surface",
            _ => "Commune",
        };
        c.check(Weight::Useful, (!located).then(|| Gap {
            id: format!("place:{id}"),
            area: Area::RealEstate,
            weight: Weight::Useful,
            title: format!("{what} de « {} »", a.name),
            why: if has_commune || p.commune_name.is_empty() {
                "Il faut la surface et la commune pour estimer le bien au prix du marché : en attendant, il reste compté à son prix d'achat.".into()
            } else {
                format!("« {} » est écrit à la main : choisis la commune dans la liste pour que Thunes l'estime au prix du marché. En attendant, le bien reste compté à son prix d'achat.", p.commune_name)
            },
            fix: Some(Fix::account(id, "place", "Compléter le bien")),
            account_id: Some(id),
            due: None,
        }));
        if located && let Some(dep) = crate::dvf::department_of(&p.commune_code) {
            c.check(Weight::Useful, (!inp.market_deps.contains(&dep)).then(|| Gap {
                id: format!("market:{dep}"),
                area: Area::RealEstate,
                weight: Weight::Useful,
                title: format!("Prix du marché du département {dep}"),
                why: format!("Ils ne sont pas encore téléchargés : la valeur de « {} » ne suit pas les ventes réelles de son secteur (données publiques DVF).", a.name),
                fix: Some(Fix::account(id, "market", "Ouvrir le bien")),
                account_id: Some(id),
                due: None,
            }));
        }
        for (i, l) in p.loans.iter().enumerate() {
            let end = l
                .start_date
                .checked_add_months(Months::new(l.months))
                .unwrap_or(l.start_date);
            if end <= today {
                continue;
            }
            let label = if l.label.trim().is_empty() {
                format!("prêt de « {} »", a.name)
            } else {
                format!("prêt « {} »", l.label)
            };
            c.check(Weight::Useful, l.insurance.is_none().then(|| Gap {
                id: format!("loanins:{id}:{i}"),
                area: Area::RealEstate,
                weight: Weight::Useful,
                title: format!("Assurance du {label}"),
                why: "Le coût réel du crédit, la mensualité totale et la couverture en cas de décès en dépendent. Le taux est sur l'offre de prêt.".into(),
                fix: Some(Fix::account(id, "loan", "Compléter le prêt")),
                account_id: Some(id),
                due: None,
            }));
            c.check(Weight::Bonus, l.bank_schedule.is_empty().then(|| Gap {
                id: format!("loantable:{id}:{i}"),
                area: Area::RealEstate,
                weight: Weight::Bonus,
                title: format!("Tableau d'amortissement du {label}"),
                why: "Importé depuis la banque, il donne le capital restant dû exact au lieu d'un calcul théorique.".into(),
                fix: Some(Fix::account(id, "loan", "Importer le tableau")),
                account_id: Some(id),
                due: None,
            }));
        }
    }

    // ------------------------------------------------------------ crypto
    if has(AccountKind::Crypto) {
        c.check(Weight::Useful, (inp.crypto_txs == 0).then(|| Gap {
            id: "crypto_history".into(),
            area: Area::Crypto,
            weight: Weight::Useful,
            title: "Historique des opérations crypto".into(),
            why: "Sans les achats passés, pas de prix de revient : plus-values imposables (formulaire 2086) et performance sont impossibles à calculer. Un export CSV de chaque plateforme suffit.".into(),
            fix: Some(Fix { tab: Some("historique".into()), ..Fix::new(FixKind::Crypto, "Ouvrir mes cryptos") }),
            account_id: None,
            due: None,
        }));
    }
    if inp.crypto_txs > 0 {
        let mut parts = vec![];
        for (code, one, many) in [
            (
                "missing_history",
                "plateforme à l'historique incomplet",
                "plateformes à l'historique incomplet",
            ),
            (
                "unmatched_out",
                "envoi sans destination connue",
                "envois sans destination connue",
            ),
            (
                "unmatched_in",
                "réception sans origine connue",
                "réceptions sans origine connue",
            ),
            ("missing_price", "cours manquant", "cours manquants"),
        ] {
            if let Some(n) = inp.crypto_issues.get(code).filter(|n| **n > 0) {
                parts.push(plural(*n, one, many));
            }
        }
        let n: usize = [
            "missing_history",
            "unmatched_out",
            "unmatched_in",
            "missing_price",
        ]
        .iter()
        .filter_map(|k| inp.crypto_issues.get(*k))
        .sum();
        c.check(
            Weight::Useful,
            (n > 0).then(|| Gap {
                id: format!("crypto_issues:{n}"),
                area: Area::Crypto,
                weight: Weight::Useful,
                title: format!(
                    "{} dans l'historique crypto",
                    plural(n, "point à vérifier", "points à vérifier")
                ),
                why: format!(
                    "{} : les plus-values déclarées pourraient être fausses.",
                    parts.join(", ")
                ),
                fix: Some(Fix {
                    tab: Some("historique".into()),
                    ..Fix::new(FixKind::Crypto, "Vérifier")
                }),
                account_id: None,
                due: None,
            }),
        );
    }

    // ------------------------------------------------------------ deadlines
    // Things to do before a date. They don't enter the completeness
    // rate; the identifier carries the year (or the account) so that a dismissed
    // item comes back the following year. These are also Thunes's reminders
    // (see `crate::reminders`).
    let year = today.year();
    let ymd = |m: u32, d: u32| NaiveDate::from_ymd_opt(year, m, d).unwrap_or(today);
    let between = |from: NaiveDate, to: NaiveDate| (from..=to).contains(&today);

    // PER contribution: deductible from the year's income if made before December
    // 31, within the ceiling minus what has already been contributed. No
    // reminder when the PER engine deems the contribution not worthwhile.
    if has(AccountKind::Per) && inp.per_worth != Some(false) {
        let paid: i64 = accounts
            .iter()
            .filter(|a| a.kind == AccountKind::Per)
            .map(|a| {
                let points: Vec<(NaiveDate, i64)> = vals
                    .get(&a.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|v| Some((v.date, v.invested_cents?)))
                    .collect();
                let opened = fees
                    .get(&a.id)
                    .and_then(|m| m.opened_on)
                    .is_some_and(|o| o.year() == year);
                deposits::paid_in_year(&points, year, opened)
            })
            .sum();
        let room = inp
            .tax_notice
            .and_then(|n| n.per_room_cents)
            .filter(|c| *c > 0);
        let left_room = room.map(|r| (r - paid).max(0));
        let left = (ymd(12, 31) - today).num_days();
        let already = if paid > 0 {
            format!(" ({} déjà versés cette année)", crate::salary::euros(paid))
        } else {
            String::new()
        };
        c.remind((between(ymd(11, 1), ymd(12, 31)) && left_room != Some(0)).then(|| Gap {
            id: format!("per:{year}"),
            area: Area::Deadlines,
            weight: Weight::Useful,
            title: format!("Versement PER : avant le 31 décembre ({})", plural(left as usize + 1, "jour", "jours")),
            why: match left_room {
                Some(r) => format!(
                    "Ce que tu verses d'ici le 31 décembre se déduit de tes revenus {year} : selon ton avis d'impôt, il te reste {}{already}. Prévois quelques jours : l'assureur doit l'encaisser avant la fin de l'année.",
                    crate::salary::euros(r)
                ),
                None => format!(
                    "Ce que tu verses d'ici le 31 décembre se déduit de tes revenus {year}, dans la limite de ton plafond (il est sur ton avis d'impôt), moins ce que tu as déjà versé{already}. Prévois quelques jours : l'assureur doit l'encaisser avant la fin de l'année."
                ),
            },
            fix: Some(Fix::view("revenus", Some("impot"), "Voir mon plafond")),
            account_id: None,
            due: Some(ymd(12, 31)),
        }));
    }

    // Report for the past month: flagged in the first days of the following month, if
    // there were transactions or values entered that month. The identifier
    // carries the month: opening the report (or "C'est fait") clears it.
    {
        let last = crate::recap::default_month(today);
        let key = crate::recap::month_key(last);
        let end = crate::recap::last_day(last);
        let active = inp.ops.values().any(|c| c.months.contains(&key))
            || inp
                .valuations
                .iter()
                .any(|v| v.date >= last && v.date <= end);
        c.remind((today.day() <= crate::recap::NOTICE_DAYS && active).then(|| Gap {
            id: format!("recap:{key}"),
            area: Area::Deadlines,
            weight: Weight::Useful,
            title: format!("Ton bilan {} est prêt", crate::recap::of_month(last)),
            why: "Ce qui a bougé le mois dernier : patrimoine, dépenses, revenus et épargne, comparés au mois d'avant et à ton budget, avec les dépenses inhabituelles.".into(),
            fix: Some(Fix::view("budget", Some("bilan"), "Lire le bilan du mois")),
            account_id: None,
            due: Some(today.with_day(crate::recap::NOTICE_DAYS).unwrap_or(today)),
        }));
    }

    // Official figures that changed (Livret A rate, PASS, tax scale): shown
    // until marked as read (« Compris »), at most `rules::changes::KEEP_DAYS`.
    for ch in inp.rule_changes {
        c.remind(Some(Gap {
            id: ch.id(),
            area: Area::Deadlines,
            weight: Weight::Useful,
            title: ch.title.clone(),
            why: ch.why.clone(),
            fix: Some(Fix::view(
                &ch.view,
                ch.tab.as_deref(),
                "Voir ce que ça change",
            )),
            account_id: None,
            due: ch.applies_on.filter(|d| *d >= today),
        }));
    }

    // Bank reconciliation: only for accounts the user already
    // reconciles (one validated month). The next month is reminded once
    // over (statements arrive in the first days), before the 15th of the
    // month after; a validated month that has changed is flagged.
    for r in inp.reconcile {
        if let Some(next) = &r.next {
            let end = crate::reconcile::month_start(next)
                .map(crate::reconcile::last_day)
                .unwrap_or(today);
            let more = if r.late > 0 {
                format!(" (et {})", plural(r.late, "autre mois", "autres mois"))
            } else {
                String::new()
            };
            c.remind(Some(Gap {
                id: format!("rappro:{}:{next}", r.account_id),
                area: Area::Deadlines,
                weight: Weight::Useful,
                title: format!("Rapprocher {} de {}{more}", month_label(next), r.account_name),
                why: "Compare le solde de ton relevé à celui de Thunes et coche les opérations : tu repères une opération oubliée, en double ou un prélèvement que tu ne connais pas.".into(),
                fix: Some(Fix::account(r.account_id, &format!("reconcile:{next}"), "Rapprocher")),
                account_id: Some(r.account_id),
                due: Some((end + chrono::Duration::days(15)).max(today)),
            }));
        }
        for m in &r.to_review {
            c.remind(Some(Gap {
                id: format!("rapprorev:{}:{m}", r.account_id),
                area: Area::Accounts,
                weight: Weight::Useful,
                title: format!("{} : le mois de {} rapproché a changé", r.account_name, month_label(m)),
                why: "Une opération est arrivée ou a disparu dans un mois déjà validé : vérifie-le avec ton relevé, puis valide-le à nouveau.".into(),
                fix: Some(Fix::account(r.account_id, &format!("reconcile:{m}"), "Vérifier le mois")),
                account_id: Some(r.account_id),
                due: None,
            }));
        }
    }

    // URSSAF declarations of micro-entrepreneurs: within the 10 days before the
    // deadline of a closed period, even without revenue (mandatory, F23257). The identifier
    // carries the end of the period: a dismissed item comes back at the next period.
    let live: Vec<Activity> = inp
        .activities
        .iter()
        .filter(|a| a.followed(today))
        .cloned()
        .collect();
    for a in &live {
        let mine: Vec<&Invoice> = inp
            .invoices
            .iter()
            .filter(|i| i.activity_id == a.id)
            .collect();
        for d in crate::freelance::declarations(a, &mine, today)
            .iter()
            .filter(|d| !d.running)
        {
            let days = (d.deadline - today).num_days();
            c.remind((0..=10).contains(&days).then(|| Gap {
                id: format!("urssaf:{}:{}", a.id, d.to),
                area: Area::Deadlines,
                weight: Weight::Useful,
                title: if d.revenue_cents > 0 {
                    format!(
                        "Déclarer {} à l'URSSAF avant le {} (≈ {} prélevés)",
                        crate::salary::euros(d.revenue_cents),
                        d.deadline.format("%d/%m"),
                        crate::salary::euros(d.due_cents)
                    )
                } else {
                    format!(
                        "Faire ta déclaration URSSAF avant le {}, même à 0 €",
                        d.deadline.format("%d/%m")
                    )
                },
                why: format!(
                    "{} : chiffre d'affaires encaissé en {}, à déclarer sur autoentrepreneur.urssaf.fr même s'il est nul. Un oubli coûte une pénalité par déclaration manquante, et l'URSSAF retient d'office un chiffre d'affaires estimé.",
                    a.name.trim(),
                    d.label
                ),
                fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
                account_id: None,
                due: Some(d.deadline),
            }));
        }
    }
    // First steps of a new activity (also an activity resumed after a break):
    // CFE return, ACRE request, versement libératoire option.
    for a in inp.activities.iter().filter(|a| !a.ended(today)) {
        let Some(start) = a.started_on.filter(|s| *s <= today) else {
            continue;
        };
        let name = a.name.trim();
        let cfe = crate::freelance::cfe_return_deadline(start);
        c.remind((start.year() == today.year()).then(|| Gap {
            id: format!("cfe:{}:{}", a.id, start.year()),
            area: Area::Deadlines,
            weight: Weight::Essential,
            title: format!("Envoyer ta déclaration de CFE (1447-C-SD) avant le {}", cfe.format("%d/%m/%Y")),
            why: format!(
                "{name} : la première année d'activité est exonérée de cotisation foncière des entreprises, à condition d'envoyer la déclaration initiale 1447-C-SD à ton service des impôts des entreprises avant le 31 décembre. L'année suivante, la base est réduite de moitié. Vaut aussi pour une activité reprise après un arrêt."
            ),
            fix: None,
            account_id: None,
            due: Some(cfe),
        }));
        if !a.regime.is_micro() {
            continue;
        }
        let acre = crate::freelance::acre_request_deadline(start);
        c.remind((!a.acre && a.rate_override.is_none() && today <= acre).then(|| Gap {
            id: format!("acre:{}", a.id),
            area: Area::Deadlines,
            weight: Weight::Useful,
            title: format!("Demander l'ACRE avant le {}, si tu y as droit", acre.format("%d/%m/%Y")),
            why: format!(
                "{name} : l'ACRE réduit tes cotisations de {} jusqu'à la fin du 3e trimestre civil qui suit ton début d'activité. Elle n'est plus automatique : demande-la à l'URSSAF dans les 60 jours. Elle est réservée à certains créateurs (demandeur d'emploi indemnisé ou inscrit depuis 6 mois, RSA, moins de 26 ans, quartier prioritaire…), sans l'avoir eue dans les 3 dernières années. Accordée : coche « ACRE » dans ton activité.",
                if crate::freelance::acre_factor(start) < 0.6 { "50 %" } else { "25 %" }
            ),
            fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
            account_id: None,
            due: Some(acre),
        }));
        let vl = crate::freelance::liberatoire_option_deadline(start);
        c.remind((!a.liberatoire && today <= vl).then(|| Gap {
            id: format!("vfl:{}", a.id),
            area: Area::Deadlines,
            weight: Weight::Bonus,
            title: format!("Choisir ou non le versement libératoire avant le {}", vl.format("%d/%m/%Y")),
            why: format!(
                "{name} : à la création, l'option se prend avant la fin du 3e mois qui suit. Ton impôt est alors payé avec tes cotisations (1 à 2,2 % du chiffre d'affaires). Intéressant si ta tranche d'imposition est d'au moins 11 %, et seulement si le revenu fiscal de référence de ton foyer d'il y a deux ans reste sous le plafond."
            ),
            fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
            account_id: None,
            due: Some(vl),
        }));
    }
    // Versement libératoire no longer possible: household RFR above the cap.
    if let Some(n) = inp.tax_notice
        && let (Some(y), Some(rfr), Some(parts)) = (n.year, n.rfr_cents, n.parts)
    {
        let year = y + 2;
        if year >= today.year()
            && let Some(cap) = crate::freelance::liberatoire_rfr_cap_per_part(year)
        {
            let limit = (cap as f64 * parts).round() as crate::model::Cents;
            for a in inp
                .activities
                .iter()
                .filter(|a| a.liberatoire && !a.ended(today))
            {
                c.check(Weight::Essential, (rfr > limit).then(|| Gap {
                    id: format!("vflcap:{}:{year}", a.id),
                    area: Area::Taxes,
                    weight: Weight::Essential,
                    title: format!("Versement libératoire : plus possible en {year} ({})", a.name.trim()),
                    why: format!(
                        "Ton revenu fiscal de référence {y} ({}) dépasse le plafond de {} pour {} part{} : l'URSSAF retire l'option pour {year}. Ton revenu d'indépendant sera imposé au barème avec tes autres revenus ; décoche « Versement libératoire » dans ton activité à partir de cette année-là.",
                        crate::salary::euros(rfr),
                        crate::salary::euros(limit),
                        format!("{parts}").replace('.', ","),
                        if parts > 1.0 { "s" } else { "" }
                    ),
                    fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
                    account_id: None,
                    due: None,
                }));
            }
        }
    }
    // VAT now due (threshold exceeded last year, or increased threshold this year).
    if !live.is_empty() {
        let owners: Vec<i64> = live
            .iter()
            .map(|a| a.person_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for al in crate::freelance::report(&live, inp.invoices, &owners, today)
            .alerts
            .iter()
            .filter(|al| al.kind == "tva_due")
        {
            let Some(id) = al.activity_id else { continue };
            c.remind(Some(Gap {
                id: format!("vat:{id}:{year}"),
                area: Area::Deadlines,
                weight: Weight::Essential,
                title: al.title.clone(),
                why: al.text.clone(),
                fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
                account_id: None,
                due: None,
            }));
        }
    }

    // Overdraft expected on a current account within 30 days.
    for o in inp
        .overdrafts
        .iter()
        .filter(|o| o.date >= today && (o.date - today).num_days() <= 30)
    {
        let before = o.date.pred_opt().unwrap_or(o.date);
        c.remind(Some(Gap {
            // By month: the expected day moves with each new transaction, and
            // « C'est fait » must hold when it does.
            id: format!("overdraft:{}:{}", o.account_id, o.date.format("%Y-%m")),
            area: Area::Deadlines,
            weight: Weight::Essential,
            title: format!("Découvert prévu le {} sur « {} »", date_label(o.date), o.account_name),
            why: format!(
                "D'après {}, le solde descendrait jusqu'à {} le {}{}. Un virement de {} avant le {} l'éviterait.{}",
                if o.habits { "tes opérations régulières et tes dépenses habituelles" } else { "les opérations prévues" },
                crate::salary::euros(o.lowest_cents),
                date_label(o.lowest_date),
                o.cause.as_deref().map(|c| format!(" (après « {c} »)")).unwrap_or_default(),
                crate::salary::euros(o.top_up_cents),
                date_label(before),
                o.note.as_deref().map(|n| format!(" {n}")).unwrap_or_default()
            ),
            // The account sheet shows the forecast and holds the alert's setting.
            fix: Some(if o.note.is_some() {
                Fix::view("budget", Some("commun"), "Compléter le compte commun")
            } else {
                Fix::account(o.account_id, "forecast", "Voir et régler")
            }),
            account_id: Some(o.account_id),
            due: Some(o.date),
        }));
    }

    // Income tax return: opens in April, closes end of May or early June depending on the département.
    let crypto = has(AccountKind::Crypto) || inp.crypto_txs > 0;
    let season = between(ymd(4, 10), ymd(6, 10));
    if crypto {
        c.remind(season.then(|| Gap {
            id: format!("crypto_decl:{year}"),
            area: Area::Deadlines,
            weight: Weight::Useful,
            title: "Déclarer tes cryptos avec tes revenus".into(),
            why: format!(
                "Les ventes de {} contre des euros ou des biens se déclarent sur le formulaire 2086, et chaque compte ouvert sur une plateforme étrangère (Binance, Coinbase…) sur le 3916-bis, même sans vente. Thunes prépare les deux. Date limite : fin mai ou début juin selon ton département.",
                year - 1
            ),
            fix: Some(Fix { tab: Some("impots".into()), ..Fix::new(FixKind::Crypto, "Préparer ma déclaration") }),
            account_id: None,
            due: None,
        }));
    } else if earns {
        c.remind(season.then(|| Gap {
            id: format!("impots_decl:{year}"),
            area: Area::Deadlines,
            weight: Weight::Bonus,
            title: "Déclaration de revenus".into(),
            why: format!(
                "La déclaration des revenus {} est ouverte sur impots.gouv.fr. Date limite : fin mai ou début juin selon ton département. Pense à y reporter tes versements PER.",
                year - 1
            ),
            fix: None,
            account_id: None,
            due: None,
        }));
    }

    // Tax anniversaries: 8 years of a life insurance, 5 years of a PEA.
    for a in &accounts {
        let (label, why_before, why_after) = match a.kind {
            AccountKind::LifeInsurance => (
                "8 ans",
                "À partir de cette date, les gains retirés profitent d'un abattement de 4 600 € par an (9 200 € en imposition commune), tous contrats réunis. Un retrait fait avant n'y a pas droit.",
                "Les gains que tu retires profitent maintenant d'un abattement d'impôt de 4 600 € par an (9 200 € en imposition commune), tous contrats réunis. Les prélèvements sociaux restent dus.",
            ),
            AccountKind::Pea | AccountKind::PeaPme => (
                "5 ans",
                "Avant cette date, un retrait clôture le plan (sauf licenciement, invalidité, retraite anticipée ou création d'entreprise) et ses gains sont imposés à 12,8 % en plus des prélèvements sociaux.",
                "Tu peux maintenant retirer sans clôturer le plan, et les gains ne paient plus que les prélèvements sociaux.",
            ),
            _ => continue,
        };
        let Some(opened) = fees.get(&a.id).and_then(|m| m.opened_on) else {
            continue;
        };
        // Same date as "Plafonds et échéances", but only with an entered opening
        // date: an estimated one is not enough to warn on the right day.
        let Some(day) = crate::finance::matures_on(a.kind, opened) else {
            continue;
        };
        let before = between(
            day - chrono::Duration::days(60),
            day - chrono::Duration::days(1),
        );
        let after = between(day, day + chrono::Duration::days(30));
        c.remind((before || after).then(|| Gap {
            id: format!("anniversary:{}:{}", a.id, day.year()),
            area: Area::Deadlines,
            weight: Weight::Bonus,
            title: if before {
                format!("« {} » aura {label} le {}", a.name, date_label(day))
            } else {
                format!("« {} » a {label} depuis le {}", a.name, date_label(day))
            },
            why: (if before { why_before } else { why_after }).into(),
            fix: Some(Fix {
                id: Some(a.id),
                ..Fix::new(FixKind::Account, "Ouvrir le compte")
            }),
            account_id: Some(a.id),
            due: Some(day),
        }));
    }

    let mut gaps = c.gaps;
    gaps.sort_by(|a, b| a.weight.cmp(&b.weight).then(a.area.cmp(&b.area)));
    Report {
        score: if c.total > 0.0 {
            (c.ok / c.total * 100.0).floor() as u32
        } else {
            100
        },
        checks: c.checks,
        gaps,
        dismissed: c.ignored,
    }
}

#[cfg(test)]
mod tests;
