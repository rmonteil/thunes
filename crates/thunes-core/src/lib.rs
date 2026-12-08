//! Cœur métier de Thunes.
//!
//! Ce crate ne dépend pas de Tauri : il contient le stockage chiffré
//! (SQLCipher + clé dérivée par Argon2id), le modèle de données et les
//! calculs patrimoniaux. Il est testable avec un simple `cargo test`.

// Les montants en centimes s'écrivent 1_234_56 (euros_centimes).
#![allow(clippy::inconsistent_digit_grouping)]

pub mod analytics;
pub mod assistant;
pub mod bilan;
pub mod crypto;
pub mod demo;
pub mod deposits;
pub mod dossier;
pub mod dvf;
pub mod error;
pub mod finance;
pub mod freelance;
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
pub mod salary;
pub mod securities;
pub mod standing;
pub mod store;
pub mod system;
pub mod transmission;
pub mod vault;
pub mod vaults;

pub use error::{Error, Result};
pub use store::Store;
