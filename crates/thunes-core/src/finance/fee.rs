//! Annual fees of an account: **a single estimate**, shared by every screen
//! (My accounts, account page, "What's missing", projections).
//!
//! Priority order:
//! 1. the fees entered by the user;
//! 2. the institution's "all-in" price (managed portfolios: Yomoni…),
//!    which already includes the funds' fees;
//! 3. the average fees of the holdings (ongoing charges of the funds weighted
//!    by their value; a directly held stock costs nothing each year), when
//!    all funds have known fees;
//! 4. the institution's usual price for this account type;
//! 5. the market average for this account type.
//!
//! Institution prices live here and nowhere else: the UI asks the engine
//! for them (`typical`, `estimate`).

use serde::Serialize;

use crate::model::AccountKind;

/// Where the chosen rate comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FeeSource {
    /// Entered by the user.
    #[serde(rename = "saisi")]
    Entered,
    /// Average ongoing charges of the account's holdings (funds and stocks).
    #[serde(rename = "lignes")]
    Holdings,
    /// Institution's usual price.
    #[serde(rename = "etablissement")]
    Institution,
    /// Market average for this account type.
    #[serde(rename = "defaut")]
    Market,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeeEstimate {
    /// Fraction per year: 0.0075 = 0.75 %.
    pub rate: f64,
    pub source: FeeSource,
    /// Short phrase saying where the figure comes from ("frais habituels chez BoursoBank").
    pub label: String,
    /// Longer explanation ("?" help), when the institution has one.
    pub note: Option<String>,
}

impl FeeEstimate {
    /// The rate was not entered by the user.
    pub fn estimated(&self) -> bool {
        self.source != FeeSource::Entered
    }
}

/// An institution's price for an account type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tariff {
    pub rate: f64,
    pub note: &'static str,
    /// The price already includes the funds' fees (managed portfolio).
    pub all_in: bool,
}

struct Institution {
    name: &'static str,
    aliases: &'static [&'static str],
    tariffs: &'static [(AccountKind, Tariff)],
}

const BOURSO_MARKET: &str = "Pas de droits de garde chez BoursoBank, mais les fonds et ETF que tu détiens ont leurs propres frais (souvent 0,1 à 0,4 %/an) : 0,2 % est une estimation prudente. Mets 0 si tu ne détiens que des actions en direct.";
const YOMONI: &str = "Yomoni annonce environ 1,6 %/an tout compris (gestion + assureur + ETF).";

const fn t(rate: f64, note: &'static str) -> Tariff {
    Tariff {
        rate,
        note,
        all_in: false,
    }
}
const fn all_in(rate: f64, note: &'static str) -> Tariff {
    Tariff {
        rate,
        note,
        all_in: true,
    }
}

/// Orders of magnitude as of late 2026, to be confirmed on the annual fee statement.
const INSTITUTIONS: &[Institution] = &[
    Institution {
        name: "BoursoBank",
        aliases: &["boursorama", "bourso", "boursobank", "boursorama banque"],
        tariffs: &[
            (AccountKind::Pea, t(0.002, BOURSO_MARKET)),
            (AccountKind::Cto, t(0.002, BOURSO_MARKET)),
            (
                AccountKind::PeaPme,
                t(
                    0.0,
                    "Pas de droits de garde chez BoursoBank : seuls les frais de courtage à chaque ordre.",
                ),
            ),
            (
                AccountKind::LifeInsurance,
                t(
                    0.0075,
                    "Bourso Vie : environ 0,75 %/an de frais de gestion (fonds euros et unités de compte), plus les frais propres à chaque unité de compte (0,1 à 0,4 % pour un ETF, 1 à 2 % pour un fonds actif).",
                ),
            ),
            (
                AccountKind::Per,
                t(
                    0.005,
                    "PER BoursoBank : environ 0,5 %/an de frais de gestion, plus les frais des supports.",
                ),
            ),
        ],
    },
    Institution {
        name: "Yomoni",
        aliases: &["yomoni"],
        tariffs: &[
            (AccountKind::LifeInsurance, all_in(0.016, YOMONI)),
            (AccountKind::Per, all_in(0.016, YOMONI)),
            (
                AccountKind::Pea,
                all_in(
                    0.016,
                    "Yomoni annonce environ 1,6 %/an tout compris (gestion + ETF).",
                ),
            ),
        ],
    },
];

