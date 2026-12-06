use base64::Engine;
use serde_json::{json, Value};
use std::sync::Arc;

use super::process::spawn;
use super::{detect, file_ref_line, locate, supports_flag, Step};
use crate::domain::catalog::{Access, LlmInfo, ModelChoice, RuntimeChoices};
use crate::domain::chat::{ChatEvent, Usage};
use crate::error::AppResult;
use crate::ports::{AgentRuntime, TurnHandle, TurnRequest, TurnSink, TOOL_SERVER_NAME};
use crate::shared::head;

const ID: &str = "claude";
const MAX_INLINE_IMAGE: u64 = 5 * 1024 * 1024;
const MAX_RESULT_TEXT: usize = 6000;
const MAX_RESULT_IMAGE: usize = 1_500_000;
const ALLOWED_TOOLS: &str = "Read,Edit,Write,Glob,Grep,TodoWrite,Bash(tectonic:*),Bash(ls:*),Bash(grep:*),Bash(cat:*),Bash(sed -n:*),Bash(head:*),Bash(wc:*)";
const LEARN_TOOLS: &str = "Read,Grep,Glob,Bash";
const TOOLS_FLAG: &str = "--tools <";
const DENY_MESSAGE: &str =
    "The user declined this in OfficeLLM. Do not try another way around it; ask the user.";

pub struct ClaudeCode;

const PARTIAL_FLAG: &str = "--include-partial-messages";
const EFFORT_FLAG: &str = "--effort";
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const MODELS: [(&str, &str); 4] = [
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

fn mode(access: Option<Access>) -> &'static str {
    match access {
        Some(Access::Plan) => "plan",
        Some(Access::Auto) => "auto",
        Some(Access::Full) => "bypassPermissions",
        _ => "acceptEdits",
    }
}

fn args(turn: &TurnRequest, partial: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        mode(turn.options.access),
        "--permission-prompt-tool",
        "stdio",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if partial {
        a.insert(6, PARTIAL_FLAG.into());
    }
    a.extend(["--append-system-prompt".into(), turn.system_note.clone()]);
    for d in &turn.extra_dirs {
        a.extend(["--add-dir".into(), d.to_string_lossy().to_string()]);
    }
    let mut allowed = ALLOWED_TOOLS.to_string();
    if let Some(t) = &turn.tools {
        a.extend([
            "--mcp-config".into(),
            t.config.to_string_lossy().to_string(),
        ]);
        allowed.push_str(&format!(",mcp__{TOOL_SERVER_NAME}"));
    }
    a.extend(["--allowedTools".into(), allowed]);
    if turn.learn {
        a.extend([
            "--strict-mcp-config".into(),
            "--tools".into(),
            LEARN_TOOLS.into(),
        ]);
    }
    if let Some(m) = &turn.options.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &turn.options.effort {
        a.extend([EFFORT_FLAG.into(), e.clone()]);
    }
    if !turn.session.is_empty() {
        a.extend(["--resume".into(), turn.session.clone()]);
    }
    a
}

fn user_message(turn: &TurnRequest) -> Value {
    let mut blocks: Vec<Value> = vec![];
    let mut refs = vec![];
    for f in &turn.files {
        let size = std::fs::metadata(&f.path)
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        if f.is_image() && size <= MAX_INLINE_IMAGE {
            if let Ok(bytes) = std::fs::read(&f.path) {
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                blocks.push(json!({ "type": "image", "source": { "type": "base64", "media_type": f.mime(), "data": data } }));
                continue;
            }
        }
        refs.push(file_ref_line(&f.name, &f.path));
    }
    let body = if refs.is_empty() {
        turn.text.clone()
    } else {
        format!(
            "{}\n(use Read to open the files above)\n\n{}",
            refs.join("\n"),
            turn.text
        )
    };
    blocks.push(json!({ "type": "text", "text": body }));
    json!({ "type": "user", "message": { "role": "user", "content": blocks } })
}

