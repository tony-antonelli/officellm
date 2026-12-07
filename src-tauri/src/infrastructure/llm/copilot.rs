use serde_json::{json, Value};
use std::sync::Arc;

use super::process::spawn;
use super::{detect, file_ref_line, Step};
use crate::domain::catalog::{Access, LlmInfo, RuntimeChoices, TurnOptions};
use crate::domain::chat::{ChatEvent, RISKY_COMMANDS, RISKY_GIT};
use crate::error::AppResult;
use crate::ports::{AgentRuntime, ToolServer, TurnHandle, TurnRequest, TurnSink, TOOL_SERVER_NAME};
use crate::shared::head;

const ID: &str = "copilot";
const MAX_RESULT_TEXT: usize = 6000;
const EDIT_TOOLS: [&str; 2] = ["write", "shell"];
const HIDDEN: [&str; 1] = ["report_intent"];

pub struct Copilot;

pub(crate) fn mcp_path(t: &ToolServer) -> std::path::PathBuf {
    t.config.with_file_name("mcp-copilot.json")
}

fn option_args(o: &TurnOptions, tools: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    match o.access {
        Some(Access::Full) => a.push("--allow-all".into()),
        Some(Access::Plan) => {
            a.extend([
                "--deny-tool".into(),
                "write".into(),
                "--deny-tool".into(),
                "shell".into(),
            ]);
        }
        _ => {
            for t in EDIT_TOOLS {
                a.extend(["--allow-tool".into(), t.into()]);
            }
            for c in RISKY_COMMANDS {
                a.extend(["--deny-tool".into(), format!("shell({c})")]);
            }
            for g in RISKY_GIT {
                a.extend(["--deny-tool".into(), format!("shell(git {g})")]);
            }
            if tools {
                a.extend(["--allow-tool".into(), TOOL_SERVER_NAME.into()]);
            }
        }
    }
    if let Some(m) = &o.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &o.effort {
        a.extend(["--reasoning-effort".into(), e.clone()]);
    }
    a
}

fn args(turn: &TurnRequest) -> Vec<String> {
    let mut a: Vec<String> = [
        "--output-format",
        "json",
        "--stream",
        "on",
        "--disable-client-telemetry",
        "--disable-builtin-mcps",
    ]
    .map(String::from)
    .to_vec();
    let tools = turn.tools.as_ref().map(mcp_path).filter(|p| p.is_file());
    a.extend(option_args(&turn.options, tools.is_some()));
    if let Some(p) = tools {
        a.extend([
            "--additional-mcp-config".into(),
            format!("@{}", p.display()),
        ]);
    }
    for d in turn.extra_dirs.iter().filter(|d| d.is_dir()) {
        a.extend(["--add-dir".into(), d.to_string_lossy().to_string()]);
    }
    if !turn.session.is_empty() {
        a.push(format!("--resume={}", turn.session));
    }
    a
}

impl AgentRuntime for Copilot {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self) -> LlmInfo {
        let mut info = detect(
            ID,
            "GitHub Copilot",
            &tr!(
                "Bấm Kết nối để app tự cài và đăng nhập GitHub, hoặc chạy winget install GitHub.Copilot (Windows) hay npm install -g @github/copilot rồi copilot login",
                "Click Connect to let the app install it and sign in to GitHub, or run winget install GitHub.Copilot (Windows) or npm install -g @github/copilot, then copilot login"
            ),
            true,
        );
        if !info.available && super::vscode_copilot_installed() {
            info.notice = tr!(
                "Máy có Copilot trong VS Code, nhưng extension đó không kèm Copilot CLI mà OfficeLLM cần. Bấm Kết nối GitHub Copilot để app tự cài CLI, hoặc chạy winget install GitHub.Copilot (Windows) hay npm install -g @github/copilot, rồi bấm Kiểm tra lại.",
                "Copilot in VS Code was found, but the extension does not include the Copilot CLI that OfficeLLM needs. Click Connect GitHub Copilot to install the CLI, or run winget install GitHub.Copilot (Windows) or npm install -g @github/copilot, then press Check again."
            );
        }
        info
    }

    fn choices(&self) -> RuntimeChoices {
        RuntimeChoices {
            models: vec![],
            efforts: ["low", "medium", "high", "xhigh"]
                .map(String::from)
                .to_vec(),
            access: vec![Access::Plan, Access::Edit, Access::Full],
            default_access: Some(Access::Edit),
        }
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = super::locate(ID).ok_or(tr!(
            "Chưa tìm thấy GitHub Copilot CLI trên máy (extension Copilot của VS Code không đủ). Vào Cài đặt > AI trên máy và bấm Kết nối GitHub Copilot, hoặc chạy winget install GitHub.Copilot hay npm install -g @github/copilot.",
            "The GitHub Copilot CLI was not found (the VS Code Copilot extension is not enough). Open Settings > AI providers and click Connect GitHub Copilot, or run winget install GitHub.Copilot or npm install -g @github/copilot."
        ))?;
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
        let proc = spawn(&bin, &args(&turn), &turn.dir, &turn.env)?;
        proc.send(&body, true)?;
        let mut parser = Parser::default();
        Ok(proc.run(sink, None, move |v, _| parser.line(v)))
    }
}

