pub mod account;
pub mod agents;
pub mod build;
pub mod chat;
pub mod history;
pub mod memory;
pub mod packages;
pub mod plugins;
pub mod present;
pub mod projects;
pub mod reels;
pub mod remote_control;
pub mod runtimes;
pub mod settings;
pub mod skills;
pub mod sync;
pub mod updates;

use std::path::PathBuf;
use std::sync::Arc;

use crate::application::account::AccountService;
use crate::application::agents::{AgentService, SessionService};
use crate::application::builds::BuildService;
use crate::application::chat::ChatService;
use crate::application::history::HistoryService;
use crate::application::plugins::PluginService;
use crate::application::projects::ProjectService;
use crate::application::skills::SkillService;
use crate::application::sync::SyncService;
use crate::application::tools::AppTools;
use crate::infrastructure::mcp_http;

#[derive(Clone)]
pub struct AppState {
    pub projects: Arc<ProjectService>,
    pub builds: Arc<BuildService>,
    pub chats: Arc<ChatService>,
    pub history: Arc<HistoryService>,
    pub accounts: Arc<AccountService>,
    pub agents: Arc<AgentService>,
    pub sessions: Arc<SessionService>,
    pub skills: Arc<SkillService>,
    pub plugins: Arc<PluginService>,
    pub sync: Arc<SyncService>,
    pub tools: Arc<AppTools>,
    pub data_dir: PathBuf,
}

pub(crate) async fn off_ui<T: Send + 'static>(
    f: impl FnOnce() -> crate::error::AppResult<T> + Send + 'static,
) -> crate::error::AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| crate::error::AppError::msg(e.to_string()))?
}

impl AppState {
    pub fn ensure_tools(&self) -> Result<bool, String> {
        if self.chats.tools().is_some() {
            return Ok(false);
        }
        let server =
            mcp_http::start(self.tools.clone(), &self.data_dir).map_err(|e| e.to_string())?;
        self.chats.attach_tools(server);
        Ok(true)
    }
}

const PREVIEW_EXT: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"];

pub(crate) fn allow_dir(app: &tauri::AppHandle, dir: &std::path::Path) {
    use tauri::Manager;
    if dir.is_dir() {
        let _ = app.asset_protocol_scope().allow_directory(dir, true);
    }
}

pub(crate) fn allow_preview(app: &tauri::AppHandle, file: &std::path::Path) {
    use tauri::Manager;
    let image = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| PREVIEW_EXT.contains(&e.as_str()));
    if image && file.is_file() {
        let _ = app.asset_protocol_scope().allow_file(file);
    }
}
