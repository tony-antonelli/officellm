use std::path::Path;

use tauri::{AppHandle, Emitter, State};

use super::AppState;
use crate::error::AppResult;
use crate::infrastructure::{reels, reels_audio, reels_runtime};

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
pub async fn reels_save_video(path: String, dest: String) -> AppResult<()> {
    super::off_ui(move || {
        let src = reels::mp4_path(Path::new(&path));
        std::fs::copy(&src, &dest).map_err(reels::err)?;
        Ok(())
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

#[tauri::command]
pub async fn reels_voice_tools(refresh: bool) -> AppResult<reels_audio::VoiceTools> {
    super::off_ui(move || Ok(reels_audio::voice_tools(refresh))).await
}

#[tauri::command]
pub async fn reels_voice_install(app: AppHandle) -> AppResult<reels_audio::VoiceTools> {
    super::off_ui(move || {
        reels_audio::install_voice(&|line| {
            let _ = app.emit(
                "reels-install-progress",
                serde_json::json!({ "id": "voice", "stage": line, "done": 0, "total": 0 }),
            );
        })
    })
    .await
}

#[tauri::command]
pub async fn reels_remix(
    app: AppHandle,
    s: State<'_, AppState>,
    path: String,
) -> AppResult<String> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        let out = reels::remix(dir, &m, &|p| {
            let _ = app.emit("reels-export-progress", p);
        })?;
        Ok(out.to_string_lossy().to_string())
    })
    .await
}

#[tauri::command]
pub async fn reels_preview_audio(
    s: State<'_, AppState>,
    path: String,
) -> AppResult<Option<String>> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        Ok(reels::preview_audio(dir, &m)?.map(|p| p.to_string_lossy().to_string()))
    })
    .await
}

#[tauri::command]
pub async fn reels_thumbs(s: State<'_, AppState>, path: String) -> AppResult<Vec<reels::Thumb>> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        reels::thumbs(dir, &m)
    })
    .await
}

#[tauri::command]
pub fn reels_cover(path: String) -> Option<String> {
    reels::cover(Path::new(&path))
}

#[tauri::command]
pub async fn reels_voice_sample(speaker: String, text: String) -> AppResult<String> {
    super::off_ui(move || {
        Ok(reels::voice_sample(&speaker, &text)?
            .to_string_lossy()
            .to_string())
    })
    .await
}

#[tauri::command]
pub async fn reels_styles() -> AppResult<Vec<reels::Style>> {
    super::off_ui(reels::styles).await
}

#[tauri::command]
pub async fn reels_apply_style(s: State<'_, AppState>, path: String, id: String) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        reels::apply_style(dir, &m, &id)
    })
    .await
}
