use std::sync::Arc;

use tauri::{AppHandle, State};

use crate::error::AppResult;
use crate::infrastructure::ui_updater::{Outcome, UiInfo, UiUpdater};

#[tauri::command]
pub fn ui_ready(updates: State<'_, Arc<UiUpdater>>) -> bool {
    updates.ready()
}

#[tauri::command]
pub fn ui_info(app: AppHandle, updates: State<'_, Arc<UiUpdater>>) -> UiInfo {
    updates.info(&app)
}

#[tauri::command]
pub async fn ui_check(app: AppHandle, updates: State<'_, Arc<UiUpdater>>) -> AppResult<Outcome> {
    let me = updates.inner().clone();
    tauri::async_runtime::spawn_blocking(move || me.check(&app))
        .await
        .map_err(|e| crate::error::AppError::msg(e.to_string()))?
}

#[tauri::command]
pub fn ui_apply(app: AppHandle, updates: State<'_, Arc<UiUpdater>>) -> bool {
    updates.inner().apply(&app)
}
