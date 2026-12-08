//! Foreign-currency accounts: conversion to euros with the ECB reference rates.
//!
//! Single rule: a foreign-currency account keeps its amounts in its own currency
//! (values, contributions, transactions: what the bank and the statements say).
//! All household computations (net worth, budget, projections…) receive them
//! converted to euros by the store (`Store::all_valuations`,
//! `Store::operations_since`, `Store::all_operation_rows`):
//! - a dated amount is converted at the ECB rate of its date (last rate published
//!   on that date: no rates on weekends or TARGET holidays);
//! - an account's last known value is converted at the last published rate,
//!   so that today's net worth follows the currency's exchange rate.
//!
//! Source: <https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html>
//! (rates published around 4 pm Frankfurt time, "for information purposes only").

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use serde::Serialize;

use crate::model::{Account, AccountKind, Cents};

/// Official ECB reference rates page (cited in the help texts).
pub const SOURCE_URL: &str = "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html";

/// Currencies published by the ECB (29 as of 06/12/2026, list read from
/// <https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml>): code, name, symbol.
pub const CURRENCIES: &[(&str, &str, &str)] = &[
    ("USD", "dollar américain", "$"),
    ("GBP", "livre sterling", "£"),
    ("CHF", "franc suisse", "CHF"),
    ("CAD", "dollar canadien", "CA$"),
    ("JPY", "yen japonais", "¥"),
    ("AUD", "dollar australien", "A$"),
    ("NZD", "dollar néo-zélandais", "NZ$"),
    ("SEK", "couronne suédoise", "kr SE"),
    ("NOK", "couronne norvégienne", "kr NO"),
    ("DKK", "couronne danoise", "kr DK"),
    ("ISK", "couronne islandaise", "kr IS"),
    ("PLN", "zloty polonais", "zł"),
    ("CZK", "couronne tchèque", "Kč"),
    ("HUF", "forint hongrois", "Ft"),
    ("RON", "leu roumain", "lei"),
    ("TRY", "livre turque", "₺"),
    ("CNY", "yuan chinois", "CN¥"),
    ("HKD", "dollar de Hong Kong", "HK$"),
    ("SGD", "dollar de Singapour", "S$"),
    ("KRW", "won sud-coréen", "₩"),
    ("INR", "roupie indienne", "₹"),
    ("IDR", "roupie indonésienne", "Rp"),
    ("MYR", "ringgit malaisien", "RM"),
    ("PHP", "peso philippin", "₱"),
    ("THB", "baht thaïlandais", "฿"),
    ("ILS", "shekel israélien", "₪"),
    ("BRL", "réal brésilien", "R$"),
    ("MXN", "peso mexicain", "MX$"),
    ("ZAR", "rand sud-africain", "R"),
];

pub fn is_known(code: &str) -> bool {
    code == "EUR" || CURRENCIES.iter().any(|(c, _, _)| *c == code)
}

pub fn is_foreign(code: &str) -> bool {
    !code.is_empty() && code != "EUR"
}

/// Account types that can be held in a currency other than the euro:
/// current or savings account abroad (Wise, Revolut, Swiss bank…),
/// securities account at a foreign broker, other investment. Regulated
/// savings accounts (livrets), PEA, life insurance, PER, loans and properties stay in euros;
/// crypto has its own tracking in euros.
pub fn allows_currency(kind: AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::CurrentAccount
            | AccountKind::OtherSavingsAccount
            | AccountKind::Cto
            | AccountKind::Other
    )
}

/// ECB rates: currency units per €1, by currency and by day.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FxTable {
    pub rates: BTreeMap<String, BTreeMap<NaiveDate, f64>>,
}

impl FxTable {
    pub fn insert(&mut self, currency: &str, date: NaiveDate, rate: f64) {
        if rate > 0.0 && rate.is_finite() {
            self.rates
                .entry(currency.to_owned())
                .or_default()
                .insert(date, rate);
        }
    }

