//! Brokerage holdings (PEA, PEA-PME, securities account): securities identified by their
//! ISIN, quantities and cost prices, transactions (buys, sells, dividends),
//! prices in euros and breakdown by country, sector and fees.
//!
//! Everything is optional: an account without holdings keeps its manually entered value.
//! Once it has holdings, its current value = quantities × latest prices + cash.

pub mod boursobank;
pub mod catalog;
pub mod perf;

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents};

/// Source of account values computed from holdings.
pub const VALUE_SOURCE: &str = "lignes";
/// Key of the MSCI World series in the price cache (iShares Core MSCI World ETF, in euros).
pub const MSCI_WORLD: &str = "MSCI_WORLD";

/// Accounts that can hold positions.
pub fn supports_positions(kind: AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SecKind {
    Etf,
    #[serde(rename = "action")]
    Stock,
    #[serde(rename = "fonds")]
    Fund,
    #[serde(rename = "obligation")]
    Bond,
    #[default]
    #[serde(rename = "autre")]
    Other,
}

impl SecKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Etf => "etf",
            Self::Stock => "action",
            Self::Fund => "fonds",
            Self::Bond => "obligation",
            Self::Other => "autre",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "etf" => Self::Etf,
            "action" => Self::Stock,
            "fonds" => Self::Fund,
            "obligation" => Self::Bond,
            _ => Self::Other,
        }
    }
    /// A fund (ETF, OPCVM/UCITS fund): its breakdown is that of its index.
    pub fn is_fund(self) -> bool {
        matches!(self, Self::Etf | Self::Fund)
    }
}

/// Security record. Optional fields come from the built-in catalog, the
/// quote lookup, or the user (who always has the final say).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Security {
    pub isin: String,
    pub name: String,
    /// Symbol at the quote provider (e.g. « CW8.PA »).
    pub symbol: Option<String>,
    /// Quotation currency (stored prices are always in euros).
    pub currency: String,
    pub kind: SecKind,
    /// Index tracked by a fund (code from `catalog::INDICES`).
    pub index_code: Option<String>,
    /// Country (2-letter ISO code) of a stock.
    pub country: Option<String>,
    /// Sector of a stock (code from `catalog::SECTORS`).
    pub sector: Option<String>,
    /// Annual ongoing charges of a fund (0.0012 = 0.12 %).
    pub ter: Option<f64>,
    /// PEA-eligible (indicative).
    pub pea: Option<bool>,
}

impl Security {
    /// Minimal record for an unknown security.
    pub fn unknown(isin: &str, name: &str) -> Self {
        Self {
            isin: isin.to_owned(),
            name: if name.trim().is_empty() {
                isin.to_owned()
            } else {
                name.trim().to_owned()
            },
            symbol: None,
            currency: "EUR".into(),
            kind: SecKind::Other,
            index_code: None,
            country: None,
            sector: None,
            ter: None,
            pea: None,
        }
    }
}

/// Account holding: quantity held and unit cost price (fees included).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub id: i64,
    pub account_id: i64,
    pub isin: String,
    pub quantity: f64,
    /// Unit cost price in euros (PRU, prix de revient unitaire), if known.
    #[serde(rename = "pru")]
    pub unit_cost: Option<f64>,
    /// saisie | operations | import
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxKind {
    #[serde(rename = "achat")]
    Buy,
    #[serde(rename = "vente")]
    Sell,
    /// Dividend or coupon (net amount paid into the account).
    #[serde(rename = "dividende")]
    Dividend,
}

impl TxKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "achat",
            Self::Sell => "vente",
            Self::Dividend => "dividende",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "achat" => Some(Self::Buy),
            "vente" => Some(Self::Sell),
            "dividende" => Some(Self::Dividend),
            _ => None,
        }
    }
}

/// Transaction on a security: buy, sell or dividend. Dividends are used
/// to track passive income.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecTx {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub account_id: i64,
    pub isin: String,
    /// Security name as written on the document.
    pub name: String,
    pub date: NaiveDate,
    pub kind: TxKind,
    /// Shares bought, sold, or held on the dividend ex-date.
    pub quantity: f64,
    /// Execution price in euros.
    pub unit_price: Option<f64>,
    /// Gross amount (before fees, or gross dividend).
    pub gross_cents: Option<Cents>,
    /// Brokerage fees and transaction taxes.
    pub fees_cents: Cents,
    /// Deductions on a dividend (withholding tax, income tax prepayment, social contributions).
    pub tax_cents: Cents,
    /// Amount debited (buy) or credited (sell, dividend) to the account.
    pub net_cents: Cents,
    /// Unique reference (order number, or document fingerprint).
    pub reference: String,
    pub source: String,
}

