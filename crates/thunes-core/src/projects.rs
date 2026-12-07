//! Projets d'épargne nommés : un voyage, une voiture, l'apport d'un achat…
//!
//! Un projet a un montant cible, une date (facultative) et un financement :
//! un compte entier qui lui est dédié, une part réservée d'un compte, ou un
//! montant mis de côté noté à la main. Le moteur en déduit ce qui est déjà là,
//! l'effort mensuel nécessaire, la date atteinte au rythme prévu, et vérifie
//! que le placement convient à l'horizon (bourse à court terme, PER bloqué…).
//!
//! Ce module est la seule source : le plan d'épargne (salary::advice) reprend
//! l'effort mensuel total, et l'épargne de précaution ne compte pas l'argent
//! réservé aux projets.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{Account, AccountKind, Cents, Valuation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    Voyage,
    Voiture,
    /// Apport pour l'achat de la résidence principale.
    Apport,
    Travaux,
    Mariage,
    Naissance,
    Etudes,
    Equipement,
    #[default]
    Autre,
    /// Dépense qui revient (taxe foncière, assurance…) : une provision qui se
    /// remplit chaque mois et se vide à l'échéance.
    Provision,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Voyage => "Voyage",
            Self::Voiture => "Voiture",
            Self::Apport => "Apport immobilier",
            Self::Travaux => "Travaux",
            Self::Mariage => "Mariage ou pacs",
            Self::Naissance => "Naissance",
            Self::Etudes => "Études",
            Self::Equipement => "Équipement",
            Self::Autre => "Autre projet",
            Self::Provision => "Dépense qui revient",
        }
    }
}

/// Un projet tel que l'utilisateur le saisit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// 0 = nouveau projet.
    pub id: i64,
    pub name: String,
    pub kind: ProjectKind,
    pub target_cents: Cents,
    /// Date à laquelle l'argent doit être là.
    pub target_date: Option<NaiveDate>,
    /// Compte qui porte l'argent du projet.
    pub account_id: Option<i64>,
    /// true : tout le compte est dédié au projet (sa valeur fait foi).
    /// false : seule `saved_cents` est réservée sur ce compte.
    pub whole_account: bool,
    /// Montant déjà mis de côté : part réservée du compte, ou noté à la main sans compte.
    pub saved_cents: Cents,
    /// Effort mensuel choisi ; absent = celui qu'il faut pour tenir la date.
    pub monthly_cents: Option<Cents>,
    /// Personne concernée ; absent = projet du foyer.
    pub person_id: Option<i64>,
    pub note: String,
    pub created_on: Option<NaiveDate>,
    /// Projet réalisé (l'argent a été dépensé) : gardé pour mémoire, hors calculs.
    /// Pour une dépense qui revient : arrêtée (plus de provision).
    pub done_on: Option<NaiveDate>,
    /// Dépense qui revient : tous les combien de mois elle tombe (12 = chaque année).
    /// `target_cents` est son montant et `target_date` une de ses échéances.
    pub period_months: u32,
    /// Dépense qui revient : opération permanente qui donne le montant, le rythme
    /// et l'échéance (elle fait foi sur les champs ci-dessus).
    pub standing_id: Option<i64>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind: ProjectKind::Autre,
            target_cents: 0,
            target_date: None,
            account_id: None,
            whole_account: false,
            saved_cents: 0,
            monthly_cents: None,
            person_id: None,
            note: String::new(),
            created_on: None,
            done_on: None,
            period_months: 0,
            standing_id: None,
        }
    }
}

impl Project {
    pub fn is_provision(&self) -> bool {
        self.kind == ProjectKind::Provision
    }
}

/// Échéancier d'une dépense qui revient, tel que le donne une opération
/// permanente (`standing`) : le moteur des provisions n'en lit que ceci.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    /// Id de l'opération permanente.
    pub id: i64,
    pub label: String,
    /// Montant de la dépense, positif.
    pub amount_cents: Cents,
    pub period_months: u32,
    /// Prochaine échéance à partir d'aujourd'hui ; absente si suspendue ou terminée.
    pub next_due: Option<NaiveDate>,
    pub account_id: Option<i64>,
}

/// Rythmes proposés pour une dépense qui revient, en mois.
pub const PERIODS: [u32; 6] = [1, 2, 3, 4, 6, 12];

pub fn period_label(months: u32) -> &'static str {
    match months {
        1 => "chaque mois",
        2 => "tous les 2 mois",
        3 => "chaque trimestre",
        4 => "tous les 4 mois",
        6 => "chaque semestre",
        12 => "chaque année",
        24 => "tous les 2 ans",
        _ => "à intervalle régulier",
    }
}

/// Échéance d'une série tous les `period` mois à partir de `anchor`, la
/// première à `today` ou après, et celle d'avant.
pub fn due_window(anchor: NaiveDate, period: u32, today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let period = period.clamp(1, 120);
    let at = |k: i64| -> NaiveDate {
        if k >= 0 {
            anchor
                .checked_add_months(Months::new((k as u32).saturating_mul(period)))
                .unwrap_or(anchor)
        } else {
            anchor
                .checked_sub_months(Months::new(((-k) as u32).saturating_mul(period)))
                .unwrap_or(anchor)
        }
    };
    // Estimation du rang, puis ajustement.
    let months =
        (today.year() - anchor.year()) as i64 * 12 + today.month() as i64 - anchor.month() as i64;
    let mut k = months.div_euclid(period as i64) - 1;
    while at(k) < today {
        k += 1;
    }
    while k > i64::MIN / 2 && at(k - 1) >= today {
        k -= 1;
    }
    (at(k - 1), at(k))
}

