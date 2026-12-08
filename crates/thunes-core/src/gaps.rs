//! « Ce qu'il manque » : l'inventaire des données absentes, anciennes ou
//! incomplètes qui rendent un chiffre approximatif, avec l'endroit où les
//! compléter. Source unique : la carte de Patrimoine et le panneau détaillé
//! lisent ce rapport, rien d'autre ne liste ces manques.
//!
//! Chaque vérification compte dans le taux de complétude selon son poids, même
//! quand elle est satisfaite : on mesure la part de ce qui est connu.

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

/// Rubrique d'un manque (regroupement à l'écran).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Securite,
    /// Choses à faire avant une date (versement PER, déclaration, 8 ans d'une
    /// assurance vie…) : rappels, hors du taux de complétude.
    Echeances,
    Comptes,
    Historique,
    Famille,
    Budget,
    Impots,
    Transmission,
    Immobilier,
    Crypto,
    Retraite,
}

/// Importance : ce qui fausse les grands chiffres d'abord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    /// Fausse le patrimoine, le budget ou protège les données.
    Essentiel,
    /// Rend un calcul approximatif (frais, fiscalité, transmission…).
    Utile,
    /// Affine un détail.
    Bonus,
}

impl Weight {
    fn points(self) -> f64 {
        match self {
            Self::Essentiel => 3.0,
            Self::Utile => 2.0,
            Self::Bonus => 1.0,
        }
    }
}

/// Où compléter : la fiche d'un compte (et le champ), d'une personne, un écran…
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
    /// Compte, personne ou contrat concerné.
    pub id: Option<i64>,
    /// Champ de la fiche du compte : value, invested, fee, opened.
    pub field: Option<String>,
    /// Écran et onglet (kind = view, crypto).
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
    /// Page qui ouvre aussitôt un formulaire (`field` : payslip, tax_notice,
    /// new_person) ou un filtre (uncategorized).
    fn open(view: &str, tab: &str, what: &str, label: &str) -> Self {
        Self {
            field: Some(what.into()),
            ..Self::view(view, Some(tab), label)
        }
    }
}

/// Points qu'on ne peut pas ignorer : la réponse change des calculs entiers
/// (statut du couple : impôt commun, succession, assurance vie).
pub const NOT_DISMISSABLE: &[&str] = &["union"];

#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    /// Identifiant stable (« fee:12 », « birth:3 »…) : sert à ignorer un point.
    pub id: String,
    pub area: Area,
    pub weight: Weight,
    pub title: String,
    /// Ce que ce manque fausse, et ce qu'il faut faire.
    pub why: String,
    pub fix: Option<Fix>,
    /// Compte concerné, pour regrouper ou filtrer.
    pub account_id: Option<i64>,
    /// Date limite d'une échéance (rubrique « À faire bientôt ») : trie la
    /// rubrique « Bientôt » de « À faire » et nourrit la tuile « Prochaine
    /// échéance » de l'Accueil. Aucune pour une donnée à compléter.
    pub due: Option<NaiveDate>,
}

impl Gap {
    /// « Ignorer » est proposé sauf pour les points qui changent tout le calcul.
    pub fn dismissable(&self) -> bool {
        !NOT_DISMISSABLE.contains(&self.id.as_str())
    }
}

// Sérialisé à la main pour exposer `dismissable`, calculé d'après l'identifiant.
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
    /// Part des vérifications satisfaites (pondérées), de 0 à 100.
    pub score: u32,
    /// Nombre de vérifications menées.
    pub checks: u32,
    /// Manques ouverts, les plus importants d'abord.
    pub gaps: Vec<Gap>,
    /// Manques que l'utilisateur a choisi d'ignorer (« je n'en ai pas »…).
    pub dismissed: Vec<Gap>,
}

/// Opérations connues d'un compte : mois présents, première et dernière date.
#[derive(Debug, Clone, Default)]
pub struct OpsCoverage {
    pub months: BTreeSet<String>,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    /// Mois notés « sans relevé » par l'utilisateur (aucun mouvement ce mois-là).
    pub quiet: BTreeSet<String>,
}

/// Mois notés « sans relevé », par compte (réglage `months_without_statement`).
pub type QuietMonths = BTreeMap<i64, BTreeSet<String>>;

/// Moteur unique des relevés manquants (À faire et alerte d'Opérations) : les
/// mois sans aucune opération entre la première et la dernière d'un compte.
/// Renvoie (trous à signaler, trous notés « sans relevé » par l'utilisateur).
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

