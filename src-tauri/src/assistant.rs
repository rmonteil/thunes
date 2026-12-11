//! Optional local AI assistant: settings, engine detection, and
//! conversation where the model queries Thunes's engines through read-only
//! tools. The tools call exactly the same commands as the
//! screens: a single source for every figure.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Poll, Waker};
use std::time::Instant;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};
use thunes_core::assistant::{self, EngineKind, Settings, calc, cloud, facts};
use thunes_core::ledger::{Direction, Filter};
use thunes_core::people::Scope;
use thunes_core::{Error, Result};
use thunes_sync::llm::{self, Engine, Found, Msg};

use crate::AppState;

const SETTINGS_KEY: &str = "assistant";
/// Maximum number of model ↔ tools round trips for one question.
const MAX_ROUNDS: usize = 6;
/// Maximum size of a tool result sent to the model (characters).
const TOOL_CHARS: usize = 8_000;
/// Previous conversation turns sent back to the model.
const HISTORY_TURNS: usize = 8;

/// Message of a question stopped by the user (the screen recognizes it).
pub(crate) const STOPPED: &str = "question arrêtée";

/// Incremented by « Arrêter » (stop): every question started before is stopped.
static STOPS: AtomicU64 = AtomicU64::new(0);
/// Questions waiting for a local engine, woken up by « Arrêter ».
static WAITING: Mutex<Vec<Waker>> = Mutex::new(Vec::new());

/// Number identifying a question that starts now.
pub(crate) fn question_started() -> u64 {
    STOPS.load(Ordering::SeqCst)
}

/// True if the user stopped this question.
pub(crate) fn stopped(question: u64) -> bool {
    STOPS.load(Ordering::SeqCst) != question
}

/// « Arrêter » button: stops the question in progress (the program launched
/// for Claude or ChatGPT is closed, the request to the local engine dropped).
#[tauri::command]
pub fn assistant_stop() {
    STOPS.fetch_add(1, Ordering::SeqCst);
    for w in WAITING
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
    {
        w.wake();
    }
}

/// Waits for `task`, unless the user stops the question first.
async fn unless_stopped<T: Send + 'static>(
    question: u64,
    task: impl Future<Output = T> + Send + 'static,
) -> Result<T> {
    let mut handle = tauri::async_runtime::spawn(task);
    let out = std::future::poll_fn(|cx| {
        if stopped(question) {
            return Poll::Ready(None);
        }
        if let Ok(mut w) = WAITING.lock() {
            w.push(cx.waker().clone());
        }
        match Pin::new(&mut handle).poll(cx) {
            Poll::Ready(r) => Poll::Ready(Some(r)),
            Poll::Pending => Poll::Pending,
        }
    })
    .await;
    match out {
        Some(r) => r.map_err(|e| Error::Invalid(e.to_string())),
        None => {
            handle.abort();
            Err(Error::Invalid(STOPPED.into()))
        }
    }
}

pub(crate) fn load(state: &AppState) -> Result<Settings> {
    state.with_store(|s| {
        Ok(s.get_setting(SETTINGS_KEY)?
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default())
    })
}

#[tauri::command(async)]
pub fn assistant_settings(state: State<'_, AppState>) -> Result<Settings> {
    load(&state)
}

#[tauri::command(async)]
pub fn assistant_save(state: State<'_, AppState>, settings: Settings) -> Result<()> {
    if !settings.engine.is_cloud() && !assistant::is_local_url(&settings.url) {
        return Err(Error::Invalid(
            "l'assistant ne parle qu'à un moteur installé sur cet ordinateur : l'adresse doit commencer par http://127.0.0.1 ou http://localhost".into(),
        ));
    }
    let json = serde_json::to_string(&settings).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.set_setting(SETTINGS_KEY, &json))
}

