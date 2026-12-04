//! Commandes du portefeuille crypto : historique (fichiers et API), cours,
//! plus-values et aide à la déclaration.
//!
//! Règle des commandes réseau : lire sous verrou, relâcher, appeler, réécrire.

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

/// Source des valeurs reconstituées à partir de l'historique (réécrites à chaque calcul).
pub const HISTORY_SOURCE: &str = "crypto_historique";

#[derive(Serialize)]
pub struct CryptoView {
    report: Report,
    txs: Vec<Tx>,
    platforms: Vec<PlatformView>,
    /// Date du dernier cours connu, tous actifs confondus.
    prices_until: Option<NaiveDate>,
}

#[derive(Serialize)]
pub struct PlatformView {
    platform: String,
    label: String,
    account_id: Option<i64>,
    link_id: Option<i64>,
    /// Opérations venues d'un fichier : (première, dernière).
    csv_range: Option<(NaiveDate, NaiveDate)>,
    api_range: Option<(NaiveDate, NaiveDate)>,
    info: PlatformInfo,
    /// Valeur des positions reconstituées sur cette plateforme.
    value_cents: Cents,
    /// Valeur lue par l'API (dernière synchro), pour comparer.
    synced_cents: Option<Cents>,
}

fn link_for(s: &Store, platform: &str) -> Result<Option<i64>> {
    let provider = match platform {
        "coinbase" => Provider::Coinbase,
        "binance" => Provider::Binance,
        _ => return Ok(None),
    };
    Ok(s.list_links()?.into_iter().find(|l| l.provider == provider).map(|l| l.id))
}

/// Compte Thunes d'une plateforme : celui de la connexion, sinon un compte crypto
/// du même établissement ; créé au besoin.
pub fn platform_account(s: &Store, platform: &str, create: bool) -> Result<Option<Account>> {
    if let Some(link) = link_for(s, platform)?
        && let Some(id) = s.find_linked_account(link, "portfolio")?
    {
        return Ok(Some(s.get_account(id)?));
    }
    let label = platform_label(platform);
    if let Some(a) = s
        .list_accounts()?
        .into_iter()
        .find(|a| !a.archived && a.kind == AccountKind::Crypto && a.institution.eq_ignore_ascii_case(&label))
    {
        return Ok(Some(a));
    }
    if !create {
        return Ok(None);
    }
    let name = if platform == PERSONAL { "Portefeuille crypto personnel".to_string() } else { label.clone() };
    Ok(Some(s.create_account(&NewAccount { name, institution: label, kind: AccountKind::Crypto })?))
}

fn compute(s: &Store) -> Result<(Report, Vec<Tx>)> {
    let txs = s.list_crypto_txs()?;
    let prices = s.crypto_prices()?;
    Ok((tax::analyze(&txs, &prices, Local::now().date_naive()), txs))
}