// ------------------------------------------------------------------ ISIN

/// Validates an ISIN code: 2 country letters, 9 characters, 1 check digit (Luhn).
pub fn isin_valid(isin: &str) -> bool {
    let s = isin.trim().to_ascii_uppercase();
    let b = s.as_bytes();
    if b.len() != 12
        || !b[..2].iter().all(u8::is_ascii_alphabetic)
        || !b[2..11].iter().all(u8::is_ascii_alphanumeric)
        || !b[11].is_ascii_digit()
    {
        return false;
    }
    let mut digits = Vec::with_capacity(24);
    for &c in b {
        if c.is_ascii_digit() {
            digits.push(c - b'0');
        } else {
            let v = c - b'A' + 10;
            digits.push(v / 10);
            digits.push(v % 10);
        }
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            let d = d as u32;
            if i % 2 == 1 {
                let x = d * 2;
                x / 10 + x % 10
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

/// ISIN in uppercase without spaces, or an explanation if the code is wrong.
pub fn normalize_isin(raw: &str) -> Result<String, String> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if s.len() != 12 {
        return Err(format!(
            "un code ISIN a 12 caractères (2 lettres puis 10 chiffres ou lettres) : « {s} » en a {}",
            s.len()
        ));
    }
    if !isin_valid(&s) {
        return Err(format!(
            "« {s} » n'est pas un code ISIN valide : vérifie chaque caractère (le dernier chiffre sert de contrôle)"
        ));
    }
    Ok(s)
}

// ------------------------------------------------------------------ positions

/// Quantity and unit cost price of a security, from its transactions
/// (weighted average cost method, purchase fees included).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Holding {
    pub quantity: f64,
    pub unit_cost: Option<f64>,
}

pub fn holdings_from_txs(txs: &[SecTx]) -> BTreeMap<String, Holding> {
    let mut sorted: Vec<&SecTx> = txs.iter().collect();
    sorted
        .sort_by(|a, b| (a.date, a.kind != TxKind::Buy).cmp(&(b.date, b.kind != TxKind::Buy)));
    let mut acc: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for t in sorted {
        let e = acc.entry(t.isin.clone()).or_insert((0.0, 0.0));
        match t.kind {
            TxKind::Buy => {
                e.0 += t.quantity;
                e.1 += t.net_cents as f64 / 100.0;
            }
            TxKind::Sell => {
                let pru = if e.0 > 0.0 { e.1 / e.0 } else { 0.0 };
                let q = t.quantity.min(e.0);
                e.0 -= q;
                e.1 -= pru * q;
                if e.0 < 1e-9 {
                    *e = (0.0, 0.0);
                }
            }
            TxKind::Dividend => {}
        }
    }
    acc.into_iter()
        .map(|(isin, (q, cost))| {
            (
                isin,
                Holding {
                    quantity: round_qty(q),
                    unit_cost: (q > 1e-9).then(|| cost / q),
                },
            )
        })
        .collect()
}

/// A sale with its capital gain: net sale price (fees deducted) minus the
/// weighted average purchase price of the shares sold (purchase fees included),
/// as impots.gouv.fr and form 2074 compute it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Realized {
    pub tx_id: i64,
    pub isin: String,
    pub name: String,
    pub date: NaiveDate,
    pub quantity: f64,
    /// Amount credited, fees deducted.
    pub proceeds_cents: Cents,
    /// Average cost of the shares sold; `None` when the purchases are unknown
    /// (holding entered by hand, history incomplete).
    pub cost_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
}

