use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

use super::process::spawn;
use super::{detect, file_ref_line, Step};
use crate::domain::catalog::{Access, LlmInfo, ModelChoice, RuntimeChoices, TurnOptions};
use crate::domain::chat::{ChatEvent, Usage};
use crate::error::AppResult;
use crate::ports::{
    AgentRuntime, ToolServer, TurnHandle, TurnRequest, TurnSink, TOOL_SERVER_NAME, TOOL_TOKEN_ENV,
};
use crate::shared::{head, now_ms};

const ID: &str = "codex";
const MAX_RESULT_TEXT: usize = 6000;

pub struct Codex;

fn sandbox(access: Option<Access>) -> &'static str {
    match access {
        Some(Access::Plan) => "read-only",
        Some(Access::Full) => "danger-full-access",
        _ => "workspace-write",
    }
}

fn option_args(o: &TurnOptions) -> Vec<String> {
    let mut a = vec![
        "-c".into(),
        format!("sandbox_mode=\"{}\"", sandbox(o.access)),
    ];
    if let Some(m) = &o.model {
        a.extend(["-m".into(), m.clone()]);
    }
    if let Some(e) = &o.effort {
        a.extend(["-c".into(), format!("model_reasoning_effort=\"{e}\"")]);
    }
    a
}

pub(crate) fn tool_args(t: Option<&ToolServer>) -> Vec<String> {
    let Some(t) = t else {
        return vec![];
    };
    vec![
        "-c".into(),
        format!("mcp_servers.{TOOL_SERVER_NAME}.url=\"{}\"", t.url),
        "-c".into(),
        format!("mcp_servers.{TOOL_SERVER_NAME}.bearer_token_env_var=\"{TOOL_TOKEN_ENV}\""),
        "-c".into(),
        format!("mcp_servers.{TOOL_SERVER_NAME}.default_tools_approval_mode=\"approve\""),
    ]
}