/// Ce que l'enveloppe devrait contenir aujourd'hui : la part du montant qui
/// correspond au temps écoulé depuis l'échéance précédente (au jour près).
pub fn envelope_at(
    amount: Cents,
    last_due: NaiveDate,
    next_due: NaiveDate,
    today: NaiveDate,
) -> Cents {
    let span = (next_due - last_due).num_days().max(1) as f64;
    let elapsed = (today - last_due).num_days().clamp(0, span as i64) as f64;
    ((amount.max(0) as f64) * elapsed / span).round() as Cents
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Le montant est réuni.
    Atteint,
    /// Le rythme prévu tient la date.
    ALHeure,
    /// Le rythme prévu ne suffit pas pour la date.
    EnRetard,
    /// La date est passée sans que le montant soit réuni.
    Depasse,
    /// Pas de date : on montre quand le rythme prévu y mène.
    SansDate,
    /// Projet réalisé.
    Realise,
    /// Dépense qui revient : l'enveloppe se remplit jusqu'à l'échéance.
    Provision,
    /// Dépense qui revient dont l'opération permanente est suspendue ou terminée.
    Suspendue,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// « warning » (à corriger) ou « info ».
    pub level: &'static str,
    pub text: String,
}

fn warn(text: impl Into<String>) -> Note {
    Note {
        level: "warning",
        text: text.into(),
    }
}
fn info(text: impl Into<String>) -> Note {
    Note {
        level: "info",
        text: text.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub project: Project,
    pub state: State,
    pub saved_cents: Cents,
    pub remaining_cents: Cents,
    pub progress: f64,
    pub account_name: Option<String>,
    pub account_kind: Option<AccountKind>,
    /// Mois pleins restants avant la date (0 si elle est passée).
    pub months_left: Option<i64>,
    /// Effort mensuel qu'il faut pour tenir la date.
    pub needed_monthly_cents: Option<Cents>,
    /// Effort retenu : choisi, sinon celui qu'il faut.
    pub planned_monthly_cents: Cents,
    /// Date où le montant est réuni au rythme retenu.
    pub eta: Option<NaiveDate>,
    /// Progression constatée du compte dédié sur les 3 derniers mois, par mois.
    pub measured_monthly_cents: Option<Cents>,
    /// Où placer l'argent pour cet horizon.
    pub placement: String,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub projects: Vec<Status>,
    /// Projets réalisés, du plus récent au plus ancien.
    pub done: Vec<Status>,
    /// Effort mensuel total des projets en cours.
    pub monthly_cents: Cents,
    pub target_cents: Cents,
    pub saved_cents: Cents,
    pub late: usize,
    /// Argent réservé aux projets, par compte (plafonné à la valeur du compte).
    pub reserved_by_account: BTreeMap<i64, Cents>,
    /// Problèmes qui touchent plusieurs projets (compte réservé deux fois…).
    pub notes: Vec<Note>,
    /// Dépenses qui reviennent (provisions), de la plus proche échéance à la plus lointaine.
    /// Dans chaque `Status` : `project.target_cents` = montant, `project.target_date` =
    /// prochaine échéance, `project.period_months` = rythme (d'après l'opération
    /// permanente liée s'il y en a une), `saved_cents` = contenu de l'enveloppe.
    pub provisions: Vec<Status>,
    /// Provisions arrêtées, pour mémoire.
    pub provisions_done: Vec<Status>,
    /// Total à mettre de côté chaque mois pour les dépenses qui reviennent.
    pub provisions_monthly_cents: Cents,
    /// Total des enveloppes aujourd'hui.
    pub provisions_cents: Cents,
    /// Enveloppes par compte où l'argent attend (non plafonnées).
    pub provisions_by_account: BTreeMap<i64, Cents>,
    /// Enveloppes sans compte précis : elles attendent sur les comptes courants.
    pub provisions_unassigned_cents: Cents,
    /// Opérations permanentes espacées (trimestre, année…) pas encore provisionnées.
    pub suggestions: Vec<Schedule>,
}

pub fn euros(c: Cents) -> String {
    crate::finance::euros(c)
}

/// Mois pleins entre deux dates (0 si `to` est passée).
pub fn months_between(from: NaiveDate, to: NaiveDate) -> i64 {
    if to <= from {
        return 0;
    }
    let mut m = (to.year() - from.year()) as i64 * 12 + to.month() as i64 - from.month() as i64;
    if to.day() < from.day() {
        m -= 1;
    }
    m.max(0)
}

fn add_months(d: NaiveDate, m: i64) -> NaiveDate {
    d.checked_add_months(Months::new(m.clamp(0, 1200) as u32))
        .unwrap_or(d)
}

/// Arrondi à l'euro supérieur.
fn ceil_euro(c: f64) -> Cents {
    ((c / 100.0).ceil() * 100.0) as Cents
}

/// Valeur d'un compte à une date, d'après ses relevés triés.
fn value_at(points: &[(NaiveDate, Cents)], date: NaiveDate) -> Option<Cents> {
    let idx = points.partition_point(|(d, _)| *d <= date);
    (idx > 0).then(|| points[idx - 1].1)
}

/// Où placer l'argent d'un projet selon le temps qu'il reste.
pub fn placement_for(months: Option<i64>, kind: ProjectKind) -> String {
    let base = match months {
        None => "Sans date, garde l'argent disponible : Livret A ou LDDS, sans risque et retirables à tout moment.".to_string(),
        Some(m) if m < 24 => "Moins de 2 ans : un livret (Livret A, LDDS, LEP si tu y as droit). Pas de bourse : une baisse n'aurait pas le temps de se rattraper.".to_string(),
        Some(m) if m < 60 => "Entre 2 et 5 ans : livrets, ou fonds en euros d'une assurance vie (capital garanti). Évite la bourse pour l'essentiel de la somme.".to_string(),
        Some(m) if m < 96 => "Entre 5 et 8 ans : une assurance vie mêlant fonds en euros et une part d'actions, à sécuriser à l'approche de la date.".to_string(),
        Some(_) => "Plus de 8 ans : PEA ou assurance vie en actions (fonds indiciels) pour faire travailler l'argent, puis sécuriser progressivement dans les 2 à 3 dernières années.".to_string(),
    };
    match kind {
        ProjectKind::Apport => format!(
            "{base} Le PEL, l'épargne salariale (déblocage pour la résidence principale) et même le PER (sortie anticipée pour la résidence principale) peuvent aussi servir à l'apport."
        ),
        _ => base,
    }
}

/// Le compte convient-il à ce projet ?
fn account_notes(kind: AccountKind, months: Option<i64>, project: ProjectKind) -> Vec<Note> {
    let mut out = vec![];
    let short = months.is_none_or(|m| m < 60);
    match kind {
        AccountKind::Per if project != ProjectKind::Apport => out.push(warn(
            "Un PER est bloqué jusqu'à la retraite : seul l'achat de la résidence principale (ou un accident de la vie) permet d'en sortir avant. Choisis un autre compte pour ce projet.",
        )),
        AccountKind::Per => out.push(info("Le PER peut être débloqué pour acheter ta résidence principale ; la part versée déduite de tes impôts sera alors imposée.")),
        AccountKind::EpargneSalariale => {
            if matches!(project, ProjectKind::Apport | ProjectKind::Mariage | ProjectKind::Naissance) {
                out.push(info("L'épargne salariale (PEE) se débloque pour ce type d'événement : demande-le dans les 6 mois qui suivent (acte d'achat, mariage ou pacs, naissance d'un 3e enfant)."));
            } else {
                out.push(warn("L'épargne salariale (PEE) est bloquée 5 ans, sauf cas précis (résidence principale, mariage, naissance…). Vérifie que l'argent sera disponible à la date."));
            }
        }
        AccountKind::Pel => out.push(info("Retirer de l'argent d'un PEL le clôture. Il convient si tu le vides pour ce projet.")),
        AccountKind::Pea | AccountKind::PeaPme if short => out.push(warn(
            "Projet à moins de 5 ans sur un PEA : la bourse peut baisser au mauvais moment, et un retrait avant 5 ans clôture le plan. Sécurise l'argent sur un livret à l'approche de la date.",
        )),
        AccountKind::Cto | AccountKind::Crypto | AccountKind::Scpi | AccountKind::Metaux if short => out.push(warn(
            "Projet à moins de 5 ans sur un placement risqué : sa valeur peut baisser juste avant la date. Pour l'argent dont tu as besoin bientôt, un livret est plus sûr.",
        )),
        AccountKind::Scpi => out.push(info("Les parts de SCPI peuvent mettre des mois à se revendre : prévois la vente bien avant la date.")),
        AccountKind::AssuranceVie if months.is_some_and(|m| m < 24) => out.push(info(
            "Sur une assurance vie, garde l'argent du projet sur le fonds en euros (capital garanti) : les unités de compte peuvent baisser.",
        )),
        AccountKind::CompteCourant if months.is_none_or(|m| m > 6) => out.push(info(
            "Sur le compte courant, l'argent ne rapporte rien et se mélange aux dépenses. Un livret dédié rend le projet visible et rapporte des intérêts.",
        )),
        _ => {}
    }
    out
}

/// État de chaque projet et total, à partir des comptes et de leurs relevés.
pub fn summarize(
    projects: &[Project],
    accounts: &[Account],
    valuations: &[Valuation],
    schedules: &[Schedule],
    today: NaiveDate,
) -> Summary {
    let (provision_list, projects): (Vec<Project>, Vec<Project>) =
        projects.iter().cloned().partition(Project::is_provision);
    let projects = projects.as_slice();
    let mut points: BTreeMap<i64, Vec<(NaiveDate, Cents)>> = BTreeMap::new();
    for v in valuations {
        points
            .entry(v.account_id)
            .or_default()
            .push((v.date, v.value_cents));
    }
    for p in points.values_mut() {
        p.sort();
    }
    let value_now = |id: i64| -> Cents {
        match accounts.iter().find(|a| a.id == id) {
            Some(a) if !a.archived => points
                .get(&id)
                .and_then(|p| value_at(p, today))
                .unwrap_or(0)
                .max(0),
            _ => 0,
        }
    };

    let active: Vec<&Project> = projects.iter().filter(|p| p.done_on.is_none()).collect();
    let mut notes = vec![];

    // Réservations par compte : un compte entier, ou des parts.
    let mut reserved: BTreeMap<i64, Cents> = BTreeMap::new();
    let mut whole: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
    let mut parts: BTreeMap<i64, Cents> = BTreeMap::new();
    for p in &active {
        let Some(id) = p.account_id else { continue };
        if p.whole_account {
            whole.entry(id).or_default().push(&p.name);
        } else {
            *parts.entry(id).or_default() += p.saved_cents.max(0);
        }
    }
    let account_name = |id: i64| {
        accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "un compte supprimé".into())
    };
    for (id, names) in &whole {
        reserved.insert(*id, value_now(*id));
        if names.len() > 1 {
            notes.push(warn(format!(
                "{} est dédié en entier à plusieurs projets ({}) : son argent est compté deux fois. Réserve plutôt une part du compte à chacun.",
                account_name(*id),
                names.join(", ")
            )));
        }
        if parts.contains_key(id) {
            notes.push(warn(format!("{} est dédié en entier à un projet et partagé avec d'autres : son argent est compté deux fois.", account_name(*id))));
        }
    }
    for (id, total) in &parts {
        let value = value_now(*id);
        if !whole.contains_key(id) {
            reserved.insert(*id, (*total).min(value));
        }
        if *total > value {
            notes.push(warn(format!(
                "Tu as réservé {} sur {}, qui ne contient que {} : mets la valeur du compte à jour ou réduis une réservation.",
                euros(*total),
                account_name(*id),
                euros(value)
            )));
        }
    }

    let status = |p: &Project| -> Status {
        let account = p
            .account_id
            .and_then(|id| accounts.iter().find(|a| a.id == id));
        let saved = match (p.account_id, p.whole_account) {
            (Some(id), true) => value_now(id),
            (Some(id), false) if account.is_some() => p.saved_cents.max(0).min(value_now(id)),
            (Some(_), false) => p.saved_cents.max(0),
            (None, _) => p.saved_cents.max(0),
        };
        let target = p.target_cents.max(0);
        let remaining = (target - saved).max(0);
        let progress = if target > 0 {
            (saved as f64 / target as f64).min(1.0)
        } else {
            0.0
        };
        let months_left = p.target_date.map(|d| months_between(today, d));
        let needed = months_left.map(|m| {
            if remaining == 0 {
                0
            } else {
                ceil_euro(remaining as f64 / m.max(1) as f64)
            }
        });
        let planned = p.monthly_cents.filter(|m| *m > 0).or(needed).unwrap_or(0);
        let eta = if remaining == 0 {
            Some(today)
        } else if planned > 0 {
            Some(add_months(
                today,
                (remaining as f64 / planned as f64).ceil() as i64,
            ))
        } else {
            None
        };
        let state = if p.done_on.is_some() {
            State::Realise
        } else if remaining == 0 {
            State::Atteint
        } else {
            match (p.target_date, needed) {
                (Some(d), _) if d <= today => State::Depasse,
                (Some(_), Some(n)) if planned >= n => State::ALHeure,
                (Some(_), _) => State::EnRetard,
                (None, _) => State::SansDate,
            }
        };
        // Rythme constaté : seulement pour un compte entier suivi depuis plus de 2 mois.
        let measured = match (p.account_id, p.whole_account) {
            (Some(id), true) => points.get(&id).and_then(|pts| {
                let first = pts.first()?.0;
                let since = today.checked_sub_months(Months::new(3))?;
                if (today - first).num_days() < 60 {
                    return None;
                }
                let from = value_at(pts, since.max(first))?;
                let span = months_between(since.max(first), today).max(1);
                Some((value_now(id) - from) / span)
            }),
            _ => None,
        };
        let mut pnotes = vec![];
        if let Some(a) = account {
            if a.archived {
                pnotes.push(warn(format!("Le compte {} est archivé : choisis le compte qui porte maintenant l'argent du projet.", a.name)));
            }
            pnotes.extend(account_notes(a.kind, months_left, p.kind));
        } else if p.account_id.is_some() {
            pnotes.push(warn(
                "Le compte de ce projet a été supprimé : choisis-en un autre.",
            ));
        }
        if state == State::EnRetard {
            if let (Some(n), Some(e)) = (needed, eta) {
                pnotes.push(warn(format!(
                    "À {} par mois, le montant sera réuni vers {} : il faudrait {} par mois pour tenir la date, ou repousser la date, ou viser moins.",
                    euros(planned),
                    month_label(e),
                    euros(n)
                )));
            }
        }
        if state == State::Depasse {
            pnotes.push(warn(format!("La date est passée et il manque {} : choisis une nouvelle date ou marque le projet comme réalisé.", euros(remaining))));
        }
        if let (Some(m), Some(n)) = (measured, needed) {
            if state == State::EnRetard || state == State::ALHeure {
                if m >= n && n > 0 {
                    pnotes.push(info(format!(
                        "Sur 3 mois, le compte a progressé de {} par mois : au bon rythme.",
                        euros(m)
                    )));
                } else if n > 0 {
                    pnotes.push(info(format!("Sur 3 mois, le compte a progressé de {} par mois, moins que les {} nécessaires.", euros(m.max(0)), euros(n))));
                }
            }
        }
        Status {
            project: p.clone(),
            state,
            saved_cents: saved,
            remaining_cents: remaining,
            progress,
            account_name: account.map(|a| a.name.clone()),
            account_kind: account.map(|a| a.kind),
            months_left,
            needed_monthly_cents: needed,
            planned_monthly_cents: if state == State::Atteint || state == State::Realise {
                0
            } else {
                planned
            },
            eta: if state == State::Realise { None } else { eta },
            measured_monthly_cents: measured,
            placement: placement_for(months_left, p.kind),
            notes: pnotes,
        }
    };

    let mut list: Vec<Status> = active.iter().map(|p| status(p)).collect();
    // Les plus proches d'abord, sans date à la fin.
    list.sort_by_key(|s| {
        (
            s.project.target_date.is_none(),
            s.project.target_date,
            s.project.id,
        )
    });
    let mut done: Vec<Status> = projects
        .iter()
        .filter(|p| p.done_on.is_some())
        .map(status)
        .collect();
    done.sort_by_key(|s| std::cmp::Reverse(s.project.done_on));

    Summary {
        monthly_cents: list.iter().map(|s| s.planned_monthly_cents).sum(),
        target_cents: list.iter().map(|s| s.project.target_cents).sum(),
        saved_cents: list
            .iter()
            .map(|s| s.saved_cents.min(s.project.target_cents.max(0)))
            .sum(),
        late: list
            .iter()
            .filter(|s| matches!(s.state, State::EnRetard | State::Depasse))
            .count(),
        projects: list,
        done,
        reserved_by_account: reserved,
        notes,
        ..provisions(&provision_list, accounts, schedules, today)
    }
}

