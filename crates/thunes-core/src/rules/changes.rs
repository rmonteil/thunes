//! Telling the user when an official figure changes.
//!
//! A [`Snapshot`] records the figures that matter to the user (Livret A and LEP
//! rates, PASS, income-tax scale of the recent years). It is kept in the vault;
//! when the figures in use differ from the recorded ones (new release of the
//! app, or new official-rates feed), [`detect`] describes each change in plain
//! French. The changes go to the « À faire » box (and to the reminders) until
//! the user marks them as read.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::feed::{Regulated, extend_rates};
use super::{Status, income_tax, pass_with_status};
use crate::passive::rates::{LEP_RATES, PEL_RATES};
use crate::securities::perf::LIVRET_A_RATES;

/// Figures seen by the user: key → value.
pub type Snapshot = BTreeMap<String, String>;

/// How long a change stays in « À faire » when it is not marked as read.
pub const KEEP_DAYS: i64 = 60;

/// A change of an official figure, described for the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleChange {
    pub key: String,
    pub value: String,
    pub title: String,
    pub why: String,
    /// Day the new figure applies from.
    pub applies_on: Option<NaiveDate>,
    /// Day Thunes noticed it.
    pub detected: NaiveDate,
    /// Screen where the figure is used: (view, tab).
    pub view: String,
    pub tab: Option<String>,
}

