//! Automatic sync commands (Coinbase, banks).
//!
//! Rule: never hold the vault lock during a network call.
//! Read the configuration, release, call the API, then write.

use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::model::{AccountKind, Link, LinkStatus, NewAccount, Provider};
use thunes_core::store::{BankOp, Draft};
use thunes_core::{Error, Result};
use thunes_sync::{SyncError, binance, coinbase, enable_banking as eb};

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
    pub(crate) label: String,
    pub(crate) ok: bool,
    message: String,
}

// ------------------------------------------------------------------ reading

#[tauri::command(async)]
pub fn list_links(state: State<'_, AppState>) -> Result<Vec<Link>> {
    state.with_reader(|s| s.list_links())
}

#[tauri::command(async)]
pub fn delete_link(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| {
        s.delete_draft(&history_draft_kind(id))?;
        s.delete_link(id)
    })
}

// ----------------------------------------------------------------- Coinbase

/// Checks the key by reading the balances, then saves the connection and reads the history.
#[tauri::command]
pub async fn add_coinbase(
    state: State<'_, AppState>,
    key_name: String,
    private_key: String,
) -> Result<SyncReport> {
    let config = coinbase::Config {
        key_name,
        private_key,
        history_at: None,
    };
    let client = coinbase::Client::new(&config).map_err(sync_err)?;
    let snapshot = client.snapshot().await.map_err(sync_err)?;
    let json = serde_json::to_string(&config).expect("JSON");
    let link = state.with_store(|s| s.create_link(Provider::Coinbase, "Coinbase", &json))?;
    state.with_store(|s| apply_snapshot(s, &link, &snapshot, "Coinbase", "coinbase"))?;
    Ok(sync_one(&state, link.id, History::Full).await)
}

/// Checks the Binance key (read-only), then saves the connection and reads the history.
#[tauri::command]
pub async fn add_binance(
    state: State<'_, AppState>,
    api_key: String,
    secret_key: String,
) -> Result<SyncReport> {
    let config = binance::Config {
        api_key,
        secret_key,
        ..Default::default()
    };
    let client = binance::Client::new(&config).map_err(sync_err)?;
    let balances = client.balances().await.map_err(sync_err)?;
    let rates = coinbase::public_eur_rates().await.map_err(sync_err)?;
    let snapshot = coinbase::valuate(balances, &rates);
    let json = serde_json::to_string(&config).expect("JSON");
    let link = state.with_store(|s| s.create_link(Provider::Binance, "Binance", &json))?;
    state.with_store(|s| apply_snapshot(s, &link, &snapshot, "Binance", "binance"))?;
    Ok(sync_one(&state, link.id, History::Full).await)
}

/// Total value of the platform account, at today's prices.
fn apply_snapshot(
    s: &thunes_core::Store,
    link: &Link,
    snap: &coinbase::Snapshot,
    name: &str,
    source: &str,
) -> Result<SyncReport> {
    let account = s.upsert_linked_account(
        link.id,
        "portfolio",
        &NewAccount {
            name: name.into(),
            institution: name.into(),
            kind: AccountKind::Crypto,
        },
    )?;
    s.set_valuation(
        account.id,
        Local::now().date_naive(),
        snap.total_cents,
        source,
    )?;
    // Quantities per token, to compare them with the history in « Mes cryptos ».
    crate::crypto::save_api_balances(
        s,
        source,
        &snap
            .holdings
            .iter()
            .map(|h| (h.currency.clone(), h.amount))
            .collect::<Vec<_>>(),
    )?;
    s.record_sync(link.id, LinkStatus::Active, None)?;
    let mut message = format!(
        "{} actifs valorisés",
        snap.holdings.len() - snap.unpriced().len()
    );
    let unpriced = snap.unpriced();
    if !unpriced.is_empty() {
        message.push_str(&format!(" · sans cours : {}", unpriced.join(", ")));
    }
    Ok(SyncReport {
        link_id: link.id,
        label: link.label.clone(),
        ok: true,
        message,
    })
}