/// Met les comptes crypto à jour à partir de l'historique : valeur de fin de mois
/// (quand l'historique de la plateforme est complet) et prix de revient restant.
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
    let now_values: BTreeMap<String, Cents> = report.history.last().map(|s| s.by_location.clone()).unwrap_or_default();
    let now_total: Cents = now_values.values().sum();
    for loc in locations {
        let value_now = now_values.get(&loc).copied().unwrap_or(0);
        let Some(account) = platform_account(s, &loc, value_now > 0 || loc != PERSONAL)? else { continue };
        s.delete_valuations_from_source(account.id, HISTORY_SOURCE)?;
        if incomplete.contains(loc.as_str()) {
            continue;
        }
        let linked = link_for(s, &loc)?.is_some();
        let existing: HashSet<NaiveDate> = s.list_valuations(account.id)?.into_iter().map(|v| v.date).collect();
        let mut started = false;
        for snap in &report.history {
            let Some(&value) = snap.by_location.get(&loc) else {
                if started {
                    // Plateforme vidée : valeur nulle.
                    if !existing.contains(&snap.date) && !(linked && snap.date == today) {
                        s.set_valuation_with_invested(account.id, snap.date, 0, Some(0), HISTORY_SOURCE)?;
                    }
                }
                continue;
            };
            started = true;
            if existing.contains(&snap.date) || (linked && snap.date == today) {
                continue;
            }
            let total: Cents = snap.by_location.values().sum();
            let invested = if total > 0 { (snap.net_acquisition_cents as f64 * value as f64 / total as f64).round() as Cents } else { 0 };
            s.set_valuation_with_invested(account.id, snap.date, value, Some(invested), HISTORY_SOURCE)?;
        }
        if now_total > 0 {
            let share = (report.net_acquisition_cents as f64 * value_now as f64 / now_total as f64).round() as Cents;
            s.set_latest_invested(account.id, share)?;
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
    let now = report.history.last().map(|s| s.by_location.clone()).unwrap_or_default();
    let mut platforms = Vec::new();
    for p in names {
        let account = platform_account(s, &p, false)?;
        let link_id = link_for(s, &p)?;
        let range = |src: &str| -> Result<Option<(NaiveDate, NaiveDate)>> {
            Ok(s.crypto_range(&p, src)?.map(|(a, b)| (a.date_naive(), b.date_naive())))
        };
        let synced = match (&account, link_id) {
            (Some(a), Some(_)) => s.list_valuations(a.id)?.into_iter().find(|v| v.source != HISTORY_SOURCE).map(|v| v.value_cents),
            _ => None,
        };
        let csv_range = range("csv")?;
        let api_range = range("api")?;
        let info = infos.iter().find(|i| i.platform == p).cloned().unwrap_or_else(|| default_info(&p, csv_range, api_range));
        // Plateformes jamais utilisées : pas affichées.
        if account.is_none() && link_id.is_none() && csv_range.is_none() && api_range.is_none() && !now.contains_key(&p) && !infos.iter().any(|i| i.platform == p) {
            continue;
        }
        platforms.push(PlatformView {
            label: platform_label(&p),
            account_id: account.map(|a| a.id),
            link_id,
            csv_range,
            api_range,
            info,
            value_cents: now.get(&p).copied().unwrap_or(0),
            synced_cents: synced,
            platform: p,
        });
    }
    let prices_until = s.crypto_prices()?.latest("BTC").map(|(d, _)| d);
    Ok(CryptoView { report, txs, platforms, prices_until })
}

/// Entité qui tient le compte, pré-remplie pour le 3916-bis (à vérifier dans les CGU).
fn default_info(platform: &str, csv: Option<(NaiveDate, NaiveDate)>, api: Option<(NaiveDate, NaiveDate)>) -> PlatformInfo {
    let (entity, address, country) = match platform {
        "coinbase" => ("Coinbase Luxembourg S.A. (avant 2025 : Coinbase Europe Ltd, Irlande)", "", "Luxembourg"),
        "binance" => ("À vérifier dans tes conditions d'utilisation (Binance France SAS a perdu son enregistrement en juillet 2026)", "", ""),
        _ => ("", "", ""),
    };
    let first = [csv.map(|r| r.0), api.map(|r| r.0)].into_iter().flatten().min();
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

#[tauri::command]
pub fn crypto_view(state: State<'_, AppState>) -> Result<CryptoView> {
    state.with_store(view)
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
    /// Nombre d'opérations par type.
    kinds: BTreeMap<String, usize>,
    /// Déjà dans le coffre.
    known: usize,
    skipped: Vec<(String, usize)>,
    assets: Vec<String>,
}

/// Reconnaît un export crypto (sans rien écrire). `None` : ce n'est pas un export crypto.
#[tauri::command]
pub fn crypto_import_preview(state: State<'_, AppState>, bytes: Vec<u8>) -> Result<Option<CryptoPreview>> {
    let parsed = match crypto_csv::parse(&bytes) {
        Ok(p) => p,
        Err(_) => return Ok(None),
    };
    let known: HashSet<String> = state.with_store(|s| {
        Ok(s.list_crypto_txs()?.into_iter().filter(|t| t.platform == parsed.platform).map(|t| t.external_id).collect())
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
        known: parsed.txs.iter().filter(|t| known.contains(&t.external_id)).count(),
        kinds,
        skipped: parsed.skipped,
        assets: assets.into_iter().collect(),
    }))
}

#[derive(Serialize)]
pub struct CryptoImported {
    saved: CryptoSave,
    prices: PriceRefresh,
}

#[tauri::command]
pub async fn crypto_import(state: State<'_, AppState>, bytes: Vec<u8>) -> Result<CryptoImported> {
    let parsed = crypto_csv::parse(&bytes)?;
    let saved = state.with_store(|s| {
        let r = s.save_crypto_txs(&parsed.platform, "csv", &parsed.txs)?;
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

// ---------------------------------------------------------------------- cours

#[derive(Serialize, Default)]
pub struct PriceRefresh {
    /// Cours ajoutés.
    added: usize,
    /// Actifs sans cours trouvé.
    missing: Vec<String>,
    /// Problème réseau éventuel (les calculs utilisent les cours déjà connus).
    pub error: Option<String>,
}

/// Télécharge les cours manquants, puis recalcule et met à jour les comptes.
pub async fn refresh(state: &State<'_, AppState>) -> PriceRefresh {
    let mut out = PriceRefresh::default();
    let today = Local::now().date_naive();
    // 1. Besoins : pour chaque actif, de sa première apparition à aujourd'hui.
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
                    // Cours tirés des opérations seulement : on veut quand même la série du marché.
                    if lo > from + Days::new(3) {
                        needs.push((asset.clone(), from, lo));
                    }
                    if hi + Days::new(1) < today {
                        needs.push((asset, hi + Days::new(1), today));
                    }
                }
            }
        }
        // Une série « opérations » a des trous : on recharge la plage complète si elle est clairsemée.
        Ok(needs)
    });
    let needs = match needs {
        Ok(n) => n,
        Err(e) => {
            out.error = Some(e.to_string());
            return out;
        }
    };
    // 2. Réseau, sans verrou.
    let mut fetcher = Fetcher::default();
    let mut fetched: Vec<(String, Vec<(NaiveDate, f64)>)> = Vec::new();
    for (asset, from, to) in needs {
        match fetcher.eur_series(&asset, from, to).await {
            Ok((series, _)) if !series.is_empty() => fetched.push((asset, series.into_iter().collect())),
            Ok(_) => out.missing.push(asset),
            Err(e) => {
                out.error.get_or_insert(e.to_string());
                out.missing.push(asset);
            }
        }
    }
    // Cours du jour (taux publics Coinbase).
    if let Ok(rates) = thunes_sync::coinbase::public_eur_rates().await {
        for (asset, per_eur) in rates {
            if per_eur > 0.0 && asset != "EUR" {
                fetched.push((asset, vec![(today, 1.0 / per_eur)]));
            }
        }
    }
    // 3. Écriture, calcul, comptes.
    let r = state.with_store(|s| {
        let held: HashSet<String> = s.list_crypto_txs()?.iter().flat_map(|t| t.legs.iter().map(|l| l.asset.clone())).collect();
        for (asset, pts) in &fetched {
            if held.contains(asset) {
                out.added += s.save_crypto_prices(asset, pts, "marche")?;
            }
        }
        out.missing.retain(|a| !s.crypto_prices().map(|p| p.latest(a).is_some()).unwrap_or(false));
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

#[tauri::command]
pub fn crypto_set_price(state: State<'_, AppState>, asset: String, date: NaiveDate, eur: f64) -> Result<()> {
    if !(eur.is_finite() && eur > 0.0) {
        return Err(Error::Invalid("le cours doit être positif".into()));
    }
    state.with_store(|s| {
        s.save_crypto_prices(&crypto::normalize_asset(&asset), &[(date, eur)], "manuel")?;
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)
    })
}

// --------------------------------------------------------- vérifications

#[derive(Deserialize)]
pub struct Review {
    id: i64,
    class: Class,
    acq_cents: Option<Cents>,
    portfolio_cents: Option<Cents>,
    #[serde(default)]
    note: String,
}

#[tauri::command]
pub fn crypto_review(state: State<'_, AppState>, review: Review) -> Result<()> {
    state.with_store(|s| {
        s.set_crypto_tx_review(review.id, review.class, review.acq_cents, review.portfolio_cents, &review.note)?;
        let (report, txs) = compute(s)?;
        apply_to_accounts(s, &report, &txs)
    })
}

#[tauri::command]
pub fn crypto_set_platform(state: State<'_, AppState>, info: PlatformInfo) -> Result<()> {
    state.with_store(|s| s.set_crypto_platform(&info))
}

/// Efface l'historique d'une plateforme et les valeurs qui en étaient tirées.
#[tauri::command]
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
