//! Commandes des lignes de bourse : lignes d'un compte, recherche de titres,
//! cours automatiques, import des documents BoursoBank, répartition.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Days, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use tauri::State;
use thunes_core::model::{AccountKind, Cents};
use thunes_core::people::Scope;
use thunes_core::securities::boursobank::{self, DocKind, ParsedDoc, ParsedLine};
use thunes_core::securities::{
    self, Allocation, MSCI_WORLD, PositionsView, SecKind, SecTx, Security, TxKind, catalog,
    holdings_from_txs, normalize_isin, supports_positions,
};
use thunes_core::store::SecSave;
use thunes_core::{Error, Result, Store};
use thunes_sync::quotes::Quotes;

use crate::AppState;

const REFRESHED_KEY: &str = "securities.quotes_at";
/// Symbole Yahoo de la série MSCI World : iShares Core MSCI World, en euros, dividendes réinvestis.
const MSCI_SYMBOL: &str = "IWDA.AS";
/// Début de la série (lancement de l'ETF).
const MSCI_START: (i32, u32, u32) = (2009, 10, 1);

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn refresh_values(s: &Store) -> Result<()> {
    let today = today();
    for id in s.accounts_with_positions()? {
        s.refresh_positions_value(id, today)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn positions_view(state: State<'_, AppState>, account_id: i64) -> Result<PositionsView> {
    state.with_reader(|s| s.positions_view(account_id, today()))
}

#[derive(Serialize)]
pub struct SecurityHit {
    isin: String,
    name: String,
    symbol: Option<String>,
    kind: SecKind,
    pea: Option<bool>,
    ter: Option<f64>,
    /// Titre déjà connu du coffre (déjà détenu ou corrigé).
    known: bool,
}

/// Titres qui correspondent à une recherche : ceux du coffre puis ceux du catalogue.
#[tauri::command(async)]
pub fn security_search(state: State<'_, AppState>, query: String) -> Result<Vec<SecurityHit>> {
    let q = thunes_core::import::text::normalize(&query);
    if q.trim().len() < 2 {
        return Ok(vec![]);
    }
    state.with_store(|s| {
        let mut out: Vec<SecurityHit> = vec![];
        let mut seen = HashSet::new();
        let mut vault: Vec<Security> = s.securities()?.into_values().collect();
        vault.sort_by(|a, b| a.name.cmp(&b.name));
        for sec in vault {
            let hay = thunes_core::import::text::normalize(&format!(
                "{} {} {}",
                sec.name,
                sec.isin,
                sec.symbol.as_deref().unwrap_or("")
            ));
            if q.split_whitespace().all(|w| hay.contains(w)) && seen.insert(sec.isin.clone()) {
                out.push(SecurityHit {
                    isin: sec.isin,
                    name: sec.name,
                    symbol: sec.symbol,
                    kind: sec.kind,
                    pea: sec.pea,
                    ter: sec.ter,
                    known: true,
                });
            }
        }
        for e in catalog::search(&query, 12) {
            if seen.insert(e.isin.to_owned()) {
                out.push(SecurityHit {
                    isin: e.isin.into(),
                    name: e.name.into(),
                    symbol: Some(e.symbol.into()),
                    kind: e.kind,
                    pea: Some(e.pea),
                    ter: e.ter,
                    known: false,
                });
            }
        }
        out.truncate(12);
        Ok(out)
    })
}

#[tauri::command(async)]
pub fn position_save(
    state: State<'_, AppState>,
    account_id: i64,
    isin: String,
    name: String,
    quantity: f64,
    pru: Option<f64>,
) -> Result<PositionsView> {
    let isin = normalize_isin(&isin).map_err(Error::Invalid)?;
    state.with_store(|s| {
        let sec = s.ensure_security(&isin, &name)?;
        // Nom saisi pour un titre inconnu du catalogue : on le garde.
        if sec.name == sec.isin && !name.trim().is_empty() {
            s.upsert_security(
                &Security {
                    name: name.trim().into(),
                    ..sec
                },
                false,
            )?;
        }
        s.save_position(account_id, &isin, quantity, pru, "saisie")?;
        s.refresh_positions_value(account_id, today())?;
        s.positions_view(account_id, today())
    })
}

#[tauri::command(async)]
pub fn position_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| {
        let account = s.delete_position(id)?;
        s.refresh_positions_value(account, today())?;
        Ok(())
    })
}

