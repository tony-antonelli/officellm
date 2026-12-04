// Dự án trên đĩa: thư mục chứa nguồn bài viết, officellm.json (mô tả dự án, nguồn tin cậy, tài nguyên,
// danh sách hội thoại) và .officellm/ (lịch sử hội thoại, ảnh đính kèm).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

use crate::util::{copy_dir, err, new_id, now_ms, safe_dir_name};

pub const MANIFEST: &str = "officellm.json";
static IO: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Truth {
    pub id: String,
    pub path: String,
    pub kind: String, // file | folder
    pub description: String,
    pub added: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Resource {
    pub id: String,
    pub kind: String, // image | link | file
    pub path: String, // tương đối với thư mục dự án (ảnh, tệp đã chép vào resources/)
    pub url: String,
    pub title: String,
    pub description: String,
    pub added: u64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub purpose: String,
    pub llm: String,
    pub session_id: String,
    pub created: u64,
    pub updated: u64,
    pub pinned: bool,
    pub archived: bool,
    pub last: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub kind: String, // docs (slides sau)
    pub llm: String,
    pub template: String,
    pub main: String,
    pub created: u64,
    pub truth: Vec<Truth>,
    pub resources: Vec<Resource>,
    pub conversations: Vec<Conversation>,
}

pub fn load(dir: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(dir.join(MANIFEST)).map_err(|e| format!("Không đọc được {MANIFEST}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{MANIFEST} hỏng: {e}"))
}

fn save(dir: &Path, m: &Manifest) -> Result<(), String> {
    let tmp = dir.join(format!("{MANIFEST}.tmp"));
    fs::write(&tmp, serde_json::to_string_pretty(m).map_err(err)?).map_err(err)?;
    fs::rename(&tmp, dir.join(MANIFEST)).map_err(err)?;
    write_agents_md(dir, m);
    Ok(())
}

/// Sửa manifest có khoá, tránh hai luồng (giao diện và tiến trình chat) ghi đè nhau.
pub fn update<F: FnOnce(&mut Manifest) -> Result<(), String>>(dir: &Path, f: F) -> Result<Manifest, String> {
    let _g = IO.lock().unwrap();
    let mut m = load(dir)?;
    f(&mut m)?;
    save(dir, &m)?;
    Ok(m)
}

// ------------------------------------------------------------------ AGENTS.md
/// Hướng dẫn cho mọi LLM (Codex đọc AGENTS.md, Claude đọc CLAUDE.md trỏ về đây). Sinh lại mỗi khi
/// nguồn tin cậy hay tài nguyên đổi, nên hội thoại cũ cũng thấy danh sách mới.
fn write_agents_md(dir: &Path, m: &Manifest) {
    let mut s = String::new();
    s.push_str(&format!("# {}\n\n", m.name));
    s.push_str("Tệp này do OfficeLLM sinh tự động, sửa trong ứng dụng thay vì sửa tay.\n\n");
    s.push_str("## Công việc\n\n");
    s.push_str(&format!(
        "Viết một bài báo cáo bằng LaTeX. Tệp chính là `{}`; OfficeLLM tự biên dịch bằng Tectonic mỗi khi một tệp nguồn được lưu và hiện PDF bên cạnh khung chat, nên không cần tự biên dịch trừ khi muốn đọc log lỗi (`build/main.log`).\n\n",
        if m.main.is_empty() { "main.tex" } else { &m.main }
    ));
    s.push_str("Người dùng có thể đính kèm đoạn bôi đen hoặc vùng khoanh trên PDF, kèm số trang, mục, tệp và dòng nguồn ước đoán. Hãy tìm đúng chỗ trong nguồn .tex rồi sửa ở đó.\n\n");
    s.push_str("## Nguồn tin cậy\n\n");
    if m.truth.is_empty() {
        s.push_str("Chưa gắn nguồn nào.\n\n");
    } else {
        s.push_str("Đây là sự thật của bài viết. Đọc nguồn liên quan trước khi viết hay sửa nội dung mô tả chúng; nếu chữ trong bài, trí nhớ hay lịch sử hội thoại lệch với nguồn thì theo nguồn và nói rõ chỗ lệch. Không bịa số liệu không có trong nguồn.\n\n");
        for t in &m.truth {
            s.push_str(&format!("- `{}` ({}){}\n", t.path, if t.kind == "folder" { "thư mục" } else { "tệp" }, if t.description.is_empty() { String::new() } else { format!(": {}", t.description) }));
        }
        s.push('\n');
    }
    s.push_str("## Tài nguyên dùng trong bài\n\n");
    if m.resources.is_empty() {
        s.push_str("Chưa có.\n\n");
    } else {
        for r in &m.resources {
            let loc = if r.kind == "link" { r.url.clone() } else { format!("`{}`", r.path) };
            s.push_str(&format!("- [{}] {} — {}{}\n", r.kind, if r.title.is_empty() { "(không tên)" } else { &r.title }, loc, if r.description.is_empty() { String::new() } else { format!(": {}", r.description) }));
        }
        s.push_str("\nẢnh nằm trong `resources/`; chèn bằng `\\includegraphics{resources/...}`.\n\n");
    }
    s.push_str("## Skill viết bài\n\n");
    let skills_dir = dir.join(".claude").join("skills");
    let mut names: Vec<String> = fs::read_dir(&skills_dir).map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().join("SKILL.md").is_file()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    names.sort();
    if names.is_empty() {
        s.push_str("Không có.\n\n");
    } else {
        s.push_str("Các skill nằm ở `.claude/skills/<tên>/SKILL.md`. Khi việc đang làm khớp mô tả của một skill, đọc SKILL.md của nó và làm theo.\n\n");
        for n in names {
            s.push_str(&format!("- `{n}`\n"));
        }
        s.push('\n');
    }
    s.push_str("## Cách trả lời\n\nTrả lời bằng ngôn ngữ người dùng đang dùng, ngắn gọn. Không thêm dòng ghi công AI vào bài viết.\n");
    let _ = fs::write(dir.join("AGENTS.md"), s);
    let claude_md = dir.join("CLAUDE.md");
    if !claude_md.exists() {
        let _ = fs::write(claude_md, "@AGENTS.md\n");
    }
}

// ------------------------------------------------------------------ gần đây
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Recent {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub llm: String,
    pub opened: u64,
    pub exists: bool,
    pub has_pdf: bool,
}

fn recent_file(app: &AppHandle) -> PathBuf {
    let d = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir());
    let _ = fs::create_dir_all(&d);
    d.join("recent.json")
}