fn tool(name: &str, p: &Value) -> (String, Value) {
    let s = |k: &str| p[k].clone();
    let (n, input) = match name {
        "bash" | "shell" | "powershell" => (
            "Bash",
            json!({ "command": s("command"), "description": s("description") }),
        ),
        "view" => ("Read", json!({ "file_path": s("path") })),
        "create" => (
            "Write",
            json!({ "file_path": s("path"), "content": s("file_text") }),
        ),
        "edit" | "str_replace" => (
            "Edit",
            json!({ "file_path": s("path"), "old_string": s("old_str"), "new_string": s("new_str") }),
        ),
        "glob" => (
            "Glob",
            json!({ "pattern": s("pattern"), "path": s("path") }),
        ),
        "grep" => (
            "Grep",
            json!({ "pattern": s("pattern"), "path": s("path") }),
        ),
        "web_fetch" => ("WebFetch", json!({ "url": s("url") })),
        _ => return (name.to_string(), p.clone()),
    };
    (n.to_string(), input)
}

#[derive(Default)]
pub(super) struct Parser {
    streaming: Option<String>,
    thinking: bool,
    hidden: std::collections::HashSet<String>,
}

impl Parser {
    fn end(&mut self, out: &mut Vec<Step>) {
        if self.streaming.take().is_some() {
            out.push(Step::Event(ChatEvent::TextEnd));
        }
        if std::mem::take(&mut self.thinking) {
            out.push(Step::Event(ChatEvent::ThinkingEnd));
        }
    }

