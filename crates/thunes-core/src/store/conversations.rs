//! Assistant conversation history, kept in the (encrypted) vault.
//!
//! One conversation per key `chat:<id>` in the `settings` table, like the
//! drafts: nothing leaves the computer and everything goes away with the
//! vault. The core keeps each turn's answer as the screen sent it (text,
//! visual part, sources…); it only reads the question and the answer text
//! to build titles and to search.

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::error::{Error, Result};
use crate::finance::categorize::normalize;

const PREFIX: &str = "chat:";
/// A conversation longer than this is refused (it would slow down the list):
/// the screen offers to start a new one.
pub const CONVERSATION_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Length of an automatic title, in characters.
const TITLE_CHARS: usize = 70;
/// Characters of context around a search match.
const SNIPPET_CHARS: usize = 90;

/// One question and what came back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatTurn {
    pub question: String,
    /// The answer as the assistant gave it (`text`, `ui`, `sources`…), or null.
    #[serde(default)]
    pub answer: serde_json::Value,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub stopped: bool,
    /// When the question was asked (RFC 3339): the figures of the answer date from then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<String>,
    /// People of the filter when it was asked (« Léa »), empty for the whole household.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_whom: Option<String>,
}

impl ChatTurn {
    fn answer_text(&self) -> &str {
        self.answer
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
    }
}

/// A saved conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    /// Empty: the first question is used.
    #[serde(default)]
    pub title: String,
    /// Set by the vault (RFC 3339).
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    pub turns: Vec<ChatTurn>,
}

/// A conversation in the history list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    /// Number of questions asked.
    pub questions: usize,
    /// Search: the passage that matches (empty when the title matches, or without a search).
    pub snippet: String,
}

fn key(id: &str) -> Result<String> {
    let k = id.trim();
    if k.is_empty()
        || k.len() > 64
        || !k
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::Invalid("conversation : identifiant invalide".into()));
    }
    Ok(format!("{PREFIX}{k}"))
}

/// Title made from the first question: one line, cut on a word.
pub fn auto_title(question: &str) -> String {
    let line = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= TITLE_CHARS {
        return line;
    }
    let cut: String = line.chars().take(TITLE_CHARS).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > TITLE_CHARS / 2 => &cut[..i],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', ' ']))
}

fn title_of(c: &Conversation) -> String {
    let t = c.title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    c.turns
        .first()
        .map(|t| auto_title(&t.question))
        .unwrap_or_else(|| "Conversation".into())
}

/// Words of the search, normalized (no accents, any case).
fn words(query: &str) -> Vec<String> {
    normalize(query)
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Passage of `text` around the first word found, or None if one word is missing.
fn snippet(text: &str, words: &[String]) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // `normalize` keeps one char per char (only accents and spaces change),
    // so positions in chars are the same in both strings.
    let folded: Vec<char> = line
        .chars()
        .map(|c| normalize(&c.to_string()).chars().next().unwrap_or(' '))
        .collect();
    let folded: String = folded.into_iter().collect();
    let mut first: Option<usize> = None;
    for w in words {
        let at = folded.find(w.as_str())?;
        let at = folded[..at].chars().count();
        first = Some(first.map_or(at, |f| f.min(at)));
    }
    let at = first?;
    let chars: Vec<char> = line.chars().collect();
    let start = at.saturating_sub(SNIPPET_CHARS / 3);
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s = format!("…{}", s.trim_start());
    }
    if end < chars.len() {
        s = format!("{}…", s.trim_end());
    }
    Some(s)
}

/// Does the conversation match all the words? Returns the passage to show.
fn matches(c: &Conversation, title: &str, words: &[String]) -> Option<String> {
    let folded_title = normalize(title);
    // Every word somewhere in the conversation.
    let all = normalize(
        &std::iter::once(title.to_string())
            .chain(
                c.turns
                    .iter()
                    .flat_map(|t| [t.question.clone(), t.answer_text().to_string()]),
            )
            .collect::<Vec<_>>()
            .join(" "),
    );
    if !words.iter().all(|w| all.contains(w.as_str())) {
        return None;
    }
    if words.iter().all(|w| folded_title.contains(w.as_str())) {
        return Some(String::new());
    }
    // The first question or answer containing one of the words.
    for t in &c.turns {
        for text in [t.question.as_str(), t.answer_text()] {
            for w in words {
                if let Some(s) = snippet(text, std::slice::from_ref(w)) {
                    return Some(s);
                }
            }
        }
    }
    Some(String::new())
}

