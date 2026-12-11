//! Standing orders: what recurs on a fixed date on an account (rent
//! on the 5th of the month, car insurance every quarter, property tax every
//! October), declared or confirmed by the user.
//!
//! - Stored in the vault (`settings` table, key `standing_orders`), without a dedicated table.
//! - **Suggestions** come from the single detector of monthly
//!   transactions (`finance::forecast::recurring_series`): a series already
//!   covered by a standing order (even a paused one) is no longer suggested.
//! - The **balance forecast** reads these orders first: they
//!   replace the detected series they cover, and add the quarterly,
//!   half-yearly and yearly due dates that the detector does not see.
//!
//! API for other modules (project provisions): `StandingOrder::next_due`,
//! `occurrences`, `monthly_cents`, `is_active`, and `Store::list_standing_orders`.

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{OpCategory, Operation, label_stem, normalize};
use crate::finance::forecast::{Series, on_day};
use crate::model::Cents;

/// Frequency of a standing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    #[default]
    #[serde(rename = "mensuelle")]
    Monthly,
    #[serde(rename = "bimestrielle")]
    Bimonthly,
    #[serde(rename = "trimestrielle")]
    Quarterly,
    #[serde(rename = "semestrielle")]
    HalfYearly,
    #[serde(rename = "annuelle")]
    Yearly,
}

impl Frequency {
    pub const ALL: [Frequency; 5] = [
        Self::Monthly,
        Self::Bimonthly,
        Self::Quarterly,
        Self::HalfYearly,
        Self::Yearly,
    ];

    /// Number of months between two due dates.
    pub fn months(self) -> u32 {
        match self {
            Self::Monthly => 1,
            Self::Bimonthly => 2,
            Self::Quarterly => 3,
            Self::HalfYearly => 6,
            Self::Yearly => 12,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Monthly => "Chaque mois",
            Self::Bimonthly => "Tous les 2 mois",
            Self::Quarterly => "Chaque trimestre",
            Self::HalfYearly => "Tous les 6 mois",
            Self::Yearly => "Chaque année",
        }
    }
}

/// A standing order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StandingOrder {
    /// 0 = new.
    pub id: i64,
    pub account_id: i64,
    /// Name chosen by the user (« Loyer », « Taxe foncière »).
    pub label: String,
    /// Signed amount: negative = outgoing, positive = incoming.
    pub amount_cents: Cents,
    /// Budget category; absent = the one from the rules, based on the label.
    pub category: Option<OpCategory>,
    pub frequency: Frequency,
    /// First due date: sets the day of the month and, for a frequency longer
    /// than one month, which months apply (15 October yearly = every 15 October).
    pub first_date: NaiveDate,
    /// Last possible due date (end of the lease, of the loan…).
    pub end_date: Option<NaiveDate>,
    /// Paused: no longer forecast, kept so it can be resumed.
    pub paused: bool,
    pub note: String,
    /// Word of the bank label that identifies the actual transaction (without
    /// numbers); empty = the name.
    pub match_label: String,
    pub created_on: Option<NaiveDate>,
}

impl Default for StandingOrder {
    fn default() -> Self {
        Self {
            id: 0,
            account_id: 0,
            label: String::new(),
            amount_cents: 0,
            category: None,
            frequency: Frequency::Monthly,
            first_date: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or_default(),
            end_date: None,
            paused: false,
            note: String::new(),
            match_label: String::new(),
            created_on: None,
        }
    }
}

/// An actual transaction posted within ±`MATCH_DAYS` days of the due date settles it.
pub const MATCH_DAYS: i64 = 10;

impl StandingOrder {
    /// k-th due date (0 = the first), ignoring the end date and pausing.
    fn nth(&self, k: u32) -> Option<NaiveDate> {
        let first = self.first_date.with_day(1)?;
        let month =
            first.checked_add_months(Months::new(k.checked_mul(self.frequency.months())?))?;
        Some(on_day(month, self.first_date.day()))
    }

    /// Due dates from `from` to `to` inclusive, between the first one and the end date.
    /// Ignores pausing (the calendar stays the same).
    pub fn occurrences(&self, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
        let to = self.end_date.map_or(to, |e| e.min(to));
        let mut out = vec![];
        if to < self.first_date {
            return out;
        }
        let step = self.frequency.months() as i32;
        let gap = (from.year() - self.first_date.year()) * 12 + from.month0() as i32
            - self.first_date.month0() as i32;
        let mut k = (gap / step - 1).max(0) as u32;
        while let Some(d) = self.nth(k) {
            if d > to {
                break;
            }
            if d >= from {
                out.push(d);
            }
            k += 1;
        }
        out
    }

