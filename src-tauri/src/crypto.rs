//! Crypto portfolio commands: history (files and API), prices,
//! capital gains and tax-return help.
//!
//! Rule for network commands: read under the lock, release, call, write back.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Days, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::crypto::csv as crypto_csv;
use thunes_core::crypto::tax::{self, Report};
use thunes_core::crypto::{self, Class, PERSONAL, Tx, is_fiat, platform_label};
use thunes_core::model::{Account, AccountKind, Cents, NewAccount, Provider};
use thunes_core::store::{CryptoSave, PlatformInfo};
use thunes_core::{Error, Result, Store};
use thunes_sync::prices::Fetcher;

use crate::AppState;

/// Source of the values rebuilt from the history (rewritten on every computation).
pub const HISTORY_SOURCE: &str = "crypto_historique";

#[derive(Serialize)]
pub struct CryptoView {
    report: Report,
    txs: Vec<Tx>,
    platforms: Vec<PlatformView>,
    /// Date of the last known price, across all assets.
    prices_until: Option<NaiveDate>,
}

#[derive(Serialize)]
pub struct PlatformView {
    platform: String,
    label: String,
    account_id: Option<i64>,
    link_id: Option<i64>,
    /// Transactions that came from a file: (first, last).
    csv_range: Option<(NaiveDate, NaiveDate)>,
    api_range: Option<(NaiveDate, NaiveDate)>,
    /// Transactions entered by hand: (first, last).
    manual_range: Option<(NaiveDate, NaiveDate)>,
    info: PlatformInfo,
    /// Value of the positions rebuilt on this platform.
    value_cents: Cents,
    /// Value read by the API (last sync), for comparison.
    synced_cents: Option<Cents>,
    /// Day of the last balance read by the API.
    api_balances_on: Option<NaiveDate>,
    /// Tokens whose quantity read by the API differs from the history.
    gaps: Vec<Gap>,
    /// The account's value in the net worth (last known value), to spot
    /// a value entered by hand that no longer follows the history.
    account_value_cents: Option<Cents>,
    /// History without gaps: the account's value can be derived from it.
    history_complete: bool,
}

/// Quantity gap between the API balance and the history, for one token.
#[derive(Serialize)]
pub struct Gap {
    asset: String,
    api_qty: f64,
    history_qty: f64,
    /// Value of the gap (API − history) at the last known price.
    value_cents: Option<Cents>,
}

#[derive(Serialize, Deserialize)]
struct ApiBalances {
    on: NaiveDate,
    qty: BTreeMap<String, f64>,
}

/// Saves the quantities read by the API (normalized tokens, euros excluded).
pub fn save_api_balances(s: &Store, platform: &str, holdings: &[(String, f64)]) -> Result<()> {
    let mut qty: BTreeMap<String, f64> = BTreeMap::new();
    for (a, q) in holdings {
        let a = thunes_core::crypto::normalize_asset(a);
        if !is_fiat(&a) && *q != 0.0 {
            *qty.entry(a).or_default() += q;
        }
    }
    let v = ApiBalances {
        on: chrono::Local::now().date_naive(),
        qty,
    };
    s.set_setting(
        &format!("crypto_api_balances.{platform}"),
        &serde_json::to_string(&v).expect("JSON"),
    )?;
    Ok(())
}