/// Capital gain of each sale (one account's transactions), at the weighted average cost.
pub fn realized_gains(txs: &[SecTx]) -> Vec<Realized> {
    let mut sorted: Vec<&SecTx> = txs.iter().collect();
    sorted
        .sort_by(|a, b| (a.date, a.kind != TxKind::Buy).cmp(&(b.date, b.kind != TxKind::Buy)));
    let mut acc: HashMap<String, (f64, f64)> = HashMap::new();
    let mut out = vec![];
    for t in sorted {
        let e = acc.entry(t.isin.clone()).or_insert((0.0, 0.0));
        match t.kind {
            TxKind::Buy => {
                e.0 += t.quantity;
                e.1 += t.net_cents as f64 / 100.0;
            }
            TxKind::Sell => {
                // Selling more than the known purchases: the cost of the rest is unknown.
                let known = e.0 + 1e-6 >= t.quantity && e.0 > 0.0;
                let cost = known.then(|| (e.1 / e.0 * t.quantity * 100.0).round() as Cents);
                let q = t.quantity.min(e.0);
                if e.0 > 0.0 {
                    e.1 -= e.1 / e.0 * q;
                }
                e.0 -= q;
                if e.0 < 1e-9 {
                    *e = (0.0, 0.0);
                }
                out.push(Realized {
                    tx_id: t.id,
                    isin: t.isin.clone(),
                    name: t.name.clone(),
                    date: t.date,
                    quantity: round_qty(t.quantity),
                    proceeds_cents: t.net_cents,
                    cost_cents: cost,
                    gain_cents: cost.map(|c| t.net_cents - c),
                });
            }
            TxKind::Dividend => {}
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

/// Names of the securities sold in `sales` that `others` (the transactions and
/// positions of the other securities accounts, by ISIN) also contain. The weighted
/// average cost is computed account by account; for someone holding the same
/// security with two intermediaries, the cost over all accounts may differ, and
/// the rule could not be re-read on BOFiP (closed until 04/01/2027): the figure is
/// then shown as "to check".
pub fn sold_also_elsewhere(
    sales: &[Realized],
    others: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for r in sales.iter().filter(|r| others.contains(&r.isin)) {
        let name = if r.name.trim().is_empty() { &r.isin } else { &r.name };
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// Quantities to 6 decimals (fractional shares) to avoid 0.99999…
pub fn round_qty(q: f64) -> f64 {
    (q * 1e6).round() / 1e6
}

// ------------------------------------------------------------------ prices

/// Prices in euros per security and per day.
#[derive(Debug, Default, Clone)]
pub struct Prices {
    pub by_isin: HashMap<String, BTreeMap<NaiveDate, (f64, String)>>,
}

impl Prices {
    /// Latest known price on or before `date`, with its date and source.
    pub fn at(&self, isin: &str, date: NaiveDate) -> Option<(NaiveDate, f64, &str)> {
        self.by_isin
            .get(isin)?
            .range(..=date)
            .next_back()
            .map(|(d, (p, s))| (*d, *p, s.as_str()))
    }
    pub fn series(&self, isin: &str) -> BTreeMap<NaiveDate, f64> {
        self.by_isin
            .get(isin)
            .map(|m| m.iter().map(|(d, (p, _))| (*d, *p)).collect())
            .unwrap_or_default()
    }
    pub fn last_date(&self, isin: &str) -> Option<NaiveDate> {
        self.by_isin.get(isin)?.keys().next_back().copied()
    }
}

/// A valued holding.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LineView {
    pub position: Position,
    pub security: Security,
    pub price: Option<f64>,
    pub price_date: Option<NaiveDate>,
    /// marche | operation | releve | manuel | pru (missing price: cost price used)
    pub price_source: Option<String>,
    pub value_cents: Cents,
    pub cost_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
    pub gain_pct: Option<f64>,
    /// Share of the holding in the account (cash included).
    pub weight: f64,
    /// Price older than 7 days (or missing).
    pub stale: bool,
    /// Net dividends received on this security (imported transactions).
    pub dividends_cents: Cents,
    /// Security quoted in another currency: price in that currency (`security.currency`).
    pub native_price: Option<f64>,
    /// Portion of the capital gain due to exchange rates since purchase (see `apply_fx`).
    pub fx_effect_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PositionsView {
    pub account_id: i64,
    pub lines: Vec<LineView>,
    pub cash_cents: Cents,
    pub total_cents: Cents,
    pub cost_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
    /// Date of the oldest price used.
    pub oldest_price: Option<NaiveDate>,
    pub missing_prices: Vec<String>,
    pub txs: usize,
    pub dividends_cents: Cents,
    /// Sales with their capital gain, most recent first.
    pub realized: Vec<Realized>,
    /// Securities sold here that another securities account also holds or held:
    /// the average cost is computed per account, over all of them it may differ.
    pub sold_also_elsewhere: Vec<String>,
}

pub fn value_positions(
    account_id: i64,
    positions: &[Position],
    securities: &HashMap<String, Security>,
    prices: &Prices,
    cash_cents: Cents,
    txs: &[SecTx],
    today: NaiveDate,
) -> PositionsView {
    let mut lines = vec![];
    let mut missing = vec![];
    let mut oldest: Option<NaiveDate> = None;
    for p in positions.iter().filter(|p| p.quantity > 0.0) {
        let security = securities
            .get(&p.isin)
            .cloned()
            .unwrap_or_else(|| Security::unknown(&p.isin, ""));
        let (price, date, source) = match prices.at(&p.isin, today) {
            Some((d, px, s)) => (Some(px), Some(d), Some(s.to_owned())),
            None => {
                missing.push(p.isin.clone());
                (p.unit_cost, None, p.unit_cost.map(|_| "pru".to_owned()))
            }
        };
        if let Some(d) = date {
            oldest = Some(oldest.map_or(d, |o: NaiveDate| o.min(d)));
        }
        let value = price.map_or(0, |px| (px * p.quantity * 100.0).round() as Cents);
        let cost = p.unit_cost.map(|pru| (pru * p.quantity * 100.0).round() as Cents);
        let dividends = txs
            .iter()
            .filter(|t| t.isin == p.isin && t.kind == TxKind::Dividend)
            .map(|t| t.net_cents)
            .sum();
        lines.push(LineView {
            stale: date.is_none_or(|d| (today - d).num_days() > 7),
            position: p.clone(),
            security,
            price,
            price_date: date,
            price_source: source,
            value_cents: value,
            cost_cents: cost,
            gain_cents: cost.map(|c| value - c),
            gain_pct: cost
                .filter(|c| *c > 0)
                .map(|c| (value - c) as f64 / c as f64),
            weight: 0.0,
            dividends_cents: dividends,
            native_price: None,
            fx_effect_cents: None,
        });
    }
    let total: Cents = lines.iter().map(|l| l.value_cents).sum::<Cents>() + cash_cents;
    for l in &mut lines {
        l.weight = if total > 0 {
            l.value_cents as f64 / total as f64
        } else {
            0.0
        };
    }
    lines.sort_by_key(|l| std::cmp::Reverse(l.value_cents));
    let cost = (!lines.is_empty() && lines.iter().all(|l| l.cost_cents.is_some()))
        .then(|| lines.iter().filter_map(|l| l.cost_cents).sum::<Cents>());
    let invested_value: Cents = lines.iter().map(|l| l.value_cents).sum();
    PositionsView {
        account_id,
        cash_cents,
        total_cents: total,
        gain_cents: cost.map(|c| invested_value - c),
        cost_cents: cost,
        oldest_price: oldest,
        missing_prices: missing,
        txs: txs.len(),
        dividends_cents: txs
            .iter()
            .filter(|t| t.kind == TxKind::Dividend)
            .map(|t| t.net_cents)
            .sum(),
        realized: realized_gains(txs),
        sold_also_elsewhere: vec![],
        lines,
    }
}

/// Securities quoted in a foreign currency: price in their currency (euro price × ECB rate
/// on the price date) and exchange-rate effect since purchase. Known purchases
/// (trade confirmations) give the average purchase rate, weighted by quantity:
/// effect = quantity × price in currency × (€ per unit today − at purchase).
pub fn apply_fx(view: &mut PositionsView, txs: &[SecTx], fx: &crate::fx::FxTable) {
    for l in &mut view.lines {
        let cur = l.security.currency.as_str();
        if !crate::fx::is_foreign(cur) || l.price_source.as_deref() == Some("pru") {
            continue;
        }
        let (Some(price), Some(date)) = (l.price, l.price_date) else {
            continue;
        };
        let Some(e_now) = fx.eur_per_unit(cur, date) else {
            continue;
        };
        let native = price / e_now;
        l.native_price = Some(native);
        let buys: Vec<(f64, f64)> = txs
            .iter()
            .filter(|t| t.isin == l.position.isin && t.kind == TxKind::Buy && t.quantity > 0.0)
            .filter_map(|t| fx.eur_per_unit(cur, t.date).map(|e| (t.quantity, e)))
            .collect();
        let qty: f64 = buys.iter().map(|b| b.0).sum();
        if qty > 0.0 {
            let e_buy = buys.iter().map(|(q, e)| q * e).sum::<f64>() / qty;
            l.fx_effect_cents =
                Some((l.position.quantity * native * (e_now - e_buy) * 100.0).round() as Cents);
        }
    }
}

/// Average annual fees of an account from its holdings: ongoing charges of each
/// fund weighted by its share of the account (cash included, at no cost),
/// a directly held stock costing nothing each year. `None` without holdings,
/// or if a fund has unknown fees (the estimate would be too low).
pub fn line_fee(view: &PositionsView) -> Option<f64> {
    let held: Vec<&LineView> = view.lines.iter().filter(|l| l.value_cents > 0).collect();
    if held.is_empty() {
        return None;
    }
    let mut fee = 0.0;
    for l in held {
        if l.security.kind.is_fund() {
            fee += l.weight * l.security.ter?;
        }
    }
    Some(fee)
}

// ------------------------------------------------------------------ allocation

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Slice {
    pub code: String,
    pub label: String,
    pub value_cents: Cents,
    pub share: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FundFees {
    /// Average ongoing charges of the funds, weighted by their value.
    pub weighted_ter: Option<f64>,
    pub annual_cents: Cents,
    /// Value of funds whose fees are unknown.
    pub unknown_cents: Cents,
    /// Most expensive funds (fees ≥ 0.5 %).
    pub expensive: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Allocation {
    pub total_cents: Cents,
    pub lines: usize,
    pub accounts: usize,
    pub countries: Vec<Slice>,
    pub regions: Vec<Slice>,
    pub sectors: Vec<Slice>,
    pub kinds: Vec<Slice>,
    pub fees: FundFees,
    /// Share of the value whose breakdown is known (the rest: « Non renseigné »).
    pub known_share: f64,
    /// Largest holding and its weight (concentration warning above 20 % for a stock).
    pub top_line: Option<(String, f64)>,
}

/// Allocation of valued holdings, each weighted (share within the chosen scope).
pub fn allocation(lines: &[(f64, &LineView)], accounts: usize) -> Allocation {
    let mut countries: HashMap<String, f64> = HashMap::new();
    let mut sectors: HashMap<String, f64> = HashMap::new();
    let mut kinds: HashMap<String, f64> = HashMap::new();
    let (mut total, mut known) = (0.0, 0.0);
    let (mut ter_value, mut ter_sum, mut unknown_ter) = (0.0, 0.0, 0.0);
    let mut expensive = vec![];
    let mut top: Option<(String, f64)> = None;
    for &(w, l) in lines {
        let v = l.value_cents as f64 * w;
        if v <= 0.0 {
            continue;
        }
        total += v;
        *kinds
            .entry(l.security.kind.as_str().to_owned())
            .or_default() += v;
        let (c, s, k) = catalog::breakdown(&l.security);
        if k {
            known += v;
        }
        for (code, share) in c {
            *countries.entry(code).or_default() += v * share;
        }
        for (code, share) in s {
            *sectors.entry(code).or_default() += v * share;
        }
        if l.security.kind.is_fund() {
            match l.security.ter {
                Some(t) => {
                    ter_value += v;
                    ter_sum += v * t;
                    if t >= 0.005 {
                        expensive.push((l.security.name.clone(), t));
                    }
                }
                None => unknown_ter += v,
            }
        }
        if l.security.kind == SecKind::Stock && top.as_ref().is_none_or(|t| v > t.1) {
            top = Some((l.security.name.clone(), v));
        }
    }
    let slices = |m: HashMap<String, f64>, label: fn(&str) -> String| -> Vec<Slice> {
        let mut out: Vec<Slice> = m
            .into_iter()
            .filter(|(_, v)| *v >= 0.5)
            .map(|(code, v)| Slice {
                label: label(&code),
                code,
                value_cents: v.round() as Cents,
                share: if total > 0.0 { v / total } else { 0.0 },
            })
            .collect();
        out.sort_by(|a, b| {
            b.value_cents
                .cmp(&a.value_cents)
                .then(a.label.cmp(&b.label))
        });
        out
    };
    let mut regions: HashMap<String, f64> = HashMap::new();
    for (code, v) in &countries {
        *regions
            .entry(catalog::region_of(code).to_owned())
            .or_default() += v;
    }
    expensive.sort_by(|a, b| b.1.total_cmp(&a.1));
    expensive.dedup();
    Allocation {
        total_cents: total.round() as Cents,
        lines: lines.len(),
        accounts,
        countries: slices(countries, catalog::country_label),
        regions: slices(regions, catalog::region_label),
        sectors: slices(sectors, catalog::sector_label),
        kinds: slices(kinds, |k| catalog::kind_label(k).to_owned()),
        fees: FundFees {
            weighted_ter: (ter_value > 0.0).then(|| ter_sum / ter_value),
            annual_cents: ter_sum.round() as Cents,
            unknown_cents: unknown_ter.round() as Cents,
            expensive,
        },
        known_share: if total > 0.0 { known / total } else { 0.0 },
        top_line: top.map(|(n, v)| (n, if total > 0.0 { v / total } else { 0.0 })),
    }
}

#[cfg(test)]
mod tests;
