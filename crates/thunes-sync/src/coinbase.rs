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

const SERVICE: &str = "Coinbase";
pub const API_ORIGIN: &str = "https://api.coinbase.com";

/// Ce qui est stocké (chiffré) pour une connexion Coinbase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Nom de la clé, ex. « organizations/…/apiKeys/… » ou un identifiant.
    pub key_name: String,
    /// Clé privée : PEM EC ou Ed25519 en base64.
    pub private_key: String,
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
            return Err(SyncError::Invalid("le nom de la clé Coinbase est obligatoire".into()));
        }
        let host = url::Url::parse(origin)
            .ok()
            .and_then(|u| u.host_str().map(|h| match u.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            }))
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
                    x.as_ref().and_then(|a| a.value.parse::<f64>().ok()).unwrap_or(0.0)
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
        Err(SyncError::Parse { service: SERVICE, detail: "pagination sans fin".into() })
    }

    /// Nombre d'unités de chaque actif pour 1 €.
    pub async fn eur_rates(&self) -> Result<HashMap<String, f64>> {
        let rates: Rates = read_json(
            SERVICE,
            self.http
                .get(format!("{}/v2/exchange-rates", self.origin))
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

    pub async fn snapshot(&self) -> Result<Snapshot> {
        let balances = self.balances().await?;
        let rates = if balances.is_empty() { HashMap::new() } else { self.eur_rates().await? };
        Ok(valuate(balances, &rates))
    }
}

/// Valorise des quantités avec des taux « unités pour 1 € ».
pub fn valuate(balances: HashMap<String, f64>, eur_rates: &HashMap<String, f64>) -> Snapshot {
    let mut holdings: Vec<Holding> = balances
        .into_iter()
        .map(|(currency, amount)| {
            let rate = if currency == "EUR" { Some(1.0) } else { eur_rates.get(&currency).copied() };
            let value_cents = rate
                .filter(|r| *r > 0.0)
                .map(|r| (amount / r * 100.0).round() as i64);
            Holding { currency, amount, value_cents }
        })
        .collect();
    holdings.sort_by_key(|h| std::cmp::Reverse(h.value_cents.unwrap_or(0)));
    Snapshot { total_cents: holdings.iter().filter_map(|h| h.value_cents).sum(), holdings }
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
            .with_body(r#"{"accounts":[
                {"uuid":"3","currency":"eth","available_balance":{"value":"2","currency":"ETH"}}
            ],"has_next":false,"cursor":"","size":1}"#)
            .create_async()
            .await;
        let rates = server
            .mock("GET", "/v2/exchange-rates")
            .match_query(mockito::Matcher::UrlEncoded("currency".into(), "EUR".into()))
            .with_body(r#"{"data":{"currency":"EUR","rates":{"BTC":"0.00001","ETH":"0.0005"}}}"#)
            .create_async()
            .await;

        let config = Config { key_name: "my-key".into(), private_key: test_ec_pem() };
        let client = Client::with_origin(&config, &server.url()).unwrap();
        let s = client.snapshot().await.unwrap();

        page1.assert_async().await;
        page2.assert_async().await;
        rates.assert_async().await;
        assert_eq!(s.total_cents, 50_000_00 + 4_000_00);
        assert_eq!(s.holdings.len(), 2, "les soldes nuls sont ignorés");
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
        let config = Config { key_name: "k".into(), private_key: test_ec_pem() };
        let client = Client::with_origin(&config, &server.url()).unwrap();
        assert!(matches!(client.snapshot().await, Err(SyncError::Unauthorized { .. })));
    }
}