    /// Next due date from `on_or_after` (inclusive). None if
    /// the order is paused or ended.
    pub fn next_due(&self, on_or_after: NaiveDate) -> Option<NaiveDate> {
        if self.paused {
            return None;
        }
        let horizon = on_or_after.checked_add_months(Months::new(self.frequency.months() + 1))?;
        self.occurrences(on_or_after, horizon).into_iter().next()
    }

    /// Still scheduled as of `today`: not paused, not ended.
    pub fn is_active(&self, today: NaiveDate) -> bool {
        !self.paused && self.end_date.is_none_or(|e| e >= today)
    }

    /// Signed amount per month (−€1,200 per year → −€100).
    pub fn monthly_cents(&self) -> Cents {
        let n = self.frequency.months() as f64;
        (self.amount_cents as f64 / n).round() as Cents
    }

    /// Signed amount over a year.
    pub fn yearly_cents(&self) -> Cents {
        self.amount_cents * (12 / self.frequency.months()) as Cents
    }

    /// What to look for in the bank label.
    fn needle(&self) -> String {
        let m = normalize(&self.match_label);
        if m.is_empty() {
            normalize(&self.label)
        } else {
            m
        }
    }

    /// Is the actual transaction `o` an installment of this standing order?
    /// Same account, same direction, and the label matches (see `label_matches`)
    /// within ±30 % of the amount, or else the amount is exactly the same.
    pub fn matches(&self, o: &Operation) -> bool {
        if o.account_id != self.account_id || (o.amount_cents > 0) != (self.amount_cents > 0) {
            return false;
        }
        let amount = o.split.map_or(o.amount_cents, |s| s.total_cents);
        let close =
            (amount - self.amount_cents).abs() as f64 <= self.amount_cents.abs() as f64 * 0.3;
        (close && label_matches(&self.needle(), &o.full_label())) || amount == self.amount_cents
    }

    /// Covers the detected monthly series `s`: the series is then no longer
    /// suggested, nor forecast twice. Same account and same direction, then the same
    /// label, or (for a monthly order) the searched word in the
    /// label, or the same amount within ±10 % around the same day.
    pub fn covers(&self, s: &Series) -> bool {
        if s.account_id != self.account_id || (s.amount_cents > 0) != (self.amount_cents > 0) {
            return false;
        }
        let needle = self.needle();
        if s.label == needle {
            return true;
        }
        if self.frequency != Frequency::Monthly {
            return false;
        }
        let close = (s.amount_cents - self.amount_cents).abs() as f64
            <= self.amount_cents.abs() as f64 * 0.1;
        let day_gap = (s.day as i64 - self.first_date.day() as i64).abs();
        // A shared distinctive word (« EXEMPLE » in « VIR SEPA EXEMPLE SAS »).
        let shared = needle.split(' ').any(|w| {
            w.chars().count() >= 4 && !GENERIC.contains(&w) && s.label.split(' ').any(|x| x == w)
        });
        (!needle.is_empty() && s.label.contains(&needle))
            || (close && (shared || day_gap.min(31 - day_gap) <= 3))
    }

    /// Last recognized actual transaction, from `ops`.
    pub fn last_seen(&self, ops: &[Operation]) -> Option<NaiveDate> {
        ops.iter()
            .filter(|o| o.split.is_none_or(|s| s.index == 0) && self.matches(o))
            .map(|o| o.date)
            .max()
    }

    /// Due date already posted on the account: a recognized transaction within
    /// ±`MATCH_DAYS` days, no later than `today`. An amount that varies slightly
    /// (loan, electricity) under a label the bank writes differently
    /// also counts: within ±`CLOSE_PCT` % of the amount and ±`CLOSE_DAYS` days.
    pub fn paid(&self, due: NaiveDate, ops: &[Operation], today: NaiveDate) -> bool {
        ops.iter().any(|o| {
            let gap = (o.date - due).num_days().abs();
            o.date <= today
                && gap <= MATCH_DAYS
                && o.split.is_none_or(|s| s.index == 0)
                && (self.matches(o) || (gap <= CLOSE_DAYS && self.close_amount(o)))
        })
    }

    /// Same account, same direction, amount within ±`CLOSE_PCT` %.
    fn close_amount(&self, o: &Operation) -> bool {
        let amount = o.split.map_or(o.amount_cents, |s| s.total_cents);
        o.account_id == self.account_id
            && (amount > 0) == (self.amount_cents > 0)
            && (amount - self.amount_cents).abs() * 100 <= self.amount_cents.abs() * CLOSE_PCT
    }
}

