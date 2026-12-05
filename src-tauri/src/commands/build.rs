use tauri::State;

use super::AppState;
use crate::domain::build::BuildState;
use crate::error::AppResult;

#[tauri::command]
pub async fn watch_project(s: State<'_, AppState>, path: String) -> AppResult<BuildState> {
    let s = s.inner().clone();
    super::off_ui(move || s.builds.watch(&path)).await
}

#[tauri::command]
pub async fn unwatch_project(
    s: State<'_, AppState>,
    hub: State<'_, std::sync::Arc<crate::infrastructure::packages::PackageHub>>,
    path: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    let hub = hub.inner().clone();
    super::off_ui(move || {
        s.builds.unwatch(&path);
        hub.flush(std::path::Path::new(&path));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn build_now(s: State<'_, AppState>, path: String) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.builds
            .request(&path, &tr!("tạo lại PDF", "manual rebuild"));
        Ok(())
    })
    .await
}