fn permission_reply(request_id: &str, allow: bool, input: &Value) -> Value {
    let response = if allow {
        json!({ "behavior": "allow", "updatedInput": input })
    } else {
        json!({ "behavior": "deny", "message": DENY_MESSAGE })
    };
    json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request_id, "response": response } })
}

impl AgentRuntime for ClaudeCode {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self) -> LlmInfo {
        detect(
            ID,
            "Claude Code",
            &tr!(
                "Chạy curl -fsSL https://claude.ai/install.sh | bash (hoặc npm install -g @anthropic-ai/claude-code), rồi chạy claude một lần để đăng nhập",
                "Run curl -fsSL https://claude.ai/install.sh | bash (or npm install -g @anthropic-ai/claude-code), then run claude once to sign in"
            ),
            true,
        )
    }

    fn choices(&self) -> RuntimeChoices {
        let Some(bin) = locate(ID) else {
            return RuntimeChoices::default();
        };
        let fable = supports_flag(&bin, "'fable'");
        let models = MODELS
            .iter()
            .filter(|(id, _)| fable || *id != "fable")
            .map(|(id, name)| ModelChoice {
                id: id.to_string(),
                name: name.to_string(),
                efforts: vec![],
            })
            .collect();
        let efforts = if supports_flag(&bin, EFFORT_FLAG) {
            EFFORTS.iter().map(|e| e.to_string()).collect()
        } else {
            vec![]
        };
        let mut access = vec![Access::Plan, Access::Edit];
        if supports_flag(&bin, "\"auto\"") {
            access.push(Access::Auto);
        }
        access.push(Access::Full);
        RuntimeChoices {
            models,
            efforts,
            access,
            default_access: Some(Access::Edit),
        }
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = locate(ID).ok_or(tr!(
            "Chưa tìm thấy Claude Code trên máy. Cài Claude Code rồi mở lại OfficeLLM.",
            "The claude command was not found. Install Claude Code, then reopen OfficeLLM."
        ))?;
        let partial = supports_flag(&bin, PARTIAL_FLAG);
        let mut turn = turn;
        if !supports_flag(&bin, EFFORT_FLAG) {
            turn.options.effort = None;
        }
        if turn.learn && !supports_flag(&bin, TOOLS_FLAG) {
            turn.learn = false;
        }
        let proc = spawn(&bin, &args(&turn, partial), &turn.dir, &turn.env)?;
        proc.send(&format!("{}\n", user_message(&turn)), false)?;
        let mut parser = Parser::default();
        Ok(proc.run(sink, Some(permission_reply), move |v, sink| {
            parser.line(v, &|tool, input| sink.auto_allow(tool, input))
        }))
    }
}

#[derive(Default)]
pub(super) struct Parser {
    block: String,
    streamed_text: bool,
    streamed_thinking: bool,
}

