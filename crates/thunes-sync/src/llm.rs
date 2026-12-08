//! Conversation with a language model installed on this computer: Ollama
//! (native API) or an OpenAI-compatible server (llama.cpp `llama-server`,
//! LM Studio). Any address outside the loopback is rejected, and the
//! client never uses a proxy: the vault's data never leaves the
//! machine.
//!
//! References: Ollama API (docs/api.md: `/api/chat` with `tools`, response
//! `message.tool_calls[].function.{name, arguments}` as an object, `tool` role
//! with `tool_name`; `/api/tags`; `/api/show` → `capabilities`; `/api/version`),
//! `llama-server` README (`/health`, `/v1/models`, `/v1/chat/completions`).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thunes_core::assistant::{
    EngineKind, JAN_URL, LLAMA_CPP_LEGACY_URL, LLAMA_CPP_URL, LM_STUDIO_URL, OLLAMA_URL,
    is_local_url,
};

use crate::{Result, SyncError};

const SERVICE: &str = "le moteur d'IA local";

/// Context window requested from Ollama (4,096 tokens by default according to its
/// FAQ, too short for tool results).
pub const OLLAMA_NUM_CTX: u32 = 16_384;

/// A message in the conversation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Msg {
    /// system, user, assistant or tool.
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// `tool` message: the call it answers (OpenAI format).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// `tool` message: the tool's name (Ollama format).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

impl Msg {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Engine and model to use.
#[derive(Debug, Clone, PartialEq)]
pub struct Engine {
    pub kind: EngineKind,
    pub url: String,
    pub model: String,
}

/// A model available on an engine.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelInfo {
    pub name: String,
    /// Size on disk (Ollama).
    pub size_bytes: Option<u64>,
    /// « 8.2B »… (Ollama).
    pub parameter_size: Option<String>,
    /// The model can call tools (Ollama: `capabilities` contains « tools »);
    /// `None` when the engine doesn't say.
    pub tools: Option<bool>,
}

/// An engine found on the machine.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub kind: EngineKind,
    pub url: String,
    /// Version (Ollama) or server name.
    pub version: Option<String>,
    /// App name based on its usual address (« LM Studio », « Jan »…).
    pub app: String,
    pub models: Vec<ModelInfo>,
}

