//! Commandes de synchronisation automatique (Coinbase, banques).
//!
//! Règle : on ne garde jamais le verrou du coffre pendant un appel réseau.
//! On lit la configuration, on relâche, on appelle l'API, puis on écrit.

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::model::{AccountKind, Link, LinkStatus, NewAccount, Provider};
use thunes_core::{Error, Result};
use thunes_sync::{SyncError, coinbase, enable_banking as eb};

use crate::AppState;

fn sync_err(e: SyncError) -> Error {
    Error::Invalid(e.to_string())
}

fn random_state() -> String {
    thunes_sync::jwt::nonce()
}

#[derive(Serialize)]
pub struct SyncReport {
    link_id: i64,
    label: String,
    ok: bool,
    message: String,
}

// ------------------------------------------------------------------ lecture

#[tauri::command]
pub fn list_links(state: State<'_, AppState>) -> Result<Vec<Link>> {
    state.with_store(|s| s.list_links())
}

#[tauri::command]
pub fn delete_link(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_link(id))
}

// ----------------------------------------------------------------- Coinbase

/// Vérifie la clé en lisant les soldes, puis enregistre la connexion.
#[tauri::command]
pub async fn add_coinbase(
    state: State<'_, AppState>,
    key_name: String,
    private_key: String,
) -> Result<SyncReport> {
    let config = coinbase::Config { key_name, private_key };
    let client = coinbase::Client::new(&config).map_err(sync_err)?;
    let snapshot = client.snapshot().await.map_err(sync_err)?;
    let json = serde_json::to_string(&config).expect("JSON");
    let link = state.with_store(|s| s.create_link(Provider::Coinbase, "Coinbase", &json))?;
    state.with_store(|s| apply_coinbase(s, &link, &snapshot))
}

fn apply_coinbase(s: &thunes_core::Store, link: &Link, snap: &coinbase::Snapshot) -> Result<SyncReport> {
    let account = s.upsert_linked_account(
        link.id,
        "portfolio",
        &NewAccount { name: "Coinbase".into(), institution: "Coinbase".into(), kind: AccountKind::Crypto },
    )?;
    s.set_valuation(account.id, Local::now().date_naive(), snap.total_cents, "coinbase")?;
    s.record_sync(link.id, LinkStatus::Active, None)?;
    let mut message = format!("{} actifs valorisés", snap.holdings.len() - snap.unpriced().len());
    let unpriced = snap.unpriced();
    if !unpriced.is_empty() {
        message.push_str(&format!(" · sans cours : {}", unpriced.join(", ")));
    }
    Ok(SyncReport { link_id: link.id, label: link.label.clone(), ok: true, message })
}

// ------------------------------------------------------------------ banques

#[derive(Serialize)]
pub struct BankSetup {
    redirect_urls: Vec<String>,
    aspsps: Vec<eb::Aspsp>,
}

/// Étape 1 : vérifie les identifiants Enable Banking et liste les banques françaises.
#[tauri::command]
pub async fn bank_setup(app_id: String, private_key: String) -> Result<BankSetup> {
    let client = eb::Client::new(&app_id, &private_key).map_err(sync_err)?;
    let app = client.application().await.map_err(sync_err)?;
    let aspsps = client.aspsps("FR").await.map_err(sync_err)?;
    Ok(BankSetup { redirect_urls: app.redirect_urls, aspsps })
}

#[derive(Deserialize)]
pub struct BankAuthorize {
    /// Connexion existante à renouveler, sinon une nouvelle est créée.
    link_id: Option<i64>,
    app_id: Option<String>,
    private_key: Option<String>,
    aspsp: Option<eb::Aspsp>,
    redirect_url: Option<String>,
}

#[derive(Serialize)]
pub struct BankAuthorizeResult {
    link_id: i64,
    url: String,
}

/// Étape 2 : démarre l'autorisation et renvoie l'URL de connexion à la banque.
#[tauri::command]
pub async fn bank_authorize(state: State<'_, AppState>, input: BankAuthorize) -> Result<BankAuthorizeResult> {
    let mut config = match input.link_id {
        Some(id) => serde_json::from_str::<eb::Config>(&state.with_store(|s| s.link_config(id))?)
            .map_err(|e| Error::Invalid(e.to_string()))?,
        None => {
            let aspsp = input.aspsp.ok_or_else(|| Error::Invalid("choisis une banque".into()))?;
            eb::Config {
                app_id: input.app_id.unwrap_or_default(),
                private_key: input.private_key.unwrap_or_default(),
                aspsp_name: aspsp.name,
                aspsp_country: aspsp.country,
                aspsp_max_consent: aspsp.maximum_consent_validity,
                redirect_url: input.redirect_url.unwrap_or_default(),
                ..Default::default()
            }
        }
    };
    let aspsp = eb::Aspsp {
        name: config.aspsp_name.clone(),
        country: config.aspsp_country.clone(),
        logo: None,
        maximum_consent_validity: config.aspsp_max_consent,
        psu_types: vec![],
    };
    let client = eb::Client::new(&config.app_id, &config.private_key).map_err(sync_err)?;
    let csrf = random_state();
    let url = client.start_auth(&aspsp, &config.redirect_url, &csrf).await.map_err(sync_err)?;
    config.pending_state = Some(csrf);
    let json = serde_json::to_string(&config).expect("JSON");

    let link_id = state.with_store(|s| match input.link_id {
        Some(id) => {
            s.set_link_config(id, &json, config.valid_until.as_deref())?;
            Ok(id)
        }
        None => Ok(s.create_link(Provider::EnableBanking, &config.aspsp_name, &json)?.id),
    })?;
    Ok(BankAuthorizeResult { link_id, url })
}

