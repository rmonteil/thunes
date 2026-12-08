//! Commandes des comptes en devises : taux de référence de la BCE, devise d'un
//! compte, résumé de l'exposition aux devises (voir `thunes_core::fx`).

use std::collections::BTreeMap;

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::fx::{self, FxSummary};
use thunes_core::model::Account;
use thunes_core::{Error, Result};
use thunes_sync::fx as ecb;

use crate::AppState;

const REFRESHED_KEY: &str = "fx.refreshed_at";

fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[derive(Serialize)]
pub struct CurrencyInfo {
    code: &'static str,
    name: &'static str,
    symbol: &'static str,
}

/// Devises proposées (celles que publie la BCE), l'euro en premier.
#[tauri::command(async)]
pub fn fx_currencies() -> Vec<CurrencyInfo> {
    std::iter::once(("EUR", "euro", "€"))
        .chain(fx::CURRENCIES.iter().copied())
        .map(|(code, name, symbol)| CurrencyInfo { code, name, symbol })
        .collect()
}

#[tauri::command(async)]
pub fn fx_summary(state: State<'_, AppState>) -> Result<FxSummary> {
    state.with_reader(|s| s.fx_summary(today()))
}

#[derive(Serialize, Default)]
pub struct FxRefresh {
    pub skipped: bool,
    pub added: usize,
    pub error: Option<String>,
}

/// Télécharge les taux BCE manquants des devises des comptes. Une fois par jour
/// au plus, sauf `force`.
pub async fn refresh(state: &AppState, force: bool, extra: &[String]) -> Result<FxRefresh> {
    let today = today();
    let needs = state.with_reader(|s| {
        if !force
            && extra.is_empty()
            && s.get_setting(REFRESHED_KEY)?.as_deref() == Some(today.to_string().as_str())
        {
            return Ok(None);
        }
        let mut needs = s.fx_needs(today)?;
        let table = s.fx_table()?;
        for cur in extra.iter().filter(|c| fx::is_foreign(c)) {
            if !needs.iter().any(|(c, _)| c == cur)
                && table.latest(cur).is_none_or(|(d, _)| d < today)
            {
                let from = table
                    .latest(cur)
                    .map_or(today - chrono::Days::new(400), |(d, _)| {
                        d + chrono::Days::new(1)
                    });
                needs.push((cur.clone(), from));
            }
        }
        Ok(Some(needs))
    })?;
    let Some(needs) = needs else {
        return Ok(FxRefresh {
            skipped: true,
            ..Default::default()
        });
    };
    let mut out = FxRefresh::default();
    // Une requête par date de départ : la BCE accepte plusieurs devises à la fois.
    let mut by_from: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
    for (cur, from) in needs {
        by_from.entry(from).or_default().push(cur);
    }
    for (from, curs) in by_from {
        match ecb::fetch(ecb::ECB_DATA, &curs, from).await {
            Ok(rates) => out.added += state.with_reader(|s| s.save_fx_rates(&rates, "bce"))?,
            Err(e) => {
                out.error.get_or_insert(e.to_string());
            }
        }
    }
    if out.error.is_none() {
        state.with_reader(|s| s.set_setting(REFRESHED_KEY, &today.to_string()))?;
    }
    Ok(out)
}

#[tauri::command]
pub async fn fx_refresh(state: State<'_, AppState>, force: bool) -> Result<FxRefresh> {
    refresh(&state, force, &[]).await
}

/// Change la devise d'un compte. `convert` : les montants déjà saisis étaient
/// dans l'ancienne devise et sont convertis au taux BCE de leur date.
#[tauri::command]
pub async fn set_account_currency(
    state: State<'_, AppState>,
    id: i64,
    currency: String,
    convert: bool,
) -> Result<Account> {
    let currency = currency.trim().to_ascii_uppercase();
    let old = state.with_store(|s| s.get_account(id))?.currency;
    // Les taux sont récupérés d'abord : la conversion en a besoin. Hors ligne,
    // la conversion échoue avec un message clair ; sans conversion, on continue.
    let r = refresh(&state, true, &[currency.clone(), old]).await?;
    let account = state
        .with_store(|s| s.set_account_currency(id, &currency, convert))
        .map_err(|e| match (&r.error, e) {
            (Some(net), Error::Invalid(m)) => Error::Invalid(format!("{m} ({net})")),
            (_, e) => e,
        })?;
    // Les taux couvrent maintenant tout l'historique du compte.
    if fx::is_foreign(&currency) {
        refresh(&state, true, &[]).await?;
    }
    Ok(account)
}

/// Taux saisi à la main : `rate` unités de devise pour 1 €.
#[tauri::command(async)]
pub fn set_fx_rate(
    state: State<'_, AppState>,
    currency: String,
    date: NaiveDate,
    rate: f64,
) -> Result<FxSummary> {
    state.with_store(|s| {
        s.set_fx_rate(&currency.trim().to_ascii_uppercase(), date, rate)?;
        s.fx_summary(today())
    })
}
