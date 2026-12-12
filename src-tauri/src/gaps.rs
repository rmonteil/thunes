//! « Ce qu'il manque » (what's missing): gathers what the vault knows to list
//! missing or outdated data (see `thunes_core::gaps`).

use std::collections::{BTreeMap, HashSet};

use chrono::{Local, NaiveDate};
use tauri::State;
use thunes_core::gaps::{self, Report};
use thunes_core::people::Scope;
use thunes_core::{Result, Store};

use crate::AppState;

const DISMISSED_KEY: &str = "data_gaps_dismissed";

fn dismissed(s: &Store) -> Result<HashSet<String>> {
    Ok(s.get_setting(DISMISSED_KEY)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

pub(crate) fn report(s: &Store, today: NaiveDate) -> Result<Report> {
    with_inputs(s, today, gaps::report)
}

/// Gathers the report's data only once; `f` can replay it at
/// other dates (reminder schedule) by changing `today`.
pub(crate) fn with_inputs<T>(
    s: &Store,
    today: NaiveDate,
    f: impl FnOnce(&gaps::Inputs) -> T,
) -> Result<T> {
    let accounts = s.list_accounts()?;
    let valuations = s.all_valuations()?;
    let profile = s.finance_profile()?;
    let links = s.list_links()?;
    let persons = s.list_persons()?;
    let me = s.me()?;
    let union = s.couple_union()?;
    let contracts = s.life_contracts()?;
    let payslips = s.list_payslips()?;
    let activities = s.list_activities()?;
    let invoices = s.list_invoices()?;
    let notice = s.tax_notice()?;
    let properties = s.list_properties()?;
    let market_deps: HashSet<String> = s
        .market_imports()?
        .into_iter()
        .map(|m| m.departement)
        .collect();
    let ops = s.operations_coverage()?;
    // Share of uncategorized expenses and forecast overdrafts: those from the indicators.
    let ind = if ops.is_empty() {
        None
    } else {
        Some(crate::finance::indicators_for(s, &Scope::default(), today)?)
    };
    let unknown_share = ind.as_ref().map_or(0.0, |i| i.spending.unknown_share);
    // PER engine verdict for the year-end reminder (only when relevant).
    let per_worth = if accounts
        .iter()
        .any(|a| a.kind == thunes_core::model::AccountKind::Per && !a.archived)
    {
        let ind_all = match &ind {
            Some(i) => Some(i.clone()),
            None => crate::finance::indicators_for(s, &Scope::default(), today).ok(),
        };
        ind_all
            .and_then(|i| {
                crate::salary::per_advice(s, &Scope::default(), today, &i)
                    .ok()
                    .flatten()
            })
            .map(|p| p.worth_it())
    } else {
        None
    };
    let overdrafts = ind.map(|i| i.forecast.overdrafts).unwrap_or_default();
    let mut crypto_issues: BTreeMap<String, usize> = BTreeMap::new();
    let crypto_txs = s.list_crypto_txs()?.len();
    if crypto_txs > 0 {
        let (report, _) = crate::crypto::compute(s)?;
        for i in &report.issues {
            *crypto_issues.entry(i.code.to_string()).or_default() += 1;
        }
    }
    let last_backup = s
        .get_setting("last_backup")?
        .and_then(|d| NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok());
    let dismissed = dismissed(s)?;
    let line_fees = s.line_fees(today)?;
    let drafts: Vec<String> = s.list_drafts()?.into_iter().map(|d| d.title).collect();
    Ok(f(&gaps::Inputs {
        today,
        accounts: &accounts,
        valuations: &valuations,
        profile: &profile,
        links: &links,
        persons: &persons,
        me,
        union,
        contracts: &contracts,
        payslips: &payslips,
        payslips_to_check: s.payslip_queue()?.len(),
        activities: &activities,
        invoices: &invoices,
        invoices_to_check: s.invoice_queue()?.len(),
        drafts: &drafts,
        tax_notice: notice.as_ref(),
        per_worth,
        properties: &properties,
        market_deps: &market_deps,
        ops: &ops,
        unknown_share,
        crypto_txs,
        crypto_issues: &crypto_issues,
        last_backup,
        dossier_sealed: s.dossier_input()?.sealed_on,
        dismissed: &dismissed,
        retirement: &s.retirement_records()?,
        overdrafts: &overdrafts,
        line_fees: &line_fees,
        reconcile: &s.reconcile_dues(today)?,
        rule_changes: &s.rule_changes(today)?,
    }))
}

#[tauri::command(async)]
pub fn data_gaps(state: State<'_, AppState>) -> Result<Report> {
    state.with_reader(|s| report(s, Local::now().date_naive()))
}

/// Dismisses an item (« je n'en ai pas », "I don't have one") or brings it back.
#[tauri::command(async)]
pub fn dismiss_data_gap(state: State<'_, AppState>, id: String, dismissed: bool) -> Result<()> {
    state.with_store(|s| {
        let mut set = self::dismissed(s)?;
        if dismissed && thunes_core::gaps::NOT_DISMISSABLE.contains(&id.as_str()) {
            return Err(thunes_core::Error::Invalid(
                "ce point ne peut pas être ignoré : il change tout le calcul".into(),
            ));
        }
        if dismissed {
            set.insert(id);
        } else {
            set.remove(&id);
        }
        let mut list: Vec<&String> = set.iter().collect();
        list.sort();
        s.set_setting(DISMISSED_KEY, &serde_json::to_string(&list).expect("JSON"))
    })
}