/// Compares, token by token and by quantity, the API and the rebuilt history.
fn balance_gaps(
    s: &Store,
    platform: &str,
    report: &thunes_core::crypto::tax::Report,
) -> Result<(Option<NaiveDate>, Vec<Gap>)> {
    let Some(raw) = s.get_setting(&format!("crypto_api_balances.{platform}"))? else {
        return Ok((None, vec![]));
    };
    let Ok(api) = serde_json::from_str::<ApiBalances>(&raw) else {
        return Ok((None, vec![]));
    };
    let mut hist: BTreeMap<String, (f64, Option<f64>)> = BTreeMap::new();
    for h in &report.holdings {
        let q: f64 = h
            .locations
            .iter()
            .filter(|l| l.platform == platform)
            .map(|l| l.qty)
            .sum();
        hist.insert(h.asset.clone(), (q, h.price_eur));
    }
    let prices = s.crypto_prices()?;
    let mut assets: BTreeSet<String> = api.qty.keys().cloned().collect();
    assets.extend(
        hist.iter()
            .filter(|(_, (q, _))| q.abs() > 0.0)
            .map(|(a, _)| a.clone()),
    );
    let mut gaps = Vec::new();
    for a in assets {
        let api_qty = api.qty.get(&a).copied().unwrap_or(0.0);
        let (history_qty, price) = hist.get(&a).copied().unwrap_or((0.0, None));
        let price = price.or_else(|| prices.latest(&a).map(|(_, p)| p));
        let diff = api_qty - history_qty;
        // Rounding and dust: less than 0.5% of the position, or less than €1.
        let tiny = diff.abs() <= 0.005 * api_qty.abs().max(history_qty.abs())
            || price.is_some_and(|p| (diff * p).abs() < 1.0);
        if diff.abs() < 1e-9 || tiny {
            continue;
        }
        gaps.push(Gap {
            asset: a,
            api_qty,
            history_qty,
            value_cents: price.map(|p| (diff * p * 100.0).round() as Cents),
        });
    }
    gaps.sort_by_key(|g| std::cmp::Reverse(g.value_cents.map(|v| v.abs()).unwrap_or(0)));
    Ok((Some(api.on), gaps))
}

fn link_for(s: &Store, platform: &str) -> Result<Option<i64>> {
    let provider = match platform {
        "coinbase" => Provider::Coinbase,
        "binance" => Provider::Binance,
        _ => return Ok(None),
    };
    Ok(s.list_links()?
        .into_iter()
        .find(|l| l.provider == provider)
        .map(|l| l.id))
}

/// Thunes account of a platform: the connection's one, otherwise a crypto account
/// of the same institution; created if needed.
pub fn platform_account(s: &Store, platform: &str, create: bool) -> Result<Option<Account>> {
    if let Some(link) = link_for(s, platform)?
        && let Some(id) = s.find_linked_account(link, "portfolio")?
    {
        return Ok(Some(s.get_account(id)?));
    }
    let label = platform_label(platform);
    if let Some(a) = s.list_accounts()?.into_iter().find(|a| {
        !a.archived && a.kind == AccountKind::Crypto && a.institution.eq_ignore_ascii_case(&label)
    }) {
        return Ok(Some(a));
    }
    if !create {
        return Ok(None);
    }
    let name = if platform == PERSONAL {
        "Portefeuille crypto personnel".to_string()
    } else {
        label.clone()
    };
    Ok(Some(s.create_account(&NewAccount {
        name,
        institution: label,
        kind: AccountKind::Crypto,
    })?))
}

/// Platforms whose history has a gap (their value is not derived from it).
fn incomplete_platforms(report: &Report, txs: &[Tx]) -> HashSet<String> {
    let platform_of: HashMap<i64, &str> = txs.iter().map(|t| (t.id, t.platform.as_str())).collect();
    report
        .issues
        .iter()
        .filter(|i| i.code == "missing_history")
        .filter_map(|i| {
            i.tx_id
                .and_then(|id| platform_of.get(&id).map(|p| p.to_string()))
        })
        .collect()
}

pub(crate) fn compute(s: &Store) -> Result<(Report, Vec<Tx>)> {
    let txs = s.list_crypto_txs()?;
    let prices = s.crypto_prices()?;
    Ok((tax::analyze(&txs, &prices, Local::now().date_naive()), txs))
}

