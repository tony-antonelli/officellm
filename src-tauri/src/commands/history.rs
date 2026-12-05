use std::path::Path;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::AppState;
use crate::application::history::Checkpoint;
use crate::domain::history::{ChangedFile, FileDiff, Origin, VersionSummary};
use crate::error::{AppError, AppResult};
use crate::shared::safe_name;

fn ensure_idle(s: &AppState, path: &str) -> AppResult<()> {
    if s.chats.running_in(Path::new(path)) {
        return Err(tr!(
            "AI đang sửa dự án này. Hãy chờ xong hoặc bấm Dừng rồi quay về bản cũ.",
            "The AI is editing this project. Wait for it to finish or press Stop, then restore."
        )
        .into());
    }
    Ok(())
}

#[tauri::command]
pub async fn history_list(s: State<'_, AppState>, path: String) -> AppResult<Vec<VersionSummary>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.history.list(Path::new(&path)))).await
}

#[tauri::command]
pub async fn history_files(
    s: State<'_, AppState>,
    path: String,
    id: String,
    against_current: bool,
) -> AppResult<Vec<ChangedFile>> {
    let s = s.inner().clone();
    super::off_ui(move || s.history.files(Path::new(&path), &id, against_current)).await
}

#[tauri::command]
pub async fn history_diff(
    s: State<'_, AppState>,
    path: String,
    id: String,
    file: String,
    against_current: bool,
) -> AppResult<FileDiff> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.history
            .diff(Path::new(&path), &id, &file, against_current)
    })
    .await
}

#[tauri::command]
pub async fn history_checkpoint(
    s: State<'_, AppState>,
    path: String,
    label: String,
) -> AppResult<Option<VersionSummary>> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.history.checkpoint(
            Path::new(&path),
            Checkpoint {
                origin: Origin::Manual,
                label: &label,
                conv: None,
                author: None,
            },
        )
    })
    .await
}

#[tauri::command]
pub async fn history_restore(
    s: State<'_, AppState>,
    path: String,
    id: String,
    file: Option<String>,
) -> AppResult<VersionSummary> {
    let s = s.inner().clone();
    super::off_ui(move || {
        ensure_idle(&s, &path)?;
        let dir = Path::new(&path);
        let v = match file {
            Some(f) => s.history.restore_file(dir, &id, &f)?,
            None => s.history.restore(dir, &id)?,
        };
        s.builds
            .request(&path, &tr!("quay về phiên bản cũ", "version restored"));
        Ok(v)
    })
    .await
}

#[tauri::command]
pub async fn history_open_pdf(
    app: AppHandle,
    s: State<'_, AppState>,
    path: String,
    id: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let bytes = s.history.pdf(dir, &id)?;
        let name = dir
            .file_name()
            .map(|n| safe_name(&n.to_string_lossy()))
            .unwrap_or_else(|| "du-an".into());
        let stamp: String = id.chars().take(13).collect();
        let out = std::env::temp_dir().join(format!("{name}-{stamp}.pdf"));
        std::fs::write(&out, bytes)?;
        app.opener()
            .open_path(out.to_string_lossy(), None::<&str>)
            .map_err(|e| {
                AppError::msg(tr!(
                    "Không mở được PDF: {}",
                    "Could not open the PDF: {}",
                    e
                ))
            })
    })
    .await
}
