//! Synchronisation automatique des comptes : Coinbase et banques françaises
//! (via Enable Banking). Ce crate ne fait que parler aux API ; l'écriture
//! dans le coffre est faite par l'application.

// Les montants en centimes s'écrivent 1_234_56 (euros_centimes).
#![allow(clippy::inconsistent_digit_grouping)]

pub mod binance;
pub mod coinbase;
pub mod enable_banking;
pub mod error;
pub mod fx;
pub mod jwt;
pub mod llm;
pub mod prices;
pub mod quotes;

pub use error::{Result, SyncError};

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("thunes/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("client HTTP")
}