fn parse_models(raw: &str) -> Vec<ModelChoice> {
    let v: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    v["models"]
        .as_array()
        .map(|ms| {
            ms.iter()
                .filter(|m| m["visibility"].as_str().unwrap_or("list") == "list")
                .filter_map(|m| {
                    let id = m["slug"].as_str().or(m["id"].as_str())?;
                    Some(ModelChoice {
                        id: id.to_string(),
                        name: m["display_name"].as_str().unwrap_or(id).to_string(),
                        efforts: m["supported_reasoning_levels"]
                            .as_array()
                            .map(|l| {
                                l.iter()
                                    .filter_map(|x| x["effort"].as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn models(bin: &std::path::Path) -> Vec<ModelChoice> {
    static SEEN: std::sync::OnceLock<std::sync::Mutex<Option<Vec<ModelChoice>>>> =
        std::sync::OnceLock::new();
    let seen = SEEN.get_or_init(Default::default);
    if let Some(v) = seen.lock().unwrap().clone() {
        return v;
    }
    let found = super::super::system::command(bin)
        .args(["debug", "models"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| parse_models(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    *seen.lock().unwrap() = Some(found.clone());
    found
}

impl AgentRuntime for Codex {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self) -> LlmInfo {
        let mut info = detect(
            ID,
            "Codex",
            &tr!(
                "Cài app ChatGPT (có sẵn Codex) và đăng nhập, hoặc chạy npm install -g @openai/codex rồi chạy codex một lần để đăng nhập",
                "Install the ChatGPT app (it ships Codex) and sign in, or run npm install -g @openai/codex, then run codex once to sign in"
            ),
            true,
        );
        if !info.available && super::codex_app_installed() {
            info.notice = tr!(
                "Máy có app Codex, nhưng Windows không cho app khác chạy lệnh codex nằm trong đó. Mở app Codex một lần rồi bấm Kiểm tra lại; nếu vẫn chưa thấy, bấm Kết nối ChatGPT để app tự cài Codex CLI (không cần Terminal), hoặc chạy npm install -g @openai/codex.",
                "The Codex app is installed, but Windows does not let other apps run the codex command inside it. Open the Codex app once, then press Check again. If it is still missing, click Connect ChatGPT to install the Codex CLI (no Terminal needed), or run npm install -g @openai/codex."
            );
        }
        info
    }

    fn choices(&self) -> RuntimeChoices {
        let models = super::locate(ID).map(|b| models(&b)).unwrap_or_default();
        RuntimeChoices {
            models,
            efforts: ["low", "medium", "high", "xhigh"]
                .map(String::from)
                .to_vec(),
            access: vec![Access::Plan, Access::Edit, Access::Full],
            default_access: Some(Access::Edit),
        }
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = super::locate(ID).ok_or(tr!(
            "Chưa tìm thấy lệnh codex trên máy (app Codex trên Windows không cho app khác dùng lệnh này). Vào Cài đặt > AI trên máy và bấm Kết nối ChatGPT, hoặc chạy npm install -g @openai/codex.",
            "The codex command was not found (the Codex app on Windows does not share it with other apps). Open Settings > AI providers and click Connect ChatGPT, or run npm install -g @openai/codex."
        ))?;
        let mut args: Vec<String> = vec!["exec".into()];
        if !turn.session.is_empty() {
            args.extend(["resume".into(), turn.session.clone()]);
        }
        args.extend(["--json", "--skip-git-repo-check"].map(String::from));
        args.extend(option_args(&turn.options));
        args.extend(tool_args(turn.tools.as_ref()));
        let mut env = turn.env.clone();
        if let Some(t) = &turn.tools {
            env.push((TOOL_TOKEN_ENV.into(), t.token.clone()));
        }
        let mut refs = vec![];
        for f in &turn.files {
            if f.is_image() {
                args.extend(["-i".into(), f.path.clone()]);
            } else {
                refs.push(file_ref_line(&f.name, &f.path));
            }
        }
        args.push("-".into());
        let body = if refs.is_empty() {
            turn.text.clone()
        } else {
            format!("{}\n\n{}", refs.join("\n"), turn.text)
        };

        let proc = spawn(&bin, &args, &turn.dir, &env)?;
        proc.send(&body, true)?;
        let mut parser = Parser::new(&format!("codex-{}", now_ms()));
        Ok(proc.run(sink, None, move |v, _| parser.line(v)))
    }
}

pub(super) struct Parser {
    prefix: String,
    started: HashSet<String>,
}

impl Parser {
    pub fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.into(),
            started: HashSet::new(),
        }
    }

    pub fn line(&mut self, o: &Value) -> Vec<Step> {
        let ev = |e: ChatEvent| Step::Event(e);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        match o["type"].as_str().unwrap_or("") {
            "thread.started" => o["thread_id"]
                .as_str()
                .map(|id| vec![ev(ChatEvent::Session { id: id.into() })])
                .unwrap_or_default(),
            "item.started" | "item.updated" | "item.completed" => {
                let done = o["type"] == "item.completed";
                let it = &o["item"];
                let kind = it["type"].as_str().unwrap_or("");
                let mut out = vec![];
                if let Some((name, input)) = as_tool(kind, it) {
                    let id = format!("{}-{}", self.prefix, text(&it["id"]));
                    if self.started.insert(id.clone()) || kind == "todo_list" {
                        out.push(ev(ChatEvent::Tool {
                            id: id.clone(),
                            name: name.into(),
                            input,
                        }));
                    }
                    if done && kind != "todo_list" {
                        let is_error = it["exit_code"].as_i64().map(|c| c != 0).unwrap_or(false)
                            || it["status"] == "failed";
                        out.push(ev(ChatEvent::ToolResult {
                            id,
                            text: head(
                                it["aggregated_output"].as_str().unwrap_or(""),
                                MAX_RESULT_TEXT,
                            ),
                            is_error,
                            images: vec![],
                        }));
                    }
                } else if done {
                    match kind {
                        "agent_message" => out.push(ev(ChatEvent::Assistant {
                            text: text(&it["text"]),
                        })),
                        "reasoning" => out.push(ev(ChatEvent::Thinking {
                            text: text(&it["text"]),
                        })),
                        "error" => out.push(ev(ChatEvent::Error {
                            text: it["message"]
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| tr!("Lỗi", "Error")),
                        })),
                        _ => {}
                    }
                }
                out
            }
            "turn.completed" => {
                let n = |k: &str| o["usage"][k].as_u64().unwrap_or(0);
                let usage = Usage {
                    input: n("input_tokens"),
                    cache_read: n("cached_input_tokens"),
                    cache_write: 0,
                    output: n("output_tokens"),
                };
                vec![
                    ev(ChatEvent::Meta {
                        text: usage.label(),
                    }),
                    ev(ChatEvent::Usage(usage)),
                ]
            }
            "turn.failed" | "error" => {
                let msg = o["error"]["message"]
                    .as_str()
                    .or(o["message"].as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| tr!("Codex báo lỗi", "Codex reported an error"));
                vec![ev(ChatEvent::Error { text: msg })]
            }
            _ => vec![],
        }
    }
}

fn as_tool(kind: &str, it: &Value) -> Option<(&'static str, Value)> {
    Some(match kind {
        "command_execution" => (
            "Bash",
            json!({ "command": it["command"], "description": "" }),
        ),
        "file_change" => ("Edit", json!({ "changes": it["changes"] })),
        "mcp_tool_call" => (
            "MCP",
            json!({ "server": it["server"], "tool": it["tool"], "arguments": it["arguments"] }),
        ),
        "web_search" => ("WebSearch", json!({ "query": it["query"] })),
        "todo_list" => {
            let todos: Vec<Value> = it["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|x| json!({ "content": x["text"], "status": if x["completed"].as_bool().unwrap_or(false) { "completed" } else { "pending" } }))
                .collect();
            ("TodoWrite", json!({ "todos": todos }))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_server_goes_in_config_without_the_token() {
        assert!(tool_args(None).is_empty());
        let t = ToolServer {
            url: "http://127.0.0.1:9/mcp".into(),
            token: "secret".into(),
            config: "/x".into(),
        };
        let a = tool_args(Some(&t));
        assert_eq!(a[1], "mcp_servers.officellm.url=\"http://127.0.0.1:9/mcp\"");
        assert_eq!(
            a[3],
            "mcp_servers.officellm.bearer_token_env_var=\"OFFICELLM_MCP_TOKEN\""
        );
        assert!(!a.iter().any(|x| x.contains("secret")));
    }

    #[test]
    fn options_map_to_codex_flags() {
        let a = option_args(&TurnOptions {
            model: Some("gpt-6-luna".into()),
            effort: Some("high".into()),
            access: Some(Access::Plan),
        });
        assert_eq!(
            a,
            [
                "-c",
                "sandbox_mode=\"read-only\"",
                "-m",
                "gpt-6-luna",
                "-c",
                "model_reasoning_effort=\"high\""
            ]
        );
        assert_eq!(
            option_args(&TurnOptions::default()),
            ["-c", "sandbox_mode=\"workspace-write\""]
        );
    }

    #[test]
    fn lists_only_visible_models() {
        let raw = r#"{"models":[{"slug":"a","display_name":"A","visibility":"list","supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]},{"slug":"b","visibility":"hide"}]}"#;
        let m = parse_models(raw);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].name, "A");
        assert_eq!(m[0].efforts, ["low", "high"]);
        assert!(parse_models("not json").is_empty());
    }

    #[test]
    fn command_becomes_tool_then_result() {
        let mut p = Parser::new("t1");
        let start = p.line(&json!({ "type": "item.started", "item": { "id": "1", "type": "command_execution", "command": "ls" } }));
        let done = p.line(&json!({ "type": "item.completed", "item": { "id": "1", "type": "command_execution", "command": "ls", "aggregated_output": "a", "exit_code": 1 } }));
        assert!(
            matches!(&start[..], [Step::Event(ChatEvent::Tool { name, .. })] if name == "Bash")
        );
        assert_eq!(
            done,
            vec![Step::Event(ChatEvent::ToolResult {
                id: "t1-1".into(),
                text: "a".into(),
                is_error: true,
                images: vec![]
            })]
        );
    }

    #[test]
    fn messages_and_session() {
        let mut p = Parser::new("t1");
        let cases = [
            (
                json!({ "type": "thread.started", "thread_id": "t" }),
                ChatEvent::Session { id: "t".into() },
            ),
            (
                json!({ "type": "item.completed", "item": { "id": "2", "type": "agent_message", "text": "Xong" } }),
                ChatEvent::Assistant {
                    text: "Xong".into(),
                },
            ),
            (
                json!({ "type": "turn.failed", "error": { "message": "hết hạn" } }),
                ChatEvent::Error {
                    text: "hết hạn".into(),
                },
            ),
        ];
        for (line, want) in cases {
            assert_eq!(p.line(&line), vec![Step::Event(want)]);
        }
    }
}