/// Updates the crypto accounts from the history: end-of-month value
/// (when the platform's history is complete) and remaining cost basis.
pub fn apply_to_accounts(s: &Store, report: &Report, txs: &[Tx]) -> Result<()> {
    if txs.is_empty() {
        return Ok(());
    }
    let today = Local::now().date_naive();
    let platform_of: HashMap<i64, &str> = txs.iter().map(|t| (t.id, t.platform.as_str())).collect();
    let incomplete: HashSet<&str> = report
        .issues
        .iter()
        .filter(|i| i.code == "missing_history")
        .filter_map(|i| i.tx_id.and_then(|id| platform_of.get(&id).copied()))
        .collect();
    let mut locations: BTreeSet<String> = report.platforms.iter().cloned().collect();
    for h in &report.holdings {
        for l in &h.locations {
            locations.insert(l.platform.clone());
        }
    }
    let now_values: BTreeMap<String, Cents> = report
        .history
        .last()
        .map(|s| s.by_location.clone())
        .unwrap_or_default();
    // Cost basis per location: only changes on the transactions that affect it.
    let allocs = tax::location_costs(report, txs);
    for loc in locations {
        let value_now = now_values.get(&loc).copied().unwrap_or(0);
        let Some(account) = platform_account(s, &loc, value_now > 0 || loc != PERSONAL)? else {
            continue;
        };
        s.delete_valuations_from_source(account.id, HISTORY_SOURCE)?;
        if incomplete.contains(loc.as_str()) {
            continue;
        }
        let linked = link_for(s, &loc)?.is_some();
        let existing: HashSet<NaiveDate> = s
            .list_valuations(account.id)?
            .into_iter()
            .map(|v| v.date)
            .collect();
        let mut started = false;
        for (i, snap) in report.history.iter().enumerate() {
            let Some(&value) = snap.by_location.get(&loc) else {
                if started {
                    // Platform emptied: zero value.
                    if !existing.contains(&snap.date) && !(linked && snap.date == today) {
                        s.set_valuation_with_invested(
                            account.id,
                            snap.date,
                            0,
                            Some(0),
                            HISTORY_SOURCE,
                        )?;
                    }
                }
                continue;
            };
            started = true;
            if existing.contains(&snap.date) || (linked && snap.date == today) {
                continue;
            }
            let invested = allocs[i].get(&loc).copied().unwrap_or(0);
            s.set_valuation_with_invested(
                account.id,
                snap.date,
                value,
                Some(invested),
                HISTORY_SOURCE,
            )?;
        }
        if value_now > 0
            && let Some(share) = allocs.last().and_then(|a| a.get(&loc))
        {
            s.set_latest_invested(account.id, *share)?;
        }
    }
    Ok(())
}

fn view(s: &Store) -> Result<CryptoView> {
    let (report, txs) = compute(s)?;
    let infos = s.crypto_platforms()?;
    let mut names: BTreeSet<String> = report.platforms.iter().cloned().collect();
    names.extend(["coinbase".to_string(), "binance".to_string()]);
    for i in &infos {
        names.insert(i.platform.clone());
    }
    for h in &report.holdings {
        for l in &h.locations {
            names.insert(l.platform.clone());
        }
    }
    // Crypto accounts of a foreign platform without history (Kraken entered by hand…):
    // listed for the 3916-bis, and to enter their transactions.
    for a in s.list_accounts()? {
        if !a.archived
            && a.kind == AccountKind::Crypto
            && !a.institution.trim().is_empty()
            && thunes_core::salary::declaration::is_foreign_crypto(&a.institution)
        {
            names.insert(crypto::platform_key(&a.institution));
        }
    }
    let now = report
        .history
        .last()
        .map(|s| s.by_location.clone())
        .unwrap_or_default();
    let incomplete = incomplete_platforms(&report, &txs);
    let mut platforms = Vec::new();
    for p in names {
        let account = platform_account(s, &p, false)?;
        let link_id = link_for(s, &p)?;
        let range = |src: &str| -> Result<Option<(NaiveDate, NaiveDate)>> {
            Ok(s.crypto_range(&p, src)?
                .map(|(a, b)| (a.date_naive(), b.date_naive())))
        };
        let synced = match (&account, link_id) {
            (Some(a), Some(_)) => s
                .list_valuations(a.id)?
                .into_iter()
                .find(|v| v.source != HISTORY_SOURCE)
                .map(|v| v.value_cents),
            _ => None,
        };
        let csv_range = range("csv")?;
        let api_range = range("api")?;
        let manual_range = range(crypto::MANUAL)?;
        let info = infos
            .iter()
            .find(|i| i.platform == p)
            .cloned()
            .unwrap_or_else(|| default_info(&p, csv_range, api_range.or(manual_range)));
        // Platforms never used: not shown.
        if account.is_none()
            && link_id.is_none()
            && csv_range.is_none()
            && api_range.is_none()
            && manual_range.is_none()
            && !now.contains_key(&p)
            && !infos.iter().any(|i| i.platform == p)
        {
            continue;
        }
        let (api_balances_on, gaps) = if link_id.is_some() {
            balance_gaps(s, &p, &report)?
        } else {
            (None, vec![])
        };
        let account_value_cents = match &account {
            Some(a) => s
                .list_valuations(a.id)?
                .into_iter()
                .max_by_key(|v| v.date)
                .map(|v| v.value_cents),
            None => None,
        };
        platforms.push(PlatformView {
            api_balances_on,
            gaps,
            label: platform_label(&p),
            account_id: account.map(|a| a.id),
            link_id,
            csv_range,
            api_range,
            manual_range,
            info,
            value_cents: now.get(&p).copied().unwrap_or(0),
            synced_cents: synced,
            account_value_cents,
            history_complete: !incomplete.contains(&p),
            platform: p,
        });
    }
    let prices_until = s.crypto_prices()?.latest("BTC").map(|(d, _)| d);
    Ok(CryptoView {
        report,
        txs,
        platforms,
        prices_until,
    })
}

