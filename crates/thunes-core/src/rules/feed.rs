//! Official-rates feed: figures published after the app was built.
//!
//! The regulated rates (Livret A, LEP), the PASS and the income-tax scale change
//! once or twice a year, sometimes between two releases of Thunes. The
//! repository publishes them in `docs/rules.json` (kept up to date by hand and
//! checked every week against the official websites by the `official-rates`
//! workflow). The app downloads that file over HTTPS from the repository,
//! validates every figure ([`Feed::validate`]) and installs it here; the
//! functions of [`crate::rules`] and the livret rate tables then use it.
//!
//! A feed can only add what the built-in tables don't have: a new year, a
//! newer rate, or the voted figures of a year still marked as a bill. It
//! never replaces an official built-in figure.

#[cfg(not(test))]
use std::sync::RwLock;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::{IncomeTax, Status};
use crate::model::Cents;

/// Where the app downloads the feed.
pub const URL: &str = "https://raw.githubusercontent.com/rmonteil/thunes/main/docs/rules.json";

/// Feed format understood by this version.
pub const FORMAT: u32 = 1;

/// A rate and the month it applies from ("YYYY-MM").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateFrom {
    pub from: String,
    pub rate: f64,
}

impl RateFrom {
    pub fn month(&self) -> Option<(i32, u32)> {
        let (y, m) = self.from.split_once('-')?;
        let (y, m) = (y.parse().ok()?, m.parse().ok()?);
        (1..=12).contains(&m).then_some((y, m))
    }
}

/// PASS of a year.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassYear {
    pub year: i32,
    pub cents: Cents,
    pub status: Status,
}

/// Average consumer price increase of a year (Insee).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InflationYear {
    pub year: i32,
    pub rate: f64,
}

/// Usual mortgage rates on a month ("YYYY-MM"), for the borrowing capacity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MortgageRates {
    pub as_of: String,
    pub rate_20y: f64,
    pub rate_25y: f64,
}

/// The published file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Feed {
    pub format: u32,
    /// Day the file was last reviewed.
    pub updated: Option<NaiveDate>,
    #[serde(default)]
    pub income_tax: Vec<IncomeTax>,
    #[serde(default)]
    pub pass: Vec<PassYear>,
    #[serde(default)]
    pub livret_a: Vec<RateFrom>,
    #[serde(default)]
    pub lep: Vec<RateFrom>,
    #[serde(default)]
    pub inflation: Vec<InflationYear>,
    #[serde(default)]
    pub mortgage_rates: Option<MortgageRates>,
    /// PEL rates by opening month.
    #[serde(default)]
    pub pel: Vec<RateFrom>,
}

impl Feed {
    /// Rejects any figure out of range: a corrupted or tampered file must not
    /// change a computation.
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("format {} inconnu", self.format));
        }
        for t in &self.income_tax {
            if !(2023..=2100).contains(&t.income_year) || t.source_year != t.income_year {
                return Err(format!("année de barème invalide : {}", t.income_year));
            }
            if t.status == Status::Carried {
                return Err("un barème publié ne peut pas être « repris »".into());
            }
            let rates = [0.0, 0.11, 0.30, 0.41, 0.45];
            for (i, (upper, rate)) in t.brackets.iter().enumerate() {
                if *upper <= 0 || !(0.0..=0.6).contains(rate) {
                    return Err(format!("tranche invalide ({})", t.income_year));
                }
                if i > 0 && *upper <= t.brackets[i - 1].0 {
                    return Err(format!("tranches non croissantes ({})", t.income_year));
                }
                if (rate - rates[i]).abs() > 0.15 {
                    return Err(format!("taux de tranche inattendu ({})", t.income_year));
                }
            }
            let amounts = [
                t.pro_allowance_floor_cents,
                t.pro_allowance_cap_cents,
                t.pension_allowance_floor_cents,
                t.pension_allowance_cap_cents,
                t.qf_half_part_cap_cents,
                t.qf_single_parent_cap_cents,
                t.decote_single_cents,
                t.decote_couple_cents,
                t.adult_child_cents,
                t.adult_child_lodging_cents,
            ];
            if amounts.iter().any(|a| !(1_00..=100_000_00).contains(a))
                || !(0.0..=1.0).contains(&t.decote_rate)
            {
                return Err(format!("montant invalide ({})", t.income_year));
            }
            // Each figure within 15 % of the built-in figures of the previous year.
            let prev = super::income_tax(t.income_year - 1);
            let near = |a: Cents, b: Cents| (a as f64 - b as f64).abs() <= b as f64 * 0.15;
            if !near(t.brackets[0].0, prev.brackets[0].0)
                || !near(t.qf_half_part_cap_cents, prev.qf_half_part_cap_cents)
                || !near(t.decote_single_cents, prev.decote_single_cents)
            {
                return Err(format!(
                    "barème {} trop éloigné du précédent",
                    t.income_year
                ));
            }
        }
        for p in &self.pass {
            let prev = super::pass(p.year - 1) as f64;
            if !(2000..=2100).contains(&p.year)
                || p.status == Status::Carried
                || (p.cents as f64 - prev).abs() > prev * 0.15
            {
                return Err(format!("PASS {} invalide", p.year));
            }
        }
        for r in self.livret_a.iter().chain(&self.lep).chain(&self.pel) {
            if r.month().is_none_or(|(y, _)| y < 2000) || !(0.0..=0.10).contains(&r.rate) {
                return Err(format!("taux de livret invalide ({})", r.from));
            }
        }
        for i in &self.inflation {
            if !(2000..=2100).contains(&i.year) || !(-0.05..=0.20).contains(&i.rate) {
                return Err(format!("inflation {} invalide", i.year));
            }
        }
        if let Some(m) = &self.mortgage_rates {
            let month = RateFrom {
                from: m.as_of.clone(),
                rate: 0.0,
            };
            if month.month().is_none_or(|(y, _)| y < 2000)
                || [m.rate_20y, m.rate_25y]
                    .iter()
                    .any(|r| !(0.001..=0.15).contains(r))
            {
                return Err("taux de crédit immobilier invalides".into());
            }
        }
        Ok(())
    }
}

