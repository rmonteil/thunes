//! Retraite obligatoire : ce que la personne a déjà acquis (relevé de carrière
//! info-retraite, bulletins de paie), ce qu'elle acquerra d'ici son départ, et
//! la pension estimée selon l'âge de départ.
//!
//! Tout est exprimé en euros d'aujourd'hui : les revenus passés sont revalorisés
//! avec l'inflation (comme les coefficients de revalorisation des salaires
//! portés au compte), les revenus futurs sont supposés stables en pouvoir d'achat.
//!
//! Régimes calculés : régime général et régimes alignés (base), Agirc-Arrco
//! (complémentaire des salariés du privé), fonction publique (base). Les autres
//! (complémentaires des indépendants, Ircantec, régimes spéciaux…) se saisissent
//! d'après le relevé. Une estimation officielle (EIG, simulateur info-retraite)
//! sert d'étalon : les autres âges de départ sont ajustés dessus.

pub mod pdf;
pub mod rules;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;
use rules::*;

// ------------------------------------------------------------------ données saisies

/// Situation professionnelle, qui décide des régimes qui continuent de s'alimenter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Salarié du privé : régime général + Agirc-Arrco.
    #[default]
    Salarie,
    /// Fonctionnaire titulaire : pension de la fonction publique.
    Fonctionnaire,
    /// Indépendant (artisan, commerçant, micro-entrepreneur, libéral).
    Independant,
    /// Sans activité (au foyer, chômage non indemnisé…) : plus de droits nouveaux.
    SansActivite,
    /// Déjà retraité : la pension versée est connue.
    Retraite,
}

/// Revenu porté au compte du régime de base pour une année (relevé de carrière).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YearIncome {
    pub year: i32,
    /// Revenu brut de l'année, en euros de l'époque (centimes).
    pub income_cents: Cents,
    /// Trimestres validés cette année-là (sinon déduits du revenu).
    #[serde(default)]
    pub quarters: Option<u32>,
}

/// Montant donné par un document officiel (estimation indicative globale,
/// simulateur info-retraite), pour un âge de départ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfficialEstimate {
    /// Âge de départ, en mois (62 ans et 9 mois = 753).
    pub age_months: u32,
    /// Montant mensuel, tous régimes.
    pub monthly_cents: Cents,
    /// Montant brut (sinon net de prélèvements sociaux).
    #[serde(default)]
    pub gross: bool,
}

/// Pension d'un autre régime, saisie d'après le relevé (Ircantec, complémentaire
/// des indépendants, régime spécial…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OtherPension {
    pub label: String,
    /// Montant mensuel brut à taux plein.
    pub monthly_gross_cents: Cents,
}

/// Ce que l'on sait de la retraite d'une personne (un par personne, chiffré dans le coffre).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub person_id: i64,
    pub status: Status,
    /// Date du relevé de carrière : ses totaux valent jusqu'au 31 décembre de l'année précédente.
    pub statement_date: Option<NaiveDate>,
    /// Trimestres validés tous régimes, d'après le relevé.
    pub quarters: Option<u32>,
    /// Revenus portés au compte du régime de base, année par année.
    pub incomes: Vec<YearIncome>,
    /// Points Agirc-Arrco acquis, d'après le relevé.
    pub agirc_arrco_points: Option<f64>,
    pub other: Vec<OtherPension>,
    pub official: Vec<OfficialEstimate>,
    /// Année du premier emploi (sans relevé : carrière supposée continue depuis).
    pub career_start_year: Option<i32>,
    /// Revenu annuel brut actuel, pour les années à venir (sinon : bulletins, puis budget).
    pub annual_income_cents: Option<Cents>,
    /// Fonctionnaire : traitement indiciaire brut mensuel (hors primes).
    pub civil_servant_monthly_cents: Option<Cents>,
    /// Âge d'arrêt de l'activité, en mois (sinon : l'âge de départ).
    pub stop_age_months: Option<u32>,
    /// Âge de départ choisi, en mois (sinon : le premier âge du taux plein).
    pub claim_age_months: Option<u32>,
    /// Enfants eus ou élevés (sinon : les enfants du foyer).
    pub children: Option<u32>,
    /// Déjà retraité : pension nette mensuelle versée aujourd'hui, tous régimes.
    /// Ancienne saisie, gardée en repli : la pension se lit dans le budget
    /// (ligne « Pension, retraite » de la personne), source unique.
    pub current_pension_cents: Option<Cents>,
    /// La situation a été choisie (réponse à « Touches-tu déjà ta retraite ? »
    /// ou choix dans la liste) : on ne repose plus la question.
    pub status_confirmed: bool,
    pub note: String,
}

