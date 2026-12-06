//! Cours quotidiens historiques en euros, depuis des sources publiques sans clé :
//! 1. Binance (données de marché publiques) : paire ACTIF/EUR ;
//! 2. Coinbase Exchange : ACTIF-EUR ;
//! 3. Binance ACTIF/USDT converti en euros (EUR/USDT, ou taux BCE avant 2020).
//!
//! Le cours d'un jour est sa clôture (minuit UTC).

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate, TimeZone, Utc};
use serde_json::Value;

use crate::error::{Result, SyncError, read_json};

pub const BINANCE_DATA: &str = "https://data-api.binance.vision";
pub const COINBASE_EXCHANGE: &str = "https://api.exchange.coinbase.com";
pub const ECB: &str = "https://api.frankfurter.app";

/// Stablecoins adossés au dollar : cours = 1 USD.
const USD_STABLES: &[&str] = &[
    "USDT", "USDC", "BUSD", "DAI", "FDUSD", "TUSD", "USDP", "PYUSD", "USDS", "GUSD",
];
const EUR_STABLES: &[&str] = &["EURC", "EURI", "EUROC", "EURT", "EURS"];

pub struct Fetcher {
    http: reqwest::Client,
    binance: String,
    coinbase: String,
    ecb: String,
    usd_eur: Option<BTreeMap<NaiveDate, f64>>,
}

pub type Series = BTreeMap<NaiveDate, f64>;

fn f(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::with_origins(BINANCE_DATA, COINBASE_EXCHANGE, ECB)
    }
}

impl Fetcher {
    pub fn with_origins(binance: &str, coinbase: &str, ecb: &str) -> Self {
        Self {
            http: crate::http_client(),
            binance: binance.trim_end_matches('/').into(),
            coinbase: coinbase.trim_end_matches('/').into(),
            ecb: ecb.trim_end_matches('/').into(),
            usd_eur: None,
        }
    }

    /// Clôtures quotidiennes d'une paire Binance ; `None` si la paire n'existe pas.
    async fn binance_klines(
        &self,
        symbol: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Option<Series>> {
        let mut out = Series::new();
        let mut start = from;
        while start <= to {
            let start_ms = Utc
                .from_utc_datetime(&start.and_hms_opt(0, 0, 0).unwrap())
                .timestamp_millis();
            let resp = self
                .http
                .get(format!("{}/api/v3/klines", self.binance))
                .query(&[
                    ("symbol", symbol),
                    ("interval", "1d"),
                    ("limit", "1000"),
                    ("startTime", &start_ms.to_string()),
                ])
                .send()
                .await;
            let rows: Value = match read_json("Binance (cours)", resp).await {
                Ok(v) => v,
                Err(SyncError::Http { status: 400, .. }) => return Ok(None),
                Err(e) => return Err(e),
            };
            let rows = rows.as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                break;
            }
            let mut last = start;
            for r in &rows {
                let (Some(open_ms), Some(close)) = (r[0].as_i64(), f(&r[4])) else {
                    continue;
                };
                let Some(day) = Utc
                    .timestamp_millis_opt(open_ms)
                    .single()
                    .map(|d| d.date_naive())
                else {
                    continue;
                };
                if day > to {
                    break;
                }
                out.insert(day, close);
                last = day;
            }
            if rows.len() < 1000 {
                break;
            }
            start = last + Days::new(1);
        }
        Ok(Some(out))
    }

