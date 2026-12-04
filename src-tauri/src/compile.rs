// Biên dịch bằng Tectonic và tự build lại khi tệp nguồn đổi.
use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

use crate::util::{now_ms, which};

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct BuildState {
    pub project: String,
    pub status: String, // idle | building | ok | error
    pub version: u64,
    pub errors: Vec<String>,
    pub log: String,
    pub started_at: u64,
    pub finished_at: u64,
    pub duration_ms: u64,
    pub reason: String,
}

#[derive(Default)]
struct Ctl {
    building: bool,
    pending: Option<String>,
    state: BuildState,
}

#[derive(Default)]
pub struct Builds {
    ctl: Mutex<HashMap<String, Arc<Mutex<Ctl>>>>,
    watchers: Mutex<HashMap<String, notify::RecommendedWatcher>>,
}

impl Builds {
    fn ctl(&self, project: &str) -> Arc<Mutex<Ctl>> {
        self.ctl.lock().unwrap().entry(project.to_string()).or_default().clone()
    }
}

fn pdf_version(dir: &Path) -> u64 {
    std::fs::metadata(dir.join("build").join("main.pdf"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Xếp một lần build; đang build thì đánh dấu build lại ngay sau khi xong.
pub fn request_build(app: &AppHandle, builds: &Builds, project: &str, reason: &str) {
    let ctl = builds.ctl(project);
    {
        let mut c = ctl.lock().unwrap();
        if c.building {
            c.pending = Some(reason.to_string());
            return;
        }
        c.building = true;
    }
    let app = app.clone();
    let project = project.to_string();
    let mut reason = reason.to_string();
    std::thread::spawn(move || loop {
        let st = run_once(&app, &project, &reason, &ctl);
        let mut c = ctl.lock().unwrap();
        c.state = st;
        match c.pending.take() {
            Some(r) => reason = r,
            None => {
                c.building = false;
                break;
            }
        }
    });
}

fn run_once(app: &AppHandle, project: &str, reason: &str, ctl: &Arc<Mutex<Ctl>>) -> BuildState {
    let dir = PathBuf::from(project);
    let main = crate::project::load(&dir).map(|m| m.main).unwrap_or_default();
    let main = if main.is_empty() { "main.tex".to_string() } else { main };
    let started = now_ms();
    let mut st = BuildState { project: project.into(), status: "building".into(), started_at: started, reason: reason.into(), version: pdf_version(&dir), ..Default::default() };
    ctl.lock().unwrap().state = st.clone();
    let _ = app.emit("build", &st);
    let _ = std::fs::create_dir_all(dir.join("build")); // tectonic không tự tạo --outdir
    let out = match which("tectonic") {
        None => Err("Chưa cài Tectonic. macOS: brew install tectonic · Windows: winget install tectonic · Linux: xem tectonic-typesetting.github.io".to_string()),
        Some(bin) => Command::new(bin)
            .args(["-X", "compile", &main, "--outdir", "build", "--keep-logs"])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string()),
    };
    let (ok, text) = match out {
        Ok(o) => (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
        Err(e) => (false, e),
    };
    st.status = if ok { "ok".into() } else { "error".into() };
    st.errors = text.lines().filter(|l| l.starts_with("error") || l.starts_with('!')).take(20).map(String::from).collect();
    st.log = if ok { String::new() } else { text.chars().rev().take(4000).collect::<String>().chars().rev().collect() };
    st.finished_at = now_ms();
    st.duration_ms = st.finished_at - started;
    st.version = pdf_version(&dir);
    let _ = app.emit("build", &st);
    st
}

fn relevant(dir: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(dir) else { return false };
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
    if first.starts_with('.') || first == "build" || first == "node_modules" || first == "officellm.json" || first == "officellm.json.tmp" || first == "AGENTS.md" || first == "CLAUDE.md" {
        return false;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["tex", "bib", "sty", "cls", "bst", "png", "jpg", "jpeg", "pdf", "eps", "svg"].contains(&ext.as_str())
}

/// Mở dự án: build một lần và theo dõi thay đổi.
#[tauri::command]
pub fn watch_project(app: AppHandle, builds: State<'_, Builds>, path: String) -> Result<BuildState, String> {
    let dir = PathBuf::from(&path);
    let mut watchers = builds.watchers.lock().unwrap();
    if !watchers.contains_key(&path) {
        let (tx, rx) = channel::<PathBuf>();
        let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        })
        .map_err(|e| e.to_string())?;
        w.watch(&dir, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
        watchers.insert(path.clone(), w);
        let app2 = app.clone();
        let project = path.clone();
        let dir = dir.clone();
        std::thread::spawn(move || {
            // gom các thay đổi liên tiếp (lưu nhiều tệp, trình soạn ghi tạm) thành một lần build
            let mut changed: Option<PathBuf> = None;
            loop {
                match rx.recv_timeout(Duration::from_millis(350)) {
                    Ok(p) => {
                        if relevant(&dir, &p) {
                            changed = Some(p);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(p) = changed.take() {
                            let rel = p.strip_prefix(&dir).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
                            let b = tauri::Manager::state::<Builds>(&app2);
                            request_build(&app2, &b, &project, &format!("đổi {rel}"));
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    }
    drop(watchers);
    let ctl = builds.ctl(&path);
    let st = ctl.lock().unwrap().state.clone();
    let has_pdf = dir.join("build").join("main.pdf").is_file();
    if st.status.is_empty() {
        request_build(&app, &builds, &path, "mở dự án");
    }
    Ok(BuildState { project: path, status: if st.status.is_empty() { "idle".into() } else { st.status.clone() }, version: if has_pdf { pdf_version(&dir) } else { 0 }, ..st })
}

#[tauri::command]
pub fn unwatch_project(builds: State<'_, Builds>, path: String) {
    builds.watchers.lock().unwrap().remove(&path);
}

#[tauri::command]
pub fn build_now(app: AppHandle, builds: State<'_, Builds>, path: String) {
    request_build(&app, &builds, &path, "build lại thủ công");
}
