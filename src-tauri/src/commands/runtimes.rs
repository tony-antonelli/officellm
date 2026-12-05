use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};
use crate::infrastructure::{llm, runtimes};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub id: String,
    pub path: Option<String>,
    pub managed: bool,
    pub can_install: bool,
    pub logged_in: Option<bool>,
}

fn can_install(id: &str) -> bool {
    matches!(id, "codex" | "claude" | "copilot")
}

fn supported(id: &str) -> AppResult<()> {
    if can_install(id) {
        Ok(())
    } else {
        Err(AppError::msg(tr!(
            "Chưa hỗ trợ kết nối tự động cho {}.",
            "Automatic connection is not supported for {} yet.",
            id
        )))
    }
}

fn status(id: &str) -> RuntimeStatus {
    llm::forget(id);
    let path = llm::locate(id);
    let managed = path.is_some() && path == runtimes::managed(id);
    let logged_in = path.as_deref().map(|p| runtimes::logged_in(id, p));
    RuntimeStatus {
        id: id.into(),
        path: path.map(|p| p.display().to_string()),
        managed,
        can_install: can_install(id),
        logged_in,
    }
}

#[tauri::command]
pub async fn runtime_status(id: String) -> AppResult<RuntimeStatus> {
    super::off_ui(move || Ok(status(&id))).await
}

#[tauri::command]
pub async fn runtime_install(app: AppHandle, id: String) -> AppResult<RuntimeStatus> {
    supported(&id)?;
    super::off_ui(move || {
        runtimes::install(&id, &|p| {
            let _ = app.emit("runtime-progress", p);
        })?;
        Ok(status(&id))
    })
    .await
}

#[tauri::command]
pub async fn runtime_login(app: AppHandle, id: String) -> AppResult<RuntimeStatus> {
    supported(&id)?;
    super::off_ui(move || {
        llm::forget(&id);
        let bin = llm::locate(&id).ok_or_else(|| {
            AppError::msg(tr!(
                "Chưa có {} trên máy.",
                "{} is not on this computer.",
                id
            ))
        })?;
        runtimes::login(&id, &bin, &|url| {
            let _ = app.opener().open_url(url, None::<&str>);
        })?;
        Ok(status(&id))
    })
    .await
}
