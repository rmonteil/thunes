//! Local, optional AI assistant (disabled by default).
//!
//! The language model runs on the computer (Ollama or llama.cpp): nothing
//! leaves the machine. It only knows the user's finances through
//! read-only tools that call the Thunes engines; it does not
//! compute in its head (`calculer` tool) and every figure in its answer is
//! compared with the data returned by the tools (see [`facts`]).
//!
//! This module is pure: tool definitions, settings, instructions, compact
//! formatting of results. Network calls live in `thunes-sync::llm`
//! and tool execution in the application.

pub mod calc;
pub mod cloud;
pub mod facts;
pub mod ui;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Recognized local engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    /// Ollama (native `/api/chat` API, port 11434 by default).
    #[default]
    Ollama,
    /// OpenAI-compatible server on the machine: llama.cpp (`llama-server`), LM Studio, Jan…
    OpenAi,
    /// The user's Claude account, through the Claude Code installed and signed in
    /// on the computer (see [`cloud`]). The data read is sent to Anthropic.
    ClaudeCode,
    /// The user's ChatGPT account, through the installed and signed-in Codex.
    /// The data read is sent to OpenAI.
    Codex,
}

impl EngineKind {
    /// The model runs at an online provider (with the user's account).
    pub fn is_cloud(self) -> bool {
        matches!(self, Self::ClaudeCode | Self::Codex)
    }
}

/// Assistant settings, saved in the vault (key `assistant`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Disabled by default: nothing happens until the user turns it on.
    pub enabled: bool,
    pub engine: EngineKind,
    /// Engine address; only on this computer (see [`is_local_url`]).
    pub url: String,
    /// Chosen model (Ollama name, or identifier returned by `/v1/models`).
    pub model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            engine: EngineKind::Ollama,
            url: OLLAMA_URL.into(),
            model: String::new(),
        }
    }
}

/// Ollama default address (Ollama documentation, FAQ: `localhost:11434`).
pub const OLLAMA_URL: &str = "http://127.0.0.1:11434";
/// `llama-server` default port (llama.cpp README, `--port` option, default 9931).
pub const LLAMA_CPP_URL: &str = "http://127.0.0.1:9931";
/// Former `llama-server` default port, still very common in guides.
pub const LLAMA_CPP_LEGACY_URL: &str = "http://127.0.0.1:8080";
/// Default port of the LM Studio local server.
pub const LM_STUDIO_URL: &str = "http://127.0.0.1:1234";
/// Jan local server (docs.jan.ai/desktop/api-server, reviewed on 08/12/2026:
/// 127.0.0.1:1337, /v1 prefix, no key by default).
pub const JAN_URL: &str = "http://127.0.0.1:1337";

/// True if the address refers to this computer (loopback): the only
/// allowed destination for the vault's data.
pub fn is_local_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    // No "user@host" credentials: they are used to disguise an address.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        match v6.split_once(']') {
            Some((h, after)) if after.is_empty() || after.starts_with(':') => h,
            _ => return false,
        }
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host == "::1" {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts[0] == "127"
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
}

