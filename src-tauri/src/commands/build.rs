use tauri::State;

use super::AppState;
use crate::domain::build::BuildState;
use crate::error::AppResult;

#[tauri::command]
pub fn watch_project(s: State<'_, AppState>, path: String) -> AppResult<BuildState> {
    s.builds.watch(&path)
}

#[tauri::command]
pub fn unwatch_project(
    s: State<'_, AppState>,
    hub: State<'_, std::sync::Arc<crate::infrastructure::packages::PackageHub>>,
    path: String,
) {
    s.builds.unwatch(&path);
    hub.flush(std::path::Path::new(&path));
}

#[tauri::command]
pub fn build_now(s: State<'_, AppState>, path: String) {
    s.builds
        .request(&path, &tr!("tạo lại PDF", "manual rebuild"))
}
