//! Crypto: transaction history across all platforms (Coinbase,
//! Binance…), transfers between platforms, positions, capital gains and help with
//! the French tax return (article 150 VH bis of the CGI, form 2086).
//!
//! The model is deliberately simple: a transaction = a date, a type and
//! "legs" (asset, signed quantity). A purchase of 0.01 BTC for €300 has
//! two legs: +0.01 BTC and −300 EUR; fees are legs flagged
//! `fee`.

pub mod csv;
pub mod prices;
pub mod tax;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::model::Cents;

/// Legal tender currencies: exchanging them for crypto is a purchase
/// or a disposal; everything else (stablecoins included) is a digital asset.
pub const FIAT: &[&str] = &[
    "EUR", "USD", "GBP", "CHF", "CAD", "AUD", "JPY", "TRY", "BRL", "PLN", "SEK", "NOK", "DKK",
    "CZK", "RON", "HUF",
];

pub fn is_fiat(asset: &str) -> bool {
    FIAT.contains(&asset)
}

/// Where the crypto is held: a platform, or the personal wallet
/// (USB key, app…) when funds were sent there.
pub const PERSONAL: &str = "perso";

pub fn platform_label(p: &str) -> String {
    match p {
        "coinbase" => "Coinbase".into(),
        "binance" => "Binance".into(),
        PERSONAL => "Portefeuille personnel".into(),
        other => {
            let mut c = other.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    pub asset: String,
    /// Signed quantity: positive = received, negative = given.
    pub qty: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fee: bool,
}

impl Leg {
    pub fn new(asset: &str, qty: f64) -> Self {
        Self {
            asset: normalize_asset(asset),
            qty,
            fee: false,
        }
    }
    pub fn fee(asset: &str, qty: f64) -> Self {
        Self {
            asset: normalize_asset(asset),
            qty: -qty.abs(),
            fee: true,
        }
    }
}

/// "ldbtc" (Binance flexible savings) → "BTC".
pub fn normalize_asset(a: &str) -> String {
    let up = a.trim().to_uppercase();
    match up.strip_prefix("LD") {
        Some(rest) if rest.len() >= 3 && !["LDO"].contains(&up.as_str()) => rest.to_string(),
        _ => up,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TxKind {
    /// Fiat → crypto.
    Buy,
    /// Crypto → fiat: taxable disposal.
    Sell,
    /// Crypto → crypto (stablecoins included): not taxable.
    Trade,
    /// Crypto received from outside the platform.
    Deposit,
    /// Crypto sent out of the platform.
    Withdrawal,
    /// Staking, interest, referral, airdrop…
    Reward,
    /// Fees only.
    Fee,
    /// Payment for a good or service in crypto (Binance card…): taxable disposal.
    Spend,
}

impl TxKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
            Self::Trade => "trade",
            Self::Deposit => "deposit",
            Self::Withdrawal => "withdrawal",
            Self::Reward => "reward",
            Self::Fee => "fee",
            Self::Spend => "spend",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "buy" => Self::Buy,
            "sell" => Self::Sell,
            "trade" => Self::Trade,
            "deposit" => Self::Deposit,
            "withdrawal" => Self::Withdrawal,
            "reward" => Self::Reward,
            "fee" => Self::Fee,
            "spend" => Self::Spend,
            _ => return None,
        })
    }
}

/// What the user says about an outgoing or incoming transfer that Thunes could not
/// match to the other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Decided by Thunes (matched transfer, otherwise a conservative assumption).
    #[default]
    Auto,
    /// Sent to / received from a wallet of mine.
    Own,
    /// Incoming: purchase, salary or gift received elsewhere (acquisition price entered).
    External,
    /// Outgoing: gift to someone (free-of-charge disposal, not taxable).
    Gift,
    /// Outgoing: payment for a good or service (taxable disposal).
    Payment,
    /// Outgoing: loss, hack, bankrupt platform.
    Lost,
}

impl Class {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Own => "own",
            Self::External => "external",
            Self::Gift => "gift",
            Self::Payment => "payment",
            Self::Lost => "lost",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "own" => Self::Own,
            "external" => Self::External,
            "gift" => Self::Gift,
            "payment" => Self::Payment,
            "lost" => Self::Lost,
            _ => Self::Auto,
        }
    }
}