    /// Clôtures quotidiennes Coinbase Exchange (300 jours par requête).
    async fn coinbase_candles(
        &self,
        product: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Option<Series>> {
        let mut out = Series::new();
        let mut start = from;
        while start <= to {
            let end = (start + Days::new(299)).min(to);
            let resp = self
                .http
                .get(format!("{}/products/{product}/candles", self.coinbase))
                .query(&[
                    ("granularity", "86400"),
                    ("start", &format!("{start}T00:00:00Z")),
                    ("end", &format!("{end}T23:59:59Z")),
                ])
                .send()
                .await;
            let rows: Value = match read_json("Coinbase (cours)", resp).await {
                Ok(v) => v,
                Err(SyncError::Http {
                    status: 404 | 400, ..
                }) => return Ok(None),
                Err(e) => return Err(e),
            };
            for r in rows.as_array().into_iter().flatten() {
                let (Some(t), Some(close)) = (r[0].as_i64(), f(&r[4])) else {
                    continue;
                };
                if let Some(d) = Utc.timestamp_opt(t, 0).single() {
                    out.insert(d.date_naive(), close);
                }
            }
            start = end + Days::new(1);
        }
        Ok(Some(out))
    }

    /// Euros pour 1 dollar, par jour : Binance EUR/USDT, et taux BCE avant 2020.
    async fn usd_to_eur(&mut self, from: NaiveDate, to: NaiveDate) -> Result<Series> {
        if let Some(s) = &self.usd_eur
            && s.keys().next().is_some_and(|d| *d <= from)
        {
            return Ok(s.clone());
        }
        let mut out = Series::new();
        if let Some(eurusdt) = self.binance_klines("EURUSDT", from, to).await? {
            for (d, p) in eurusdt {
                if p > 0.0 {
                    out.insert(d, 1.0 / p);
                }
            }
        }
        let first = out.keys().next().copied().unwrap_or(to + Days::new(1));
        if first > from {
            let resp = self
                .http
                .get(format!(
                    "{}/{from}..{}",
                    self.ecb,
                    first.pred_opt().unwrap_or(first)
                ))
                .query(&[("from", "USD"), ("to", "EUR")])
                .send()
                .await;
            if let Ok(v) = read_json::<Value>("BCE (taux de change)", resp).await {
                for (d, r) in v["rates"].as_object().into_iter().flatten() {
                    if let (Ok(d), Some(p)) = (d.parse::<NaiveDate>(), f(&r["EUR"])) {
                        out.entry(d).or_insert(p);
                    }
                }
            }
        }
        self.usd_eur = Some(out.clone());
        Ok(out)
    }

    /// Cours quotidiens d'un actif en euros, et la source utilisée.
    pub async fn eur_series(
        &mut self,
        asset: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<(Series, &'static str)> {
        if EUR_STABLES.contains(&asset) {
            let mut s = Series::new();
            let mut d = from;
            while d <= to {
                s.insert(d, 1.0);
                d = d + Days::new(1);
            }
            return Ok((s, "parité euro"));
        }
        if USD_STABLES.contains(&asset) || asset == "USD" {
            return Ok((self.usd_to_eur(from, to).await?, "parité dollar"));
        }
        let mut series = self
            .binance_klines(&format!("{asset}EUR"), from, to)
            .await?
            .unwrap_or_default();
        let mut source = "Binance";
        let covers = |s: &Series| s.keys().next().is_some_and(|d| *d <= from + Days::new(3));
        if !covers(&series)
            && let Some(cb) = self
                .coinbase_candles(&format!("{asset}-EUR"), from, to)
                .await
                .unwrap_or(None)
        {
            for (d, p) in cb {
                series.entry(d).or_insert(p);
            }
            source = "Binance et Coinbase";
        }
        if !covers(&series)
            && let Some(usdt) = self
                .binance_klines(&format!("{asset}USDT"), from, to)
                .await?
            && !usdt.is_empty()
        {
            let fx = self.usd_to_eur(*usdt.keys().next().unwrap(), to).await?;
            for (d, p) in usdt {
                if let Some((_, r)) = fx.range(..=d).next_back() {
                    series.entry(d).or_insert(p * r);
                }
            }
            source = "Binance (via USDT)";
        }
        Ok((series, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[tokio::test]
    async fn falls_back_to_coinbase_then_usdt() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "BTCEUR".into(),
            ))
            .with_body(r#"[[1704067200000,"1","1","1","40000","1",1704153599999]]"#)
            .create_async()
            .await;
        server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "XYZEUR".into(),
            ))
            .with_status(400)
            .with_body(r#"{"code":-1121,"msg":"Invalid symbol."}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/products/XYZ-EUR/candles")
            .match_query(mockito::Matcher::Any)
            .with_status(404)
            .with_body(r#"{"message":"NotFound"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "XYZUSDT".into(),
            ))
            .with_body(r#"[[1704067200000,"1","1","1","2","1",1704153599999]]"#)
            .create_async()
            .await;
        server
            .mock("GET", "/api/v3/klines")
            .match_query(mockito::Matcher::UrlEncoded(
                "symbol".into(),
                "EURUSDT".into(),
            ))
            .with_body(r#"[[1704067200000,"1","1","1","1.25","1",1704153599999]]"#)
            .create_async()
            .await;
        let mut f = Fetcher::with_origins(&server.url(), &server.url(), &server.url());
        let (btc, src) = f
            .eur_series("BTC", d("2024-01-01"), d("2024-01-01"))
            .await
            .unwrap();
        assert_eq!(btc[&d("2024-01-01")], 40_000.0);
        assert_eq!(src, "Binance");
        let (xyz, src) = f
            .eur_series("XYZ", d("2024-01-01"), d("2024-01-01"))
            .await
            .unwrap();
        assert_eq!(src, "Binance (via USDT)");
        assert!((xyz[&d("2024-01-01")] - 1.6).abs() < 1e-9);
    }
}
