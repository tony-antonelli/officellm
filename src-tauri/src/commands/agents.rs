use std::path::Path;
use tauri::State;

use super::AppState;
use crate::application::agents::AgentDraft;
use crate::domain::agent::{Agent, AgentSession};
use crate::error::AppResult;

#[tauri::command]
pub fn agents_list(s: State<'_, AppState>) -> AppResult<Vec<Agent>> {
    s.agents.list()
}

#[tauri::command]
pub fn agent_save(s: State<'_, AppState>, draft: AgentDraft) -> AppResult<Agent> {
    s.agents.save(draft)
}

#[tauri::command]
pub fn agent_reset(s: State<'_, AppState>, id: String) -> AppResult<Agent> {
    s.agents.reset(&id)
}

#[tauri::command]
pub fn agent_delete(s: State<'_, AppState>, id: String) -> AppResult<()> {
    s.agents.delete(&id)
}

#[tauri::command]
pub fn agent_sessions(s: State<'_, AppState>, path: String) -> AppResult<Vec<AgentSession>> {
    s.sessions.list(Path::new(&path))
}

#[tauri::command]
pub fn conversation_set_agent(
    s: State<'_, AppState>,
    path: String,
    conv: String,
    agent: String,
) -> AppResult<AgentSession> {
    let a = s.agents.resolve(&agent)?;
    s.sessions.assign(Path::new(&path), &conv, &a.id)
}

#[tauri::command]
pub fn conversation_session(
    s: State<'_, AppState>,
    path: String,
    conv: String,
) -> AppResult<Option<AgentSession>> {
    s.sessions.find(Path::new(&path), &conv)
}