/// Transaction read from an export or an API, before saving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewTx {
    pub platform: String,
    /// Platform identifier (or computed): never the same transaction twice.
    pub external_id: String,
    pub ts: DateTime<Utc>,
    pub kind: TxKind,
    pub legs: Vec<Leg>,
    /// Value of the transaction in euros, when the platform provides it.
    pub eur_cents: Option<Cents>,
    pub label: String,
}

impl NewTx {
    /// Net quantity per asset (fees included).
    pub fn net(&self) -> Vec<(String, f64)> {
        net_legs(&self.legs)
    }
}

pub fn net_legs(legs: &[Leg]) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for l in legs {
        match out.iter_mut().find(|(a, _)| *a == l.asset) {
            Some((_, q)) => *q += l.qty,
            None => out.push((l.asset.clone(), l.qty)),
        }
    }
    out.retain(|(_, q)| q.abs() > 1e-12);
    out
}

/// Source of the transactions entered by hand (platform without export nor API:
/// Revolut, Kraken, Bitpanda…).
pub const MANUAL: &str = "manuel";

/// Transaction entered by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualEntry {
    /// Platform name as typed (« Revolut », « Kraken »…).
    pub platform: String,
    pub date: NaiveDate,
    /// buy, sell, deposit, withdrawal or reward.
    pub kind: TxKind,
    pub asset: String,
    pub qty: f64,
    /// Price paid (buy), received (sell), or value on the day (deposit from
    /// outside, reward), fees included.
    #[serde(default)]
    pub eur_cents: Option<Cents>,
}

/// Platform key of a name typed by hand: « Kraken » → "kraken".
pub fn platform_key(name: &str) -> String {
    let n = name.trim();
    if n.eq_ignore_ascii_case(&platform_label(PERSONAL)) {
        return PERSONAL.into();
    }
    n.to_lowercase()
}

impl ManualEntry {
    /// The transaction to save, after checking the entry.
    pub fn to_new_tx(&self, external_id: &str) -> Result<NewTx, String> {
        let platform = platform_key(&self.platform);
        if platform.is_empty() {
            return Err("Indique la plateforme (Revolut, Kraken…).".into());
        }
        let asset = normalize_asset(&self.asset);
        if asset.is_empty() || is_fiat(&asset) {
            return Err("Indique la crypto (BTC, ETH…).".into());
        }
        if !(self.qty.is_finite() && self.qty > 0.0) {
            return Err("La quantité doit être positive.".into());
        }
        if self.eur_cents.is_some_and(|c| c < 0) {
            return Err("Un montant ne peut pas être négatif.".into());
        }
        let eur = |sign: f64| -> Result<Leg, String> {
            match self.eur_cents {
                Some(c) if c > 0 => Ok(Leg::new("EUR", sign * c as f64 / 100.0)),
                _ => Err("Indique le montant en euros, frais compris.".into()),
            }
        };
        let (legs, verb) = match self.kind {
            TxKind::Buy => (vec![Leg::new(&asset, self.qty), eur(-1.0)?], "Achat"),
            TxKind::Sell => (vec![Leg::new(&asset, -self.qty), eur(1.0)?], "Vente"),
            TxKind::Deposit => (vec![Leg::new(&asset, self.qty)], "Réception"),
            TxKind::Withdrawal => (vec![Leg::new(&asset, -self.qty)], "Envoi"),
            TxKind::Reward => (vec![Leg::new(&asset, self.qty)], "Récompense"),
            _ => return Err("Type d'opération non pris en charge.".into()),
        };
        // Midday in Paris: the date stays the one entered whatever the season.
        let ts = self.date.and_hms_opt(11, 0, 0).expect("hour").and_utc();
        Ok(NewTx {
            platform,
            external_id: external_id.into(),
            ts,
            kind: self.kind,
            legs,
            eur_cents: match self.kind {
                TxKind::Buy | TxKind::Sell | TxKind::Reward => self.eur_cents,
                _ => None,
            },
            label: format!("{verb} saisi à la main"),
        })
    }
}

/// Transaction saved in the vault.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tx {
    pub id: i64,
    pub platform: String,
    /// "api" or "csv".
    pub source: String,
    pub external_id: String,
    pub ts: DateTime<Utc>,
    pub kind: TxKind,
    pub legs: Vec<Leg>,
    pub eur_cents: Option<Cents>,
    pub label: String,
    pub class: Class,
    /// Acquisition price entered for an incoming transfer from outside; for a
    /// disposal before 2019, the acquisition price used at the time.
    pub acq_cents: Option<Cents>,
    /// Total portfolio value entered by hand for a disposal.
    pub portfolio_cents: Option<Cents>,
    pub note: String,
}

