//! Compte commun : combien chacun vire chaque mois, et combien mettre au total.
//!
//! Chaque mois, les membres du foyer saisissent leurs revenus, on fixe le
//! budget du compte commun et l'application calcule le virement de chacun :
//!
//! - **au prorata des revenus** : qui gagne 60 % des revenus du couple paie
//!   60 % du budget ;
//! - **à parts égales** (50/50) ;
//! - **parts personnalisées** (ex. 70/30) ;
//! - **reste à vivre égal** : chacun garde la même somme pour lui une fois son
//!   virement fait (le plus redistributif).
//!
//! Le budget peut être **recommandé** d'après les dépenses réelles du compte
//! commun (opérations synchronisées ou importées) : moyenne récente pondérée,
//! tendance, saisonnalité (même mois l'an dernier), marge de sécurité, et
//! solde déjà présent sur le compte.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::finance::categorize::{Categorizer, OpCategory, Operation, Rule};
use crate::model::Cents;

/// Clé des réglages dans la table `settings`.
pub const SETTINGS_KEY: &str = "joint.settings";

// ------------------------------------------------------------------ modèle

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    /// Au prorata des revenus (comme le tableur d'origine).
    #[default]
    Prorata,
    /// 50/50 (ou 1/n).
    Egal,
    /// Parts fixées à la main, en points de base (10 000 = 100 %).
    Parts,
    /// Chacun garde le même reste à vivre après son virement.
    ResteAVivre,
}

impl SplitMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prorata => "prorata",
            Self::Egal => "egal",
            Self::Parts => "parts",
            Self::ResteAVivre => "reste_a_vivre",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "egal" => Self::Egal,
            "parts" => Self::Parts,
            "reste_a_vivre" => Self::ResteAVivre,
            _ => Self::Prorata,
        }
    }
}

/// Réglages durables du compte commun.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointSettings {
    /// Le compte commun suivi (opérations et solde).
    pub account_id: Option<i64>,
    /// Personnes qui alimentent le compte.
    pub persons: Vec<i64>,
    pub mode: SplitMode,
    /// Arrondi de chaque virement, à l'unité supérieure (100 = à l'euro).
    pub rounding_cents: Cents,
    /// Matelas à laisser en permanence sur le compte.
    pub cushion_cents: Cents,
    /// Déduire du virement ce qui dépasse le matelas sur le compte.
    pub deduct_balance: bool,
}

impl Default for JointSettings {
    fn default() -> Self {
        Self {
            account_id: None,
            persons: Vec::new(),
            mode: SplitMode::Prorata,
            rounding_cents: 100,
            cushion_cents: 0,
            deduct_balance: false,
        }
    }
}

impl JointSettings {
    pub fn validate(&self) -> Result<()> {
        if !(1..=100_00).contains(&self.rounding_cents) {
            return Err(Error::Invalid(
                "l'arrondi doit être compris entre 1 centime et 100 €".into(),
            ));
        }
        if self.cushion_cents < 0 {
            return Err(Error::Invalid("le matelas ne peut pas être négatif".into()));
        }
        Ok(())
    }
}

/// Ce qu'une personne déclare pour le mois.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Participant {
    pub person_id: i64,
    /// Revenus nets du mois.
    pub income_cents: Cents,
    /// Part fixée à la main (mode `Parts`), en points de base.
    #[serde(default)]
    pub share_bp: Option<u32>,
    /// Virement effectué (coché à la main).
    #[serde(default)]
    pub paid: bool,
}

/// Saisie d'un mois.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanInput {
    /// « 2026-12 »
    pub month: String,
    pub budget_cents: Cents,
    pub mode: SplitMode,
    pub deduct_balance: bool,
    pub cushion_cents: Cents,
    pub rounding_cents: Cents,
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub note: String,
}

/// Virement calculé pour une personne.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contribution {
    pub person_id: i64,
    pub income_cents: Cents,
    pub share_bp: Option<u32>,
    /// Montant à virer, arrondi.
    pub amount_cents: Cents,
    /// Part réelle du total viré (0..1).
    pub share: f64,
    /// Part des revenus de la personne (virement / revenus).
    pub effort: Option<f64>,
    /// Ce qui lui reste après le virement.
    pub remaining_cents: Cents,
    pub paid: bool,
    /// Crédit reçu sur le compte commun correspondant à ce virement.
    #[serde(default)]
    pub received_on: Option<NaiveDate>,
}

