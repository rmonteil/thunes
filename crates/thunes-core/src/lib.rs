//! Thunes business core.
//!
//! This crate does not depend on Tauri: it contains the encrypted storage
//! (SQLCipher + key derived with Argon2id), the data model and the
//! wealth computations. It can be tested with a plain `cargo test`.

// Amounts in cents are written 1_234_56 (euros_cents).
#![allow(clippy::inconsistent_digit_grouping)]

pub mod analytics;
pub mod assistant;
pub mod bilan;
pub mod cash_flow;
pub mod crypto;
pub mod death_cover;
pub mod demo;
pub mod deposits;
pub mod dossier;
pub mod dvf;
pub mod earners;
pub mod error;
pub mod exceptional;
pub mod finance;
pub mod freelance;
pub mod funding;
pub mod fx;
pub mod gaps;
pub mod history;
pub mod import;
pub mod joint;
pub mod ledger;
pub mod life_insurance;
pub mod loan;
pub mod loan_table;
pub mod model;
pub mod pace;
pub mod passive;
pub mod people;
pub mod projection;
pub mod projects;
pub mod realestate;
pub mod recap;
pub mod reconcile;
pub mod reminders;
pub mod retirement;
pub mod review;
pub mod rules;
pub mod salary;
pub mod securities;
pub mod standing;
pub mod store;
pub mod succession;
pub mod system;
pub mod transmission;
pub mod twoddoc;
pub mod vault;
pub mod vault_sync;
pub mod vaults;

pub use error::{Error, Result};
pub use store::Store;
