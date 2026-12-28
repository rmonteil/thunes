//! Joint account: how much each person transfers every month, and how much to put in overall.
//!
//! Each month, the household members enter their income, we set the
//! joint account's budget and the application computes each person's transfer:
//!
//! - **pro rata to income**: whoever earns 60% of the couple's income pays
//!   60% of the budget;
//! - **equal shares** (50/50);
//! - **custom shares** (e.g. 70/30);
//! - **equal "reste à vivre"** (disposable income): everyone keeps the same amount for themselves once their
//!   transfer is made (the most redistributive).
//!
//! The budget can be **recommended** from the joint account's actual
//! spending (synced or imported transactions): weighted recent average,
//! trend, seasonality (same month last year), safety margin, and
//! balance already on the account.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::finance::categorize::{Categorizer, OpCategory, Operation, Rule};
use crate::model::Cents;

/// Key of the settings in the `settings` table.
pub const SETTINGS_KEY: &str = "joint.settings";

// ------------------------------------------------------------------ model

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    /// Pro rata to income (like the original spreadsheet).
    #[default]
    Prorata,
    /// 50/50 (or 1/n).
    #[serde(rename = "egal")]
    Equal,
    /// Shares set by hand, in basis points (10,000 = 100%).
    #[serde(rename = "parts")]
    Shares,
    /// Everyone keeps the same "reste à vivre" (disposable income) after their transfer.
    #[serde(rename = "reste_a_vivre")]
    EqualRemaining,
}

impl SplitMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prorata => "prorata",
            Self::Equal => "egal",
            Self::Shares => "parts",
            Self::EqualRemaining => "reste_a_vivre",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "egal" => Self::Equal,
            "parts" => Self::Shares,
            "reste_a_vivre" => Self::EqualRemaining,
            _ => Self::Prorata,
        }
    }
}

/// Lasting settings of the joint account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointSettings {
    /// The tracked joint account (transactions and balance).
    pub account_id: Option<i64>,
    /// People who fund the account.
    pub persons: Vec<i64>,
    pub mode: SplitMode,
    /// Rounding of each transfer, upwards (100 = to the euro).
    pub rounding_cents: Cents,
    /// Cushion to always leave on the account.
    pub cushion_cents: Cents,
    /// Deduct from the transfer what exceeds the cushion on the account.
    pub deduct_balance: bool,
    /// Day of the month each person makes their transfer, when entered by
    /// hand (otherwise guessed from past transfers or from their salary).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub transfer_days: BTreeMap<i64, u32>,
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
            transfer_days: BTreeMap::new(),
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
        if self.transfer_days.values().any(|d| !(1..=31).contains(d)) {
            return Err(Error::Invalid(
                "le jour du virement doit être compris entre 1 et 31".into(),
            ));
        }
        Ok(())
    }
}

/// What a person declares for the month.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Participant {
    pub person_id: i64,
    /// Net income for the month.
    pub income_cents: Cents,
    /// Share set by hand (`Shares` mode), in basis points.
    #[serde(default)]
    pub share_bp: Option<u32>,
    /// Transfer made (ticked by hand).
    #[serde(default)]
    pub paid: bool,
}

/// Input for a month.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanInput {
    /// "2026-12"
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

/// Transfer computed for one person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contribution {
    pub person_id: i64,
    pub income_cents: Cents,
    pub share_bp: Option<u32>,
    /// Amount to transfer, rounded.
    pub amount_cents: Cents,
    /// Actual share of the total transferred (0..1).
    pub share: f64,
    /// Share of the person's income (transfer / income).
    pub effort: Option<f64>,
    /// What they have left after the transfer.
    pub remaining_cents: Cents,
    pub paid: bool,
    /// Credit received on the joint account matching this transfer.
    #[serde(default)]
    pub received_on: Option<NaiveDate>,
}

/// Result of the computation for a month.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub month: String,
    pub budget_cents: Cents,
    pub mode: SplitMode,
    pub deduct_balance: bool,
    pub cushion_cents: Cents,
    pub rounding_cents: Cents,
    /// Joint account balance used for the computation.
    pub balance_cents: Option<Cents>,
    /// Amount deducted thanks to the balance (negative = cushion to rebuild).
    pub balance_used_cents: Cents,
    /// What must be transferred in total, before rounding.
    pub to_transfer_cents: Cents,
    /// Sum of the rounded transfers.
    pub total_cents: Cents,
    pub contributions: Vec<Contribution>,
    /// Recommended budget at the time of saving.
    pub recommended_cents: Option<Cents>,
    pub note: String,
}