impl Store {
    /// Saves (or replaces) a conversation; returns it with its dates.
    /// A conversation without any question is not kept.
    pub fn save_conversation(&self, conversation: &Conversation) -> Result<Conversation> {
        let k = key(&conversation.id)?;
        let mut c = conversation.clone();
        c.id = c.id.trim().to_string();
        c.title = c.title.trim().chars().take(120).collect();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
        // Dates of the questions when the screen gave them (the last one
        // orders the history), otherwise now.
        let asked = || c.turns.iter().filter_map(|t| t.asked_at.clone());
        let first = asked().min().unwrap_or_else(|| now.clone());
        let last = asked().max().unwrap_or_else(|| now.clone());
        let previous = self.get_conversation(&c.id)?;
        c.created_at = previous
            .as_ref()
            .map(|p| p.created_at.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or(first);
        c.updated_at = last;
        if c.turns.is_empty() {
            self.delete_conversation(&c.id)?;
            return Ok(c);
        }
        let json = serde_json::to_string(&c).map_err(|e| Error::Invalid(e.to_string()))?;
        if json.len() > CONVERSATION_MAX_BYTES {
            return Err(Error::Invalid(
                "conversation trop longue pour être gardée : commence-en une nouvelle".into(),
            ));
        }
        self.set_setting(&k, &json)?;
        Ok(c)
    }

    pub fn get_conversation(&self, id: &str) -> Result<Option<Conversation>> {
        Ok(self
            .get_setting(&key(id)?)?
            .and_then(|v| serde_json::from_str(&v).ok()))
    }

    /// New title; an empty title goes back to the first question.
    pub fn rename_conversation(&self, id: &str, title: &str) -> Result<()> {
        let Some(mut c) = self.get_conversation(id)? else {
            return Err(Error::Invalid("conversation introuvable".into()));
        };
        c.title = title.trim().chars().take(120).collect();
        let json = serde_json::to_string(&c).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(&key(id)?, &json)
    }

    /// No effect if it does not exist.
    pub fn delete_conversation(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", [key(id)?])?;
        Ok(())
    }

    /// Deletes the whole history; returns how many conversations were deleted.
    pub fn clear_conversations(&self) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM settings WHERE key LIKE 'chat:%'", [])?)
    }