// One feed for the whole app; in tests, one per thread so that tests
// installing a feed don't change the figures seen by the others.
#[cfg(not(test))]
static INSTALLED: RwLock<Option<Feed>> = RwLock::new(None);
#[cfg(test)]
thread_local! {
    static INSTALLED: std::cell::RefCell<Option<Feed>> = const { std::cell::RefCell::new(None) };
}

fn set(feed: Option<Feed>) {
    #[cfg(not(test))]
    {
        *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = feed;
    }
    #[cfg(test)]
    INSTALLED.with(|i| *i.borrow_mut() = feed);
}

fn with<T>(f: impl FnOnce(&Feed) -> T) -> Option<T> {
    #[cfg(not(test))]
    {
        INSTALLED
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(f)
    }
    #[cfg(test)]
    {
        INSTALLED.with(|i| i.borrow().as_ref().map(f))
    }
}

/// Installs a validated feed for every later computation.
pub fn install(feed: Feed) -> Result<(), String> {
    feed.validate()?;
    set(Some(feed));
    Ok(())
}

/// Removes the installed feed.
pub fn clear() {
    set(None);
}

/// The installed feed, if any.
pub fn installed() -> Option<Feed> {
    with(Clone::clone)
}

pub(super) fn income_tax() -> Vec<IncomeTax> {
    let mut v = with(|f| f.income_tax.clone()).unwrap_or_default();
    v.sort_by_key(|t| t.income_year);
    v
}

pub(super) fn pass(year: i32) -> Option<(Cents, Status)> {
    with(|f| {
        f.pass
            .iter()
            .find(|p| p.year == year)
            .map(|p| (p.cents, p.status))
    })
    .flatten()
}

pub(super) fn latest_pass() -> Option<(i32, Cents)> {
    with(|f| f.pass.iter().map(|p| (p.year, p.cents)).max()).flatten()
}

/// Inflation of a year published after the release.
pub fn inflation(year: i32) -> Option<f64> {
    with(|f| f.inflation.iter().find(|i| i.year == year).map(|i| i.rate)).flatten()
}

pub(super) fn mortgage_rates() -> Option<MortgageRates> {
    with(|f| f.mortgage_rates.clone()).flatten()
}

/// Regulated rate tables completed by the feed: the feed's entries after the
/// last built-in month are appended (an entry for a month the table already
/// has is ignored).
pub fn extend_rates(
    built_in: &'static [((i32, u32), f64)],
    which: Regulated,
) -> std::borrow::Cow<'static, [((i32, u32), f64)]> {
    if installed_is_empty() {
        return std::borrow::Cow::Borrowed(built_in);
    }
    let mut v = built_in.to_vec();
    let last = v.last().map(|(m, _)| *m).unwrap_or((0, 0));
    let extra = with(|f| match which {
        Regulated::LivretA => f.livret_a.clone(),
        Regulated::Lep => f.lep.clone(),
        Regulated::Pel => f.pel.clone(),
    })
    .unwrap_or_default();
    let mut extra: Vec<((i32, u32), f64)> = extra
        .iter()
        .filter_map(|r| r.month().map(|m| (m, r.rate)))
        .filter(|(m, _)| *m > last)
        .collect();
    extra.sort_by_key(|(m, _)| *m);
    v.extend(extra);
    std::borrow::Cow::Owned(v)
}

