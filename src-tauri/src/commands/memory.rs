use crate::error::AppResult;
use crate::infrastructure::memory::{self, Usage};

#[tauri::command]
pub async fn memory_usage(app: tauri::AppHandle) -> AppResult<Option<Usage>> {
    super::off_ui(move || Ok(memory::usage(&app))).await
}

#[tauri::command]
pub async fn memory_collect(app: tauri::AppHandle) -> AppResult<()> {
    super::off_ui(move || {
        memory::collect(&app);
        Ok(())
    })
    .await
}