impl Parser {
    pub fn line(&mut self, o: &Value, auto_allow: &dyn Fn(&str, &Value) -> bool) -> Vec<Step> {
        let ev = |e: ChatEvent| Step::Event(e);
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        match o["type"].as_str().unwrap_or("") {
            "system" if o["subtype"] == "init" => o["session_id"]
                .as_str()
                .map(|id| vec![ev(ChatEvent::Session { id: id.into() })])
                .unwrap_or_default(),
            "stream_event" => self.stream(&o["event"]),
            "assistant" => {
                let mut out = vec![];
                for c in o["message"]["content"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                {
                    match c["type"].as_str().unwrap_or("") {
                        "tool_use" => out.push(ev(ChatEvent::Tool {
                            id: s(&c["id"]),
                            name: s(&c["name"]),
                            input: c["input"].clone(),
                        })),
                        "thinking" | "redacted_thinking" if !self.streamed_thinking => {
                            out.push(ev(ChatEvent::Thinking {
                                text: s(&c["thinking"]),
                            }))
                        }
                        "text" if !self.streamed_text => out.push(ev(ChatEvent::Assistant {
                            text: s(&c["text"]),
                        })),
                        _ => {}
                    }
                }
                self.streamed_text = false;
                self.streamed_thinking = false;
                out
            }
            "user" => o["message"]["content"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter(|c| c["type"] == "tool_result")
                .map(|c| ev(tool_result(c)))
                .collect(),
            "control_request" => {
                let r = &o["request"];
                let rid = s(&o["request_id"]);
                if r["subtype"] != "can_use_tool" {
                    return vec![Step::Write(
                        json!({ "type": "control_response", "response": { "subtype": "error", "request_id": rid, "error": "OfficeLLM does not support this request yet" } }),
                    )];
                }
                let tool = s(&r["tool_name"]);
                let input = r["input"].clone();
                if auto_allow(&tool, &input) {
                    vec![Step::Write(permission_reply(&rid, true, &input))]
                } else {
                    vec![ev(ChatEvent::Permission {
                        id: rid,
                        tool,
                        input,
                        description: r["description"].clone(),
                    })]
                }
            }
            "result" => {
                let dur = o["duration_ms"]
                    .as_f64()
                    .map(|d| format!("{:.0} s", d / 1000.0));
                let cost = o["total_cost_usd"].as_f64().map(|c| format!("${c:.3}"));
                let n = |k: &str| o["usage"][k].as_u64().unwrap_or(0);
                let usage = Usage {
                    input: n("input_tokens")
                        + n("cache_read_input_tokens")
                        + n("cache_creation_input_tokens"),
                    cache_read: n("cache_read_input_tokens"),
                    cache_write: n("cache_creation_input_tokens"),
                    output: n("output_tokens"),
                };
                let tokens = (!usage.is_empty()).then(|| usage.label());
                let meta = [dur, cost, tokens]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let mut out = vec![ev(ChatEvent::Meta { text: meta })];
                if !usage.is_empty() {
                    out.push(ev(ChatEvent::Usage(usage)));
                }
                if o["is_error"].as_bool().unwrap_or(false) {
                    out.push(ev(ChatEvent::Error {
                        text: o["result"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| tr!("Lỗi", "Error")),
                    }));
                }
                if let Some(id) = o["session_id"].as_str() {
                    out.push(ev(ChatEvent::Session { id: id.into() }));
                }
                out.push(Step::CloseInput);
                out
            }
            _ => vec![],
        }
    }

    fn stream(&mut self, e: &Value) -> Vec<Step> {
        let ev = |e: ChatEvent| vec![Step::Event(e)];
        match e["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                self.block = e["content_block"]["type"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                if self.block == "text" {
                    self.streamed_text = true;
                    ev(ChatEvent::TextStart)
                } else if self.block.contains("thinking") {
                    self.streamed_thinking = true;
                    ev(ChatEvent::ThinkingStart)
                } else {
                    vec![]
                }
            }
            "content_block_delta" => {
                let d = &e["delta"];
                match d["type"].as_str().unwrap_or("") {
                    "text_delta" => ev(ChatEvent::TextDelta {
                        text: d["text"].as_str().unwrap_or("").into(),
                    }),
                    "thinking_delta" => ev(ChatEvent::ThinkingDelta {
                        text: d["thinking"].as_str().unwrap_or("").into(),
                    }),
                    _ => vec![],
                }
            }
            "content_block_stop" => {
                let b = std::mem::take(&mut self.block);
                if b == "text" {
                    ev(ChatEvent::TextEnd)
                } else if b.contains("thinking") {
                    ev(ChatEvent::ThinkingEnd)
                } else {
                    vec![]
                }
            }
            _ => vec![],
        }
    }
}

