//! Named savings projects: a trip, a car, the down payment for a purchase…
//!
//! A project has a target amount, an (optional) date and funding: a whole account
//! dedicated to it, a reserved share of an account, or an amount set aside noted by
//! hand. The engine derives what is already there, the monthly effort needed, the
//! date reached at the planned pace, and checks that the investment suits the
//! horizon (stock market in the short term, locked PER…).
//!
//! This module is the single source: the savings plan (salary::advice) takes the
//! total monthly effort from it, and emergency savings don't count money reserved
//! for projects.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{Account, AccountKind, Cents, Valuation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    #[serde(rename = "voyage")]
    Trip,
    #[serde(rename = "voiture")]
    Car,
    /// Down payment for buying the main residence.
    #[serde(rename = "apport")]
    DownPayment,
    #[serde(rename = "travaux")]
    Renovation,
    #[serde(rename = "mariage")]
    Wedding,
    #[serde(rename = "naissance")]
    Birth,
    #[serde(rename = "etudes")]
    Studies,
    #[serde(rename = "equipement")]
    Equipment,
    #[default]
    #[serde(rename = "autre")]
    Other,
    /// Recurring expense (property tax, insurance…): a provision that fills up each
    /// month and empties on the due date.
    Provision,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trip => "Voyage",
            Self::Car => "Voiture",
            Self::DownPayment => "Apport immobilier",
            Self::Renovation => "Travaux",
            Self::Wedding => "Mariage ou pacs",
            Self::Birth => "Naissance",
            Self::Studies => "Études",
            Self::Equipment => "Équipement",
            Self::Other => "Autre projet",
            Self::Provision => "Dépense qui revient",
        }
    }
}

/// A project as entered by the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// 0 = new project.
    pub id: i64,
    pub name: String,
    pub kind: ProjectKind,
    pub target_cents: Cents,
    /// Date by which the money must be there.
    pub target_date: Option<NaiveDate>,
    /// Account holding the project's money.
    pub account_id: Option<i64>,
    /// true: the whole account is dedicated to the project (its value is authoritative).
    /// false: only `saved_cents` is reserved on this account.
    pub whole_account: bool,
    /// Amount already set aside: reserved share of the account, or noted by hand without an account.
    pub saved_cents: Cents,
    /// Chosen monthly effort; absent = the one needed to meet the date.
    pub monthly_cents: Option<Cents>,
    /// Person concerned; absent = household project.
    pub person_id: Option<i64>,
    pub note: String,
    pub created_on: Option<NaiveDate>,
    /// Project completed (the money has been spent): kept for the record, excluded
    /// from calculations. For a recurring expense: stopped (no more provision).
    pub done_on: Option<NaiveDate>,
    /// Recurring expense: how many months between occurrences (12 = every year).
    /// `target_cents` is its amount and `target_date` one of its due dates.
    pub period_months: u32,
    /// Recurring expense: standing order giving the amount, the frequency and the
    /// due date (it overrides the fields above).
    pub standing_id: Option<i64>,
    /// Amount set aside over time (projects not tied to a whole account): one point
    /// per day the amount changed, oldest first. Draws the trajectory; a whole
    /// account uses its own valuations instead.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<SavedPoint>,
}

/// Amount set aside for a project on a given day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPoint {
    pub date: NaiveDate,
    pub cents: Cents,
}

impl Project {
    /// Records today's amount set aside (one point per day, the last one wins).
    pub fn record_saved(&mut self, today: NaiveDate) {
        if self.whole_account || self.is_provision() {
            self.history.clear();
            return;
        }
        match self.history.last_mut() {
            Some(last) if last.date == today => last.cents = self.saved_cents,
            Some(last) if last.cents == self.saved_cents => {}
            _ => self.history.push(SavedPoint {
                date: today,
                cents: self.saved_cents,
            }),
        }
    }
}

impl Default for Project {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind: ProjectKind::Other,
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
            history: Vec::new(),
        }
    }
}