fn client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .user_agent(concat!("thunes/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(3))
        .timeout(timeout)
        .build()
        .expect("HTTP client")
}

fn check_local(url: &str) -> Result<String> {
    if !is_local_url(url) {
        return Err(SyncError::Invalid(
            "l'assistant ne parle qu'à un moteur installé sur cet ordinateur (adresse 127.0.0.1 ou localhost)".into(),
        ));
    }
    Ok(url.trim_end_matches('/').to_owned())
}

/// OpenAI base: we accept « http://127.0.0.1:9931 » as well as « …/v1 ».
fn openai_base(url: &str) -> String {
    let u = url.trim_end_matches('/');
    if u.ends_with("/v1") {
        u.to_owned()
    } else {
        format!("{u}/v1")
    }
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value> {
    crate::error::read_json(SERVICE, http.get(url).send().await).await
}

async fn post_json(http: &reqwest::Client, url: &str, body: &Value) -> Result<Value> {
    crate::error::read_json(SERVICE, http.post(url).json(body).send().await).await
}

/// Looks for Ollama then OpenAI-compatible servers at the usual addresses,
/// plus the configured address if it is different.
pub async fn detect(extra: Option<&str>) -> Vec<Found> {
    let mut found = Vec::new();
    let http = client(Duration::from_secs(5));
    let mut ollama = vec![OLLAMA_URL.to_owned()];
    let mut openai = vec![
        LLAMA_CPP_URL.to_owned(),
        LLAMA_CPP_LEGACY_URL.to_owned(),
        LM_STUDIO_URL.to_owned(),
        JAN_URL.to_owned(),
    ];
    if let Some(u) = extra.filter(|u| is_local_url(u)) {
        let u = u.trim_end_matches('/').to_owned();
        if !ollama.contains(&u) && !openai.contains(&u) {
            ollama.push(u.clone());
            openai.push(u);
        }
    }
    for url in ollama {
        if let Ok(f) = probe_ollama(&http, &url).await {
            found.push(f);
        }
    }
    for url in openai {
        if found.iter().any(|f| f.url == url) {
            continue;
        }
        if let Ok(f) = probe_openai(&http, &url).await {
            found.push(f);
        }
    }
    found
}

async fn probe_ollama(http: &reqwest::Client, url: &str) -> Result<Found> {
    let url = check_local(url)?;
    let version = get_json(http, &format!("{url}/api/version")).await?;
    let version = version
        .get("version")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let tags = get_json(http, &format!("{url}/api/tags")).await?;
    let mut models = Vec::new();
    for m in tags
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = m
            .get("name")
            .or_else(|| m.get("model"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let show = post_json(http, &format!("{url}/api/show"), &json!({"model": name}))
            .await
            .ok();
        let tools = show
            .as_ref()
            .and_then(|s| s.get("capabilities"))
            .and_then(Value::as_array)
            .map(|c| c.iter().any(|x| x.as_str() == Some("tools")));
        models.push(ModelInfo {
            name: name.to_owned(),
            size_bytes: m.get("size").and_then(Value::as_u64),
            parameter_size: m
                .pointer("/details/parameter_size")
                .and_then(Value::as_str)
                .map(str::to_owned),
            tools,
        });
    }
    Ok(Found {
        kind: EngineKind::Ollama,
        app: "Ollama".into(),
        url,
        version,
        models,
    })
}

/// Name of the app that usually listens at this address.
pub fn app_name(url: &str) -> &'static str {
    let u = url.trim_end_matches('/').trim_end_matches("/v1");
    let port = u.rsplit(':').next().unwrap_or("");
    match port {
        "1234" => "LM Studio",
        "1337" => "Jan",
        "9931" | "8080" => "llama.cpp",
        "11434" => "Ollama",
        _ => "serveur compatible OpenAI",
    }
}

async fn probe_openai(http: &reqwest::Client, url: &str) -> Result<Found> {
    let url = check_local(url)?;
    let list = get_json(http, &format!("{}/models", openai_base(&url))).await?;
    let models = list
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .map(|id| ModelInfo {
            name: id.to_owned(),
            size_bytes: None,
            parameter_size: None,
            tools: None,
        })
        .collect();
    Ok(Found {
        kind: EngineKind::OpenAi,
        app: app_name(&url).into(),
        url,
        version: None,
        models,
    })
}

/// Ollama `/api/chat` request body.
pub fn ollama_body(model: &str, messages: &[Msg], tools: &[Value]) -> Value {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| {
            let mut v = json!({"role": m.role, "content": m.content});
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| json!({"function": {"name": c.name, "arguments": c.arguments}}))
                    .collect();
            }
            if let Some(n) = &m.tool_name {
                v["tool_name"] = json!(n);
            }
            v
        })
        .collect();
    let mut body = json!({
        "model": model,
        "messages": msgs,
        "stream": false,
        "options": {"temperature": 0.2, "num_ctx": OLLAMA_NUM_CTX}
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    body
}

/// OpenAI `/v1/chat/completions` request body.
pub fn openai_body(model: &str, messages: &[Msg], tools: &[Value]) -> Value {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| {
            let mut v = json!({"role": m.role, "content": m.content});
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.arguments.to_string()}}))
                    .collect();
            }
            if let Some(id) = &m.tool_call_id {
                v["tool_call_id"] = json!(id);
            }
            v
        })
        .collect();
    let mut body = json!({"model": model, "messages": msgs, "stream": false, "temperature": 0.2});
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    body
}

/// A call's arguments: object (Ollama) or JSON text (OpenAI).
fn arguments(v: Option<&Value>) -> Value {
    match v {
        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
        Some(Value::Object(_)) => v.cloned().unwrap_or_default(),
        _ => json!({}),
    }
}

/// Reads the response in either format.
pub fn parse_reply(kind: EngineKind, body: &Value) -> Result<Msg> {
    let message = match kind {
        EngineKind::Ollama => body.get("message"),
        EngineKind::OpenAi => body.pointer("/choices/0/message"),
        EngineKind::ClaudeCode | EngineKind::Codex => None,
    }
    .ok_or_else(|| SyncError::Parse {
        service: SERVICE,
        detail: "réponse sans message".into(),
    })?;
    let content = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, c)| {
            let f = c.get("function")?;
            Some(ToolCall {
                id: c
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("appel_{i}")),
                name: f.get("name")?.as_str()?.to_owned(),
                arguments: arguments(f.get("arguments")),
            })
        })
        .collect();
    Ok(Msg {
        role: "assistant".into(),
        content,
        tool_calls,
        ..Default::default()
    })
}

