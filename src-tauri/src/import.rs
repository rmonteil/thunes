//! Statement import commands: preview (without writing), then saving
//! what was approved, history and undo.

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::import::{self, analyze::Analysis};
use thunes_core::model::Cents;
use thunes_core::store::{ImportCommit, ImportRecord, ImportSummary, MisreadImport};
use thunes_core::{Error, Result};

use crate::AppState;

#[derive(Serialize)]
pub struct ImportPreview {
    file_name: String,
    file_hash: String,
    format: String,
    institution: Option<String>,
    account_hint: Option<String>,
    /// Guessed contract type (PER, life insurance…), for a new account.
    account_kind: Option<thunes_core::model::AccountKind>,
    /// Account used for the analysis (chosen, or guessed).
    account_id: Option<i64>,
    suggested: bool,
    analysis: Analysis,
}

/// A trade confirmation (avis d'opéré) or a coupon statement is not an account statement: it is
/// read from the PEA or securities account page (portfolio holdings).
fn not_a_trade_notice(name: &str, bytes: &[u8]) -> Result<()> {
    use thunes_core::securities::boursobank::{DocKind, parse_file};
    if (name.to_ascii_lowercase().ends_with(".pdf") || bytes.starts_with(b"%PDF")) && {
        let d = parse_file(name, bytes);
        d.kind == DocKind::Operations && !d.txs.is_empty()
    } {
        return Err(Error::Invalid(format!(
            "« {name} » est un avis d'opéré ou un relevé de coupons : importe-le depuis la fiche de ton PEA ou compte-titres (Patrimoine › Mes comptes), rubrique « Lignes du portefeuille »"
        )));
    }
    Ok(())
}

/// Thunes account suggested for a file: first the one whose IBAN provided
/// by the bank contains the account number written in the file, then the
/// usual suggestion (previous imports, institution).
fn suggest_account(
    s: &thunes_core::Store,
    hint: Option<&str>,
    institution: Option<&str>,
    kind: Option<thunes_core::model::AccountKind>,
) -> Result<Option<i64>> {
    if let Some(hint) = hint {
        for link in s.list_links()? {
            if link.provider != thunes_core::model::Provider::EnableBanking {
                continue;
            }
            let Ok(cfg) = serde_json::from_str::<thunes_sync::enable_banking::Config>(
                &s.link_config(link.id)?,
            ) else {
                continue;
            };
            for a in &cfg.accounts {
                if let Some(iban) = &a.iban
                    && import::account_number_in_iban(hint, iban)
                    && let Some(id) = s.find_linked_account(link.id, &a.uid)?
                {
                    return Ok(Some(id));
                }
            }
        }
    }
    s.suggest_import_account(hint, institution, kind)
}

