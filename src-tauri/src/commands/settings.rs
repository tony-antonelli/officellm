use std::path::Path;
use tauri::{AppHandle, State};

use super::AppState;
use crate::application::setup::{prepare, SetupEnv, SetupItem, SetupPaths};
use crate::domain::catalog::LlmInfo;
use crate::domain::project::Manifest;
use crate::infrastructure::system::{default_projects_dir, which};

use crate::error::{AppError, AppResult};
use crate::infrastructure::menu;

#[tauri::command]
pub fn set_language(app: AppHandle, lang: String) -> AppResult<()> {
    crate::shared::set_language(&lang);
    let m = menu::build(&app).map_err(|e| AppError::msg(e.to_string()))?;
    app.set_menu(m).map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}

struct LocalEnv<'a>(&'a AppState);

impl SetupEnv for LocalEnv<'_> {
    fn llms(&self) -> Vec<LlmInfo> {
        self.0.chats.detect()
    }
    fn has_bin(&self, bin: &str) -> bool {
        which(bin).is_some()
    }
    fn ensure_dir(&self, dir: &Path) -> std::io::Result<bool> {
        if dir.is_dir() {
            return Ok(false);
        }
        std::fs::create_dir_all(dir)?;
        Ok(true)
    }
    fn ensure_tools(&self) -> Result<bool, String> {
        self.0.ensure_tools()
    }
}

#[derive(serde::Serialize)]
pub struct Assistant {
    path: String,
    manifest: Manifest,
}

#[tauri::command]
pub async fn assistant_dir(s: State<'_, AppState>, llm: String) -> AppResult<Assistant> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = s.data_dir.join("assistant");
        let manifest = s.projects.ensure_assistant(&dir, &llm)?;
        Ok(Assistant {
            path: dir.to_string_lossy().to_string(),
            manifest,
        })
    })
    .await
}

#[tauri::command]
pub async fn setup_prepare(s: State<'_, AppState>, llm: String) -> AppResult<Vec<SetupItem>> {
    let state: &AppState = &s;
    let paths = SetupPaths {
        projects: default_projects_dir(),
        skills: state.skills.global_dir(),
    };
    Ok(prepare(&LocalEnv(state), &llm, &paths))
}

#[tauri::command]
pub fn dev_errors() -> Vec<crate::diagnostics::ErrorEntry> {
    crate::diagnostics::list()
}

#[tauri::command]
pub fn dev_clear_errors() {
    crate::diagnostics::clear();
}

#[tauri::command]
pub fn dev_report_error(source: String, message: String, detail: Option<String>) {
    crate::diagnostics::record(&source, &message, detail.as_deref().unwrap_or_default());
}

#[tauri::command]
pub fn dev_error_file() -> Option<String> {
    crate::diagnostics::file().map(|p| p.to_string_lossy().to_string())
}