fn norm(s: &str) -> String {
    crate::import::text::normalize(s)
}

fn institution(name: &str) -> Option<&'static Institution> {
    let n = norm(name);
    if n.is_empty() {
        return None;
    }
    INSTITUTIONS
        .iter()
        .find(|i| norm(i.name) == n || i.aliases.iter().any(|a| *a == n))
}

/// An institution's usual price for this account type, if known.
pub fn typical(institution_name: &str, kind: AccountKind) -> Option<(&'static str, Tariff)> {
    let i = institution(institution_name)?;
    i.tariffs
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, t)| (i.name, *t))
}

/// Market average when nothing else is known.
pub fn default_fee(kind: AccountKind) -> f64 {
    match kind {
        // Management fees on unit-linked funds ~0.5 to 1 % + the funds' fees.
        AccountKind::LifeInsurance => 0.0075,
        AccountKind::Per => 0.008,
        // Online broker without custody fees, invested in ETFs (ongoing charges 0.2 to 0.4 %).
        AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto => 0.003,
        // Employee savings funds: average ongoing charges of FCPEs.
        AccountKind::EmployeeSavings => 0.006,
        _ => 0.0,
    }
}

fn pct(rate: f64) -> String {
    let s = format!("{:.2}", rate * 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", s.replace('.', ","))
}

/// The single estimate. `entered`: fees entered by the user; `lines`: average
/// fees of the account's holdings (see `Store::line_fees`).
pub fn estimate(
    kind: AccountKind,
    institution_name: &str,
    entered: Option<f64>,
    lines: Option<f64>,
) -> FeeEstimate {
    if let Some(rate) = entered {
        return FeeEstimate {
            rate,
            source: FeeSource::Entered,
            label: "frais saisis".into(),
            note: None,
        };
    }
    let tariff = typical(institution_name, kind);
    let from_tariff = |(name, t): (&str, Tariff)| FeeEstimate {
        rate: t.rate,
        source: FeeSource::Institution,
        label: format!("frais habituels chez {name}"),
        note: Some(t.note.to_string()),
    };
    if let Some(found) = tariff.filter(|(_, t)| t.all_in) {
        return from_tariff(found);
    }
    if let Some(rate) = lines {
        return FeeEstimate {
            rate,
            source: FeeSource::Holdings,
            label: "frais moyens des fonds de ce compte".into(),
            note: Some(format!(
                "Moyenne des frais courants de tes fonds et ETF, pondérée par leur valeur ({}). Une action détenue en direct ne coûte rien chaque année. Ajoute les droits de garde de ta banque s'il y en a.",
                pct(rate)
            )),
        };
    }
    if let Some(found) = tariff {
        return from_tariff(found);
    }
    FeeEstimate {
        rate: default_fee(kind),
        source: FeeSource::Market,
        label: "moyenne du marché".into(),
        note: None,
    }
}

/// Estimate for a vault account, from the profile (entered fees) and the
/// average fees of its holdings.
pub fn for_account(
    account: &crate::model::Account,
    profile: &super::profile::FinanceProfile,
    line_fees: &std::collections::BTreeMap<i64, f64>,
) -> FeeEstimate {
    let entered = profile.accounts.get(&account.id).and_then(|m| m.annual_fee);
    estimate(
        account.kind,
        &account.institution,
        entered,
        line_fees.get(&account.id).copied(),
    )
}

/// What fees cost over time on an account, in euros: the same money left to grow
/// with and without the fees (fees lower the return, as in the projections).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeeCost {
    pub value_cents: crate::model::Cents,
    /// Annual fees used (fraction).
    pub rate: f64,
    /// Return before fees: the projections' default assumption for this account type.
    pub gross_return: f64,
    /// Year 0 (today) to `years`.
    pub points: Vec<FeeCostPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FeeCostPoint {
    pub year: u32,
    pub with_fees_cents: crate::model::Cents,
    pub without_fees_cents: crate::model::Cents,
}

impl FeeCost {
    /// What the fees have cost by that year, lost gains included.
    pub fn cost_at(&self, year: u32) -> crate::model::Cents {
        self.points
            .iter()
            .find(|p| p.year == year)
            .map(|p| p.without_fees_cents - p.with_fees_cents)
            .unwrap_or(0)
    }
}

/// Cost of `rate` fees on `value_cents` left invested for `years` years with no
/// new deposit, at the projections' default return for `kind`.
pub fn cost_over_time(
    kind: AccountKind,
    value_cents: crate::model::Cents,
    rate: f64,
    years: u32,
) -> FeeCost {
    let gross = crate::projection::default_assumption(kind).annual_return;
    let value = value_cents.max(0) as f64;
    let net = (gross - rate).max(-0.99);
    let points = (0..=years)
        .map(|y| FeeCostPoint {
            year: y,
            with_fees_cents: (value * (1.0 + net).powi(y as i32)).round() as crate::model::Cents,
            without_fees_cents: (value * (1.0 + gross).powi(y as i32)).round()
                as crate::model::Cents,
        })
        .collect();
    FeeCost {
        value_cents: value_cents.max(0),
        rate,
        gross_return: gross,
        points,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_order() {
        // Entered first.
        let e = estimate(AccountKind::Pea, "BoursoBank", Some(0.001), Some(0.0018));
        assert_eq!((e.rate, e.source), (0.001, FeeSource::Entered));
        // Then the holdings, before the institution's price.
        let e = estimate(AccountKind::Pea, "Boursorama", None, Some(0.0018));
        assert_eq!((e.rate, e.source), (0.0018, FeeSource::Holdings));
        // Then the institution.
        let e = estimate(AccountKind::Pea, "boursobank", None, None);
        assert_eq!((e.rate, e.source), (0.002, FeeSource::Institution));
        assert_eq!(e.label, "frais habituels chez BoursoBank");
        // Then the market average.
        let e = estimate(AccountKind::Pea, "Fortuneo", None, None);
        assert_eq!((e.rate, e.source), (0.003, FeeSource::Market));
    }

    #[test]
    fn all_in_price_takes_precedence_over_holdings() {
        // Yomoni charges management on top of the ETFs: the holdings alone would underestimate.
        let e = estimate(AccountKind::Pea, "Yomoni", None, Some(0.002));
        assert_eq!((e.rate, e.source), (0.016, FeeSource::Institution));
    }

    #[test]
    fn readable_percentage() {
        assert_eq!(pct(0.0018), "0,18 %");
        assert_eq!(pct(0.002), "0,2 %");
        assert_eq!(pct(0.0075), "0,75 %");
    }

    #[test]
    fn fees_cost_grows_with_time() {
        // 10,000 € on a PEA at 7 % before fees, 0.5 % of fees a year.
        let c = cost_over_time(AccountKind::Pea, 10_000_00, 0.005, 30);
        assert_eq!(c.points.len(), 31);
        assert_eq!(c.cost_at(0), 0);
        // 10,000 × (1.07^10 − 1.065^10) ≈ 900 €.
        assert!(
            (895_00..905_00).contains(&c.cost_at(10)),
            "{}",
            c.cost_at(10)
        );
        assert!(c.cost_at(20) > 2 * c.cost_at(10));
        assert!(c.cost_at(30) > c.cost_at(20));
        // No fees, no cost.
        assert_eq!(
            cost_over_time(AccountKind::Pea, 10_000_00, 0.0, 30).cost_at(30),
            0
        );
    }
}