impl Project {
    pub fn is_provision(&self) -> bool {
        self.kind == ProjectKind::Provision
    }
}

/// Schedule of a recurring expense, as given by a standing order (`standing`):
/// the provisions engine only reads this from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    /// ID of the standing order.
    pub id: i64,
    pub label: String,
    /// Amount of the expense, positive.
    pub amount_cents: Cents,
    pub period_months: u32,
    /// Next due date from today; absent if suspended or ended.
    pub next_due: Option<NaiveDate>,
    pub account_id: Option<i64>,
}

/// Frequencies offered for a recurring expense, in months.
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

/// Due dates of a series every `period` months from `anchor`: the first one on or
/// after `today`, and the one before.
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
    // Estimate the index, then adjust.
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

/// What the envelope should hold today: the share of the amount matching the time
/// elapsed since the previous due date (to the day).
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
    /// The amount has been reached.
    #[serde(rename = "atteint")]
    Reached,
    /// The planned pace meets the date.
    #[serde(rename = "a_l_heure")]
    OnTrack,
    /// The planned pace is not enough for the date.
    #[serde(rename = "en_retard")]
    Late,
    /// The date has passed without the amount being reached.
    #[serde(rename = "depasse")]
    Overdue,
    /// No date: show when the planned pace gets there.
    #[serde(rename = "sans_date")]
    NoDate,
    /// Project completed.
    #[serde(rename = "realise")]
    Done,
    /// Recurring expense: the envelope fills up until the due date.
    Provision,
    /// Recurring expense whose standing order is suspended or ended.
    #[serde(rename = "suspendue")]
    Suspended,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// "warning" (to fix) or "info".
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
    /// Full months left before the date (0 if it has passed).
    pub months_left: Option<i64>,
    /// Monthly effort needed to meet the date.
    pub needed_monthly_cents: Option<Cents>,
    /// Effort used: the chosen one, otherwise the one needed.
    pub planned_monthly_cents: Cents,
    /// Date on which the amount is reached at the pace used.
    pub eta: Option<NaiveDate>,
    /// Observed growth of the dedicated account over the last 3 months, per month.
    pub measured_monthly_cents: Option<Cents>,
    /// Where to put the money for this horizon.
    pub placement: String,
    pub notes: Vec<Note>,
    /// Saved amount over time against the steady path to the target
    /// (dated projects not reached yet).
    pub trajectory: Option<Trajectory>,
}