/// Étape 3 : l'utilisateur colle l'URL de retour ; on ouvre la session et on synchronise.
#[tauri::command]
pub async fn bank_complete(
    state: State<'_, AppState>,
    link_id: i64,
    redirected_url: String,
) -> Result<SyncReport> {
    let mut config: eb::Config = serde_json::from_str(&state.with_store(|s| s.link_config(link_id))?)
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let code = eb::code_from_redirect(&redirected_url, config.pending_state.as_deref()).map_err(sync_err)?;
    let client = eb::Client::new(&config.app_id, &config.private_key).map_err(sync_err)?;
    let session = client.create_session(&code).await.map_err(sync_err)?;
    config.session_id = Some(session.session_id);
    config.valid_until = session.valid_until;
    config.accounts = session.accounts;
    config.pending_state = None;
    let json = serde_json::to_string(&config).expect("JSON");
    state.with_store(|s| s.set_link_config(link_id, &json, config.valid_until.as_deref()))?;
    Ok(sync_one(&state, link_id).await)
}

/// Lit les soldes de tous les comptes d'une session bancaire.
async fn fetch_bank(config: &eb::Config) -> std::result::Result<Vec<(eb::BankAccount, i64)>, SyncError> {
    if config.session_id.is_none() {
        return Err(SyncError::Invalid("connexion inachevée : termine l'autorisation".into()));
    }
    if let Some(until) = config.valid_until.as_deref().and_then(|v| DateTime::parse_from_rfc3339(v).ok())
        && until < Utc::now() {
            return Err(SyncError::Expired);
        }
    let client = eb::Client::new(&config.app_id, &config.private_key)?;
    let mut out = Vec::new();
    for account in &config.accounts {
        let balances = client.balances(&account.uid).await?;
        if let Some((cents, currency)) = eb::pick_balance(&balances)
            && currency == "EUR" {
                out.push((account.clone(), cents));
            }
    }
    Ok(out)
}

// ------------------------------------------------------------ synchronisation

async fn sync_one(state: &State<'_, AppState>, id: i64) -> SyncReport {
    let read = state.with_store(|s| Ok((s.get_link(id)?, s.link_config(id)?)));
    let (link, config) = match read {
        Ok(x) => x,
        Err(e) => {
            return SyncReport { link_id: id, label: String::new(), ok: false, message: e.to_string() };
        }
    };

    let result: std::result::Result<Result<SyncReport>, SyncError> = match link.provider {
        Provider::Coinbase => async {
            let cfg: coinbase::Config = serde_json::from_str(&config)
                .map_err(|e| SyncError::Invalid(e.to_string()))?;
            let snap = coinbase::Client::new(&cfg)?.snapshot().await?;
            Ok(state.with_store(|s| apply_coinbase(s, &link, &snap)))
        }
        .await,
        Provider::EnableBanking => async {
            let cfg: eb::Config = serde_json::from_str(&config)
                .map_err(|e| SyncError::Invalid(e.to_string()))?;
            let balances = fetch_bank(&cfg).await?;
            Ok(state.with_store(|s| {
                let today = Local::now().date_naive();
                for (acc, cents) in &balances {
                    let a = s.upsert_linked_account(
                        link.id,
                        &acc.uid,
                        &NewAccount {
                            name: acc.display_name(),
                            institution: cfg.aspsp_name.clone(),
                            kind: acc.guess_kind(),
                        },
                    )?;
                    s.set_valuation(a.id, today, *cents, "banque")?;
                }
                s.record_sync(link.id, LinkStatus::Active, None)?;
                Ok(SyncReport {
                    link_id: link.id,
                    label: link.label.clone(),
                    ok: true,
                    message: format!("{} compte(s) mis à jour", balances.len()),
                })
            }))
        }
        .await,
    };

    let (status, message) = match result {
        Ok(Ok(report)) => return report,
        Ok(Err(e)) => (LinkStatus::Error, e.to_string()),
        Err(SyncError::Expired) => (LinkStatus::Expired, SyncError::Expired.to_string()),
        Err(e) => (LinkStatus::Error, e.to_string()),
    };
    let _ = state.with_store(|s| s.record_sync(id, status, Some(&message)));
    SyncReport { link_id: id, label: link.label, ok: false, message }
}

#[tauri::command]
pub async fn sync_link(state: State<'_, AppState>, id: i64) -> Result<SyncReport> {
    Ok(sync_one(&state, id).await)
}

/// Synchronise toutes les connexions actives (les expirées attendent une reconnexion).
#[tauri::command]
pub async fn sync_all(state: State<'_, AppState>) -> Result<Vec<SyncReport>> {
    let links = state.with_store(|s| s.list_links())?;
    let mut reports = Vec::new();
    for link in links.into_iter().filter(|l| l.status != LinkStatus::Expired) {
        reports.push(sync_one(&state, link.id).await);
    }
    Ok(reports)
}
