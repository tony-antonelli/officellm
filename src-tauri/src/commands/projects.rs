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
pub fn list_recent(s: State<'_, AppState>) -> Vec<Recent> {
    s.projects.list_recent()
}

#[tauri::command]
pub fn remove_recent(s: State<'_, AppState>, path: String) {
    s.projects.remove_recent(&path)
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
pub fn create_project(
    s: State<'_, AppState>,
    name: String,
    parent: String,
    llm: String,
    template: String,
    kind: String,
    doc_type: Option<String>,
) -> AppResult<Created> {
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
}

#[tauri::command]
pub fn open_project(s: State<'_, AppState>, path: String) -> AppResult<Manifest> {
    s.projects.open(Path::new(&path))
}

#[tauri::command]
pub fn project_op(s: State<'_, AppState>, path: String, op: ProjectCommand) -> AppResult<Manifest> {
    let deleted = match &op {
        ProjectCommand::DeleteConversation { id } => Some(id.clone()),
        _ => None,
    };
    let m = s.projects.apply(Path::new(&path), op)?;
    if let Some(conv) = deleted {
        s.chats.forget(Path::new(&path), &conv);
    }
    Ok(m)
}

#[tauri::command]
pub fn create_conversation(
    s: State<'_, AppState>,
    path: String,
    llm: String,
    purpose: String,
) -> AppResult<Conversation> {
    s.projects
        .create_conversation(Path::new(&path), llm, purpose)
}

#[tauri::command]
pub fn read_history(s: State<'_, AppState>, path: String, conv: String) -> Vec<serde_json::Value> {
    s.projects.history(Path::new(&path), &conv)
}

#[tauri::command]
pub fn read_pdf(s: State<'_, AppState>, path: String) -> AppResult<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(
        s.projects.pdf_bytes(Path::new(&path))?,
    ))
}

#[tauri::command]
pub fn read_tex_files(s: State<'_, AppState>, path: String) -> AppResult<Vec<SourceFile>> {
    s.projects.source_files(Path::new(&path))
}

#[tauri::command]
pub fn read_source(s: State<'_, AppState>, path: String, file: String) -> AppResult<String> {
    s.projects.read_source(Path::new(&path), &file)
}

#[tauri::command]
pub fn write_source(
    s: State<'_, AppState>,
    path: String,
    file: String,
    text: String,
) -> AppResult<()> {
    s.projects.write_source(Path::new(&path), &file, &text)
}

#[tauri::command]
pub fn save_attachment(
    s: State<'_, AppState>,
    path: String,
    name: String,
    base64: String,
) -> AppResult<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64.trim())?;
    Ok(s.projects
        .save_attachment(Path::new(&path), &name, &bytes)?
        .to_string_lossy()
        .to_string())
}

#[tauri::command]
pub fn export_pdf(s: State<'_, AppState>, path: String, dest: String) -> AppResult<()> {
    s.projects.export_pdf(Path::new(&path), Path::new(&dest))
}

#[tauri::command]
pub fn file_info(s: State<'_, AppState>, paths: Vec<String>) -> Vec<FileStat> {
    s.projects.stat(&paths)
}

#[tauri::command]
pub fn inspect_paths(s: State<'_, AppState>, path: String, inputs: Vec<String>) -> Vec<FileStat> {
    s.projects.inspect_paths(Path::new(&path), &inputs)
}