/// A tool offered to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// Label shown under the answer ("D'après : …").
    pub label: &'static str,
    /// Thunes page where to check: (view, tab).
    pub page: (&'static str, &'static str),
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "patrimoine",
        description: "Patrimoine net du foyer aujourd'hui : total, répartition par catégorie et par type de compte, chaque compte avec sa valeur, plus-value latente, évolution récente (mois par mois).",
        label: "Patrimoine",
        page: ("patrimoine", "vue"),
    },
    Tool {
        name: "budget",
        description: "Indicateurs du budget : revenus et dépenses mensuels, taux d'épargne et sa source, épargne de précaution, rendement et frais des placements, santé financière.",
        label: "Budget et indicateurs",
        page: ("budget", "flux"),
    },
    Tool {
        name: "operations",
        description: "Opérations bancaires filtrées : totaux de revenus, dépenses et épargne, dépenses par catégorie et par mois, principaux bénéficiaires, plus grosses dépenses, et la liste des opérations. Utilise les filtres pour répondre à « combien j'ai dépensé en restaurants en novembre » ou « mes paiements Amazon ».",
        label: "Opérations",
        page: ("budget", "operations"),
    },
    Tool {
        name: "impot",
        description: "Impôt sur le revenu du foyer : avis d'impôt saisi (revenu, parts, impôt payé, tranche marginale TMI) et estimation de l'impôt de l'année.",
        label: "Mon impôt",
        page: ("revenus", "impot"),
    },
    Tool {
        name: "conseil_per",
        description: "Intérêt d'un versement sur un PER pour ce foyer : économie d'impôt réelle calculée par Thunes, plafond disponible, comparaison avec PEA et assurance vie.",
        label: "Plafond et intérêt du PER",
        page: ("revenus", "impot"),
    },
    Tool {
        name: "salaire",
        description: "Salaires d'après les bulletins de paie : net versé, brut, évolution par année, épargne salariale.",
        label: "Salaire",
        page: ("revenus", "salaire"),
    },
    Tool {
        name: "revenus_patrimoine",
        description: "Revenus du patrimoine (revenus passifs) : intérêts des livrets, loyers, dividendes, et part des dépenses qu'ils couvrent.",
        label: "Revenus du patrimoine",
        page: ("revenus", "patrimoine"),
    },
    Tool {
        name: "projets",
        description: "Projets d'épargne (voyage, voiture, apport…) : montant visé, déjà mis de côté, date, effort mensuel, épargne de précaution.",
        label: "Mon plan d'épargne",
        page: ("objectifs", "plan"),
    },
    Tool {
        name: "retraite",
        description: "Retraite obligatoire : pension estimée ou touchée, âge de départ, trimestres, d'après le relevé saisi.",
        label: "Ma retraite",
        page: ("objectifs", "retraite"),
    },
    Tool {
        name: "bourse",
        description: "Répartition des placements en bourse (PEA, CTO, assurance vie) par ligne, classe d'actifs, zone et secteur.",
        label: "Lignes de bourse",
        page: ("patrimoine", "comptes"),
    },
    Tool {
        name: "crypto",
        description: "Portefeuille crypto : valeur par actif et par plateforme, plus-values, ce qu'il faut déclarer (2086, 3916-bis).",
        label: "Mes cryptos",
        page: ("patrimoine", "crypto"),
    },
    Tool {
        name: "transmission",
        description: "Transmission : estimation de la succession (ce que chaque héritier recevrait, droits) et des assurances vie (bénéficiaires, fiscalité au décès).",
        label: "Transmission",
        page: ("famille", "transmission"),
    },
    Tool {
        name: "a_faire",
        description: "Ce qui manque dans Thunes pour des chiffres justes (données à compléter), avec la page où le faire.",
        label: "À faire",
        page: ("accueil", ""),
    },
    Tool {
        name: "calculer",
        description: "Calcule une expression arithmétique exacte (+ - * / parenthèses, décimales avec un point). À utiliser pour toute somme, différence, moyenne ou pourcentage au lieu de calculer de tête.",
        label: "Calcul",
        page: ("", ""),
    },
];

/// Added to the instructions when the screen is filtered on some people: the
/// tools only return their share, and the answer must say who it is about.
pub fn scope_note(names: &[String]) -> String {
    format!(
        "\n\nFiltre affiché à l'écran : {}. Les outils ne renvoient que la part de {} (revenus qu'elles gagnent, leur part des comptes communs), pas tout le foyer. Précise-le dans ta réponse.",
        names.join(", "),
        if names.len() > 1 {
            "ces personnes"
        } else {
            "cette personne"
        }
    )
}

pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// JSON Schema parameters of each tool.
fn parameters(name: &str) -> Value {
    match name {
        "operations" => json!({
            "type": "object",
            "properties": {
                "texte": {"type": "string", "description": "Mot à chercher dans le libellé, le bénéficiaire ou la note (ex. « amazon », « loyer »)."},
                "categorie": {"type": "string", "description": "Clé de catégorie, par ex. depense:alimentation, depense:restaurants, depense:logement, depense:transport, depense:abonnements, depense:loisirs, depense:vacances, depense:sante, depense:shopping, depense:energie, depense:telecom, depense:impots, revenu:salaire, revenu:loyers, revenu:dividendes, epargne."},
                "du": {"type": "string", "description": "Date de début incluse, AAAA-MM-JJ."},
                "au": {"type": "string", "description": "Date de fin incluse, AAAA-MM-JJ."},
                "sens": {"type": "string", "enum": ["tout", "credits", "debits"], "description": "credits = entrées d'argent, debits = sorties."}
            }
        }),
        "calculer" => json!({
            "type": "object",
            "properties": {"expression": {"type": "string", "description": "Par exemple (1250.40 + 980) / 2"}},
            "required": ["expression"]
        }),
        _ => json!({"type": "object", "properties": {}}),
    }
}

