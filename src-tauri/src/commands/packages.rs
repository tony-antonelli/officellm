use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::infrastructure::packages::{Opened, PackageHub};

type Hub<'a> = State<'a, Arc<PackageHub>>;

fn png(data: Option<String>) -> Option<Vec<u8>> {
    data.and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())
}

#[tauri::command]
pub async fn package_open(hub: Hub<'_>, path: String, force: bool) -> AppResult<Opened> {
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || hub.open(Path::new(&path), force))
        .await
        .map_err(|e| AppError::msg(e.to_string()))?
}

#[tauri::command]
pub async fn package_export(
    s: State<'_, super::AppState>,
    hub: Hub<'_>,
    path: String,
    dest: String,
    thumbnail: Option<String>,
) -> AppResult<()> {
    let name = s
        .projects
        .open(Path::new(&path))
        .map(|m| m.name)
        .unwrap_or_default();
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        hub.export(
            Path::new(&path),
            Path::new(&dest),
            &name,
            png(thumbnail).as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::msg(e.to_string()))?
}

#[tauri::command]
pub fn package_preview(hub: Hub<'_>, path: String, thumbnail: String) -> AppResult<()> {
    match png(Some(thumbnail)) {
        Some(bytes) => hub.set_preview(Path::new(&path), &bytes),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn package_source(hub: Hub<'_>, path: String) -> AppResult<Option<String>> {
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        hub.attach(Path::new(&path))
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| AppError::msg(e.to_string()))
}

#[tauri::command]
pub fn package_pending(hub: Hub<'_>) -> Vec<String> {
    hub.take_pending()
        .into_iter()
        .map(|p: PathBuf| p.to_string_lossy().to_string())
        .collect()
}