fn installed_is_empty() -> bool {
    with(|f| f.livret_a.is_empty() && f.lep.is_empty() && f.pel.is_empty()).unwrap_or(true)
}

/// The regulated rates the feed can complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regulated {
    LivretA,
    Lep,
    Pel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn published() -> Feed {
        serde_json::from_str(include_str!("../../../../docs/rules.json")).expect("docs/rules.json")
    }

    #[test]
    fn published_feed_is_valid_and_agrees_with_the_built_in_tables() {
        clear();
        let f = published();
        f.validate().unwrap();
        // An official built-in year must be the same in the feed.
        for t in &f.income_tax {
            let built_in = super::super::income_tax(t.income_year);
            if built_in.status == Status::Official {
                assert_eq!(&built_in, t, "barème {}", t.income_year);
            }
        }
        for p in &f.pass {
            let (cents, status) = super::super::pass_with_status(p.year);
            if status == Status::Official {
                assert_eq!(cents, p.cents, "PASS {}", p.year);
            }
        }
    }

    #[test]
    fn feed_adds_years_and_rates_but_never_replaces_official_figures() {
        clear();
        let mut voted = super::super::income_tax(2026);
        voted.status = Status::Official;
        let mut next = voted;
        next.income_year = 2027;
        next.source_year = 2027;
        next.brackets[0].0 = 12_000_00;
        let mut wrong_2025 = super::super::income_tax(2025);
        wrong_2025.brackets[0].0 = 11_000_00;
        install(Feed {
            format: FORMAT,
            updated: None,
            income_tax: vec![wrong_2025, voted, next],
            pass: vec![PassYear {
                year: 2028,
                cents: 50_000_00,
                status: Status::Bill,
            }],
            livret_a: vec![
                RateFrom {
                    from: "2026-08".into(),
                    rate: 0.05,
                },
                RateFrom {
                    from: "2027-02".into(),
                    rate: 0.015,
                },
            ],
            lep: vec![],
            inflation: vec![InflationYear {
                year: 2026,
                rate: 0.011,
            }],
            mortgage_rates: Some(MortgageRates {
                as_of: "2027-02".into(),
                rate_20y: 0.036,
                rate_25y: 0.0365,
            }),
            pel: vec![RateFrom {
                from: "2028-01".into(),
                rate: 0.0225,
            }],
        })
        .unwrap();
        assert_eq!(inflation(2026), Some(0.011));
        assert_eq!(super::super::mortgage_rates().as_of, "2027-02");
        assert_eq!(super::super::income_tax(2025).brackets[0].0, 11_600_00);
        assert_eq!(super::super::income_tax(2026).status, Status::Official);
        assert_eq!(super::super::income_tax(2027).brackets[0].0, 12_000_00);
        assert_eq!(super::super::income_tax(2027).status, Status::Official);
        assert_eq!(super::super::pass(2028), 50_000_00);
        let d = |y, m| NaiveDate::from_ymd_opt(y, m, 15).unwrap();
        let rate = crate::securities::perf::livret_a_rate;
        assert_eq!(rate(d(2026, 9)), 0.017);
        assert_eq!(rate(d(2027, 3)), 0.015);
        let pel = crate::passive::rates::pel_rate;
        assert_eq!(pel(d(2028, 1)), Some(0.0225));
        assert_eq!(pel(d(2027, 1)), Some(0.025));
        clear();
        assert_eq!(rate(d(2027, 3)), 0.017);
        assert_eq!(super::super::income_tax(2026).status, Status::Bill);
    }

    #[test]
    fn invalid_feeds_are_refused() {
        let mut f = Feed {
            format: FORMAT,
            ..Default::default()
        };
        f.livret_a.push(RateFrom {
            from: "2027-02".into(),
            rate: 0.5,
        });
        assert!(f.validate().is_err());
        let mut f = Feed {
            format: FORMAT,
            ..Default::default()
        };
        let mut t = super::super::income_tax(2025);
        t.income_year = 2026;
        t.source_year = 2026;
        t.brackets[1].0 = 1_00;
        f.income_tax.push(t);
        assert!(f.validate().is_err());
        assert!(
            Feed {
                format: 99,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
}