/// Amount tolerance (in %) and day gap to recognize a due date without its label.
const CLOSE_PCT: i64 = 3;
const CLOSE_DAYS: i64 = 5;

/// Bank label words that don't say who pays or who receives.
const GENERIC: [&str; 12] = [
    "SEPA",
    "PRLV",
    "CARTE",
    "VERS",
    "VIREMENT",
    "PRELEVEMENT",
    "INST",
    "PERMANENT",
    "ECHEANCE",
    "PAIEMENT",
    "FACTURE",
    "MENSUEL",
];
const SMALL_WORDS: [&str; 12] = [
    "DE", "DU", "DES", "LA", "LE", "LES", "ET", "AU", "AUX", "POUR", "PAR", "SUR",
];

/// Does the bank label `label` match the searched text `needle` (already
/// normalized)? Yes if it contains it as is, or if it contains each of its
/// distinctive words, in any order (« PRELEVEMENT DE LBP CREDIT
/// IMMO » matches « PRLV SEPA LBP CREDIT IMMO 0712 »). A word may be
/// abbreviated in the label (IMMO for IMMOBILIER) or the other way round.
pub fn label_matches(needle: &str, label: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let label = normalize(label);
    if label.contains(needle) {
        return true;
    }
    let words: Vec<&str> = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let distinctive: Vec<&str> = needle
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !GENERIC.contains(w) && !SMALL_WORDS.contains(w))
        .collect();
    !distinctive.is_empty()
        && distinctive.iter().all(|n| {
            words.iter().any(|w| {
                w == n
                    || (n.chars().count() >= 4
                        && w.chars().count() >= 4
                        && (w.starts_with(n) || n.starts_with(w)))
            })
        })
}

/// A detected series that is not yet a standing order.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Suggestion {
    /// Key used to dismiss it (« account|label|direction »).
    pub key: String,
    /// Prefilled standing order (id 0), to be confirmed.
    pub order: StandingOrder,
    /// Distinct months in which it appeared.
    pub months: u32,
    pub last_date: NaiveDate,
}

pub fn suggestion_key(s: &Series) -> String {
    format!(
        "{}|{}|{}",
        s.account_id,
        s.label,
        if s.amount_cents > 0 { "+" } else { "-" }
    )
}

/// Readable name derived from a bank label (« PRLV SEPA NETFLIX » → « Netflix »,
/// « VIR INST VERS COMPTE JOINT » → « Virement vers compte joint »).
pub fn pretty_label(stem: &str) -> String {
    // Payments: the merchant name follows the prefix.
    const DROP: [&str; 9] = [
        "PRLV SEPA ",
        "PRLV ",
        "PRELEVEMENT SEPA ",
        "PRELEVEMENT ",
        "CB ",
        "CARTE ",
        "ECH ",
        "PAIEMENT CB ",
        "PAIEMENT ",
    ];
    // Transfers: keep « Virement », without the banking jargon.
    const TRANSFER: [&str; 7] = [
        "VIR SEPA ",
        "VIR INST ",
        "VIR PERMANENT ",
        "VIREMENT SEPA ",
        "VIREMENT PERMANENT ",
        "VIREMENT ",
        "VIR ",
    ];
    let s = stem.trim();
    let (prefix, rest) = if let Some(r) = DROP.iter().find_map(|p| s.strip_prefix(p)) {
        ("", r)
    } else if let Some(r) = TRANSFER.iter().find_map(|p| s.strip_prefix(p)) {
        let r = r.strip_prefix("PERMANENT ").unwrap_or(r);
        ("Virement ", r)
    } else {
        ("", s)
    };
    let lower = rest.trim().to_lowercase();
    if lower.is_empty() {
        return stem.to_string();
    }
    let lower = with_accents(&lower);
    if !prefix.is_empty() {
        return format!("{prefix}{lower}");
    }
    let mut c = lower.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => stem.to_string(),
    }
}