    /// Rate applicable on a date: the last one published on or before that day,
    /// otherwise (date earlier than all known rates) the first known one.
    pub fn rate(&self, currency: &str, date: NaiveDate) -> Option<(NaiveDate, f64)> {
        if !is_foreign(currency) {
            return Some((date, 1.0));
        }
        let s = self.rates.get(currency)?;
        s.range(..=date)
            .next_back()
            .or_else(|| s.iter().next())
            .map(|(d, r)| (*d, *r))
    }

    /// Last known rate.
    pub fn latest(&self, currency: &str) -> Option<(NaiveDate, f64)> {
        self.rates
            .get(currency)?
            .iter()
            .next_back()
            .map(|(d, r)| (*d, *r))
    }

    /// Foreign-currency amount → euro cents, at the date's rate.
    pub fn to_eur(&self, cents: Cents, currency: &str, date: NaiveDate) -> Option<Cents> {
        self.rate(currency, date)
            .map(|(_, r)| (cents as f64 / r).round() as Cents)
    }

    /// Euro cents → foreign-currency amount, at the date's rate.
    pub fn from_eur(&self, eur_cents: Cents, currency: &str, date: NaiveDate) -> Option<Cents> {
        self.rate(currency, date)
            .map(|(_, r)| (eur_cents as f64 * r).round() as Cents)
    }

    /// Euros per 1 currency unit on a date.
    pub fn eur_per_unit(&self, currency: &str, date: NaiveDate) -> Option<f64> {
        self.rate(currency, date).map(|(_, r)| 1.0 / r)
    }
}

/// Exchange-rate effect over a period: what the change in the currency's rate
/// gained or lost in euros, for an unchanged amount in the currency.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FxEffect {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Gain (+) or loss (−) in euro cents due to the exchange rate.
    pub cents: Cents,
    /// Rate (units per €1) at the start and at the end.
    pub rate_from: f64,
    pub rate_to: f64,
    /// Change of the currency against the euro (+: the currency appreciated).
    pub currency_change: f64,
}

/// Exchange-rate effect between `from` and `to` of a foreign-currency holding described by its
/// successive values (`points`, amounts in the currency, in any order).
/// At each new rate, the amount held the day before (last known value)
/// gains or loses the change: effect = Σ amount held × (change in euros per 1 unit).
pub fn effect(
    points: &[(NaiveDate, Cents)],
    fx: &FxTable,
    currency: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Option<FxEffect> {
    if !is_foreign(currency) || from >= to {
        return None;
    }
    let mut pts: Vec<(NaiveDate, Cents)> = points.to_vec();
    pts.sort_by_key(|p| p.0);
    let first_point = pts.first()?.0;
    let from = from.max(first_point);
    if from >= to {
        return None;
    }
    let series = fx.rates.get(currency)?;
    let (_, rate_from) = fx.rate(currency, from)?;
    let (_, rate_to) = fx.rate(currency, to)?;
    let held = |d: NaiveDate| {
        pts.iter()
            .take_while(|p| p.0 <= d)
            .last()
            .map_or(0, |p| p.1)
    };
    let mut total = 0.0;
    let mut prev_e = 1.0 / rate_from;
    for (d, r) in series.range((from + Days::new(1))..=to) {
        let e = 1.0 / r;
        // Amount held just before the new rate was published.
        total += held(*d - Days::new(1)) as f64 * (e - prev_e);
        prev_e = e;
    }
    Some(FxEffect {
        from,
        to,
        cents: total.round() as Cents,
        rate_from,
        rate_to,
        currency_change: rate_from / rate_to - 1.0,
    })
}

/// A foreign-currency account, for the account page and the net worth summary.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ForeignAccount {
    pub account_id: i64,
    pub name: String,
    pub currency: String,
    /// Last known value, in the currency, and its date.
    pub native_cents: Option<Cents>,
    pub value_date: Option<NaiveDate>,
    /// Same value at the last known ECB rate (None: no rate).
    pub eur_cents: Option<Cents>,
    /// Exchange-rate effect over the last 12 months (or since the first value).
    pub effect_12m: Option<FxEffect>,
}