impl Record {
    pub fn is_empty(&self) -> bool {
        Record {
            person_id: self.person_id,
            ..Record::default()
        } == *self
    }
}

/// Ce que Thunes sait par ailleurs, utile à l'estimation.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub birth: Option<NaiveDate>,
    pub today: NaiveDate,
    /// Brut des bulletins par année : (total en centimes, nombre de mois).
    pub payslip_years: BTreeMap<i32, (Cents, u32)>,
    /// Brut annuel des 12 derniers mois de bulletins (annualisé), s'il y en a au moins 3.
    pub payslip_trailing_gross: Option<Cents>,
    /// Salaire net versé mensuel du budget (repli sans bulletins).
    pub budget_net_monthly: Option<Cents>,
    /// Pension nette versée mensuelle du budget (lignes « Pension, retraite »
    /// de la personne) : la pension d'un retraité, saisie une seule fois.
    pub budget_pension_monthly: Option<Cents>,
    /// Enfants du foyer.
    pub children: u32,
    /// Inflation supposée pour les années non publiées.
    pub inflation: f64,
}

// ------------------------------------------------------------------ résultats

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Estimation officielle reprise ou étalon.
    Officielle,
    /// Relevé de carrière renseigné.
    Releve,
    /// Bulletins de paie ou carrière supposée : ordre de grandeur.
    Approximative,
}

/// Pension pour un âge de départ.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Claim {
    pub age_months: u32,
    pub date: NaiveDate,
    /// Trimestres au départ, tous régimes.
    pub quarters: u32,
    /// Trimestres manquants pour le taux plein (décote), au plus 20.
    pub decote_quarters: u32,
    /// Trimestres de surcote.
    pub surcote_quarters: u32,
    pub full_rate: bool,
    /// Montants mensuels bruts, euros d'aujourd'hui.
    pub base_gross_cents: Cents,
    pub complementary_gross_cents: Cents,
    pub other_gross_cents: Cents,
    pub gross_cents: Cents,
    /// Net de prélèvements sociaux (taux normal), avant impôt sur le revenu.
    pub net_cents: Cents,
    /// Montant repris tel quel d'une estimation officielle.
    pub official: bool,
}

/// Une donnée qui améliorerait l'estimation, et où la saisir.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Missing {
    pub field: &'static str,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    pub person_id: i64,
    pub legal_age_months: u32,
    pub required_quarters: u32,
    /// Trimestres acquis à ce jour (fin de l'année dernière + bulletins depuis).
    pub quarters_now: u32,
    /// D'où viennent les trimestres : « relevé », « bulletins », « supposés ».
    pub quarters_source: &'static str,
    /// Salaire annuel moyen des 25 meilleures années (plafonné), euros d'aujourd'hui.
    pub average_income_cents: Cents,
    pub years_counted: u32,
    pub agirc_arrco_points_now: Option<f64>,
    /// Revenu annuel brut retenu pour les années à venir, et sa source.
    pub future_income_cents: Option<Cents>,
    pub future_income_source: &'static str,
    /// Âge d'arrêt de l'activité retenu.
    pub stop_age_months: u32,
    /// Premier âge où le taux plein est atteint en travaillant jusque-là.
    pub full_rate_age_months: u32,
    /// Départs possibles (âge légal, chaque année jusqu'à 67 ans, taux plein).
    pub claims: Vec<Claim>,
    /// Départ retenu pour les projections.
    pub chosen: Claim,
    /// Pension nette ÷ salaire net actuel.
    pub replacement_rate: Option<f64>,
    /// Facteur d'ajustement sur l'estimation officielle (1 = aucun).
    pub calibration: Option<f64>,
    pub confidence: Confidence,
    pub notes: Vec<String>,
    pub missing: Vec<Missing>,
    pub already_retired: bool,
    /// Retraité : d'où vient la pension versée.
    pub pension_source: PensionSource,
}

/// D'où vient la pension d'une personne déjà retraitée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PensionSource {
    /// Pas encore retraité.
    #[default]
    Aucune,
    /// Ligne « Pension, retraite » du budget (source unique).
    Budget,
    /// Ancienne saisie de la page Retraite, à reporter dans le budget.
    Saisie,
    /// Retraité sans montant connu.
    Inconnue,
}

// ------------------------------------------------------------------ calcul

fn add_months(d: NaiveDate, m: u32) -> NaiveDate {
    d.checked_add_months(Months::new(m)).unwrap_or(d)
}

