//! Assistant using the user's Claude or ChatGPT account.
//!
//! Thunes launches the official program already installed and signed in on
//! the computer (Claude Code `claude -p`, or Codex `codex exec`), without any
//! of their tools: the model can neither read a file, nor run a
//! command, nor go on the internet. It asks Thunes for the data it
//! needs through a small text protocol (a JSON object), Thunes reads it with
//! the same tools as the local assistant, then relaunches the program with the
//! results. Only the data requested for the question is sent out.
//!
//! This module is pure: instructions, message sent, parsing of the reply.

use chrono::NaiveDate;
use serde_json::{Value, json};

use super::{TOOLS, parameters};

/// A tool request from the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub name: String,
    pub arguments: Value,
}

/// What the model replied.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// It first wants to read some data.
    Tools(Vec<Call>),
    /// Final answer to show, with its optional visual part (OpenUI Lang).
    Answer { text: String, ui: Option<String> },
}

/// Offered tools: those of the local assistant, except the calculator (these
/// models compute well, and every number is still checked afterwards).
fn offered() -> impl Iterator<Item = &'static super::Tool> {
    TOOLS.iter().filter(|t| t.name != "calculer")
}

/// Instructions (replace the program's own: no coding tools).
pub fn system_prompt(today: NaiveDate) -> String {
    let mut tools = String::new();
    for t in offered() {
        let params = parameters(t.name);
        let props = params
            .get("properties")
            .and_then(Value::as_object)
            .filter(|p| !p.is_empty())
            .map(|p| {
                let names: Vec<&str> = p.keys().map(String::as_str).collect();
                format!(" Arguments facultatifs : {}.", names.join(", "))
            })
            .unwrap_or_default();
        tools.push_str(&format!("- {} : {}{}\n", t.name, t.description, props));
        if t.name == "operations" {
            if let Some(cat) = params
                .pointer("/properties/categorie/description")
                .and_then(Value::as_str)
            {
                tools.push_str(&format!("  (categorie : {cat} Dates au format AAAA-MM-JJ ; sens : tout, credits ou debits.)\n"));
            }
        }
    }
    format!(
        "Tu es l'assistant de Thunes, l'application de suivi de patrimoine de l'utilisateur. Nous sommes le {today}.\n\
Tu ne connais ses finances qu'à travers les outils de Thunes ci-dessous, en lecture seule :\n{tools}\n\
Protocole, à respecter strictement : ta réponse est UN SEUL objet JSON, sans texte autour.\n\
- Pour lire des données : {{\"outils\": [{{\"nom\": \"operations\", \"arguments\": {{\"categorie\": \"depense:restaurants\", \"du\": \"2026-11-01\", \"au\": \"2026-11-30\"}}}}]}} (plusieurs outils possibles d'un coup ; ne demande que ceux utiles à la question).\n\
- Pour répondre : {{\"reponse\": \"ton texte\"}}.\n\
Règles :\n\
1. Avant de citer un chiffre sur ses finances, lis-le avec un outil. N'invente jamais un montant, un taux, un plafond ou un barème ; si l'information manque, dis-le et indique la page de Thunes où la renseigner (outil a_faire).\n\
2. Les champs finissant par _eur sont en euros ; un taux entre 0 et 1 est une fraction (0.03 = 3 %).\n\
3. Réponds en français, en tutoyant, en quelques phrases courtes, sans Markdown. Montants à la française (12 345,67 €).\n\
4. Tu informes, tu ne conseilles pas : ne recommande aucun produit financier précis ; pour décider, renvoie vers la page de Thunes concernée.\n\
5. Tu ne peux rien modifier dans Thunes.{}",
        super::ui::cloud_instructions()
    )
}

/// An exchange already made for this question: requests and results read.
#[derive(Debug, Clone)]
pub struct Exchange {
    pub calls: Vec<Call>,
    /// Result (already shortened) of each request, in the same order.
    pub results: Vec<String>,
}

/// Message sent to the program: previous conversation, question, data
/// already read. `last`: no more reads allowed, it must answer.
pub fn prompt(
    history: &[(String, String)],
    question: &str,
    done: &[Exchange],
    last: bool,
) -> String {
    let mut p = String::new();
    if !history.is_empty() {
        p.push_str("Conversation précédente :\n");
        for (role, text) in history {
            let who = if role == "user" {
                "Utilisateur"
            } else {
                "Assistant"
            };
            p.push_str(&format!("{who} : {text}\n"));
        }
        p.push('\n');
    }
    p.push_str(&format!("Question de l'utilisateur : {question}\n"));
    for ex in done {
        for (c, r) in ex.calls.iter().zip(&ex.results) {
            p.push_str(&format!(
                "\nRésultat de l'outil {} {} :\n{}\n",
                c.name, c.arguments, r
            ));
        }
    }
    if last {
        p.push_str("\nTu as lu tout ce qui était possible : réponds maintenant avec {\"reponse\": \"…\"}.\n");
    } else if !done.is_empty() {
        p.push_str("\nRéponds avec {\"reponse\": \"…\"}, ou demande d'autres outils si c'est indispensable.\n");
    }
    p
}

