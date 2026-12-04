// Cầu nối tới các CLI LLM cài trên máy. Mỗi hội thoại chạy một tiến trình riêng cho mỗi lượt, nhiều
// hội thoại chạy song song được. Sự kiện của từng CLI được chuẩn hoá về một bộ chung (trường "k") để
// giao diện vẽ giống nhau, và các mục hoàn chỉnh được ghi vào .officellm/conversations/<id>.jsonl.
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

use crate::project::{self, append_log};
use crate::util::{now_ms, which};

// ------------------------------------------------------------------ phát hiện LLM
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Llm {
    id: String,
    name: String,
    available: bool,
    supported: bool,
    path: String,
    version: String,
    hint: String,
}

#[tauri::command]
pub fn detect_llms() -> Vec<Llm> {
    let list = [
        ("claude", "Claude Code", true, "npm install -g @anthropic-ai/claude-code, rồi chạy claude một lần để đăng nhập"),
        ("codex", "Codex", true, "npm install -g @openai/codex, rồi chạy codex một lần để đăng nhập"),
        ("gemini", "Gemini CLI", false, "Sắp hỗ trợ"),
    ];
    list.iter()
        .map(|(id, name, supported, hint)| {
            let p = which(id);
            let version = p
                .as_ref()
                .and_then(|b| Command::new(b).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output().ok())
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").trim().to_string())
                .unwrap_or_default();
            Llm { id: id.to_string(), name: name.to_string(), available: p.is_some(), supported: *supported, path: p.map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), version, hint: hint.to_string() }
        })
        .collect()
}

// ------------------------------------------------------------------ trạng thái
struct Running {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Arc<Mutex<HashMap<String, (String, Value)>>>, // request_id -> (tool, input)
}

#[derive(Default)]
pub struct Chats {
    running: Mutex<HashMap<String, Running>>,
    always: Arc<Mutex<HashSet<String>>>,
}

fn perm_key(tool: &str, input: &Value) -> String {
    if tool == "Bash" {
        format!("Bash:{}", input.get("command").and_then(|v| v.as_str()).unwrap_or(""))
    } else {
        tool.to_string()
    }
}

#[derive(Deserialize, Clone)]
pub struct FileRef {
    path: String,
    name: String,
    #[serde(default)]
    mime: String,
}

fn is_image(f: &FileRef) -> bool {
    f.mime.starts_with("image/") || ["png", "jpg", "jpeg", "gif", "webp"].iter().any(|e| f.path.to_lowercase().ends_with(e))
}

fn mime_of(f: &FileRef) -> String {
    if !f.mime.is_empty() {
        return f.mime.clone();
    }
    let l = f.path.to_lowercase();
    if l.ends_with(".png") { "image/png" } else if l.ends_with(".gif") { "image/gif" } else if l.ends_with(".webp") { "image/webp" } else { "image/jpeg" }.into()
}

fn context_block(m: &project::Manifest, purpose: &str, llm: &str) -> String {
    let mut lines = vec![
        "Bối cảnh hội thoại (OfficeLLM tự thêm vào tin nhắn đầu tiên)".to_string(),
        format!("- Mục đích: {purpose}"),
        format!("- Dự án: \"{}\" (loại {}, tệp chính {})", m.name, if m.kind == "docs" { "Docs, LaTeX" } else { &m.kind }, if m.main.is_empty() { "main.tex" } else { &m.main }),
        "- Nguồn tin cậy: luôn đọc các nguồn đã gắn (liệt kê trong AGENTS.md, mục Nguồn tin cậy) trước khi viết hay sửa nội dung mô tả chúng. Nguồn là sự thật; chỗ nào bài viết, trí nhớ hay lịch sử hội thoại lệch với nguồn thì theo nguồn và báo cho người dùng.".to_string(),
    ];
    for t in m.truth.iter().take(30) {
        lines.push(format!("  · {}{}", t.path, if t.description.is_empty() { String::new() } else { format!(" — {}", t.description) }));
    }
    if !m.resources.is_empty() {
        lines.push(format!("- Tài nguyên: {} mục (ảnh trong resources/, link), xem AGENTS.md.", m.resources.len()));
    }
    lines.push("- Skill viết bài trong .claude/skills/ (academic-prose, bachelor-thesis-*, do-an...): dùng khi việc khớp mô tả của skill.".into());
    lines.push(format!("- LLM: {llm}. Mở lúc {}.", chrono_like_now()));
    format!("<officellm-context>\n{}\n</officellm-context>", lines.join("\n"))
}

