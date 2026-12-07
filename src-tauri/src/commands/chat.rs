use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::State;

use super::AppState;
use crate::application::chat::SendTurn;
use crate::domain::catalog::{LlmInfo, RuntimeChoices, TurnOptions};
use crate::domain::chat::FileRef;
use crate::error::AppResult;

#[tauri::command]
pub async fn detect_llms(s: State<'_, AppState>) -> AppResult<Vec<LlmInfo>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.chats.detect())).await
}

#[tauri::command]
pub async fn detect_llm(s: State<'_, AppState>, id: String) -> AppResult<LlmInfo> {
    let s = s.inner().clone();
    super::off_ui(move || s.chats.detect_one(&id)).await
}

#[tauri::command]
pub async fn chat_send(
    s: State<'_, AppState>,
    path: String,
    conv: String,
    prompt: String,
    files: Vec<FileRef>,
    display: Value,
    options: Option<TurnOptions>,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.sync.ensure_ready(Path::new(&path))?;
        s.chats.send(SendTurn {
            dir: PathBuf::from(path),
            conv,
            prompt,
            files,
            display,
            options: options.unwrap_or_default(),
        })
    })
    .await
}

#[tauri::command]
pub async fn llm_choices(s: State<'_, AppState>, llm: String) -> AppResult<RuntimeChoices> {
    let s = s.inner().clone();
    super::off_ui(move || s.chats.choices(&llm)).await
}

#[tauri::command]
pub fn chat_permission(
    s: State<'_, AppState>,
    conv: String,
    id: String,
    behavior: String,
    always: bool,
) -> AppResult<()> {
    s.chats
        .answer_permission(&conv, &id, behavior == "allow", always)
}

#[tauri::command]
pub fn chat_stop(s: State<'_, AppState>, conv: String) {
    s.chats.stop(&conv)
}

#[tauri::command]
pub fn chat_running(s: State<'_, AppState>) -> Vec<String> {
    s.chats.running()
}