fn months_between(a: NaiveDate, b: NaiveDate) -> i64 {
    (b.year() - a.year()) as i64 * 12 + b.month() as i64
        - a.month() as i64
        - i64::from(b.day() < a.day())
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

/// Revalorise un montant de l'année `year` en euros d'aujourd'hui.
fn revalue(cents: f64, year: i32, today: NaiveDate, inflation: f64) -> f64 {
    (year..today.year()).fold(cents, |v, y| {
        v * (1.0 + crate::salary::inflation_of(y, inflation).0)
    })
}

/// Trimestres validés par le revenu d'une année (200 heures au Smic avant 2014,
/// 150 depuis).
fn quarters_for(income: f64, pass_of_year: f64, year: i32) -> u32 {
    if income <= 0.0 {
        return 0;
    }
    ((income / (quarter_share_of_pass(year) * pass_of_year)).floor() as u32).min(4)
}

fn points_for(income: f64, pass_value: f64) -> f64 {
    let t1 = income.min(pass_value).max(0.0);
    let t2 = (income.min(pass_value * AGIRC_ARRCO_T2_CEILING_PASS) - pass_value).max(0.0);
    (t1 * AGIRC_ARRCO_RATE_T1 + t2 * AGIRC_ARRCO_RATE_T2) / 100.0 / AGIRC_ARRCO_POINT_PRICE
}

/// Une année de carrière : revenu plafonné au PASS et PASS, en euros d'aujourd'hui.
#[derive(Debug, Clone, Copy)]
struct Year {
    capped: f64,
    quarters: u32,
}

/// Carrière passée, figée (tout ce qui précède le 1er janvier de cette année).
struct Past {
    years: BTreeMap<i32, Year>,
    quarters: u32,
    quarters_source: &'static str,
    points: Option<f64>,
}

fn past(rec: &Record, ctx: &Context) -> Past {
    let today = ctx.today;
    let this_year = today.year();
    let statement_year = rec.statement_date.map_or(this_year, |d| d.year());
    let mut nominal: BTreeMap<i32, (f64, Option<u32>)> = BTreeMap::new();
    for y in &rec.incomes {
        if y.year < this_year {
            let e = nominal.entry(y.year).or_insert((0.0, None));
            e.0 += y.income_cents as f64;
            if let Some(q) = y.quarters {
                e.1 = Some((e.1.unwrap_or(0) + q).min(4));
            }
        }
    }
    let from_statement: Vec<i32> = nominal.keys().copied().collect();
    // Les bulletins complètent les années que le relevé ne couvre pas.
    for (y, (gross, _)) in &ctx.payslip_years {
        if *y < this_year && !nominal.contains_key(y) {
            nominal.insert(*y, (*gross as f64, None));
        }
    }
    // Carrière supposée continue depuis le premier emploi, au niveau de la première année connue.
    if let Some(start) = rec.career_start_year {
        let first_known = nominal.keys().next().copied();
        let fill_until = first_known.unwrap_or(this_year);
        let level_real = first_known
            .map(|y| revalue(nominal[&y].0, y, today, ctx.inflation))
            .or_else(|| future_income(rec, ctx).0.map(|x| x as f64));
        if let Some(level) = level_real {
            for y in start..fill_until {
                if y < this_year {
                    // Revenu de l'époque équivalent au même pouvoir d'achat.
                    let back = revalue(1.0, y, today, ctx.inflation);
                    nominal.entry(y).or_insert((level / back, Some(4)));
                }
            }
        }
    }
    let years: BTreeMap<i32, Year> = nominal
        .iter()
        .map(|(y, (income, q))| {
            let p = pass(*y) as f64;
            let capped = revalue(income.min(p), *y, today, ctx.inflation);
            (
                *y,
                Year {
                    capped,
                    quarters: q.unwrap_or_else(|| quarters_for(*income, p, *y)),
                },
            )
        })
        .collect();
    // Trimestres : le relevé (jusqu'à la fin de l'année qui précède sa date), puis les années suivantes.
    let (quarters, source) = match rec.quarters {
        Some(q) => (
            q + years
                .range(statement_year..this_year)
                .map(|(_, y)| y.quarters)
                .sum::<u32>(),
            "relevé",
        ),
        None => (
            years.values().map(|y| y.quarters).sum(),
            if from_statement.is_empty() && rec.career_start_year.is_some() {
                "supposés"
            } else if from_statement.is_empty() {
                "bulletins"
            } else {
                "relevé"
            },
        ),
    };
    let salaried = rec.status == Status::Salarie || rec.status == Status::Retraite;
    let points = match rec.agirc_arrco_points {
        Some(p) => Some(
            p + years
                .range(statement_year..this_year)
                .map(|(_, y)| points_for(y.capped, pass(this_year) as f64))
                .sum::<f64>(),
        ),
        None if salaried && !years.is_empty() => {
            // Points recalculés sur les revenus revalorisés (PASS d'aujourd'hui) : ordre de grandeur.
            let now_pass = pass(this_year) as f64;
            Some(
                nominal
                    .iter()
                    .map(|(y, (income, _))| {
                        points_for(revalue(*income, *y, today, ctx.inflation), now_pass)
                    })
                    .sum(),
            )
        }
        None => None,
    };
    Past {
        years,
        quarters,
        quarters_source: source,
        points,
    }
}

/// Revenu annuel brut pour les années à venir (euros d'aujourd'hui) et sa source.
fn future_income(rec: &Record, ctx: &Context) -> (Option<Cents>, &'static str) {
    if matches!(rec.status, Status::SansActivite | Status::Retraite) {
        return (None, "aucun");
    }
    if rec.status == Status::Fonctionnaire
        && let Some(t) = rec.civil_servant_monthly_cents
    {
        // Le traitement indiciaire compte pour les trimestres ; les primes s'ajoutent (RAFP, non estimé).
        return (
            Some(rec.annual_income_cents.unwrap_or(t * 12)),
            "traitement",
        );
    }
    if let Some(x) = rec.annual_income_cents {
        return (Some(x), "saisi");
    }
    if rec.status == Status::Salarie {
        if let Some(x) = ctx.payslip_trailing_gross {
            return (Some(x), "bulletins");
        }
        if let Some(n) = ctx.budget_net_monthly.filter(|n| *n > 0) {
            return (Some(c(n as f64 * 12.0 / NET_TO_GROSS)), "budget");
        }
    }
    (None, "inconnu")
}

/// Droits accumulés jusqu'à l'arrêt de l'activité.
struct Accrual {
    quarters: u32,
    /// Revenus annuels plafonnés (euros d'aujourd'hui), passés et futurs.
    capped: Vec<f64>,
    points: Option<f64>,
    /// Date où la durée exigée est atteinte, si elle l'est.
    reach_required: Option<NaiveDate>,
}

fn accrue(
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    stop: NaiveDate,
    required: u32,
) -> Accrual {
    let today = ctx.today;
    let this_year = today.year();
    let now_pass = pass(this_year) as f64;
    let mut quarters = past.quarters;
    let mut capped: Vec<f64> = past.years.values().map(|y| y.capped).collect();
    let mut points = past.points;
    let mut reach =
        (quarters >= required).then_some(NaiveDate::from_ymd_opt(this_year, 1, 1).unwrap_or(today));
    if let Some(income) = future.filter(|x| *x > 0.0) {
        let mut y = this_year;
        loop {
            let start = NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or(today);
            let months = months_between(start, stop).clamp(0, 12) as u32;
            if months == 0 {
                break;
            }
            let earned = income * months as f64 / 12.0;
            let q = quarters_for(earned, now_pass, y);
            if reach.is_none() && quarters + q >= required && q > 0 {
                // Un trimestre est validé dès que le revenu cumulé de l'année atteint le seuil.
                let needed = (required - quarters) as f64;
                let month =
                    (needed * QUARTER_SHARE_OF_PASS * now_pass / (income / 12.0)).ceil() as u32;
                reach = Some(add_months(start, month.min(12)));
            }
            quarters += q;
            capped.push(earned.min(now_pass * months as f64 / 12.0).min(now_pass));
            if rec.status == Status::Salarie {
                *points.get_or_insert(0.0) += points_for(earned, now_pass * months as f64 / 12.0);
            }
            if months < 12 {
                break;
            }
            y += 1;
            if y > this_year + 60 {
                break;
            }
        }
    }
    Accrual {
        quarters,
        capped,
        points,
        reach_required: reach,
    }
}

fn average_best(capped: &[f64]) -> (f64, u32) {
    let mut v: Vec<f64> = capped.iter().copied().filter(|x| *x > 0.0).collect();
    v.sort_by(|a, b| b.total_cmp(a));
    v.truncate(BEST_YEARS);
    if v.is_empty() {
        (0.0, 0)
    } else {
        (v.iter().sum::<f64>() / v.len() as f64, v.len() as u32)
    }
}

/// Pension pour un départ à `claim_age` après un arrêt à `stop_age` (âges en mois).
fn claim_at(
    birth: NaiveDate,
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    claim_age: u32,
    stop_age: u32,
) -> Claim {
    let (legal, required) = generation(birth);
    let claim_date = add_months(birth, claim_age);
    let stop_date = add_months(birth, stop_age.min(claim_age)).max(ctx.today);
    let acc = accrue(past, future, rec, ctx, stop_date, required);
    let to_67 = FULL_RATE_AGE_MONTHS.saturating_sub(claim_age).div_ceil(3);
    let decote = required.saturating_sub(acc.quarters).min(to_67).min(20);
    // Surcote : trimestres travaillés après l'âge légal ET après avoir atteint la durée exigée.
    let surcote = match acc.reach_required {
        Some(r) if future.is_some_and(|x| x > 0.0) => {
            let from = r.max(add_months(birth, legal)).max(ctx.today);
            (months_between(from, stop_date).max(0) / 3) as u32
        }
        _ => 0,
    };
    let children = rec.children.unwrap_or(ctx.children);
    let bonus = if children >= 3 {
        1.0 + CHILDREN_BONUS
    } else {
        1.0
    };
    let prorata = (acc.quarters.min(required) as f64) / required as f64;
    let now_pass = pass(ctx.today.year()) as f64;
    let base_annual = if rec.status == Status::Fonctionnaire {
        let t = rec.civil_servant_monthly_cents.unwrap_or(0) as f64 * 12.0;
        let rate = CIVIL_FULL_RATE * (1.0 - CIVIL_DECOTE_PER_QUARTER * decote as f64);
        t * rate * prorata * (1.0 + SURCOTE_PER_QUARTER * surcote as f64)
    } else {
        let (sam, _) = average_best(&acc.capped);
        let rate = BASE_FULL_RATE - BASE_DECOTE_PER_QUARTER * decote as f64;
        // Le maximum (50 % du PASS) s'applique avant la surcote, qui s'ajoute au-dessus.
        (sam * rate * prorata).min(now_pass * BASE_FULL_RATE)
            * (1.0 + SURCOTE_PER_QUARTER * surcote as f64)
    } * bonus;
    // Agirc-Arrco : coefficient d'anticipation sans taux plein (1 % par trimestre manquant
    // les 12 premiers, puis 1,25 %, soit 22 % au plus).
    let aa_coef = 1.0 - (decote.min(12) as f64 * 0.01 + decote.saturating_sub(12) as f64 * 0.0125);
    let compl_annual =
        acc.points.unwrap_or(0.0) * AGIRC_ARRCO_POINT_VALUE * 100.0 * aa_coef * bonus;
    let other: f64 = rec.other.iter().map(|o| o.monthly_gross_cents as f64).sum();
    let base = base_annual / 12.0;
    let compl = compl_annual / 12.0;
    let gross = base + compl + other;
    let net = (base + other) * (1.0 - BASE_SOCIAL_RATE) + compl * (1.0 - COMPLEMENTARY_SOCIAL_RATE);
    Claim {
        age_months: claim_age,
        date: claim_date,
        quarters: acc.quarters,
        decote_quarters: decote,
        surcote_quarters: surcote,
        full_rate: decote == 0,
        base_gross_cents: c(base),
        complementary_gross_cents: c(compl),
        other_gross_cents: c(other),
        gross_cents: c(gross),
        net_cents: c(net),
        official: false,
    }
}

/// Net d'un montant officiel (brut converti au taux moyen des prélèvements).
fn official_net(o: &OfficialEstimate) -> Cents {
    if o.gross {
        c(o.monthly_cents as f64 * (1.0 - (BASE_SOCIAL_RATE + COMPLEMENTARY_SOCIAL_RATE) / 2.0))
    } else {
        o.monthly_cents
    }
}

fn scale(cl: &mut Claim, k: f64) {
    for v in [
        &mut cl.base_gross_cents,
        &mut cl.complementary_gross_cents,
        &mut cl.gross_cents,
        &mut cl.net_cents,
    ] {
        *v = c(*v as f64 * k);
    }
}

/// Premier âge (≥ âge légal) où la durée exigée est atteinte en travaillant jusque-là ; 67 ans au plus.
fn full_rate_age(
    birth: NaiveDate,
    past: &Past,
    future: Option<f64>,
    rec: &Record,
    ctx: &Context,
    stop: Option<u32>,
) -> u32 {
    let (legal, _) = generation(birth);
    let mut a = legal.max(months_between(birth, ctx.today).max(0) as u32);
    while a < FULL_RATE_AGE_MONTHS {
        let cl = claim_at(birth, past, future, rec, ctx, a, stop.unwrap_or(a));
        if cl.full_rate {
            return a;
        }
        a += 3;
    }
    FULL_RATE_AGE_MONTHS
}

/// Estimation complète pour une personne. `None` sans date de naissance.
pub fn estimate(rec: &Record, ctx: &Context) -> Option<Estimate> {
    estimate_inner(rec, ctx, None)
}

/// Pension si l'activité s'arrête à `stop` (projection d'indépendance financière) :
/// départ à l'âge choisi, sinon au premier âge du taux plein compte tenu de cet arrêt.
pub fn claim_if_stopping(rec: &Record, ctx: &Context, stop: NaiveDate) -> Option<Claim> {
    let birth = ctx.birth?;
    let stop_age = months_between(birth, stop).max(0) as u32;
    estimate_inner(rec, ctx, Some(stop_age)).map(|e| e.chosen)
}

fn estimate_inner(rec: &Record, ctx: &Context, stop_override: Option<u32>) -> Option<Estimate> {
    let birth = ctx.birth?;
    let (legal, required) = generation(birth);
    let age_now = months_between(birth, ctx.today).max(0) as u32;
    let mut notes = Vec::new();
    let mut missing = Vec::new();

    // Déjà retraité : la pension versée est la référence.
    if rec.status == Status::Retraite {
        let (net, source) = match (ctx.budget_pension_monthly, rec.current_pension_cents) {
            (Some(b), _) => (b, PensionSource::Budget),
            (None, Some(m)) => (m, PensionSource::Saisie),
            (None, None) => (0, PensionSource::Inconnue),
        };
        if source == PensionSource::Inconnue {
            missing.push(Missing {
                field: "current_pension",
                label: "Indique le montant de ta pension nette versée chaque mois : il ira dans ton budget, ton impôt et ton plan.".into(),
            });
        }
        let claim = Claim {
            age_months: age_now,
            date: ctx.today,
            quarters: rec.quarters.unwrap_or(0),
            decote_quarters: 0,
            surcote_quarters: 0,
            full_rate: true,
            base_gross_cents: 0,
            complementary_gross_cents: 0,
            other_gross_cents: 0,
            gross_cents: net,
            net_cents: net,
            official: true,
        };
        return Some(Estimate {
            person_id: rec.person_id,
            legal_age_months: legal,
            required_quarters: required,
            quarters_now: rec.quarters.unwrap_or(0),
            quarters_source: "relevé",
            average_income_cents: 0,
            years_counted: 0,
            agirc_arrco_points_now: rec.agirc_arrco_points,
            future_income_cents: None,
            future_income_source: "aucun",
            stop_age_months: age_now,
            full_rate_age_months: age_now,
            claims: vec![claim.clone()],
            chosen: claim,
            replacement_rate: None,
            calibration: None,
            confidence: Confidence::Officielle,
            notes,
            missing,
            already_retired: true,
            pension_source: source,
        });
    }

    let p = past(rec, ctx);
    let (future_cents, future_source) = future_income(rec, ctx);
    let future = future_cents.map(|x| x as f64);
    let stop_rec = stop_override.or(rec.stop_age_months);
    let full = full_rate_age(birth, &p, future, rec, ctx, stop_rec);

    // Âges proposés : âge légal, chaque anniversaire jusqu'à 67 ans, taux plein, âge choisi.
    let first = legal.max(age_now);
    let mut ages: Vec<u32> = vec![first, full];
    let mut a = first.div_ceil(12) * 12;
    while a <= FULL_RATE_AGE_MONTHS {
        ages.push(a);
        a += 12;
    }
    if let Some(ch) = rec.claim_age_months {
        ages.push(ch.max(first));
    }
    ages.sort_unstable();
    ages.dedup();
    let chosen_age = rec.claim_age_months.map_or(full, |x| x.max(first));
    let mut claims: Vec<Claim> = ages
        .iter()
        .map(|&a| claim_at(birth, &p, future, rec, ctx, a, stop_rec.unwrap_or(a)))
        .collect();

    // Étalonnage sur l'estimation officielle la plus proche du départ retenu.
    let mut calibration = None;
    let official = rec
        .official
        .iter()
        .filter(|o| o.monthly_cents > 0)
        .min_by_key(|o| (o.age_months as i64 - chosen_age as i64).abs());
    if let Some(o) = official {
        // L'estimation officielle suppose une activité poursuivie jusqu'au départ.
        let at = claim_at(
            birth,
            &p,
            future,
            rec,
            ctx,
            o.age_months,
            rec.stop_age_months.unwrap_or(o.age_months),
        );
        let k = official_net(o) as f64 / at.net_cents.max(1) as f64;
        if (0.4..=2.5).contains(&k) {
            calibration = Some(k);
            for cl in &mut claims {
                scale(cl, k);
            }
        } else if stop_override.is_none() {
            notes.push(format!(
                "L'estimation officielle ({} €/mois à {}) est très éloignée du calcul de Thunes : vérifie les montants saisis.",
                official_net(o) / 100,
                age_label(o.age_months)
            ));
        }
        for cl in claims.iter_mut().filter(|_| stop_override.is_none()) {
            if let Some(o) = rec
                .official
                .iter()
                .find(|o| (o.age_months as i64 - cl.age_months as i64).abs() <= 1)
            {
                let net = official_net(o);
                let k = net as f64 / cl.net_cents.max(1) as f64;
                scale(cl, k);
                cl.net_cents = net;
                cl.official = true;
            }
        }
    }
    let chosen = claims
        .iter()
        .find(|c| c.age_months == chosen_age)
        .cloned()
        .unwrap_or_else(|| claims[0].clone());

    // Ce qui manque, ce qu'il faut savoir.
    let has_statement = rec.quarters.is_some() || !rec.incomes.is_empty();
    if !has_statement && rec.official.is_empty() {
        missing.push(Missing {
            field: "statement",
            label: "Importe ton relevé de carrière (info-retraite.fr › Mon relevé de carrière) : trimestres et revenus exacts.".into(),
        });
    }
    if future.is_none() && !matches!(rec.status, Status::SansActivite) && age_now < legal {
        missing.push(Missing {
            field: if rec.status == Status::Fonctionnaire { "civil_servant" } else { "income" },
            label: if rec.status == Status::Fonctionnaire {
                "Indique ton traitement indiciaire brut mensuel (ligne « traitement brut » de ta fiche de paie).".into()
            } else {
                "Indique ton revenu annuel brut actuel, ou ajoute tes bulletins de paie.".into()
            },
        });
    }
    if !has_statement
        && rec.career_start_year.is_none()
        && ctx.payslip_years.len() < 3
        && rec.official.is_empty()
    {
        missing.push(Missing {
            field: "career_start",
            label: "Indique l'année de ton premier emploi.".into(),
        });
    }
    if rec.status == Status::Salarie
        && rec.agirc_arrco_points.is_none()
        && has_statement
        && rec.official.is_empty()
    {
        missing.push(Missing { field: "points", label: "Ajoute tes points Agirc-Arrco (relevé de carrière, partie « Retraite complémentaire »).".into() });
    }
    if rec.status == Status::Independant && rec.other.is_empty() && rec.official.is_empty() {
        notes.push("Ta retraite complémentaire d'indépendant n'est pas calculée : ajoute son montant estimé (relevé ou simulateur info-retraite) dans « Autres régimes ».".into());
    }
    if rec.status == Status::Fonctionnaire {
        notes.push("Les primes ne comptent pas pour la pension de base : elles alimentent la RAFP (retraite additionnelle), faible et non estimée ici.".into());
    }
    if p.quarters_source == "supposés" {
        notes.push("Carrière supposée complète depuis ton premier emploi : le relevé de carrière donnera les vrais trimestres (chômage, études, temps partiel…).".into());
    }
    if chosen.full_rate && rec.status == Status::Salarie && chosen.complementary_gross_cents > 0 {
        notes.push("La complémentaire Agirc-Arrco n'a plus de malus depuis décembre 2023 : partir au taux plein ne la réduit pas.".into());
    }
    if rec.status != Status::Fonctionnaire
        && chosen.base_gross_cents > 0
        && chosen.base_gross_cents < 900_00
        && chosen.full_rate
    {
        notes.push("Une petite pension de base au taux plein peut être relevée par le minimum contributif (environ 750 à 900 € par mois selon la durée cotisée).".into());
    }
    let confidence = if calibration.is_some() || chosen.official {
        Confidence::Officielle
    } else if has_statement {
        Confidence::Releve
    } else {
        Confidence::Approximative
    };
    let (sam, years_counted) = {
        let acc = accrue(
            &p,
            future,
            rec,
            ctx,
            add_months(birth, stop_rec.unwrap_or(chosen_age).min(chosen_age)).max(ctx.today),
            required,
        );
        average_best(&acc.capped)
    };
    let replacement_rate = future
        .filter(|x| *x > 0.0)
        .map(|x| chosen.net_cents as f64 / (x * NET_TO_GROSS / 12.0));
    Some(Estimate {
        person_id: rec.person_id,
        legal_age_months: legal,
        required_quarters: required,
        quarters_now: p.quarters,
        quarters_source: p.quarters_source,
        average_income_cents: c(sam),
        years_counted,
        agirc_arrco_points_now: p.points.map(|x| (x * 100.0).round() / 100.0),
        future_income_cents: future_cents,
        future_income_source: future_source,
        stop_age_months: stop_rec.unwrap_or(chosen_age).min(chosen_age),
        full_rate_age_months: full,
        claims,
        chosen,
        replacement_rate,
        calibration,
        confidence,
        notes,
        missing,
        already_retired: false,
        pension_source: PensionSource::Aucune,
    })
}

/// « 62 ans et 9 mois ».
pub fn age_label(months: u32) -> String {
    let (y, m) = (months / 12, months % 12);
    if m == 0 {
        format!("{y} ans")
    } else {
        format!("{y} ans et {m} mois")
    }
}

// ------------------------------------------------------------------ foyer

/// Pension d'une personne, telle que l'utilisent les projections et le FIRE.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PensionStream {
    pub person_id: i64,
    /// Début du versement.
    pub start: NaiveDate,
    /// Net mensuel, euros d'aujourd'hui.
    pub monthly_net_cents: Cents,
    pub age_months: u32,
    pub confidence: Confidence,
}