/// List of tools in the format expected by Ollama and OpenAI-compatible servers.
pub fn tool_schemas() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {"name": t.name, "description": t.description, "parameters": parameters(t.name)}
            })
        })
        .collect()
}

/// Instructions given to the model before the conversation.
pub fn system_prompt(today: NaiveDate) -> String {
    format!(
        "Tu es l'assistant de Thunes, une application de suivi de patrimoine qui tourne entièrement sur l'ordinateur de l'utilisateur. \
Nous sommes le {today}.\n\
Règles, à respecter strictement :\n\
1. Tu ne sais rien des finances de l'utilisateur sans appeler un outil. Avant de donner un chiffre, appelle l'outil adapté.\n\
2. N'invente jamais un montant, un taux, un plafond ou un barème. Si les outils ne donnent pas l'information, dis-le simplement et indique la page de Thunes où la renseigner.\n\
3. Pour toute somme, différence, moyenne ou pourcentage, appelle l'outil calculer au lieu de calculer de tête.\n\
4. Dans les résultats des outils, les champs finissant par _eur sont en euros ; un taux entre 0 et 1 est une fraction (0.03 = 3 %).\n\
5. Réponds en français, en tutoyant, en quelques phrases courtes. Écris les montants à la française (12 345,67 €).\n\
6. Tu informes, tu ne conseilles pas : ne recommande aucun produit financier précis. Pour une décision, renvoie vers la page de Thunes concernée (par exemple Objectifs › Projections).\n\
7. Tu ne peux rien modifier dans Thunes : tu lis seulement.{}",
        ui::local_instructions()
    )
}

/// Rounds to `d` decimals.
fn round(x: f64, d: i32) -> f64 {
    let p = 10f64.powi(d);
    (x * p).round() / p
}

/// Keys of no interest to the model (technical identifiers, styles…).
const DROPPED: &[&str] = &[
    "fingerprint",
    "digest",
    "color",
    "icon",
    "svg",
    "raw",
    "bytes",
    "link_id",
    "external_id",
    "import_id",
    "created_at",
    "archived",
    "currency",
    "dismissable",
    "fix",
];
/// Series where only the latest points matter.
const RECENT_FIRST: &[&str] = &[
    "history",
    "months",
    "points",
    "series",
    "years",
    "monthly",
    "values",
    "valuations",
];

/// Puts a tool result into a short, pitfall-free form for a small model:
/// cents converted to euros (`total_cents` → `total_eur`), empty values
/// removed, lists shortened (`max_items` items, the most recent ones for
/// series), limited decimals.
pub fn compact(v: &Value, max_items: usize) -> Value {
    compact_in(v, max_items, "")
}