/// One conversation turn: returns the model's message (text or tool calls).
pub async fn chat(engine: &Engine, messages: &[Msg], tools: &[Value]) -> Result<Msg> {
    if engine.kind.is_cloud() {
        return Err(SyncError::Invalid(
            "ce moteur passe par le programme de son fournisseur, pas par une adresse locale"
                .into(),
        ));
    }
    let url = check_local(&engine.url)?;
    if engine.model.trim().is_empty() {
        return Err(SyncError::Invalid(
            "choisis un modèle pour l'assistant".into(),
        ));
    }
    // A small computer without a graphics card may take several minutes.
    let http = client(Duration::from_secs(600));
    let body = match engine.kind {
        EngineKind::Ollama => {
            post_json(
                &http,
                &format!("{url}/api/chat"),
                &ollama_body(&engine.model, messages, tools),
            )
            .await?
        }
        EngineKind::OpenAi => {
            post_json(
                &http,
                &format!("{}/chat/completions", openai_base(&url)),
                &openai_body(&engine.model, messages, tools),
            )
            .await?
        }
        EngineKind::ClaudeCode | EngineKind::Codex => unreachable!("rejected above"),
    };
    parse_reply(engine.kind, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_apps_by_their_port() {
        assert_eq!(app_name("http://127.0.0.1:1234"), "LM Studio");
        assert_eq!(app_name("http://127.0.0.1:1337/v1"), "Jan");
        assert_eq!(app_name("http://localhost:9931/"), "llama.cpp");
        assert_eq!(
            app_name("http://127.0.0.1:5000"),
            "serveur compatible OpenAI"
        );
    }

    #[test]
    fn rejects_a_remote_address() {
        assert!(check_local("http://example.com:11434").is_err());
        assert_eq!(
            check_local("http://127.0.0.1:11434/").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            openai_base("http://127.0.0.1:9931"),
            "http://127.0.0.1:9931/v1"
        );
        assert_eq!(
            openai_base("http://127.0.0.1:9931/v1/"),
            "http://127.0.0.1:9931/v1"
        );
    }

    #[test]
    fn reads_tool_calls_in_both_formats() {
        let ollama = json!({"message": {"role": "assistant", "content": "", "tool_calls": [
            {"function": {"name": "operations", "arguments": {"texte": "amazon"}}}
        ]}});
        let m = parse_reply(EngineKind::Ollama, &ollama).unwrap();
        assert_eq!(m.tool_calls[0].name, "operations");
        assert_eq!(m.tool_calls[0].arguments["texte"], "amazon");

        let openai = json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [
            {"id": "call_1", "type": "function", "function": {"name": "calculer", "arguments": "{\"expression\":\"1+1\"}"}}
        ]}}]});
        let m = parse_reply(EngineKind::OpenAi, &openai).unwrap();
        assert_eq!(m.tool_calls[0].id, "call_1");
        assert_eq!(m.tool_calls[0].arguments["expression"], "1+1");
    }

    #[test]
    fn writes_tool_messages_in_each_format() {
        let msgs = vec![
            Msg::new("user", "Combien ?"),
            Msg {
                role: "assistant".into(),
                tool_calls: vec![ToolCall {
                    id: "c1".into(),
                    name: "patrimoine".into(),
                    arguments: json!({}),
                }],
                ..Default::default()
            },
            Msg {
                role: "tool".into(),
                content: "{}".into(),
                tool_call_id: Some("c1".into()),
                tool_name: Some("patrimoine".into()),
                ..Default::default()
            },
        ];
        let o = ollama_body("qwen3.5:9b", &msgs, &[json!({"type": "function"})]);
        assert_eq!(o["stream"], false);
        assert_eq!(o["options"]["num_ctx"], OLLAMA_NUM_CTX);
        assert_eq!(
            o["messages"][1]["tool_calls"][0]["function"]["name"],
            "patrimoine"
        );
        assert_eq!(o["messages"][2]["tool_name"], "patrimoine");
        let a = openai_body("m", &msgs, &[]);
        assert!(a.get("tools").is_none());
        assert_eq!(
            a["messages"][1]["tool_calls"][0]["function"]["arguments"],
            "{}"
        );
        assert_eq!(a["messages"][2]["tool_call_id"], "c1");
    }

    #[tokio::test]
    async fn chats_with_a_mock_ollama() {
        let mut server = mockito::Server::new_async().await;
        let reply = json!({"message": {"role": "assistant", "content": "Bonjour"}});
        let m = server
            .mock("POST", "/api/chat")
            .with_body(reply.to_string())
            .create_async()
            .await;
        // mockito listens on 127.0.0.1: local address accepted.
        let engine = Engine {
            kind: EngineKind::Ollama,
            url: server.url(),
            model: "qwen3.5:9b".into(),
        };
        let out = chat(&engine, &[Msg::new("user", "Salut")], &[])
            .await
            .unwrap();
        assert_eq!(out.content, "Bonjour");
        m.assert_async().await;
    }
}