/// Engines found on this computer (Ollama, llama.cpp, LM Studio) and their models.
#[tauri::command]
pub async fn assistant_detect(app: AppHandle) -> Result<Vec<Found>> {
    let extra = load(&app.state::<AppState>()).ok().map(|s| s.url);
    Ok(llm::detect(extra.as_deref()).await)
}

/// Claude Code and Codex: installed? signed in? (no question is asked of the model).
#[tauri::command]
pub async fn assistant_accounts() -> Result<Vec<crate::cloud::Account>> {
    tauri::async_runtime::spawn_blocking(|| {
        let claude = std::thread::spawn(|| crate::cloud::account(EngineKind::ClaudeCode));
        let codex = crate::cloud::account(EngineKind::Codex);
        vec![
            claude
                .join()
                .unwrap_or_else(|_| crate::cloud::account(EngineKind::ClaudeCode)),
            codex,
        ]
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))
}

#[derive(Debug, Clone, Serialize)]
pub struct TestReply {
    pub text: String,
    pub seconds: f64,
}

/// « Tester » (test) button: a tiny question, without any Thunes data.
#[tauri::command]
pub async fn assistant_test(kind: EngineKind, model: String) -> Result<TestReply> {
    if !kind.is_cloud() {
        return Err(Error::Invalid("le test concerne Claude ou ChatGPT".into()));
    }
    let started = Instant::now();
    let text = tauri::async_runtime::spawn_blocking(move || {
        crate::cloud::ask(
            kind,
            &model,
            "Réponds en un seul mot.",
            "Réponds seulement : OK",
            question_started(),
        )
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
    .map_err(Error::Invalid)?;
    Ok(TestReply {
        text: text.trim().chars().take(200).collect(),
        seconds: (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    })
}

/// A previous conversation turn, kept by the screen.
#[derive(Debug, Clone, Deserialize)]
pub struct Turn {
    pub role: String,
    pub content: String,
}

/// Thunes page a piece of information comes from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Source {
    pub tool: String,
    pub label: String,
    pub view: String,
    pub tab: String,
    /// Arguments (transaction filters, computed expression).
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    pub text: String,
    /// Visual part (OpenUI Lang program), drawn by the screen.
    pub ui: Option<String>,
    pub sources: Vec<Source>,
    /// Numbers in the answer absent from the data read: to be checked.
    pub unverified: Vec<String>,
    /// The model answered without consulting any data.
    pub no_data: bool,
    pub seconds: f64,
}

fn date_arg(args: &Value, key: &str) -> Option<NaiveDate> {
    args.get(key)
        .and_then(Value::as_str)
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
}

fn text_arg(args: &Value, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn to_value<T: Serialize>(r: Result<T>) -> Result<Value> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| Error::Invalid(e.to_string())))
}

/// People in the household (results only cite their identifier).
fn persons<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<Value> {
    let list = crate::people::list_persons(app.state::<AppState>())?;
    Ok(list
        .iter()
        .map(|p| json!({"id": p.id, "nom": p.name}))
        .collect())
}