/// Reads the file and builds the preview. Saves nothing.
#[tauri::command]
pub async fn import_preview(
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
    account_id: Option<i64>,
    closing_date: Option<NaiveDate>,
    closing_cents: Option<Cents>,
) -> Result<ImportPreview> {
    let name = file_name.clone();
    let (parsed, hash) = tauri::async_runtime::spawn_blocking(move || {
        let hash = import::file_hash(&bytes);
        not_a_trade_notice(&name, &bytes)?;
        import::parse(&name, &bytes).map(|p| (p, hash))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;

    state.with_store(|s| {
        let (account_id, suggested) = match account_id {
            Some(id) => (Some(id), false),
            None => {
                let g = suggest_account(
                    s,
                    parsed.account_hint.as_deref(),
                    parsed.institution.as_deref(),
                    parsed.account_kind,
                )?;
                (g, g.is_some())
            }
        };
        let (known, existing) = match account_id {
            Some(id) => (s.existing_operations(id)?, s.existing_valuations(id)?),
            None => Default::default(),
        };
        let previous = s.previous_import_of(&hash)?;
        let closing = closing_date.zip(closing_cents);
        let analysis = import::analyze(
            &parsed,
            &known,
            &existing,
            closing,
            previous.as_deref(),
            Local::now().date_naive(),
        );
        Ok(ImportPreview {
            file_name,
            file_hash: hash,
            format: parsed.format,
            institution: parsed.institution,
            account_hint: parsed.account_hint,
            account_kind: parsed.account_kind,
            account_id,
            suggested,
            analysis,
        })
    })
}

#[tauri::command(async)]
pub fn import_commit(state: State<'_, AppState>, input: ImportCommit) -> Result<ImportSummary> {
    state.with_store(|s| s.commit_import(&input))
}

#[tauri::command(async)]
pub fn list_imports(state: State<'_, AppState>) -> Result<Vec<ImportRecord>> {
    state.with_store(|s| s.list_imports())
}

/// Imports misread by an older version, to be removed and redone.
#[tauri::command(async)]
pub fn misread_imports(state: State<'_, AppState>) -> Result<Vec<MisreadImport>> {
    state.with_reader(|s| s.misread_imports())
}

#[tauri::command(async)]
pub fn undo_import(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.undo_import(id))
}

#[tauri::command(async)]
pub fn list_operations(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<Vec<import::ParsedOp>> {
    state.with_store(|s| s.list_operations(account_id, 200))
}

// ------------------------------------------------------------ bulk import

/// An account found in a file (a multi-account statement yields several).
#[derive(Serialize)]
pub struct BatchSection {
    file_name: String,
    file_hash: String,
    /// Position of the account in the file, and number of accounts in the file.
    index: usize,
    count: usize,
    parsed: import::Parsed,
    account_id: Option<i64>,
    suggested: bool,
    previous_import: Option<String>,
}

/// Bulk import, step 1: reads a file (called file by file
/// to show progress). Saves nothing.
#[tauri::command]
pub async fn import_batch_read(
    state: State<'_, AppState>,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<Vec<BatchSection>> {
    let name = file_name.clone();
    let (all, hash) = tauri::async_runtime::spawn_blocking(move || {
        let hash = import::file_hash(&bytes);
        not_a_trade_notice(&name, &bytes)?;
        import::parse_many(&name, &bytes).map(|p| (p, hash))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    state.with_store(|s| {
        let previous = s.previous_import_of(&hash)?;
        let count = all.len();
        all.into_iter()
            .enumerate()
            .map(|(index, parsed)| {
                let g = suggest_account(
                    s,
                    parsed.account_hint.as_deref(),
                    parsed.institution.as_deref(),
                    parsed.account_kind,
                )?;
                Ok(BatchSection {
                    file_name: file_name.clone(),
                    file_hash: hash.clone(),
                    index,
                    count,
                    parsed,
                    account_id: g,
                    suggested: g.is_some(),
                    previous_import: previous.clone(),
                })
            })
            .collect()
    })
}

#[derive(serde::Deserialize)]
pub struct BatchItem {
    parsed: import::Parsed,
    account_id: Option<i64>,
    previous_import: Option<String>,
}

/// Bulk import, step 2: preview of each statement with its account.
/// Statements of the same account are analyzed from oldest to newest,
/// each one seeing the transactions of the previous ones: a transaction present on
/// two overlapping statements is counted only once.
#[tauri::command(async)]
pub fn import_batch_analyze(
    state: State<'_, AppState>,
    items: Vec<BatchItem>,
) -> Result<Vec<Analysis>> {
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let mut order: Vec<usize> = (0..items.len()).collect();
        let start = |i: usize| {
            let p = &items[i].parsed;
            p.operations
                .iter()
                .map(|o| o.date)
                .chain(p.balances.iter().map(|b| b.date))
                .min()
        };
        order.sort_by_key(|&i| (start(i), i));
        let mut known: std::collections::HashMap<i64, Vec<import::ExistingOp>> = Default::default();
        let mut out: Vec<Option<Analysis>> = (0..items.len()).map(|_| None).collect();
        for i in order {
            let item = &items[i];
            let (ops, vals) = match item.account_id {
                Some(id) => {
                    let list = match known.entry(id) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(s.existing_operations(id)?)
                        }
                    };
                    (list.clone(), s.existing_valuations(id)?)
                }
                None => Default::default(),
            };
            let a = import::analyze(
                &item.parsed,
                &ops,
                &vals,
                None,
                item.previous_import.as_deref(),
                today,
            );
            if let Some(id) = item.account_id {
                let list = known.get_mut(&id).expect("loaded");
                list.extend(a.operations.iter().filter(|o| !o.duplicate).map(|o| {
                    import::ExistingOp {
                        date: o.op.date,
                        amount_cents: o.op.amount_cents,
                        fingerprint: o.fingerprint.clone(),
                        from_bank: false,
                    }
                }));
            }
            out[i] = Some(a);
        }
        Ok(out.into_iter().map(|a| a.expect("analyzed")).collect())
    })
}