/// Résultat du calcul d'un mois.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub month: String,
    pub budget_cents: Cents,
    pub mode: SplitMode,
    pub deduct_balance: bool,
    pub cushion_cents: Cents,
    pub rounding_cents: Cents,
    /// Solde du compte commun retenu pour le calcul.
    pub balance_cents: Option<Cents>,
    /// Montant déduit grâce au solde (négatif = matelas à reconstituer).
    pub balance_used_cents: Cents,
    /// Ce qu'il faut virer au total, avant arrondi.
    pub to_transfer_cents: Cents,
    /// Somme des virements arrondis.
    pub total_cents: Cents,
    pub contributions: Vec<Contribution>,
    /// Budget recommandé au moment de l'enregistrement.
    pub recommended_cents: Option<Cents>,
    pub note: String,
}

// ------------------------------------------------------------------ répartition

/// Arrondi à l'unité supérieure.
fn round_up(cents: f64, step: Cents) -> Cents {
    let step = step.max(1) as f64;
    // tolérance : 12,000000001 € ne doit pas devenir 13 €
    ((cents / step) - 1e-9).ceil().max(0.0) as Cents * step as Cents
}

/// Parts brutes (somme = 1) de chaque participant.
pub fn shares(
    participants: &[Participant],
    mode: SplitMode,
    total_cents: Cents,
) -> Result<Vec<f64>> {
    let n = participants.len();
    if n == 0 {
        return Err(Error::Invalid("ajoute au moins une personne".into()));
    }
    if participants.iter().any(|p| p.income_cents < 0) {
        return Err(Error::Invalid(
            "les revenus ne peuvent pas être négatifs".into(),
        ));
    }
    let equal = vec![1.0 / n as f64; n];
    let incomes: Vec<f64> = participants.iter().map(|p| p.income_cents as f64).collect();
    let sum_income: f64 = incomes.iter().sum();
    Ok(match mode {
        SplitMode::Egal => equal,
        SplitMode::Prorata => {
            if sum_income <= 0.0 {
                equal
            } else {
                incomes.iter().map(|i| i / sum_income).collect()
            }
        }
        SplitMode::Parts => {
            let parts: Vec<u32> = participants
                .iter()
                .map(|p| p.share_bp.unwrap_or(0))
                .collect();
            let sum: u32 = parts.iter().sum();
            if sum != 10_000 {
                return Err(Error::Invalid(format!(
                    "les parts doivent faire 100 % (actuellement {} %)",
                    sum as f64 / 100.0
                )));
            }
            parts.iter().map(|p| *p as f64 / 10_000.0).collect()
        }
        SplitMode::ResteAVivre => {
            let total = total_cents.max(0) as f64;
            if total == 0.0 {
                return Ok(equal);
            }
            if total >= sum_income {
                // Le budget dépasse les revenus cumulés : chacun donne tout,
                // et le reste se partage à égalité.
                let extra = (total - sum_income) / n as f64;
                return Ok(incomes.iter().map(|i| (i + extra) / total).collect());
            }
            // On cherche le reste à vivre commun R tel que Σ max(0, revenu − R) = total.
            let contrib = |r: f64| incomes.iter().map(|i| (i - r).max(0.0)).sum::<f64>();
            let (mut lo, mut hi) = (0.0_f64, incomes.iter().cloned().fold(0.0, f64::max));
            for _ in 0..200 {
                let mid = (lo + hi) / 2.0;
                if contrib(mid) > total {
                    lo = mid
                } else {
                    hi = mid
                }
            }
            let r = (lo + hi) / 2.0;
            incomes.iter().map(|i| (i - r).max(0.0) / total).collect()
        }
    })
}

