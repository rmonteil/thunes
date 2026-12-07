//! Couche Tauri : expose le cœur métier (`thunes-core`) à l'interface.

mod assistant;
mod background;
mod bilan;
mod crypto;
mod declaration;
mod dossier;
mod drafts;
mod dragdrop;
mod finance;
mod freelance;
mod fx;
mod gaps;
mod import;
mod joint;
mod operations;
mod passive;
mod people;
mod projections;
mod projects;
mod recap;
mod retirement;
mod salary;
mod securities;
mod standing;
mod sync;

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{Datelike, Local, NaiveDate};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use thunes_core::analytics::Dashboard;
use thunes_core::dvf;
use thunes_core::loan::{Loan, LoanSummary};
use thunes_core::loan_table::ParsedTable;
use thunes_core::model::{Account, Cents, NewAccount, Valuation};
use thunes_core::people::Scope;
use thunes_core::realestate::{Property, PropertyReport};
use thunes_core::store::{Commune, MarketImport};
use thunes_core::vault::VaultPaths;
use thunes_core::{Error, Result, Store};

pub(crate) struct AppState {
    paths: VaultPaths,
    store: Mutex<Option<Store>>,
}

impl AppState {
    pub(crate) fn with_store<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let guard = self.store.lock().expect("verrou empoisonné");
        let store = guard
            .as_ref()
            .ok_or_else(|| Error::Invalid("coffre verrouillé".into()))?;
        f(store)
    }

    pub(crate) fn is_unlocked(&self) -> bool {
        self.store.lock().expect("verrou empoisonné").is_some()
    }
}

#[derive(Serialize)]
struct VaultStatus {
    exists: bool,
    unlocked: bool,
    location: PathBuf,
}

#[tauri::command]
fn vault_status(state: State<'_, AppState>) -> VaultStatus {
    VaultStatus {
        exists: state.paths.exists(),
        unlocked: state.store.lock().expect("verrou empoisonné").is_some(),
        location: state.paths.db.clone(),
    }
}

/// Crée ou ouvre le coffre. La dérivation de clé (Argon2id) est volontairement
/// lente : on la fait hors du thread principal.
#[tauri::command]
async fn unlock(
    app: AppHandle,
    state: State<'_, AppState>,
    password: String,
    create: bool,
) -> Result<()> {
    let paths = state.paths.clone();
    let store = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        if create {
            Store::create(&paths, &password)
        } else {
            Store::open(&paths, &password)
        }
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    *state.store.lock().expect("verrou empoisonné") = Some(store);
    background::after_unlock(&app);
    Ok(())
}

/// Écrit une sauvegarde chiffrée dans le dossier Documents et renvoie son chemin.
#[tauri::command]
fn export_backup(app: AppHandle, state: State<'_, AppState>) -> Result<PathBuf> {
    let bytes = state.with_store(|s| s.backup_bytes(&state.paths))?;
    let dir = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| Error::Invalid(e.to_string()))?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!(
        "thunes-sauvegarde-{}.thunes",
        Local::now().format("%Y-%m-%d")
    ));
    std::fs::write(&path, bytes)?;
    state.with_store(|s| s.set_setting("last_backup", &Local::now().date_naive().to_string()))?;
    Ok(path)
}

#[tauri::command]
fn last_backup(state: State<'_, AppState>) -> Result<Option<String>> {
    state.with_store(|s| s.get_setting("last_backup"))
}