/// Entity holding the account, pre-filled for the 3916-bis (to be checked in the terms of service).
fn default_info(
    platform: &str,
    csv: Option<(NaiveDate, NaiveDate)>,
    api: Option<(NaiveDate, NaiveDate)>,
) -> PlatformInfo {
    let (entity, address, country) = match platform {
        "coinbase" => (
            "Coinbase Luxembourg S.A. (avant 2025 : Coinbase Europe Ltd, Irlande)",
            "",
            "Luxembourg",
        ),
        "binance" => (
            "À vérifier dans tes conditions d'utilisation (Binance France SAS a perdu son enregistrement en juillet 2026)",
            "",
            "",
        ),
        _ => ("", "", ""),
    };
    let first = [csv.map(|r| r.0), api.map(|r| r.0)]
        .into_iter()
        .flatten()
        .min();
    PlatformInfo {
        platform: platform.into(),
        entity: entity.into(),
        address: address.into(),
        country: country.into(),
        account_ref: String::new(),
        opened_on: first,
        closed_on: None,
    }
}

#[tauri::command(async)]
pub fn crypto_view(state: State<'_, AppState>) -> Result<CryptoView> {
    state.with_reader(view)
}

// --------------------------------------------------------------------- import

#[derive(Serialize)]
pub struct CryptoPreview {
    platform: String,
    label: String,
    format: String,
    count: usize,
    first: Option<NaiveDate>,
    last: Option<NaiveDate>,
    /// Number of transactions per type.
    kinds: BTreeMap<String, usize>,
    /// Already in the vault.
    known: usize,
    skipped: Vec<(String, usize)>,
    /// What the export doesn't cover.
    note: Option<String>,
    assets: Vec<String>,
}

/// Recognizes a crypto export (without writing anything). `None`: it isn't a crypto export.
#[tauri::command(async)]
pub fn crypto_import_preview(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    name: Option<String>,
) -> Result<Option<CryptoPreview>> {
    let parsed = match crypto_csv::parse_named(&bytes, name.as_deref()) {
        Ok(p) => p,
        Err(_) => return Ok(None),
    };
    let known: HashSet<String> = state.with_store(|s| {
        Ok(s.list_crypto_txs()?
            .into_iter()
            .filter(|t| t.platform == parsed.platform)
            .map(|t| t.external_id)
            .collect())
    })?;
    let mut kinds = BTreeMap::new();
    let mut assets = BTreeSet::new();
    for t in &parsed.txs {
        *kinds.entry(t.kind.as_str().to_string()).or_default() += 1;
        for l in &t.legs {
            if !is_fiat(&l.asset) {
                assets.insert(l.asset.clone());
            }
        }
    }
    Ok(Some(CryptoPreview {
        label: platform_label(&parsed.platform),
        platform: parsed.platform.clone(),
        format: parsed.format.clone(),
        count: parsed.txs.len(),
        first: parsed.txs.iter().map(|t| t.ts.date_naive()).min(),
        last: parsed.txs.iter().map(|t| t.ts.date_naive()).max(),
        known: parsed
            .txs
            .iter()
            .filter(|t| known.contains(&t.external_id))
            .count(),
        kinds,
        skipped: parsed.skipped,
        note: parsed.note,
        assets: assets.into_iter().collect(),
    }))
}