    fn all_conversations(&self) -> Result<Vec<Conversation>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key LIKE 'chat:%'")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = vec![];
        for v in rows {
            if let Ok(c) = serde_json::from_str::<Conversation>(&v?) {
                out.push(c);
            }
        }
        Ok(out)
    }

    /// History, most recent first; with a search, only the conversations
    /// containing every word (title, questions or answers, accents ignored).
    pub fn list_conversations(&self, query: &str) -> Result<Vec<ConversationSummary>> {
        let words = words(query);
        let mut out: Vec<ConversationSummary> = self
            .all_conversations()?
            .into_iter()
            .filter_map(|c| {
                let title = title_of(&c);
                let snippet = if words.is_empty() {
                    String::new()
                } else {
                    matches(&c, &title, &words)?
                };
                Some(ConversationSummary {
                    id: c.id.clone(),
                    title,
                    created_at: c.created_at.clone(),
                    updated_at: c.updated_at.clone(),
                    questions: c.turns.len(),
                    snippet,
                })
            })
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn turn(q: &str, a: &str) -> ChatTurn {
        ChatTurn {
            question: q.into(),
            answer: json!({ "text": a, "ui": null, "sources": [], "unverified": [], "no_data": false, "seconds": 2 }),
            error: None,
            stopped: false,
            asked_at: None,
            for_whom: None,
        }
    }

    fn conv(id: &str, turns: Vec<ChatTurn>) -> Conversation {
        Conversation {
            id: id.into(),
            title: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            turns,
        }
    }

    #[test]
    fn saves_lists_searches_renames_and_deletes() {
        let s = Store::in_memory().unwrap();
        assert!(s.list_conversations("").unwrap().is_empty());
        let a = s
            .save_conversation(&conv(
                "a1",
                vec![turn(
                    "Combien j'ai dépensé en restaurants le mois dernier ?",
                    "Tu as dépensé 312 € en restaurants en novembre.",
                )],
            ))
            .unwrap();
        assert!(!a.created_at.is_empty());
        s.save_conversation(&conv(
            "b2",
            vec![
                turn(
                    "Quel est mon taux d'épargne ?",
                    "Ton taux d'épargne est de 18 %.",
                ),
                turn(
                    "Et l'an dernier ?",
                    "Il était de 15 % en 2025, surtout grâce à la prime.",
                ),
            ],
        ))
        .unwrap();

        let all = s.list_conversations("").unwrap();
        assert_eq!(all.len(), 2);
        let b = all.iter().find(|c| c.id == "b2").unwrap();
        assert_eq!(b.title, "Quel est mon taux d'épargne ?");
        assert_eq!(b.questions, 2);

        // Accents and case ignored; every word must be present.
        let found = s.list_conversations("EPARGNE prime").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "b2");
        // Found in an answer: the passage is shown.
        let found = s.list_conversations("novembre").unwrap();
        assert_eq!(found.len(), 1);
        assert!(
            found[0].snippet.contains("novembre"),
            "{}",
            found[0].snippet
        );
        // Found in the title: no passage needed.
        assert_eq!(s.list_conversations("restaurants").unwrap()[0].snippet, "");
        assert!(
            s.list_conversations("crédit immobilier")
                .unwrap()
                .is_empty()
        );

        s.rename_conversation("a1", "Restos").unwrap();
        assert_eq!(s.get_conversation("a1").unwrap().unwrap().title, "Restos");
        assert_eq!(s.list_conversations("restos").unwrap().len(), 1);
        // Resaving keeps the creation date.
        let again = s
            .save_conversation(&s.get_conversation("a1").unwrap().unwrap())
            .unwrap();
        assert_eq!(again.created_at, a.created_at);

        s.delete_conversation("a1").unwrap();
        assert_eq!(s.list_conversations("").unwrap().len(), 1);
        assert_eq!(s.clear_conversations().unwrap(), 1);
        assert!(s.list_conversations("").unwrap().is_empty());
        // Drafts and settings are not touched.
        assert!(key("../x").is_err());
    }

    #[test]
    fn history_is_ordered_by_the_last_question() {
        let s = Store::in_memory().unwrap();
        let mut old = turn("Ancienne", "Oui");
        old.asked_at = Some("2026-11-02T09:00:00.000Z".into());
        s.save_conversation(&conv("old", vec![old])).unwrap();
        let mut recent = turn("Récente", "Oui");
        recent.asked_at = Some("2026-12-08T09:00:00.000Z".into());
        s.save_conversation(&conv("new", vec![recent])).unwrap();
        let list = s.list_conversations("").unwrap();
        assert_eq!(list[0].id, "new");
        assert_eq!(list[1].updated_at, "2026-11-02T09:00:00.000Z");
        assert_eq!(list[1].created_at, "2026-11-02T09:00:00.000Z");
    }

    #[test]
    fn empty_conversation_is_not_kept() {
        let s = Store::in_memory().unwrap();
        s.save_conversation(&conv("e", vec![turn("Bonjour", "Bonjour !")]))
            .unwrap();
        s.save_conversation(&conv("e", vec![])).unwrap();
        assert!(s.get_conversation("e").unwrap().is_none());
    }

    #[test]
    fn titles_are_short_and_cut_on_a_word() {
        assert_eq!(auto_title("  Mon   patrimoine ?\n"), "Mon patrimoine ?");
        let long = "Combien je peux encore verser sur mon PER cette année, et qu'est-ce que ça me ferait économiser sur mon impôt ?";
        let t = auto_title(long);
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= TITLE_CHARS + 1);
        assert!(long.starts_with(t.trim_end_matches('…')));
    }

    #[test]
    fn snippet_keeps_accents_and_finds_folded_words() {
        let s = snippet(
            "Ton épargne de précaution couvre 4 mois de dépenses.",
            &["DEPENSES".into()],
        )
        .unwrap();
        assert!(s.contains("dépenses"));
    }
}