/// Exposure to a currency: total of all accounts held in that currency.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CurrencyExposure {
    pub currency: String,
    pub name: String,
    pub native_cents: Cents,
    pub eur_cents: Option<Cents>,
    pub effect_12m_cents: Option<Cents>,
    /// Last rate (units per €1) and its date.
    pub rate: Option<f64>,
    pub rate_date: Option<NaiveDate>,
    /// Change of the currency against the euro over 12 months.
    pub change_12m: Option<f64>,
    pub accounts: Vec<ForeignAccount>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct FxSummary {
    pub exposures: Vec<CurrencyExposure>,
    /// Currencies with no rate at all: their accounts count as €0 in net worth.
    pub missing_rates: Vec<String>,
    /// Date of the last recorded rate, across all currencies.
    pub latest_rate_date: Option<NaiveDate>,
    pub source_url: &'static str,
}

pub fn name(code: &str) -> &'static str {
    if code == "EUR" {
        return "euro";
    }
    CURRENCIES
        .iter()
        .find(|(c, _, _)| *c == code)
        .map_or("devise", |(_, n, _)| n)
}

/// Summary of foreign-currency accounts. `native`: each account's values in its currency (date, amount).
pub fn summarize(
    accounts: &[Account],
    native: &BTreeMap<i64, Vec<(NaiveDate, Cents)>>,
    fx: &FxTable,
    today: NaiveDate,
) -> FxSummary {
    let mut by_cur: BTreeMap<String, Vec<ForeignAccount>> = BTreeMap::new();
    for a in accounts
        .iter()
        .filter(|a| !a.archived && is_foreign(&a.currency))
    {
        let pts = native.get(&a.id).cloned().unwrap_or_default();
        let last = pts.iter().max_by_key(|p| p.0).copied();
        let year_ago = today.checked_sub_days(Days::new(365)).unwrap_or(today);
        by_cur
            .entry(a.currency.clone())
            .or_default()
            .push(ForeignAccount {
                account_id: a.id,
                name: a.name.clone(),
                currency: a.currency.clone(),
                native_cents: last.map(|p| p.1),
                value_date: last.map(|p| p.0),
                eur_cents: last.and_then(|p| {
                    fx.latest(&a.currency)
                        .map(|(_, r)| (p.1 as f64 / r).round() as Cents)
                }),
                effect_12m: effect(&pts, fx, &a.currency, year_ago, today),
            });
    }
    let mut missing = vec![];
    let exposures = by_cur
        .into_iter()
        .map(|(cur, accounts)| {
            let latest = fx.latest(&cur);
            if latest.is_none() {
                missing.push(cur.clone());
            }
            let year_ago = today.checked_sub_days(Days::new(365)).unwrap_or(today);
            let change =
                latest.and_then(|(_, r)| fx.rate(&cur, year_ago).map(|(_, r0)| r0 / r - 1.0));
            let effects: Vec<Cents> = accounts
                .iter()
                .filter_map(|a| a.effect_12m.as_ref().map(|e| e.cents))
                .collect();
            CurrencyExposure {
                name: name(&cur).to_owned(),
                native_cents: accounts.iter().filter_map(|a| a.native_cents).sum(),
                eur_cents: latest.map(|_| accounts.iter().filter_map(|a| a.eur_cents).sum()),
                effect_12m_cents: (!effects.is_empty()).then(|| effects.iter().sum()),
                rate: latest.map(|l| l.1),
                rate_date: latest.map(|l| l.0),
                change_12m: change,
                currency: cur,
                accounts,
            }
        })
        .collect();
    FxSummary {
        exposures,
        missing_rates: missing,
        latest_rate_date: fx
            .rates
            .values()
            .filter_map(|s| s.keys().next_back().copied())
            .max(),
        source_url: SOURCE_URL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn table() -> FxTable {
        let mut t = FxTable::default();
        // Real ECB rates (USD per €1).
        t.insert("USD", d("2026-12-03"), 1.0957);
        t.insert("USD", d("2026-12-04"), 1.0801);
        t
    }

    #[test]
    fn converts_with_the_last_published_rate() {
        let t = table();
        // Saturday: Friday's rate.
        assert_eq!(
            t.rate("USD", d("2026-12-05")),
            Some((d("2026-12-04"), 1.0801))
        );
        assert_eq!(t.to_eur(1_080_10, "USD", d("2026-12-05")), Some(1_000_00));
        // Before the first rate: the first known one.
        assert_eq!(t.rate("USD", d("2020-01-01")).unwrap().1, 1.0957);
        assert_eq!(t.to_eur(500, "EUR", d("2020-01-01")), Some(500));
        assert_eq!(t.to_eur(500, "GBP", d("2020-01-01")), None);
        assert_eq!(t.from_eur(1_000_00, "USD", d("2026-12-04")), Some(1_080_10));
    }

    #[test]
    fn fx_effect_of_a_constant_holding() {
        let mut t = FxTable::default();
        t.insert("USD", d("2026-01-02"), 1.25); // 1 $ = 0.80 €
        t.insert("USD", d("2026-06-01"), 1.00); // 1 $ = 1.00 €
        let pts = [(d("2026-01-01"), 10_000_00)];
        let e = effect(&pts, &t, "USD", d("2026-01-01"), d("2026-12-01")).unwrap();
        // $10,000: from €8,000 to €10,000 without doing anything.
        assert_eq!(e.cents, 2_000_00);
        assert!((e.currency_change - 0.25).abs() < 1e-9);
        assert!(effect(&pts, &t, "EUR", d("2026-01-01"), d("2026-12-01")).is_none());
    }

    #[test]
    fn fx_effect_follows_the_amount_held() {
        let mut t = FxTable::default();
        t.insert("USD", d("2026-01-01"), 1.25);
        t.insert("USD", d("2026-03-01"), 1.00);
        t.insert("USD", d("2026-05-01"), 1.25);
        // $1,000 until April, then $3,000.
        let pts = [(d("2026-01-01"), 1_000_00), (d("2026-04-01"), 3_000_00)];
        let e = effect(&pts, &t, "USD", d("2026-01-01"), d("2026-06-01")).unwrap();
        // +€200 ($1,000 from 0.80 to 1.00) then −€600 ($3,000 from 1.00 to 0.80).
        assert_eq!(e.cents, -400_00);
    }

    #[test]
    fn summary_groups_by_currency() {
        let t = table();
        let acc = |id, cur: &str| Account {
            id,
            name: format!("c{id}"),
            institution: String::new(),
            kind: AccountKind::CurrentAccount,
            currency: cur.into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        };
        let accounts = vec![acc(1, "USD"), acc(2, "USD"), acc(3, "EUR"), acc(4, "CHF")];
        let mut native = BTreeMap::new();
        native.insert(1, vec![(d("2026-12-01"), 1_080_10)]);
        native.insert(2, vec![(d("2026-12-01"), 1_080_10)]);
        native.insert(4, vec![(d("2026-12-01"), 100_00)]);
        let s = summarize(&accounts, &native, &t, d("2026-12-06"));
        assert_eq!(s.exposures.len(), 2);
        let usd = s.exposures.iter().find(|e| e.currency == "USD").unwrap();
        assert_eq!(usd.native_cents, 2_160_20);
        assert_eq!(usd.eur_cents, Some(2_000_00));
        assert_eq!(s.missing_rates, vec!["CHF".to_owned()]);
    }
}
