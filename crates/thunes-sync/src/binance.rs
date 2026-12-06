//! Binance : clé d'API en lecture seule (HMAC-SHA256).
//!
//! - Soldes : portefeuille Spot, portefeuille Funding et Simple Earn ;
//! - Historique : dépôts et retraits de cryptos, ordres (par paire, depuis le
//!   début), conversions et achats par carte. L'API ne remonte qu'une partie
//!   de l'historique pour les dépôts, retraits et conversions (fenêtres de 30 à
//!   90 jours) : le premier passage remonte un an, l'export CSV complète.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Duration, NaiveDateTime, TimeZone, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use thunes_core::crypto::{Leg, NewTx, TxKind, is_fiat, kind_from_legs, normalize_asset};

use crate::error::{Result, SyncError, read_json};

const SERVICE: &str = "Binance";
pub const API_ORIGIN: &str = "https://api.binance.com";

/// Monnaies de cotation essayées pour retrouver les paires où l'on a passé des ordres.
const QUOTES: &[&str] = &["EUR", "USDT", "USDC", "FDUSD", "BUSD", "BTC", "ETH", "BNB"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    pub api_key: String,
    pub secret_key: String,
    /// Dernier identifiant d'ordre lu, par paire.
    #[serde(default)]
    pub last_trade_id: HashMap<String, i64>,
    /// Fin de la dernière période lue pour les dépôts, retraits, conversions (ms).
    #[serde(default)]
    pub history_until_ms: Option<i64>,
}

pub struct Client {
    http: reqwest::Client,
    origin: String,
    api_key: String,
    secret: Vec<u8>,
}

fn str_f64(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().unwrap_or(0.0),
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn ms(v: &Value) -> Option<DateTime<Utc>> {
    let n = v
        .as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))?;
    Utc.timestamp_millis_opt(n).single()
}

fn text_ts(v: &Value) -> Option<DateTime<Utc>> {
    if let Some(t) = ms(v) {
        return Some(t);
    }
    NaiveDateTime::parse_from_str(v.as_str()?, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|d| d.and_utc())
}

impl Client {
    pub fn new(config: &Config) -> Result<Self> {
        Self::with_origin(config, API_ORIGIN)
    }

    pub fn with_origin(config: &Config, origin: &str) -> Result<Self> {
        let (k, s) = (config.api_key.trim(), config.secret_key.trim());
        if k.is_empty() || s.is_empty() {
            return Err(SyncError::Invalid(
                "la clé d'API et la clé secrète Binance sont obligatoires".into(),
            ));
        }
        Ok(Self {
            http: crate::http_client(),
            origin: origin.trim_end_matches('/').to_string(),
            api_key: k.to_string(),
            secret: s.as_bytes().to_vec(),
        })
    }