/// Calcule les virements du mois.
pub fn compute(input: &PlanInput, balance_cents: Option<Cents>) -> Result<Plan> {
    month_start(&input.month)?;
    if input.budget_cents < 0 {
        return Err(Error::Invalid("le budget ne peut pas être négatif".into()));
    }
    if input.cushion_cents < 0 {
        return Err(Error::Invalid("le matelas ne peut pas être négatif".into()));
    }
    let mut seen = std::collections::HashSet::new();
    if !input.participants.iter().all(|p| seen.insert(p.person_id)) {
        return Err(Error::Invalid("une personne apparaît deux fois".into()));
    }
    let balance_used = match (input.deduct_balance, balance_cents) {
        // Ce qui dépasse le matelas réduit le virement ; un solde sous le
        // matelas l'augmente pour le reconstituer.
        (true, Some(b)) => (b - input.cushion_cents).min(input.budget_cents),
        _ => 0,
    };
    let to_transfer = (input.budget_cents - balance_used).max(0);
    let shares = shares(&input.participants, input.mode, to_transfer)?;
    let mut contributions: Vec<Contribution> = input
        .participants
        .iter()
        .zip(&shares)
        .map(|(p, s)| {
            let amount = if to_transfer == 0 {
                0
            } else {
                round_up(to_transfer as f64 * s, input.rounding_cents)
            };
            Contribution {
                person_id: p.person_id,
                income_cents: p.income_cents,
                share_bp: p.share_bp,
                amount_cents: amount,
                share: 0.0,
                effort: (p.income_cents > 0).then(|| amount as f64 / p.income_cents as f64),
                remaining_cents: p.income_cents - amount,
                paid: p.paid,
                received_on: None,
            }
        })
        .collect();
    let total: Cents = contributions.iter().map(|c| c.amount_cents).sum();
    for c in &mut contributions {
        c.share = if total > 0 {
            c.amount_cents as f64 / total as f64
        } else {
            0.0
        };
    }
    Ok(Plan {
        month: input.month.clone(),
        budget_cents: input.budget_cents,
        mode: input.mode,
        deduct_balance: input.deduct_balance,
        cushion_cents: input.cushion_cents,
        rounding_cents: input.rounding_cents,
        balance_cents,
        balance_used_cents: balance_used,
        to_transfer_cents: to_transfer,
        total_cents: total,
        contributions,
        recommended_cents: None,
        note: input.note.clone(),
    })
}

// ------------------------------------------------------------------ mois

/// Premier jour d'un mois « AAAA-MM ».
pub fn month_start(month: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .map_err(|_| Error::Invalid(format!("mois invalide : « {month} » (attendu AAAA-MM)")))
}

pub fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn add_months(month: &str, n: i32) -> Option<String> {
    let d = month_start(month).ok()?;
    let d = if n >= 0 {
        d.checked_add_months(Months::new(n as u32))?
    } else {
        d.checked_sub_months(Months::new((-n) as u32))?
    };
    Some(month_key(d))
}

/// Mois à préparer par défaut : le mois en cours jusqu'au 19, le suivant à
/// partir du 20 (on prépare souvent les virements en fin de mois).
pub fn default_month(today: NaiveDate) -> String {
    if today.day() >= 20 {
        month_key(
            today
                .with_day(1)
                .unwrap_or(today)
                .checked_add_months(Months::new(1))
                .unwrap_or(today),
        )
    } else {
        month_key(today)
    }
}

// ------------------------------------------------------------------ dépenses réelles

/// Dépenses et entrées d'un mois sur le compte commun.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthActivity {
    pub month: String,
    /// Dépenses nettes des remboursements.
    pub spent_cents: Cents,
    /// Versements vers l'épargne depuis le compte commun.
    pub saved_cents: Cents,
    /// Crédits reçus (virements des membres, autres entrées).
    pub credits_cents: Cents,
    pub operations: u32,
    /// Mois incomplet (le mois en cours).
    pub partial: bool,
}

/// Dépenses mois par mois du compte `account_id`, du premier mois avec des
/// opérations jusqu'au mois en cours (inclus, marqué `partial`).
/// `all_ops` contient les opérations de tous les comptes, pour reconnaître
/// les virements internes.
pub fn activity(
    account_id: i64,
    all_ops: &[Operation],
    rules: &[Rule],
    today: NaiveDate,
) -> Vec<MonthActivity> {
    let cats = Categorizer::new(rules).categorize(all_ops);
    let mut months: BTreeMap<String, MonthActivity> = BTreeMap::new();
    let current = month_key(today);
    let mut first: Option<NaiveDate> = None;
    for (o, c) in all_ops.iter().zip(&cats) {
        if o.account_id != account_id || o.date > today {
            continue;
        }
        first = Some(first.map_or(o.date, |f: NaiveDate| f.min(o.date)));
        let m = months.entry(month_key(o.date)).or_default();
        m.operations += 1;
        match (*c, o.amount_cents < 0) {
            (OpCategory::Interne, false)
            | (OpCategory::Revenu(_), false)
            | (OpCategory::Inconnu, false) => m.credits_cents += o.amount_cents,
            (OpCategory::Interne, true) => {}
            (OpCategory::Epargne, _) => m.saved_cents -= o.amount_cents,
            // débit (dépense, inconnu, « revenu » repris) ou remboursement d'une dépense
            _ => m.spent_cents -= o.amount_cents,
        }
    }
    // Mois sans aucune opération entre le premier et aujourd'hui : dépense nulle.
    let mut d = first.map(|f| f.with_day(1).unwrap_or(f));
    while let Some(m) = d.filter(|m| month_key(*m) <= current) {
        months.entry(month_key(m)).or_default();
        d = m.checked_add_months(Months::new(1));
    }
    months
        .into_iter()
        .map(|(k, mut v)| {
            v.partial = k == current;
            v.month = k;
            v
        })
        .collect()
}