#[tauri::command(async)]
pub fn securities_set_cash(
    state: State<'_, AppState>,
    account_id: i64,
    cents: Cents,
) -> Result<()> {
    if cents < 0 {
        return Err(Error::Invalid(
            "les espèces ne peuvent pas être négatives".into(),
        ));
    }
    state.with_store(|s| {
        s.set_securities_cash(account_id, cents)?;
        s.refresh_positions_value(account_id, today())?;
        Ok(())
    })
}

/// Correction d'une fiche (type, indice suivi, pays, secteur, frais) par l'utilisateur.
#[tauri::command(async)]
pub fn security_update(state: State<'_, AppState>, security: Security) -> Result<()> {
    let isin = normalize_isin(&security.isin).map_err(Error::Invalid)?;
    if security.ter.is_some_and(|t| !(0.0..=0.05).contains(&t)) {
        return Err(Error::Invalid(
            "frais courants entre 0 et 5 % par an".into(),
        ));
    }
    state.with_store(|s| s.upsert_security(&Security { isin, ..security }, true))
}

/// Cours saisi à la main (titre que la recherche ne trouve pas).
#[tauri::command(async)]
pub fn security_set_price(
    state: State<'_, AppState>,
    isin: String,
    date: NaiveDate,
    price: f64,
) -> Result<()> {
    if !(price.is_finite() && price > 0.0) {
        return Err(Error::Invalid("le cours doit être positif".into()));
    }
    state.with_store(|s| {
        s.save_security_prices(&isin, &[(date, price)], "manuel")?;
        refresh_values(s)
    })
}

#[derive(Serialize, Default)]
pub struct QuoteRefresh {
    /// Cours ajoutés ou mis à jour.
    added: usize,
    /// Titres sans cours trouvé (nom).
    missing: Vec<String>,
    /// Problème réseau éventuel : la valeur garde les derniers cours connus.
    error: Option<String>,
    /// Déjà fait aujourd'hui.
    skipped: bool,
}

struct Need {
    isin: String,
    name: String,
    symbol: Option<String>,
    from: NaiveDate,
}