/// Date in Paris time (a sale on 31/12 at 23:30 counts for the year that is ending).
pub fn paris_date(ts: DateTime<Utc>) -> NaiveDate {
    use chrono::{Datelike, Duration, Weekday};
    let y = ts.year();
    // European summer time: from the last Sunday of March to the last Sunday of October, 1:00 UTC.
    let last_sunday = |m: u32| {
        let mut d = NaiveDate::from_ymd_opt(y, m, 31).expect("date");
        while d.weekday() != Weekday::Sun {
            d = d.pred_opt().expect("date");
        }
        d.and_hms_opt(1, 0, 0).expect("hour").and_utc()
    };
    let offset = if ts >= last_sunday(3) && ts < last_sunday(10) {
        2
    } else {
        1
    };
    (ts + Duration::hours(offset)).date_naive()
}

impl Tx {
    pub fn date(&self) -> NaiveDate {
        paris_date(self.ts)
    }
    pub fn net(&self) -> Vec<(String, f64)> {
        net_legs(&self.legs)
    }
    /// Main asset sent or received (for transfers).
    pub fn main_crypto(&self) -> Option<(String, f64)> {
        self.net()
            .into_iter()
            .filter(|(a, _)| !is_fiat(a))
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
}

/// Classifies a transaction from its net legs (excluding fees) when
/// the export does not say so clearly.
pub fn kind_from_legs(legs: &[Leg]) -> Option<TxKind> {
    let main: Vec<Leg> = legs.iter().filter(|l| !l.fee).cloned().collect();
    let net = net_legs(&main);
    let fiat_out = net.iter().any(|(a, q)| is_fiat(a) && *q < 0.0);
    let fiat_in = net.iter().any(|(a, q)| is_fiat(a) && *q > 0.0);
    let crypto_in = net.iter().any(|(a, q)| !is_fiat(a) && *q > 0.0);
    let crypto_out = net.iter().any(|(a, q)| !is_fiat(a) && *q < 0.0);
    Some(match (fiat_in, fiat_out, crypto_in, crypto_out) {
        (_, true, true, _) => TxKind::Buy,
        (true, _, _, true) => TxKind::Sell,
        (false, false, true, true) => TxKind::Trade,
        (false, false, true, false) => TxKind::Reward,
        (false, false, false, true) => TxKind::Fee,
        _ => return None,
    })
}

/// Fingerprint of a transaction to recognize a duplicate coming from another source.
pub fn fingerprint(platform: &str, ts: DateTime<Utc>, legs: &[Leg]) -> String {
    let mut parts: Vec<String> = net_legs(legs)
        .into_iter()
        .map(|(a, q)| format!("{a}:{:.6}", q))
        .collect();
    parts.sort();
    format!(
        "{platform}|{}|{}",
        ts.format("%Y-%m-%dT%H:%M:%S"),
        parts.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_legs() {
        assert_eq!(
            kind_from_legs(&[Leg::new("BTC", 0.1), Leg::new("EUR", -300.0)]),
            Some(TxKind::Buy)
        );
        assert_eq!(
            kind_from_legs(&[
                Leg::new("BTC", -0.1),
                Leg::new("eur", 300.0),
                Leg::fee("EUR", 1.0)
            ]),
            Some(TxKind::Sell)
        );
        assert_eq!(
            kind_from_legs(&[Leg::new("BTC", -0.1), Leg::new("USDT", 3000.0)]),
            Some(TxKind::Trade)
        );
        assert_eq!(
            kind_from_legs(&[Leg::new("ETH", 0.01)]),
            Some(TxKind::Reward)
        );
    }

    #[test]
    fn dates_are_in_paris_time() {
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        assert_eq!(
            paris_date(t("2025-12-31T23:30:00Z")).to_string(),
            "2026-01-01"
        );
        assert_eq!(
            paris_date(t("2025-12-31T22:30:00Z")).to_string(),
            "2025-12-31"
        );
        assert_eq!(
            paris_date(t("2025-07-01T22:30:00Z")).to_string(),
            "2025-07-02"
        );
    }

    #[test]
    fn normalizes_binance_savings_assets() {
        assert_eq!(normalize_asset("LDBTC"), "BTC");
        assert_eq!(normalize_asset("ldo"), "LDO");
        assert_eq!(normalize_asset("eth"), "ETH");
    }
}