fn compact_in(v: &Value, max_items: usize, key: &str) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                if DROPPED.contains(&k.as_str()) || is_empty(val) {
                    continue;
                }
                let base =
                    k.strip_suffix("_cents")
                        .or(if k == "cents" { Some("montant") } else { None });
                if let Some(base) = base {
                    out.insert(format!("{base}_eur"), cents_to_eur(val));
                } else {
                    out.insert(k.clone(), compact_in(val, max_items, k));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => {
            let n = items.len();
            let keep = max_items.max(1);
            if n <= keep {
                return Value::Array(
                    items
                        .iter()
                        .map(|x| compact_in(x, max_items, key))
                        .collect(),
                );
            }
            let recent = RECENT_FIRST.contains(&key);
            let slice = if recent {
                &items[n - keep..]
            } else {
                &items[..keep]
            };
            let mut out: Vec<Value> = slice
                .iter()
                .map(|x| compact_in(x, max_items, key))
                .collect();
            let note = if recent {
                format!("({} éléments plus anciens non montrés)", n - keep)
            } else {
                format!("(et {} autres éléments non montrés)", n - keep)
            };
            if recent {
                out.insert(0, Value::String(note))
            } else {
                out.push(Value::String(note))
            }
            Value::Array(out)
        }
        Value::Number(n) if n.is_f64() => n
            .as_f64()
            .map(|x| json!(round(x, 4)))
            .unwrap_or(Value::Null),
        _ => v.clone(),
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

fn cents_to_eur(v: &Value) -> Value {
    match v {
        Value::Number(n) => n
            .as_f64()
            .map(|c| json!(round(c / 100.0, 2)))
            .unwrap_or(Value::Null),
        Value::Array(a) => Value::Array(a.iter().map(cents_to_eur).collect()),
        other => other.clone(),
    }
}

/// The most detailed result that fits in `max_chars` characters (the
/// context of a small local model is short).
pub fn fit(v: &Value, max_chars: usize) -> String {
    for items in [30, 15, 8, 4, 2] {
        let s = compact(v, items).to_string();
        if s.chars().count() <= max_chars {
            return s;
        }
    }
    let s = compact(v, 1).to_string();
    let cut: String = s.chars().take(max_chars).collect();
    format!("{cut}… (résultat tronqué)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_this_computer_are_accepted() {
        for ok in [
            "http://127.0.0.1:11434",
            "http://localhost:9931/v1",
            "http://[::1]:8080",
            "https://127.0.0.2",
            "http://LOCALHOST",
        ] {
            assert!(is_local_url(ok), "{ok}");
        }
        for ko in [
            "http://192.168.1.10:11434",
            "http://localhost.evil.com",
            "http://127.0.0.1.evil.com",
            "http://user@evil.com",
            "http://localhost@evil.com",
            "http://example.com/?h=localhost",
            "ftp://127.0.0.1",
            "127.0.0.1:11434",
            "http://[::1].evil.com",
            "http://0.0.0.0:11434",
        ] {
            assert!(!is_local_url(ko), "{ko}");
        }
    }

    #[test]
    fn cents_become_euros_and_lists_get_shortened() {
        let v = json!({
            "total_cents": 1_234_567,
            "rate": 0.034_567_89,
            "fingerprint": "abc",
            "note": null,
            "accounts": [{"name": "A", "value_cents": 100}, {"name": "B", "value_cents": 250}, {"name": "C", "value_cents": 3}],
            "history": [1, 2, 3, 4],
            "slice": {"cents": 990}
        });
        let c = compact(&v, 2);
        assert_eq!(c["total_eur"], json!(12_345.67));
        assert_eq!(c["rate"], json!(0.0346));
        assert!(c.get("fingerprint").is_none() && c.get("note").is_none());
        assert_eq!(c["accounts"][1]["value_eur"], json!(2.5));
        assert_eq!(
            c["accounts"][2],
            json!("(et 1 autres éléments non montrés)")
        );
        // Series keep the most recent points.
        assert_eq!(
            c["history"],
            json!(["(2 éléments plus anciens non montrés)", 3, 4])
        );
        assert_eq!(c["slice"]["montant_eur"], json!(9.9));
    }

    #[test]
    fn fit_respects_the_size() {
        let v = json!({"ops": (0..500).map(|i| json!({"label": format!("operation {i}"), "amount_cents": i})).collect::<Vec<_>>()});
        assert!(fit(&v, 800).chars().count() <= 820);
    }

    #[test]
    fn every_tool_has_a_schema() {
        let s = tool_schemas();
        assert_eq!(s.len(), TOOLS.len());
        assert!(
            s.iter()
                .all(|t| t["function"]["parameters"]["type"] == "object")
        );
        assert!(tool("operations").is_some() && tool("inconnu").is_none());
        let names: std::collections::HashSet<_> = TOOLS.iter().map(|t| t.name).collect();
        assert_eq!(names.len(), TOOLS.len());
    }

    #[test]
    fn settings_disabled_by_default() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(!s.enabled);
        assert!(is_local_url(&s.url));
    }
}