fn tool_result(c: &Value) -> ChatEvent {
    let parts: Vec<Value> = match &c["content"] {
        Value::String(s) => vec![json!({ "type": "text", "text": s })],
        Value::Array(a) => a.clone(),
        _ => vec![],
    };
    let text = parts
        .iter()
        .filter(|p| p["type"] == "text")
        .filter_map(|p| p["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let images = parts
        .iter()
        .filter(|p| p["type"] == "image")
        .filter_map(|p| {
            Some(format!(
                "data:{};base64,{}",
                p["source"]["media_type"].as_str().unwrap_or("image/png"),
                p["source"]["data"].as_str()?
            ))
        })
        .filter(|u| u.len() < MAX_RESULT_IMAGE)
        .collect();
    ChatEvent::ToolResult {
        id: c["tool_use_id"].as_str().unwrap_or("").into(),
        text: head(&text, MAX_RESULT_TEXT),
        is_error: c["is_error"].as_bool().unwrap_or(false),
        images,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::TurnOptions;

    fn turn(session: &str) -> TurnRequest {
        TurnRequest {
            dir: "/p".into(),
            session: session.into(),
            text: String::new(),
            files: vec![],
            extra_dirs: vec![],
            system_note: String::new(),
            env: vec![],
            options: Default::default(),
            tools: None,
            learn: false,
        }
    }

    #[test]
    fn tool_server_is_offered() {
        let mut t = turn("");
        assert!(!args(&t, false).contains(&"--mcp-config".to_string()));
        t.tools = Some(crate::ports::ToolServer {
            url: "http://127.0.0.1:1/mcp".into(),
            token: "k".into(),
            config: "/d/mcp.json".into(),
        });
        let a = args(&t, false);
        let at = a.iter().position(|x| x == "--mcp-config").unwrap();
        assert_eq!(a[at + 1], "/d/mcp.json");
        assert!(a[at + 2].starts_with("--"));
        let allowed = &a[a.iter().position(|x| x == "--allowedTools").unwrap() + 1];
        assert!(allowed.ends_with(",mcp__officellm"));
        assert!(!a.iter().any(|x| x.contains("k\"") || x == "k"));
    }

    #[test]
    fn learn_turns_get_a_small_toolset() {
        let mut t = turn("");
        assert!(!args(&t, false).contains(&"--tools".to_string()));
        t.learn = true;
        let a = args(&t, false);
        let at = a.iter().position(|x| x == "--tools").unwrap();
        assert_eq!(a[at + 1], LEARN_TOOLS);
        assert!(a.contains(&"--strict-mcp-config".to_string()));
    }

    #[test]
    fn options_become_flags() {
        let mut t = turn("abc");
        t.options = TurnOptions {
            model: Some("opus".into()),
            effort: Some("high".into()),
            access: Some(Access::Plan),
        };
        let a = args(&t, false);
        let at = |f: &str| a.iter().position(|x| x == f).map(|i| a[i + 1].as_str());
        assert_eq!(at("--model"), Some("opus"));
        assert_eq!(at("--effort"), Some("high"));
        assert_eq!(at("--permission-mode"), Some("plan"));
        assert_eq!(a[a.len() - 2], "--resume");
        assert_eq!(at_default(), Some("acceptEdits".to_string()));
    }

    fn at_default() -> Option<String> {
        let a = args(&turn(""), false);
        a.iter()
            .position(|x| x == "--permission-mode")
            .map(|i| a[i + 1].clone())
    }

    #[test]
    fn partial_flag_only_when_supported() {
        let with = args(&turn("abc"), true);
        assert!(with.iter().any(|a| a == PARTIAL_FLAG));
        assert_eq!(
            with[with.len() - 2..],
            ["--resume".to_string(), "abc".to_string()]
        );
        let without = args(&turn("abc"), false);
        assert!(!without.iter().any(|a| a == PARTIAL_FLAG));
        assert!(without.contains(&"--verbose".to_string()));
    }

    fn run(p: &mut Parser, lines: &[Value], allow: bool) -> Vec<Step> {
        lines
            .iter()
            .flat_map(|l| p.line(l, &|_, _| allow))
            .collect()
    }

    #[test]
    fn streamed_text_is_not_duplicated() {
        let mut p = Parser::default();
        let steps = run(
            &mut p,
            &[
                json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": "text" } } }),
                json!({ "type": "stream_event", "event": { "type": "content_block_delta", "delta": { "type": "text_delta", "text": "Chào" } } }),
                json!({ "type": "stream_event", "event": { "type": "content_block_stop" } }),
                json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Chào" }] } }),
            ],
            false,
        );
        let want = [
            ChatEvent::TextStart,
            ChatEvent::TextDelta {
                text: "Chào".into(),
            },
            ChatEvent::TextEnd,
        ]
        .map(Step::Event);
        assert_eq!(steps, want);
    }

    #[test]
    fn permission_asks_or_auto_allows() {
        let req = json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "ls" } } });
        let asked = Parser::default().line(&req, &|_, _| false);
        assert!(
            matches!(&asked[..], [Step::Event(ChatEvent::Permission { id, .. })] if id == "r1")
        );
        let auto = Parser::default().line(&req, &|_, _| true);
        assert!(
            matches!(&auto[..], [Step::Write(v)] if v["response"]["response"]["behavior"] == "allow")
        );
    }

    #[test]
    fn result_reports_usage() {
        let steps = Parser::default().line(
            &json!({ "type": "result", "duration_ms": 2000.0, "usage": { "input_tokens": 120, "cache_read_input_tokens": 9000, "cache_creation_input_tokens": 880, "output_tokens": 340 } }),
            &|_, _| false,
        );
        assert_eq!(
            steps[1],
            Step::Event(ChatEvent::Usage(Usage {
                input: 10000,
                cache_read: 9000,
                cache_write: 880,
                output: 340
            }))
        );
        let Step::Event(ChatEvent::Meta { text }) = &steps[0] else {
            panic!("{steps:?}")
        };
        assert!(text.starts_with("2 s · 10.0k"), "{text}");
    }

    #[test]
    fn result_closes_input_and_reports_session() {
        let steps = Parser::default().line(&json!({ "type": "result", "duration_ms": 6000.0, "total_cost_usd": 0.365, "session_id": "s" }), &|_, _| false);
        assert_eq!(
            steps,
            vec![
                Step::Event(ChatEvent::Meta {
                    text: "6 s · $0.365".into()
                }),
                Step::Event(ChatEvent::Session { id: "s".into() }),
                Step::CloseInput
            ]
        );
    }

    struct Watch {
        asks: std::sync::Mutex<Vec<String>>,
        done: std::sync::Mutex<bool>,
        handle: std::sync::Mutex<Option<Box<dyn TurnHandle>>>,
    }

    impl TurnSink for Watch {
        fn event(&self, ev: ChatEvent) {
            if let ChatEvent::Permission {
                id, tool, input, ..
            } = ev
            {
                self.asks.lock().unwrap().push(tool);
                if let Some(h) = self.handle.lock().unwrap().as_ref() {
                    let _ = h.answer_permission(&id, true, &input);
                }
            }
        }
        fn auto_allow(&self, _tool: &str, _input: &Value) -> bool {
            false
        }
        fn finish(&self, _code: Option<i32>, _stderr: String) {
            *self.done.lock().unwrap() = true;
        }
    }

    #[test]
    #[ignore]
    fn full_access_never_asks() {
        let dir = std::env::temp_dir().join(format!("officellm-full-{}", crate::shared::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut t = turn("");
        t.dir = dir.clone();
        t.text = "Run exactly this shell command with the Bash tool: python3 -c 'print(7)' > seven.txt . Then reply ok.".into();
        t.options = TurnOptions {
            model: Some("haiku".into()),
            effort: None,
            access: Some(Access::Full),
        };
        let watch = Arc::new(Watch {
            asks: Default::default(),
            done: Default::default(),
            handle: Default::default(),
        });
        let h = ClaudeCode.start(t, watch.clone()).unwrap();
        *watch.handle.lock().unwrap() = Some(h);
        let start = std::time::Instant::now();
        while !*watch.done.lock().unwrap() && start.elapsed().as_secs() < 150 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        assert!(dir.join("seven.txt").is_file());
        assert_eq!(*watch.asks.lock().unwrap(), Vec::<String>::new());
    }
}
