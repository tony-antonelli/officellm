use serde_json::{json, Value};
use std::sync::Arc;

use super::process::spawn;
use super::{detect, file_ref_line, Step};
use crate::domain::catalog::{Access, LlmInfo, ModelChoice, RuntimeChoices, TurnOptions};
use crate::domain::chat::{ChatEvent, Usage};
use crate::error::AppResult;
use crate::ports::{AgentRuntime, ToolServer, TurnHandle, TurnRequest, TurnSink};
use crate::shared::head;

const ID: &str = "gemini";
const MAX_RESULT_TEXT: usize = 6000;
const SETTINGS_ENV: &str = "GEMINI_CLI_SYSTEM_DEFAULTS_PATH";
const PROJECT_SHELL: [&str; 22] = [
    "tectonic",
    "latexmk",
    "typst",
    "pandoc",
    "ls",
    "cat",
    "head",
    "tail",
    "wc",
    "grep",
    "find",
    "mkdir",
    "plantuml",
    "dot",
    "mmdc",
    "python3",
    "python",
    "java",
    "node",
    "magick",
    "rsvg-convert",
    "pdftoppm",
];
const MODELS: [(&str, &str); 2] = [
    ("gemini-2.5-pro", "Gemini 2.5 Pro"),
    ("gemini-2.5-flash", "Gemini 2.5 Flash"),
];

pub struct Gemini;

pub(crate) fn settings_path(t: &ToolServer) -> std::path::PathBuf {
    t.config.with_file_name("gemini-settings.json")
}

fn approval(access: Option<Access>) -> &'static str {
    match access {
        Some(Access::Plan) => "default",
        Some(Access::Full) => "yolo",
        _ => "auto_edit",
    }
}

fn option_args(o: &TurnOptions) -> Vec<String> {
    let mut a = vec!["--approval-mode".into(), approval(o.access).into()];
    if let Some(m) = &o.model {
        a.extend(["-m".into(), m.clone()]);
    }
    a
}

fn args(turn: &TurnRequest) -> Vec<String> {
    let mut a: Vec<String> = vec!["-o".into(), "stream-json".into()];
    a.extend(option_args(&turn.options));
    for d in &turn.extra_dirs {
        a.extend([
            "--include-directories".into(),
            d.to_string_lossy().to_string(),
        ]);
    }
    if !matches!(turn.options.access, Some(Access::Plan) | Some(Access::Full)) {
        let dirs = turn
            .extra_dirs
            .iter()
            .map(|d| d.to_string_lossy().to_string());
        let allowed = PROJECT_SHELL
            .iter()
            .map(|c| c.to_string())
            .chain(dirs.flat_map(|d| [format!("\"{d}"), d]));
        for c in allowed {
            a.extend(["--allowed-tools".into(), format!("run_shell_command({c})")]);
        }
    }
    if !turn.session.is_empty() {
        a.extend(["--resume".into(), turn.session.clone()]);
    }
    a
}

impl AgentRuntime for Gemini {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self) -> LlmInfo {
        detect(
            ID,
            "Gemini CLI",
            &tr!(
                "Chạy npm install -g @google/gemini-cli (hoặc brew install gemini-cli), rồi chạy gemini một lần để đăng nhập bằng Google",
                "Run npm install -g @google/gemini-cli (or brew install gemini-cli), then run gemini once to sign in with Google"
            ),
            true,
        )
    }

    fn choices(&self) -> RuntimeChoices {
        RuntimeChoices {
            models: MODELS
                .iter()
                .map(|(id, name)| ModelChoice {
                    id: id.to_string(),
                    name: name.to_string(),
                    efforts: vec![],
                })
                .collect(),
            efforts: vec![],
            access: vec![Access::Plan, Access::Edit, Access::Full],
            default_access: Some(Access::Edit),
        }
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = super::locate(ID).ok_or(tr!(
            "Chưa tìm thấy Gemini CLI trên máy. Cài Gemini CLI rồi mở lại OfficeLLM.",
            "The gemini command was not found. Install Gemini CLI, then reopen OfficeLLM."
        ))?;
        let mut env = turn.env.clone();
        if let Some(t) = &turn.tools {
            let p = settings_path(t);
            if p.is_file() {
                env.push((SETTINGS_ENV.into(), p.to_string_lossy().to_string()));
            }
        }
        let refs: Vec<String> = turn
            .files
            .iter()
            .map(|f| file_ref_line(&f.name, &f.path))
            .collect();
        let body = if refs.is_empty() {
            turn.text.clone()
        } else {
            format!("{}\n\n{}", refs.join("\n"), turn.text)
        };
        let proc = spawn(&bin, &args(&turn), &turn.dir, &env)?;
        proc.send(&body, true)?;
        let mut parser = Parser::default();
        Ok(proc.run(sink, None, move |v, _| parser.line(v)))
    }
}

