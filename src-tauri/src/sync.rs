//! Commandes de synchronisation automatique (Coinbase, banques).
//!
//! Règle : on ne garde jamais le verrou du coffre pendant un appel réseau.
//! On lit la configuration, on relâche, on appelle l'API, puis on écrit.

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

// ------------------------------------------------------------------ lecture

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

/// Vérifie la clé en lisant les soldes, puis enregistre la connexion et lit l'historique.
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

/// Vérifie la clé Binance (lecture seule) puis enregistre la connexion et lit l'historique.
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

/// Valeur totale du compte de la plateforme, au cours du jour.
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
    // Quantités par jeton, pour les comparer à l'historique dans « Mes cryptos ».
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

/// Ajoute l'historique lu par l'API au portefeuille crypto ; renvoie un résumé.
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
    Ok(BankSetup {
        redirect_urls: app.redirect_urls,
        aspsps,
    })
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

/// Étape 3 : l'utilisateur colle l'URL de retour ; on ouvre la session et on synchronise.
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
    // Premier branchement : on remonte tout l'historique disponible.
    Ok(sync_one(&state, link_id, History::Full).await)
}

/// Profondeur de la récupération des opérations.
#[derive(Clone, Copy, PartialEq, Eq)]
enum History {
    /// Tout l'historique au premier passage, puis seulement les derniers jours.
    Auto,
    /// Tout l'historique disponible, à la demande.
    Full,
}

/// Ce que la banque a renvoyé pour un compte.
struct AccountFetch {
    account: eb::BankAccount,
    balance: Option<i64>,
    /// Devise du compte (EUR, USD…).
    currency: String,
    /// Opérations, ou l'erreur rencontrée en les lisant (les soldes restent valables).
    transactions: std::result::Result<eb::Fetched, String>,
    /// La récupération demandait tout l'historique.
    full: bool,
}

/// Recouvrement de la récupération courante, pour rattraper les opérations
/// comptabilisées avec quelques jours de retard.
const OVERLAP_DAYS: u64 = 10;

/// Lit les soldes et les opérations de tous les comptes d'une session bancaire.
async fn fetch_bank(
    config: &eb::Config,
    mode: History,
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
    // Les comptes ignorés (cartes, choix de l'utilisateur) ne sont même pas interrogés.
    for account in config.accounts.iter().filter(|a| config.is_followed(a)) {
        let balances = client.balances(&account.uid).await?;
        // Compte en devise : suivi dans sa devise (convertie en euros au taux BCE).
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
            continue; // devise que la BCE ne publie pas : impossible à convertir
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

/// Enregistre soldes et opérations ; met à jour l'état de l'historique dans `cfg`.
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
                AccountKind::AutreLivret
            } else {
                AccountKind::CompteCourant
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
            // La banque fait foi : les montants qu'elle transmet sont dans cette devise.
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
                // Solde des mois passés, reconstitué à partir des opérations.
                if state.full_done
                    && let (Some(o), Some(balance)) = (state.oldest, f.balance)
                    && a.kind != AccountKind::Immobilier
                {
                    s.rebuild_balance_history(a.id, balance, today, o - Days::new(1))?;
                }
            }
        }
    }
    // Comptes ignorés déjà présents (cartes importées avant cette option, par exemple) : retirés.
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

// ------------------------------------------------- comptes suivis ou ignorés

/// Un compte proposé par la banque, et ce qu'on en fait.
#[derive(Serialize)]
pub struct RemoteAccount {
    uid: String,
    name: String,
    /// Reconnu comme carte bancaire.
    card: bool,
    /// Synchronisé (sinon ignoré : jamais recréé par la synchro).
    followed: bool,
    /// Compte Thunes correspondant, s'il existe.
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

/// Comptes transmis par la banque pour une connexion.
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

/// Mémorise le choix et applique ses effets : un compte ignoré est retiré de Thunes
/// (avec son historique), un compte de nouveau suivi repartira de tout l'historique.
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

/// Supprime un compte. S'il vient d'une banque, il est aussi ignoré pour que
/// la synchro suivante ne le recrée pas.
pub fn delete_account(s: &thunes_core::Store, id: i64) -> Result<()> {
    if let Some((link_id, uid)) = s.account_remote(id)?
        && s.get_link(link_id)?.provider == Provider::EnableBanking
    {
        return set_followed(s, link_id, &uid, false);
    }
    s.delete_account(id)
}

// ------------------------------------------------------------ synchronisation

async fn sync_one(state: &State<'_, AppState>, id: i64, mode: History) -> SyncReport {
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
                // Historique complet : au premier passage, puis une fois par jour au plus.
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
                let fetched = fetch_bank(&cfg, mode).await?;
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

/// Bouton « Récupérer tout l'historique » : redemande toutes les opérations
/// que la banque accepte de fournir, pour chaque compte de la connexion.
#[tauri::command]
pub async fn bank_fetch_history(state: State<'_, AppState>, id: i64) -> Result<SyncReport> {
    // Noté avant de commencer : si l'application est fermée pendant la
    // récupération (longue), la synchro suivante la reprend, et elle figure dans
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

/// Retire le brouillon « historique complet » quand plus aucun compte n'attend,
/// sinon y note la raison de l'échec.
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
        Err(_) => false, // connexion supprimée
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

/// Synchronise toutes les connexions actives (les expirées attendent une reconnexion).
#[tauri::command]
pub async fn sync_all(state: State<'_, AppState>) -> Result<Vec<SyncReport>> {
    // Une seule synchro à la fois : l'interface et l'arrière-plan peuvent la
    // demander au même moment (au déverrouillage, par exemple).
    static RUNNING: std::sync::LazyLock<tauri::async_runtime::Mutex<()>> =
        std::sync::LazyLock::new(|| tauri::async_runtime::Mutex::new(()));
    let _one = RUNNING.lock().await;
    let links = state.with_store(|s| s.list_links())?;
    let mut reports = Vec::new();
    for link in links
        .into_iter()
        .filter(|l| l.status != LinkStatus::Expired)
    {
        reports.push(sync_one(&state, link.id, History::Auto).await);
    }
    Ok(reports)
}