// ------------------------------------------------------------------ split

/// Rounding up to the next unit.
fn round_up(cents: f64, step: Cents) -> Cents {
    let step = step.max(1) as f64;
    // tolerance: €12.000000001 must not become €13
    ((cents / step) - 1e-9).ceil().max(0.0) as Cents * step as Cents
}

/// Raw shares (sum = 1) of each participant.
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
        SplitMode::Equal => equal,
        SplitMode::Prorata => {
            if sum_income <= 0.0 {
                equal
            } else {
                incomes.iter().map(|i| i / sum_income).collect()
            }
        }
        SplitMode::Shares => {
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
        SplitMode::EqualRemaining => {
            let total = total_cents.max(0) as f64;
            if total == 0.0 {
                return Ok(equal);
            }
            if total >= sum_income {
                // The budget exceeds the combined income: everyone gives everything,
                // and the rest is split equally.
                let extra = (total - sum_income) / n as f64;
                return Ok(incomes.iter().map(|i| (i + extra) / total).collect());
            }
            // We look for the common "reste à vivre" R such that Σ max(0, income − R) = total.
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

/// Computes the month's transfers.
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
        // What exceeds the cushion reduces the transfer; a balance below the
        // cushion increases it to rebuild it.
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

// ------------------------------------------------------------------ months

/// First day of a "YYYY-MM" month.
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

/// Month to prepare by default: the current month until the 19th, the next one
/// from the 20th (transfers are often prepared at the end of the month).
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

// ------------------------------------------------------------------ actual spending

/// Spending and income of a month on the joint account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthActivity {
    pub month: String,
    /// Spending net of refunds.
    pub spent_cents: Cents,
    /// Transfers to savings from the joint account.
    pub saved_cents: Cents,
    /// Credits received (members' transfers, other income).
    pub credits_cents: Cents,
    pub operations: u32,
    /// Incomplete month (the current month).
    pub partial: bool,
    /// Part of `spent_cents` marked exceptional (left out of the recommendation).
    #[serde(default)]
    pub exceptional_cents: Cents,
}

impl MonthActivity {
    /// Spending of a usual month: without the expenses marked exceptional.
    pub fn usual_cents(&self) -> Cents {
        self.spent_cents - self.exceptional_cents
    }
}

/// Month-by-month spending of account `account_id`, from the first month with
/// transactions up to the current month (included, marked `partial`).
/// `all_ops` contains the transactions of all accounts, to recognize
/// internal transfers.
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
            (OpCategory::Internal, false)
            | (OpCategory::Income(_), false)
            | (OpCategory::Unknown, false) => m.credits_cents += o.amount_cents,
            (OpCategory::Internal, true) => {}
            (OpCategory::Savings, _) => m.saved_cents -= o.amount_cents,
            // debit (expense, unknown, reversed "income") or refund of an expense
            _ => {
                m.spent_cents -= o.amount_cents;
                if o.exceptional && o.amount_cents < 0 {
                    m.exceptional_cents -= o.amount_cents;
                }
            }
        }
    }
    // Months without any transaction between the first one and today: zero spending.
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

/// Received credit matching a planned transfer: same amount within €1,
/// between the 20th of the previous month and the end of the month. Each credit is used only once.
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

// ------------------------------------------------------------------ recommendation

/// A component of the recommendation, to explain it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Factor {
    pub label: String,
    pub amount_cents: Cents,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    /// Recommended budget for the month, rounded to €10.
    pub budget_cents: Cents,
    /// Low / high range (likely spending).
    pub low_cents: Cents,
    pub high_cents: Cents,
    pub factors: Vec<Factor>,
    /// Complete months used.
    pub months_used: u32,
    /// "faible", "moyenne", "bonne".
    pub confidence: String,
    /// Advice in plain words (accumulated surplus, balance, heavy month…).
    pub advice: Vec<String>,
    /// Months not counted at their actual spending: expenses marked
    /// exceptional left out, or a month far above the others brought back
    /// to a usual level. Most recent first.
    #[serde(default)]
    pub adjusted: Vec<AdjustedMonth>,
}