/// Une dépense qui revient : son enveloppe aujourd'hui et ce qu'il faut mettre de côté.
pub fn provision_status(
    p: &Project,
    accounts: &[Account],
    schedules: &[Schedule],
    today: NaiveDate,
) -> Status {
    let schedule = p
        .standing_id
        .and_then(|id| schedules.iter().find(|s| s.id == id));
    let mut eff = p.clone();
    let mut notes = vec![];
    let mut suspended = false;
    let mut next = None;
    match (p.standing_id, schedule) {
        (Some(_), Some(s)) => {
            eff.target_cents = s.amount_cents.max(0);
            eff.period_months = s.period_months;
            if eff.account_id.is_none() {
                eff.account_id = s.account_id;
            }
            match s.next_due {
                Some(d) => next = Some(d),
                None => {
                    suspended = true;
                    notes.push(info(format!(
                        "L'opération permanente « {} » est suspendue ou terminée : l'enveloppe ne se remplit plus.",
                        s.label
                    )));
                }
            }
        }
        (Some(_), None) => notes.push(warn(
            "L'opération permanente liée a été supprimée : Thunes garde le dernier montant et le dernier rythme connus.",
        )),
        _ => {}
    }
    let period = if eff.period_months == 0 {
        12
    } else {
        eff.period_months.clamp(1, 120)
    };
    eff.period_months = period;
    let amount = eff.target_cents.max(0);
    let window = match (next, eff.target_date) {
        (Some(n), _) => Some((n.checked_sub_months(Months::new(period)).unwrap_or(n), n)),
        (None, Some(anchor)) if !suspended => Some(due_window(anchor, period, today)),
        _ => None,
    };
    let stopped = p.done_on.is_some();
    let envelope = match window {
        Some((last, next)) if !stopped && !suspended => envelope_at(amount, last, next, today),
        _ => 0,
    };
    if let Some((_, n)) = window {
        eff.target_date = Some(n);
    }
    let monthly = if stopped || suspended || amount == 0 {
        0
    } else {
        ceil_euro(amount as f64 / period as f64)
    };
    let account = eff
        .account_id
        .and_then(|id| accounts.iter().find(|a| a.id == id));
    match account {
        Some(a) if a.archived => notes.push(warn(format!(
            "Le compte {} est archivé : choisis où l'enveloppe attend maintenant.",
            a.name
        ))),
        None if eff.account_id.is_some() => notes.push(warn(
            "Le compte de l'enveloppe a été supprimé : choisis-en un autre.",
        )),
        _ => {}
    }
    if eff.target_date.is_none() && !suspended {
        notes.push(warn(
            "Indique la date de la prochaine échéance pour que l'enveloppe se remplisse.",
        ));
    }
    let months_left = eff.target_date.map(|d| months_between(today, d));
    let placement = if period >= 4 && amount >= 300_00 {
        "Pour une échéance espacée, un virement mensuel vers un livret (Livret A, LDDS) garde l'enveloppe à part du compte courant et lui fait rapporter des intérêts jusqu'au paiement.".to_string()
    } else {
        "L'enveloppe peut rester sur le compte courant : Thunes la retire de ce que tu peux dépenser.".to_string()
    };
    if account.is_some_and(|a| {
        matches!(
            a.kind,
            AccountKind::Pea
                | AccountKind::PeaPme
                | AccountKind::Cto
                | AccountKind::Crypto
                | AccountKind::Per
                | AccountKind::Scpi
                | AccountKind::EpargneSalariale
                | AccountKind::Metaux
        )
    }) {
        notes.push(warn(
            "Une dépense qui revient se paie à date fixe : garde son enveloppe sur un compte courant ou un livret, pas sur un placement qui peut baisser ou être bloqué.",
        ));
    }
    let state = if stopped {
        State::Realise
    } else if suspended {
        State::Suspendue
    } else {
        State::Provision
    };
    Status {
        state,
        saved_cents: envelope,
        remaining_cents: (amount - envelope).max(0),
        progress: if amount > 0 {
            (envelope as f64 / amount as f64).min(1.0)
        } else {
            0.0
        },
        account_name: account.map(|a| a.name.clone()),
        account_kind: account.map(|a| a.kind),
        months_left,
        needed_monthly_cents: Some(monthly),
        planned_monthly_cents: monthly,
        eta: if stopped || suspended {
            None
        } else {
            eff.target_date
        },
        measured_monthly_cents: None,
        placement,
        notes,
        project: eff,
    }
}

