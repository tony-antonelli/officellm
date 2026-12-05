use std::path::{Path, PathBuf};
use tauri::State;

use super::AppState;
use crate::domain::skill::{InstalledSkill, MarketSkill, SkillScope};
use crate::error::AppResult;

fn project(path: &Option<String>) -> Option<PathBuf> {
    path.as_ref().filter(|p| !p.is_empty()).map(PathBuf::from)
}

fn refresh(s: &State<'_, AppState>, scope: SkillScope, dir: Option<&Path>) {
    if let (SkillScope::Project, Some(d)) = (scope, dir) {
        let _ = s.projects.refresh(d);
    }
}

fn ready(s: &State<'_, AppState>, scope: SkillScope, dir: Option<&Path>) -> AppResult<()> {
    match (scope, dir) {
        (SkillScope::Project, Some(d)) => s.sync.ensure_ready(d),
        _ => Ok(()),
    }
}

#[tauri::command]
pub async fn skills_list(
    s: State<'_, AppState>,
    scope: SkillScope,
    path: Option<String>,
) -> AppResult<Vec<InstalledSkill>> {
    let s = s.inner().clone();
    super::off_ui(move || s.skills.list(scope, project(&path).as_deref())).await
}

#[tauri::command]
pub async fn skills_market(s: State<'_, AppState>, query: String) -> AppResult<Vec<MarketSkill>> {
    let svc = s.skills.clone();
    tauri::async_runtime::spawn_blocking(move || svc.market(&query))
        .await
        .map_err(|e| crate::error::AppError::msg(e.to_string()))?
}

#[tauri::command]
pub async fn skill_install(
    s: State<'_, AppState>,
    id: String,
    scope: SkillScope,
    path: Option<String>,
) -> AppResult<InstalledSkill> {
    let svc = s.skills.clone();
    let dir = project(&path);
    ready(&s, scope, dir.as_deref())?;
    let d = dir.clone();
    let installed =
        tauri::async_runtime::spawn_blocking(move || svc.install(&id, scope, d.as_deref()))
            .await
            .map_err(|e| crate::error::AppError::msg(e.to_string()))??;
    refresh(&s, scope, dir.as_deref());
    Ok(installed)
}

#[tauri::command]
pub async fn skill_import(
    s: State<'_, AppState>,
    from: String,
    scope: SkillScope,
    path: Option<String>,
) -> AppResult<Vec<InstalledSkill>> {
    let svc = s.skills.clone();
    let dir = project(&path);
    ready(&s, scope, dir.as_deref())?;
    let d = dir.clone();
    let added = tauri::async_runtime::spawn_blocking(move || {
        svc.import(Path::new(&from), scope, d.as_deref())
    })
    .await
    .map_err(|e| crate::error::AppError::msg(e.to_string()))??;
    refresh(&s, scope, dir.as_deref());
    Ok(added)
}

#[tauri::command]
pub fn skill_remove(
    s: State<'_, AppState>,
    name: String,
    scope: SkillScope,
    path: Option<String>,
) -> AppResult<()> {
    let dir = project(&path);
    ready(&s, scope, dir.as_deref())?;
    s.skills.remove(&name, scope, dir.as_deref())?;
    refresh(&s, scope, dir.as_deref());
    Ok(())
}
