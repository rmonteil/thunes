//! Assistant IA local et facultatif : réglages, détection du moteur, et
//! conversation où le modèle interroge les moteurs de Thunes par des outils en
//! lecture seule. Les outils appellent exactement les mêmes commandes que les
//! écrans : une seule source pour chaque chiffre.

use std::collections::HashMap;
use std::time::Instant;

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};
use thunes_core::assistant::{self, Settings, calc, facts};
use thunes_core::ledger::{Direction, Filter};
use thunes_core::{Error, Result};
use thunes_sync::llm::{self, Engine, Found, Msg};

use crate::AppState;

const SETTINGS_KEY: &str = "assistant";
/// Nombre maximal d'allers-retours modèle ↔ outils pour une question.
const MAX_ROUNDS: usize = 6;
/// Taille maximale d'un résultat d'outil envoyé au modèle (caractères).
const TOOL_CHARS: usize = 8_000;
/// Tours de conversation précédents renvoyés au modèle.
const HISTORY_TURNS: usize = 8;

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
    if !assistant::is_local_url(&settings.url) {
        return Err(Error::Invalid(
            "l'assistant ne parle qu'à un moteur installé sur cet ordinateur : l'adresse doit commencer par http://127.0.0.1 ou http://localhost".into(),
        ));
    }
    let json = serde_json::to_string(&settings).map_err(|e| Error::Invalid(e.to_string()))?;
    state.with_store(|s| s.set_setting(SETTINGS_KEY, &json))
}

/// Moteurs trouvés sur cet ordinateur (Ollama, llama.cpp, LM Studio) et leurs modèles.
#[tauri::command]
pub async fn assistant_detect(app: AppHandle) -> Result<Vec<Found>> {
    let extra = load(&app.state::<AppState>()).ok().map(|s| s.url);
    Ok(llm::detect(extra.as_deref()).await)
}

/// Un tour précédent de la conversation, gardé par l'écran.
#[derive(Debug, Clone, Deserialize)]
pub struct Turn {
    pub role: String,
    pub content: String,
}

/// Page de Thunes d'où vient une information.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Source {
    pub tool: String,
    pub label: String,
    pub view: String,
    pub tab: String,
    /// Arguments (filtres des opérations, expression calculée).
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    pub text: String,
    pub sources: Vec<Source>,
    /// Nombres de la réponse absents des données lues : à vérifier.
    pub unverified: Vec<String>,
    /// Le modèle a répondu sans consulter aucune donnée.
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

/// Personnes du foyer (les résultats ne citent que leur identifiant).
fn persons<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<Value> {
    let list = crate::people::list_persons(app.state::<AppState>())?;
    Ok(list
        .iter()
        .map(|p| json!({"id": p.id, "nom": p.name}))
        .collect())
}

/// Retire d'un objet les clés trop lourdes pour le modèle.
fn without(mut v: Value, keys: &[&str]) -> Value {
    if let Value::Object(o) = &mut v {
        for k in keys {
            o.remove(*k);
        }
    }
    v
}

/// Garde un point par mois (le dernier connu de chaque mois) sur les 13 derniers mois.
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