/// One month of a project's trajectory (amounts at the start of the month, the
/// current month at today's amount).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrajectoryPoint {
    /// First day of the month.
    pub month: NaiveDate,
    /// Amount actually set aside (past months and the current one).
    pub saved_cents: Option<Cents>,
    /// "Where I should be": the steady path from the start to the target.
    pub steady_cents: Cents,
    /// Where the planned monthly effort leads (current month onwards).
    pub planned_cents: Option<Cents>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trajectory {
    /// Start of the steady path (project creation, or first known amount).
    pub start: NaiveDate,
    pub start_cents: Cents,
    pub points: Vec<TrajectoryPoint>,
    /// Amount set aside today minus the steady path today: > 0 ahead, < 0 behind.
    /// Absent when the project started this month (nothing to compare yet).
    pub gap_cents: Option<Cents>,
}

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Trajectory of a dated project: what was set aside each month (account
/// valuations for a whole account, the recorded amounts otherwise), the steady
/// path from the start to the target, and where the planned effort leads.
/// `saved_now` is the amount counted today (same as the status).
pub fn trajectory(
    p: &Project,
    account_points: Option<&[(NaiveDate, Cents)]>,
    saved_now: Cents,
    planned_monthly: Cents,
    today: NaiveDate,
) -> Option<Trajectory> {
    let end = p.target_date?;
    let target = p.target_cents.max(0);
    if target == 0 || end <= today || saved_now >= target {
        return None;
    }
    // Amount known at a date (None before anything was known).
    let history: Vec<(NaiveDate, Cents)> = match account_points {
        Some(pts) => pts.iter().map(|(d, v)| (*d, (*v).max(0))).collect(),
        None => p.history.iter().map(|h| (h.date, h.cents)).collect(),
    };
    let known = |d: NaiveDate| -> Option<Cents> {
        if d >= today {
            return Some(saved_now);
        }
        value_at(&history, d)
    };
    // Start: creation date, else the first known amount, else today.
    let first_known = history.first().map(|(d, _)| *d);
    let start = p.created_on.or(first_known).unwrap_or(today).min(today);
    // Amount at the start: the first amount known on or after it, else today's.
    let start_cents = value_at(&history, start)
        .or_else(|| history.iter().find(|(d, _)| *d >= start).map(|(_, v)| *v))
        .unwrap_or(saved_now)
        .min(target);
    let first_month = month_start(start);
    let last_month = month_start(end);
    let total_days = (end - start).num_days().max(1) as f64;
    let steady_at = |d: NaiveDate| -> Cents {
        let done = ((d - start).num_days().max(0) as f64 / total_days).min(1.0);
        start_cents + ((target - start_cents) as f64 * done).round() as Cents
    };
    let this_month = month_start(today);
    let mut points = vec![];
    let mut m = first_month;
    while m <= last_month && points.len() < 600 {
        let is_past = m < this_month;
        // Past months: the amount at the start of the month (the start itself for
        // the first one); the current month: today.
        let at = if m == this_month { today } else { m.max(start) };
        let saved = if m <= this_month {
            known(at).or(if m == first_month {
                Some(start_cents)
            } else {
                None
            })
        } else {
            None
        };
        let planned = (!is_past).then(|| {
            let months = months_between(this_month, m);
            (saved_now + planned_monthly * months).min(target)
        });
        points.push(TrajectoryPoint {
            month: m,
            saved_cents: saved,
            steady_cents: steady_at(if m == this_month { today } else { at }),
            planned_cents: planned,
        });
        m = add_months(m, 1);
    }
    // The last point lands on the target date itself.
    if let Some(last) = points.last_mut() {
        last.steady_cents = target;
    }
    let gap = (this_month > first_month).then(|| saved_now - steady_at(today));
    Some(Trajectory {
        start,
        start_cents,
        points,
        gap_cents: gap,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub projects: Vec<Status>,
    /// Completed projects, most recent first.
    pub done: Vec<Status>,
    /// Total monthly effort of ongoing projects.
    pub monthly_cents: Cents,
    pub target_cents: Cents,
    pub saved_cents: Cents,
    pub late: usize,
    /// Money reserved for projects, per account (capped at the account's value).
    pub reserved_by_account: BTreeMap<i64, Cents>,
    /// Issues affecting several projects (account reserved twice…).
    pub notes: Vec<Note>,
    /// Recurring expenses (provisions), from the nearest due date to the furthest.
    /// In each `Status`: `project.target_cents` = amount, `project.target_date` =
    /// next due date, `project.period_months` = frequency (from the linked standing
    /// order if there is one), `saved_cents` = envelope contents.
    pub provisions: Vec<Status>,
    /// Stopped provisions, for the record.
    pub provisions_done: Vec<Status>,
    /// Total to set aside each month for recurring expenses.
    pub provisions_monthly_cents: Cents,
    /// Total of the envelopes today.
    pub provisions_cents: Cents,
    /// Envelopes per account where the money is waiting (not capped).
    pub provisions_by_account: BTreeMap<i64, Cents>,
    /// Envelopes without a specific account: they wait on the current accounts.
    pub provisions_unassigned_cents: Cents,
    /// Infrequent standing orders (quarterly, yearly…) not yet provisioned.
    pub suggestions: Vec<Schedule>,
}

pub fn euros(c: Cents) -> String {
    crate::finance::euros(c)
}

/// Full months between two dates (0 if `to` has passed).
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

/// Rounded up to the next euro.
fn ceil_euro(c: f64) -> Cents {
    ((c / 100.0).ceil() * 100.0) as Cents
}

/// Value of an account at a date, from its sorted valuations.
fn value_at(points: &[(NaiveDate, Cents)], date: NaiveDate) -> Option<Cents> {
    let idx = points.partition_point(|(d, _)| *d <= date);
    (idx > 0).then(|| points[idx - 1].1)
}

/// Where to put a project's money depending on the time left.
pub fn placement_for(months: Option<i64>, kind: ProjectKind) -> String {
    let base = match months {
        None => "Sans date, un support disponible à tout moment et sans risque convient : Livret A ou LDDS.".to_string(),
        Some(m) if m < 24 => "Moins de 2 ans : on utilise en général un livret (Livret A, LDDS, LEP si tu y as droit). En bourse, une baisse n'aurait pas le temps de se rattraper.".to_string(),
        Some(m) if m < 60 => "Entre 2 et 5 ans : livrets, ou fonds en euros d'une assurance vie (capital garanti par l'assureur, souvent avant frais de gestion). La bourse reste risquée sur cette durée.".to_string(),
        Some(m) if m < 96 => "Entre 5 et 8 ans : une assurance vie peut mêler fonds en euros et une part d'actions, réduite à l'approche de la date. Cette part peut perdre de la valeur.".to_string(),
        Some(_) => "Plus de 8 ans : un PEA ou une assurance vie peut contenir une part d'actions, réduite dans les 2 à 3 dernières années. Le rendement espéré est plus élevé, avec un risque de perte en capital.".to_string(),
    };
    match kind {
        ProjectKind::DownPayment => format!(
            "{base} Le PEL, l'épargne salariale (déblocage pour la résidence principale) et même le PER (sortie anticipée pour la résidence principale) peuvent aussi servir à l'apport."
        ),
        _ => base,
    }
}

/// End of the exceptional release of employee savings opened on 29/12/2026.
const EXCEPTIONAL_RELEASE_END: NaiveDate = NaiveDate::from_ymd_opt(2027, 12, 29).unwrap();

/// Is the account suitable for this project?
fn account_notes(
    kind: AccountKind,
    months: Option<i64>,
    project: ProjectKind,
    today: NaiveDate,
) -> Vec<Note> {
    let mut out = vec![];
    let short = months.is_none_or(|m| m < 60);
    match kind {
        AccountKind::Per if project != ProjectKind::DownPayment => out.push(warn(
            "Un PER est bloqué jusqu'à la retraite : seul l'achat de la résidence principale (ou un accident de la vie) permet d'en sortir avant. Il ne convient pas à ce projet.",
        )),
        AccountKind::Per => out.push(info("Le PER peut être débloqué pour acheter ta résidence principale ; la part versée déduite de tes impôts sera alors imposée.")),
        AccountKind::EmployeeSavings => {
            if matches!(project, ProjectKind::DownPayment | ProjectKind::Wedding | ProjectKind::Birth) {
                out.push(info("L'épargne salariale (PEE) se débloque pour ce type d'événement : demande-le dans les 6 mois qui suivent (acte d'achat, mariage ou pacs, naissance d'un 3e enfant ; de tout enfant pour la participation)."));
            } else {
                out.push(warn("L'épargne salariale (PEE) est bloquée 5 ans, sauf cas précis (résidence principale, mariage, 3e enfant…). Vérifie que l'argent sera disponible à la date."));
            }
            // Exceptional release, one year from 29/12/2026 (F2142).
            if today < EXCEPTIONAL_RELEASE_END {
                out.push(info("Jusqu'au 28/12/2027, tu peux débloquer une seule fois jusqu'à 7 500 € d'intéressement et de participation placés avant 2027, pour acheter un bien ou un service. L'argent investi en actions de l'entreprise demande son accord."));
            }
        }
        AccountKind::Pel => out.push(info("Retirer de l'argent d'un PEL le clôture. Il convient si tu le vides pour ce projet.")),
        AccountKind::Pea | AccountKind::PeaPme if short => out.push(warn(
            "Projet à moins de 5 ans sur un PEA : la bourse peut baisser au mauvais moment, et un retrait avant 5 ans clôture le plan. Un livret évite ce risque à l'approche de la date.",
        )),
        AccountKind::Cto | AccountKind::Crypto | AccountKind::Scpi | AccountKind::PreciousMetals if short => out.push(warn(
            "Projet à moins de 5 ans sur un placement risqué : sa valeur peut baisser juste avant la date. Pour l'argent dont tu as besoin bientôt, un livret est plus sûr.",
        )),
        AccountKind::Scpi => out.push(info("Les parts de SCPI peuvent mettre des mois à se revendre : prévois la vente bien avant la date.")),
        AccountKind::LifeInsurance if months.is_some_and(|m| m < 24) => out.push(info(
            "Sur une assurance vie, seul le fonds en euros garantit le capital (souvent avant frais de gestion, selon l'assureur) : les unités de compte peuvent baisser.",
        )),
        AccountKind::CurrentAccount if months.is_none_or(|m| m > 6) => out.push(info(
            "Sur le compte courant, l'argent ne rapporte rien et se mélange aux dépenses. Un livret dédié rend le projet visible et rapporte des intérêts.",
        )),
        _ => {}
    }
    out
}

/// State of each project and totals, from the accounts and their valuations.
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

    // Reservations per account: a whole account, or shares.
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
            State::Done
        } else if remaining == 0 {
            State::Reached
        } else {
            match (p.target_date, needed) {
                (Some(d), _) if d <= today => State::Overdue,
                (Some(_), Some(n)) if planned >= n => State::OnTrack,
                (Some(_), _) => State::Late,
                (None, _) => State::NoDate,
            }
        };
        // Observed pace: only for a whole account tracked for more than 2 months.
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
            pnotes.extend(account_notes(a.kind, months_left, p.kind, today));
        } else if p.account_id.is_some() {
            pnotes.push(warn(
                "Le compte de ce projet a été supprimé : choisis-en un autre.",
            ));
        }
        if state == State::Late {
            if let (Some(n), Some(e)) = (needed, eta) {
                pnotes.push(warn(format!(
                    "À {} par mois, le montant sera réuni vers {} : il faudrait {} par mois pour tenir la date, ou repousser la date, ou viser moins.",
                    euros(planned),
                    month_label(e),
                    euros(n)
                )));
            }
        }
        if state == State::Overdue {
            pnotes.push(warn(format!("La date est passée et il manque {} : choisis une nouvelle date ou marque le projet comme réalisé.", euros(remaining))));
        }
        if let (Some(m), Some(n)) = (measured, needed) {
            if state == State::Late || state == State::OnTrack {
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
            planned_monthly_cents: if state == State::Reached || state == State::Done {
                0
            } else {
                planned
            },
            eta: if state == State::Done { None } else { eta },
            measured_monthly_cents: measured,
            placement: placement_for(months_left, p.kind),
            notes: pnotes,
            trajectory: if state == State::Done {
                None
            } else {
                trajectory(
                    p,
                    match (p.account_id, p.whole_account) {
                        (Some(id), true) => Some(points.get(&id).map(Vec::as_slice).unwrap_or(&[])),
                        _ => None,
                    },
                    saved,
                    planned,
                    today,
                )
            },
        }
    };

    let mut list: Vec<Status> = active.iter().map(|p| status(p)).collect();
    // Nearest first, undated last.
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
            .filter(|s| matches!(s.state, State::Late | State::Overdue))
            .count(),
        projects: list,
        done,
        reserved_by_account: reserved,
        notes,
        ..provisions(&provision_list, accounts, schedules, today)
    }
}

