use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

use super::process::spawn;
use super::{detect, file_ref_line, Step};
use crate::domain::catalog::LlmInfo;
use crate::domain::chat::{ChatEvent, Usage};
use crate::error::AppResult;
use crate::ports::{AgentRuntime, TurnHandle, TurnRequest, TurnSink};
use crate::shared::{head, now_ms};

const ID: &str = "codex";
const MAX_RESULT_TEXT: usize = 6000;

pub struct Codex;

impl AgentRuntime for Codex {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self) -> LlmInfo {
        detect(
            ID,
            "Codex",
            &tr!(
                "npm install -g @openai/codex, rồi chạy codex một lần để đăng nhập",
                "npm install -g @openai/codex, then run codex once to sign in"
            ),
            true,
        )
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = super::locate(ID).ok_or(tr!(
            "Không thấy lệnh codex. Cài Codex CLI rồi mở lại OfficeLLM.",
            "The codex command was not found. Install Codex CLI, then reopen OfficeLLM."
        ))?;
        let mut args: Vec<String> = vec!["exec".into()];
        if !turn.session.is_empty() {
            args.extend(["resume".into(), turn.session.clone()]);
        }
        args.extend(
            [
                "--json",
                "--skip-git-repo-check",
                "-c",
                "sandbox_mode=\"workspace-write\"",
            ]
            .map(String::from),
        );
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

        let proc = spawn(&bin, &args, &turn.dir, &turn.env)?;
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
