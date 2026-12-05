//! Cours de bourse quotidiens, sans clé d'API :
//! - Yahoo Finance : recherche d'un titre par son ISIN, puis historique des clôtures ;
//! - BCE (Frankfurter) : conversion en euros des titres cotés en dollars, livres…
//!
//! Ces services ne sont pas officiels et peuvent changer : un cours manquant se
//! saisit à la main, et les cours lus sur les avis d'opéré servent aussi.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate, TimeZone, Utc};
use serde_json::Value;

use crate::error::{Result, SyncError, read_json};

pub const YAHOO: &str = "https://query2.finance.yahoo.com";
pub const ECB: &str = "https://api.frankfurter.app";

pub type Series = BTreeMap<NaiveDate, f64>;

/// Titre trouvé par la recherche.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    /// EQUITY | ETF | MUTUALFUND | …
    pub quote_type: String,
    /// Secteur (anglais) d'une action.
    pub sector: Option<String>,
}

pub struct Quotes {
    http: reqwest::Client,
    yahoo: String,
    ecb: String,
    fx: BTreeMap<String, Series>,
}

impl Default for Quotes {
    fn default() -> Self {
        Self::with_origins(YAHOO, ECB)
    }
}

/// Places préférées, dans l'ordre : Paris, puis les autres places européennes cotant en euros.
const PREFERRED: &[&str] = &["PAR", "AMS", "GER", "FRA", "MIL", "BRU", "MCE", "LIS", "EBS", "LSE", "NMS", "NYQ", "NGM", "NCM"];

impl Quotes {
    pub fn with_origins(yahoo: &str, ecb: &str) -> Self {
        Self {
            // Yahoo refuse souvent les clients qui ne ressemblent pas à un navigateur.
            http: reqwest::Client::builder()
                .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .expect("client HTTP"),
            yahoo: yahoo.trim_end_matches('/').into(),
            ecb: ecb.trim_end_matches('/').into(),
            fx: BTreeMap::new(),
        }
    }

    /// Cherche un titre par son ISIN ; préfère sa cotation à Paris.
    pub async fn search(&self, isin: &str) -> Result<Option<Found>> {
        let resp = self
            .http
            .get(format!("{}/v1/finance/search", self.yahoo))
            .query(&[("q", isin), ("quotesCount", "10"), ("newsCount", "0"), ("listsCount", "0")])
            .send()
            .await;
        let v: Value = read_json("Yahoo Finance (recherche)", resp).await?;
        let quotes = v["quotes"].as_array().cloned().unwrap_or_default();
        let rank = |q: &Value| PREFERRED.iter().position(|p| q["exchange"].as_str() == Some(*p)).unwrap_or(PREFERRED.len());
        let best = quotes.iter().filter(|q| q["symbol"].is_string()).min_by_key(|q| rank(q));
        Ok(best.map(|q| Found {
            symbol: q["symbol"].as_str().unwrap_or_default().to_owned(),
            name: q["longname"].as_str().or(q["shortname"].as_str()).unwrap_or_default().to_owned(),
            exchange: q["exchange"].as_str().unwrap_or_default().to_owned(),
            quote_type: q["quoteType"].as_str().unwrap_or_default().to_owned(),
            sector: q["sector"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
        }))
    }

    /// Clôtures quotidiennes d'un symbole depuis `from`, et leur devise.
    pub async fn history(&self, symbol: &str, from: NaiveDate, to: NaiveDate) -> Result<(String, Series)> {
        let ts = |d: NaiveDate| Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).timestamp().to_string();
        let resp = self
            .http
            .get(format!("{}/v8/finance/chart/{}", self.yahoo, symbol))
            .query(&[("period1", ts(from)), ("period2", ts(to + Days::new(1))), ("interval", "1d".into()), ("events", "div".into())])
            .send()
            .await;
        let v: Value = read_json("Yahoo Finance (cours)", resp).await?;
        let r = &v["chart"]["result"][0];
        if r.is_null() {
            let detail = v["chart"]["error"]["description"].as_str().unwrap_or("titre introuvable").to_owned();
            return Err(SyncError::Http { service: "Yahoo Finance (cours)", status: 404, detail });
        }
        let currency = r["meta"]["currency"].as_str().unwrap_or("EUR").to_owned();
        let mut out = Series::new();
        let times = r["timestamp"].as_array().cloned().unwrap_or_default();
        let closes = r["indicators"]["quote"][0]["close"].as_array().cloned().unwrap_or_default();
        for (t, c) in times.iter().zip(closes.iter()) {
            let (Some(t), Some(c)) = (t.as_i64(), c.as_f64()) else { continue };
            if let Some(d) = Utc.timestamp_opt(t, 0).single() {
                out.insert(d.date_naive(), c);
            }
        }
        // Dernier cours du jour (marché ouvert) si l'historique s'arrête la veille.
        if let (Some(p), Some(t)) = (r["meta"]["regularMarketPrice"].as_f64(), r["meta"]["regularMarketTime"].as_i64())
            && let Some(d) = Utc.timestamp_opt(t, 0).single()
        {
            out.entry(d.date_naive()).or_insert(p);
        }
        Ok((currency, out))
    }

