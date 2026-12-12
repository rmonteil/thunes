//! Official-rates feed (`docs/rules.json` of the Thunes repository), validated
//! by `thunes_core::rules::feed` before anything uses it.

use crate::error::{Result, SyncError};

const SERVICE: &str = "dépôt Thunes (taux officiels)";

/// Downloads the feed's text.
pub async fn fetch(url: &str) -> Result<String> {
    let resp = crate::http_client()
        .get(url)
        .send()
        .await
        .map_err(|e| SyncError::Network {
            service: SERVICE,
            detail: e.to_string(),
        })?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| SyncError::Network {
        service: SERVICE,
        detail: e.to_string(),
    })?;
    if !(200..300).contains(&status) {
        return Err(SyncError::Http {
            service: SERVICE,
            status,
            detail: body.chars().take(300).collect(),
        });
    }
    Ok(body)
}