pub(crate) fn tool(name: &str, p: &Value) -> (String, Value) {
    let s = |k: &str| p[k].clone();
    let (n, input) = match name {
        "run_shell_command" => (
            "Bash",
            json!({ "command": s("command"), "description": s("description") }),
        ),
        "read_file" | "read_many_files" => (
            "Read",
            json!({ "file_path": p.get("file_path").or(p.get("absolute_path")).cloned().unwrap_or(Value::Null) }),
        ),
        "write_file" => (
            "Write",
            json!({ "file_path": s("file_path"), "content": s("content") }),
        ),
        "replace" => (
            "Edit",
            json!({ "file_path": s("file_path"), "old_string": s("old_string"), "new_string": s("new_string") }),
        ),
        "glob" => (
            "Glob",
            json!({ "pattern": s("pattern"), "path": s("dir_path") }),
        ),
        "search_file_content" | "grep" => (
            "Grep",
            json!({ "pattern": s("pattern"), "path": s("dir_path") }),
        ),
        "list_directory" => (
            "Bash",
            json!({ "command": format!("ls {}", p["dir_path"].as_str().or(p["path"].as_str()).unwrap_or(".")), "description": "" }),
        ),
        "google_web_search" => ("WebSearch", json!({ "query": s("query") })),
        "web_fetch" => (
            "WebFetch",
            json!({ "url": s("url"), "prompt": s("prompt") }),
        ),
        "write_todos" => {
            let todos: Vec<Value> = p["todos"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|x| json!({ "content": x["description"], "status": x["status"] }))
                .collect();
            ("TodoWrite", json!({ "todos": todos }))
        }
        _ => return (name.to_string(), p.clone()),
    };
    (n.to_string(), input)
}

#[derive(Default)]
pub(super) struct Parser {
    streaming: bool,
}

impl Parser {
    fn end_text(&mut self, out: &mut Vec<Step>) {
        if self.streaming {
            out.push(Step::Event(ChatEvent::TextEnd));
            self.streaming = false;
        }
    }

