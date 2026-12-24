use base64::Engine;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State};

use super::AppState;
use crate::application::projects::{NewProject, ProjectCommand};
use crate::domain::catalog::{DocType, FileStat, Recent, SourceFile, Template, TemplatePreview};
use crate::domain::project::{Conversation, Manifest, Suggestion};
use crate::error::AppResult;
use crate::infrastructure::doc_export::{self, Format, Picture, Prepared};
use crate::infrastructure::docx_latex::{self, Converted};
use crate::infrastructure::runtimes;
use crate::infrastructure::system::default_projects_dir;

#[derive(Serialize)]
pub struct Created {
    path: String,
    manifest: Manifest,
}

#[tauri::command]
pub async fn list_recent(app: tauri::AppHandle, s: State<'_, AppState>) -> AppResult<Vec<Recent>> {
    let s = s.inner().clone();
    let list = super::off_ui(move || Ok(s.projects.list_recent())).await?;
    for r in list.iter().filter(|r| r.exists) {
        super::allow_dir(&app, Path::new(&r.path));
    }
    Ok(list)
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
pub async fn list_doc_types(s: State<'_, AppState>) -> AppResult<Vec<DocType>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.doc_types())).await
}

#[tauri::command]
pub async fn list_templates(s: State<'_, AppState>) -> AppResult<Vec<Template>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.list_templates())).await
}

#[tauri::command]
pub async fn template_preview(
    s: State<'_, AppState>,
    id: String,
) -> AppResult<Option<TemplatePreview>> {
    let s = s.inner().clone();
    super::off_ui(move || s.projects.template_preview(&id)).await
}

#[tauri::command]
pub fn default_parent_dir() -> String {
    default_projects_dir().to_string_lossy().to_string()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_project(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    name: String,
    parent: String,
    llm: String,
    template: String,
    kind: String,
    doc_type: Option<String>,
    description: Option<String>,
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
            description: description.unwrap_or_default(),
        })?;
        Ok(Created {
            path: dir.to_string_lossy().to_string(),
            manifest,
        })
    })
    .await
    .inspect(|c| super::allow_dir(&app, Path::new(&c.path)))
}

#[tauri::command]
pub async fn suggest_extensions(
    s: State<'_, AppState>,
    path: String,
    refresh: Option<bool>,
) -> AppResult<Vec<Suggestion>> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.chats
            .suggest_extensions(Path::new(&path), refresh.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn open_project(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    path: String,
) -> AppResult<Manifest> {
    let s = s.inner().clone();
    let dir = PathBuf::from(&path);
    let m = super::off_ui(move || s.projects.open(Path::new(&path))).await?;
    super::allow_dir(&app, &dir);
    Ok(m)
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
    learn: Option<bool>,
) -> AppResult<Conversation> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.projects
            .create_conversation(Path::new(&path), llm, purpose, learn.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn verify_citations(
    s: State<'_, AppState>,
    path: String,
    cites: Vec<crate::domain::cite::CiteRequest>,
) -> AppResult<Vec<crate::domain::cite::CiteCheck>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.projects.verify_citations(Path::new(&path), &cites))).await
}

#[tauri::command]
pub async fn learn_sources(
    s: State<'_, AppState>,
    path: String,
) -> AppResult<Vec<crate::domain::catalog::LearnSource>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.chats.learn_sources(Path::new(&path)))).await
}

#[tauri::command]
pub async fn study_list(
    s: State<'_, AppState>,
    path: String,
) -> AppResult<Vec<crate::domain::catalog::StudyItem>> {
    let s = s.inner().clone();
    super::off_ui(move || Ok(s.chats.study_list(Path::new(&path)))).await
}

#[tauri::command]
pub async fn study_create(
    s: State<'_, AppState>,
    path: String,
    tool: String,
    title: String,
    source: String,
    prompt: String,
    llm: String,
) -> AppResult<crate::domain::catalog::StudyItem> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.chats
            .study_create(crate::application::chat::StudyRequest {
                dir: PathBuf::from(path),
                tool,
                title,
                source,
                prompt,
                llm,
            })
    })
    .await
}

#[tauri::command]
pub async fn study_delete(s: State<'_, AppState>, path: String, id: String) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || s.chats.study_delete(Path::new(&path), &id)).await
}

#[tauri::command]
pub async fn learn_questions(s: State<'_, AppState>, path: String) -> AppResult<Vec<String>> {
    let s = s.inner().clone();
    super::off_ui(move || s.chats.learn_questions(Path::new(&path))).await
}