    pub fn line(&mut self, o: &Value) -> Vec<Step> {
        let ev = |e: ChatEvent| Step::Event(e);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let d = &o["data"];
        let mut out = vec![];
        match o["type"].as_str().unwrap_or("") {
            "assistant.reasoning_delta" => {
                if !self.thinking {
                    self.thinking = true;
                    out.push(ev(ChatEvent::ThinkingStart));
                }
                out.push(ev(ChatEvent::ThinkingDelta {
                    text: text(&d["deltaContent"]),
                }));
            }
            "assistant.message_delta" => {
                if std::mem::take(&mut self.thinking) {
                    out.push(ev(ChatEvent::ThinkingEnd));
                }
                let id = text(&d["messageId"]);
                if self.streaming.as_deref() != Some(id.as_str()) {
                    self.end(&mut out);
                    self.streaming = Some(id);
                    out.push(ev(ChatEvent::TextStart));
                }
                out.push(ev(ChatEvent::TextDelta {
                    text: text(&d["deltaContent"]),
                }));
            }
            "assistant.message" => {
                let streamed =
                    self.streaming.as_deref() == Some(d["messageId"].as_str().unwrap_or(""));
                self.end(&mut out);
                let content = text(&d["content"]);
                if !streamed && !content.is_empty() {
                    out.push(ev(ChatEvent::Assistant { text: content }));
                }
            }
            "tool.execution_start" => {
                self.end(&mut out);
                let id = text(&d["toolCallId"]);
                let raw = d["toolName"].as_str().unwrap_or("");
                if HIDDEN.contains(&raw) {
                    self.hidden.insert(id);
                } else {
                    let (name, input) = tool(raw, &d["arguments"]);
                    out.push(ev(ChatEvent::Tool { id, name, input }));
                }
            }
            "tool.execution_complete" => {
                let id = text(&d["toolCallId"]);
                if !self.hidden.remove(&id) {
                    let ok = d["success"].as_bool().unwrap_or(true);
                    let body = if ok {
                        d["result"]["content"].as_str().unwrap_or("")
                    } else {
                        d["error"]["message"]
                            .as_str()
                            .or(d["error"].as_str())
                            .or(d["result"]["content"].as_str())
                            .unwrap_or("")
                    };
                    out.push(ev(ChatEvent::ToolResult {
                        id,
                        text: head(body, MAX_RESULT_TEXT),
                        is_error: !ok,
                        images: vec![],
                    }));
                }
            }
            "session.error" => {
                self.end(&mut out);
                out.push(ev(ChatEvent::Error {
                    text: d["message"]
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| tr!("Copilot báo lỗi", "Copilot reported an error")),
                }));
            }
            "result" => {
                self.end(&mut out);
                if let Some(id) = o["sessionId"].as_str() {
                    out.push(ev(ChatEvent::Session { id: id.into() }));
                }
                let u = &o["usage"];
                let dur = u["sessionDurationMs"]
                    .as_f64()
                    .map(|d| format!("{:.0} s", d / 1000.0));
                let premium = u["premiumRequests"]
                    .as_f64()
                    .map(|n| tr!("{} lượt premium", "{} premium requests", n));
                let meta = [dur, premium]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                out.push(ev(ChatEvent::Meta { text: meta }));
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
    fn access_maps_to_tool_permissions() {
        let plan = option_args(
            &TurnOptions {
                access: Some(Access::Plan),
                ..Default::default()
            },
            true,
        );
        assert_eq!(plan, ["--deny-tool", "write", "--deny-tool", "shell"]);
        let full = option_args(
            &TurnOptions {
                access: Some(Access::Full),
                effort: Some("high".into()),
                ..Default::default()
            },
            false,
        );
        assert_eq!(full, ["--allow-all", "--reasoning-effort", "high"]);
        let edit = option_args(&TurnOptions::default(), true);
        assert!(edit.windows(2).any(|w| w == ["--allow-tool", "write"]));
        assert!(edit
            .windows(2)
            .any(|w| w == ["--allow-tool", TOOL_SERVER_NAME]));
        assert!(!edit.contains(&"--allow-all".to_string()));
        assert!(edit.windows(2).any(|w| w == ["--allow-tool", "shell"]));
        assert!(edit.windows(2).any(|w| w == ["--deny-tool", "shell(sudo)"]));
        assert!(edit
            .windows(2)
            .any(|w| w == ["--deny-tool", "shell(git push)"]));
        assert!(!edit
            .iter()
            .any(|x| x.contains("all-paths") || x.contains("all-urls")));
    }

    #[test]
    fn streams_message_and_tools() {
        let mut p = Parser::default();
        let start = p.line(&json!({ "type": "tool.execution_start", "data": { "toolCallId": "t1", "toolName": "create", "arguments": { "path": "/a/b.txt", "file_text": "hi" } } }));
        assert!(
            matches!(&start[..], [Step::Event(ChatEvent::Tool { name, input, .. })] if name == "Write" && input["file_path"] == "/a/b.txt")
        );
        let done = p.line(&json!({ "type": "tool.execution_complete", "data": { "toolCallId": "t1", "success": true, "result": { "content": "ok" } } }));
        assert!(matches!(
            &done[..],
            [Step::Event(ChatEvent::ToolResult {
                is_error: false,
                ..
            })]
        ));
        let d = p.line(&json!({ "type": "assistant.message_delta", "data": { "messageId": "m", "deltaContent": "Xong" } }));
        assert_eq!(
            d,
            vec![
                Step::Event(ChatEvent::TextStart),
                Step::Event(ChatEvent::TextDelta {
                    text: "Xong".into()
                })
            ]
        );
        let m = p.line(&json!({ "type": "assistant.message", "data": { "messageId": "m", "content": "Xong" } }));
        assert_eq!(m, vec![Step::Event(ChatEvent::TextEnd)]);
        let r = p.line(&json!({ "type": "result", "sessionId": "s", "usage": { "premiumRequests": 1, "sessionDurationMs": 4000 } }));
        assert_eq!(r[0], Step::Event(ChatEvent::Session { id: "s".into() }));
    }

    #[test]
    fn hides_intent_reports_and_keeps_unstreamed_text() {
        let mut p = Parser::default();
        assert!(p.line(&json!({ "type": "tool.execution_start", "data": { "toolCallId": "i", "toolName": "report_intent", "arguments": {} } })).is_empty());
        assert!(p.line(&json!({ "type": "tool.execution_complete", "data": { "toolCallId": "i", "success": true } })).is_empty());
        assert_eq!(
            p.line(&json!({ "type": "assistant.message", "data": { "messageId": "x", "content": "ok" } })),
            vec![Step::Event(ChatEvent::Assistant { text: "ok".into() })]
        );
    }

    #[test]
    fn missing_dirs_are_not_passed_to_add_dir() {
        let here = std::env::temp_dir();
        let gone = here
            .join("officellm-missing")
            .join(".officellm/attachments");
        let turn = TurnRequest {
            dir: here.clone(),
            session: String::new(),
            text: String::new(),
            files: vec![],
            extra_dirs: vec![gone, here.clone()],
            system_note: String::new(),
            env: vec![],
            options: TurnOptions::default(),
            tools: None,
            learn: false,
        };
        let a = args(&turn);
        let dirs: Vec<&String> = a
            .iter()
            .zip(a.iter().skip(1))
            .filter(|(k, _)| *k == "--add-dir")
            .map(|(_, v)| v)
            .collect();
        assert_eq!(dirs, vec![&here.to_string_lossy().to_string()]);
    }
}