#[derive(Serialize)]
pub struct CryptoImported {
    saved: CryptoSave,
    prices: PriceRefresh,
}

#[tauri::command]
pub async fn crypto_import(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    name: Option<String>,
) -> Result<CryptoImported> {
    let parsed = crypto_csv::parse_named(&bytes, name.as_deref())?;
    // A partial export (deposits only, trades only…) doesn't replace anything the API read.
    let source = if parsed.complete {
        "csv"
    } else {
        "csv_partiel"
    };
    let saved = state.with_store(|s| {
        let r = s.save_crypto_txs(&parsed.platform, source, &parsed.txs)?;
        let mut by_asset: BTreeMap<String, Vec<(NaiveDate, f64)>> = BTreeMap::new();
        for (a, d, p) in crypto_csv::embedded_prices(&parsed.txs) {
            by_asset.entry(a).or_default().push((d, p));
        }
        for (a, pts) in by_asset {
            s.save_crypto_prices(&a, &pts, "operation")?;
        }
        platform_account(s, &parsed.platform, true)?;
        Ok(r)
    })?;
    let prices = refresh(&state).await;
    Ok(CryptoImported { saved, prices })
}

// ---------------------------------------------------------------------- prices

#[derive(Serialize, Default)]
pub struct PriceRefresh {
    /// Prices added.
    added: usize,
    /// Assets for which no price was found.
    missing: Vec<String>,
    /// Possible network problem (the computations use the already known prices).
    pub error: Option<String>,
}

/// Downloads the missing prices, then recomputes and updates the accounts.
pub async fn refresh(state: &State<'_, AppState>) -> PriceRefresh {
    let mut out = PriceRefresh::default();
    let today = Local::now().date_naive();
    // 1. Needs: for each asset, from its first appearance until today.
    let needs = state.with_store(|s| {
        let txs = s.list_crypto_txs()?;
        let prices = s.crypto_prices()?;
        let mut first: BTreeMap<String, NaiveDate> = BTreeMap::new();
        for t in &txs {
            for l in &t.legs {
                if l.asset != "EUR" {
                    let e = first.entry(l.asset.clone()).or_insert(t.date());
                    *e = (*e).min(t.date());
                }
            }
        }
        let mut needs: Vec<(String, NaiveDate, NaiveDate)> = Vec::new();
        for (asset, from) in first {
            match prices.coverage(&asset) {
                None => needs.push((asset, from, today)),
                Some((lo, hi)) => {
                    // Prices derived from transactions only: we still want the market series.
                    if lo > from + Days::new(3) {
                        needs.push((asset.clone(), from, lo));
                    }
                    if hi + Days::new(1) < today {
                        needs.push((asset, hi + Days::new(1), today));
                    }
                }
            }
        }
        // An « operations » series has gaps: we reload the full range if it is sparse.
        Ok(needs)
    });
    let needs = match needs {
        Ok(n) => n,
        Err(e) => {
            out.error = Some(e.to_string());
            return out;
        }
    };
    // 2. Network, without the lock.
    let mut fetcher = Fetcher::default();
    let mut fetched: Vec<(String, Vec<(NaiveDate, f64)>)> = Vec::new();
    for (asset, from, to) in needs {
        match fetcher.eur_series(&asset, from, to).await {
            Ok((series, _)) if !series.is_empty() => {
                fetched.push((asset, series.into_iter().collect()))
            }
            Ok(_) => out.missing.push(asset),
            Err(e) => {
                out.error.get_or_insert(e.to_string());
                out.missing.push(asset);
            }
        }
    }
    // Today's prices (Coinbase public rates).
    if let Ok(rates) = thunes_sync::coinbase::public_eur_rates().await {
        for (asset, per_eur) in rates {
            if per_eur > 0.0 && asset != "EUR" {
                fetched.push((asset, vec![(today, 1.0 / per_eur)]));
            }
        }
    }
    // 3. Writing, computation, accounts.
    let r = state.with_store(|s| {
        let held: HashSet<String> = s
            .list_crypto_txs()?
            .iter()
            .flat_map(|t| t.legs.iter().map(|l| l.asset.clone()))
            .collect();
        for (asset, pts) in &fetched {
            if held.contains(asset) {
                out.added += s.save_crypto_prices(asset, pts, "marche")?;
            }
        }
        out.missing.retain(|a| {
            !s.crypto_prices()
                .map(|p| p.latest(a).is_some())
                .unwrap_or(false)
        });
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)
    });
    if let Err(e) = r {
        out.error = Some(e.to_string());
    }
    out
}