/// First balanced JSON object in a text (the model sometimes wraps it in ```json).
fn first_object(text: &str) -> Option<Value> {
    let bytes = text.as_bytes();
    let mut start = None;
    let (mut depth, mut in_str, mut escaped) = (0usize, false, false);
    for (i, &b) in bytes.iter().enumerate() {
        if start.is_none() {
            if b == b'{' {
                start = Some(i);
                depth = 1;
            }
            continue;
        }
        if in_str {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let s = start?;
                    if let Ok(v) = serde_json::from_str::<Value>(&text[s..=i]) {
                        return Some(v);
                    }
                    // Not valid JSON: look for the next one.
                    start = None;
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses the model's reply. Free text is taken as the final answer.
pub fn parse(text: &str) -> Reply {
    let Some(v) = first_object(text) else {
        return free_text(text);
    };
    if let Some(r) = v
        .get("reponse")
        .or_else(|| v.get("réponse"))
        .and_then(Value::as_str)
    {
        let ui = v
            .get("interface")
            .and_then(Value::as_str)
            .and_then(super::ui::program);
        return match ui {
            Some(ui) => Reply::Answer {
                text: r.trim().to_owned(),
                ui: Some(ui),
            },
            None => free_text(r),
        };
    }
    let calls: Vec<Call> = v
        .get("outils")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c
                .get("nom")
                .or_else(|| c.get("name"))
                .and_then(Value::as_str)?;
            Some(Call {
                name: name.trim().to_owned(),
                arguments: c
                    .get("arguments")
                    .filter(|a| a.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            })
        })
        .take(6)
        .collect();
    if calls.is_empty() {
        free_text(text)
    } else {
        Reply::Tools(calls)
    }
}

/// A text answer, possibly with an ```openui block.
fn free_text(text: &str) -> Reply {
    let (text, ui) = super::ui::split(text);
    Reply::Answer { text, ui }
}

/// True if the tool is offered to these models.
pub fn is_offered(name: &str) -> bool {
    offered().any(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_requests_and_answers() {
        let t = "```json\n{\"outils\": [{\"nom\": \"operations\", \"arguments\": {\"texte\": \"loyer {x}\"}}, {\"nom\": \"patrimoine\"}]}\n```";
        assert_eq!(
            parse(t),
            Reply::Tools(vec![
                Call {
                    name: "operations".into(),
                    arguments: json!({"texte": "loyer {x}"})
                },
                Call {
                    name: "patrimoine".into(),
                    arguments: json!({})
                },
            ])
        );
        let answer = |t: &str| Reply::Answer {
            text: t.into(),
            ui: None,
        };
        assert_eq!(
            parse("{\"reponse\": \"Ton patrimoine vaut 12 345 €.\"}"),
            answer("Ton patrimoine vaut 12 345 €.")
        );
        assert_eq!(
            parse("Bonjour, je n'ai pas compris."),
            answer("Bonjour, je n'ai pas compris.")
        );
        assert_eq!(parse("{pas json} puis {\"reponse\": \"ok\"}"), answer("ok"));
    }

    #[test]
    fn parses_the_visual_part() {
        let t = r#"{"reponse": "Voilà tes dépenses.", "interface": "root = Answer([l])\nl = PageLink(\"Voir\", \"budget/operations\")"}"#;
        assert_eq!(
            parse(t),
            Reply::Answer {
                text: "Voilà tes dépenses.".into(),
                ui: Some(
                    "root = Answer([l])\nl = PageLink(\"Voir\", \"budget/operations\")".into()
                ),
            }
        );
        // A block left in the text is separated too; an empty interface is ignored.
        match parse(r#"{"reponse": "Texte\n```openui\nroot = Answer([])\n```", "interface": ""}"#) {
            Reply::Answer { text, ui } => {
                assert_eq!(text, "Texte");
                assert_eq!(ui.as_deref(), Some("root = Answer([])"));
            }
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn instructions_and_message() {
        let p = system_prompt(NaiveDate::from_ymd_opt(2026, 12, 8).unwrap());
        assert!(p.contains("- patrimoine :") && p.contains("depense:restaurants"));
        assert!(!p.contains("- calculer"));
        assert!(p.contains("\"interface\"") && p.contains("BarChart("));
        assert!(!is_offered("calculer") && is_offered("budget"));
        let done = vec![Exchange {
            calls: vec![Call {
                name: "budget".into(),
                arguments: json!({}),
            }],
            results: vec!["{\"taux_epargne\":0.2}".into()],
        }];
        let m = prompt(
            &[
                ("user".into(), "Bonjour".into()),
                ("assistant".into(), "Salut".into()),
            ],
            "Mon taux d'épargne ?",
            &done,
            true,
        );
        assert!(
            m.contains("Utilisateur : Bonjour")
                && m.contains("Résultat de l'outil budget")
                && m.contains("réponds maintenant")
        );
    }
}
