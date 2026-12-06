//! Coinbase : lecture des soldes avec une clé d'API CDP en lecture seule
//! (« View »), puis valorisation en euros avec les taux publics de Coinbase.
//!
//! - Soldes : `GET /api/v3/brokerage/accounts` (JWT signé, une signature par requête)
//! - Taux   : `GET /v2/exchange-rates?currency=EUR` (public), qui donne pour
//!   chaque actif le nombre d'unités pour 1 €.

use std::collections::HashMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{Result, SyncError, read_json};
use crate::jwt::{self, SigningKey};
use thunes_core::crypto::NewTx;

const SERVICE: &str = "Coinbase";
pub const API_ORIGIN: &str = "https://api.coinbase.com";

/// Ce qui est stocké (chiffré) pour une connexion Coinbase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Nom de la clé, ex. « organizations/…/apiKeys/… » ou un identifiant.
    pub key_name: String,
    /// Clé privée : PEM EC ou Ed25519 en base64.
    pub private_key: String,
    /// Dernière lecture complète de l'historique des transactions.
    #[serde(default)]
    pub history_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Holding {
    pub currency: String,
    /// Quantité détenue (disponible + bloquée).
    pub amount: f64,
    /// Valeur en centimes d'euro, absente si aucun taux n'est connu.
    pub value_cents: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Snapshot {
    pub total_cents: i64,
    pub holdings: Vec<Holding>,
}

impl Snapshot {
    /// Actifs détenus qu'on n'a pas pu valoriser.
    pub fn unpriced(&self) -> Vec<&str> {
        self.holdings
            .iter()
            .filter(|h| h.value_cents.is_none())
            .map(|h| h.currency.as_str())
            .collect()
    }
}

#[derive(Deserialize)]
struct Amount {
    value: String,
}

#[derive(Deserialize)]
struct RemoteAccount {
    currency: String,
    available_balance: Option<Amount>,
    hold: Option<Amount>,
}

#[derive(Deserialize)]
struct AccountsPage {
    #[serde(default)]
    accounts: Vec<RemoteAccount>,
    #[serde(default)]
    has_next: bool,
    #[serde(default)]
    cursor: String,
}

#[derive(Deserialize)]
struct RatesData {
    rates: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Rates {
    data: RatesData,
}

pub struct Client {
    http: reqwest::Client,
    origin: String,
    host: String,
    key_name: String,
    key: SigningKey,
}

impl Client {
    pub fn new(config: &Config) -> Result<Self> {
        Self::with_origin(config, API_ORIGIN)
    }

    pub fn with_origin(config: &Config, origin: &str) -> Result<Self> {
        let key_name = config.key_name.trim().to_string();
        if key_name.is_empty() {
            return Err(SyncError::Invalid(
                "le nom de la clé Coinbase est obligatoire".into(),
            ));
        }
        let host = url::Url::parse(origin)
            .ok()
            .and_then(|u| {
                u.host_str().map(|h| match u.port() {
                    Some(p) => format!("{h}:{p}"),
                    None => h.to_string(),
                })
            })
            .ok_or_else(|| SyncError::Invalid("adresse d'API invalide".into()))?;
        Ok(Self {
            http: crate::http_client(),
            origin: origin.trim_end_matches('/').to_string(),
            host,
            key_name,
            key: SigningKey::coinbase(&config.private_key)?,
        })
    }

    fn bearer(&self, method: &str, path: &str) -> Result<String> {
        let now = Utc::now().timestamp();
        let claims = json!({
            "sub": self.key_name,
            "iss": "cdp",
            "nbf": now,
            "exp": now + 120,
            "uri": format!("{method} {}{path}", self.host),
        });
        let header = json!({ "kid": self.key_name, "nonce": jwt::nonce() });
        jwt::encode(&self.key, header, &claims)
    }

    /// Soldes non nuls, regroupés par actif.
    pub async fn balances(&self) -> Result<HashMap<String, f64>> {
        const PATH: &str = "/api/v3/brokerage/accounts";
        let mut out: HashMap<String, f64> = HashMap::new();
        let mut cursor = String::new();
        for _ in 0..50 {
            let mut req = self
                .http
                .get(format!("{}{PATH}", self.origin))
                .bearer_auth(self.bearer("GET", PATH)?)
                .query(&[("limit", "250")]);
            if !cursor.is_empty() {
                req = req.query(&[("cursor", cursor.as_str())]);
            }
            let page: AccountsPage = read_json(SERVICE, req.send().await).await?;
            for a in page.accounts {
                let qty = |x: &Option<Amount>| {
                    x.as_ref()
                        .and_then(|a| a.value.parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                let amount = qty(&a.available_balance) + qty(&a.hold);
                if amount != 0.0 {
                    *out.entry(a.currency.to_uppercase()).or_default() += amount;
                }
            }
            if !page.has_next || page.cursor.is_empty() {
                return Ok(out);
            }
            cursor = page.cursor;
        }
        Err(SyncError::Parse {
            service: SERVICE,
            detail: "pagination sans fin".into(),
        })
    }

    /// Nombre d'unités de chaque actif pour 1 €.
    pub async fn eur_rates(&self) -> Result<HashMap<String, f64>> {
        eur_rates_at(&self.http, &self.origin).await
    }

    pub async fn snapshot(&self) -> Result<Snapshot> {
        let balances = self.balances().await?;
        let rates = if balances.is_empty() {
            HashMap::new()
        } else {
            self.eur_rates().await?
        };
        Ok(valuate(balances, &rates))
    }
}

impl Client {
    /// GET signé sur l'API v2 (le JWT porte le chemin sans la requête).
    async fn get_v2(&self, path_and_query: &str) -> Result<serde_json::Value> {
        let path = path_and_query.split('?').next().unwrap_or(path_and_query);
        read_json(
            SERVICE,
            self.http
                .get(format!("{}{path_and_query}", self.origin))
                .bearer_auth(self.bearer("GET", path)?)
                .send()
                .await,
        )
        .await
    }

    /// Suit la pagination v2 (`pagination.next_uri`).
    async fn all_v2(&self, first: &str) -> Result<Vec<serde_json::Value>> {
        let mut out = Vec::new();
        let mut next = Some(first.to_string());
        let mut pages = 0;
        while let Some(uri) = next.take() {
            let v = self.get_v2(&uri).await?;
            out.extend(v["data"].as_array().cloned().unwrap_or_default());
            next = v["pagination"]["next_uri"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(String::from);
            pages += 1;
            if pages > 500 {
                return Err(SyncError::Parse {
                    service: SERVICE,
                    detail: "pagination sans fin".into(),
                });
            }
        }
        Ok(out)
    }

    /// Tout l'historique des transactions (API v2), converti en opérations Thunes.
    pub async fn history(&self) -> Result<Vec<NewTx>> {
        let accounts = self.all_v2("/v2/accounts?limit=100").await?;
        let mut raw = Vec::new();
        for a in &accounts {
            let Some(id) = a["id"].as_str() else { continue };
            let currency = a["currency"]["code"]
                .as_str()
                .or_else(|| a["currency"].as_str())
                .unwrap_or("")
                .to_uppercase();
            // Portefeuilles jamais utilisés : solde nul et aucune mise à jour depuis leur création.
            if a["balance"]["amount"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0)
                == 0.0
                && a["created_at"] == a["updated_at"]
            {
                continue;
            }
            for t in self
                .all_v2(&format!("/v2/accounts/{id}/transactions?limit=100"))
                .await?
            {
                raw.push((currency.clone(), t));
            }
        }
        Ok(history_from_v2(&raw))
    }
}

/// Transforme les transactions v2 (une par portefeuille) en opérations : les
/// conversions et ordres « Advanced Trade » sont regroupés par identifiant.
pub fn history_from_v2(raw: &[(String, serde_json::Value)]) -> Vec<NewTx> {
    use std::collections::BTreeMap;
    use thunes_core::crypto::{Leg, TxKind, is_fiat, kind_from_legs, normalize_asset};
    let num = |v: &serde_json::Value| {
        v.as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let mut out = Vec::new();
    type Group = (chrono::DateTime<Utc>, Vec<Leg>, Option<i64>, String);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for (_, t) in raw {
        if t["status"].as_str().is_some_and(|s| s != "completed") {
            continue;
        }
        let Some(ts) = t["created_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
        else {
            continue;
        };
        let ty = t["type"].as_str().unwrap_or("").to_lowercase();
        let asset = normalize_asset(t["amount"]["currency"].as_str().unwrap_or(""));
        let qty = num(&t["amount"]["amount"]);
        let native_cur = t["native_amount"]["currency"]
            .as_str()
            .unwrap_or("EUR")
            .to_uppercase();
        let native = num(&t["native_amount"]["amount"]).abs();
        let eur = (native_cur == "EUR").then(|| (native * 100.0).round() as i64);
        let id = t["id"].as_str().unwrap_or("").to_string();
        let title = t["details"]["title"]
            .as_str()
            .or_else(|| t["description"].as_str())
            .unwrap_or(&ty)
            .to_string();
        let group_key = match ty.as_str() {
            "trade" => t["trade"]["id"].as_str().map(|g| format!("trade-{g}")),
            "advanced_trade_fill" => t["advanced_trade_fill"]["order_id"]
                .as_str()
                .map(|g| format!("atf-{g}")),
            _ => None,
        };
        if let Some(key) = group_key {
            let e = groups
                .entry(key)
                .or_insert((ts, vec![], None, title.clone()));
            e.0 = e.0.min(ts);
            e.1.push(Leg::new(&asset, qty));
            if e.2.is_none() && !is_fiat(&asset) {
                e.2 = eur;
            }
            continue;
        }
        if is_fiat(&asset) || qty == 0.0 {
            continue;
        }
        let (kind, legs) = match ty.as_str() {
            "buy" => (
                TxKind::Buy,
                vec![Leg::new(&asset, qty.abs()), Leg::new(&native_cur, -native)],
            ),
            "sell" => (
                TxKind::Sell,
                vec![Leg::new(&asset, -qty.abs()), Leg::new(&native_cur, native)],
            ),
            "send" | "receive" | "transfer" | "tx" if qty < 0.0 => {
                (TxKind::Withdrawal, vec![Leg::new(&asset, qty)])
            }
            "send" | "receive" | "transfer" | "tx" => {
                (TxKind::Deposit, vec![Leg::new(&asset, qty)])
            }
            k if [
                "reward",
                "interest",
                "inflation",
                "earn",
                "airdrop",
                "incentive",
                "staking_reward",
            ]
            .iter()
            .any(|w| k.contains(w))
                && qty > 0.0 =>
            {
                (TxKind::Reward, vec![Leg::new(&asset, qty)])
            }
            _ => continue, // mouvements internes (pro, exchange, staking_transfer…)
        };
        out.push(NewTx {
            platform: "coinbase".into(),
            external_id: id,
            ts,
            kind,
            legs,
            eur_cents: eur,
            label: title,
        });
    }
    for (key, (ts, legs, eur, title)) in groups {
        let Some(kind) = kind_from_legs(&legs) else {
            continue;
        };
        let eur = legs
            .iter()
            .find(|l| l.asset == "EUR")
            .map(|l| (l.qty.abs() * 100.0).round() as i64)
            .or(eur);
        out.push(NewTx {
            platform: "coinbase".into(),
            external_id: key,
            ts,
            kind,
            legs,
            eur_cents: eur,
            label: title,
        });
    }
    out.sort_by_key(|t| t.ts);
    out
}

/// Taux publics de Coinbase (sans clé) : nombre d'unités de chaque actif pour 1 €.
pub async fn public_eur_rates() -> Result<HashMap<String, f64>> {
    eur_rates_at(&crate::http_client(), API_ORIGIN).await
}

async fn eur_rates_at(http: &reqwest::Client, origin: &str) -> Result<HashMap<String, f64>> {
    let rates: Rates = read_json(
        SERVICE,
        http.get(format!("{origin}/v2/exchange-rates"))
            .query(&[("currency", "EUR")])
            .send()
            .await,
    )
    .await?;
    Ok(rates
        .data
        .rates
        .into_iter()
        .filter_map(|(k, v)| Some((k.to_uppercase(), v.parse::<f64>().ok()?)))
        .collect())
}

/// Valorise des quantités avec des taux « unités pour 1 € ».
pub fn valuate(balances: HashMap<String, f64>, eur_rates: &HashMap<String, f64>) -> Snapshot {
    let mut holdings: Vec<Holding> = balances
        .into_iter()
        .map(|(currency, amount)| {
            let rate = if currency == "EUR" {
                Some(1.0)
            } else {
                eur_rates.get(&currency).copied()
            };
            let value_cents = rate
                .filter(|r| *r > 0.0)
                .map(|r| (amount / r * 100.0).round() as i64);
            Holding {
                currency,
                amount,
                value_cents,
            }
        })
        .collect();
    holdings.sort_by_key(|h| std::cmp::Reverse(h.value_cents.unwrap_or(0)));
    Snapshot {
        total_cents: holdings.iter().filter_map(|h| h.value_cents).sum(),
        holdings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jwt::tests::test_ec_pem;

    #[test]
    fn valuates_with_rates() {
        let balances = HashMap::from([
            ("BTC".to_string(), 0.5),
            ("EUR".to_string(), 12.34),
            ("OBSCURE".to_string(), 100.0),
        ]);
        // 1 € = 0.00001 BTC  =>  1 BTC = 100 000 €
        let rates = HashMap::from([("BTC".to_string(), 0.00001)]);
        let s = valuate(balances, &rates);
        assert_eq!(s.total_cents, 50_000_00 + 12_34);
        assert_eq!(s.holdings[0].currency, "BTC");
        assert_eq!(s.unpriced(), vec!["OBSCURE"]);
    }

    #[tokio::test]
    async fn fetches_paginated_balances_and_rates() {
        let mut server = mockito::Server::new_async().await;
        let page1 = server
            .mock("GET", "/api/v3/brokerage/accounts")
            .match_query(mockito::Matcher::UrlEncoded("limit".into(), "250".into()))
            .match_header("authorization", mockito::Matcher::Regex("^Bearer .+\\..+\\..+$".into()))
            .with_body(r#"{"accounts":[
                {"uuid":"1","currency":"BTC","available_balance":{"value":"0.4","currency":"BTC"},"hold":{"value":"0.1","currency":"BTC"}},
                {"uuid":"2","currency":"USDC","available_balance":{"value":"0","currency":"USDC"},"hold":{"value":"0","currency":"USDC"}}
            ],"has_next":true,"cursor":"abc","size":2}"#)
            .create_async()
            .await;
        let page2 = server
            .mock("GET", "/api/v3/brokerage/accounts")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("limit".into(), "250".into()),
                mockito::Matcher::UrlEncoded("cursor".into(), "abc".into()),
            ]))
            .with_body(
                r#"{"accounts":[
                {"uuid":"3","currency":"eth","available_balance":{"value":"2","currency":"ETH"}}
            ],"has_next":false,"cursor":"","size":1}"#,
            )
            .create_async()
            .await;
        let rates = server
            .mock("GET", "/v2/exchange-rates")
            .match_query(mockito::Matcher::UrlEncoded(
                "currency".into(),
                "EUR".into(),
            ))
            .with_body(r#"{"data":{"currency":"EUR","rates":{"BTC":"0.00001","ETH":"0.0005"}}}"#)
            .create_async()
            .await;

        let config = Config {
            key_name: "my-key".into(),
            private_key: test_ec_pem(),
            history_at: None,
        };
        let client = Client::with_origin(&config, &server.url()).unwrap();
        let s = client.snapshot().await.unwrap();

        page1.assert_async().await;
        page2.assert_async().await;
        rates.assert_async().await;
        assert_eq!(s.total_cents, 50_000_00 + 4_000_00);
        assert_eq!(s.holdings.len(), 2, "les soldes nuls sont ignorés");
    }

    #[test]
    fn groups_v2_transactions() {
        let raw: Vec<(String, serde_json::Value)> = vec![
            (
                "BTC".into(),
                serde_json::json!({"id":"a","type":"buy","status":"completed","amount":{"amount":"0.01","currency":"BTC"},"native_amount":{"amount":"400.00","currency":"EUR"},"created_at":"2021-01-01T10:00:00Z"}),
            ),
            (
                "BTC".into(),
                serde_json::json!({"id":"b","type":"trade","status":"completed","amount":{"amount":"-0.002","currency":"BTC"},"native_amount":{"amount":"-80.00","currency":"EUR"},"created_at":"2021-02-01T10:00:00Z","trade":{"id":"T1"}}),
            ),
            (
                "ETH".into(),
                serde_json::json!({"id":"c","type":"trade","status":"completed","amount":{"amount":"0.05","currency":"ETH"},"native_amount":{"amount":"80.00","currency":"EUR"},"created_at":"2021-02-01T10:00:01Z","trade":{"id":"T1"}}),
            ),
            (
                "BTC".into(),
                serde_json::json!({"id":"d","type":"send","status":"completed","amount":{"amount":"-0.001","currency":"BTC"},"native_amount":{"amount":"-40.00","currency":"EUR"},"created_at":"2021-03-01T10:00:00Z"}),
            ),
            (
                "EUR".into(),
                serde_json::json!({"id":"e","type":"fiat_deposit","status":"completed","amount":{"amount":"100","currency":"EUR"},"native_amount":{"amount":"100","currency":"EUR"},"created_at":"2021-03-02T10:00:00Z"}),
            ),
            (
                "ETH".into(),
                serde_json::json!({"id":"f","type":"staking_reward","status":"completed","amount":{"amount":"0.0001","currency":"ETH"},"native_amount":{"amount":"0.2","currency":"EUR"},"created_at":"2021-04-01T10:00:00Z"}),
            ),
        ];
        let txs = history_from_v2(&raw);
        use thunes_core::crypto::TxKind;
        let kinds: Vec<TxKind> = txs.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TxKind::Buy,
                TxKind::Trade,
                TxKind::Withdrawal,
                TxKind::Reward
            ]
        );
        assert_eq!(txs[1].legs.len(), 2);
        assert_eq!(txs[0].eur_cents, Some(400_00));
    }

    #[tokio::test]
    async fn reports_unauthorized() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/api/v3/brokerage/accounts")
            .match_query(mockito::Matcher::Any)
            .with_status(401)
            .with_body("Unauthorized")
            .create_async()
            .await;
        let config = Config {
            key_name: "k".into(),
            private_key: test_ec_pem(),
            history_at: None,
        };
        let client = Client::with_origin(&config, &server.url()).unwrap();
        assert!(matches!(
            client.snapshot().await,
            Err(SyncError::Unauthorized { .. })
        ));
    }
}