/// Crédit reçu correspondant à un virement prévu : même montant à 1 € près,
/// entre le 20 du mois précédent et la fin du mois. Chaque crédit ne sert qu'une fois.
pub fn match_received(plan: &mut Plan, account_id: i64, ops: &[Operation]) {
    let Ok(start) = month_start(&plan.month) else {
        return;
    };
    let from = start
        .checked_sub_months(Months::new(1))
        .and_then(|d| d.with_day(20))
        .unwrap_or(start);
    let to = start.checked_add_months(Months::new(1)).unwrap_or(start);
    let mut used = std::collections::HashSet::new();
    for c in &mut plan.contributions {
        if c.amount_cents <= 0 {
            continue;
        }
        let found = ops.iter().enumerate().find(|(i, o)| {
            o.account_id == account_id
                && o.amount_cents > 0
                && o.date >= from
                && o.date < to
                && (o.amount_cents - c.amount_cents).abs() <= 100
                && !used.contains(i)
        });
        if let Some((i, o)) = found {
            used.insert(i);
            c.received_on = Some(o.date);
        }
    }
}

// ------------------------------------------------------------------ recommandation

/// Une composante de la recommandation, pour l'expliquer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Factor {
    pub label: String,
    pub amount_cents: Cents,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    /// Budget conseillé pour le mois, arrondi à 10 €.
    pub budget_cents: Cents,
    /// Fourchette basse / haute (dépenses probables).
    pub low_cents: Cents,
    pub high_cents: Cents,
    pub factors: Vec<Factor>,
    /// Mois complets utilisés.
    pub months_used: u32,
    /// « faible », « moyenne », « bonne ».
    pub confidence: String,
    /// Conseils en clair (surplus accumulé, solde, mois chargé…).
    pub advice: Vec<String>,
}

/// Suivi d'un mois passé : budget prévu contre dépenses réelles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonthReview {
    pub month: String,
    pub budget_cents: Option<Cents>,
    pub transferred_cents: Option<Cents>,
    pub spent_cents: Cents,
    /// Budget − dépenses (positif = il en est resté).
    pub gap_cents: Option<Cents>,
    pub partial: bool,
}