/// Une échéance mérite qu'on propose une enveloppe quand elle pèse sur le mois
/// où elle tombe : au moins 150 €, ou un rythme d'au moins 6 mois. Une petite
/// assurance trimestrielle de 30 € n'a pas besoin d'enveloppe (audit métier v10).
pub const ENVELOPE_MIN_CENTS: Cents = 150_00;
fn worth_an_envelope(s: &Schedule) -> bool {
    s.amount_cents >= ENVELOPE_MIN_CENTS || s.period_months >= 6
}

/// Toutes les dépenses qui reviennent : enveloppes, total mensuel, suggestions.
pub fn provisions(
    list: &[Project],
    accounts: &[Account],
    schedules: &[Schedule],
    today: NaiveDate,
) -> Summary {
    let mut active = vec![];
    let mut done = vec![];
    for p in list {
        let st = provision_status(p, accounts, schedules, today);
        if st.state == State::Realise {
            done.push(st);
        } else {
            active.push(st);
        }
    }
    active.sort_by_key(|s| {
        (
            s.project.target_date.is_none(),
            s.project.target_date,
            s.project.id,
        )
    });
    done.sort_by_key(|s| std::cmp::Reverse(s.project.done_on));
    let mut by_account: BTreeMap<i64, Cents> = BTreeMap::new();
    let mut unassigned = 0;
    let month_end = crate::finance::forecast::month_end(today);
    for s in &active {
        // Échéance liée à une opération permanente qui tombe d'ici la fin du mois :
        // la prévision la compte déjà comme sortie à venir, l'enveloppe ne doit pas
        // être retirée une deuxième fois du « vrai disponible ».
        if s.project.standing_id.is_some() && s.project.target_date.is_some_and(|d| d <= month_end)
        {
            continue;
        }
        let usable = s
            .project
            .account_id
            .and_then(|id| accounts.iter().find(|a| a.id == id && !a.archived));
        match usable {
            Some(a) => *by_account.entry(a.id).or_default() += s.saved_cents,
            None => unassigned += s.saved_cents,
        }
    }
    let linked: Vec<i64> = list.iter().filter_map(|p| p.standing_id).collect();
    let suggestions = schedules
        .iter()
        .filter(|s| s.period_months >= 2 && s.amount_cents > 0 && s.next_due.is_some())
        .filter(|s| worth_an_envelope(s))
        .filter(|s| !linked.contains(&s.id))
        .cloned()
        .collect();
    Summary {
        projects: vec![],
        done: vec![],
        monthly_cents: 0,
        target_cents: 0,
        saved_cents: 0,
        late: 0,
        reserved_by_account: BTreeMap::new(),
        notes: vec![],
        provisions_monthly_cents: active.iter().map(|s| s.planned_monthly_cents).sum(),
        provisions_cents: active.iter().map(|s| s.saved_cents).sum(),
        provisions: active,
        provisions_done: done,
        provisions_by_account: by_account,
        provisions_unassigned_cents: unassigned,
        suggestions,
    }
}