/// A recurring expense: its envelope today and what needs to be set aside.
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
                | AccountKind::EmployeeSavings
                | AccountKind::PreciousMetals
        )
    }) {
        notes.push(warn(
            "Une dépense qui revient se paie à date fixe : garde son enveloppe sur un compte courant ou un livret, pas sur un placement qui peut baisser ou être bloqué.",
        ));
    }
    let state = if stopped {
        State::Done
    } else if suspended {
        State::Suspended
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
        trajectory: None,
        project: eff,
    }
}

/// A due date deserves an envelope suggestion when it weighs on the month it falls
/// in: at least €150, or a frequency of at least 6 months. A small €30 quarterly
/// insurance doesn't need an envelope (domain audit v10).
pub const ENVELOPE_MIN_CENTS: Cents = 150_00;
fn worth_an_envelope(s: &Schedule) -> bool {
    s.amount_cents >= ENVELOPE_MIN_CENTS || s.period_months >= 6
}

/// All recurring expenses: envelopes, monthly total, suggestions.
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
        if st.state == State::Done {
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
        // Due date linked to a standing order falling before the end of the month:
        // the forecast already counts it as an upcoming outflow, so the envelope must
        // not be subtracted a second time from the "truly available" amount.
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

/// Checks on a project being entered: never blocking.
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
        assert_eq!(st.state, State::OnTrack);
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
        assert_eq!(st.state, State::Late);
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
        assert_eq!(s.projects[0].state, State::NoDate);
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
            kind: ProjectKind::Trip,
            ..project(2)
        };
        let c = Project {
            account_id: Some(2),
            whole_account: false,
            kind: ProjectKind::DownPayment,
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
        assert_eq!(by(1).state, State::Reached);
        assert_eq!(by(1).planned_monthly_cents, 0);
        assert_eq!(by(2).state, State::Overdue);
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
        // Property tax of €1,200 on 15 October: €100 per month.
        let p = provision(1, 1_200_00, 12, "2026-10-15");
        let st = provision_status(&p, &[], &[], d("2027-04-15"));
        assert_eq!(st.state, State::Provision);
        assert_eq!(st.planned_monthly_cents, 100_00);
        assert_eq!(st.project.target_date, Some(d("2027-10-15")));
        // Six months out of twelve (182 days out of 365).
        assert!((st.saved_cents - 600_00).abs() < 5_00, "{}", st.saved_cents);
        // On the due date the envelope is full; the next day it starts again from zero.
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
            "projects with neither date nor effort require nothing"
        );
        assert_eq!(s.provisions.len(), 2);
        assert_eq!(s.provisions_done.len(), 1);
        assert_eq!(s.provisions_monthly_cents, 200_00);
        // €300 quarterly: 61 days out of 92 elapsed since 15 March.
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
            &[account(3, AccountKind::CurrentAccount)],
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
        assert_eq!(st.state, State::Suspended);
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

    #[test]
    fn trajectory_compares_saved_amounts_with_the_steady_path() {
        // 1,000 € on 1 Jan, 12,000 € wanted on 1 Jan next year: 11,000 € over 12 months.
        let mut p = project(1);
        p.target_cents = 12_000_00;
        p.target_date = Some(d("2027-01-01"));
        p.created_on = Some(d("2026-01-01"));
        p.history = vec![
            SavedPoint {
                date: d("2026-01-01"),
                cents: 1_000_00,
            },
            SavedPoint {
                date: d("2026-04-10"),
                cents: 3_000_00,
            },
        ];
        let today = d("2026-07-01");
        let t = trajectory(&p, None, 5_000_00, 1_000_00, today).unwrap();
        assert_eq!(t.start_cents, 1_000_00);
        assert_eq!(t.points.first().unwrap().month, d("2026-01-01"));
        assert_eq!(t.points.last().unwrap().month, d("2027-01-01"));
        assert_eq!(t.points.last().unwrap().steady_cents, 12_000_00);
        // April starts before the 10th: still 1,000 €; May: 3,000 €; July = today.
        let at = |m: &str| t.points.iter().find(|x| x.month == d(m)).unwrap();
        assert_eq!(at("2026-04-01").saved_cents, Some(1_000_00));
        assert_eq!(at("2026-05-01").saved_cents, Some(3_000_00));
        assert_eq!(at("2026-07-01").saved_cents, Some(5_000_00));
        assert_eq!(at("2026-08-01").saved_cents, None);
        // Planned: 5,000 € today + 1,000 € a month, capped at the target.
        assert_eq!(at("2026-06-01").planned_cents, None);
        assert_eq!(at("2026-07-01").planned_cents, Some(5_000_00));
        assert_eq!(at("2026-09-01").planned_cents, Some(7_000_00));
        assert_eq!(at("2027-01-01").planned_cents, Some(11_000_00));
        // Halfway in days (181/365): steady ≈ 1,000 + 11,000 × 0.496 ≈ 6,455 €, so behind.
        let gap = t.gap_cents.unwrap();
        assert!((-1_500_00..=-1_400_00).contains(&gap), "{gap}");
    }

    #[test]
    fn trajectory_of_a_whole_account_follows_its_valuations() {
        let mut p = project(1);
        p.account_id = Some(1);
        p.whole_account = true;
        p.target_cents = 2_000_00;
        p.target_date = Some(d("2027-01-01"));
        p.created_on = Some(d("2026-10-15"));
        let pts = vec![(d("2026-09-01"), 500_00), (d("2026-11-01"), 800_00)];
        let t = trajectory(&p, Some(&pts), 900_00, 400_00, d("2026-12-05")).unwrap();
        assert_eq!(t.start_cents, 500_00);
        let saved: Vec<_> = t.points.iter().map(|x| x.saved_cents).collect();
        assert_eq!(saved, vec![Some(500_00), Some(800_00), Some(900_00), None]);
        assert!(t.gap_cents.is_some());
    }

    #[test]
    fn no_trajectory_without_a_date_or_once_reached() {
        let mut p = project(1);
        p.target_cents = 1_000_00;
        assert!(trajectory(&p, None, 0, 100_00, d("2026-12-05")).is_none());
        p.target_date = Some(d("2027-06-01"));
        assert!(trajectory(&p, None, 1_000_00, 100_00, d("2026-12-05")).is_none());
        // Created this month: drawn, but no gap to report yet.
        p.created_on = Some(d("2026-12-01"));
        let t = trajectory(&p, None, 200_00, 100_00, d("2026-12-05")).unwrap();
        assert_eq!(t.gap_cents, None);
    }

    #[test]
    fn saved_amounts_are_recorded_once_a_day() {
        let mut p = project(1);
        p.saved_cents = 100_00;
        p.record_saved(d("2026-12-01"));
        p.saved_cents = 150_00;
        p.record_saved(d("2026-12-01"));
        p.record_saved(d("2026-12-02"));
        p.saved_cents = 200_00;
        p.record_saved(d("2026-12-03"));
        assert_eq!(
            p.history,
            vec![
                SavedPoint {
                    date: d("2026-12-01"),
                    cents: 150_00
                },
                SavedPoint {
                    date: d("2026-12-03"),
                    cents: 200_00
                },
            ]
        );
    }

    #[test]
    fn employee_savings_exceptional_release_is_dated() {
        let notes = |day| {
            account_notes(
                AccountKind::EmployeeSavings,
                Some(12),
                ProjectKind::Other,
                NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap(),
            )
            .iter()
            .filter(|n| n.text.contains("7 500 €"))
            .count()
        };
        assert_eq!(notes("2027-12-28"), 1);
        assert_eq!(notes("2027-12-29"), 0);
    }
}