#[tauri::command]
pub async fn open_citation(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    path: String,
    cite: crate::domain::cite::CiteRequest,
) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let s = s.inner().clone();
    let file = super::off_ui(move || {
        Ok(s.projects
            .verify_citations(Path::new(&path), std::slice::from_ref(&cite))
            .into_iter()
            .next()
            .filter(|c| !c.file.is_empty())
            .map(|c| c.file))
    })
    .await?;
    let Some(file) = file else {
        return Err(crate::error::AppError::msg(tr!(
            "Không tìm thấy tệp được trích dẫn.",
            "The cited file was not found."
        )));
    };
    app.opener().open_path(file, None::<&str>).map_err(|e| {
        crate::error::AppError::msg(tr!(
            "Không mở được tệp: {}",
            "Could not open the file: {}",
            e
        ))
    })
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
    base: Option<String>,
) -> AppResult<crate::application::projects::SavedSource> {
    let s = s.inner().clone();
    super::off_ui(move || {
        s.sync.ensure_ready(Path::new(&path))?;
        s.projects
            .save_source(Path::new(&path), &file, &text, base.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn merge_source(
    file: String,
    base: String,
    mine: String,
    theirs: String,
) -> AppResult<String> {
    super::off_ui(move || {
        Ok(crate::domain::sync::merge_file(
            &file,
            &base,
            &mine,
            &theirs,
            crate::domain::sync::Overlap::Local,
        )
        .0)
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
pub async fn export_doc_source(
    s: State<'_, AppState>,
    path: String,
    dest: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        doc_export::source_zip(dir, m.main_file(), &m.name, Path::new(&dest))
    })
    .await
}

#[tauri::command]
pub async fn export_doc_prepare(
    app: AppHandle,
    s: State<'_, AppState>,
    path: String,
) -> AppResult<Prepared> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        if runtimes::managed("pandoc").is_none()
            || runtimes::installed_version("pandoc").as_deref() != Some(runtimes::PANDOC_VERSION)
        {
            runtimes::install("pandoc", &|p| {
                let _ = app.emit("runtime-progress", p);
            })?;
        }
        doc_export::prepare(dir, m.main_file())
    })
    .await
}

#[tauri::command]
pub async fn export_doc_finish(
    id: String,
    format: Format,
    pictures: Vec<Picture>,
    dest: String,
) -> AppResult<Vec<String>> {
    super::off_ui(move || doc_export::finish(&id, format, &pictures, Path::new(&dest))).await
}

#[tauri::command]
pub async fn slide_assets(
    app: tauri::AppHandle,
    path: String,
    files: Vec<String>,
) -> AppResult<std::collections::HashMap<String, String>> {
    super::off_ui(move || {
        let dir = Path::new(&path);
        super::allow_dir(&app, dir);
        Ok(crate::infrastructure::slides::asset_stamps(dir, &files))
    })
    .await
}

#[tauri::command]
pub async fn export_slides_pdf(
    s: State<'_, AppState>,
    path: String,
    dest: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        crate::infrastructure::slides::export_pdf(dir, &m, Path::new(&dest))
    })
    .await
}

#[tauri::command]
pub async fn export_sheets_xlsx(
    s: State<'_, AppState>,
    path: String,
    dest: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        let m = s.projects.manifest(dir)?;
        crate::infrastructure::sheets::export_xlsx(dir, &m, Path::new(&dest))
    })
    .await
}

#[tauri::command]
pub async fn import_sheets(
    s: State<'_, AppState>,
    path: String,
    src: String,
) -> AppResult<Vec<String>> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        s.sync.ensure_ready(dir)?;
        let m = s.projects.manifest(dir)?;
        crate::infrastructure::sheets::import(dir, &m, Path::new(&src))
    })
    .await
}

#[tauri::command]
pub async fn rename_sheet(
    s: State<'_, AppState>,
    path: String,
    index: usize,
    name: String,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        s.sync.ensure_ready(dir)?;
        let m = s.projects.manifest(dir)?;
        crate::infrastructure::sheets_rename::rename_sheet(dir, &m, index, &name)
    })
    .await
}

#[tauri::command]
pub async fn sort_sheet_rows(
    s: State<'_, AppState>,
    path: String,
    sheet: usize,
    col: usize,
    descending: bool,
    header_rows: usize,
) -> AppResult<()> {
    let s = s.inner().clone();
    super::off_ui(move || {
        let dir = Path::new(&path);
        s.sync.ensure_ready(dir)?;
        let m = s.projects.manifest(dir)?;
        crate::infrastructure::sheets_sort::sort_rows(dir, &m, sheet, col, descending, header_rows)
    })
    .await
}

#[tauri::command]
pub async fn save_export(dest: String, data: String) -> AppResult<()> {
    let dest = PathBuf::from(dest);
    let ok = dest.is_absolute()
        && dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pptx"));
    if !ok {
        return Err(crate::error::AppError::msg(tr!(
            "Đường dẫn xuất không hợp lệ.",
            "The export path is not valid."
        )));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.as_bytes())
        .map_err(|e| crate::error::AppError::msg(e.to_string()))?;
    super::off_ui(move || {
        std::fs::write(&dest, bytes).map_err(|e| {
            crate::error::AppError::msg(tr!(
                "Không ghi được tệp: {}",
                "Could not write the file: {}",
                e
            ))
        })
    })
    .await
}

#[tauri::command]
pub async fn file_info(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    paths: Vec<String>,
) -> AppResult<Vec<FileStat>> {
    let s = s.inner().clone();
    let list = super::off_ui(move || Ok(s.projects.stat(&paths))).await?;
    for f in list.iter().filter(|f| !f.is_dir) {
        super::allow_preview(&app, Path::new(&f.path));
    }
    Ok(list)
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordImport {
    file: String,
    #[serde(flatten)]
    info: Converted,
}

#[tauri::command]
pub async fn import_word(path: String, docx: String) -> AppResult<WordImport> {
    super::off_ui(move || {
        let dir = PathBuf::from(&path);
        let src = PathBuf::from(&docx);
        let mut info = docx_latex::convert(&src, &dir, "figures/word", "chapter")?;
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let file = "imported/word.tex".to_string();
        let out = dir.join(&file);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let head = format!(
            "% Bản chuyển tự động từ {name}: {} tiêu đề, {} bảng, {} công thức, {} ảnh, {} chỗ cần kiểm tra.\n\n",
            info.headings,
            info.tables,
            info.equations,
            info.images.len(),
            info.checks
        );
        info.tex = format!("{head}{}", info.tex);
        std::fs::write(&out, &info.tex)?;
        info.tex.clear();
        Ok(WordImport { file, info })
    })
    .await
}
