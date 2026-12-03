//! Cœur métier de Thunes.
//!
//! Ce crate ne dépend pas de Tauri : il contient le stockage chiffré
//! (SQLCipher + clé dérivée par Argon2id), le modèle de données et les
//! calculs patrimoniaux. Il est testable avec un simple `cargo test`.

pub mod analytics;
pub mod dvf;
pub mod error;
pub mod model;
pub mod realestate;
pub mod store;
pub mod vault;

pub use error::{Error, Result};
pub use store::Store;