/// Statements are written without accents: restore them for the most common
/// label words (« Echeance pret » → « Échéance prêt »).
fn with_accents(s: &str) -> String {
    const WORDS: [(&str, &str); 12] = [
        ("echeance", "échéance"),
        ("pret", "prêt"),
        ("credit", "crédit"),
        ("electricite", "électricité"),
        ("telephone", "téléphone"),
        ("impots", "impôts"),
        ("impot", "impôt"),
        ("tresor", "trésor"),
        ("societe", "société"),
        ("generale", "générale"),
        ("epargne", "épargne"),
        ("regie", "régie"),
    ];
    s.split(' ')
        .map(|w| {
            WORDS
                .iter()
                .find(|(from, _)| *from == w)
                .map_or(w.to_string(), |(_, to)| to.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Capitalizes the known first names of the household (« Virement de robin » →
/// « Virement de Robin »). Comparison ignores accents and case.
pub fn with_names(label: &str, names: &[String]) -> String {
    let norm = |w: &str| crate::finance::categorize::normalize(w);
    label
        .split(' ')
        .map(|w| {
            names
                .iter()
                .find(|n| !n.is_empty() && norm(n) == norm(w))
                .cloned()
                .unwrap_or_else(|| w.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Detected series that are covered by no standing order
/// and not dismissed, as prefilled orders.
pub fn suggestions(
    series: &[Series],
    orders: &[StandingOrder],
    dismissed: &[String],
) -> Vec<Suggestion> {
    series
        .iter()
        .filter(|s| !orders.iter().any(|o| o.covers(s)))
        .filter(|s| !dismissed.contains(&suggestion_key(s)))
        .map(|s| {
            // Next due date on the usual day, after the last one seen.
            let next = s
                .last_date
                .with_day(1)
                .and_then(|d| d.checked_add_months(Months::new(1)))
                .map_or(s.last_date, |d| on_day(d, s.day));
            Suggestion {
                key: suggestion_key(s),
                order: StandingOrder {
                    account_id: s.account_id,
                    label: pretty_label(&s.label),
                    amount_cents: s.amount_cents,
                    category: Some(s.category).filter(|c| *c != OpCategory::Unknown),
                    frequency: Frequency::Monthly,
                    first_date: next,
                    match_label: s.label.clone(),
                    ..Default::default()
                },
                months: s.months,
                last_date: s.last_date,
            }
        })
        .collect()
}

/// Checks on an order being entered: warnings, never blocking.
pub fn checks(o: &StandingOrder, today: NaiveDate) -> Vec<String> {
    let mut out = vec![];
    let n = normalize(&o.label);
    let income_words = [
        "SALAIRE",
        "PAIE",
        "PENSION",
        "RETRAITE",
        "CAF",
        "ALLOCATION",
        "LOYER RECU",
    ];
    if o.amount_cents < 0 && income_words.iter().any(|w| n.contains(w)) {
        out.push(
            "C'est une entrée d'argent ? Choisis « Je reçois » plutôt que « Je paie ».".into(),
        );
    }
    if o.amount_cents.abs() >= 1_000_000 {
        out.push("Plus de 10 000 € à chaque échéance : vérifie le montant.".into());
    }
    if o.end_date.is_some_and(|e| e < today) {
        out.push("La date de fin est passée : l'opération ne sera plus prévue.".into());
    }
    if o.frequency != Frequency::Monthly && o.amount_cents.abs() < 2_000 {
        out.push(format!(
            "Moins de 20 € {} : c'est peut-être une opération mensuelle.",
            match o.frequency {
                Frequency::Yearly => "par an",
                _ => "par échéance",
            }
        ));
    }
    out
}

/// Label without numbers, as the detector compares it.
pub fn stem_of(o: &Operation) -> String {
    label_stem(&o.full_label())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn property_tax() -> StandingOrder {
        StandingOrder {
            id: 1,
            account_id: 1,
            label: "Taxe foncière".into(),
            amount_cents: -120_000,
            frequency: Frequency::Yearly,
            first_date: d("2025-10-15"),
            match_label: "DGFIP".into(),
            ..Default::default()
        }
    }

    #[test]
    fn calendar_quarterly_annual_and_month_ends() {
        let t = property_tax();
        assert_eq!(t.next_due(d("2026-12-07")), Some(d("2027-10-15")));
        assert_eq!(t.next_due(d("2026-10-15")), Some(d("2026-10-15")));
        assert_eq!(t.monthly_cents(), -10_000);
        assert_eq!(t.yearly_cents(), -120_000);
        let q = StandingOrder {
            frequency: Frequency::Quarterly,
            first_date: d("2026-01-31"),
            amount_cents: -9_000,
            ..Default::default()
        };
        // The 31st falls on the last day of shorter months, without drifting.
        assert_eq!(
            q.occurrences(d("2026-01-01"), d("2026-12-31")),
            vec![
                d("2026-01-31"),
                d("2026-04-30"),
                d("2026-07-31"),
                d("2026-10-31")
            ]
        );
        assert_eq!(q.monthly_cents(), -3_000);
        // End date, pausing.
        let mut m = StandingOrder {
            first_date: d("2026-01-05"),
            end_date: Some(d("2026-03-31")),
            amount_cents: -90_000,
            ..Default::default()
        };
        assert_eq!(m.occurrences(d("2025-01-01"), d("2027-01-01")).len(), 3);
        assert_eq!(m.next_due(d("2026-04-01")), None);
        assert!(!m.is_active(d("2026-04-01")));
        m.end_date = None;
        m.paused = true;
        assert_eq!(m.next_due(d("2026-04-01")), None);
        assert!(!m.is_active(d("2026-04-01")));
        // Before the first due date: nothing before it.
        assert!(
            property_tax()
                .occurrences(d("2020-01-01"), d("2025-10-14"))
                .is_empty()
        );
    }

    #[test]
    fn matching_and_suggestions() {
        let op = Operation {
            account_id: 1,
            date: d("2026-10-14"),
            label: "PRLV SEPA DGFIP IMPOT FONCIER 123".into(),
            counterparty: None,
            amount_cents: -118_000,
            category: None,
            splits: vec![],
            split: None,
            exceptional: false,
        };
        let t = property_tax();
        assert!(t.matches(&op));
        assert!(t.paid(d("2026-10-15"), std::slice::from_ref(&op), d("2026-12-01")));
        assert!(!t.paid(d("2027-10-15"), std::slice::from_ref(&op), d("2026-12-01")));
        assert_eq!(
            t.last_seen(std::slice::from_ref(&op)),
            Some(d("2026-10-14"))
        );
        let series = vec![
            Series {
                account_id: 1,
                label: "PRLV SEPA NETFLIX".into(),
                amount_cents: -1_399,
                day: 12,
                months: 6,
                last_date: d("2026-11-12"),
                category: OpCategory::Unknown,
            },
            Series {
                account_id: 1,
                label: "PRLV DGFIP MENSUALISATION".into(),
                amount_cents: -30_000,
                day: 15,
                months: 6,
                last_date: d("2026-11-15"),
                category: OpCategory::Unknown,
            },
        ];
        let s = suggestions(&series, &[t], &[]);
        // A yearly tax does not cover a monthly installment plan with the same label.
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].order.label, "Netflix");
        let monthly = StandingOrder {
            account_id: 1,
            label: "Impôt".into(),
            amount_cents: -30_000,
            first_date: d("2026-01-15"),
            ..Default::default()
        };
        assert_eq!(suggestions(&series, &[monthly], &[]).len(), 1);
        // Same amount within 2 %, different day, one shared word: covered.
        let netflix = StandingOrder {
            account_id: 1,
            label: "Abonnement".into(),
            match_label: "NETFLIX ABONNEMENT".into(),
            amount_cents: -1_400,
            first_date: d("2026-01-25"),
            ..Default::default()
        };
        assert!(netflix.covers(&series[0]));
        assert_eq!(s[0].order.first_date, d("2026-12-12"));
        assert_eq!(s[0].order.category, None);
        assert!(suggestions(&series[..1], &[], &[s[0].key.clone()]).is_empty());
        assert_eq!(
            pretty_label("VIR INST VERS COMPTE JOINT"),
            "Virement vers compte joint"
        );
        assert_eq!(
            pretty_label("VIR PERMANENT VERS LIVRET"),
            "Virement vers livret"
        );
        assert_eq!(pretty_label("PRELEVEMENT ECHEANCE PRET"), "Échéance prêt");
        assert_eq!(pretty_label("VIREMENT DE LEA"), "Virement de lea");
        assert_eq!(
            with_names("Virement de lea", &["Léa".to_string(), "Robin".to_string()]),
            "Virement de Léa"
        );
    }

    #[test]
    fn label_matches_words_in_any_order() {
        let n = normalize("PRELEVEMENT DE LBP CREDIT IMMO");
        assert!(label_matches(
            &n,
            "PRLV SEPA LBP CREDIT IMMO ECH/071226 ID FR12ZZZ"
        ));
        assert!(label_matches(
            &n,
            "PRELEVEMENT DE LBP CREDIT IMMOBILIER 0042"
        ));
        assert!(!label_matches(&n, "PRLV SEPA LBP ASSURANCE"));
        // A word split by a number (« PRLV SEPA 123 SPOTIFY ») no longer gets in the way.
        assert!(label_matches(
            "PRLV SEPA SPOTIFY AB",
            "PRLV SEPA 1234567 SPOTIFY AB"
        ));
        assert!(label_matches("ORANGE", "PRLV SEPA ORANGE SA"));
        assert!(!label_matches("", "ORANGE"));
        // Only generic words, in another order: nothing distinctive.
        assert!(!label_matches("SEPA PRLV", "PRLV SEPA NETFLIX"));
    }
}