#[tauri::command]
pub async fn crypto_refresh(state: State<'_, AppState>) -> Result<PriceRefresh> {
    Ok(refresh(&state).await)
}

#[tauri::command(async)]
pub fn crypto_set_price(
    state: State<'_, AppState>,
    asset: String,
    date: NaiveDate,
    eur: f64,
) -> Result<()> {
    if !(eur.is_finite() && eur > 0.0) {
        return Err(Error::Invalid("le cours doit être positif".into()));
    }
    state.with_store(|s| {
        s.save_crypto_prices(&crypto::normalize_asset(&asset), &[(date, eur)], "manuel")?;
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)
    })
}

// --------------------------------------------------------- checks

#[derive(Deserialize)]
pub struct Review {
    id: i64,
    class: Class,
    acq_cents: Option<Cents>,
    portfolio_cents: Option<Cents>,
    #[serde(default)]
    note: String,
}

#[tauri::command(async)]
pub fn crypto_review(state: State<'_, AppState>, review: Review) -> Result<()> {
    state.with_store(|s| {
        s.set_crypto_tx_review(
            review.id,
            review.class,
            review.acq_cents,
            review.portfolio_cents,
            &review.note,
        )?;
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)
    })
}

#[tauri::command(async)]
pub fn crypto_set_platform(state: State<'_, AppState>, info: PlatformInfo) -> Result<()> {
    state.with_store(|s| s.set_crypto_platform(&info))
}

/// Adds a transaction entered by hand (platform without export nor API).
#[tauri::command(async)]
pub fn crypto_add_manual(state: State<'_, AppState>, entry: crypto::ManualEntry) -> Result<i64> {
    state.with_store(|s| {
        let id = s.add_manual_crypto_tx(&entry)?;
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)?;
        Ok(id)
    })
}

/// Deletes a transaction entered by hand.
#[tauri::command(async)]
pub fn crypto_delete_manual(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| {
        let platform = s.get_crypto_tx(id)?.platform;
        s.delete_manual_crypto_tx(id)?;
        let (report, txs) = compute(s)?;
        if !txs.iter().any(|t| t.platform == platform)
            && let Some(a) = platform_account(s, &platform, false)?
        {
            s.delete_valuations_from_source(a.id, HISTORY_SOURCE)?;
        }
        apply_to_accounts(s, &report, &txs)
    })
}

/// Erases a platform's history and the values derived from it.
#[tauri::command(async)]
pub fn crypto_forget_platform(state: State<'_, AppState>, platform: String) -> Result<usize> {
    state.with_store(|s| {
        let n = s.delete_crypto_platform(&platform)?;
        if let Some(a) = platform_account(s, &platform, false)? {
            s.delete_valuations_from_source(a.id, HISTORY_SOURCE)?;
        }
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)?;
        Ok(n)
    })
}