/// Exécute un outil : chaque outil appelle la commande de l'écran correspondant.
pub(crate) fn run_tool<R: tauri::Runtime>(
    app: &AppHandle<R>,
    name: &str,
    args: &Value,
) -> Result<Value> {
    let st = || app.state::<AppState>();
    match name {
        "patrimoine" => {
            let d = to_value(crate::get_dashboard(st(), None))?;
            let history = monthly(d.get("history"));
            let mut d = without(d, &["history"]);
            d["evolution_par_mois"] = history;
            d["personnes"] = persons(app)?;
            Ok(d)
        }
        "budget" => to_value(crate::finance::finance_indicators(st(), None)),
        "operations" => {
            let direction = match text_arg(args, "sens").as_str() {
                "credits" => Direction::Credits,
                "debits" => Direction::Debits,
                _ => Direction::Tout,
            };
            let categorie = text_arg(args, "categorie");
            let filter = Filter {
                text: text_arg(args, "texte"),
                categories: if categorie.is_empty() {
                    vec![]
                } else {
                    vec![categorie]
                },
                from: date_arg(args, "du"),
                to: date_arg(args, "au"),
                direction,
                limit: Some(40),
                ..Default::default()
            };
            to_value(crate::operations::operations_overview(
                st(),
                None,
                Some(filter),
            ))
        }
        "impot" => Ok(json!({
            "avis_d_impot": to_value(crate::salary::tax_notice(st()))?,
            "estimation": to_value(crate::salary::household_tax_estimate(st(), None))?,
        })),
        "conseil_per" => to_value(crate::salary::per_verdict(st(), None)),
        "salaire" => {
            let v = to_value(crate::salary::salary_overview(st(), None))?;
            let n = v
                .get("payslips")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let mut v = without(v, &["payslips"]);
            v["nombre_de_bulletins"] = json!(n);
            Ok(v)
        }
        "revenus_patrimoine" => to_value(crate::passive::passive_income(st(), None)),
        "projets" => to_value(crate::projects::projects_overview(st(), None)),
        "retraite" => to_value(crate::retirement::retirement_overview(st(), None)),
        "bourse" => to_value(crate::securities::portfolio_allocation(st(), None)),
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

/// Pose une question à l'assistant.
#[tauri::command]
pub async fn assistant_ask(app: AppHandle, question: String, history: Vec<Turn>) -> Result<Answer> {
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
    let engine = Engine {
        kind: settings.engine,
        url: settings.url.clone(),
        model: settings.model.clone(),
    };
    let started = Instant::now();

    let mut messages = vec![Msg::new(
        "system",
        assistant::system_prompt(Local::now().date_naive()),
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
        // Au dernier tour, plus d'outils : le modèle doit conclure.
        let offered: &[Value] = if round == MAX_ROUNDS { &[] } else { &tools };
        let reply = llm::chat(&engine, &messages, offered)
            .await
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
                    let value = match run_tool(&app, &call.name, &call.arguments) {
                        Ok(v) => v,
                        Err(e) => json!({"erreur": e.to_string()}),
                    };
                    let s = assistant::fit(&value, TOOL_CHARS);
                    // Les nombres vérifiables sont ceux réellement montrés au modèle.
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
    if text.trim().is_empty() {
        text = "Je n'ai pas réussi à formuler de réponse. Essaie de reformuler ta question, ou choisis un modèle plus grand.".into();
    }
    let unverified = facts::unverified(&text, &question, &known);
    Ok(Answer {
        no_data: sources.iter().all(|s| s.tool == "calculer"),
        text,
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

    /// Chaque outil répond sur un coffre presque vide, sans erreur, avec des euros.
    #[test]
    fn chaque_outil_repond_sur_un_coffre() {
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
            let v = run_tool(app.handle(), t.name, &args)
                .unwrap_or_else(|e| panic!("{} : {e}", t.name));
            let s = assistant::fit(&v, TOOL_CHARS);
            assert!(s.chars().count() <= TOOL_CHARS + 30, "{} trop long", t.name);
            assert!(!s.contains("_cents"), "{} : centimes non convertis", t.name);
        }
        let dash = assistant::compact(
            &run_tool(app.handle(), "patrimoine", &json!({})).unwrap(),
            30,
        );
        assert_eq!(dash["total_eur"], json!(12_345.67));
        let calc = run_tool(
            app.handle(),
            "calculer",
            &json!({"expression": "(1250.40 + 980) / 2"}),
        )
        .unwrap();
        assert_eq!(calc["resultat"], json!(1115.2));
        assert!(run_tool(app.handle(), "inconnu", &json!({})).unwrap()["erreur"].is_string());
    }

    /// Aucune requête vers une IA ne part toute seule : le seul appel au modèle
    /// est dans `assistant_ask`, et côté écran le seul envoi est la fonction
    /// `ask` de la page Assistant, appelée uniquement par une action de
    /// l'utilisateur (clic, touche Entrée, exemple cliqué).
    #[test]
    fn aucune_requete_ia_automatique() {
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
        // Pas de requête au modèle dans les tâches de fond (rappels, synchro).
        let background = std::fs::read_to_string(root.join("src/background.rs")).unwrap();
        assert!(!background.contains("assistant"));

        let mut asks = Vec::new();
        let mut stack = vec![root.join("../src")];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Ok(t) = std::fs::read_to_string(&p) {
                    let n = t.matches("assistantApi.ask(").count();
                    if n > 0 {
                        asks.push((p.file_name().unwrap().to_string_lossy().into_owned(), n, t));
                    }
                }
            }
        }
        assert_eq!(asks.len(), 1, "un seul endroit envoie une question");
        let (name, n, text) = &asks[0];
        assert_eq!((name.as_str(), *n), ("Assistant.svelte", 1));
        for (i, _) in text.match_indices("ask(") {
            let before = &text[..i];
            let line = before.rsplit('\n').next().unwrap_or("");
            let ok = line.trim_end().ends_with("function")
                || line.contains("onclick")
                || line.contains("assistantApi.")
                || (line.trim().is_empty() && before.trim_end().ends_with("e.preventDefault();"));
            assert!(ok, "appel de ask() hors action de l'utilisateur : {line}");
        }
    }

    /// Sur le coffre de démonstration (`cargo run -p thunes-core --example demo_vault -- /tmp/demo`) :
    /// `THUNES_DEMO=/tmp/demo cargo test -p thunes assistant -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tailles_sur_le_coffre_de_demo() {
        let dir = std::env::var("THUNES_DEMO").expect("THUNES_DEMO");
        let paths = VaultPaths::in_dir(std::path::Path::new(&dir));
        let store = Store::open(&paths, "demo1234").unwrap();
        let app = app_with(paths, store);
        for t in assistant::TOOLS {
            let v = run_tool(app.handle(), t.name, &json!({"expression": "1+1"})).unwrap();
            let full = assistant::compact(&v, 1000).to_string().chars().count();
            let s = assistant::fit(&v, TOOL_CHARS);
            if let Value::Object(o) = assistant::compact(&v, 1000) {
                let mut sizes: Vec<(usize, String)> = o
                    .iter()
                    .map(|(k, x)| (x.to_string().len(), k.clone()))
                    .collect();
                sizes.sort_by(|a, b| b.cmp(a));
                println!("  clés : {:?}", &sizes[..sizes.len().min(6)]);
            }
            println!(
                "{:<20} complet {:>7} car. → envoyé {:>5}\n  {}",
                t.name,
                full,
                s.chars().count(),
                s.chars().take(600).collect::<String>()
            );
        }
    }
}
