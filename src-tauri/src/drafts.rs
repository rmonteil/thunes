//! Work in progress: encrypted drafts in the vault and the « À reprendre » ("to resume") list.

use tauri::State;
use thunes_core::Result;
use thunes_core::store::{Draft, PendingWork};

use crate::AppState;

/// Everything waiting to be resumed (drafts, payslips to review…).
#[tauri::command(async)]
pub fn pending_work(state: State<'_, AppState>) -> Result<Vec<PendingWork>> {
    state.with_reader(|s| s.pending_work())
}

#[tauri::command(async)]
pub fn get_draft(state: State<'_, AppState>, kind: String) -> Result<Option<Draft>> {
    state.with_reader(|s| s.get_draft(&kind))
}

/// Saves a draft; returns the save time (displayed as « Enregistré à … »).
#[tauri::command(async)]
pub fn save_draft(state: State<'_, AppState>, draft: Draft) -> Result<String> {
    state.with_store(|s| s.save_draft(&draft))
}

#[tauri::command(async)]
pub fn delete_draft(state: State<'_, AppState>, kind: String) -> Result<()> {
    state.with_store(|s| s.delete_draft(&kind))
}

// ---- Assistant conversation history (encrypted in the vault, like the drafts).

use thunes_core::store::{Conversation, ConversationSummary};

/// History list, most recent first; `query` searches titles, questions and answers.
#[tauri::command(async)]
pub fn assistant_conversations(
    state: State<'_, AppState>,
    query: Option<String>,
) -> Result<Vec<ConversationSummary>> {
    state.with_reader(|s| s.list_conversations(query.as_deref().unwrap_or("")))
}

#[tauri::command(async)]
pub fn assistant_conversation(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<Conversation>> {
    state.with_reader(|s| s.get_conversation(&id))
}

/// Saves the conversation on screen (after each answer). Asks nothing of the AI.
#[tauri::command(async)]
pub fn assistant_save_conversation(
    state: State<'_, AppState>,
    conversation: Conversation,
) -> Result<Conversation> {
    state.with_store(|s| s.save_conversation(&conversation))
}

#[tauri::command(async)]
pub fn assistant_rename_conversation(
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> Result<()> {
    state.with_store(|s| s.rename_conversation(&id, &title))
}

#[tauri::command(async)]
pub fn assistant_delete_conversation(state: State<'_, AppState>, id: String) -> Result<()> {
    state.with_store(|s| s.delete_conversation(&id))
}

#[tauri::command(async)]
pub fn assistant_clear_conversations(state: State<'_, AppState>) -> Result<usize> {
    state.with_store(|s| s.clear_conversations())
}
