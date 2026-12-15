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

pub(super) fn adopt(s: &super::AppState, hub: &Arc<PackageHub>, dir: &Path) -> AppResult<PathBuf> {
    if hub.is_work(dir) || !dir.join("officellm.json").is_file() {
        return Ok(dir.to_path_buf());
    }
    let m = s.projects.manifest(dir)?;
    if m.kind() == crate::domain::project::ASSISTANT_KIND {
        return Ok(dir.to_path_buf());
    }
    let parent = dir.parent().unwrap_or(Path::new(".")).to_path_buf();
    let dest = crate::application::projects::document_path(&parent, &m.name);
    let work = hub.pack(dir, &dest, &m.name)?;
    let _ = s.projects.rebase(&work, Some(dir));
    let _ = s.sessions.retarget(dir, &work);
    s.projects.remove_recent(&dir.to_string_lossy());
    let _ = s.projects.open(&work);
    crate::infrastructure::app_ui::trash_path(dir);
    Ok(work)
}

#[tauri::command]
pub async fn package_adopt(
    s: State<'_, super::AppState>,
    hub: Hub<'_>,
    path: String,
) -> AppResult<String> {
    let s = s.inner().clone();
    let hub = hub.inner().clone();
    super::off_ui(move || {
        adopt(&s, &hub, Path::new(&path)).map(|p| p.to_string_lossy().to_string())
    })
    .await
}

#[tauri::command]
pub fn package_pending(hub: Hub<'_>) -> Vec<String> {
    hub.take_pending()
        .into_iter()
        .map(|p: PathBuf| p.to_string_lossy().to_string())
        .collect()
}