/// « 2021-03 » : un mois valide.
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
    /// Bulletins importés qui attendent d'être vérifiés.
    pub payslips_to_check: usize,
    pub activities: &'a [Activity],
    pub invoices: &'a [Invoice],
    /// Factures importées qui attendent d'être vérifiées.
    pub invoices_to_check: usize,
    /// Travaux commencés et gardés en brouillon (titres) : import, saisie d'un bien…
    pub drafts: &'a [String],
    pub tax_notice: Option<&'a TaxNotice>,
    /// Verdict du moteur PER (salary::per) : un versement est-il intéressant ?
    /// None si l'impôt est inconnu (le rappel reste alors général).
    pub per_worth: Option<bool>,
    pub properties: &'a [Property],
    /// Départements dont les prix du marché sont téléchargés.
    pub market_deps: &'a HashSet<String>,
    pub ops: &'a HashMap<i64, OpsCoverage>,
    /// Part des dépenses sans catégorie (12 derniers mois).
    pub unknown_share: f64,
    pub crypto_txs: usize,
    /// Points à vérifier dans l'historique crypto, par code.
    pub crypto_issues: &'a BTreeMap<String, usize>,
    pub last_backup: Option<NaiveDate>,
    /// Dernier fichier chiffré remis aux proches (Famille › Dossier pour mes proches).
    pub dossier_sealed: Option<NaiveDate>,
    pub dismissed: &'a HashSet<String>,
    /// Ce qui est saisi de la retraite obligatoire de chaque personne.
    pub retirement: &'a BTreeMap<i64, crate::retirement::Record>,
    /// Découverts annoncés par le solde prévu des comptes courants (calculé au
    /// jour réel : rejoué à une autre date, seuls ceux encore à venir comptent).
    pub overdrafts: &'a [crate::finance::forecast::Overdraft],
    /// Frais moyens des lignes de chaque compte (`Store::line_fees`).
    pub line_fees: &'a BTreeMap<i64, f64>,
    /// Comptes rapprochés chaque mois qui attendent le relevé suivant ou une
    /// vérification (`Store::reconcile_dues`).
    pub reconcile: &'a [crate::reconcile::ReconcileDue],
}

const MONTHS_FR: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// « 2024-03 » → « mars 2024 ».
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