    pub fn line(&mut self, o: &Value) -> Vec<Step> {
        let ev = |e: ChatEvent| Step::Event(e);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let mut out = vec![];
        match o["type"].as_str().unwrap_or("") {
            "init" => {
                if let Some(id) = o["session_id"].as_str() {
                    out.push(ev(ChatEvent::Session { id: id.into() }));
                }
            }
            "message" if o["role"] == "assistant" => {
                let t = text(&o["content"]);
                if o["delta"].as_bool().unwrap_or(false) {
                    if !self.streaming {
                        self.streaming = true;
                        out.push(ev(ChatEvent::TextStart));
                    }
                    out.push(ev(ChatEvent::TextDelta { text: t }));
                } else {
                    self.end_text(&mut out);
                    out.push(ev(ChatEvent::Assistant { text: t }));
                }
            }
            "tool_use" => {
                self.end_text(&mut out);
                let (name, input) = tool(o["tool_name"].as_str().unwrap_or(""), &o["parameters"]);
                out.push(ev(ChatEvent::Tool {
                    id: text(&o["tool_id"]),
                    name,
                    input,
                }));
            }
            "tool_result" => {
                self.end_text(&mut out);
                let is_error = o["status"] == "error";
                let body = if is_error {
                    o["error"]["message"]
                        .as_str()
                        .or(o["output"].as_str())
                        .unwrap_or("")
                } else {
                    o["output"].as_str().unwrap_or("")
                };
                out.push(ev(ChatEvent::ToolResult {
                    id: text(&o["tool_id"]),
                    text: head(body, MAX_RESULT_TEXT),
                    is_error,
                    images: vec![],
                }));
            }
            "error" if o["severity"] != "warning" => {
                self.end_text(&mut out);
                out.push(ev(ChatEvent::Error {
                    text: text(&o["message"]),
                }));
            }
            "result" => {
                self.end_text(&mut out);
                let st = &o["stats"];
                let n = |k: &str| st[k].as_u64().unwrap_or(0);
                let usage = Usage {
                    input: n("input_tokens"),
                    cache_read: n("cached"),
                    cache_write: 0,
                    output: n("output_tokens"),
                };
                let dur = st["duration_ms"]
                    .as_f64()
                    .map(|d| format!("{:.0} s", d / 1000.0));
                let tokens = (!usage.is_empty()).then(|| usage.label());
                let meta = [dur, tokens]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                out.push(ev(ChatEvent::Meta { text: meta }));
                if !usage.is_empty() {
                    out.push(ev(ChatEvent::Usage(usage)));
                }
                if o["status"] == "error" {
                    out.push(ev(ChatEvent::Error {
                        text: o["error"]["message"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| tr!("Gemini báo lỗi", "Gemini reported an error")),
                    }));
                }
            }
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_map_to_gemini_flags() {
        assert_eq!(
            option_args(&TurnOptions {
                model: Some("gemini-2.5-pro".into()),
                effort: None,
                access: Some(Access::Plan),
            }),
            ["--approval-mode", "default", "-m", "gemini-2.5-pro"]
        );
        assert_eq!(
            option_args(&TurnOptions::default()),
            ["--approval-mode", "auto_edit"]
        );
    }

    #[test]
    fn edit_allows_project_commands_only() {
        let mut t = TurnRequest {
            dir: "/p".into(),
            session: String::new(),
            text: String::new(),
            files: vec![],
            extra_dirs: vec!["/plugins/uml".into()],
            system_note: String::new(),
            env: vec![],
            options: Default::default(),
            tools: None,
            learn: false,
        };
        let has =
            |a: &[String], v: &str| a.windows(2).any(|w| w[0] == "--allowed-tools" && w[1] == v);
        let edit = args(&t);
        assert!(has(&edit, "run_shell_command(tectonic)"));
        assert!(has(&edit, "run_shell_command(/plugins/uml)"));
        assert!(has(&edit, "run_shell_command(\"/plugins/uml)"));
        assert!(!edit
            .iter()
            .any(|x| x.contains("run_shell_command(rm") || x.contains("run_shell_command(curl")));
        for access in [Access::Plan, Access::Full] {
            t.options.access = Some(access);
            assert!(!args(&t).contains(&"--allowed-tools".to_string()));
        }
    }

    #[test]
    fn streams_text_then_tool_then_result() {
        let mut p = Parser::default();
        assert_eq!(
            p.line(&json!({ "type": "init", "session_id": "s1", "model": "m" })),
            vec![Step::Event(ChatEvent::Session { id: "s1".into() })]
        );
        let a = p.line(
            &json!({ "type": "message", "role": "assistant", "content": "Hi", "delta": true }),
        );
        assert_eq!(
            a,
            vec![
                Step::Event(ChatEvent::TextStart),
                Step::Event(ChatEvent::TextDelta { text: "Hi".into() })
            ]
        );
        let t = p.line(&json!({ "type": "tool_use", "tool_name": "run_shell_command", "tool_id": "t1", "parameters": { "command": "ls" } }));
        assert!(matches!(&t[0], Step::Event(ChatEvent::TextEnd)));
        assert!(matches!(&t[1], Step::Event(ChatEvent::Tool { name, .. }) if name == "Bash"));
        let r = p.line(&json!({ "type": "tool_result", "tool_id": "t1", "status": "error", "error": { "message": "nope" } }));
        assert_eq!(
            r,
            vec![Step::Event(ChatEvent::ToolResult {
                id: "t1".into(),
                text: "nope".into(),
                is_error: true,
                images: vec![]
            })]
        );
        let done = p.line(&json!({ "type": "result", "status": "success", "stats": { "input_tokens": 10, "output_tokens": 2, "cached": 4, "duration_ms": 3000 } }));
        assert!(
            matches!(&done[1], Step::Event(ChatEvent::Usage(u)) if u.input == 10 && u.cache_read == 4)
        );
    }

    #[test]
    fn user_messages_and_warnings_are_ignored() {
        let mut p = Parser::default();
        assert!(p
            .line(&json!({ "type": "message", "role": "user", "content": "x" }))
            .is_empty());
        assert!(p
            .line(&json!({ "type": "error", "severity": "warning", "message": "slow" }))
            .is_empty());
    }
}