impl PensionStream {
    pub fn from_estimate(e: &Estimate) -> Self {
        Self {
            person_id: e.person_id,
            start: e.chosen.date,
            monthly_net_cents: e.chosen.net_cents,
            age_months: e.chosen.age_months,
            confidence: e.confidence,
        }
    }
}

/// Pension de chaque personne selon l'année où elle cesse de travailler, pour
/// l'indépendance financière : `(année d'arrêt, flux)`, de cette année à +45 ans.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PensionPlan {
    pub person_id: i64,
    /// Départ prévu en travaillant jusque-là (référence).
    pub planned: PensionStream,
    pub if_stopping: Vec<(i32, PensionStream)>,
}

pub fn plan(rec: &Record, ctx: &Context) -> Option<PensionPlan> {
    let e = estimate(rec, ctx)?;
    let planned = PensionStream::from_estimate(&e);
    let birth = ctx.birth?;
    let mut if_stopping = Vec::new();
    if !e.already_retired {
        let last = add_months(birth, e.chosen.age_months).year();
        for y in ctx.today.year()..=last.min(ctx.today.year() + 45) {
            let stop = NaiveDate::from_ymd_opt(y, 1, 1)
                .unwrap_or(ctx.today)
                .max(ctx.today);
            if let Some(cl) = claim_if_stopping(rec, ctx, stop) {
                if_stopping.push((
                    y,
                    PensionStream {
                        person_id: rec.person_id,
                        start: cl.date,
                        monthly_net_cents: cl.net_cents,
                        age_months: cl.age_months,
                        confidence: e.confidence,
                    },
                ));
            }
        }
    }
    Some(PensionPlan {
        person_id: rec.person_id,
        planned,
        if_stopping,
    })
}