/// Télécharge les cours manquants des titres détenus (et du MSCI World pour
/// les comparaisons), puis met à jour la valeur des comptes. `force = false` :
/// une fois par jour au plus.
#[tauri::command]
pub async fn quotes_refresh(state: State<'_, AppState>, force: bool) -> Result<QuoteRefresh> {
    let today = today();
    let mut out = QuoteRefresh::default();
    let needs = state.with_store(|s| {
        if !force && s.get_setting(REFRESHED_KEY)?.as_deref() == Some(today.to_string().as_str()) {
            return Ok(None);
        }
        let prices = s.security_prices()?;
        let secs = s.securities()?;
        let txs = s.list_sec_txs(None)?;
        let mut first: BTreeMap<String, NaiveDate> = BTreeMap::new();
        for p in s.list_positions(None)? {
            first.entry(p.isin).or_insert(today - Days::new(400));
        }
        for t in &txs {
            let e = first.entry(t.isin.clone()).or_insert(t.date);
            *e = (*e).min(t.date);
        }
        let mut needs = vec![];
        for (isin, from) in first {
            let sec = secs.get(&isin);
            let from = prices
                .last_date(&isin)
                .map_or(from, |d| (d + Days::new(1)).max(from).min(today));
            if prices.last_date(&isin).is_some_and(|d| d >= today) {
                continue;
            }
            needs.push(Need {
                name: sec.map_or_else(|| isin.clone(), |x| x.name.clone()),
                symbol: sec.and_then(|x| x.symbol.clone()),
                isin,
                from,
            });
        }
        // MSCI World : depuis le premier relevé d'un placement de marché.
        let market: HashSet<i64> = s
            .list_accounts()?
            .into_iter()
            .filter(|a| a.kind.is_market())
            .map(|a| a.id)
            .collect();
        let earliest = s
            .all_valuations()?
            .into_iter()
            .filter(|v| market.contains(&v.account_id))
            .map(|v| v.date)
            .min();
        if let Some(e) = earliest {
            let start = NaiveDate::from_ymd_opt(MSCI_START.0, MSCI_START.1, MSCI_START.2).unwrap();
            let from = e.max(start) - Days::new(10);
            let have = prices.by_isin.get(MSCI_WORLD);
            let from = match have.and_then(|m| Some((*m.keys().next()?, *m.keys().next_back()?))) {
                Some((lo, hi)) if lo <= from + Days::new(15) => hi + Days::new(1),
                _ => from,
            };
            if from <= today {
                needs.push(Need {
                    isin: MSCI_WORLD.into(),
                    name: "MSCI World".into(),
                    symbol: Some(MSCI_SYMBOL.into()),
                    from,
                });
            }
        }
        Ok(Some(needs))
    })?;
    let Some(needs) = needs else {
        out.skipped = true;
        return Ok(out);
    };
    let mut q = Quotes::default();
    let mut found: Vec<(String, Option<Security>, Vec<(NaiveDate, f64)>)> = vec![];
    let mut currencies: Vec<(String, String)> = vec![];
    for n in needs {
        let mut symbol = n.symbol.clone();
        let mut update = None;
        if symbol.is_none() {
            match q.search(&n.isin).await {
                Ok(Some(f)) => {
                    let mut sec = state.with_store(|s| s.ensure_security(&n.isin, &f.name))?;
                    sec.symbol = Some(f.symbol.clone());
                    if sec.name == sec.isin && !f.name.is_empty() {
                        sec.name = f.name.clone();
                    }
                    if sec.kind == SecKind::Autre {
                        sec.kind = match f.quote_type.as_str() {
                            "EQUITY" => SecKind::Action,
                            "ETF" => SecKind::Etf,
                            "MUTUALFUND" => SecKind::Fonds,
                            _ => SecKind::Autre,
                        };
                    }
                    if sec.sector.is_none() {
                        sec.sector = f
                            .sector
                            .as_deref()
                            .and_then(catalog::sector_from_english)
                            .map(str::to_owned);
                    }
                    symbol = Some(f.symbol);
                    update = Some(sec);
                }
                Ok(None) => {
                    out.missing.push(n.name.clone());
                    continue;
                }
                Err(e) => {
                    out.error.get_or_insert(e.to_string());
                    out.missing.push(n.name.clone());
                    continue;
                }
            }
        }
        let symbol = symbol.unwrap_or_default();
        match q.eur_history(&symbol, n.from, today).await {
            Ok((currency, series)) if !series.is_empty() => {
                let currency = match currency.as_str() {
                    "GBp" | "GBX" => "GBP".to_owned(),
                    "ZAc" | "ZAC" => "ZAR".to_owned(),
                    "ILA" => "ILS".to_owned(),
                    c => c.to_ascii_uppercase(),
                };
                if n.isin != MSCI_WORLD {
                    currencies.push((n.isin.clone(), currency));
                }
                found.push((n.isin, update, series.into_iter().collect()))
            }
            Ok((_, _)) => {
                if let Some(sec) = update {
                    found.push((n.isin, Some(sec), vec![]));
                }
                if n.from + Days::new(4) < today {
                    out.missing.push(n.name);
                }
            }
            Err(e) => {
                out.error.get_or_insert(e.to_string());
                out.missing.push(n.name);
            }
        }
    }
    state.with_store(|s| {
        for (isin, sec, points) in &found {
            if let Some(sec) = sec {
                s.upsert_security(sec, false)?;
            }
            out.added += s.save_security_prices(isin, points, "marche")?;
        }
        // Devise de cotation (affichage du cours d'origine) et taux BCE lus au passage.
        for (isin, currency) in &currencies {
            s.set_security_currency(isin, currency)?;
        }
        s.save_fx_rates(q.fx_rates(), "bce")?;
        if out.error.is_none() {
            s.set_setting(REFRESHED_KEY, &today.to_string())?;
        }
        refresh_values(s)
    })?;
    Ok(out)
}

