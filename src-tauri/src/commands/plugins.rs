use std::path::{Path, PathBuf};
use tauri::State;

use super::{off_ui, AppState};
use crate::domain::plugin::{
    Contributions, InstalledPlugin, MarketPlugin, PluginScope, RunOutcome,
};
use crate::error::AppResult;

fn project(path: &Option<String>) -> Option<PathBuf> {
    path.as_ref().filter(|p| !p.is_empty()).map(PathBuf::from)
}

fn refresh(s: &AppState, scope: PluginScope, dir: Option<&Path>) {
    if let (PluginScope::Project, Some(d)) = (scope, dir) {
        let _ = s.projects.refresh(d);
    }
}

fn ready(s: &AppState, scope: PluginScope, dir: Option<&Path>) -> AppResult<()> {
    match (scope, dir) {
        (PluginScope::Project, Some(d)) => s.sync.ensure_ready(d),
        _ => Ok(()),
    }
}

#[tauri::command]
pub async fn plugins_list(
    s: State<'_, AppState>,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<Vec<InstalledPlugin>> {
    let s = s.inner().clone();
    off_ui(move || s.plugins.list(scope, project(&path).as_deref())).await
}

#[tauri::command]
pub async fn plugins_market(s: State<'_, AppState>, query: String) -> AppResult<Vec<MarketPlugin>> {
    let s = s.inner().clone();
    off_ui(move || s.plugins.market(&query)).await
}

#[tauri::command]
pub async fn plugins_contributions(
    s: State<'_, AppState>,
    path: Option<String>,
) -> AppResult<Contributions> {
    let s = s.inner().clone();
    off_ui(move || Ok(s.plugins.contributions(project(&path).as_deref()))).await
}

#[tauri::command]
pub async fn plugin_install(
    s: State<'_, AppState>,
    id: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || {
        let dir = project(&path);
        ready(&s, scope, dir.as_deref())?;
        let p = s.plugins.install(&id, scope, dir.as_deref())?;
        refresh(&s, scope, dir.as_deref());
        Ok(p)
    })
    .await
}

#[tauri::command]
pub async fn plugin_install_local(
    s: State<'_, AppState>,
    from: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || {
        let dir = project(&path);
        ready(&s, scope, dir.as_deref())?;
        let p = s
            .plugins
            .install_local(Path::new(&from), scope, dir.as_deref())?;
        refresh(&s, scope, dir.as_deref());
        Ok(p)
    })
    .await
}

#[tauri::command]
pub async fn plugin_repair(
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || s.plugins.repair(&name, scope, project(&path).as_deref())).await
}

#[tauri::command]
pub async fn plugin_remove(
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<()> {
    let s = s.inner().clone();
    off_ui(move || {
        let dir = project(&path);
        ready(&s, scope, dir.as_deref())?;
        s.plugins.remove(&name, scope, dir.as_deref())?;
        refresh(&s, scope, dir.as_deref());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn plugin_set_enabled(
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    path: Option<String>,
    enabled: bool,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || {
        s.plugins
            .set_enabled(&name, scope, project(&path).as_deref(), enabled)
    })
    .await
}

#[tauri::command]
pub async fn plugin_trust(
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || s.plugins.trust(&name, scope, project(&path).as_deref())).await
}

#[tauri::command]
pub async fn plugin_run(
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    command: String,
    path: Option<String>,
    file: Option<String>,
) -> AppResult<RunOutcome> {
    let s = s.inner().clone();
    off_ui(move || {
        s.plugins.run(
            &name,
            scope,
            &command,
            project(&path).as_deref(),
            file.as_deref(),
        )
    })
    .await
}