impl PensionPlan {
    /// Flux si l'activité s'arrête l'année `year` (au-delà du départ prévu : le départ prévu).
    pub fn stopping_in(&self, year: i32) -> &PensionStream {
        self.if_stopping
            .iter()
            .find(|(y, _)| *y == year)
            .map(|(_, s)| s)
            .unwrap_or(&self.planned)
    }
}

/// Capital nécessaire à une date pour couvrir des dépenses annuelles
/// `spending` (euros d'aujourd'hui) indéfiniment, quand des pensions prennent
/// le relais : dépenses entières jusqu'au premier départ, puis la part non
/// couverte, et la règle de retrait au-delà du dernier départ.
pub fn required_capital(
    spending: f64,
    withdrawal_rate: f64,
    real_return: f64,
    at: NaiveDate,
    pensions: &[&PensionStream],
) -> f64 {
    if withdrawal_rate <= 0.0 {
        return 0.0;
    }
    let total: f64 = pensions
        .iter()
        .map(|p| p.monthly_net_cents as f64 * 12.0)
        .sum();
    let last = pensions
        .iter()
        .map(|p| months_between(at, p.start).max(0))
        .max()
        .unwrap_or(0);
    let rm = (1.0 + real_return).powf(1.0 / 12.0) - 1.0;
    let mut pv = 0.0;
    let mut disc = 1.0;
    for m in 0..last {
        let paid: f64 = pensions
            .iter()
            .filter(|p| months_between(at, p.start) <= m)
            .map(|p| p.monthly_net_cents as f64 * 12.0)
            .sum();
        pv += ((spending - paid) / 12.0).max(0.0) * disc;
        disc /= 1.0 + rm;
    }
    pv + (spending - total).max(0.0) / withdrawal_rate * disc
}
