//! Cryptos : historique des opérations sur toutes les plateformes (Coinbase,
//! Binance…), transferts entre plateformes, positions, plus-values et aide à
//! la déclaration française (article 150 VH bis du CGI, formulaire 2086).
//!
//! Le modèle est volontairement simple : une opération = une date, un type et
//! des « jambes » (actif, quantité signée). Un achat de 0,01 BTC pour 300 € a
//! deux jambes : +0,01 BTC et −300 EUR ; les frais sont des jambes marquées
//! `fee`.

pub mod csv;
pub mod prices;
pub mod tax;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::model::Cents;

/// Monnaies ayant cours légal : les échanger contre des cryptos est un achat
/// ou une cession ; tout le reste (stablecoins compris) est un actif numérique.
pub const FIAT: &[&str] = &[
    "EUR", "USD", "GBP", "CHF", "CAD", "AUD", "JPY", "TRY", "BRL", "PLN", "SEK", "NOK", "DKK",
    "CZK", "RON", "HUF",
];

pub fn is_fiat(asset: &str) -> bool {
    FIAT.contains(&asset)
}

/// Où se trouvent les cryptos : une plateforme, ou le portefeuille personnel
/// (clé USB, application…) quand on y a envoyé des fonds.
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
    /// Quantité signée : positive = reçue, négative = donnée.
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

/// « ldbtc » (épargne flexible Binance) → « BTC ».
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
    /// Monnaie → crypto.
    Buy,
    /// Crypto → monnaie : cession imposable.
    Sell,
    /// Crypto → crypto (stablecoins compris) : pas imposable.
    Trade,
    /// Crypto reçue depuis l'extérieur de la plateforme.
    Deposit,
    /// Crypto envoyée hors de la plateforme.
    Withdrawal,
    /// Staking, intérêts, parrainage, airdrop…
    Reward,
    /// Frais seuls.
    Fee,
    /// Paiement d'un bien ou service en crypto (carte Binance…) : cession imposable.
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

/// Ce que l'utilisateur dit d'un envoi ou d'une réception que Thunes n'a pas
/// pu relier à l'autre bout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Décidé par Thunes (transfert relié, sinon hypothèse prudente).
    #[default]
    Auto,
    /// Envoi vers / réception depuis un portefeuille à moi.
    Own,
    /// Réception : achat, salaire ou cadeau reçu ailleurs (prix d'acquisition saisi).
    External,
    /// Envoi : don à quelqu'un (cession à titre gratuit, non imposable).
    Gift,
    /// Envoi : paiement d'un bien ou d'un service (cession imposable).
    Payment,
    /// Envoi : perte, piratage, plateforme en faillite.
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

/// Opération lue dans un export ou une API, avant enregistrement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewTx {
    pub platform: String,
    /// Identifiant de la plateforme (ou calculé) : jamais deux fois la même opération.
    pub external_id: String,
    pub ts: DateTime<Utc>,
    pub kind: TxKind,
    pub legs: Vec<Leg>,
    /// Valeur de l'opération en euros, quand la plateforme la donne.
    pub eur_cents: Option<Cents>,
    pub label: String,
}

impl NewTx {
    /// Quantité nette par actif (frais compris).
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

/// Opération enregistrée dans le coffre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tx {
    pub id: i64,
    pub platform: String,
    /// « api » ou « csv ».
    pub source: String,
    pub external_id: String,
    pub ts: DateTime<Utc>,
    pub kind: TxKind,
    pub legs: Vec<Leg>,
    pub eur_cents: Option<Cents>,
    pub label: String,
    pub class: Class,
    /// Prix d'acquisition saisi pour une réception venue de l'extérieur ; pour une
    /// cession antérieure à 2019, prix d'acquisition retenu à l'époque.
    pub acq_cents: Option<Cents>,
    /// Valeur globale du portefeuille saisie à la main pour une cession.
    pub portfolio_cents: Option<Cents>,
    pub note: String,
}

/// Date en heure de Paris (une vente du 31/12 à 23 h 30 compte pour l'année qui se termine).
pub fn paris_date(ts: DateTime<Utc>) -> NaiveDate {
    use chrono::{Datelike, Duration, Weekday};
    let y = ts.year();
    // Heure d'été européenne : du dernier dimanche de mars au dernier dimanche d'octobre, 1 h UTC.
    let last_sunday = |m: u32| {
        let mut d = NaiveDate::from_ymd_opt(y, m, 31).expect("date");
        while d.weekday() != Weekday::Sun {
            d = d.pred_opt().expect("date");
        }
        d.and_hms_opt(1, 0, 0).expect("heure").and_utc()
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
    /// Actif principal envoyé ou reçu (pour les transferts).
    pub fn main_crypto(&self) -> Option<(String, f64)> {
        self.net()
            .into_iter()
            .filter(|(a, _)| !is_fiat(a))
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
}

/// Classe une opération à partir de ses jambes nettes (hors frais) quand
/// l'export ne le dit pas clairement.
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

/// Empreinte d'une opération pour reconnaître un doublon venu d'une autre source.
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