fn read_recent(app: &AppHandle) -> Vec<Recent> {
    fs::read_to_string(recent_file(app)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn touch_recent(app: &AppHandle, dir: &Path, m: &Manifest) {
    let mut list = read_recent(app);
    let p = dir.to_string_lossy().to_string();
    list.retain(|r| r.path != p);
    list.insert(0, Recent { path: p, name: m.name.clone(), kind: m.kind.clone(), llm: m.llm.clone(), opened: now_ms(), exists: true, has_pdf: false });
    list.truncate(50);
    let _ = fs::write(recent_file(app), serde_json::to_string_pretty(&list).unwrap_or_default());
}

#[tauri::command]
pub fn list_recent(app: AppHandle) -> Vec<Recent> {
    read_recent(&app)
        .into_iter()
        .map(|mut r| {
            let d = Path::new(&r.path);
            r.exists = d.join(MANIFEST).is_file();
            r.has_pdf = d.join("build").join("main.pdf").is_file();
            r
        })
        .collect()
}

#[tauri::command]
pub fn remove_recent(app: AppHandle, path: String) {
    let mut list = read_recent(&app);
    list.retain(|r| r.path != path);
    let _ = fs::write(recent_file(&app), serde_json::to_string_pretty(&list).unwrap_or_default());
}

// ------------------------------------------------------------------ mẫu, tạo, mở
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub main: String,
}

fn res_dir(app: &AppHandle, sub: &str) -> PathBuf {
    // Bản đóng gói: thư mục tài nguyên của app. Lúc dev: ../resources trong mã nguồn.
    if let Ok(d) = app.path().resource_dir() {
        let p = d.join(sub);
        if p.is_dir() {
            return p;
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("resources").join(sub)
}

#[tauri::command]
pub fn list_templates(app: AppHandle) -> Vec<Template> {
    let mut out = vec![];
    if let Ok(rd) = fs::read_dir(res_dir(&app, "templates")) {
        for e in rd.flatten() {
            if let Ok(t) = fs::read_to_string(e.path().join("template.json")) {
                if let Ok(mut tpl) = serde_json::from_str::<Template>(&t) {
                    tpl.id = e.file_name().to_string_lossy().to_string();
                    out.push(tpl);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[tauri::command]
pub fn default_parent_dir() -> String {
    dirs::document_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default()).join("OfficeLLM").to_string_lossy().to_string()
}

#[tauri::command]
pub fn create_project(app: AppHandle, name: String, parent: String, llm: String, template: String, kind: String) -> Result<Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Chưa đặt tên dự án.".into());
    }
    let dir = Path::new(&parent).join(safe_dir_name(&name));
    if dir.exists() && fs::read_dir(&dir).map(|mut r| r.next().is_some()).unwrap_or(false) {
        return Err(format!("Thư mục {} đã có và không trống.", dir.display()));
    }
    fs::create_dir_all(&dir).map_err(err)?;
    let tpl_dir = res_dir(&app, "templates").join(&template);
    let tpl: Template = fs::read_to_string(tpl_dir.join("template.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if tpl_dir.join("files").is_dir() {
        copy_dir(&tpl_dir.join("files"), &dir).map_err(err)?;
    }
    // đặt tên bài vào mẫu
    let main = if tpl.main.is_empty() { "main.tex".to_string() } else { tpl.main.clone() };
    for f in walk_tex(&dir) {
        if let Ok(t) = fs::read_to_string(&f) {
            if t.contains("{{TEN_DU_AN}}") {
                let _ = fs::write(&f, t.replace("{{TEN_DU_AN}}", &name));
            }
        }
    }
    let skills = res_dir(&app, "skills");
    if skills.is_dir() {
        copy_dir(&skills, &dir.join(".claude").join("skills")).map_err(err)?;
    }
    for sub in ["resources", ".officellm/conversations", ".officellm/attachments", "build"] {
        fs::create_dir_all(dir.join(sub)).map_err(err)?;
    }
    let _ = fs::write(dir.join(".gitignore"), "build/*\n!build/main.pdf\n.officellm/attachments/\n");
    let m = Manifest {
        version: 1,
        id: new_id(),
        name: name.clone(),
        kind: if kind.is_empty() { "docs".into() } else { kind },
        llm,
        template,
        main,
        created: now_ms(),
        ..Default::default()
    };
    save(&dir, &m)?;
    touch_recent(&app, &dir, &m);
    Ok(serde_json::json!({ "path": dir.to_string_lossy(), "manifest": m }))
}

#[tauri::command]
pub fn open_project(app: AppHandle, path: String) -> Result<Manifest, String> {
    let dir = PathBuf::from(&path);
    let m = load(&dir)?;
    for sub in [".officellm/conversations", ".officellm/attachments", "resources"] {
        let _ = fs::create_dir_all(dir.join(sub));
    }
    write_agents_md(&dir, &m);
    touch_recent(&app, &dir, &m);
    Ok(m)
}

pub fn walk_tex(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') || n == "build" || n == "node_modules" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                out.extend(walk_tex(&p));
            } else if n.ends_with(".tex") {
                out.push(p);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ thao tác trên dự án
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    Rename { name: String },
    SetLlm { llm: String },
    AddTruth { paths: Vec<String>, description: String },
    UpdateTruth { id: String, description: String },
    RemoveTruth { id: String },
    AddResourceFiles { paths: Vec<String>, title: String, description: String },
    AddResourceLink { url: String, title: String, description: String },
    UpdateResource { id: String, title: String, description: String },
    RemoveResource { id: String },
    UpdateConversation { id: String, title: Option<String>, pinned: Option<bool>, archived: Option<bool> },
    DeleteConversation { id: String },
}

fn copy_into_resources(dir: &Path, src: &Path) -> Result<String, String> {
    let fname = src.file_name().ok_or("tên tệp lạ")?.to_string_lossy().to_string();
    let rdir = dir.join("resources");
    fs::create_dir_all(&rdir).map_err(err)?;
    let stem = Path::new(&fname).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = Path::new(&fname).extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut target = rdir.join(&fname);
    let mut i = 2;
    while target.exists() {
        target = rdir.join(format!("{stem}-{i}{ext}"));
        i += 1;
    }
    // tệp đã nằm trong resources/ thì không chép lại
    if src.starts_with(&rdir) {
        return Ok(src.strip_prefix(dir).unwrap().to_string_lossy().to_string());
    }
    fs::copy(src, &target).map_err(err)?;
    Ok(target.strip_prefix(dir).unwrap().to_string_lossy().to_string())
}

#[tauri::command]
pub fn project_op(app: AppHandle, path: String, op: Op) -> Result<Manifest, String> {
    let dir = PathBuf::from(&path);
    let m = update(&dir, |m| {
        match op {
            Op::Rename { name } => m.name = name,
            Op::SetLlm { llm } => m.llm = llm,
            Op::AddTruth { paths, description } => {
                for p in paths {
                    if m.truth.iter().any(|t| t.path == p) {
                        continue;
                    }
                    let kind = if Path::new(&p).is_dir() { "folder" } else { "file" };
                    m.truth.push(Truth { id: new_id(), path: p, kind: kind.into(), description: description.clone(), added: now_ms() });
                }
            }
            Op::UpdateTruth { id, description } => {
                if let Some(t) = m.truth.iter_mut().find(|t| t.id == id) {
                    t.description = description;
                }
            }
            Op::RemoveTruth { id } => m.truth.retain(|t| t.id != id),
            Op::AddResourceFiles { paths, title, description } => {
                let many = paths.len() > 1;
                for p in paths {
                    let src = PathBuf::from(&p);
                    let rel = copy_into_resources(&dir, &src)?;
                    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    let kind = if ["png", "jpg", "jpeg", "gif", "webp", "svg", "pdf", "eps"].contains(&ext.as_str()) { "image" } else { "file" };
                    let t = if title.is_empty() || many { src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { title.clone() };
                    m.resources.push(Resource { id: new_id(), kind: kind.into(), path: rel, url: String::new(), title: t, description: description.clone(), added: now_ms() });
                }
            }
            Op::AddResourceLink { url, title, description } => {
                m.resources.push(Resource { id: new_id(), kind: "link".into(), path: String::new(), url, title, description, added: now_ms() });
            }
            Op::UpdateResource { id, title, description } => {
                if let Some(r) = m.resources.iter_mut().find(|r| r.id == id) {
                    r.title = title;
                    r.description = description;
                }
            }
            Op::RemoveResource { id } => m.resources.retain(|r| r.id != id),
            Op::UpdateConversation { id, title, pinned, archived } => {
                if let Some(c) = m.conversations.iter_mut().find(|c| c.id == id) {
                    if let Some(t) = title {
                        c.title = t;
                    }
                    if let Some(p) = pinned {
                        c.pinned = p;
                    }
                    if let Some(a) = archived {
                        c.archived = a;
                    }
                }
            }
            Op::DeleteConversation { id } => {
                m.conversations.retain(|c| c.id != id);
                let _ = fs::remove_file(dir.join(".officellm/conversations").join(format!("{id}.jsonl")));
            }
        }
        Ok(())
    })?;
    touch_recent(&app, &dir, &m);
    Ok(m)
}

#[tauri::command]
pub fn create_conversation(path: String, llm: String, purpose: String) -> Result<Conversation, String> {
    let dir = PathBuf::from(&path);
    let c = Conversation {
        id: new_id(),
        title: purpose.clone(),
        purpose,
        llm,
        created: now_ms(),
        updated: now_ms(),
        ..Default::default()
    };
    let cc = c.clone();
    update(&dir, move |m| {
        m.conversations.insert(0, cc);
        Ok(())
    })?;
    Ok(c)
}

// ------------------------------------------------------------------ lịch sử hội thoại
pub fn log_path(dir: &Path, conv: &str) -> PathBuf {
    dir.join(".officellm").join("conversations").join(format!("{conv}.jsonl"))
}

pub fn append_log(dir: &Path, conv: &str, ev: &Value) {
    let p = log_path(dir, conv);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{}", ev);
    }
}

#[tauri::command]
pub fn read_history(path: String, conv: String) -> Vec<Value> {
    fs::read_to_string(log_path(Path::new(&path), &conv))
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ tệp
#[tauri::command]
pub fn read_pdf(path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = fs::read(Path::new(&path).join("build").join("main.pdf")).map_err(|e| format!("Chưa có PDF: {e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[derive(Serialize)]
pub struct TexFile {
    file: String,
    text: String,
}

#[tauri::command]
pub fn read_tex_files(path: String) -> Vec<TexFile> {
    let dir = PathBuf::from(&path);
    walk_tex(&dir)
        .into_iter()
        .filter_map(|f| Some(TexFile { file: f.strip_prefix(&dir).ok()?.to_string_lossy().to_string(), text: fs::read_to_string(&f).ok()? }))
        .collect()
}

/// Lưu ảnh (vùng khoanh, ảnh dán) vào .officellm/attachments, trả đường dẫn tuyệt đối.
#[tauri::command]
pub fn save_attachment(path: String, name: String, base64: String) -> Result<String, String> {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.decode(base64.trim()).map_err(err)?;
    let dir = Path::new(&path).join(".officellm").join("attachments");
    fs::create_dir_all(&dir).map_err(err)?;
    let safe = safe_dir_name(&name);
    let p = dir.join(format!("{}-{}", now_ms(), safe));
    fs::write(&p, data).map_err(err)?;
    Ok(p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn export_pdf(path: String, dest: String) -> Result<(), String> {
    let src = Path::new(&path).join("build").join("main.pdf");
    if !src.is_file() {
        return Err("Chưa có PDF để xuất. Hãy chờ build xong.".into());
    }
    fs::copy(src, dest).map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn file_info(paths: Vec<String>) -> Vec<Value> {
    paths
        .into_iter()
        .map(|p| {
            let md = fs::metadata(&p).ok();
            serde_json::json!({ "path": p, "isDir": md.as_ref().map(|m| m.is_dir()).unwrap_or(false), "size": md.as_ref().map(|m| m.len()).unwrap_or(0) })
        })
        .collect()
}