/// A month counted for less than what was actually spent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdjustedMonth {
    pub month: String,
    /// Actually spent.
    pub spent_cents: Cents,
    /// Expenses marked exceptional (left out).
    pub exceptional_cents: Cents,
    /// Amount used for the recommendation.
    pub counted_cents: Cents,
    /// Still far above the usual months once the exceptional expenses are
    /// left out: brought back to `counted_cents` (an expense to mark?).
    pub capped: bool,
}

/// Tracking of a past month: planned budget versus actual spending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonthReview {
    pub month: String,
    pub budget_cents: Option<Cents>,
    pub transferred_cents: Option<Cents>,
    pub spent_cents: Cents,
    /// Budget − spending (positive = some was left over).
    pub gap_cents: Option<Cents>,
    pub partial: bool,
    /// Part of `spent_cents` marked exceptional.
    #[serde(default)]
    pub exceptional_cents: Cents,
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

/// Recommended budget for `target` ("YYYY-MM").
///
/// - Base: average of the last 6 complete months, weighted (the most
///   recent month counts the most, each older month 20% less).
/// - Trend: slope of the last 6 months (linear regression), projected
///   up to the target month, capped at ±10% of the base. From 4 months.
/// - Seasonality: if the same month last year is known, its deviation from the
///   annual average, applied by half (caution) and bounded to ±40%.
/// - Margin: half the monthly variability (standard deviation), at most 15%.
///
/// `history`: monthly activity (the partial month is ignored for the base).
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
    let recent: Vec<&MonthActivity> = complete.iter().rev().take(6).cloned().collect(); // most recent first

    // What a usual month cost: expenses marked exceptional left out, and a
    // month still far above the others (a one-off expense nobody marked yet)
    // brought back to the robust ceiling of the last 12 months.
    let ceiling = crate::exceptional::usual_ceiling(
        &last12
            .iter()
            .map(|m| m.usual_cents() as f64)
            .collect::<Vec<_>>(),
    );
    let counted: HashMap<&str, f64> = complete
        .iter()
        .map(|m| {
            let usual = m.usual_cents() as f64;
            (m.month.as_str(), ceiling.map_or(usual, |c| usual.min(c)))
        })
        .collect();
    let value = |m: &MonthActivity| counted.get(m.month.as_str()).copied().unwrap_or(0.0);
    let adjusted: Vec<AdjustedMonth> = last12
        .iter()
        .rev()
        .filter_map(|m| {
            let c = value(m).round() as Cents;
            (c < m.spent_cents - 100).then(|| AdjustedMonth {
                month: m.month.clone(),
                spent_cents: m.spent_cents,
                exceptional_cents: m.exceptional_cents,
                counted_cents: c,
                capped: c < m.usual_cents() - 100,
            })
        })
        .collect();

    let (mut wsum, mut acc) = (0.0, 0.0);
    for (k, m) in recent.iter().enumerate() {
        let w = 0.8_f64.powi(k as i32);
        wsum += w;
        acc += w * value(m);
    }
    let base = acc / wsum;
    let mut factors = vec![Factor {
        label: "Dépenses habituelles".into(),
        amount_cents: base.round() as Cents,
        detail: format!(
            "moyenne pondérée des {} derniers mois (le plus récent compte le plus){}",
            recent.len(),
            if adjusted
                .iter()
                .any(|a| recent.iter().any(|m| m.month == a.month))
            {
                ", hors dépenses exceptionnelles"
            } else {
                ""
            }
        ),
    }];

    // Trend
    let mut trend = 0.0;
    // Over the last 6 months only: an exceptional month from last year
    // (already taken into account by seasonality) must not skew the slope.
    // A month brought back to a usual level says nothing about a trend either.
    let window: Vec<&MonthActivity> = recent
        .iter()
        .rev()
        .filter(|m| !adjusted.iter().any(|a| a.capped && a.month == m.month))
        .cloned()
        .collect();
    if window.len() >= 4 {
        let n = window.len() as f64;
        let xs: Vec<f64> = (0..window.len()).map(|i| i as f64).collect();
        let ys: Vec<f64> = window.iter().map(|m| value(m)).collect();
        let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
        let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
        let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        // The weighted base is centered about 2 months before the last known month.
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

    // Seasonality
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
            let avg = window.iter().map(|x| value(x)).sum::<f64>() / window.len() as f64;
            if avg > 0.0 {
                let ratio = (value(m) / avg).clamp(0.6, 1.4);
                seasonal = base * (ratio - 1.0) * 0.5;
                if seasonal.abs() >= 100.0 * 10.0 {
                    factors.push(Factor {
                        label: format!("Saisonnalité ({})", MONTH_NAMES[month_start(target).map(|d| d.month0()).unwrap_or(0) as usize]),
                        amount_cents: seasonal.round() as Cents,
                        detail: format!(
                            "{} vous aviez dépensé {} ({}{:.0} % par rapport à la moyenne) ; on en reprend la moitié",
                            month_name(&ly),
                            euros(value(m)),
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

    // Safety margin
    let ys: Vec<f64> = last12.iter().map(|m| value(m)).collect();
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

    // Advice
    let mut advice = Vec::new();
    if months_used < 3 {
        advice.push(format!(
            "Seulement {months_used} mois de dépenses connus : synchronise ou importe plus d'historique pour affiner."
        ));
    }
    for a in adjusted
        .iter()
        .filter(|a| a.capped && recent.iter().any(|m| m.month == a.month))
    {
        advice.push(format!(
            "En {}, {} de dépenses, bien plus que d'habitude : ce mois compte pour {} dans le conseil. Si une dépense exceptionnelle en est la cause, marque-la comme telle : elle sortira du calcul.",
            month_name(&a.month),
            euros(a.spent_cents as f64),
            euros(a.counted_cents as f64)
        ));
    }
    let past: Vec<&MonthReview> = reviews
        .iter()
        .filter(|r| !r.partial && r.gap_cents.is_some() && r.month.as_str() < target)
        .rev()
        .take(6)
        .collect();
    if past.len() >= 2 {
        // On usual months: an exceptional expense says nothing about the budget.
        let avg_gap = past
            .iter()
            .filter_map(|r| r.gap_cents.map(|g| g + r.exceptional_cents))
            .sum::<Cents>() as f64
            / past.len() as f64;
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
            let projected = cur.usual_cents() as f64 / day * days * 0.5 + expected * 0.5;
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
        adjusted,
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

/// Number of months from `a` to `b` (positive if b is after a).
fn months_between(a: &str, b: &str) -> i32 {
    match (month_start(a), month_start(b)) {
        (Ok(a), Ok(b)) => (b.year() - a.year()) * 12 + b.month() as i32 - a.month() as i32,
        _ => 0,
    }
}

/// Month review: saved budget versus actual spending.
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
                exceptional_cents: act.map_or(0, |a| a.exceptional_cents),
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
        // €3,000 and €2,000 of income, €2,000 to put in: €1,200 and €800.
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
        // €1,000 pro rata 1/3 - 2/3: 333.33 and 666.67 → 334 and 667.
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
                SplitMode::Equal,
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
        let plan = compute(&input(SplitMode::Shares, 1_000_00, parts.clone()), None).unwrap();
        assert_eq!(amounts(&plan), vec![700_00, 300_00]);
        parts[1].share_bp = Some(2_000);
        assert!(compute(&input(SplitMode::Shares, 1_000_00, parts), None).is_err());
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
        // 4,000 and €2,000, €2,000 budget: R = 2,000 → 2,000 and 0.
        let plan = compute(
            &input(
                SplitMode::EqualRemaining,
                2_000_00,
                vec![p(1, 4_000_00), p(2, 2_000_00)],
            ),
            None,
        )
        .unwrap();
        assert_eq!(amounts(&plan), vec![2_000_00, 0]);
        // €3,000 budget: R = 1,500 → 2,500 and 500; each keeps 1,500.
        let plan = compute(
            &input(
                SplitMode::EqualRemaining,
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
        let mut i = input(SplitMode::Equal, 2_000_00, vec![p(1, 1), p(2, 1)]);
        i.deduct_balance = true;
        i.cushion_cents = 300_00;
        // €700 on the account, €300 cushion: €400 less to transfer.
        let plan = compute(&i, Some(700_00)).unwrap();
        assert_eq!(plan.balance_used_cents, 400_00);
        assert_eq!(plan.to_transfer_cents, 1_600_00);
        assert_eq!(amounts(&plan), vec![800_00, 800_00]);
        // Only €100: €200 of cushion must be rebuilt.
        let plan = compute(&i, Some(100_00)).unwrap();
        assert_eq!(plan.to_transfer_cents, 2_200_00);
        // Huge balance: nothing to transfer.
        let plan = compute(&i, Some(10_000_00)).unwrap();
        assert_eq!(plan.total_cents, 0);
        // Without the option, the balance is ignored.
        i.deduct_balance = false;
        assert_eq!(compute(&i, Some(10_000_00)).unwrap().total_cents, 2_000_00);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(compute(&input(SplitMode::Equal, 100, vec![]), None).is_err());
        assert!(compute(&input(SplitMode::Equal, -1, vec![p(1, 0)]), None).is_err());
        assert!(compute(&input(SplitMode::Equal, 100, vec![p(1, 0), p(1, 0)]), None).is_err());
        let mut i = input(SplitMode::Equal, 100, vec![p(1, 0)]);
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
            exceptional: false,
        }
    }

    #[test]
    fn activity_ignores_contributions_and_internal_transfers() {
        let ops = vec![
            op(1, "2026-10-01", "VIR SALAIRE ROBIN", 1_000_00), // transfer from a member (untracked account)
            op(2, "2026-10-02", "VIR VERS COMPTE COMMUN", -800_00), // tracked personal account
            op(1, "2026-10-03", "VIR DE ROBIN", 800_00),        // → internal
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
        // salary received + internal transfer from a tracked personal account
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
        // Stable spending: no trend or margin, rounded to €10.
        assert_eq!(r.budget_cents, 1_500_00);
        assert_eq!(r.confidence, "moyenne");
        assert!(recommend("2026-12", &[], &[], d("2026-12-01")).is_none());
    }

    #[test]
    fn a_one_off_expense_does_not_skew_the_budget() {
        // €1,500 a month, then €4,500 last month (a €3,000 washing machine).
        let mut h = months(&[
            ("2026-06", 1_500_00),
            ("2026-07", 1_500_00),
            ("2026-08", 1_500_00),
            ("2026-09", 1_500_00),
            ("2026-10", 1_500_00),
            ("2026-11", 4_500_00),
        ]);
        let before = recommend("2026-12", &h, &[], d("2026-12-01")).unwrap();
        // Not marked yet: the month is brought back to a usual level (+35 % at most).
        assert!(before.budget_cents <= 1_800_00, "{}", before.budget_cents);
        assert_eq!(before.adjusted.len(), 1);
        assert!(before.adjusted[0].capped);
        assert_eq!(before.adjusted[0].counted_cents, 2_025_00);
        assert!(before.advice.iter().any(|a| a.contains("novembre 2026")));
        // Marked: left out entirely, the budget is the usual one.
        h[5].exceptional_cents = 3_000_00;
        let after = recommend("2026-12", &h, &[], d("2026-12-01")).unwrap();
        assert_eq!(after.budget_cents, 1_500_00);
        assert_eq!(after.adjusted[0].exceptional_cents, 3_000_00);
        assert!(!after.adjusted[0].capped);
        assert!(
            after.factors[0]
                .detail
                .contains("hors dépenses exceptionnelles")
        );
        assert!(!after.advice.iter().any(|a| a.contains("novembre 2026")));
    }

    #[test]
    fn activity_sets_exceptional_expenses_apart() {
        let mut o = op(1, "2026-11-08", "CB DARTY", -3_000_00);
        o.exceptional = true;
        let ops = vec![op(1, "2026-11-02", "CB CARREFOUR", -100_00), o];
        let a = activity(1, &ops, &[], d("2026-12-02"));
        let nov = a.iter().find(|m| m.month == "2026-11").unwrap();
        assert_eq!(nov.spent_cents, 3_100_00);
        assert_eq!(nov.exceptional_cents, 3_000_00);
        assert_eq!(nov.usual_cents(), 100_00);
    }

    #[test]
    fn rising_spending_and_seasonality_raise_the_budget() {
        let mut v = Vec::new();
        // A year at €1,500 except December 2025 at €2,400, then a recent increase.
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
        // January was not a heavy month: no seasonal increase.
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
                let mut i = input(SplitMode::Equal, 1_300_00, vec![p(1, 1), p(2, 1)]);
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
