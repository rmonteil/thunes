#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("clé d'API invalide : {0}")]
    Key(String),
    #[error("accès refusé par {service} : vérifie la clé d'API et ses droits ({detail})")]
    Unauthorized {
        service: &'static str,
        detail: String,
    },
    #[error("l'autorisation bancaire a expiré : reconnecte la banque")]
    Expired,
    #[error("{service} a répondu {status} : {detail}")]
    Http {
        service: &'static str,
        status: u16,
        detail: String,
    },
    #[error("impossible de joindre {service} : {detail}")]
    Network {
        service: &'static str,
        detail: String,
    },
    #[error("réponse inattendue de {service} : {detail}")]
    Parse {
        service: &'static str,
        detail: String,
    },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, SyncError>;

/// Transforme une réponse HTTP en JSON, ou en erreur lisible.
pub(crate) async fn read_json<T: serde::de::DeserializeOwned>(
    service: &'static str,
    resp: std::result::Result<reqwest::Response, reqwest::Error>,
) -> Result<T> {
    let resp = resp.map_err(|e| SyncError::Network {
        service,
        detail: e.to_string(),
    })?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| SyncError::Network {
        service,
        detail: e.to_string(),
    })?;
    if !status.is_success() {
        let detail: String = body.chars().take(300).collect();
        let lower = detail.to_ascii_lowercase();
        if lower.contains("expired_session")
            || lower.contains("session expired")
            || lower.contains("expired session")
        {
            return Err(SyncError::Expired);
        }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(SyncError::Unauthorized { service, detail });
        }
        return Err(SyncError::Http {
            service,
            status: status.as_u16(),
            detail,
        });
    }
    serde_json::from_str(&body).map_err(|e| SyncError::Parse {
        service,
        detail: e.to_string(),
    })
}

/// Convertit un montant décimal texte (« -1234.5 ») en centimes, sans passer par un flottant.
pub fn parse_cents(amount: &str) -> Option<i64> {
    let s = amount.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    if !int.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let int: i64 = if int.is_empty() { 0 } else { int.parse().ok()? };
    let mut f = frac.chars().chain(std::iter::repeat('0'));
    let d1 = f.next()?.to_digit(10)? as i64;
    let d2 = f.next()?.to_digit(10)? as i64;
    let d3 = f.next()?.to_digit(10)? as i64;
    let mut cents = int.checked_mul(100)? + d1 * 10 + d2 + if d3 >= 5 { 1 } else { 0 };
    if neg {
        cents = -cents;
    }
    Some(cents)
}

#[cfg(test)]
mod tests {
    use super::parse_cents;

    #[test]
    fn parses_amounts_exactly() {
        assert_eq!(parse_cents("1234.56"), Some(123_456));
        assert_eq!(parse_cents("1234.5"), Some(123_450));
        assert_eq!(parse_cents("1234"), Some(123_400));
        assert_eq!(parse_cents("-0.01"), Some(-1));
        assert_eq!(parse_cents("0.005"), Some(1));
        assert_eq!(parse_cents("+12.344"), Some(1_234));
        assert_eq!(parse_cents(".5"), Some(50));
        assert_eq!(parse_cents("abc"), None);
        assert_eq!(parse_cents(""), None);
        assert_eq!(parse_cents("1,5"), None);
    }
}