/// Remplace le coffre par une sauvegarde (vérifiée avec son mot de passe), puis l'ouvre.
#[tauri::command]
async fn restore_backup(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    password: String,
) -> Result<()> {
    *state.store.lock().expect("verrou empoisonné") = None;
    let paths = state.paths.clone();
    let store = tauri::async_runtime::spawn_blocking(move || {
        let password = zeroize::Zeroizing::new(password);
        thunes_core::vault::restore_backup(&paths, &bytes, &password)?;
        Store::open(&paths, &password)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    *state.store.lock().expect("verrou empoisonné") = Some(store);
    Ok(())
}

/// Change le mot de passe du coffre : copie re-chiffrée, remplacement, réouverture.
#[tauri::command]
async fn change_password(state: State<'_, AppState>, old: String, new: String) -> Result<()> {
    let old = zeroize::Zeroizing::new(old);
    let new = zeroize::Zeroizing::new(new);
    state.with_store(|s| s.prepare_rekey(&state.paths, &old, &new))?;
    // Le coffre doit être fermé pour remplacer ses fichiers.
    *state.store.lock().expect("verrou empoisonné") = None;
    let paths = state.paths.clone();
    let store = tauri::async_runtime::spawn_blocking(move || {
        thunes_core::vault::finish_rekey(&paths)?;
        Store::open(&paths, &new)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    *state.store.lock().expect("verrou empoisonné") = Some(store);
    Ok(())
}

#[tauri::command]
fn lock(app: AppHandle, state: State<'_, AppState>) {
    *state.store.lock().expect("verrou empoisonné") = None;
    dossier::wipe_open_files(&app);
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>> {
    state.with_store(|s| s.list_accounts())
}

#[tauri::command]
fn create_account(state: State<'_, AppState>, input: NewAccount) -> Result<Account> {
    state.with_store(|s| s.create_account(&input))
}

#[tauri::command]
fn update_account(
    state: State<'_, AppState>,
    id: i64,
    input: NewAccount,
    archived: bool,
) -> Result<Account> {
    state.with_store(|s| s.update_account(id, &input, archived))
}

#[tauri::command]
fn delete_account(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| sync::delete_account(s, id))
}

#[tauri::command]
fn list_valuations(state: State<'_, AppState>, account_id: i64) -> Result<Vec<Valuation>> {
    state.with_store(|s| s.list_valuations(account_id))
}

/// Fiche d'un compte : encours recalculé, soldes par mois, mouvements à part.
#[tauri::command]
fn account_history(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<thunes_core::history::AccountHistory> {
    state.with_store(|s| s.account_history(account_id, chrono::Local::now().date_naive()))
}

#[tauri::command]
fn set_valuation(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    value_cents: Cents,
    invested_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| {
        s.set_valuation_with_invested(account_id, date, value_cents, invested_cents, "manual")
    })
}

#[tauri::command]
fn delete_valuation(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_valuation(id))
}

/// Versement du jour : le total versé se cumule tout seul ; sans valeur
/// connue, Thunes l'estime.
#[tauri::command]
fn add_deposit(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    amount_cents: Cents,
    value_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| s.add_deposit(account_id, date, amount_cents, value_cents))
}

/// Ligne dont la valeur est inconnue (« je ne sais pas ») : elle sera estimée.
#[tauri::command]
fn set_unknown_value(
    state: State<'_, AppState>,
    account_id: i64,
    date: NaiveDate,
    invested_cents: Cents,
) -> Result<Valuation> {
    state.with_store(|s| s.set_unknown_value(account_id, date, invested_cents))
}

#[tauri::command]
fn update_valuation(
    state: State<'_, AppState>,
    id: i64,
    date: NaiveDate,
    value_cents: Option<Cents>,
    invested_cents: Option<Cents>,
) -> Result<Valuation> {
    state.with_store(|s| s.update_valuation(id, date, value_cents, invested_cents))
}

/// Transforme des « versements du jour » saisis par erreur en cumul.
#[tauri::command]
fn cumulate_invested(state: State<'_, AppState>, account_id: i64) -> Result<()> {
    state.with_store(|s| s.cumulate_invested(account_id))
}

/// Tableau de bord d'un périmètre (personnes, types de patrimoine) ; sans
/// périmètre, tout le foyer.
#[tauri::command]
fn get_dashboard(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Dashboard> {
    state.with_store(|s| s.dashboard(&scope.unwrap_or_default(), Local::now().date_naive()))
}

// ------------------------------------------------------------------ immobilier

#[tauri::command]
fn create_property(
    state: State<'_, AppState>,
    name: String,
    institution: String,
    property: Property,
) -> Result<Property> {
    state.with_store(|s| s.create_property(&name, &institution, &property))
}

#[tauri::command]
fn update_property(
    state: State<'_, AppState>,
    account_id: i64,
    name: String,
    institution: String,
    archived: bool,
    property: Property,
) -> Result<Property> {
    state.with_store(|s| s.update_property(account_id, &name, &institution, archived, &property))
}

#[tauri::command]
fn list_properties(state: State<'_, AppState>) -> Result<Vec<Property>> {
    state.with_store(|s| s.list_properties())
}

#[tauri::command]
fn get_property_report(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<Option<PropertyReport>> {
    state.with_store(|s| match s.get_property(account_id)? {
        Some(_) => s
            .property_report(account_id, Local::now().date_naive())
            .map(Some),
        None => Ok(None),
    })
}

/// « Et si je remboursais ? » : simulation d'un remboursement anticipé, sans rien enregistrer.
#[tauri::command]
fn loan_prepay_simulation(
    state: State<'_, AppState>,
    account_id: i64,
    index: usize,
    amount_cents: i64,
    keep_payment: bool,
) -> Result<thunes_core::loan::PrepaySimulation> {
    state.with_store(|s| {
        let p = s
            .get_property(account_id)?
            .ok_or_else(|| Error::Invalid("Bien introuvable.".into()))?;
        let loan = p
            .loans
            .get(index)
            .ok_or_else(|| Error::Invalid("Prêt introuvable.".into()))?;
        Ok(thunes_core::loan::simulate_prepayment(
            loan,
            Local::now().date_naive(),
            amount_cents,
            keep_payment,
        ))
    })
}

/// Aperçu d'un prêt pendant la saisie (tableau, coût total, TAEG).
#[tauri::command]
fn loan_preview(loan: Loan) -> Result<LoanSummary> {
    thunes_core::loan::validate(&loan)?;
    Ok(thunes_core::loan::summary(
        0,
        &loan,
        Local::now().date_naive(),
    ))
}

/// Lit le tableau d'amortissement de la banque, sans rien enregistrer.
#[tauri::command]
async fn loan_table_preview(
    file_name: String,
    bytes: Vec<u8>,
    first_due: NaiveDate,
) -> Result<ParsedTable> {
    tauri::async_runtime::spawn_blocking(move || {
        // pdf-extract peut paniquer sur un PDF mal formé : erreur, pas arrêt de l'app
        std::panic::catch_unwind(|| thunes_core::loan_table::parse(&file_name, &bytes, first_due))
            .unwrap_or_else(|_| Err(Error::Invalid("Ce PDF est illisible.".into())))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command]
fn market_imports(state: State<'_, AppState>) -> Result<Vec<MarketImport>> {
    state.with_store(|s| s.market_imports())
}

#[tauri::command]
fn market_communes(state: State<'_, AppState>, departement: String) -> Result<Vec<Commune>> {
    let dep = dvf::normalize_departement(&departement)?;
    state.with_store(|s| s.market_communes(&dep))
}

#[derive(Clone, Serialize)]
struct MarketProgress {
    departement: String,
    year: i32,
    step: usize,
    steps: usize,
}

/// Télécharge les ventes d'un département (un fichier par année, de l'ordre de
/// quelques dizaines de Mo), en tire les prix médians au m² et les range dans
/// le coffre. Seul le code du département est envoyé à data.gouv.fr.
#[tauri::command]
async fn import_market_prices(
    app: AppHandle,
    state: State<'_, AppState>,
    departement: String,
) -> Result<MarketImport> {
    let dep = dvf::normalize_departement(&departement)?;
    let this_year = Local::now().year();
    let years: Vec<i32> = (this_year - 6..=this_year).collect();

    let client = reqwest::Client::new();
    let mut files = Vec::new();
    for (i, year) in years.iter().enumerate() {
        let _ = app.emit(
            "market-progress",
            MarketProgress {
                departement: dep.clone(),
                year: *year,
                step: i + 1,
                steps: years.len(),
            },
        );
        let url = dvf::department_url(*year, &dep);
        let net =
            |e: reqwest::Error| Error::Invalid(format!("téléchargement impossible ({year}) : {e}"));
        let resp = client.get(&url).send().await.map_err(net)?;
        // année pas (encore ou plus) publiée
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let bytes = resp
            .error_for_status()
            .map_err(net)?
            .bytes()
            .await
            .map_err(net)?;
        files.push((*year, bytes));
    }

    // Décompression et agrégation hors du thread principal.
    let (stats, found) = tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let mut agg = dvf::Aggregator::new();
        let mut found = Vec::new();
        for (year, bytes) in files {
            let reader = flate2::read::MultiGzDecoder::new(&bytes[..]);
            agg.add_csv(std::io::BufReader::new(reader))?;
            found.push(year);
        }
        Ok((agg.finish(), found))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;

    if found.is_empty() {
        return Err(Error::Invalid(format!(
            "aucune donnée DVF disponible pour le département {dep}"
        )));
    }
    state.with_store(|s| {
        s.replace_market_prices(&dep, &found, &stats)?;
        s.market_imports()?
            .into_iter()
            .find(|m| m.departement == dep)
            .ok_or(Error::NotFound)
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![background::MINIMIZED_ARG]),
        ))
        .manage(dragdrop::Dropped::default())
        .on_window_event(|w, e| {
            dragdrop::on_window_event(w, e);
            background::on_window_event(w, e);
        })
        .setup(|app| {
            // ~/.local/share/fr.thunes.app sous Ubuntu
            let dir = app.path().app_data_dir()?;
            app.manage(AppState {
                paths: VaultPaths::in_dir(&dir),
                store: Mutex::new(None),
            });
            // Copies en clair de documents ouverts lors d'une session précédente.
            dossier::wipe_open_files(app.handle());
            app.manage(background::Background::load(&dir));
            background::setup(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_status,
            unlock,
            lock,
            export_backup,
            last_backup,
            restore_backup,
            change_password,
            list_accounts,
            create_account,
            update_account,
            delete_account,
            list_valuations,
            set_valuation,
            account_history,
            delete_valuation,
            add_deposit,
            set_unknown_value,
            update_valuation,
            cumulate_invested,
            get_dashboard,
            create_property,
            list_properties,
            update_property,
            get_property_report,
            loan_prepay_simulation,
            loan_preview,
            loan_table_preview,
            market_imports,
            market_communes,
            import_market_prices,
            import::import_preview,
            import::import_commit,
            import::list_imports,
            import::undo_import,
            import::misread_imports,
            import::list_operations,
            import::import_batch_read,
            import::import_batch_analyze,
            sync::list_links,
            sync::delete_link,
            sync::add_coinbase,
            sync::add_binance,
            securities::positions_view,
            securities::security_search,
            securities::position_save,
            securities::position_delete,
            securities::securities_set_cash,
            securities::security_update,
            securities::security_set_price,
            securities::quotes_refresh,
            fx::fx_currencies,
            fx::fx_summary,
            fx::fx_refresh,
            fx::set_account_currency,
            fx::set_fx_rate,
            securities::securities_import_preview,
            securities::securities_import_commit,
            securities::sec_txs,
            securities::sec_tx_delete,
            securities::portfolio_allocation,
            crypto::crypto_view,
            crypto::crypto_import_preview,
            crypto::crypto_import,
            crypto::crypto_refresh,
            crypto::crypto_set_price,
            crypto::crypto_review,
            crypto::crypto_set_platform,
            crypto::crypto_forget_platform,
            crypto::crypto_use_history,
            sync::bank_setup,
            sync::bank_authorize,
            sync::bank_complete,
            sync::sync_link,
            sync::sync_all,
            sync::bank_fetch_history,
            sync::bank_accounts,
            sync::set_bank_account_followed,
            operations::operations_overview,
            operations::set_operations_category,
            operations::custom_categories,
            operations::save_custom_category,
            operations::delete_custom_category,
            operations::preview_category_rule,
            operations::save_category_rule,
            operations::set_operation_note,
            operations::set_operation_splits,
            operations::edit_operations_tags,
            operations::rename_tag,
            operations::operations_review,
            operations::mark_operations_reviewed,
            operations::dismiss_rule_suggestion,
            projections::projection_context,
            projections::save_scenarios,
            projections::run_projections,
            retirement::retirement_overview,
            retirement::retirement_preview,
            retirement::save_retirement_record,
            retirement::set_budget_pension,
            retirement::retirement_read,
            finance::finance_profile,
            finance::save_finance_profile,
            finance::usages,
            finance::set_usages,
            finance::account_meta,
            finance::set_account_meta,
            finance::fee_estimate,
            finance::typical_fee,
            finance::delete_category_rule,
            finance::finance_indicators,
            recap::monthly_recap,
            gaps::data_gaps,
            gaps::dismiss_data_gap,
            people::list_persons,
            people::create_person,
            people::update_person,
            people::delete_person,
            people::get_account_owners,
            people::set_account_owners,
            people::transmission_report,
            people::save_donation,
            people::delete_donation,
            people::simulate_gift,
            people::life_insurance_report,
            people::succession_report,
            people::save_life_contract,
            people::standard_clause,
            people::couple_union,
            people::set_couple_union,
            people::plan_gift,
            people::record_gift,
            people::account_dismemberment,
            joint::joint_overview,
            joint::save_joint_settings,
            joint::joint_preview,
            joint::save_joint_plan,
            joint::delete_joint_plan,
            joint::set_joint_paid,
            passive::passive_income,
            salary::salary_overview,
            projects::projects_overview,
            projects::save_project,
            projects::delete_project,
            projects::add_to_project,
            projects::set_project_done,
            projects::project_checks,
            standing::standing_overview,
            standing::list_standing_orders,
            standing::save_standing_order,
            standing::delete_standing_order,
            standing::dismiss_standing_suggestion,
            standing::standing_checks,
            salary::save_payslip,
            salary::delete_payslip,
            salary::payslip_checks,
            salary::payslip_era,
            salary::save_pay_extra,
            salary::delete_pay_extra,
            salary::payslip_read,
            salary::payslip_queue,
            salary::enqueue_payslips,
            salary::set_payslip_queue,
            drafts::pending_work,
            drafts::get_draft,
            drafts::save_draft,
            drafts::delete_draft,
            salary::link_salary_budget,
            salary::tax_notice,
            salary::per_verdict,
            declaration::declaration_guide,
            declaration::declaration_check,
            declaration::declaration_set_op,
            salary::household_tax_estimate,
            salary::set_tax_notice,
            freelance::freelance_overview,
            freelance::save_activity,
            freelance::delete_activity,
            freelance::save_invoice,
            freelance::delete_invoice,
            freelance::set_invoice_paid,
            freelance::invoice_checks,
            freelance::next_invoice_number,
            freelance::invoice_read,
            freelance::invoice_queue,
            freelance::enqueue_invoices,
            freelance::set_invoice_queue,
            freelance::link_freelance_budget,
            dragdrop::read_dropped_file,
            dossier::documents_list,
            dossier::document_add,
            dossier::document_update,
            dossier::document_delete,
            dossier::document_open,
            dossier::document_save_copy,
            dossier::dossier_view,
            dossier::dossier_save,
            dossier::dossier_print,
            dossier::dossier_seal,
            bilan::bilan_preview,
            bilan::bilan_export,
            bilan::bilan_open,
            background::background_settings,
            background::set_background_settings,
            background::discreet_mode,
            background::set_discreet_mode,
            background::set_autostart,
            background::test_reminder,
            assistant::assistant_settings,
            assistant::assistant_save,
            assistant::assistant_detect,
            assistant::assistant_ask,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Thunes");
}