/// Adds the history read from the API to the crypto portfolio; returns a summary.
fn save_history(
    s: &thunes_core::Store,
    platform: &str,
    txs: &[thunes_core::crypto::NewTx],
) -> Result<String> {
    let r = s.save_crypto_txs(platform, "api", txs)?;
    Ok(if r.added > 0 {
        format!(" · {} opération(s) ajoutée(s) à l'historique", r.added)
    } else {
        String::new()
    })
}

// -------------------------------------------------------------------- banks

#[derive(Serialize)]
pub struct BankSetup {
    redirect_urls: Vec<String>,
    aspsps: Vec<eb::Aspsp>,
}

/// Step 1: checks the Enable Banking credentials and lists French banks.
#[tauri::command]
pub async fn bank_setup(app_id: String, private_key: String) -> Result<BankSetup> {
    let client = eb::Client::new(&app_id, &private_key).map_err(sync_err)?;
    let app = client.application().await.map_err(sync_err)?;
    let aspsps = client.aspsps("FR").await.map_err(sync_err)?;
    Ok(BankSetup {
        redirect_urls: app.redirect_urls,
        aspsps,
    })
}

#[derive(Deserialize)]
pub struct BankAuthorize {
    /// Existing connection to renew; otherwise a new one is created.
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

/// Step 2: starts the authorization and returns the bank login URL.
#[tauri::command]
pub async fn bank_authorize(
    state: State<'_, AppState>,
    input: BankAuthorize,
) -> Result<BankAuthorizeResult> {
    let mut config = match input.link_id {
        Some(id) => serde_json::from_str::<eb::Config>(&state.with_store(|s| s.link_config(id))?)
            .map_err(|e| Error::Invalid(e.to_string()))?,
        None => {
            let aspsp = input
                .aspsp
                .ok_or_else(|| Error::Invalid("choisis une banque".into()))?;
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
    let url = client
        .start_auth(&aspsp, &config.redirect_url, &csrf)
        .await
        .map_err(sync_err)?;
    config.pending_state = Some(csrf);
    let json = serde_json::to_string(&config).expect("JSON");

    let link_id = state.with_store(|s| match input.link_id {
        Some(id) => {
            s.set_link_config(id, &json, config.valid_until.as_deref())?;
            Ok(id)
        }
        None => Ok(s
            .create_link(Provider::EnableBanking, &config.aspsp_name, &json)?
            .id),
    })?;
    Ok(BankAuthorizeResult { link_id, url })
}

/// Step 3: the user pastes the redirect URL; we open the session and sync.
#[tauri::command]
pub async fn bank_complete(
    state: State<'_, AppState>,
    link_id: i64,
    redirected_url: String,
) -> Result<SyncReport> {
    let mut config: eb::Config =
        serde_json::from_str(&state.with_store(|s| s.link_config(link_id))?)
            .map_err(|e| Error::Invalid(e.to_string()))?;
    let code = eb::code_from_redirect(&redirected_url, config.pending_state.as_deref())
        .map_err(sync_err)?;
    let client = eb::Client::new(&config.app_id, &config.private_key).map_err(sync_err)?;
    let session = client.create_session(&code).await.map_err(sync_err)?;
    config.session_id = Some(session.session_id);
    config.valid_until = session.valid_until;
    config.accounts = session.accounts;
    config.pending_state = None;
    let json = serde_json::to_string(&config).expect("JSON");
    state.with_store(|s| s.set_link_config(link_id, &json, config.valid_until.as_deref()))?;
    // First connection: fetch all available history.
    Ok(sync_one(&state, link_id, History::Full).await)
}

/// How far back to fetch transactions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum History {
    /// Full history on the first run, then only the last few days.
    Auto,
    /// All available history, on demand.
    Full,
}

/// What the bank returned for one account.
struct AccountFetch {
    account: eb::BankAccount,
    balance: Option<i64>,
    /// Account currency (EUR, USD…).
    currency: String,
    /// Transactions, or the error hit while reading them (balances remain valid).
    transactions: std::result::Result<eb::Fetched, String>,
    /// The fetch requested the full history.
    full: bool,
}

/// Overlap of the regular fetch, to catch transactions
/// booked a few days late.
const OVERLAP_DAYS: u64 = 10;

/// Reads the balances and transactions of every account in a bank session.
async fn fetch_bank(
    config: &eb::Config,
    mode: History,
    skip: &[String],
) -> std::result::Result<Vec<AccountFetch>, SyncError> {
    if config.session_id.is_none() {
        return Err(SyncError::Invalid(
            "connexion inachevée : termine l'autorisation".into(),
        ));
    }
    if let Some(until) = config
        .valid_until
        .as_deref()
        .and_then(|v| DateTime::parse_from_rfc3339(v).ok())
        && until < Utc::now()
    {
        return Err(SyncError::Expired);
    }
    let client = eb::Client::new(&config.app_id, &config.private_key)?;
    let mut out = Vec::new();
    // Ignored accounts (cards, user's choice) are not even queried.
    // Accounts left unchecked for this sync only are skipped too.
    for account in config
        .accounts
        .iter()
        .filter(|a| config.is_followed(a) && !skip.contains(&a.uid))
    {
        let balances = client.balances(&account.uid).await?;
        // Foreign-currency account: tracked in its currency (converted to euros at the ECB rate).
        let (balance, currency) = match eb::pick_balance(&balances) {
            Some((cents, currency)) => (Some(cents), currency),
            None => (
                None,
                account
                    .currency
                    .clone()
                    .unwrap_or_else(|| "EUR".into())
                    .to_ascii_uppercase(),
            ),
        };
        if !thunes_core::fx::is_known(&currency) {
            continue; // currency not published by the ECB: cannot be converted
        }
        let state = config
            .history
            .get(&account.uid)
            .cloned()
            .unwrap_or_default();
        let full = mode == History::Full || !state.full_done || state.full_pending;
        let since: Option<NaiveDate> = if full {
            None
        } else {
            Some(
                state
                    .newest
                    .unwrap_or_else(|| Local::now().date_naive() - Days::new(90))
                    .checked_sub_days(Days::new(OVERLAP_DAYS))
                    .unwrap_or_default(),
            )
        };
        let transactions = match client.transactions(&account.uid, since).await {
            Ok(f) => Ok(f),
            Err(SyncError::Expired) => return Err(SyncError::Expired),
            Err(e) => Err(e.to_string()),
        };
        out.push(AccountFetch {
            account: account.clone(),
            balance,
            currency,
            transactions,
            full,
        });
    }
    Ok(out)
}

/// Saves balances and transactions; updates the history state in `cfg`.
fn apply_bank(
    s: &thunes_core::Store,
    link: &Link,
    cfg: &mut eb::Config,
    fetched: Vec<AccountFetch>,
) -> Result<SyncReport> {
    let today = Local::now().date_naive();
    let (mut accounts, mut added, mut linked) = (0, 0, 0);
    let mut oldest: Option<NaiveDate> = None;
    let mut problems: Vec<String> = Vec::new();
    for f in fetched {
        let mut kind = f.account.guess_kind();
        if thunes_core::fx::is_foreign(&f.currency) && !thunes_core::fx::allows_currency(kind) {
            kind = if kind.is_cash() {
                AccountKind::OtherSavingsAccount
            } else {
                AccountKind::CurrentAccount
            };
        }
        let mut a = s.upsert_linked_account(
            link.id,
            &f.account.uid,
            &NewAccount {
                name: f.account.display_name(),
                institution: cfg.aspsp_name.clone(),
                kind,
            },
        )?;
        if a.currency != f.currency {
            // The bank is authoritative: the amounts it sends are in this currency.
            a = s.set_account_currency(a.id, &f.currency, false)?;
        }
        if let Some(cents) = f.balance {
            s.set_valuation(a.id, today, cents, "banque")?;
            accounts += 1;
        }
        let state = cfg.history.entry(f.account.uid.clone()).or_default();
        match f.transactions {
            Err(e) => problems.push(format!(
                "{} : opérations non lues ({e})",
                f.account.display_name()
            )),
            Ok(fetched) => {
                let ops: Vec<BankOp> = fetched
                    .transactions
                    .into_iter()
                    .filter(|t| t.currency.eq_ignore_ascii_case(&a.currency))
                    .map(|t| BankOp {
                        external_id: t.external_id,
                        date: t.date,
                        value_date: t.value_date,
                        label: t.label,
                        counterparty: t.counterparty,
                        amount_cents: t.amount_cents,
                    })
                    .collect();
                let r = s.save_bank_operations(a.id, &ops)?;
                added += r.added;
                linked += r.linked;
                state.newest = state.newest.max(r.newest);
                state.oldest = match (state.oldest, r.oldest) {
                    (Some(x), Some(y)) => Some(x.min(y)),
                    (x, y) => x.or(y),
                };
                if f.full {
                    state.full_pending = false;
                    if fetched.truncated {
                        problems.push(format!(
                            "{} : historique tronqué (trop de pages)",
                            f.account.display_name()
                        ));
                    } else {
                        state.full_done = true;
                        state.full_at = Some(Utc::now().to_rfc3339());
                    }
                }
                if let Some(o) = state.oldest {
                    oldest = Some(oldest.map_or(o, |x: NaiveDate| x.min(o)));
                }
                // Balance for past months, rebuilt from the transactions.
                if state.full_done
                    && let (Some(o), Some(balance)) = (state.oldest, f.balance)
                    && a.kind != AccountKind::RealEstate
                {
                    s.rebuild_balance_history(a.id, balance, today, o - Days::new(1))?;
                }
            }
        }
    }
    // Ignored accounts already present (e.g. cards imported before this option): removed.
    let mut removed = 0;
    for ignored in cfg.accounts.iter().filter(|a| !cfg.is_followed(a)) {
        if let Some(id) = s.find_linked_account(link.id, &ignored.uid)? {
            s.delete_account(id)?;
            removed += 1;
        }
    }
    let json = serde_json::to_string(&cfg).expect("JSON");
    s.set_link_config(link.id, &json, cfg.valid_until.as_deref())?;
    s.record_sync(link.id, LinkStatus::Active, None)?;
    let mut message = format!("{accounts} compte(s) mis à jour");
    if removed > 0 {
        message.push_str(&format!(" · {removed} compte(s) ignoré(s) retiré(s)"));
    }
    if added > 0 {
        message.push_str(&format!(" · {added} nouvelle(s) opération(s)"));
    }
    if linked > 0 {
        message.push_str(&format!(" · {linked} déjà importée(s) reconnue(s)"));
    }
    if let Some(o) = oldest {
        message.push_str(&format!(" · historique depuis le {}", o.format("%d/%m/%Y")));
    }
    if !problems.is_empty() {
        message.push_str(&format!(" · ⚠ {}", problems.join(" ; ")));
    }
    Ok(SyncReport {
        link_id: link.id,
        label: link.label.clone(),
        ok: true,
        message,
    })
}

// ------------------------------------------- followed or ignored accounts

/// An account offered by the bank, and what we do with it.
#[derive(Serialize)]
pub struct RemoteAccount {
    uid: String,
    name: String,
    /// Recognized as a bank card.
    card: bool,
    /// Synced (otherwise ignored: never recreated by sync).
    followed: bool,
    /// Matching Thunes account, if any.
    account_id: Option<i64>,
}

fn bank_config(s: &thunes_core::Store, link_id: i64) -> Result<eb::Config> {
    if s.get_link(link_id)?.provider != Provider::EnableBanking {
        return Err(Error::Invalid(
            "cette connexion n'est pas une banque".into(),
        ));
    }
    serde_json::from_str(&s.link_config(link_id)?).map_err(|e| Error::Invalid(e.to_string()))
}

fn save_bank_config(s: &thunes_core::Store, link_id: i64, cfg: &eb::Config) -> Result<()> {
    let json = serde_json::to_string(cfg).expect("JSON");
    s.set_link_config(link_id, &json, cfg.valid_until.as_deref())
}

/// Accounts sent by the bank for a connection.
#[tauri::command(async)]
pub fn bank_accounts(state: State<'_, AppState>, id: i64) -> Result<Vec<RemoteAccount>> {
    state.with_store(|s| {
        let cfg = bank_config(s, id)?;
        cfg.accounts
            .iter()
            .map(|a| {
                Ok(RemoteAccount {
                    uid: a.uid.clone(),
                    name: a.display_name(),
                    card: a.is_card(),
                    followed: cfg.is_followed(a),
                    account_id: s.find_linked_account(id, &a.uid)?,
                })
            })
            .collect()
    })
}

/// Stores the choice and applies its effects: an ignored account is removed from Thunes
/// (with its history), an account followed again will restart from the full history.
fn set_followed(s: &thunes_core::Store, link_id: i64, uid: &str, followed: bool) -> Result<()> {
    let mut cfg = bank_config(s, link_id)?;
    cfg.follow.insert(uid.to_string(), followed);
    cfg.history.remove(uid);
    save_bank_config(s, link_id, &cfg)?;
    if !followed && let Some(account) = s.find_linked_account(link_id, uid)? {
        s.delete_account(account)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn set_bank_account_followed(
    state: State<'_, AppState>,
    id: i64,
    uid: String,
    followed: bool,
) -> Result<()> {
    state.with_store(|s| set_followed(s, id, &uid, followed))
}

/// Deletes an account. If it comes from a bank, it is also ignored so that
/// the next sync does not recreate it.
pub fn delete_account(s: &thunes_core::Store, id: i64) -> Result<()> {
    if let Some((link_id, uid)) = s.account_remote(id)?
        && s.get_link(link_id)?.provider == Provider::EnableBanking
    {
        return set_followed(s, link_id, &uid, false);
    }
    s.delete_account(id)
}

// ---------------------------------------------------------------------- sync

async fn sync_one(state: &State<'_, AppState>, id: i64, mode: History) -> SyncReport {
    sync_one_skipping(state, id, mode, &[]).await
}

/// Syncs one connection, leaving out some of its bank accounts for this run.
async fn sync_one_skipping(
    state: &State<'_, AppState>,
    id: i64,
    mode: History,
    skip: &[String],
) -> SyncReport {
    let read = state.with_store(|s| Ok((s.get_link(id)?, s.link_config(id)?)));
    let (link, config) = match read {
        Ok(x) => x,
        Err(e) => {
            return SyncReport {
                link_id: id,
                label: String::new(),
                ok: false,
                message: e.to_string(),
            };
        }
    };

    let result: std::result::Result<Result<SyncReport>, SyncError> = match link.provider {
        Provider::Coinbase => {
            async {
                let mut cfg: coinbase::Config =
                    serde_json::from_str(&config).map_err(|e| SyncError::Invalid(e.to_string()))?;
                let client = coinbase::Client::new(&cfg)?;
                let snap = client.snapshot().await?;
                // Full history: on the first run, then at most once a day.
                let due = mode == History::Full
                    || cfg
                        .history_at
                        .as_deref()
                        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                        .is_none_or(|t| {
                            Utc::now() - t.with_timezone(&Utc) > chrono::Duration::hours(20)
                        });
                let history = if due {
                    Some(client.history().await)
                } else {
                    None
                };
                Ok(state.with_store(|s| {
                    let mut report = apply_snapshot(s, &link, &snap, "Coinbase", "coinbase")?;
                    match history {
                        Some(Ok(txs)) => {
                            report.message.push_str(&save_history(s, "coinbase", &txs)?);
                            cfg.history_at = Some(Utc::now().to_rfc3339());
                            s.set_link_config(
                                link.id,
                                &serde_json::to_string(&cfg).expect("JSON"),
                                None,
                            )?;
                        }
                        Some(Err(e)) => report
                            .message
                            .push_str(&format!(" · ⚠ historique non lu ({e})")),
                        None => {}
                    }
                    Ok(report)
                }))
            }
            .await
        }
        Provider::Binance => {
            async {
                let mut cfg: binance::Config =
                    serde_json::from_str(&config).map_err(|e| SyncError::Invalid(e.to_string()))?;
                let client = binance::Client::new(&cfg)?;
                let balances = client.balances().await?;
                let rates = coinbase::public_eur_rates().await?;
                let snap = coinbase::valuate(balances, &rates);
                let known: std::collections::BTreeSet<String> = state
                    .with_store(|s| s.list_crypto_txs())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|t| t.platform == "binance")
                    .flat_map(|t| t.legs.into_iter().map(|l| l.asset))
                    .collect();
                let history = client.history(&mut cfg, &known).await;
                Ok(state.with_store(|s| {
                    let mut report = apply_snapshot(s, &link, &snap, "Binance", "binance")?;
                    match history {
                        Ok(txs) => {
                            report.message.push_str(&save_history(s, "binance", &txs)?);
                            s.set_link_config(
                                link.id,
                                &serde_json::to_string(&cfg).expect("JSON"),
                                None,
                            )?;
                        }
                        Err(e) => report
                            .message
                            .push_str(&format!(" · ⚠ historique non lu ({e})")),
                    }
                    Ok(report)
                }))
            }
            .await
        }
        Provider::EnableBanking => {
            async {
                let mut cfg: eb::Config =
                    serde_json::from_str(&config).map_err(|e| SyncError::Invalid(e.to_string()))?;
                let fetched = fetch_bank(&cfg, mode, skip).await?;
                Ok(state.with_store(|s| {
                    let r = apply_bank(s, &link, &mut cfg, fetched)?;
                    settle_history_draft(s, link.id, None)?;
                    Ok(r)
                }))
            }
            .await
        }
    };

    let (status, message) = match result {
        Ok(Ok(mut report)) => {
            if matches!(link.provider, Provider::Coinbase | Provider::Binance) {
                let r = crate::crypto::refresh(state).await;
                if let Some(e) = r.error {
                    report
                        .message
                        .push_str(&format!(" · cours non mis à jour ({e})"));
                }
            }
            return report;
        }
        Ok(Err(e)) => (LinkStatus::Error, e.to_string()),
        Err(SyncError::Expired) => (LinkStatus::Expired, SyncError::Expired.to_string()),
        Err(e) => (LinkStatus::Error, e.to_string()),
    };
    let _ = state.with_store(|s| s.record_sync(id, status, Some(&message)));
    SyncReport {
        link_id: id,
        label: link.label,
        ok: false,
        message,
    }
}

#[tauri::command]
pub async fn sync_link(state: State<'_, AppState>, id: i64) -> Result<SyncReport> {
    Ok(sync_one(&state, id, History::Auto).await)
}

/// « Récupérer tout l'historique » button: re-requests every transaction
/// the bank is willing to provide, for each account of the connection.
#[tauri::command]
pub async fn bank_fetch_history(state: State<'_, AppState>, id: i64) -> Result<SyncReport> {
    // Recorded before starting: if the app is closed during the
    // (long) fetch, the next sync resumes it, and it shows up in
    // « À reprendre ».
    state.with_store(|s| {
        let link = s.get_link(id)?;
        if link.provider != Provider::EnableBanking {
            return Ok(());
        }
        let mut cfg = bank_config(s, id)?;
        let uids: Vec<String> = cfg
            .accounts
            .iter()
            .filter(|a| cfg.is_followed(a))
            .map(|a| a.uid.clone())
            .collect();
        for uid in uids {
            cfg.history.entry(uid).or_default().full_pending = true;
        }
        save_bank_config(s, id, &cfg)?;
        s.save_draft(&Draft {
            kind: history_draft_kind(id),
            title: format!("Historique complet · {}", link.label),
            summary: "Récupération commencée : relance-la, elle reprend d'elle-même.".into(),
            updated_at: String::new(),
            data: serde_json::json!({ "link_id": id }),
        })?;
        Ok(())
    })?;
    let report = sync_one(&state, id, History::Full).await;
    state.with_store(|s| {
        settle_history_draft(s, id, (!report.ok).then_some(report.message.as_str()))
    })?;
    Ok(report)
}

fn history_draft_kind(link_id: i64) -> String {
    format!("bank-history:{link_id}")
}

/// Removes the « historique complet » draft once no account is waiting anymore,
/// otherwise records the failure reason in it.
fn settle_history_draft(s: &thunes_core::Store, link_id: i64, problem: Option<&str>) -> Result<()> {
    let kind = history_draft_kind(link_id);
    let Some(mut draft) = s.get_draft(&kind)? else {
        return Ok(());
    };
    let pending = match bank_config(s, link_id) {
        Ok(cfg) => cfg
            .accounts
            .iter()
            .filter(|a| cfg.is_followed(a))
            .any(|a| cfg.history.get(&a.uid).is_some_and(|h| h.full_pending)),
        Err(_) => false, // connection deleted
    };
    if !pending {
        return s.delete_draft(&kind);
    }
    if let Some(p) = problem {
        draft.summary =
            format!("Pas encore terminée ({p}). Relance-la : elle reprend d'elle-même.");
        s.save_draft(&draft)?;
    }
    Ok(())
}

/// Syncs all active connections (expired ones wait for a reconnection).
#[tauri::command]
pub async fn sync_all(state: State<'_, AppState>) -> Result<Vec<SyncReport>> {
    sync_selected(state, None).await
}

/// One connection chosen in the « Synchroniser » dialog, with the bank
/// accounts left unchecked for this run.
#[derive(Debug, Deserialize)]
pub struct SyncChoice {
    pub link_id: i64,
    #[serde(default)]
    pub skip: Vec<String>,
}

/// Syncs the connections chosen by the user (all of them when `choices` is
/// None: background sync, command palette).
#[tauri::command]
pub async fn sync_selected(
    state: State<'_, AppState>,
    choices: Option<Vec<SyncChoice>>,
) -> Result<Vec<SyncReport>> {
    // Only one sync at a time: the UI and the background task may
    // request it at the same moment (on unlock, for example).
    static RUNNING: std::sync::LazyLock<tauri::async_runtime::Mutex<()>> =
        std::sync::LazyLock::new(|| tauri::async_runtime::Mutex::new(()));
    let _one = RUNNING.lock().await;
    let links = state.with_store(|s| s.list_links())?;
    let mut reports = Vec::new();
    for link in links
        .into_iter()
        .filter(|l| l.status != LinkStatus::Expired)
    {
        let skip = match &choices {
            None => vec![],
            Some(c) => match c.iter().find(|c| c.link_id == link.id) {
                Some(choice) => choice.skip.clone(),
                None => continue,
            },
        };
        reports.push(sync_one_skipping(&state, link.id, History::Auto, &skip).await);
    }
    Ok(reports)
}

/// What the « Synchroniser » dialog lists: each connection that can be
/// synced, with the accounts it updates.
#[derive(Serialize)]
pub struct SyncTarget {
    link_id: i64,
    label: String,
    provider: Provider,
    last_sync_at: Option<String>,
    /// Bank accounts followed by this connection (empty for Coinbase and
    /// Binance, synced as a whole).
    accounts: Vec<RemoteAccount>,
}

#[tauri::command(async)]
pub fn sync_targets(state: State<'_, AppState>) -> Result<Vec<SyncTarget>> {
    state.with_reader(|s| {
        let mut out = vec![];
        for link in s
            .list_links()?
            .into_iter()
            .filter(|l| l.status != LinkStatus::Expired)
        {
            let accounts = if link.provider == Provider::EnableBanking {
                let cfg = bank_config(s, link.id)?;
                cfg.accounts
                    .iter()
                    .filter(|a| cfg.is_followed(a))
                    .map(|a| {
                        Ok(RemoteAccount {
                            uid: a.uid.clone(),
                            name: a.display_name(),
                            card: a.is_card(),
                            followed: true,
                            account_id: s.find_linked_account(link.id, &a.uid)?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?
            } else {
                vec![]
            };
            out.push(SyncTarget {
                link_id: link.id,
                label: link.label,
                provider: link.provider,
                last_sync_at: link.last_sync_at,
                accounts,
            });
        }
        Ok(out)
    })
}