fn chrono_like_now() -> String {
    // không kéo thêm thư viện thời gian: dùng lệnh date của hệ thống, đủ cho một dòng bối cảnh
    Command::new("date").arg("+%Y-%m-%d %H:%M").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

const SYSTEM_NOTE: &str = "Bạn đang được gọi từ OfficeLLM, một ứng dụng viết báo cáo: bên trái là khung chat, bên phải là PDF tự build lại bằng Tectonic mỗi khi một tệp nguồn được lưu. Đọc AGENTS.md ở thư mục dự án để biết nguồn tin cậy, tài nguyên và skill. Nguồn tin cậy đã gắn là sự thật: đọc nó trước khi mô tả, theo nó khi bài viết lệch. Trả lời ngắn gọn bằng ngôn ngữ người dùng dùng.";

// ------------------------------------------------------------------ gửi một lượt
#[tauri::command]
pub fn chat_send(app: AppHandle, chats: State<'_, Chats>, path: String, conv: String, prompt: String, files: Vec<FileRef>, display: Value) -> Result<(), String> {
    if chats.running.lock().unwrap().contains_key(&conv) {
        return Err("Hội thoại này đang chạy, chờ xong hoặc bấm Dừng.".into());
    }
    let dir = PathBuf::from(&path);
    let m = project::load(&dir)?;
    let c = m.conversations.iter().find(|c| c.id == conv).cloned().ok_or("Không thấy hội thoại.")?;
    let first = c.session_id.is_empty() && !project::log_path(&dir, &conv).exists();

    let mut text = prompt.clone();
    if first || c.session_id.is_empty() {
        let ctx = context_block(&m, if c.purpose.is_empty() { "trao đổi về bài viết" } else { &c.purpose }, &c.llm);
        if first {
            let body = ctx.trim_start_matches("<officellm-context>\n").trim_end_matches("\n</officellm-context>").to_string();
            append_log(&dir, &conv, &json!({ "kind": "context", "text": body, "purpose": c.purpose }));
        }
        text = format!("{ctx}\n\n{text}");
    }
    let mut user_ev = display.clone();
    if let Some(o) = user_ev.as_object_mut() {
        o.insert("kind".into(), json!("user"));
        o.insert("time".into(), json!(now_ms()));
    }
    append_log(&dir, &conv, &user_ev);
    let last = display.get("text").and_then(|v| v.as_str()).unwrap_or("").chars().take(160).collect::<String>();
    let _ = project::update(&dir, |m| {
        if let Some(x) = m.conversations.iter_mut().find(|x| x.id == conv) {
            x.updated = now_ms();
            if !last.is_empty() {
                x.last = last.clone();
            }
        }
        Ok(())
    });

    let attach_dir = dir.join(".officellm").join("attachments");
    match c.llm.as_str() {
        "codex" => start_codex(&app, &chats, &dir, &conv, &c.session_id, &text, &files),
        _ => start_claude(&app, &chats, &dir, &m, &conv, &c.session_id, &text, &files, &attach_dir),
    }
}

fn emit(app: &AppHandle, conv: &str, ev: Value) {
    let _ = app.emit("chat", json!({ "conv": conv, "ev": ev }));
}

fn finish(app: &AppHandle, dir: &Path, conv: &str, code: Option<i32>, stderr: String, last_text: String) {
    let _ = project::update(dir, |m| {
        if let Some(x) = m.conversations.iter_mut().find(|x| x.id == conv) {
            x.updated = now_ms();
            if !last_text.is_empty() {
                x.last = last_text.chars().take(160).collect();
            }
        }
        Ok(())
    });
    let failed = code.map(|c| c != 0).unwrap_or(false);
    if failed && !stderr.trim().is_empty() {
        append_log(dir, conv, &json!({ "kind": "error", "text": stderr.trim() }));
    }
    let chats = tauri::Manager::state::<Chats>(app);
    chats.running.lock().unwrap().remove(conv);
    emit(app, conv, json!({ "k": "end", "code": code, "stderr": if failed { stderr } else { String::new() } }));
}

fn save_session(dir: &Path, conv: &str, sid: &str) {
    let _ = project::update(dir, |m| {
        if let Some(x) = m.conversations.iter_mut().find(|x| x.id == conv) {
            if x.session_id != sid {
                x.session_id = sid.to_string();
            }
        }
        Ok(())
    });
}

/// Đợi tiến trình thoát mà không giữ khoá lâu (để nút Dừng vẫn kill được).
fn wait_child(child: &Arc<Mutex<Child>>) -> Option<i32> {
    for _ in 0..600 {
        if let Ok(Some(s)) = child.lock().unwrap().try_wait() {
            return s.code();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = child.lock().unwrap().kill();
    None
}

fn spawn_stderr(child: &mut Child) -> Arc<Mutex<String>> {
    let buf = Arc::new(Mutex::new(String::new()));
    if let Some(mut err) = child.stderr.take() {
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            let tail: String = s.chars().rev().take(4000).collect::<String>().chars().rev().collect();
            *b.lock().unwrap() = tail;
        });
    }
    buf
}

// ------------------------------------------------------------------ Claude Code
#[allow(clippy::too_many_arguments)]
fn start_claude(app: &AppHandle, chats: &Chats, dir: &Path, m: &project::Manifest, conv: &str, session: &str, text: &str, files: &[FileRef], attach_dir: &Path) -> Result<(), String> {
    let bin = which("claude").ok_or("Không thấy lệnh claude. Cài Claude Code rồi mở lại OfficeLLM.")?;
    let mut args: Vec<String> = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--permission-mode", "acceptEdits", "--permission-prompt-tool", "stdio", "--append-system-prompt", SYSTEM_NOTE,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.push("--add-dir".into());
    args.push(attach_dir.to_string_lossy().to_string());
    for t in &m.truth {
        let p = Path::new(&t.path);
        let d = if p.is_dir() { p.to_path_buf() } else { p.parent().map(|x| x.to_path_buf()).unwrap_or_default() };
        if !d.as_os_str().is_empty() {
            args.push("--add-dir".into());
            args.push(d.to_string_lossy().to_string());
        }
    }
    args.push("--allowedTools".into());
    args.push("Read,Edit,Write,Glob,Grep,TodoWrite,Bash(tectonic:*),Bash(ls:*),Bash(grep:*),Bash(cat:*),Bash(sed -n:*),Bash(head:*),Bash(wc:*)".into());
    if !session.is_empty() {
        args.push("--resume".into());
        args.push(session.into());
    }

    // nội dung tin: ảnh nhỏ gửi thẳng, tệp khác gửi đường dẫn để LLM tự đọc
    let mut blocks: Vec<Value> = vec![];
    let mut refs = vec![];
    for f in files {
        let size = std::fs::metadata(&f.path).map(|m| m.len()).unwrap_or(u64::MAX);
        if is_image(f) && size <= 5 * 1024 * 1024 {
            if let Ok(bytes) = std::fs::read(&f.path) {
                blocks.push(json!({ "type": "image", "source": { "type": "base64", "media_type": mime_of(f), "data": base64::engine::general_purpose::STANDARD.encode(bytes) } }));
                continue;
            }
        }
        refs.push(format!("[Tệp đính kèm: {} — {}]", f.name, f.path));
    }
    let mut body = text.to_string();
    if !refs.is_empty() {
        body = format!("{}\n(dùng Read để đọc các tệp trên)\n\n{}", refs.join("\n"), body);
    }
    blocks.push(json!({ "type": "text", "text": body }));

    let mut child = Command::new(bin)
        .args(&args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Không chạy được claude: {e}"))?;
    let mut stdin = child.stdin.take();
    if let Some(si) = stdin.as_mut() {
        let msg = json!({ "type": "user", "message": { "role": "user", "content": blocks } });
        writeln!(si, "{msg}").map_err(|e| e.to_string())?;
    }
    let stdout = child.stdout.take().ok_or("không đọc được stdout")?;
    let stderr = spawn_stderr(&mut child);
    let child = Arc::new(Mutex::new(child));
    let stdin = Arc::new(Mutex::new(stdin));
    let pending: Arc<Mutex<HashMap<String, (String, Value)>>> = Default::default();
    chats.running.lock().unwrap().insert(conv.to_string(), Running { child: child.clone(), stdin: stdin.clone(), pending: pending.clone() });
    emit(app, conv, json!({ "k": "start" }));

    let (app, dir, conv, always) = (app.clone(), dir.to_path_buf(), conv.to_string(), chats.always.clone());
    std::thread::spawn(move || {
        let mut block = String::new(); // loại khối đang stream
        let mut buf = String::new();
        let mut streamed_thinking = false;
        let mut streamed_text = false;
        let mut last_text = String::new();
        let write = |o: Value| {
            if let Some(si) = stdin.lock().unwrap().as_mut() {
                let _ = writeln!(si, "{o}");
            }
        };
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(o) = serde_json::from_str::<Value>(&line) else { continue };
            let t = o["type"].as_str().unwrap_or("");
            match t {
                "system" if o["subtype"] == "init" => {
                    if let Some(sid) = o["session_id"].as_str() {
                        save_session(&dir, &conv, sid);
                        emit(&app, &conv, json!({ "k": "session", "id": sid }));
                    }
                }
                "stream_event" => {
                    let e = &o["event"];
                    match e["type"].as_str().unwrap_or("") {
                        "content_block_start" => {
                            block = e["content_block"]["type"].as_str().unwrap_or("").to_string();
                            buf.clear();
                            if block == "text" {
                                streamed_text = true;
                                emit(&app, &conv, json!({ "k": "text_start" }));
                            } else if block.contains("thinking") {
                                streamed_thinking = true;
                                emit(&app, &conv, json!({ "k": "thinking_start" }));
                            }
                        }
                        "content_block_delta" => {
                            let d = &e["delta"];
                            if d["type"] == "text_delta" {
                                let s = d["text"].as_str().unwrap_or("");
                                buf.push_str(s);
                                emit(&app, &conv, json!({ "k": "text_delta", "text": s }));
                            } else if d["type"] == "thinking_delta" {
                                let s = d["thinking"].as_str().unwrap_or("");
                                buf.push_str(s);
                                emit(&app, &conv, json!({ "k": "thinking_delta", "text": s }));
                            }
                        }
                        "content_block_stop" => {
                            if block == "text" {
                                emit(&app, &conv, json!({ "k": "text_end" }));
                                if !buf.trim().is_empty() {
                                    append_log(&dir, &conv, &json!({ "kind": "assistant", "text": buf }));
                                    last_text = buf.clone();
                                }
                            } else if block.contains("thinking") {
                                emit(&app, &conv, json!({ "k": "thinking_end" }));
                                if !buf.trim().is_empty() { append_log(&dir, &conv, &json!({ "kind": "thinking", "text": buf })); }
                            }
                            block.clear();
                            buf.clear();
                        }
                        _ => {}
                    }
                }
                "assistant" => {
                    for c in o["message"]["content"].as_array().cloned().unwrap_or_default() {
                        match c["type"].as_str().unwrap_or("") {
                            "tool_use" => {
                                let ev = json!({ "kind": "tool", "id": c["id"], "name": c["name"], "input": c["input"] });
                                append_log(&dir, &conv, &ev);
                                emit(&app, &conv, json!({ "k": "tool", "id": c["id"], "name": c["name"], "input": c["input"] }));
                            }
                            "thinking" | "redacted_thinking" if !streamed_thinking => {
                                let s = c["thinking"].as_str().unwrap_or("");
                                if s.trim().is_empty() { continue; }
                                append_log(&dir, &conv, &json!({ "kind": "thinking", "text": s }));
                                emit(&app, &conv, json!({ "k": "thinking", "text": s }));
                            }
                            "text" if !streamed_text => {
                                let s = c["text"].as_str().unwrap_or("");
                                if !s.trim().is_empty() {
                                    append_log(&dir, &conv, &json!({ "kind": "assistant", "text": s }));
                                    emit(&app, &conv, json!({ "k": "assistant", "text": s }));
                                    last_text = s.to_string();
                                }
                            }
                            _ => {}
                        }
                    }
                    streamed_thinking = false;
                    streamed_text = false;
                }
                "user" => {
                    for c in o["message"]["content"].as_array().cloned().unwrap_or_default() {
                        if c["type"] != "tool_result" {
                            continue;
                        }
                        let parts: Vec<Value> = match &c["content"] {
                            Value::String(s) => vec![json!({ "type": "text", "text": s })],
                            Value::Array(a) => a.clone(),
                            _ => vec![],
                        };
                        let text: String = parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n");
                        let images: Vec<String> = parts
                            .iter()
                            .filter(|p| p["type"] == "image")
                            .filter_map(|p| Some(format!("data:{};base64,{}", p["source"]["media_type"].as_str().unwrap_or("image/png"), p["source"]["data"].as_str()?)))
                            .filter(|u| u.len() < 1_500_000)
                            .collect();
                        let clipped: String = text.chars().take(6000).collect();
                        let ev = json!({ "kind": "tool_result", "id": c["tool_use_id"], "text": clipped, "isError": c["is_error"].as_bool().unwrap_or(false), "images": images });
                        append_log(&dir, &conv, &ev);
                        emit(&app, &conv, json!({ "k": "tool_result", "id": c["tool_use_id"], "text": clipped, "isError": c["is_error"].as_bool().unwrap_or(false), "images": images }));
                    }
                }
                "control_request" => {
                    let r = &o["request"];
                    let rid = o["request_id"].as_str().unwrap_or("").to_string();
                    if r["subtype"] == "can_use_tool" {
                        let tool = r["tool_name"].as_str().unwrap_or("").to_string();
                        let input = r["input"].clone();
                        if always.lock().unwrap().contains(&perm_key(&tool, &input)) {
                            write(json!({ "type": "control_response", "response": { "subtype": "success", "request_id": rid, "response": { "behavior": "allow", "updatedInput": input } } }));
                            continue;
                        }
                        pending.lock().unwrap().insert(rid.clone(), (tool.clone(), input.clone()));
                        emit(&app, &conv, json!({ "k": "permission", "id": rid, "tool": tool, "input": input, "description": r["description"] }));
                    } else {
                        write(json!({ "type": "control_response", "response": { "subtype": "error", "request_id": rid, "error": "OfficeLLM chưa hỗ trợ yêu cầu này" } }));
                    }
                }
                "result" => {
                    let dur = o["duration_ms"].as_f64().map(|d| format!("{:.0} s", d / 1000.0)).unwrap_or_default();
                    let cost = o["total_cost_usd"].as_f64().map(|c| format!("${c:.3}")).unwrap_or_default();
                    let meta = [dur, cost].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    append_log(&dir, &conv, &json!({ "kind": "meta", "text": meta }));
                    emit(&app, &conv, json!({ "k": "meta", "text": meta }));
                    if o["is_error"].as_bool().unwrap_or(false) {
                        let msg = o["result"].as_str().unwrap_or("Lỗi").to_string();
                        append_log(&dir, &conv, &json!({ "kind": "error", "text": msg }));
                        emit(&app, &conv, json!({ "k": "error", "text": msg }));
                    }
                    if let Some(sid) = o["session_id"].as_str() {
                        save_session(&dir, &conv, sid);
                    }
                    stdin.lock().unwrap().take(); // đóng stdin để claude thoát
                }
                _ => {}
            }
        }
        let code = wait_child(&child);
        std::thread::sleep(std::time::Duration::from_millis(50));
        let err = stderr.lock().unwrap().clone();
        finish(&app, &dir, &conv, code, err, last_text);
    });
    Ok(())
}

// ------------------------------------------------------------------ Codex
fn start_codex(app: &AppHandle, chats: &Chats, dir: &Path, conv: &str, session: &str, text: &str, files: &[FileRef]) -> Result<(), String> {
    let bin = which("codex").ok_or("Không thấy lệnh codex. Cài Codex CLI rồi mở lại OfficeLLM.")?;
    let mut args: Vec<String> = vec!["exec".into()];
    if !session.is_empty() {
        args.push("resume".into());
        args.push(session.into());
    }
    // sandbox workspace-write: ghi được trong thư mục dự án, đọc được mọi nơi (nguồn tin cậy)
    for a in ["--json", "--skip-git-repo-check", "-c", "sandbox_mode=\"workspace-write\""] {
        args.push(a.into());
    }
    let mut refs = vec![];
    for f in files {
        if is_image(f) {
            args.push("-i".into());
            args.push(f.path.clone());
        } else {
            refs.push(format!("[Tệp đính kèm: {} — {}]", f.name, f.path));
        }
    }
    args.push("-".into()); // đọc lời nhắn từ stdin
    let body = if refs.is_empty() { text.to_string() } else { format!("{}\n\n{}", refs.join("\n"), text) };

    let mut child = Command::new(bin)
        .args(&args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Không chạy được codex: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        si.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    } // thả stdin = EOF
    let stdout = child.stdout.take().ok_or("không đọc được stdout")?;
    let stderr = spawn_stderr(&mut child);
    let child = Arc::new(Mutex::new(child));
    chats.running.lock().unwrap().insert(conv.to_string(), Running { child: child.clone(), stdin: Arc::new(Mutex::new(None)), pending: Default::default() });
    emit(app, conv, json!({ "k": "start" }));

    let (app, dir, conv) = (app.clone(), dir.to_path_buf(), conv.to_string());
    std::thread::spawn(move || {
        let mut last_text = String::new();
        let mut started: HashSet<String> = HashSet::new();
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(o) = serde_json::from_str::<Value>(&line) else { continue };
            match o["type"].as_str().unwrap_or("") {
                "thread.started" => {
                    if let Some(sid) = o["thread_id"].as_str() {
                        save_session(&dir, &conv, sid);
                        emit(&app, &conv, json!({ "k": "session", "id": sid }));
                    }
                }
                "item.started" | "item.updated" | "item.completed" => {
                    let done = o["type"] == "item.completed";
                    let it = &o["item"];
                    let id = it["id"].as_str().unwrap_or("").to_string();
                    let kind = it["type"].as_str().unwrap_or("");
                    let tool: Option<(&str, Value)> = match kind {
                        "command_execution" => Some(("Bash", json!({ "command": it["command"], "description": "" }))),
                        "file_change" => Some(("Edit", json!({ "changes": it["changes"] }))),
                        "mcp_tool_call" => Some(("MCP", json!({ "server": it["server"], "tool": it["tool"], "arguments": it["arguments"] }))),
                        "web_search" => Some(("WebSearch", json!({ "query": it["query"] }))),
                        "todo_list" => Some((
                            "TodoWrite",
                            json!({ "todos": it["items"].as_array().cloned().unwrap_or_default().iter().map(|x| json!({ "content": x["text"], "status": if x["completed"].as_bool().unwrap_or(false) { "completed" } else { "pending" } })).collect::<Vec<_>>() }),
                        )),
                        _ => None,
                    };
                    if let Some((name, input)) = tool {
                        let tid = format!("{conv}-{id}");
                        if !started.contains(&tid) || kind == "todo_list" {
                            started.insert(tid.clone());
                            append_log(&dir, &conv, &json!({ "kind": "tool", "id": tid, "name": name, "input": input }));
                            emit(&app, &conv, json!({ "k": "tool", "id": tid, "name": name, "input": input }));
                        }
                        if done && kind != "todo_list" {
                            let text: String = it["aggregated_output"].as_str().unwrap_or("").chars().take(6000).collect();
                            let is_err = it["exit_code"].as_i64().map(|c| c != 0).unwrap_or(false) || it["status"] == "failed";
                            append_log(&dir, &conv, &json!({ "kind": "tool_result", "id": tid, "text": text, "isError": is_err }));
                            emit(&app, &conv, json!({ "k": "tool_result", "id": tid, "text": text, "isError": is_err }));
                        }
                    } else if done && kind == "agent_message" {
                        let s = it["text"].as_str().unwrap_or("").to_string();
                        append_log(&dir, &conv, &json!({ "kind": "assistant", "text": s }));
                        emit(&app, &conv, json!({ "k": "assistant", "text": s }));
                        last_text = s;
                    } else if done && kind == "reasoning" {
                        let s = it["text"].as_str().unwrap_or("").to_string();
                        append_log(&dir, &conv, &json!({ "kind": "thinking", "text": s }));
                        emit(&app, &conv, json!({ "k": "thinking", "text": s }));
                    } else if done && kind == "error" {
                        let s = it["message"].as_str().unwrap_or("Lỗi").to_string();
                        append_log(&dir, &conv, &json!({ "kind": "error", "text": s }));
                        emit(&app, &conv, json!({ "k": "error", "text": s }));
                    }
                }
                "turn.completed" => {
                    let u = &o["usage"];
                    let meta = format!("{} token vào · {} token ra", u["input_tokens"].as_u64().unwrap_or(0), u["output_tokens"].as_u64().unwrap_or(0));
                    append_log(&dir, &conv, &json!({ "kind": "meta", "text": meta }));
                    emit(&app, &conv, json!({ "k": "meta", "text": meta }));
                }
                "turn.failed" | "error" => {
                    let s = o["error"]["message"].as_str().or(o["message"].as_str()).unwrap_or("Codex báo lỗi").to_string();
                    append_log(&dir, &conv, &json!({ "kind": "error", "text": s }));
                    emit(&app, &conv, json!({ "k": "error", "text": s }));
                }
                _ => {}
            }
        }
        let code = wait_child(&child);
        std::thread::sleep(std::time::Duration::from_millis(50));
        let err = stderr.lock().unwrap().clone();
        finish(&app, &dir, &conv, code, err, last_text);
    });
    Ok(())
}

