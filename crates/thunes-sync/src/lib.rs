//! Automatic account sync: Coinbase and French banks
//! (via Enable Banking). This crate only talks to the APIs; writing
//! to the vault is done by the application.

// Amounts in cents are written 1_234_56 (euros_cents).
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
pub mod rules;

pub use error::{Result, SyncError};

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("thunes/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("HTTP client")
}
