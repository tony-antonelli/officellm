use std::path::Path;

use tauri::{AppHandle, Emitter, State};

use super::AppState;
use crate::error::AppResult;
use crate::infrastructure::{reels, reels_runtime};

#[tauri::command]
pub async fn reels_tools() -> AppResult<reels_runtime::Tools> {
    super::off_ui(|| Ok(reels_runtime::locate())).await
}

#[tauri::command]
pub async fn reels_install(app: AppHandle) -> AppResult<reels_runtime::Tools> {
    super::off_ui(move || {
        reels_runtime::install(&|p| {
            let _ = app.emit("reels-install-progress", p);
        })
    })
    .await
}

#[tauri::command]
pub async fn reels_bundle(s: State<'_, AppState>, path: String) -> AppResult<String> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        let (html, _, _) = reels::bundle(dir, &m).map_err(crate::error::AppError::msg)?;
        Ok(html)
    })
    .await
}

#[tauri::command]
pub async fn reels_video(path: String) -> AppResult<Option<String>> {
    super::off_ui(move || {
        let p = reels::mp4_path(Path::new(&path));
        Ok(p.is_file().then(|| p.to_string_lossy().to_string()))
    })
    .await
}

#[tauri::command]
pub async fn reels_export(
    app: AppHandle,
    s: State<'_, AppState>,
    path: String,
) -> AppResult<String> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        let out = reels::export(dir, &m, &|p| {
            let _ = app.emit("reels-export-progress", p);
        })?;
        Ok(out.to_string_lossy().to_string())
    })
    .await
}
