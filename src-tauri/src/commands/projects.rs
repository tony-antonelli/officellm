use base64::Engine;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

use super::AppState;
use crate::application::projects::{NewProject, ProjectCommand};
use crate::domain::catalog::{DocType, FileStat, Recent, SourceFile, Template};
use crate::domain::project::{Conversation, Manifest};
use crate::error::AppResult;
use crate::infrastructure::system::default_projects_dir;

#[derive(Serialize)]
pub struct Created {
    path: String,
    manifest: Manifest,
}

#[tauri::command]
pub async fn list_recent(s: State<'_, AppState>) -> AppResult<Vec<Recent>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.list_recent())).await
}

#[tauri::command]
pub async fn remove_recent(s: State<'_, AppState>, path: String) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.projects.remove_recent(&path);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn list_doc_types(s: State<'_, AppState>) -> Vec<DocType> {
    s.projects.doc_types()
}

#[tauri::command]
pub fn list_templates(s: State<'_, AppState>) -> Vec<Template> {
    s.projects.list_templates()
}

#[tauri::command]
pub fn default_parent_dir() -> String {
    default_projects_dir().to_string_lossy().to_string()
}

#[tauri::command]
pub async fn create_project(
    s: State<'_, AppState>,
    name: String,
    parent: String,
    llm: String,
    template: String,
    kind: String,
    doc_type: Option<String>,
) -> AppResult<Created> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let (dir, manifest) = s.projects.create(NewProject {
            name,
            parent: PathBuf::from(parent),
            llm,
            template,
            kind,
            doc_type: doc_type.unwrap_or_default(),
        })?;
        Ok(Created {
            path: dir.to_string_lossy().to_string(),
            manifest,
        })
    })
    .await
}

#[tauri::command]
pub async fn open_project(s: State<'_, AppState>, path: String) -> AppResult<Manifest> {
    let s = s.inner().clone();
    super::off_ui(move || s.projects.open(Path::new(&path))).await
}

fn changes_shared(op: &ProjectCommand) -> bool {
    !matches!(
        op,
        ProjectCommand::SetLlm { .. }
            | ProjectCommand::AttachTruth { .. }
            | ProjectCommand::UpdateConversation { .. }
            | ProjectCommand::DeleteConversation { .. }
    )
}

#[tauri::command]
pub async fn project_op(
    s: State<'_, AppState>,
    path: String,
    op: ProjectCommand,
) -> AppResult<Manifest> {
    let s = s.inner().clone();
    super::off_ui(move || {
        if changes_shared(&op) {
            s.sync.ensure_ready(Path::new(&path))?;
        }
        let deleted = match &op {
            ProjectCommand::DeleteConversation { id } => Some(id.clone()),
            _ => None,
        };
        let m = s.projects.apply(Path::new(&path), op)?;
        if let Some(conv) = deleted {
            s.chats.forget(Path::new(&path), &conv);
        }
        Ok(m)
    })
    .await
}

#[tauri::command]
pub async fn create_conversation(
    s: State<'_, AppState>,
    path: String,
    llm: String,
    purpose: String,
) -> AppResult<Conversation> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.projects
            .create_conversation(Path::new(&path), llm, purpose)
    })
    .await
}

#[tauri::command]
pub async fn read_history(
    s: State<'_, AppState>,
    path: String,
    conv: String,
) -> AppResult<Vec<serde_json::Value>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.history(Path::new(&path), &conv))).await
}

#[tauri::command]
pub async fn read_pdf(s: State<'_, AppState>, path: String) -> AppResult<tauri::ipc::Response> {
    let s = s.inner().clone();
    super::off_ui(move || {
        Ok(tauri::ipc::Response::new(
            s.projects.pdf_bytes(Path::new(&path))?,
        ))
    })
    .await
}

#[tauri::command]
pub async fn read_tex_files(s: State<'_, AppState>, path: String) -> AppResult<Vec<SourceFile>> {
    let s = s.inner().clone();
    super::off_ui(move || s.projects.source_files(Path::new(&path))).await
}

#[tauri::command]
pub async fn read_source(s: State<'_, AppState>, path: String, file: String) -> AppResult<String> {
    let s = s.inner().clone();
    super::off_ui(move || s.projects.read_source(Path::new(&path), &file)).await
}

#[tauri::command]
pub async fn write_source(
    s: State<'_, AppState>,
    path: String,
    file: String,
    text: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.sync.ensure_ready(Path::new(&path))?;
        s.projects.write_source(Path::new(&path), &file, &text)
    })
    .await
}

#[tauri::command]
pub async fn save_attachment(
    s: State<'_, AppState>,
    path: String,
    name: String,
    base64: String,
) -> AppResult<String> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.sync.ensure_ready(Path::new(&path))?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(base64.trim())?;
        Ok(s.projects
            .save_attachment(Path::new(&path), &name, &bytes)?
            .to_string_lossy()
            .to_string())
    })
    .await
}

#[tauri::command]
pub async fn export_pdf(s: State<'_, AppState>, path: String, dest: String) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || s.projects.export_pdf(Path::new(&path), Path::new(&dest))).await
}

#[tauri::command]
pub async fn file_info(s: State<'_, AppState>, paths: Vec<String>) -> AppResult<Vec<FileStat>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.stat(&paths))).await
}

#[tauri::command]
pub async fn inspect_paths(
    s: State<'_, AppState>,
    path: String,
    inputs: Vec<String>,
) -> AppResult<Vec<FileStat>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.inspect_paths(Path::new(&path), &inputs))).await
}