impl RuleChange {
    /// Identifier in « À faire » (dismissing it marks the change as read).
    pub fn id(&self) -> String {
        format!("rules:{}:{}", self.key, self.value)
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

fn first_of((y, m): (i32, u32)) -> String {
    format!("1er {} {y}", MONTHS[(m - 1) as usize])
}

fn pct(r: f64) -> String {
    let s = format!("{:.2}", r * 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", s.replace('.', ","))
}

fn euros(cents: i64) -> String {
    let e = (cents as f64 / 100.0).round() as i64;
    let digits = e.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    format!("{}{out} €", if e < 0 { "-" } else { "" })
}

fn rate_value(table: &[((i32, u32), f64)]) -> Option<String> {
    table
        .last()
        .map(|((y, m), r)| format!("{y:04}-{m:02}:{r:.4}"))
}

fn income_tax_value(year: i32) -> Option<String> {
    let r = income_tax(year);
    (r.status != Status::Carried).then(|| {
        let b: Vec<String> = r.brackets[..4].iter().map(|(u, _)| u.to_string()).collect();
        format!("{:?}:{}", r.status, b.join(":")).to_lowercase()
    })
}

/// Figures in use around `today`.
pub fn snapshot(today: NaiveDate) -> Snapshot {
    let y = today.year();
    let mut s = Snapshot::new();
    if let Some(v) = rate_value(&extend_rates(LIVRET_A_RATES, Regulated::LivretA)) {
        s.insert("livret_a".into(), v);
    }
    if let Some(v) = rate_value(&extend_rates(LEP_RATES, Regulated::Lep)) {
        s.insert("lep".into(), v);
    }
    if let Some(v) = rate_value(&extend_rates(PEL_RATES, Regulated::Pel)) {
        s.insert("pel".into(), v);
    }
    for year in [y, y + 1] {
        let (cents, status) = pass_with_status(year);
        if status != Status::Carried {
            s.insert(
                format!("pass:{year}"),
                format!("{cents}:{status:?}").to_lowercase(),
            );
        }
    }
    for year in [y - 1, y] {
        if let Some(v) = income_tax_value(year) {
            s.insert(format!("income_tax:{year}"), v);
        }
    }
    s
}

fn parse_rate(v: &str) -> Option<((i32, u32), f64)> {
    let (month, rate) = v.split_once(':')?;
    let (yy, mm) = month.split_once('-')?;
    Some(((yy.parse().ok()?, mm.parse().ok()?), rate.parse().ok()?))
}

fn rate_change(
    key: &str,
    name: &str,
    table: &[((i32, u32), f64)],
    value: &str,
    today: NaiveDate,
) -> Option<RuleChange> {
    let (month, rate) = parse_rate(value)?;
    let before = table
        .iter()
        .rev()
        .find(|(m, _)| *m < month)
        .map(|(_, r)| *r);
    let starts = NaiveDate::from_ymd_opt(month.0, month.1, 1)?;
    let was = before
        .map(|b| format!(" (avant : {})", pct(b)))
        .unwrap_or_default();
    let title = if starts > today {
        format!(
            "Le taux du {name} passera à {} le {}",
            pct(rate),
            first_of(month)
        )
    } else {
        format!(
            "Le taux du {name} est de {} depuis le {}",
            pct(rate),
            first_of(month)
        )
    };
    Some(RuleChange {
        key: key.into(),
        value: value.into(),
        title: format!("{title}{was}"),
        why: "Taux fixé par l'État. Thunes en tient compte pour les intérêts de tes livrets, tes revenus passifs et tes projections.".into(),
        applies_on: Some(starts),
        detected: today,
        view: "revenus".into(),
        tab: Some("patrimoine".into()),
    })
}

/// A new PEL rate only concerns the plans opened from that month.
fn pel_change(
    table: &[((i32, u32), f64)],
    value: &str,
    today: NaiveDate,
) -> Option<RuleChange> {
    let (month, rate) = parse_rate(value)?;
    let change = rate_change("pel", "PEL", table, value, today)?;
    let before = table.iter().rev().find(|(m, _)| *m < month);
    let was = before
        .map(|(_, b)| format!(" (avant : {})", pct(*b)))
        .unwrap_or_default();
    Some(RuleChange {
        title: format!(
            "PEL ouverts à partir du {} : {}{was}",
            first_of(month),
            pct(rate)
        ),
        why: "Le taux d'un PEL est fixé à son ouverture : celui d'un PEL déjà ouvert ne change pas.".into(),
        ..change
    })
}

/// Changes between the figures the user has seen and those in use. Nothing
/// on the first run (`seen` empty): the figures are only recorded.
pub fn detect(seen: &Snapshot, now: &Snapshot, today: NaiveDate) -> Vec<RuleChange> {
    if seen.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    for (key, value) in now {
        if seen.get(key) == Some(value) {
            continue;
        }
        let change = if key == "livret_a" {
            let t = extend_rates(LIVRET_A_RATES, Regulated::LivretA);
            rate_change(key, "Livret A et du LDDS", &t, value, today)
        } else if key == "lep" {
            let t = extend_rates(LEP_RATES, Regulated::Lep);
            rate_change(key, "LEP", &t, value, today)
        } else if key == "pel" {
            let t = extend_rates(PEL_RATES, Regulated::Pel);
            pel_change(&t, value, today)
        } else if let Some(year) = key
            .strip_prefix("pass:")
            .and_then(|y| y.parse::<i32>().ok())
        {
            let (cents, status) = pass_with_status(year);
            let (prev, _) = pass_with_status(year - 1);
            let settled = if status == Status::Official {
                "fixé"
            } else {
                "annoncé"
            };
            Some(RuleChange {
                key: key.clone(),
                value: value.clone(),
                title: format!(
                    "Plafond de la Sécurité sociale {year} {settled} : {} (avant : {})",
                    euros(cents),
                    euros(prev)
                ),
                why: "Il fixe le plafond de déduction de ton PER, l'abondement maximal de ton employeur et les plafonds des indépendants. Thunes recalcule avec.".into(),
                applies_on: NaiveDate::from_ymd_opt(year, 1, 1),
                detected: today,
                view: "revenus".into(),
                tab: Some("impot".into()),
            })
        } else if let Some(year) = key
            .strip_prefix("income_tax:")
            .and_then(|y| y.parse::<i32>().ok())
        {
            let r = income_tax(year);
            let first = euros(r.brackets[0].0);
            let title = match r.status {
                Status::Official => format!(
                    "Barème de l'impôt sur les revenus {year} définitif (impôt payé en {}) : 0 % jusqu'à {first} par part",
                    year + 1
                ),
                _ => format!(
                    "Barème proposé pour les revenus {year} (projet de loi de finances) : 0 % jusqu'à {first} par part"
                ),
            };
            Some(RuleChange {
                key: key.clone(),
                value: value.clone(),
                title,
                why: "Thunes a recalculé ton impôt, ta tranche et l'intérêt d'un versement PER avec ce barème.".into(),
                applies_on: None,
                detected: today,
                view: "revenus".into(),
                tab: Some("impot".into()),
            })
        } else {
            None
        };
        out.extend(change);
    }
    out
}

/// Updates the pending changes: adds the new ones, drops those older than
/// [`KEEP_DAYS`] and those superseded by a newer value of the same figure.
pub fn merge(pending: &mut Vec<RuleChange>, new: Vec<RuleChange>, today: NaiveDate) {
    for n in new {
        pending.retain(|p| p.key != n.key);
        pending.push(n);
    }
    pending.retain(|p| (today - p.detected).num_days() <= KEEP_DAYS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::feed::{FORMAT, Feed, PassYear, RateFrom, clear, install};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn first_run_records_without_notifying() {
        clear();
        let now = snapshot(d(2026, 12, 12));
        assert!(now.contains_key("livret_a"));
        assert!(now.contains_key("income_tax:2026"));
        assert!(detect(&Snapshot::new(), &now, d(2026, 12, 12)).is_empty());
        assert!(detect(&now, &now, d(2026, 12, 12)).is_empty());
    }

    #[test]
    fn new_rates_and_figures_are_described() {
        clear();
        let today = d(2027, 12, 20);
        let seen = snapshot(today);
        let mut voted = income_tax(2027);
        voted.source_year = 2027;
        voted.status = Status::Official;
        install(Feed {
            format: FORMAT,
            updated: None,
            income_tax: vec![voted],
            pass: vec![PassYear {
                year: 2028,
                cents: 49_800_00,
                status: Status::Official,
            }],
            livret_a: vec![RateFrom {
                from: "2028-02".into(),
                rate: 0.015,
            }],
            lep: vec![],
            ..Default::default()
        })
        .unwrap();
        let now = snapshot(today);
        let changes = detect(&seen, &now, today);
        let titles: Vec<&str> = changes.iter().map(|c| c.title.as_str()).collect();
        assert!(
            titles.contains(&"Le taux du Livret A et du LDDS passera à 1,5 % le 1er février 2028 (avant : 1,7 %)"),
            "{titles:?}"
        );
        assert!(
            titles
                .iter()
                .any(|t| t.starts_with("Barème de l'impôt sur les revenus 2027 définitif"))
        );
        assert!(
            titles
                .iter()
                .any(|t| t.contains("Sécurité sociale 2028 fixé : 49\u{202f}800 €"))
        );
        let lep = changes.iter().find(|c| c.key == "livret_a").unwrap();
        assert_eq!(lep.id(), "rules:livret_a:2028-02:0.0150");
        clear();
    }

    #[test]
    fn pending_changes_expire_and_are_superseded() {
        let change = |key: &str, value: &str, detected| RuleChange {
            key: key.into(),
            value: value.into(),
            title: String::new(),
            why: String::new(),
            applies_on: None,
            detected,
            view: "budget".into(),
            tab: None,
        };
        let mut pending = vec![
            change("lep", "a", d(2026, 1, 1)),
            change("livret_a", "a", d(2026, 12, 1)),
        ];
        merge(
            &mut pending,
            vec![change("livret_a", "b", d(2026, 12, 12))],
            d(2026, 12, 12),
        );
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].value, "b");
    }
}