    fn sign(&self, query: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("clé HMAC");
        mac.update(query.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    async fn signed(
        &self,
        method: reqwest::Method,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value> {
        let mut q: Vec<String> = params
            .iter()
            .map(|(k, v)| format!("{k}={}", urlencode(v)))
            .collect();
        q.push("recvWindow=10000".into());
        q.push(format!("timestamp={}", Utc::now().timestamp_millis()));
        let query = q.join("&");
        let url = format!(
            "{}{path}?{query}&signature={}",
            self.origin,
            self.sign(&query)
        );
        let resp = self
            .http
            .request(method, url)
            .header("X-MBX-APIKEY", &self.api_key)
            .send()
            .await;
        read_json(SERVICE, resp).await
    }

    async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        self.signed(reqwest::Method::GET, path, params).await
    }

    /// Soldes non nuls, tous portefeuilles confondus (Spot, Funding, Earn).
    pub async fn balances(&self) -> Result<HashMap<String, f64>> {
        let mut out: HashMap<String, f64> = HashMap::new();
        let mut add = |asset: &str, q: f64| {
            if q.abs() > 0.0 {
                *out.entry(normalize_asset(asset)).or_default() += q;
            }
        };
        let account = self
            .get("/api/v3/account", &[("omitZeroBalances", "true".into())])
            .await?;
        for b in account["balances"].as_array().into_iter().flatten() {
            add(
                b["asset"].as_str().unwrap_or(""),
                str_f64(&b["free"]) + str_f64(&b["locked"]),
            );
        }
        // Les portefeuilles suivants sont facultatifs : une clé sans ces droits garde les soldes Spot.
        if let Ok(funding) = self
            .signed(
                reqwest::Method::POST,
                "/sapi/v1/asset/get-funding-asset",
                &[],
            )
            .await
        {
            for b in funding.as_array().into_iter().flatten() {
                add(
                    b["asset"].as_str().unwrap_or(""),
                    str_f64(&b["free"]) + str_f64(&b["locked"]) + str_f64(&b["freeze"]),
                );
            }
        }
        for (path, field) in [
            ("/sapi/v1/simple-earn/flexible/position", "totalAmount"),
            ("/sapi/v1/simple-earn/locked/position", "amount"),
        ] {
            let mut page = 1;
            while let Ok(v) = self
                .get(
                    path,
                    &[("size", "100".into()), ("current", page.to_string())],
                )
                .await
            {
                let rows = v["rows"].as_array().cloned().unwrap_or_default();
                for r in &rows {
                    add(r["asset"].as_str().unwrap_or(""), str_f64(&r[field]));
                }
                if rows.len() < 100 || page >= 20 {
                    break;
                }
                page += 1;
            }
        }
        Ok(out)
    }

    /// Paires existantes : symbole → (actif, cotation).
    async fn symbols(&self) -> Result<HashMap<String, (String, String)>> {
        let v: Value = read_json(
            SERVICE,
            self.http
                .get(format!("{}/api/v3/exchangeInfo", self.origin))
                .query(&[("permissions", "SPOT")])
                .send()
                .await,
        )
        .await?;
        Ok(v["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some((
                    s["symbol"].as_str()?.to_string(),
                    (
                        s["baseAsset"].as_str()?.to_string(),
                        s["quoteAsset"].as_str()?.to_string(),
                    ),
                ))
            })
            .collect())
    }

    /// Historique depuis `config` (premier passage : un an), et état mis à jour.
    pub async fn history(
        &self,
        config: &mut Config,
        known_assets: &BTreeSet<String>,
    ) -> Result<Vec<NewTx>> {
        let now = Utc::now();
        let since = config
            .history_until_ms
            .and_then(|m| Utc.timestamp_millis_opt(m).single())
            .map(|t| t - Duration::days(2))
            .unwrap_or(now - Duration::days(365));
        let mut out: Vec<NewTx> = Vec::new();
        let mut assets: BTreeSet<String> = known_assets.clone();

        // Dépôts et retraits : fenêtres de 90 jours.
        for (from, to) in windows(since, now, 89) {
            let p = [
                ("startTime", from.timestamp_millis().to_string()),
                ("endTime", to.timestamp_millis().to_string()),
            ];
            let deposits = self.get("/sapi/v1/capital/deposit/hisrec", &p).await?;
            for d in deposits.as_array().into_iter().flatten() {
                if d["status"].as_i64().unwrap_or(1) != 1 {
                    continue;
                }
                let coin = normalize_asset(d["coin"].as_str().unwrap_or(""));
                let Some(ts) = ms(&d["insertTime"]) else {
                    continue;
                };
                assets.insert(coin.clone());
                out.push(NewTx {
                    platform: "binance".into(),
                    external_id: format!(
                        "dep-{}",
                        d["id"]
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| d["txId"].to_string())
                    ),
                    ts,
                    kind: TxKind::Deposit,
                    legs: vec![Leg::new(&coin, str_f64(&d["amount"]))],
                    eur_cents: None,
                    label: format!("Dépôt {coin} ({})", d["network"].as_str().unwrap_or("")),
                });
            }
            let withdrawals = self.get("/sapi/v1/capital/withdraw/history", &p).await?;
            for w in withdrawals.as_array().into_iter().flatten() {
                if w["status"].as_i64().unwrap_or(6) != 6 {
                    continue;
                }
                let coin = normalize_asset(w["coin"].as_str().unwrap_or(""));
                let Some(ts) = text_ts(&w["applyTime"]) else {
                    continue;
                };
                assets.insert(coin.clone());
                let mut legs = vec![Leg::new(&coin, -str_f64(&w["amount"]).abs())];
                let fee = str_f64(&w["transactionFee"]);
                if fee > 0.0 {
                    legs.push(Leg::fee(&coin, fee));
                }
                out.push(NewTx {
                    platform: "binance".into(),
                    external_id: format!("wd-{}", w["id"].as_str().unwrap_or_default()),
                    ts,
                    kind: TxKind::Withdrawal,
                    legs,
                    eur_cents: None,
                    label: format!("Retrait {coin} ({})", w["network"].as_str().unwrap_or("")),
                });
            }
            // Achats par carte (« Buy Crypto ») : fenêtres de 90 jours.
            if let Ok(pay) = self
                .get(
                    "/sapi/v1/fiat/payments",
                    &[
                        ("transactionType", "0".into()),
                        ("beginTime", p[0].1.clone()),
                        ("endTime", p[1].1.clone()),
                    ],
                )
                .await
            {
                for o in pay["data"].as_array().into_iter().flatten() {
                    if !o["status"]
                        .as_str()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("completed")
                    {
                        continue;
                    }
                    let (Some(ts), fiat, crypto) = (
                        ms(&o["createTime"]),
                        o["fiatCurrency"].as_str().unwrap_or("EUR"),
                        o["cryptoCurrency"].as_str().unwrap_or(""),
                    ) else {
                        continue;
                    };
                    let paid = str_f64(&o["sourceAmount"]);
                    assets.insert(normalize_asset(crypto));
                    out.push(NewTx {
                        platform: "binance".into(),
                        external_id: format!("pay-{}", o["orderNo"].as_str().unwrap_or_default()),
                        ts,
                        kind: TxKind::Buy,
                        legs: vec![
                            Leg::new(crypto, str_f64(&o["obtainAmount"])),
                            Leg::new(fiat, -paid),
                        ],
                        eur_cents: (fiat == "EUR").then(|| (paid * 100.0).round() as i64),
                        label: "Achat par carte".into(),
                    });
                }
            }
        }
        // Conversions : fenêtres de 30 jours.
        for (from, to) in windows(since, now, 29) {
            let p = [
                ("startTime", from.timestamp_millis().to_string()),
                ("endTime", to.timestamp_millis().to_string()),
                ("limit", "1000".into()),
            ];
            let Ok(flow) = self.get("/sapi/v1/convert/tradeFlow", &p).await else {
                break;
            };
            for c in flow["list"].as_array().into_iter().flatten() {
                if c["orderStatus"].as_str() != Some("SUCCESS") {
                    continue;
                }
                let Some(ts) = ms(&c["createTime"]) else {
                    continue;
                };
                let (fa, ta) = (
                    c["fromAsset"].as_str().unwrap_or(""),
                    c["toAsset"].as_str().unwrap_or(""),
                );
                assets.insert(normalize_asset(fa));
                assets.insert(normalize_asset(ta));
                let legs = vec![
                    Leg::new(fa, -str_f64(&c["fromAmount"])),
                    Leg::new(ta, str_f64(&c["toAmount"])),
                ];
                let Some(kind) = kind_from_legs(&legs) else {
                    continue;
                };
                out.push(NewTx {
                    platform: "binance".into(),
                    external_id: format!(
                        "cv-{}",
                        c["orderId"]
                            .as_i64()
                            .map(|i| i.to_string())
                            .or_else(|| c["quoteId"].as_str().map(String::from))
                            .unwrap_or_default()
                    ),
                    ts,
                    kind,
                    eur_cents: legs
                        .iter()
                        .find(|l| l.asset == "EUR")
                        .map(|l| (l.qty.abs() * 100.0).round() as i64),
                    legs,
                    label: "Conversion".into(),
                });
            }
        }

        // Ordres : par paire, depuis le dernier identifiant lu (tout l'historique au premier passage).
        assets.extend(self.balances().await.unwrap_or_default().into_keys());
        let symbols = self.symbols().await?;
        let mut pairs: Vec<(String, String, String)> = symbols
            .into_iter()
            .filter(|(_, (b, q))| {
                assets.contains(&normalize_asset(b))
                    && (QUOTES.contains(&q.as_str()) || assets.contains(q))
            })
            .map(|(s, (b, q))| (s, b, q))
            .collect();
        pairs.sort();
        for (symbol, base, quote) in pairs {
            let mut from_id = config
                .last_trade_id
                .get(&symbol)
                .map(|i| i + 1)
                .unwrap_or(0);
            for _ in 0..200 {
                let trades = self
                    .get(
                        "/api/v3/myTrades",
                        &[
                            ("symbol", symbol.clone()),
                            ("fromId", from_id.to_string()),
                            ("limit", "1000".into()),
                        ],
                    )
                    .await?;
                let list = trades.as_array().cloned().unwrap_or_default();
                for t in &list {
                    let Some(ts) = ms(&t["time"]) else { continue };
                    let id = t["id"].as_i64().unwrap_or(0);
                    let buyer = t["isBuyer"].as_bool().unwrap_or(false);
                    let sign = if buyer { 1.0 } else { -1.0 };
                    let mut legs = vec![
                        Leg::new(&base, sign * str_f64(&t["qty"])),
                        Leg::new(&quote, -sign * str_f64(&t["quoteQty"])),
                    ];
                    let fee = str_f64(&t["commission"]);
                    if fee > 0.0 {
                        legs.push(Leg::fee(
                            t["commissionAsset"].as_str().unwrap_or(&quote),
                            fee,
                        ));
                    }
                    let Some(kind) = kind_from_legs(&legs) else {
                        continue;
                    };
                    out.push(NewTx {
                        platform: "binance".into(),
                        external_id: format!("tr-{symbol}-{id}"),
                        ts,
                        kind,
                        eur_cents: (is_fiat(&quote) && quote == "EUR")
                            .then(|| (str_f64(&t["quoteQty"]) * 100.0).round() as i64),
                        legs,
                        label: format!("{} {symbol}", if buyer { "Achat" } else { "Vente" }),
                    });
                    config.last_trade_id.insert(symbol.clone(), id);
                    from_id = id + 1;
                }
                if list.len() < 1000 {
                    break;
                }
            }
        }
        config.history_until_ms = Some(now.timestamp_millis());
        out.sort_by_key(|t| t.ts);
        Ok(out)
    }
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Découpe [from, to] en fenêtres de `days` jours.
fn windows(
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    days: i64,
) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut out = Vec::new();
    let mut start = from;
    while start < to {
        let end = (start + Duration::days(days)).min(to);
        out.push((start, end));
        start = end + Duration::milliseconds(1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_like_binance_docs() {
        // Exemple de la documentation officielle Binance (HMAC SHA256).
        let c = Client::with_origin(
            &Config {
                api_key: "vmPUZE6mv9SD5VNHk4HlWFsOr6aKE2zvsw0MuIgwCIPy6utIco14y7Ju91duEh8A".into(),
                secret_key: "NhqPtmdSJYdKjVHjA7PZj4Mge3R5YNiP1e3UZjInClVN65XAbvqqM6A7H5fATj0j"
                    .into(),
                ..Default::default()
            },
            "http://localhost",
        )
        .unwrap();
        assert_eq!(
            c.sign("symbol=LTCBTC&side=BUY&type=LIMIT&timeInForce=GTC&quantity=1&price=0.1&recvWindow=5000&timestamp=1499827319559"),
            "c8db56825ae71d6d79447849e617115f4a920fa2acdcab2b053c4b2838bd6b71"
        );
    }

    #[test]
    fn splits_windows() {
        let a = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let w = windows(a, a + Duration::days(200), 89);
        assert_eq!(w.len(), 3);
        assert_eq!(w[2].1, a + Duration::days(200));
    }

    #[tokio::test]
    async fn reads_balances_and_history() {
        let mut server = mockito::Server::new_async().await;
        let key = mockito::Matcher::Regex("signature=[0-9a-f]{64}".into());
        server.mock("GET", "/api/v3/account").match_query(key.clone()).match_header("x-mbx-apikey", "k")
            .with_body(r#"{"balances":[{"asset":"BTC","free":"0.5","locked":"0.1"},{"asset":"LDETH","free":"2","locked":"0"}]}"#)
            .expect_at_least(1).create_async().await;
        server
            .mock("POST", "/sapi/v1/asset/get-funding-asset")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"[{"asset":"USDT","free":"10","locked":"0","freeze":"0"}]"#)
            .expect_at_least(1)
            .create_async()
            .await;
        server
            .mock("GET", "/sapi/v1/simple-earn/flexible/position")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"rows":[{"asset":"ETH","totalAmount":"1"}],"total":1}"#)
            .expect_at_least(1)
            .create_async()
            .await;
        server
            .mock("GET", "/sapi/v1/simple-earn/locked/position")
            .match_query(mockito::Matcher::Any)
            .with_status(403)
            .with_body("{}")
            .expect_at_least(1)
            .create_async()
            .await;
        server.mock("GET", "/sapi/v1/capital/deposit/hisrec").match_query(mockito::Matcher::Any)
            .with_body(r#"[{"id":"d1","amount":"0.1","coin":"BTC","network":"BTC","status":1,"insertTime":1704103200000,"txId":"x"}]"#).create_async().await;
        server.mock("GET", "/sapi/v1/capital/withdraw/history").match_query(mockito::Matcher::Any)
            .with_body(r#"[{"id":"w1","amount":"0.05","transactionFee":"0.0001","coin":"BTC","status":6,"applyTime":"2024-02-01 10:00:00","network":"BTC"}]"#).create_async().await;
        server
            .mock("GET", "/sapi/v1/fiat/payments")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"data":[]}"#)
            .create_async()
            .await;
        server.mock("GET", "/sapi/v1/convert/tradeFlow").match_query(mockito::Matcher::Any)
            .with_body(r#"{"list":[{"orderId":7,"orderStatus":"SUCCESS","fromAsset":"USDT","fromAmount":"10","toAsset":"ETH","toAmount":"0.005","createTime":1704103300000}]}"#).create_async().await;
        server.mock("GET", "/api/v3/exchangeInfo").match_query(mockito::Matcher::Any)
            .with_body(r#"{"symbols":[{"symbol":"BTCEUR","baseAsset":"BTC","quoteAsset":"EUR"},{"symbol":"DOGEEUR","baseAsset":"DOGE","quoteAsset":"EUR"}]}"#).create_async().await;
        server.mock("GET", "/api/v3/myTrades").match_query(mockito::Matcher::UrlEncoded("symbol".into(), "BTCEUR".into()))
            .with_body(r#"[{"symbol":"BTCEUR","id":42,"price":"40000","qty":"0.01","quoteQty":"400","commission":"0.4","commissionAsset":"EUR","time":1704103400000,"isBuyer":true}]"#).create_async().await;

        let mut config = Config {
            api_key: "k".into(),
            secret_key: "s".into(),
            ..Default::default()
        };
        let c = Client::with_origin(&config, &server.url()).unwrap();
        let b = c.balances().await.unwrap();
        assert!((b["BTC"] - 0.6).abs() < 1e-9);
        assert!((b["ETH"] - 3.0).abs() < 1e-9, "LDETH + Simple Earn");
        assert_eq!(b["USDT"], 10.0);
        let txs = c.history(&mut config, &BTreeSet::new()).await.unwrap();
        let kinds: Vec<TxKind> = txs.iter().map(|t| t.kind).collect();
        assert!(
            kinds.contains(&TxKind::Deposit)
                && kinds.contains(&TxKind::Withdrawal)
                && kinds.contains(&TxKind::Trade)
                && kinds.contains(&TxKind::Buy)
        );
        assert_eq!(config.last_trade_id["BTCEUR"], 42);
        assert!(config.history_until_ms.is_some());
        let buy = txs.iter().find(|t| t.kind == TxKind::Buy).unwrap();
        assert_eq!(buy.eur_cents, Some(400_00));
    }
}
