use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, State};

use super::{off_ui, AppState};
use crate::domain::plugin::{
    Contributions, InstalledPlugin, MarketPlugin, PluginScope, RunOutcome,
};
use crate::error::AppResult;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PluginProgress<'a> {
    name: &'a str,
    scope: PluginScope,
    done: u64,
    total: u64,
}

fn reporter<'a>(app: &'a AppHandle, name: &'a str, scope: PluginScope) -> impl Fn(u64, u64) + 'a {
    let last = AtomicU64::new(u64::MAX);
    move |done, total| {
        let step = (done * 100)
            .checked_div(total)
            .unwrap_or(done / (1024 * 1024));
        if last.swap(step, Ordering::Relaxed) == step && done != total {
            return;
        }
        let _ = app.emit(
            "plugin-progress",
            PluginProgress {
                name,
                scope,
                done,
                total,
            },
        );
    }
}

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
    app: AppHandle,
    s: State<'_, AppState>,
    id: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || {
        let dir = project(&path);
        ready(&s, scope, dir.as_deref())?;
        let p = s
            .plugins
            .install_with(&id, scope, dir.as_deref(), &reporter(&app, &id, scope))?;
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
    app: AppHandle,
    s: State<'_, AppState>,
    name: String,
    scope: PluginScope,
    path: Option<String>,
) -> AppResult<InstalledPlugin> {
    let s = s.inner().clone();
    off_ui(move || {
        s.plugins.repair_with(
            &name,
            scope,
            project(&path).as_deref(),
            &reporter(&app, &name, scope),
        )
    })
    .await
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