/// The history is authoritative for a platform: values entered by hand on
/// its account are removed, then the account is recomputed (created if needed).
/// A connected platform keeps the value read by the API.
#[tauri::command(async)]
pub fn crypto_use_history(state: State<'_, AppState>, platform: String) -> Result<()> {
    state.with_store(|s| {
        if link_for(s, &platform)?.is_some() {
            return Err(Error::Invalid(
                "Ce compte est connecté : sa valeur vient de l'API.".into(),
            ));
        }
        let (report, txs) = compute(s)?;
        if incomplete_platforms(&report, &txs).contains(&platform) {
            return Err(Error::Invalid(
                "L'historique de cette plateforme a un trou : complète-le d'abord.".into(),
            ));
        }
        if let Some(a) = platform_account(s, &platform, true)? {
            for v in s
                .list_valuations(a.id)?
                .into_iter()
                .filter(|v| v.source != HISTORY_SOURCE)
            {
                s.delete_valuation(v.id)?;
            }
        }
        apply_to_accounts(s, &report, &txs)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use thunes_core::crypto::{Leg, NewTx, TxKind};

    fn tx(id: &str, ts: &str, kind: TxKind, legs: Vec<Leg>, eur: Option<Cents>) -> NewTx {
        NewTx {
            platform: "binance".into(),
            external_id: id.into(),
            ts: DateTime::parse_from_rfc3339(ts)
                .unwrap()
                .with_timezone(&Utc),
            kind,
            legs,
            eur_cents: eur,
            label: String::new(),
        }
    }

    /// Two locations whose prices diverge: each one's cost basis only
    /// changes on transactions, not with prices (otherwise the account's annual
    /// return would be wrong, such as −6%/yr for +359%).
    #[test]
    fn invested_stays_flat_between_operations() {
        let s = Store::in_memory().unwrap();
        s.save_crypto_txs(
            "binance",
            "csv",
            &[
                tx(
                    "b-1",
                    "2025-01-02T10:00:00Z",
                    TxKind::Buy,
                    vec![Leg::new("BTC", 0.01), Leg::new("EUR", -500.0)],
                    Some(500_00),
                ),
                tx(
                    "b-2",
                    "2025-01-02T11:00:00Z",
                    TxKind::Buy,
                    vec![Leg::new("ETH", 1.0), Leg::new("EUR", -500.0)],
                    Some(500_00),
                ),
                tx(
                    "b-3",
                    "2025-02-03T10:00:00Z",
                    TxKind::Withdrawal,
                    vec![Leg::new("ETH", -1.0)],
                    None,
                ),
                // A later purchase on the platform: the personal wallet doesn't change.
                tx(
                    "b-4",
                    "2025-06-02T10:00:00Z",
                    TxKind::Buy,
                    vec![Leg::new("BTC", 0.01), Leg::new("EUR", -700.0)],
                    Some(700_00),
                ),
            ],
        )
        .unwrap();
        let today = Local::now().date_naive();
        let (mut btc, mut eth) = (vec![], vec![]);
        let mut d = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let mut p = 50_000.0;
        while d <= today {
            btc.push((d, p));
            eth.push((d, 500.0));
            p *= 1.02;
            d = d + Days::new(7);
        }
        btc.push((today, p));
        eth.push((today, 500.0));
        s.save_crypto_prices("BTC", &btc, "marche").unwrap();
        s.save_crypto_prices("ETH", &eth, "marche").unwrap();
        let (report, txs) = compute(&s).unwrap();
        apply_to_accounts(&s, &report, &txs).unwrap();
        let day = |m, d| NaiveDate::from_ymd_opt(2025, m, d).unwrap();
        for (platform, until) in [
            ("binance", day(6, 1)),
            ("binance", today),
            (PERSONAL, today),
        ] {
            let from = if until == day(6, 1) {
                day(2, 10)
            } else if platform == "binance" {
                day(6, 10)
            } else {
                day(2, 10)
            };
            let acc = platform_account(&s, platform, false)
                .unwrap()
                .expect("account created");
            let after: Vec<Option<Cents>> = s
                .list_valuations(acc.id)
                .unwrap()
                .into_iter()
                .filter(|v| v.date > from && v.date <= until && v.value_cents > 0)
                .map(|v| v.invested_cents)
                .collect();
            assert!(after.len() >= 3, "{platform}: {} valuations", after.len());
            assert!(
                after.windows(2).all(|w| w[0] == w[1]),
                "{platform}: {after:?}"
            );
        }
    }
}