    /// Euros pour 1 unité de devise, par jour (taux BCE).
    async fn to_eur(&mut self, currency: &str, from: NaiveDate, to: NaiveDate) -> Result<Series> {
        if let Some(s) = self.fx.get(currency)
            && s.keys().next().is_some_and(|d| *d <= from + Days::new(5))
        {
            return Ok(s.clone());
        }
        let resp = self
            .http
            .get(format!("{}/{from}..{to}", self.ecb))
            .query(&[("from", currency), ("to", "EUR")])
            .send()
            .await;
        let v: Value = read_json("BCE (taux de change)", resp).await?;
        let mut out = Series::new();
        for (d, r) in v["rates"].as_object().into_iter().flatten() {
            if let (Ok(d), Some(p)) = (d.parse::<NaiveDate>(), r["EUR"].as_f64()) {
                out.insert(d, p);
            }
        }
        self.fx.insert(currency.to_owned(), out.clone());
        Ok(out)
    }

    /// Clôtures en euros. Les cotations en pence (GBp, GBX) sont ramenées en livres.
    pub async fn eur_history(&mut self, symbol: &str, from: NaiveDate, to: NaiveDate) -> Result<Series> {
        let (currency, series) = self.history(symbol, from, to).await?;
        let (currency, div) = match currency.as_str() {
            "GBp" | "GBX" => ("GBP".to_owned(), 100.0),
            "ZAc" | "ZAC" => ("ZAR".to_owned(), 100.0),
            "ILA" => ("ILS".to_owned(), 100.0),
            _ => (currency.to_uppercase(), 1.0),
        };
        if currency == "EUR" {
            return Ok(series.into_iter().map(|(d, p)| (d, p / div)).collect());
        }
        let Some(first) = series.keys().next().copied() else { return Ok(series) };
        let fx = self.to_eur(&currency, first, to).await?;
        Ok(series
            .into_iter()
            .filter_map(|(d, p)| fx.range(..=d).next_back().map(|(_, r)| (d, p / div * r)))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[tokio::test]
    async fn finds_paris_listing_and_converts_dollars() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v1/finance/search")
            .match_query(mockito::Matcher::UrlEncoded("q".into(), "US0378331005".into()))
            .with_body(r#"{"quotes":[{"exchange":"NMS","symbol":"AAPL","quoteType":"EQUITY","longname":"Apple Inc.","sector":"Technology"},{"exchange":"PAR","symbol":"APPLE.PA","quoteType":"EQUITY","shortname":"APPLE"}]}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/v8/finance/chart/AAPL")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"chart":{"result":[{"meta":{"currency":"USD","regularMarketPrice":210.0,"regularMarketTime":1704326400},"timestamp":[1704153600,1704240000],"indicators":{"quote":[{"close":[200.0,null]}]}}],"error":null}}"#)
            .create_async()
            .await;
        server
            .mock("GET", mockito::Matcher::Regex(r"^/2024-01-02\.\.".into()))
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"rates":{"2024-01-02":{"EUR":0.9},"2024-01-04":{"EUR":0.92}}}"#)
            .create_async()
            .await;
        let mut q = Quotes::with_origins(&server.url(), &server.url());
        let f = q.search("US0378331005").await.unwrap().unwrap();
        assert_eq!(f.symbol, "APPLE.PA");
        let s = q.eur_history("AAPL", d("2024-01-02"), d("2024-01-04")).await.unwrap();
        assert!((s[&d("2024-01-02")] - 180.0).abs() < 1e-9);
        assert!(!s.contains_key(&d("2024-01-03")));
        assert!((s[&d("2024-01-04")] - 193.2).abs() < 1e-9);
    }

    #[tokio::test]
    async fn unknown_symbol_is_an_error() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v8/finance/chart/NOPE")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#)
            .create_async()
            .await;
        let q = Quotes::with_origins(&server.url(), &server.url());
        assert!(q.history("NOPE", d("2024-01-01"), d("2024-01-02")).await.is_err());
    }
}