/// Enveloppes investies : frais et total versé comptent.
fn invested_kind(k: AccountKind) -> bool {
    matches!(
        k,
        AccountKind::Pea
            | AccountKind::PeaPme
            | AccountKind::Cto
            | AccountKind::AssuranceVie
            | AccountKind::Per
            | AccountKind::EpargneSalariale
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
    /// Une vérification : `missing` vaut `Some(gap)` s'il manque quelque chose.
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

    /// Une échéance du calendrier : listée (et rappelée) mais sans effet sur le
    /// taux de complétude, qui mesure ce qui est connu, pas ce qui est à faire.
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

    // ------------------------------------------------------------ sauvegarde
    {
        let w = Weight::Essentiel;
        let age = inp.last_backup.map(|d| (today - d).num_days());
        let missing = match age {
            Some(d) if d <= 30 => None,
            Some(d) => gap("backup".into(), Area::Securite, w, "Sauvegarde à refaire".into(),
                format!("La dernière date de {d} jours. Une panne de disque ou un mot de passe oublié, et tout ce qui a été saisi depuis est perdu."),
                Some(Fix::new(FixKind::Backup, "Sauvegarder maintenant")), None),
            None => gap("backup".into(), Area::Securite, w, "Aucune sauvegarde".into(),
                "Tes données n'existent que sur cet ordinateur. Une copie chiffrée prend deux secondes ; garde-la sur une clé USB ou ton cloud.".into(),
                Some(Fix::new(FixKind::Backup, "Sauvegarder maintenant")), None),
        };
        c.check(w, missing);
    }

    // ------------------------------------------------------------ connexions
    for l in inp.links {
        let label = &l.label;
        let fix = Some(Fix::view(
            "reglages",
            Some("sources"),
            "Ouvrir les connexions",
        ));
        c.check(Weight::Essentiel, match l.status {
            LinkStatus::Active => None,
            LinkStatus::Expired => gap(format!("link:{}", l.id), Area::Comptes, Weight::Essentiel, format!("Connexion « {label} » expirée"),
                "La banque demande de renouveler ton accord : les soldes et opérations ne se mettent plus à jour.".into(), fix.clone(), None),
            LinkStatus::Error => gap(format!("link:{}", l.id), Area::Comptes, Weight::Essentiel, format!("Connexion « {label} » en erreur"),
                format!("La dernière synchronisation a échoué{} : les chiffres de ces comptes peuvent dater.", l.last_error.as_deref().map(|e| format!(" ({e})")).unwrap_or_default()),
                fix.clone(), None),
        });
        if l.status == LinkStatus::Active {
            let last = l
                .last_sync_at
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok());
            c.check(Weight::Utile, match last {
                Some(d) if (today - d).num_days() > 10 => gap(format!("linksync:{}", l.id), Area::Comptes, Weight::Utile,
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
                c.check(Weight::Utile, (0..=15).contains(&left).then(|| Gap {
                    id: format!("consent:{}", l.id),
                    area: Area::Comptes,
                    weight: Weight::Utile,
                    title: format!("Accord bancaire « {label} » à renouveler"),
                    why: format!("Il expire le {} : renouvelle-le avant pour ne pas perdre de jours d'opérations.", date_label(exp)),
                    fix: fix.clone(),
                    account_id: None,
                    due: Some(exp),
                }));
            }
        }
    }

    // ------------------------------------------------------------ comptes
    let has = |k: AccountKind| accounts.iter().any(|a| a.kind == k);
    c.check(Weight::Bonus, (!has(AccountKind::CompteCourant)).then(|| Gap {
        id: "checking".into(),
        area: Area::Comptes,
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
        .any(|p| p.usage == Usage::ResidencePrincipale);
    c.check(Weight::Bonus, (!has_home).then(|| Gap {
        id: "home".into(),
        area: Area::Immobilier,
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

        // Valeur : jamais saisie, ou ancienne.
        c.check(
            Weight::Essentiel,
            v.is_empty().then(|| Gap {
                id: format!("value:{id}"),
                area: Area::Comptes,
                weight: Weight::Essentiel,
                title: format!("Valeur de « {name} » jamais saisie"),
                why: "Ce compte compte pour 0 € dans ton patrimoine.".into(),
                fix: Some(Fix::account(id, "value", "Saisir la valeur")),
                account_id: Some(id),
                due: None,
            }),
        );
        if let Some(last) = v.last().filter(|_| !synced && !crypto_auto) {
            // Les versements saisis sans valeur ne donnent qu'une estimation.
            let known = v.iter().rev().find(|x| x.source != deposits::SOURCE);
            let days = (today - known.map_or(last.date, |k| k.date)).num_days();
            let why = match known {
                None => "Sa valeur est estimée d'après tes versements seulement. Saisis sa valeur d'aujourd'hui (elle est sur ton appli bancaire) : Thunes en déduira aussi les valeurs passées.".to_string(),
                Some(k) => format!("Dernière valeur connue le {}, il y a {} mois : ton patrimoine d'aujourd'hui est approximatif.", date_label(k.date), days / 30),
            };
            c.check(
                Weight::Utile,
                (known.is_none() || days > 92).then(|| Gap {
                    id: format!("stale:{id}"),
                    area: Area::Comptes,
                    weight: Weight::Utile,
                    title: format!("Valeur de « {name} » à mettre à jour"),
                    why,
                    fix: Some(Fix::account(id, "value", "Mettre à jour")),
                    account_id: Some(id),
                    due: None,
                }),
            );
        }

        // Date d'ouverture : fiscalité de l'assurance vie, du PEA, du PEL.
        let opened_why = match a.kind {
            AccountKind::AssuranceVie => Some(
                "Après 8 ans, les gains retirés profitent d'un abattement de 4 600 € par an (9 200 € pour un couple).",
            ),
            AccountKind::Pea | AccountKind::PeaPme => Some(
                "Après 5 ans, les retraits ne paient plus que les prélèvements sociaux, sans clôturer le plan.",
            ),
            AccountKind::Pel => Some(
                "Le taux et la fiscalité des intérêts dépendent de l'année d'ouverture (avant ou après 2018) ; après 15 ans, le PEL devient un livret ordinaire, rémunéré au taux de la banque et imposé.",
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
                Weight::Utile
            };
            c.check(
                w,
                meta.opened_on.is_none().then(|| Gap {
                    id: format!("opened:{id}"),
                    area: Area::Comptes,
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
            // Même estimation que Mes comptes et la fiche du compte.
            let est = crate::finance::fee::for_account(a, inp.profile, inp.line_fees);
            c.check(Weight::Utile, meta.annual_fee.is_none().then(|| Gap {
                id: format!("fee:{id}"),
                area: Area::Comptes,
                weight: Weight::Utile,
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
            // Dernier total versé connu : la dernière valeur peut venir des lignes
            // de bourse, sans total versé, sans que celui-ci manque.
            if !v.is_empty() {
                let known_invested = v.iter().rev().find_map(|x| x.invested_cents);
                c.check(Weight::Utile, known_invested.is_none().then(|| Gap {
                    id: format!("invested:{id}"),
                    area: Area::Comptes,
                    weight: Weight::Utile,
                    title: format!("Total versé sur « {name} »"),
                    why: "Sans lui, impossible de séparer tes versements de tes gains : plus-value, performance et fiscalité des retraits restent inconnues.".into(),
                    fix: Some(Fix::account(id, "invested", "Saisir le total versé")),
                    account_id: Some(id),
                    due: None,
                }));
            }
            // Total versé qui baisse : un versement du jour saisi à la place du cumul.
            let invested: Vec<_> = v.iter().map(|x| x.invested_cents).collect();
            c.check(Weight::Essentiel, deposits::invested_drops(&invested).then(|| Gap {
                id: format!("invested_drop:{id}"),
                area: Area::Historique,
                weight: Weight::Essentiel,
                title: format!("Total versé qui baisse sur « {name} »"),
                why: "Le total versé est le cumul de tes versements depuis l'ouverture : il ne baisse qu'après un retrait. Sinon, ce sont sans doute des versements du jour, que Thunes peut additionner en un clic.".into(),
                fix: Some(Fix::account(id, "history", "Vérifier l'historique")),
                account_id: Some(id),
                due: None,
            }));
        }

        // Historique de la valeur : courbes et performance démarrent à la première valeur.
        if !matches!(a.kind, AccountKind::CompteCourant | AccountKind::Credit)
            && !crypto_auto
            && let Some(first) = v.first()
        {
            if let Some(opened) = meta.opened_on {
                let late = (first.date - opened).num_days() > 400;
                c.check(Weight::Utile, late.then(|| Gap {
                        id: format!("history:{id}"),
                        area: Area::Historique,
                        weight: Weight::Utile,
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
                        area: Area::Historique,
                        weight: Weight::Bonus,
                        title: format!("Une seule valeur connue pour « {name} »"),
                        why: "Ajoute quelques valeurs passées (relevés annuels) pour voir son évolution et sa performance.".into(),
                        fix: Some(Fix::account(id, "value", "Ajouter des valeurs passées")),
                        account_id: Some(id),
                        due: None,
                    }));
            }
        }

        // Opérations du compte courant : budget réel, taux d'épargne mesuré.
        if a.kind == AccountKind::CompteCourant {
            let cov = inp.ops.get(&id);
            let import_fix = if synced {
                Fix::view("reglages", Some("sources"), "Récupérer l'historique")
            } else {
                Fix::new(FixKind::Import, "Importer des relevés")
            };
            c.check(Weight::Utile, cov.is_none_or(|c| c.months.is_empty()).then(|| Gap {
                id: format!("ops:{id}"),
                area: Area::Historique,
                weight: Weight::Utile,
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
                c.check(Weight::Utile, (!holes.is_empty()).then(|| Gap {
                        id: format!("holes:{id}"),
                        area: Area::Historique,
                        weight: Weight::Utile,
                        title: format!("{} sur « {name} »", plural(holes.len(), "mois sans opération", "mois sans opération")),
                        why: format!("Manque : {}. Ces trous faussent les moyennes de dépenses ; il s'agit souvent d'un relevé oublié. Aucun mouvement ces mois-là ? Note-les « sans relevé ».", list_months(&holes)),
                        fix: Some(import_fix.clone()),
                        account_id: Some(id),
                        due: None,
                    }));
                if !synced {
                    let days = (today - last).num_days();
                    c.check(Weight::Utile, (days > 45).then(|| Gap {
                            id: format!("recent:{id}"),
                            area: Area::Historique,
                            weight: Weight::Utile,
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
                        area: Area::Historique,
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

    // ------------------------------------------------------------ famille
    let alive: Vec<&Person> = inp
        .persons
        .iter()
        .filter(|p| !p.archived && p.alive_at(today))
        .collect();
    if let Some(me) = person(inp.me) {
        c.check(Weight::Essentiel, me.birth_date.is_none().then(|| Gap {
            id: "birth:me".into(),
            area: Area::Famille,
            weight: Weight::Essentiel,
            title: "Ta date de naissance".into(),
            why: "Elle fixe l'horizon des projections et de la retraite, la comparaison avec les ménages de ton âge et la fiscalité de l'assurance vie (70 ans).".into(),
            fix: Some(Fix::person(me.id, "Compléter ma fiche")),
            account_id: None,
            due: None,
        }));
    }
    for p in alive.iter().filter(|p| p.id != inp.me) {
        let (w, why) = match p.relation {
            Relation::Conjoint => (
                Weight::Utile,
                "Elle sert à la succession, à l'assurance vie et aux projections du couple.",
            ),
            Relation::Enfant | Relation::PetitEnfant => (
                Weight::Utile,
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
                area: Area::Famille,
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
        .find(|p| p.relation == Relation::Conjoint && p.in_household);
    if let Some(sp) = spouse {
        c.check(Weight::Essentiel, inp.union.is_none().then(|| Gap {
            id: "union".into(),
            area: Area::Famille,
            weight: Weight::Essentiel,
            title: format!("Ton statut avec {} : marié, pacsé, concubin ?", sp.name),
            why: "Impôt commun ou non, droits de succession, exonération de l'assurance vie : tout en dépend. En attendant, Thunes calcule comme si vous étiez mariés ; en concubinage, ton conjoint n'hériterait de rien sans testament.".into(),
            fix: Some(Fix::person(sp.id, "Préciser le statut")),
            account_id: None,
            due: None,
        }));
    }
    c.check(Weight::Bonus, (alive.len() <= 1).then(|| Gap {
        id: "family".into(),
        area: Area::Famille,
        weight: Weight::Bonus,
        title: "Ton foyer : conjoint, enfants ?".into(),
        why: "Parts fiscales, transmission et compte commun en dépendent. Si tu vis seul, ignore ce point.".into(),
        fix: Some(Fix::open("famille", "foyer", "new_person", "Ajouter une personne")),
        account_id: None,
        due: None,
    }));

    // ------------------------------------------------------------ retraite
    // Adultes en activité du foyer (moi, conjoint) : la retraite pèse dans le FIRE et les projections.
    for p in alive
        .iter()
        .filter(|p| p.in_household && matches!(p.relation, Relation::Moi | Relation::Conjoint))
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
                || r.status == crate::retirement::Status::Retraite
        });
        let who = if p.id == inp.me {
            "Ta retraite".to_string()
        } else {
            format!("La retraite de {}", p.name)
        };
        c.check(Weight::Utile, (!known).then(|| Gap {
            id: format!("retirement:{}", p.id),
            area: Area::Retraite,
            weight: Weight::Utile,
            title: format!("{who} : relevé de carrière"),
            why: "Trimestres et points acquis : sans eux, la pension est estimée à partir des bulletins de paie seulement, et l'indépendance financière ou les projections en dépendent. Le relevé se télécharge en 2 minutes sur info-retraite.fr.".into(),
            fix: Some(Fix::open("objectifs", "retraite", "retirement_import", "Importer mon relevé")),
            account_id: None,
            due: None,
        }));
    }

    // ------------------------------------------------------------ budget et revenus
    let profile = inp.profile;
    let has_ops = inp.ops.values().any(|c| !c.months.is_empty());
    c.check(Weight::Essentiel, profile.incomes.is_empty().then(|| Gap {
        id: "incomes".into(),
        area: Area::Budget,
        weight: Weight::Essentiel,
        title: "Tes revenus".into(),
        why: "Salaire, primes, pensions… Sans eux, pas de taux d'épargne, de taux d'endettement ni d'estimation d'impôt.".into(),
        fix: Some(Fix::new(FixKind::BudgetEditor, "Ouvrir mon budget")),
        account_id: None,
        due: None,
    }));
    if !has_ops {
        c.check(Weight::Utile, profile.expenses.is_empty().then(|| Gap {
            id: "expenses".into(),
            area: Area::Budget,
            weight: Weight::Utile,
            title: "Tes grandes dépenses".into(),
            why: "Loyer, crédit, courses… Sans dépenses ni opérations importées, l'épargne de précaution et l'indépendance financière sont calculées à l'aveugle.".into(),
            fix: Some(Fix::new(FixKind::BudgetEditor, "Ouvrir mon budget")),
            account_id: None,
            due: None,
        }));
    } else {
        c.check(Weight::Utile, (inp.unknown_share > 0.15).then(|| Gap {
            id: "uncategorized".into(),
            area: Area::Budget,
            weight: Weight::Utile,
            title: format!("{} % de tes dépenses sans catégorie", (inp.unknown_share * 100.0).round()),
            why: "Le détail des dépenses et les comparaisons au budget en sont faussés. Une règle par libellé fréquent règle aussi les mois à venir.".into(),
            fix: Some(Fix::open("budget", "operations", "uncategorized", "Classer mes opérations")),
            account_id: None,
            due: None,
        }));
    }

    // Bulletins importés, vérification commencée mais pas finie : ils ne comptent pas encore.
    if inp.payslips_to_check > 0 {
        let n = inp.payslips_to_check;
        c.check(Weight::Utile, gap(
            "slipqueue".into(), Area::Budget, Weight::Utile,
            format!("{} à vérifier", plural(n, "bulletin importé", "bulletins importés")),
            "Ils sont gardés là où tu t'es arrêté, mais ne comptent dans ton salaire, ton budget et ton plafond PER qu'une fois validés.".into(),
            Some(Fix::open("revenus", "salaire", "payslip_queue", "Reprendre la vérification")), None));
    }

    // Bulletins importés enregistrés directement : détails facultatifs (mutuelle,
    // coût employeur) à compléter plus tard. Jamais bloquant.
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

    // Travaux commencés (import en masse, saisie d'un bien, clause…) : rien n'est perdu,
    // mais rien ne compte tant qu'ils ne sont pas terminés.
    if !inp.drafts.is_empty() {
        let n = inp.drafts.len();
        let shown: Vec<&str> = inp.drafts.iter().take(3).map(String::as_str).collect();
        let more = if n > 3 {
            format!(" et {} autre(s)", n - 3)
        } else {
            String::new()
        };
        c.check(Weight::Utile, gap(
            "drafts".into(), Area::Historique, Weight::Utile,
            format!("{} à reprendre", plural(n, "travail commencé", "travaux commencés")),
            format!("{}{more}. Tout est gardé là où tu t'es arrêté, mais rien ne compte tant que ce n'est pas terminé.", shown.join(" · ")),
            Some(Fix::open("accueil", "", "pending", "Voir ce qui reste à reprendre")), None));
    }

    // Bulletins de paie : salaire déclaré au budget sans bulletin, ou mois manquants.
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
        .filter(|l| l.kind == IncomeKind::Salaire)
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

    // Factures d'indépendant : à vérifier, absentes, sans encaissement ou plus à jour.
    if inp.invoices_to_check > 0 {
        let n = inp.invoices_to_check;
        c.check(Weight::Utile, gap(
            "invoicequeue".into(), Area::Budget, Weight::Utile,
            format!("{} à vérifier", plural(n, "facture importée", "factures importées")),
            "Elles sont gardées là où tu t'es arrêté, mais ne comptent dans ton chiffre d'affaires, ton budget et ton impôt qu'une fois validées.".into(),
            Some(Fix::open("revenus", "factures", "invoice_queue", "Reprendre la vérification")), None));
    }
    let with_activity: BTreeSet<i64> = inp.activities.iter().map(|a| a.person_id).collect();
    let freelancers: BTreeSet<i64> = profile
        .incomes
        .iter()
        .filter(|l| l.kind == IncomeKind::Independant && !l.from_invoices)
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
    for a in inp.activities.iter().filter(|a| !a.archived) {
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
        c.check(Weight::Utile, (unpaid_old > 0).then(|| Gap {
            id: format!("invoiceunpaid:{}:{unpaid_old}", a.id),
            area: Area::Budget,
            weight: Weight::Utile,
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

    // ------------------------------------------------------------ impôts
    let earns = !profile.incomes.is_empty() || !inp.payslips.is_empty() || !inp.invoices.is_empty();
    if earns {
        let notice = inp.tax_notice.filter(|n| !n.is_empty());
        let expected = if today.month() >= 9 {
            today.year() - 1
        } else {
            today.year() - 2
        };
        let missing = match notice {
            None => gap("tax_notice".into(), Area::Impots, Weight::Utile, "Ton avis d'impôt".into(),
                "Revenu imposable, parts et plafond PER : avec eux, ta tranche d'imposition est exacte au lieu d'être estimée. Elle sert au conseil PER et à la fiscalité des retraits.".into(),
                Some(Fix::open("revenus", "impot", "tax_notice", "Saisir mon avis")), None),
            Some(n) if n.year.is_some_and(|y| y < expected) => gap(format!("tax_notice_old:{expected}"), Area::Impots, Weight::Utile,
                "Avis d'impôt à mettre à jour".into(),
                format!("Celui saisi porte sur les revenus {} ; l'avis sur les revenus {expected} est disponible dans ton espace impots.gouv.fr.", n.year.unwrap_or_default()),
                Some(Fix::open("revenus", "impot", "tax_notice", "Mettre à jour l'avis")), None),
            Some(_) => None,
        };
        c.check(Weight::Utile, missing);
    }

    // ------------------------------------------------------------ transmission
    for ct in inp.contracts {
        let Some(a) = accounts.iter().find(|a| a.id == ct.account_id) else {
            continue;
        };
        let id = a.id;
        let fix = Some(Fix {
            id: Some(id),
            ..Fix::new(FixKind::LifeClause, "Ouvrir la clause")
        });
        c.check(Weight::Utile, ct.beneficiaries.is_empty().then(|| Gap {
            id: format!("clause:{id}"),
            area: Area::Transmission,
            weight: Weight::Utile,
            title: format!("Clause bénéficiaire de « {} »", a.name),
            why: "Sans elle, Thunes ne peut pas dire qui touchera ce contrat ni estimer les droits au décès. Elle figure dans ton contrat ou ton espace client.".into(),
            fix: fix.clone(),
            account_id: Some(id),
            due: None,
        }));
        if a.kind == AccountKind::AssuranceVie && !ct.beneficiaries.is_empty() {
            let insured_70 = [Some(ct.insured_id), ct.co_insured_id]
                .into_iter()
                .flatten()
                .filter_map(person)
                .any(|p| p.age_at(today).is_some_and(|x| x >= 70));
            if insured_70 {
                c.check(Weight::Utile, ct.premiums_after_70_cents.is_none().then(|| Gap {
                    id: format!("after70:{id}"),
                    area: Area::Transmission,
                    weight: Weight::Utile,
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

    // Dossier pour mes proches : dès qu'il y a une famille et des comptes à retrouver.
    let has_family = inp
        .persons
        .iter()
        .any(|p| p.id != inp.me && !p.archived && p.death_date.is_none());
    if has_family && !accounts.is_empty() {
        let fix = Some(Fix::view("famille", Some("dossier"), "Préparer le dossier"));
        let missing = match inp.dossier_sealed {
            Some(d) if (today - d).num_days() <= 365 => None,
            Some(d) => gap("dossier".into(), Area::Transmission, Weight::Utile, "Dossier pour tes proches à refaire".into(),
                format!("Le fichier remis à tes proches date du {} : comptes, contrats et contacts ont pu changer.", date_label(d)), fix, None),
            None => gap("dossier".into(), Area::Transmission, Weight::Utile, "Dossier pour tes proches".into(),
                "S'il t'arrivait quelque chose, sauraient-ils où sont tes comptes, tes contrats et qui appeler ? Thunes rassemble tout dans un fichier chiffré à leur confier.".into(), fix, None),
        };
        c.check(Weight::Utile, missing);
    }

    // ------------------------------------------------------------ immobilier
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
        c.check(Weight::Utile, (!located).then(|| Gap {
            id: format!("place:{id}"),
            area: Area::Immobilier,
            weight: Weight::Utile,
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
        if located && let Some(dep) = crate::dvf::departement_of(&p.commune_code) {
            c.check(Weight::Utile, (!inp.market_deps.contains(&dep)).then(|| Gap {
                id: format!("market:{dep}"),
                area: Area::Immobilier,
                weight: Weight::Utile,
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
            c.check(Weight::Utile, l.insurance.is_none().then(|| Gap {
                id: format!("loanins:{id}:{i}"),
                area: Area::Immobilier,
                weight: Weight::Utile,
                title: format!("Assurance du {label}"),
                why: "Le coût réel du crédit, la mensualité totale et la couverture en cas de décès en dépendent. Le taux est sur l'offre de prêt.".into(),
                fix: Some(Fix::account(id, "loan", "Compléter le prêt")),
                account_id: Some(id),
                due: None,
            }));
            c.check(Weight::Bonus, l.bank_schedule.is_empty().then(|| Gap {
                id: format!("loantable:{id}:{i}"),
                area: Area::Immobilier,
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
        c.check(Weight::Utile, (inp.crypto_txs == 0).then(|| Gap {
            id: "crypto_history".into(),
            area: Area::Crypto,
            weight: Weight::Utile,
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
            Weight::Utile,
            (n > 0).then(|| Gap {
                id: format!("crypto_issues:{n}"),
                area: Area::Crypto,
                weight: Weight::Utile,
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

    // ------------------------------------------------------------ échéances
    // Choses à faire avant une date. Elles n'entrent pas dans le taux de
    // complétude ; l'identifiant porte l'année (ou le compte) pour qu'un point
    // ignoré revienne l'année suivante. Ce sont aussi les rappels de Thunes
    // (voir `crate::reminders`).
    let year = today.year();
    let ymd = |m: u32, d: u32| NaiveDate::from_ymd_opt(year, m, d).unwrap_or(today);
    let between = |from: NaiveDate, to: NaiveDate| (from..=to).contains(&today);

    // Versement PER : déductible des revenus de l'année s'il est fait avant le 31
    // décembre, dans la limite du plafond moins ce qui a déjà été versé. Pas de
    // rappel quand le moteur PER juge le versement inintéressant.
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
            area: Area::Echeances,
            weight: Weight::Utile,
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

    // Bilan du mois écoulé : signalé les premiers jours du mois suivant, s'il
    // y a eu des opérations ou des valeurs saisies ce mois-là. L'identifiant
    // porte le mois : ouvrir le bilan (ou « C'est fait ») le range.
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
            area: Area::Echeances,
            weight: Weight::Utile,
            title: format!("Ton bilan {} est prêt", crate::recap::of_month(last)),
            why: "Ce qui a bougé le mois dernier : patrimoine, dépenses, revenus et épargne, comparés au mois d'avant et à ton budget, avec les dépenses inhabituelles.".into(),
            fix: Some(Fix::view("budget", Some("bilan"), "Lire le bilan du mois")),
            account_id: None,
            due: Some(today.with_day(crate::recap::NOTICE_DAYS).unwrap_or(today)),
        }));
    }

    // Rapprochement bancaire : seulement pour les comptes que l'utilisateur
    // rapproche déjà (un mois validé). Le mois suivant est rappelé une fois
    // terminé (les relevés arrivent dans les premiers jours), avant le 15 du
    // mois d'après ; un mois validé qui a changé est signalé.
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
                area: Area::Echeances,
                weight: Weight::Utile,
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
                area: Area::Comptes,
                weight: Weight::Utile,
                title: format!("{} : le mois de {} rapproché a changé", r.account_name, month_label(m)),
                why: "Une opération est arrivée ou a disparu dans un mois déjà validé : vérifie-le avec ton relevé, puis valide-le à nouveau.".into(),
                fix: Some(Fix::account(r.account_id, &format!("reconcile:{m}"), "Vérifier le mois")),
                account_id: Some(r.account_id),
                due: None,
            }));
        }
    }

    // Déclarations URSSAF des micro-entrepreneurs : dans les 10 jours avant la
    // date limite d'une période close avec du chiffre d'affaires. L'identifiant
    // porte la fin de période : un point ignoré revient à la période suivante.
    let live: Vec<Activity> = inp
        .activities
        .iter()
        .filter(|a| !a.archived)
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
            .filter(|d| !d.running && d.revenue_cents > 0)
        {
            let days = (d.deadline - today).num_days();
            c.remind((0..=10).contains(&days).then(|| Gap {
                id: format!("urssaf:{}:{}", a.id, d.to),
                area: Area::Echeances,
                weight: Weight::Utile,
                title: format!(
                    "Déclarer {} à l'URSSAF avant le {} (≈ {} prélevés)",
                    crate::salary::euros(d.revenue_cents),
                    d.deadline.format("%d/%m"),
                    crate::salary::euros(d.due_cents)
                ),
                why: format!(
                    "{} : chiffre d'affaires encaissé en {}, à déclarer sur autoentrepreneur.urssaf.fr même s'il est faible. Un oubli coûte une pénalité par déclaration manquante, et l'URSSAF retient d'office un chiffre d'affaires estimé.",
                    a.name.trim(),
                    d.label
                ),
                fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
                account_id: None,
                due: Some(d.deadline),
            }));
        }
    }
    // TVA devenue due (seuil dépassé l'an dernier, ou seuil majoré cette année).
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
                area: Area::Echeances,
                weight: Weight::Essentiel,
                title: al.title.clone(),
                why: al.text.clone(),
                fix: Some(Fix::view("revenus", Some("factures"), "Voir mon activité")),
                account_id: None,
                due: None,
            }));
        }
    }

    // Découvert prévu sur un compte courant dans les 30 jours.
    for o in inp
        .overdrafts
        .iter()
        .filter(|o| o.date >= today && (o.date - today).num_days() <= 30)
    {
        let before = o.date.pred_opt().unwrap_or(o.date);
        c.remind(Some(Gap {
            id: format!("overdraft:{}:{}", o.account_id, o.date),
            area: Area::Echeances,
            weight: Weight::Essentiel,
            title: format!("Découvert prévu le {} sur « {} »", date_label(o.date), o.account_name),
            why: format!(
                "D'après tes opérations régulières et tes dépenses habituelles, le solde descendrait jusqu'à {} le {}{}. Un virement de {} avant le {} l'éviterait.",
                crate::salary::euros(o.lowest_cents),
                date_label(o.lowest_date),
                o.cause.as_deref().map(|c| format!(" (après « {c} »)")).unwrap_or_default(),
                crate::salary::euros(o.top_up_cents),
                date_label(before)
            ),
            fix: Some(Fix::view("budget", Some("flux"), "Voir le solde prévu")),
            account_id: Some(o.account_id),
            due: Some(o.date),
        }));
    }

    // Déclaration de revenus : ouverte en avril, close fin mai ou début juin selon le département.
    let crypto = has(AccountKind::Crypto) || inp.crypto_txs > 0;
    let season = between(ymd(4, 10), ymd(6, 10));
    if crypto {
        c.remind(season.then(|| Gap {
            id: format!("crypto_decl:{year}"),
            area: Area::Echeances,
            weight: Weight::Utile,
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
            area: Area::Echeances,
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

    // Anniversaires fiscaux : 8 ans d'une assurance vie, 5 ans d'un PEA.
    for a in &accounts {
        let (label, why_before, why_after) = match a.kind {
            AccountKind::AssuranceVie => (
                "8 ans",
                "À partir de cette date, les gains retirés profitent d'un abattement de 4 600 € par an (9 200 € pour un couple) : si un retrait peut attendre, attends-la.",
                "Les gains que tu retires profitent maintenant d'un abattement de 4 600 € par an (9 200 € pour un couple), et les versements faits avant restent sur ce régime.",
            ),
            AccountKind::Pea | AccountKind::PeaPme => (
                "5 ans",
                "Avant cette date, un retrait clôture le plan et ses gains sont imposés à 12,8 % en plus des prélèvements sociaux : si un retrait peut attendre, attends-la.",
                "Tu peux maintenant retirer sans clôturer le plan, et les gains ne paient plus que les prélèvements sociaux.",
            ),
            _ => continue,
        };
        let Some(opened) = fees.get(&a.id).and_then(|m| m.opened_on) else {
            continue;
        };
        // Même date que « Plafonds et échéances », mais seulement sur une date
        // d'ouverture saisie : estimée, elle ne suffit pas à prévenir au bon jour.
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
            area: Area::Echeances,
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