/// Tells the model which people the figures are about, when the screen is
/// filtered on some of them (the tools then answer for them only).
fn scope_note<R: tauri::Runtime>(app: &AppHandle<R>, scope: &Scope) -> String {
    if scope.persons.is_empty() {
        return String::new();
    }
    let names: Vec<String> = crate::people::list_persons(app.state::<AppState>())
        .map(|list| {
            list.into_iter()
                .filter(|p| scope.persons.contains(&p.id))
                .map(|p| p.name)
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        return String::new();
    }
    assistant::scope_note(&names)
}

/// Removes from an object the keys too heavy for the model.
fn without(mut v: Value, keys: &[&str]) -> Value {
    if let Value::Object(o) = &mut v {
        for k in keys {
            o.remove(*k);
        }
    }
    v
}

/// Keeps one point per month (the last known of each month) over the last 13 months.
fn monthly(history: Option<&Value>) -> Value {
    let mut by_month: Vec<(String, Value)> = Vec::new();
    for p in history.and_then(Value::as_array).into_iter().flatten() {
        let Some(month) = p
            .get("date")
            .and_then(Value::as_str)
            .map(|d| d.chars().take(7).collect::<String>())
        else {
            continue;
        };
        let point = json!({"date": p["date"], "total_cents": p["total_cents"]});
        match by_month.last_mut() {
            Some((m, last)) if *m == month => *last = point,
            _ => by_month.push((month, point)),
        }
    }
    let n = by_month.len();
    Value::Array(
        by_month
            .into_iter()
            .skip(n.saturating_sub(13))
            .map(|(_, p)| p)
            .collect(),
    )
}

/// Runs a tool: each tool calls the command of the corresponding screen.
pub(crate) fn run_tool<R: tauri::Runtime>(
    app: &AppHandle<R>,
    name: &str,
    args: &Value,
    scope: &Scope,
) -> Result<Value> {
    let st = || app.state::<AppState>();
    // The person filter shown on screen: the tools answer for it, like the pages.
    let sc = || Some(scope.clone());
    match name {
        "patrimoine" => {
            let d = to_value(crate::get_dashboard(st(), sc()))?;
            let history = monthly(d.get("history"));
            let mut d = without(d, &["history"]);
            d["evolution_par_mois"] = history;
            d["personnes"] = persons(app)?;
            Ok(d)
        }
        "budget" => to_value(crate::finance::finance_indicators(st(), sc())),
        "operations" => {
            let direction = match text_arg(args, "sens").as_str() {
                "credits" => Direction::Credits,
                "debits" => Direction::Debits,
                _ => Direction::All,
            };
            let category = text_arg(args, "categorie");
            let filter = Filter {
                text: text_arg(args, "texte"),
                categories: if category.is_empty() {
                    vec![]
                } else {
                    vec![category]
                },
                from: date_arg(args, "du"),
                to: date_arg(args, "au"),
                direction,
                limit: Some(40),
                ..Default::default()
            };
            to_value(crate::operations::operations_overview(
                st(),
                sc(),
                Some(filter),
            ))
        }
        "impot" => Ok(json!({
            "avis_d_impot": to_value(crate::salary::tax_notice(st()))?,
            "estimation": to_value(crate::salary::household_tax_estimate(st(), sc()))?,
        })),
        "conseil_per" => to_value(crate::salary::per_verdict(st(), sc())),
        "salaire" => {
            let v = to_value(crate::salary::salary_overview(st(), sc()))?;
            let n = v
                .get("payslips")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let mut v = without(v, &["payslips"]);
            v["nombre_de_bulletins"] = json!(n);
            Ok(v)
        }
        "revenus_patrimoine" => to_value(crate::passive::passive_income(st(), sc())),
        "projets" => to_value(crate::projects::projects_overview(st(), sc())),
        "retraite" => to_value(crate::retirement::retirement_overview(st(), sc())),
        "bourse" => to_value(crate::securities::portfolio_allocation(st(), sc())),
        "crypto" => Ok(without(
            to_value(crate::crypto::crypto_view(st()))?,
            &["txs"],
        )),
        "transmission" => Ok(json!({
            "personnes": persons(app)?,
            "succession": to_value(crate::people::succession_report(st()))?,
            "assurances_vie": to_value(crate::people::life_insurance_report(st(), vec![]))?,
        })),
        "a_faire" => to_value(crate::gaps::data_gaps(st())),
        "calculer" => {
            let expr = text_arg(args, "expression");
            Ok(match calc::eval(&expr) {
                Ok(v) => json!({"expression": expr, "resultat": (v * 100.0).round() / 100.0}),
                Err(e) => json!({"expression": expr, "erreur": e}),
            })
        }
        other => Ok(
            json!({"erreur": format!("outil inconnu : {other}. Outils disponibles : {}",
            assistant::TOOLS.iter().map(|t| t.name).collect::<Vec<_>>().join(", "))}),
        ),
    }
}

fn source_of(name: &str, args: &Value) -> Option<Source> {
    let t = assistant::tool(name)?;
    let detail = match name {
        "calculer" => Some(text_arg(args, "expression")),
        "operations" => {
            let parts: Vec<String> = [
                ("texte", "« {} »"),
                ("categorie", "{}"),
                ("du", "du {}"),
                ("au", "au {}"),
            ]
            .iter()
            .filter_map(|(k, f)| {
                let v = text_arg(args, k);
                (!v.is_empty()).then(|| f.replace("{}", &v))
            })
            .collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
    .filter(|d| !d.is_empty());
    Some(Source {
        tool: name.into(),
        label: t.label.into(),
        view: t.page.0.into(),
        tab: t.page.1.into(),
        detail,
    })
}

/// Everything the user will read: the text, and the values of the visual part
/// (charts and key figures are checked like the text).
fn checked(text: &str, ui: Option<&str>) -> String {
    match ui {
        Some(code) => format!("{text}\n{code}"),
        None => text.to_owned(),
    }
}

/// Asks the assistant a question.
#[tauri::command]
pub async fn assistant_ask(
    app: AppHandle,
    question: String,
    history: Vec<Turn>,
    scope: Option<Scope>,
) -> Result<Answer> {
    let scope = scope.unwrap_or_default();
    let settings = load(&app.state::<AppState>())?;
    if !settings.enabled {
        return Err(Error::Invalid(
            "l'assistant est désactivé : active-le d'abord".into(),
        ));
    }
    let question = question.trim().to_owned();
    if question.is_empty() {
        return Err(Error::Invalid("pose une question".into()));
    }
    if settings.engine.is_cloud() {
        if app
            .try_state::<crate::background::Background>()
            .is_some_and(|b| b.is_discreet())
        {
            return Err(Error::Invalid(
                "le mode discret est activé : Thunes n'envoie aucun chiffre à Claude ou ChatGPT. Coupe-le (l'œil en haut à droite, ou Ctrl+Maj+M) pour poser ta question.".into(),
            ));
        }
        return ask_cloud(&app, &settings, question, history, scope).await;
    }
    let question_no = question_started();
    let engine = Engine {
        kind: settings.engine,
        url: settings.url.clone(),
        model: settings.model.clone(),
    };
    let started = Instant::now();

    let mut messages = vec![Msg::new(
        "system",
        format!(
            "{}{}",
            assistant::system_prompt(Local::now().date_naive()),
            scope_note(&app, &scope)
        ),
    )];
    let skip = history.len().saturating_sub(HISTORY_TURNS);
    for t in history.into_iter().skip(skip) {
        if (t.role == "user" || t.role == "assistant") && !t.content.trim().is_empty() {
            messages.push(Msg::new(&t.role, t.content));
        }
    }
    messages.push(Msg::new("user", question.clone()));

    let tools = assistant::tool_schemas();
    let mut known: Vec<f64> = Vec::new();
    let mut sources: Vec<Source> = Vec::new();
    let mut cache: HashMap<String, String> = HashMap::new();
    let mut text = String::new();

    for round in 0..=MAX_ROUNDS {
        // On the last round, no more tools: the model must conclude.
        let offered: &[Value] = if round == MAX_ROUNDS { &[] } else { &tools };
        let (e, m, t) = (engine.clone(), messages.clone(), offered.to_vec());
        let reply = unless_stopped(question_no, async move { llm::chat(&e, &m, &t).await })
            .await?
            .map_err(|e| Error::Invalid(e.to_string()))?;
        if reply.tool_calls.is_empty() {
            text = reply.content;
            break;
        }
        let calls = reply.tool_calls.clone();
        messages.push(reply);
        for call in calls {
            let key = format!("{}|{}", call.name, call.arguments);
            let out = match cache.get(&key) {
                Some(s) => s.clone(),
                None => {
                    let value = match run_tool(&app, &call.name, &call.arguments, &scope) {
                        Ok(v) => v,
                        Err(e) => json!({"erreur": e.to_string()}),
                    };
                    let s = assistant::fit(&value, TOOL_CHARS);
                    // The verifiable numbers are those actually shown to the model.
                    if let Ok(shown) = serde_json::from_str::<Value>(&s) {
                        facts::collect_numbers(&shown, &mut known);
                    } else {
                        facts::collect_numbers(&Value::String(s.clone()), &mut known);
                    }
                    if let Some(src) = source_of(&call.name, &call.arguments)
                        && !sources.contains(&src)
                    {
                        sources.push(src);
                    }
                    cache.insert(key, s.clone());
                    s
                }
            };
            messages.push(Msg {
                role: "tool".into(),
                content: out,
                tool_call_id: Some(call.id.clone()),
                tool_name: Some(call.name.clone()),
                ..Default::default()
            });
        }
    }
    let (mut text, ui) = assistant::ui::split(&text);
    if text.trim().is_empty() && ui.is_none() {
        text = "Je n'ai pas réussi à formuler de réponse. Essaie de reformuler ta question, ou choisis un modèle plus grand.".into();
    }
    let unverified = facts::unverified(&checked(&text, ui.as_deref()), &question, &known);
    Ok(Answer {
        no_data: sources.iter().all(|s| s.tool == "calculer"),
        text,
        ui,
        sources,
        unverified,
        seconds: (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    })
}

/// Maximum size of a tool result sent to Claude or ChatGPT (characters).
const CLOUD_TOOL_CHARS: usize = 12_000;
/// Maximum program launches for one question (reads then answer).
const CLOUD_ROUNDS: usize = 3;

/// Question asked with the user's Claude or ChatGPT account: the
/// official program is relaunched at each step, without tools; only the
/// data it requests for this question is sent to it.
async fn ask_cloud<R: tauri::Runtime>(
    app: &AppHandle<R>,
    settings: &Settings,
    question: String,
    history: Vec<Turn>,
    scope: Scope,
) -> Result<Answer> {
    let started = Instant::now();
    let question_no = question_started();
    let system = format!(
        "{}{}",
        cloud::system_prompt(Local::now().date_naive()),
        scope_note(app, &scope)
    );
    let skip = history.len().saturating_sub(HISTORY_TURNS);
    let past: Vec<(String, String)> = history
        .into_iter()
        .skip(skip)
        .filter(|t| (t.role == "user" || t.role == "assistant") && !t.content.trim().is_empty())
        .map(|t| (t.role, t.content))
        .collect();
    let mut done: Vec<cloud::Exchange> = Vec::new();
    let mut known: Vec<f64> = Vec::new();
    let mut sources: Vec<Source> = Vec::new();
    let mut text = String::new();
    let mut ui = None;
    for round in 0..CLOUD_ROUNDS {
        let last = round + 1 == CLOUD_ROUNDS;
        let prompt = cloud::prompt(&past, &question, &done, last);
        let (kind, model, system) = (settings.engine, settings.model.clone(), system.clone());
        let raw = tauri::async_runtime::spawn_blocking(move || {
            crate::cloud::ask(kind, &model, &system, &prompt, question_no)
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?
        .map_err(Error::Invalid)?;
        match cloud::parse(&raw) {
            cloud::Reply::Answer { text: a, ui: u } => {
                text = a;
                ui = u;
                break;
            }
            cloud::Reply::Tools(_) if last => {
                text = String::new();
            }
            cloud::Reply::Tools(calls) => {
                let mut results = Vec::new();
                for c in &calls {
                    let value = if cloud::is_offered(&c.name) {
                        let (a, name, args, sc) = (
                            app.clone(),
                            c.name.clone(),
                            c.arguments.clone(),
                            scope.clone(),
                        );
                        tauri::async_runtime::spawn_blocking(move || {
                            run_tool(&a, &name, &args, &sc)
                        })
                        .await
                        .map_err(|e| Error::Invalid(e.to_string()))?
                        .unwrap_or_else(|e| json!({"erreur": e.to_string()}))
                    } else {
                        json!({"erreur": format!("outil inconnu : {}", c.name)})
                    };
                    let s = assistant::fit(&value, CLOUD_TOOL_CHARS);
                    if let Ok(shown) = serde_json::from_str::<Value>(&s) {
                        facts::collect_numbers(&shown, &mut known);
                    }
                    if let Some(src) = source_of(&c.name, &c.arguments)
                        && !sources.contains(&src)
                    {
                        sources.push(src);
                    }
                    results.push(s);
                }
                done.push(cloud::Exchange { calls, results });
            }
        }
    }
    if text.trim().is_empty() && ui.is_none() {
        text = "Je n'ai pas réussi à formuler de réponse. Essaie de reformuler ta question.".into();
    }
    let unverified = facts::unverified(&checked(&text, ui.as_deref()), &question, &known);
    Ok(Answer {
        no_data: sources.is_empty(),
        text,
        ui,
        sources,
        unverified,
        seconds: (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use thunes_core::Store;
    use thunes_core::model::{AccountKind, NewAccount};
    use thunes_core::vault::VaultPaths;

    use super::*;

    fn app_with(paths: VaultPaths, store: Store) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(AppState::opened_for_test(&paths, store));
        app
    }

    /// Every tool answers on an almost empty vault, without error, with euros.
    #[test]
    fn every_tool_answers_on_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        let store = Store::create(&paths, "test1234").unwrap();
        let acc = store
            .create_account(&NewAccount {
                name: "Livret A".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        store
            .set_valuation(acc.id, Local::now().date_naive(), 12_345_67, "manual")
            .unwrap();
        let app = app_with(paths, store);
        for t in assistant::TOOLS {
            let args = if t.name == "calculer" {
                json!({"expression": "(1250.40 + 980) / 2"})
            } else {
                json!({})
            };
            let v = run_tool(app.handle(), t.name, &args, &Scope::default())
                .unwrap_or_else(|e| panic!("{} : {e}", t.name));
            let s = assistant::fit(&v, TOOL_CHARS);
            assert!(s.chars().count() <= TOOL_CHARS + 30, "{} too long", t.name);
            assert!(!s.contains("_cents"), "{}: cents not converted", t.name);
        }
        let dash = assistant::compact(
            &run_tool(app.handle(), "patrimoine", &json!({}), &Scope::default()).unwrap(),
            30,
        );
        assert_eq!(dash["total_eur"], json!(12_345.67));
        let calc = run_tool(
            app.handle(),
            "calculer",
            &json!({"expression": "(1250.40 + 980) / 2"}),
            &Scope::default(),
        )
        .unwrap();
        assert_eq!(calc["resultat"], json!(1115.2));
        assert!(
            run_tool(app.handle(), "inconnu", &json!({}), &Scope::default()).unwrap()["erreur"]
                .is_string()
        );
    }

    /// No request to an AI goes out on its own: the only call to the model
    /// is in `assistant_ask`, and on the screen side the only send is the
    /// `ask` function of the Assistant page, called only by a user
    /// action (click, Enter key, clicked example).
    #[test]
    fn stop_ends_the_question() {
        let question = question_started();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            assistant_stop();
        });
        let never = std::future::pending::<()>();
        let r = tauri::async_runtime::block_on(unless_stopped(question, never));
        assert!(r.unwrap_err().to_string().contains(STOPPED));
        assert!(stopped(question) && !stopped(question_started()));
    }

    #[test]
    fn no_automatic_ai_request() {
        use std::path::Path;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut chat_calls = Vec::new();
        for entry in std::fs::read_dir(root.join("src")).unwrap() {
            let p = entry.unwrap().path();
            let text = std::fs::read_to_string(&p).unwrap();
            let n = text.matches(concat!("llm::", "chat(")).count();
            if n > 0 {
                chat_calls.push((p.file_name().unwrap().to_string_lossy().into_owned(), n));
            }
        }
        assert_eq!(chat_calls, vec![("assistant.rs".to_string(), 1)]);
        let me = std::fs::read_to_string(root.join("src/assistant.rs")).unwrap();
        let ask = me.find("pub async fn assistant_ask").unwrap();
        assert!(me.find(concat!("llm::", "chat(")).unwrap() > ask);
        // No request to the model in background tasks (reminders, sync).
        let background = std::fs::read_to_string(root.join("src/background.rs")).unwrap();
        assert!(!background.contains("assistant"));

        // Screen side: a single function sends a question (askAssistant), and
        // it is only called from a click or a key press.
        let mut files = Vec::new();
        let mut stack = vec![root.join("../src")];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(t) = std::fs::read_to_string(&p) {
                    files.push((p.file_name().unwrap().to_string_lossy().into_owned(), t));
                }
            }
        }
        let asks: Vec<(&str, usize)> = files
            .iter()
            .map(|(n, t)| (n.as_str(), t.matches("assistantApi.ask(").count()))
            .filter(|(_, n)| *n > 0)
            .collect();
        assert_eq!(
            asks,
            vec![("assistant-state.svelte.ts", 1)],
            "only one place sends a question"
        );
        let state = &files
            .iter()
            .find(|(n, _)| n == "assistant-state.svelte.ts")
            .unwrap()
            .1;
        assert!(
            state.find("assistantApi.ask(").unwrap()
                > state.find("export async function askAssistant").unwrap()
        );
        for (name, text) in files.iter().filter(|(n, _)| !n.ends_with(".test.ts")) {
            for (i, _) in text.match_indices("askAssistant(") {
                let before = &text[..i];
                let line = before.rsplit('\n').next().unwrap_or("");
                let previous = before.trim_end_matches(line).trim_end();
                let ok = line.contains("export async function")
                    || line.contains("onclick")
                    || line.contains("run: () =>")
                    || line.contains("ask: (q) =>")
                    || line.trim_start().starts_with("import ")
                    || line.trim_start().starts_with("//")
                    || line.trim_start().starts_with("*")
                    || (line.trim().is_empty() && previous.ends_with("if (blocked) return;"));
                assert!(
                    ok,
                    "{name}: askAssistant() called outside a user action: {line}"
                );
            }
            // send() (the « Demander » button) only on a click or Entrée.
            for (i, _) in text.match_indices(" send()") {
                let line = text[..i].rsplit('\n').next().unwrap_or("");
                let before = text[..i].trim_end_matches(line).trim_end();
                let ok = line.contains("function")
                    || line.contains("onclick")
                    || (line.trim().is_empty() && before.ends_with("e.preventDefault();"));
                assert!(ok, "{name}: send() called outside a user action: {line}");
            }
        }
    }

    /// Claude through its program, mocked: the first time it asks for the
    /// net worth, the second it answers with the total read. Also checks that
    /// all of the program's tools are disabled and that nothing is kept.
    /// `cargo test -p thunes mock_claude -- --ignored` (changes HOME and PATH).
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn mock_claude() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = home.path().join("args.txt");
        // Final answer: text, and a visual part with one figure read and one invented.
        let answer = json!({
            "reponse": "Ton patrimoine vaut 12 345,67 €.",
            "interface": "root = Answer([m])\nm = Metrics([Metric(\"Patrimoine\", 12345.67, \"eur\"), Metric(\"Dans 10 ans\", 98765, \"eur\")])",
        });
        let final_file = home.path().join("final.json");
        std::fs::write(
            &final_file,
            json!({"type": "result", "is_error": false, "result": answer.to_string()}).to_string(),
        )
        .unwrap();
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {log}\ninput=$(cat)\ncase \"$input\" in\n  *\"Résultat de l'outil patrimoine\"*) cat {final_file} ;;\n  *) echo '{{\"type\":\"result\",\"is_error\":false,\"result\":\"{{\\\"outils\\\": [{{\\\"nom\\\": \\\"patrimoine\\\"}}]}}\"}}' ;;\nesac\n",
            log = log.display(),
            final_file = final_file.display()
        );
        let path = bin.join("claude");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: test run alone (ignored by default).
        unsafe {
            std::env::set_var("HOME", home.path());
            std::env::set_var("PATH", "/usr/bin:/bin");
        }

        let dir = tempfile::tempdir().unwrap();
        let paths = VaultPaths::in_dir(dir.path());
        let store = Store::create(&paths, "test1234").unwrap();
        let acc = store
            .create_account(&NewAccount {
                name: "Livret A".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        store
            .set_valuation(acc.id, Local::now().date_naive(), 12_345_67, "manual")
            .unwrap();
        let app = app_with(paths, store);
        let settings = Settings {
            enabled: true,
            engine: EngineKind::ClaudeCode,
            ..Default::default()
        };
        let a = tauri::async_runtime::block_on(ask_cloud(
            app.handle(),
            &settings,
            "Combien vaut mon patrimoine ?".into(),
            vec![],
            Scope::default(),
        ))
        .unwrap();
        assert_eq!(a.text, "Ton patrimoine vaut 12 345,67 €.");
        assert!(a.ui.as_deref().unwrap().starts_with("root = Answer([m])"));
        // The figures of the visual part are checked like the text.
        assert_eq!(a.unverified, vec!["98765".to_string()]);
        assert_eq!(a.sources[0].tool, "patrimoine");
        let args = std::fs::read_to_string(&log).unwrap();
        for must in [
            "-p",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--disallowedTools",
        ] {
            assert!(args.lines().any(|l| l == must), "{must} missing: {args}");
        }
        let lines: Vec<&str> = args.lines().collect();
        let tools = lines.iter().position(|l| *l == "--tools").unwrap();
        assert_eq!(lines[tools + 1], "", "all tools disabled");
        assert_eq!(lines.last(), Some(&"*"));
        let acc = crate::cloud::account(EngineKind::Codex);
        assert!(!acc.installed);
    }

    /// On the demo vault (`cargo run -p thunes-core --example demo_vault -- /tmp/demo`):
    /// `THUNES_DEMO=/tmp/demo cargo test -p thunes assistant -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn sizes_on_the_demo_vault() {
        let dir = std::env::var("THUNES_DEMO").expect("THUNES_DEMO");
        let paths = VaultPaths::in_dir(std::path::Path::new(&dir));
        let store = Store::open(&paths, "demo1234").unwrap();
        let app = app_with(paths, store);
        for t in assistant::TOOLS {
            let v = run_tool(
                app.handle(),
                t.name,
                &json!({"expression": "1+1"}),
                &Scope::default(),
            )
            .unwrap();
            let full = assistant::compact(&v, 1000).to_string().chars().count();
            let s = assistant::fit(&v, TOOL_CHARS);
            if let Value::Object(o) = assistant::compact(&v, 1000) {
                let mut sizes: Vec<(usize, String)> = o
                    .iter()
                    .map(|(k, x)| (x.to_string().len(), k.clone()))
                    .collect();
                sizes.sort_by(|a, b| b.cmp(a));
                println!("  keys: {:?}", &sizes[..sizes.len().min(6)]);
            }
            println!(
                "{:<20} full {:>7} chars → sent {:>5}\n  {}",
                t.name,
                full,
                s.chars().count(),
                s.chars().take(600).collect::<String>()
            );
        }
    }
}
