//! Assistant avec le compte Claude ou ChatGPT de l'utilisateur.
//!
//! Thunes lance le programme officiel déjà installé et connecté sur
//! l'ordinateur (Claude Code `claude -p`, ou Codex `codex exec`), sans aucun
//! de leurs outils : le modèle ne peut ni lire de fichier, ni lancer de
//! commande, ni aller sur internet. Il demande à Thunes les données dont il a
//! besoin par un petit protocole texte (un objet JSON), Thunes les lit avec
//! les mêmes outils que l'assistant local, puis relance le programme avec les
//! résultats. Seules les données demandées pour la question partent.
//!
//! Ce module est pur : consignes, message envoyé, lecture de la réponse.

use chrono::NaiveDate;
use serde_json::{Value, json};

use super::{TOOLS, parameters};

/// Une demande d'outil du modèle.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub name: String,
    pub arguments: Value,
}

/// Ce que le modèle a répondu.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Il veut d'abord lire des données.
    Tools(Vec<Call>),
    /// Réponse finale à montrer.
    Answer(String),
}

/// Outils proposés : ceux de l'assistant local, sauf la calculatrice (ces
/// modèles calculent bien, et chaque nombre reste contrôlé après coup).
fn offered() -> impl Iterator<Item = &'static super::Tool> {
    TOOLS.iter().filter(|t| t.name != "calculer")
}

/// Consignes (remplacent celles du programme : pas d'outils de code).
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
5. Tu ne peux rien modifier dans Thunes."
    )
}

/// Un échange déjà fait dans cette question : demandes et résultats lus.
#[derive(Debug, Clone)]
pub struct Exchange {
    pub calls: Vec<Call>,
    /// Résultat (déjà raccourci) de chaque demande, dans le même ordre.
    pub results: Vec<String>,
}

/// Message envoyé au programme : conversation précédente, question, données
/// déjà lues. `last` : plus de lecture possible, il faut répondre.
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

/// Premier objet JSON équilibré d'un texte (le modèle l'entoure parfois de ```json).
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
                    // Pas du JSON valide : on cherche le suivant.
                    start = None;
                }
            }
            _ => {}
        }
    }
    None
}

/// Lit la réponse du modèle. Un texte libre est pris comme réponse finale.
pub fn parse(text: &str) -> Reply {
    let Some(v) = first_object(text) else {
        return Reply::Answer(text.trim().to_owned());
    };
    if let Some(r) = v
        .get("reponse")
        .or_else(|| v.get("réponse"))
        .and_then(Value::as_str)
    {
        return Reply::Answer(r.trim().to_owned());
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
        Reply::Answer(text.trim().to_owned())
    } else {
        Reply::Tools(calls)
    }
}

/// Vrai si l'outil est proposé à ces modèles.
pub fn is_offered(name: &str) -> bool {
    offered().any(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_les_demandes_et_les_reponses() {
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
        assert_eq!(
            parse("{\"reponse\": \"Ton patrimoine vaut 12 345 €.\"}"),
            Reply::Answer("Ton patrimoine vaut 12 345 €.".into())
        );
        assert_eq!(
            parse("Bonjour, je n'ai pas compris."),
            Reply::Answer("Bonjour, je n'ai pas compris.".into())
        );
        assert_eq!(
            parse("{pas json} puis {\"reponse\": \"ok\"}"),
            Reply::Answer("ok".into())
        );
    }

    #[test]
    fn consignes_et_message() {
        let p = system_prompt(NaiveDate::from_ymd_opt(2026, 12, 8).unwrap());
        assert!(p.contains("- patrimoine :") && p.contains("depense:restaurants"));
        assert!(!p.contains("- calculer"));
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