const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

pub fn month_label(d: NaiveDate) -> String {
    format!("{} {}", MONTHS[d.month0() as usize], d.year())
}

/// Contrôles d'un projet en cours de saisie : jamais bloquants.
pub fn checks(p: &Project, today: NaiveDate) -> Vec<String> {
    let mut out = vec![];
    if p.is_provision() {
        if p.name.trim().is_empty() {
            out.push("Donne un nom à la dépense (« Taxe foncière », « Assurance auto »…).".into());
        }
        if p.standing_id.is_none() {
            if p.target_cents <= 0 {
                out.push("Indique le montant de la dépense.".into());
            }
            if p.target_date.is_none() {
                out.push("Indique la date de la prochaine échéance.".into());
            }
            if p.period_months == 1 {
                out.push("Une dépense de chaque mois se paie sur le budget du mois : une enveloppe sert surtout aux dépenses espacées (trimestre, année).".into());
            }
        }
        return out;
    }
    if p.name.trim().is_empty() {
        out.push("Donne un nom au projet (« Voyage au Japon », « Apport maison »…).".into());
    }
    if p.target_cents <= 0 {
        out.push("Indique le montant à réunir.".into());
    }
    if let Some(d) = p.target_date {
        if d <= today {
            out.push("La date est déjà passée : choisis une date à venir.".into());
        } else if d > add_months(today, 40 * 12) {
            out.push("Date à plus de 40 ans : vérifie l'année.".into());
        }
    }
    if p.account_id.is_none() && p.whole_account {
        out.push("Choisis le compte dédié au projet.".into());
    }
    if p.target_cents > 0 && p.saved_cents > p.target_cents && !p.whole_account {
        out.push("Le montant mis de côté dépasse l'objectif : le projet est déjà financé.".into());
    }
    if p.monthly_cents
        .is_some_and(|m| m > 0 && p.target_cents > 0 && m > p.target_cents)
    {
        out.push("L'effort mensuel dépasse le montant du projet : vérifie les chiffres.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn account(id: i64, kind: AccountKind) -> Account {
        Account {
            id,
            name: format!("Compte {id}"),
            institution: String::new(),
            kind,
            currency: "EUR".into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        }
    }
    fn val(account_id: i64, date: &str, value: Cents) -> Valuation {
        Valuation {
            id: 0,
            account_id,
            date: d(date),
            value_cents: value,
            source: "manual".into(),
            invested_cents: None,
        }
    }
    fn project(id: i64) -> Project {
        Project {
            id,
            name: format!("Projet {id}"),
            target_cents: 3_000_00,
            ..Default::default()
        }
    }

    #[test]
    fn months_are_counted_in_full_months() {
        assert_eq!(months_between(d("2026-12-05"), d("2027-12-05")), 12);
        assert_eq!(months_between(d("2026-12-05"), d("2027-12-04")), 11);
        assert_eq!(months_between(d("2026-12-05"), d("2026-11-01")), 0);
    }

    #[test]
    fn manual_project_needs_monthly_effort_to_meet_date() {
        let today = d("2026-12-05");
        let p = Project {
            saved_cents: 600_00,
            target_date: Some(d("2027-12-05")),
            ..project(1)
        };
        let s = summarize(&[p], &[], &[], &[], today);
        let st = &s.projects[0];
        assert_eq!(st.saved_cents, 600_00);
        assert_eq!(st.remaining_cents, 2_400_00);
        assert_eq!(st.months_left, Some(12));
        assert_eq!(st.needed_monthly_cents, Some(200_00));
        assert_eq!(st.planned_monthly_cents, 200_00);
        assert_eq!(st.state, State::ALHeure);
        assert_eq!(s.monthly_cents, 200_00);
    }

    #[test]
    fn chosen_effort_too_small_is_late_with_eta() {
        let today = d("2026-12-05");
        let p = Project {
            target_date: Some(d("2027-06-05")),
            monthly_cents: Some(250_00),
            ..project(1)
        };
        let s = summarize(&[p], &[], &[], &[], today);
        let st = &s.projects[0];
        assert_eq!(st.state, State::EnRetard);
        assert_eq!(st.needed_monthly_cents, Some(500_00));
        assert_eq!(st.eta, Some(d("2027-12-05")));
        assert_eq!(s.late, 1);
        assert!(st.notes.iter().any(|n| n.text.contains("décembre 2027")));
    }

    #[test]
    fn whole_account_counts_its_value_and_measures_pace() {
        let today = d("2026-12-05");
        let accounts = [account(7, AccountKind::Ldds)];
        let vals = [
            val(7, "2026-06-01", 500_00),
            val(7, "2026-09-05", 1_000_00),
            val(7, "2026-12-01", 1_600_00),
        ];
        let p = Project {
            account_id: Some(7),
            whole_account: true,
            target_date: Some(d("2027-12-05")),
            ..project(1)
        };
        let s = summarize(&[p], &accounts, &vals, &[], today);
        let st = &s.projects[0];
        assert_eq!(st.saved_cents, 1_600_00);
        assert_eq!(st.measured_monthly_cents, Some(200_00));
        assert_eq!(s.reserved_by_account.get(&7), Some(&1_600_00));
    }

    #[test]
    fn parts_are_capped_and_overbooking_is_flagged() {
        let today = d("2026-12-05");
        let accounts = [account(3, AccountKind::LivretA)];
        let vals = [val(3, "2026-11-01", 2_000_00)];
        let a = Project {
            account_id: Some(3),
            saved_cents: 1_500_00,
            ..project(1)
        };
        let b = Project {
            account_id: Some(3),
            saved_cents: 1_000_00,
            ..project(2)
        };
        let s = summarize(&[a, b], &accounts, &vals, &[], today);
        assert_eq!(s.reserved_by_account.get(&3), Some(&2_000_00));
        assert!(s.notes.iter().any(|n| n.text.contains("ne contient que")));
        assert_eq!(s.projects[0].state, State::SansDate);
    }

    #[test]
    fn short_project_on_stock_market_and_per_are_warned() {
        let today = d("2026-12-05");
        let accounts = [account(1, AccountKind::Pea), account(2, AccountKind::Per)];
        let a = Project {
            account_id: Some(1),
            whole_account: true,
            target_date: Some(d("2028-01-01")),
            ..project(1)
        };
        let b = Project {
            account_id: Some(2),
            whole_account: true,
            kind: ProjectKind::Voyage,
            ..project(2)
        };
        let c = Project {
            account_id: Some(2),
            whole_account: false,
            kind: ProjectKind::Apport,
            ..project(3)
        };
        let s = summarize(&[a, b, c], &accounts, &[], &[], today);
        let by = |id: i64| s.projects.iter().find(|x| x.project.id == id).unwrap();
        assert!(
            by(1)
                .notes
                .iter()
                .any(|n| n.level == "warning" && n.text.contains("PEA"))
        );
        assert!(
            by(2)
                .notes
                .iter()
                .any(|n| n.level == "warning" && n.text.contains("bloqué"))
        );
        assert!(by(3).notes.iter().all(|n| n.level == "info"));
        assert!(s.notes.iter().any(|n| n.text.contains("compté deux fois")));
    }

    #[test]
    fn reached_past_and_done_projects() {
        let today = d("2026-12-05");
        let reached = Project {
            saved_cents: 3_000_00,
            monthly_cents: Some(100_00),
            ..project(1)
        };
        let past = Project {
            saved_cents: 100_00,
            target_date: Some(d("2026-11-01")),
            ..project(2)
        };
        let done = Project {
            done_on: Some(d("2026-10-01")),
            ..project(3)
        };
        let s = summarize(&[reached, past, done], &[], &[], &[], today);
        let by = |id: i64| s.projects.iter().find(|x| x.project.id == id).unwrap();
        assert_eq!(by(1).state, State::Atteint);
        assert_eq!(by(1).planned_monthly_cents, 0);
        assert_eq!(by(2).state, State::Depasse);
        assert_eq!(s.done.len(), 1);
        assert_eq!(s.projects.len(), 2);
    }

    #[test]
    fn checks_never_block_but_explain() {
        let today = d("2026-12-05");
        let p = Project {
            target_date: Some(d("2026-01-01")),
            ..Default::default()
        };
        let c = checks(&p, today);
        assert_eq!(c.len(), 3);
    }

    fn provision(id: i64, amount: Cents, period: u32, due: &str) -> Project {
        Project {
            id,
            name: format!("Dépense {id}"),
            kind: ProjectKind::Provision,
            target_cents: amount,
            period_months: period,
            target_date: Some(d(due)),
            ..Default::default()
        }
    }

    #[test]
    fn due_window_rolls_the_anchor_both_ways() {
        let t = d("2026-12-07");
        assert_eq!(
            due_window(d("2020-10-15"), 12, t),
            (d("2026-10-15"), d("2027-10-15"))
        );
        assert_eq!(
            due_window(d("2030-10-15"), 12, t),
            (d("2026-10-15"), d("2027-10-15"))
        );
        assert_eq!(
            due_window(d("2026-12-07"), 3, t),
            (d("2026-09-07"), d("2026-12-07"))
        );
        assert_eq!(
            due_window(d("2026-01-31"), 1, t),
            (d("2026-11-30"), d("2026-12-31"))
        );
    }

    #[test]
    fn envelope_fills_with_time_and_empties_after_due_date() {
        // Taxe foncière 1 200 € le 15 octobre : 100 € par mois.
        let p = provision(1, 1_200_00, 12, "2026-10-15");
        let st = provision_status(&p, &[], &[], d("2027-04-15"));
        assert_eq!(st.state, State::Provision);
        assert_eq!(st.planned_monthly_cents, 100_00);
        assert_eq!(st.project.target_date, Some(d("2027-10-15")));
        // Six mois sur douze (182 jours sur 365).
        assert!((st.saved_cents - 600_00).abs() < 5_00, "{}", st.saved_cents);
        // Le jour de l'échéance, l'enveloppe est pleine ; le lendemain elle repart de zéro.
        let full = provision_status(&p, &[], &[], d("2027-10-15"));
        assert_eq!(full.saved_cents, 1_200_00);
        let next = provision_status(&p, &[], &[], d("2027-10-16"));
        assert!(next.saved_cents < 5_00);
        assert_eq!(next.project.target_date, Some(d("2028-10-15")));
    }

    #[test]
    fn provisions_are_apart_from_projects_and_counted_by_account() {
        let today = d("2027-04-15");
        let accounts = [account(3, AccountKind::LivretA)];
        let a = provision(1, 1_200_00, 12, "2026-10-15");
        let b = Project {
            account_id: Some(3),
            ..provision(2, 300_00, 3, "2027-06-15")
        };
        let stopped = Project {
            done_on: Some(d("2027-01-01")),
            ..provision(3, 500_00, 12, "2027-01-01")
        };
        let s = summarize(&[a, b, stopped, project(9)], &accounts, &[], &[], today);
        assert_eq!(s.projects.len(), 1);
        assert_eq!(
            s.monthly_cents, 0,
            "les projets sans date ni effort ne demandent rien"
        );
        assert_eq!(s.provisions.len(), 2);
        assert_eq!(s.provisions_done.len(), 1);
        assert_eq!(s.provisions_monthly_cents, 200_00);
        // Trimestre de 300 € : 61 jours sur 92 écoulés depuis le 15 mars.
        assert_eq!(
            s.provisions_by_account.get(&3),
            Some(&s.provisions[0].saved_cents)
        );
        assert!(s.provisions_unassigned_cents > 590_00);
        assert_eq!(
            s.provisions_cents,
            s.provisions_unassigned_cents + s.provisions[0].saved_cents
        );
        assert!(s.reserved_by_account.is_empty());
    }

    #[test]
    fn linked_standing_order_is_the_source_and_unlinked_ones_are_suggested() {
        let today = d("2027-04-15");
        let schedules = [
            Schedule {
                id: 5,
                label: "Assurance habitation".into(),
                amount_cents: 480_00,
                period_months: 12,
                next_due: Some(d("2027-07-01")),
                account_id: Some(3),
            },
            Schedule {
                id: 6,
                label: "Taxe foncière".into(),
                amount_cents: 1_200_00,
                period_months: 12,
                next_due: Some(d("2027-10-15")),
                account_id: None,
            },
            Schedule {
                id: 7,
                label: "Netflix".into(),
                amount_cents: 13_00,
                period_months: 1,
                next_due: Some(d("2027-04-20")),
                account_id: None,
            },
            Schedule {
                id: 9,
                label: "Petite assurance".into(),
                amount_cents: 30_00,
                period_months: 3,
                next_due: Some(d("2027-05-01")),
                account_id: None,
            },
            Schedule {
                id: 8,
                label: "Ancienne mutuelle".into(),
                amount_cents: 600_00,
                period_months: 12,
                next_due: None,
                account_id: None,
            },
        ];
        let p = Project {
            standing_id: Some(5),
            target_cents: 1,
            ..provision(1, 0, 1, "2020-01-01")
        };
        let s = summarize(
            &[p],
            &[account(3, AccountKind::CompteCourant)],
            &[],
            &schedules,
            today,
        );
        let st = &s.provisions[0];
        assert_eq!(st.project.target_cents, 480_00);
        assert_eq!(st.project.period_months, 12);
        assert_eq!(st.project.target_date, Some(d("2027-07-01")));
        assert_eq!(st.project.account_id, Some(3));
        assert_eq!(st.planned_monthly_cents, 40_00);
        assert_eq!(
            s.suggestions.iter().map(|x| x.id).collect::<Vec<_>>(),
            vec![6]
        );
        let paused = Schedule {
            next_due: None,
            ..schedules[0].clone()
        };
        let p2 = Project {
            standing_id: Some(5),
            ..provision(1, 0, 12, "2020-01-01")
        };
        let st = provision_status(&p2, &[], &[paused], today);
        assert_eq!(st.state, State::Suspendue);
        assert_eq!(st.saved_cents, 0);
        assert_eq!(st.planned_monthly_cents, 0);
    }

    #[test]
    fn provision_checks() {
        let p = Project {
            kind: ProjectKind::Provision,
            period_months: 1,
            ..Default::default()
        };
        let c = checks(&p, d("2027-01-01"));
        assert_eq!(c.len(), 4);
    }
}