// ------------------------------------------------------------------ quyền, dừng
#[tauri::command]
pub fn chat_permission(app: AppHandle, chats: State<'_, Chats>, conv: String, id: String, behavior: String, always: bool) -> Result<(), String> {
    let map = chats.running.lock().unwrap();
    let r = map.get(&conv).ok_or("Hội thoại đã dừng.")?;
    let (tool, input) = r.pending.lock().unwrap().remove(&id).ok_or("Yêu cầu đã được trả lời.")?;
    if behavior == "allow" && always {
        chats.always.lock().unwrap().insert(perm_key(&tool, &input));
    }
    let response = if behavior == "allow" {
        json!({ "behavior": "allow", "updatedInput": input })
    } else {
        json!({ "behavior": "deny", "message": "Người dùng đã từ chối trong OfficeLLM. Đừng thử cách khác để vượt qua; hãy hỏi người dùng." })
    };
    if let Some(si) = r.stdin.lock().unwrap().as_mut() {
        let msg = json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": response } });
        writeln!(si, "{msg}").map_err(|e| e.to_string())?;
    }
    emit(&app, &conv, json!({ "k": "permission_resolved", "id": id, "behavior": behavior, "always": always }));
    Ok(())
}

#[tauri::command]
pub fn chat_stop(chats: State<'_, Chats>, conv: String) {
    if let Some(r) = chats.running.lock().unwrap().get(&conv) {
        r.stdin.lock().unwrap().take();
        let _ = r.child.lock().unwrap().kill();
    }
}

#[tauri::command]
pub fn chat_running(chats: State<'_, Chats>) -> Vec<String> {
    chats.running.lock().unwrap().keys().cloned().collect()
}