const MONTH_NAMES: [&str; 12] = [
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

pub fn month_name(month: &str) -> String {
    month_start(month)
        .map(|d| format!("{} {}", MONTH_NAMES[d.month0() as usize], d.year()))
        .unwrap_or_else(|_| month.to_string())
}

fn euros(c: f64) -> String {
    let v = (c / 100.0).round() as i64;
    let s = v.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    format!("{}{out} €", if v < 0 { "−" } else { "" })
}

/// Budget conseillé pour `target` (« AAAA-MM »).
///
/// - Base : moyenne des 6 derniers mois complets, pondérée (le mois le plus
///   récent compte le plus, chaque mois plus ancien 20 % de moins).
/// - Tendance : pente des 6 derniers mois (régression linéaire), projetée
///   jusqu'au mois visé, plafonnée à ±10 % de la base. Dès 4 mois.
/// - Saisonnalité : si le même mois de l'an dernier est connu, son écart à la
///   moyenne annuelle, appliqué pour moitié (prudence) et borné à ±40 %.
/// - Marge : une demi-variabilité mensuelle (écart-type), au plus 15 %.
///
/// `history` : activité mensuelle (le mois partiel est ignoré pour la base).
pub fn recommend(
    target: &str,
    history: &[MonthActivity],
    reviews: &[MonthReview],
    today: NaiveDate,
) -> Option<Recommendation> {
    let complete: Vec<&MonthActivity> = history
        .iter()
        .filter(|m| !m.partial && m.month.as_str() < target)
        .collect();
    if complete.is_empty() {
        return None;
    }
    let last12: Vec<&MonthActivity> = complete.iter().rev().take(12).rev().cloned().collect();
    let recent: Vec<&MonthActivity> = complete.iter().rev().take(6).cloned().collect(); // plus récent d'abord
    let (mut wsum, mut acc) = (0.0, 0.0);
    for (k, m) in recent.iter().enumerate() {
        let w = 0.8_f64.powi(k as i32);
        wsum += w;
        acc += w * m.spent_cents as f64;
    }
    let base = acc / wsum;
    let mut factors = vec![Factor {
        label: "Dépenses habituelles".into(),
        amount_cents: base.round() as Cents,
        detail: format!(
            "moyenne pondérée des {} derniers mois (le plus récent compte le plus)",
            recent.len()
        ),
    }];

    // Tendance
    let mut trend = 0.0;
    // Sur les 6 derniers mois seulement : un mois exceptionnel de l'an dernier
    // (déjà pris en compte par la saisonnalité) ne doit pas fausser la pente.
    let window: Vec<&MonthActivity> = recent.iter().rev().cloned().collect();
    if window.len() >= 4 {
        let n = window.len() as f64;
        let xs: Vec<f64> = (0..window.len()).map(|i| i as f64).collect();
        let ys: Vec<f64> = window.iter().map(|m| m.spent_cents as f64).collect();
        let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
        let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
        let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        // La base pondérée est centrée environ 2 mois avant le dernier mois connu.
        let last = window.last().map(|m| m.month.clone()).unwrap_or_default();
        let ahead = months_between(&last, target).max(1) as f64 + 2.0;
        trend = (slope * ahead).clamp(-0.10 * base.abs(), 0.10 * base.abs());
        if trend.abs() >= 100.0 * 5.0 {
            factors.push(Factor {
                label: if trend > 0.0 {
                    "Tendance à la hausse".into()
                } else {
                    "Tendance à la baisse".into()
                },
                amount_cents: trend.round() as Cents,
                detail: format!(
                    "{} par mois en moyenne sur les {} derniers mois",
                    signed(slope),
                    window.len()
                ),
            });
        } else {
            trend = 0.0;
        }
    }

    // Saisonnalité
    let mut seasonal = 0.0;
    if let Some(ly) = add_months(target, -12)
        && let Some(m) = complete.iter().find(|m| m.month == ly)
    {
        let window: Vec<&MonthActivity> = complete
            .iter()
            .filter(|x| months_between(&x.month, &ly).abs() <= 6)
            .cloned()
            .collect();
        if window.len() >= 6 {
            let avg =
                window.iter().map(|x| x.spent_cents as f64).sum::<f64>() / window.len() as f64;
            if avg > 0.0 {
                let ratio = (m.spent_cents as f64 / avg).clamp(0.6, 1.4);
                seasonal = base * (ratio - 1.0) * 0.5;
                if seasonal.abs() >= 100.0 * 10.0 {
                    factors.push(Factor {
                        label: format!("Saisonnalité ({})", MONTH_NAMES[month_start(target).map(|d| d.month0()).unwrap_or(0) as usize]),
                        amount_cents: seasonal.round() as Cents,
                        detail: format!(
                            "{} vous aviez dépensé {} ({}{:.0} % par rapport à la moyenne) ; on en reprend la moitié",
                            month_name(&ly),
                            euros(m.spent_cents as f64),
                            if ratio >= 1.0 { "+" } else { "" },
                            (ratio - 1.0) * 100.0
                        ),
                    });
                } else {
                    seasonal = 0.0;
                }
            }
        }
    }

    // Marge de sécurité
    let ys: Vec<f64> = last12.iter().map(|m| m.spent_cents as f64).collect();
    let mean = ys.iter().sum::<f64>() / ys.len() as f64;
    let sd = if ys.len() >= 3 {
        (ys.iter().map(|y| (y - mean).powi(2)).sum::<f64>() / (ys.len() - 1) as f64).sqrt()
    } else {
        0.10 * base.abs()
    };
    let margin = (0.5 * sd).min(0.15 * base.abs());
    if margin >= 100.0 {
        factors.push(Factor {
            label: "Marge de sécurité".into(),
            amount_cents: margin.round() as Cents,
            detail: format!(
                "vos dépenses varient d'environ {} d'un mois sur l'autre ; on en garde la moitié",
                euros(sd)
            ),
        });
    }

    let expected = (base + trend + seasonal).max(0.0);
    let budget = round_up(expected + margin, 10_00);
    let low = ((expected - sd).max(0.0) / 1000.0).round() as Cents * 1000;
    let high = ((expected + sd) / 1000.0).round() as Cents * 1000;

    let months_used = complete.len().min(12) as u32;
    let confidence = match months_used {
        0..=2 => "faible",
        3..=5 => "moyenne",
        _ => "bonne",
    }
    .to_string();

    // Conseils
    let mut advice = Vec::new();
    if months_used < 3 {
        advice.push(format!(
            "Seulement {months_used} mois de dépenses connus : synchronise ou importe plus d'historique pour affiner."
        ));
    }
    let past: Vec<&MonthReview> = reviews
        .iter()
        .filter(|r| !r.partial && r.gap_cents.is_some() && r.month.as_str() < target)
        .rev()
        .take(6)
        .collect();
    if past.len() >= 2 {
        let avg_gap =
            past.iter().filter_map(|r| r.gap_cents).sum::<Cents>() as f64 / past.len() as f64;
        if avg_gap > 5_000.0 {
            advice.push(format!(
                "Sur les {} derniers mois, il est resté en moyenne {} par mois sur le compte : vous pouvez réduire le budget ou faire déduire le solde.",
                past.len(),
                euros(avg_gap)
            ));
        } else if avg_gap < -5_000.0 {
            advice.push(format!(
                "Sur les {} derniers mois, les dépenses ont dépassé le budget de {} par mois en moyenne : le budget conseillé en tient compte.",
                past.len(),
                euros(-avg_gap)
            ));
        }
    }
    if let Some(cur) = history
        .iter()
        .find(|m| m.partial && m.month == month_key(today))
    {
        let day = today.day() as f64;
        let days = days_in_month(today) as f64;
        if cur.month.as_str() == target && day >= 5.0 {
            let projected = cur.spent_cents as f64 / day * days * 0.5 + expected * 0.5;
            advice.push(format!(
                "Ce mois-ci : {} déjà dépensés au {} ; projection de fin de mois ≈ {}.",
                euros(cur.spent_cents as f64),
                today.format("%d/%m"),
                euros(projected)
            ));
        }
    }

    Some(Recommendation {
        budget_cents: budget,
        low_cents: low,
        high_cents: high,
        factors,
        months_used,
        confidence,
        advice,
    })
}

fn signed(c: f64) -> String {
    format!("{}{}", if c >= 0.0 { "+" } else { "" }, euros(c))
}

fn days_in_month(d: NaiveDate) -> u32 {
    let first = d.with_day(1).unwrap_or(d);
    first
        .checked_add_months(Months::new(1))
        .map(|n| (n - first).num_days() as u32)
        .unwrap_or(30)
}

/// Nombre de mois de `a` à `b` (positif si b est après a).
fn months_between(a: &str, b: &str) -> i32 {
    match (month_start(a), month_start(b)) {
        (Ok(a), Ok(b)) => (b.year() - a.year()) * 12 + b.month() as i32 - a.month() as i32,
        _ => 0,
    }
}

/// Bilan des mois : budget enregistré contre dépenses réelles.
pub fn reviews(plans: &[Plan], history: &[MonthActivity]) -> Vec<MonthReview> {
    let spent: HashMap<&str, &MonthActivity> =
        history.iter().map(|m| (m.month.as_str(), m)).collect();
    let mut months: Vec<String> = plans
        .iter()
        .map(|p| p.month.clone())
        .chain(history.iter().map(|m| m.month.clone()))
        .collect();
    months.sort();
    months.dedup();
    months
        .into_iter()
        .map(|m| {
            let plan = plans.iter().find(|p| p.month == m);
            let act = spent.get(m.as_str());
            let s = act.map_or(0, |a| a.spent_cents);
            MonthReview {
                budget_cents: plan.map(|p| p.budget_cents),
                transferred_cents: plan.map(|p| p.total_cents),
                spent_cents: s,
                gap_cents: plan.filter(|_| act.is_some()).map(|p| p.budget_cents - s),
                partial: act.is_some_and(|a| a.partial),
                month: m,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: i64, income: Cents) -> Participant {
        Participant {
            person_id: id,
            income_cents: income,
            share_bp: None,
            paid: false,
        }
    }

    fn input(mode: SplitMode, budget: Cents, parts: Vec<Participant>) -> PlanInput {
        PlanInput {
            month: "2026-12".into(),
            budget_cents: budget,
            mode,
            deduct_balance: false,
            cushion_cents: 0,
            rounding_cents: 100,
            participants: parts,
            note: String::new(),
        }
    }

    fn amounts(plan: &Plan) -> Vec<Cents> {
        plan.contributions.iter().map(|c| c.amount_cents).collect()
    }

    #[test]
    fn prorata_like_the_spreadsheet() {
        // 3 000 € et 2 000 € de revenus, 2 000 € à mettre : 1 200 € et 800 €.
        let plan = compute(
            &input(
                SplitMode::Prorata,
                2_000_00,
                vec![p(1, 3_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![1_200_00, 800_00]);
        assert_eq!(plan.total_cents, 2_000_00);
        assert!((plan.contributions[0].effort.unwrap() - 0.4).abs() < 1e-9);
        assert_eq!(plan.contributions[1].remaining_cents, 1_200_00);
    }

    #[test]
    fn rounds_each_transfer_up() {
        // 1 000 € au prorata de 1/3 - 2/3 : 333,33 et 666,67 → 334 et 667.
        let plan = compute(
            &input(
                SplitMode::Prorata,
                1_000_00,
                vec![p(1, 1_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![334_00, 667_00]);
        let mut i = input(
            SplitMode::Prorata,
            1_000_00,
            vec![p(1, 1_000_00), p(2, 2_000_00)],
        );
        i.rounding_cents = 10_00;
        assert_eq!(amounts(&compute(&i, None).unwrap()), vec![340_00, 670_00]);
        i.rounding_cents = 1;
        assert_eq!(amounts(&compute(&i, None).unwrap()), vec![333_34, 666_67]);
    }

    #[test]
    fn equal_and_custom_parts() {
        let plan = compute(
            &input(
                SplitMode::Egal,
                1_500_00,
                vec![p(1, 4_000_00), p(2, 1_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![750_00, 750_00]);
        let mut parts = vec![p(1, 0), p(2, 0)];
        parts[0].share_bp = Some(7_000);
        parts[1].share_bp = Some(3_000);
        let plan = compute(&input(SplitMode::Parts, 1_000_00, parts.clone()), None).unwrap();
        assert_eq!(amounts(&plan), vec![700_00, 300_00]);
        parts[1].share_bp = Some(2_000);
        assert!(compute(&input(SplitMode::Parts, 1_000_00, parts), None).is_err());
    }

    #[test]
    fn prorata_without_incomes_falls_back_to_equal() {
        let plan = compute(
            &input(SplitMode::Prorata, 1_000_00, vec![p(1, 0), p(2, 0)]),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![500_00, 500_00]);
    }

    #[test]
    fn equal_remaining_income() {
        // 4 000 et 2 000 €, 2 000 € de budget : R = 2 000 → 2 000 et 0.
        let plan = compute(
            &input(
                SplitMode::ResteAVivre,
                2_000_00,
                vec![p(1, 4_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![2_000_00, 0]);
        // 3 000 € de budget : R = 1 500 → 2 500 et 500 ; chacun garde 1 500.
        let plan = compute(
            &input(
                SplitMode::ResteAVivre,
                3_000_00,
                vec![p(1, 4_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![2_500_00, 500_00]);
        assert_eq!(
            plan.contributions[0].remaining_cents,
            plan.contributions[1].remaining_cents
        );
    }

    #[test]
    fn balance_above_cushion_reduces_transfers() {
        let mut i = input(SplitMode::Egal, 2_000_00, vec![p(1, 1), p(2, 1)]);
        i.deduct_balance = true;
        i.cushion_cents = 300_00;
        // 700 € sur le compte, 300 € de matelas : 400 € de moins à virer.
        let plan = compute(&i, Some(700_00)).unwrap();
        assert_eq!(plan.balance_used_cents, 400_00);
        assert_eq!(plan.to_transfer_cents, 1_600_00);
        assert_eq!(amounts(&plan), vec![800_00, 800_00]);
        // 100 € seulement : il faut reconstituer 200 € de matelas.
        let plan = compute(&i, Some(100_00)).unwrap();
        assert_eq!(plan.to_transfer_cents, 2_200_00);
        // Solde énorme : rien à virer.
        let plan = compute(&i, Some(10_000_00)).unwrap();
        assert_eq!(plan.total_cents, 0);
        // Sans l'option, le solde est ignoré.
        i.deduct_balance = false;
        assert_eq!(compute(&i, Some(10_000_00)).unwrap().total_cents, 2_000_00);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(compute(&input(SplitMode::Egal, 100, vec![]), None).is_err());
        assert!(compute(&input(SplitMode::Egal, -1, vec![p(1, 0)]), None).is_err());
        assert!(compute(&input(SplitMode::Egal, 100, vec![p(1, 0), p(1, 0)]), None).is_err());
        let mut i = input(SplitMode::Egal, 100, vec![p(1, 0)]);
        i.month = "décembre".into();
        assert!(compute(&i, None).is_err());
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn op(account: i64, date: &str, label: &str, amount: Cents) -> Operation {
        Operation {
            account_id: account,
            date: d(date),
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
            category: None,
            splits: vec![],
            split: None,
        }
    }

    #[test]
    fn activity_ignores_contributions_and_internal_transfers() {
        let ops = vec![
            op(1, "2026-10-01", "VIR SALAIRE ROBIN", 1_000_00), // virement d'un membre (compte non suivi)
            op(2, "2026-10-02", "VIR VERS COMPTE COMMUN", -800_00), // compte perso suivi
            op(1, "2026-10-03", "VIR DE ROBIN", 800_00),        // → interne
            op(1, "2026-10-05", "CARREFOUR", -150_00),
            op(1, "2026-10-09", "CARREFOUR REMBOURSEMENT", 20_00),
            op(1, "2026-10-20", "EDF", -80_00),
            op(1, "2026-12-02", "LIDL", -40_00),
        ];
        let a = activity(1, &ops, &[], d("2026-12-04"));
        assert_eq!(
            a.iter().map(|m| m.month.as_str()).collect::<Vec<_>>(),
            vec!["2026-10", "2026-11", "2026-12"]
        );
        assert_eq!(a[0].spent_cents, 210_00);
        // salaire reçu + virement interne d'un compte perso suivi
        assert_eq!(a[0].credits_cents, 1_800_00);
        assert_eq!(a[1].spent_cents, 0);
        assert!(a[2].partial && !a[0].partial);
    }

    fn months(values: &[(&str, Cents)]) -> Vec<MonthActivity> {
        values
            .iter()
            .map(|(m, v)| MonthActivity {
                month: m.to_string(),
                spent_cents: *v,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn recommends_from_recent_spending() {
        let h = months(&[
            ("2026-08", 1_500_00),
            ("2026-09", 1_500_00),
            ("2026-10", 1_500_00),
            ("2026-11", 1_500_00),
        ]);
        let r = recommend("2026-12", &h, &[], d("2026-12-01")).unwrap();
        // Dépenses stables : pas de tendance ni de marge, on arrondit à 10 €.
        assert_eq!(r.budget_cents, 1_500_00);
        assert_eq!(r.confidence, "moyenne");
        assert!(recommend("2026-12", &[], &[], d("2026-12-01")).is_none());
    }

    #[test]
    fn rising_spending_and_seasonality_raise_the_budget() {
        let mut v = Vec::new();
        // Une année à 1 500 € sauf décembre 2025 à 2 400 €, puis une hausse récente.
        let ms = [
            "2025-06", "2025-07", "2025-08", "2025-09", "2025-10", "2025-11", "2025-12", "2026-01",
            "2026-02", "2026-03", "2026-04", "2026-05", "2026-06", "2026-07", "2026-08", "2026-09",
            "2026-10", "2026-11",
        ];
        for m in ms {
            v.push((m, if m == "2025-12" { 2_400_00 } else { 1_500_00 }));
        }
        let flat = recommend("2026-12", &months(&v), &[], d("2026-12-01")).unwrap();
        assert!(
            flat.factors
                .iter()
                .any(|f| f.label.starts_with("Saisonnalité"))
        );
        assert!(flat.budget_cents > 1_700_00, "{}", flat.budget_cents);
        // Janvier n'était pas un mois chargé : pas de hausse saisonnière.
        let jan = recommend("2027-01", &months(&v), &[], d("2027-01-01")).unwrap();
        assert!(
            !jan.factors
                .iter()
                .any(|f| f.label.starts_with("Saisonnalité") && f.amount_cents > 0)
        );
        assert!(jan.budget_cents < flat.budget_cents);
    }

    #[test]
    fn reviews_compare_budget_and_spending_and_advise() {
        let h = months(&[
            ("2026-09", 1_000_00),
            ("2026-10", 1_000_00),
            ("2026-11", 1_000_00),
        ]);
        let plans: Vec<Plan> = ["2026-09", "2026-10", "2026-11"]
            .iter()
            .map(|m| {
                let mut i = input(SplitMode::Egal, 1_300_00, vec![p(1, 1), p(2, 1)]);
                i.month = m.to_string();
                compute(&i, None).unwrap()
            })
            .collect();
        let r = reviews(&plans, &h);
        assert_eq!(r[0].gap_cents, Some(300_00));
        let rec = recommend("2026-12", &h, &r, d("2026-12-01")).unwrap();
        assert!(
            rec.advice.iter().any(|a| a.contains("il est resté")),
            "{:?}",
            rec.advice
        );
    }

    #[test]
    fn matches_received_transfers() {
        let mut plan = compute(
            &input(
                SplitMode::Prorata,
                2_000_00,
                vec![p(1, 3_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        let ops = vec![
            op(1, "2026-11-28", "VIR ROBIN", 1_200_00),
            op(1, "2026-12-01", "VIR CAMILLE", 800_50),
            op(1, "2026-12-02", "VIR AUTRE", 1_200_00),
        ];
        match_received(&mut plan, 1, &ops);
        assert_eq!(plan.contributions[0].received_on, Some(d("2026-11-28")));
        assert_eq!(plan.contributions[1].received_on, Some(d("2026-12-01")));
    }

    #[test]
    fn default_month_switches_after_the_20th() {
        assert_eq!(default_month(d("2026-12-04")), "2026-12");
        assert_eq!(default_month(d("2026-12-24")), "2027-01");
    }
}