// ------------------------------------------------------------------ import

#[derive(Deserialize)]
pub struct FileIn {
    name: String,
    bytes: Vec<u8>,
}

#[derive(Serialize)]
pub struct LineChange {
    isin: String,
    name: String,
    before_qty: f64,
    after_qty: f64,
    before_pru: Option<f64>,
    after_pru: Option<f64>,
}

#[derive(Serialize)]
pub struct ImportPreview {
    docs: Vec<ParsedDoc>,
    /// Opérations nouvelles (les doublons sont retirés).
    txs: Vec<SecTx>,
    duplicates: usize,
    positions: Vec<ParsedLine>,
    changes: Vec<LineChange>,
    /// Le document parle d'une autre enveloppe que le compte choisi.
    envelope_warning: Option<String>,
}

fn kind_envelope(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Pea => "PEA",
        AccountKind::PeaPme => "PEA-PME",
        _ => "CTO",
    }
}

/// Lit des avis d'opéré, relevés de coupons ou fichiers de positions, sans rien enregistrer.
#[tauri::command]
pub async fn securities_import_preview(
    state: State<'_, AppState>,
    account_id: i64,
    files: Vec<FileIn>,
) -> Result<ImportPreview> {
    let docs: Vec<ParsedDoc> = tauri::async_runtime::spawn_blocking(move || {
        files
            .iter()
            .map(|f| boursobank::parse_file(&f.name, &f.bytes))
            .collect()
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| {
        let account = s.get_account(account_id)?;
        if !supports_positions(account.kind) {
            return Err(Error::Invalid("ces documents concernent un PEA ou un compte-titres".into()));
        }
        let existing = s.list_sec_txs(Some(account_id))?;
        let known: HashSet<&str> = existing.iter().map(|t| t.reference.as_str()).collect();
        let mut txs: Vec<SecTx> = vec![];
        let mut duplicates = 0;
        let mut seen = HashSet::new();
        for t in docs.iter().flat_map(|d| d.txs.iter()) {
            if known.contains(t.reference.as_str()) || !seen.insert(t.reference.clone()) {
                duplicates += 1;
            } else {
                txs.push(t.clone());
            }
        }
        txs.sort_by_key(|t| t.date);
        let mut positions: Vec<ParsedLine> = docs.iter().filter(|d| d.kind == DocKind::Positions).flat_map(|d| d.positions.clone()).collect();
        positions.dedup_by(|a, b| a.isin == b.isin);
        let current: HashMap<String, (f64, Option<f64>)> =
            s.list_positions(Some(account_id))?.into_iter().map(|p| (p.isin, (p.quantity, p.pru))).collect();
        let names: HashMap<String, String> = s.securities()?.into_iter().map(|(k, v)| (k, v.name)).collect();
        let mut changes = vec![];
        let trade_isins: Vec<String> = {
            let mut v: Vec<String> = txs.iter().filter(|t| t.kind != TxKind::Dividende).map(|t| t.isin.clone()).collect();
            v.sort();
            v.dedup();
            v
        };
        if !trade_isins.is_empty() {
            let all: Vec<SecTx> = existing.iter().cloned().chain(txs.iter().cloned()).collect();
            let after = holdings_from_txs(&all);
            for isin in &trade_isins {
                let (bq, bp) = current.get(isin).copied().unwrap_or((0.0, None));
                let h = after.get(isin);
                changes.push(LineChange {
                    name: names.get(isin).cloned().or_else(|| txs.iter().find(|t| &t.isin == isin).map(|t| t.name.clone())).unwrap_or_default(),
                    isin: isin.clone(),
                    before_qty: bq,
                    before_pru: bp,
                    after_qty: h.map_or(0.0, |h| h.quantity),
                    after_pru: h.and_then(|h| h.pru),
                });
            }
        }
        for p in &positions {
            let (bq, bp) = current.get(&p.isin).copied().unwrap_or((0.0, None));
            changes.push(LineChange { isin: p.isin.clone(), name: p.name.clone(), before_qty: bq, before_pru: bp, after_qty: p.quantity, after_pru: p.pru.or(bp) });
        }
        let mine = kind_envelope(account.kind);
        let other = docs.iter().filter_map(|d| d.envelope.as_deref()).find(|e| *e != mine);
        Ok(ImportPreview {
            envelope_warning: other.map(|e| format!("Ces documents parlent d'un {e}, et « {} » est un {mine} : vérifie le compte choisi.", account.name)),
            docs,
            txs,
            duplicates,
            positions,
            changes,
        })
    })
}

#[derive(Serialize)]
pub struct ImportDone {
    saved: SecSave,
    lines: usize,
    view: PositionsView,
}

/// Enregistre ce que l'aperçu a montré (et que l'utilisateur a gardé).
#[tauri::command(async)]
pub fn securities_import_commit(
    state: State<'_, AppState>,
    account_id: i64,
    txs: Vec<SecTx>,
    positions: Vec<ParsedLine>,
) -> Result<ImportDone> {
    let today = today();
    state.with_store(|s| {
        for t in &txs {
            s.ensure_security(&t.isin, &t.name)?;
            if let Some(p) = t.unit_price.filter(|_| t.kind != TxKind::Dividende) {
                s.save_security_prices(&t.isin, &[(t.date, p)], "operation")?;
            }
        }
        let saved = s.save_sec_txs(account_id, &txs)?;
        let mut isins: Vec<String> = txs
            .iter()
            .filter(|t| t.kind != TxKind::Dividende)
            .map(|t| t.isin.clone())
            .collect();
        isins.sort();
        isins.dedup();
        s.apply_holdings(account_id, &isins)?;
        for p in &positions {
            s.ensure_security(&p.isin, &p.name)?;
            s.save_position(account_id, &p.isin, p.quantity, p.pru, "import")?;
            if let Some(px) = p.price {
                s.save_security_prices(&p.isin, &[(today, px)], "releve")?;
            }
        }
        s.refresh_positions_value(account_id, today)?;
        Ok(ImportDone {
            saved,
            lines: positions.len(),
            view: s.positions_view(account_id, today)?,
        })
    })
}

#[tauri::command(async)]
pub fn sec_txs(state: State<'_, AppState>, account_id: i64) -> Result<Vec<SecTx>> {
    state.with_store(|s| s.list_sec_txs(Some(account_id)))
}

/// Retire une opération importée ; la ligne est recalculée si elle venait des opérations.
#[tauri::command(async)]
pub fn sec_tx_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| {
        let tx = s
            .list_sec_txs(None)?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or(Error::NotFound)?;
        let account = s.delete_sec_tx(id)?;
        let from_ops = s
            .list_positions(Some(account))?
            .iter()
            .any(|p| p.isin == tx.isin && p.source == "operations");
        if from_ops
            || !s
                .list_positions(Some(account))?
                .iter()
                .any(|p| p.isin == tx.isin)
        {
            s.apply_holdings(account, std::slice::from_ref(&tx.isin))?;
        }
        s.refresh_positions_value(account, today())?;
        Ok(())
    })
}

// ------------------------------------------------------------------ répartition

/// Répartition des lignes de tous les comptes du périmètre (part de chacun).
#[tauri::command(async)]
pub fn portfolio_allocation(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<Allocation> {
    let scope = scope.unwrap_or_default();
    let today = today();
    state.with_reader(|s| {
        let weights = s.owner_shares(&scope)?;
        let mut views = vec![];
        for id in s.accounts_with_positions()? {
            let w = weights.get(&id).copied().unwrap_or(0.0);
            if w > 0.0 {
                views.push((w, s.positions_view(id, today)?));
            }
        }
        let lines: Vec<(f64, &securities::LineView)> = views
            .iter()
            .flat_map(|(w, v)| v.lines.iter().map(move |l| (*w, l)))
            .collect();
        Ok(securities::allocation(&lines, views.len()))
    })
}
