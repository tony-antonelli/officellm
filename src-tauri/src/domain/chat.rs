use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Deserialize, Clone, Debug)]
pub struct FileRef {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub mime: String,
}

impl FileRef {
    const IMAGE_EXT: [&'static str; 5] = [".png", ".jpg", ".jpeg", ".gif", ".webp"];

    pub fn is_image(&self) -> bool {
        let p = self.path.to_lowercase();
        self.mime.starts_with("image/") || Self::IMAGE_EXT.iter().any(|e| p.ends_with(e))
    }

    pub fn mime(&self) -> String {
        if !self.mime.is_empty() {
            return self.mime.clone();
        }
        let p = self.path.to_lowercase();
        let m = if p.ends_with(".png") {
            "image/png"
        } else if p.ends_with(".gif") {
            "image/gif"
        } else if p.ends_with(".webp") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        m.into()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

fn short(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

impl Usage {
    pub fn is_empty(&self) -> bool {
        self.input == 0 && self.output == 0
    }

    pub fn label(&self) -> String {
        let cached = if self.cache_read > 0 {
            tr!(" ({} từ cache)", " ({} cached)", short(self.cache_read))
        } else {
            String::new()
        };
        tr!(
            "{} token vào{} · {} ra",
            "{} tokens in{} · {} out",
            short(self.input),
            cached,
            short(self.output)
        )
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    pub conv: String,
    pub at: u64,
    pub runtime: String,
    #[serde(flatten)]
    pub usage: Usage,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum ChatEvent {
    Start,
    Session {
        id: String,
    },
    TextStart,
    TextDelta {
        text: String,
    },
    TextEnd,
    ThinkingStart,
    ThinkingDelta {
        text: String,
    },
    ThinkingEnd,
    Thinking {
        text: String,
    },
    Assistant {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        text: String,
        #[serde(rename = "isError")]
        is_error: bool,
        images: Vec<String>,
    },
    Permission {
        id: String,
        tool: String,
        input: Value,
        description: Value,
    },
    PermissionResolved {
        id: String,
        behavior: String,
        always: bool,
    },
    Meta {
        text: String,
    },
    Usage(Usage),
    Error {
        text: String,
    },
    End {
        code: Option<i32>,
        stderr: String,
    },
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LogEntry {
    Context {
        text: String,
        purpose: String,
    },
    User {
        #[serde(flatten)]
        display: Map<String, Value>,
        time: u64,
    },
    Assistant {
        text: String,
    },
    Thinking {
        text: String,
    },
    Tool {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        text: String,
        #[serde(rename = "isError")]
        is_error: bool,
        images: Vec<String>,
    },
    Meta {
        text: String,
    },
    Error {
        text: String,
    },
}

impl LogEntry {
    pub fn user(display: &Value, time: u64) -> Self {
        let mut map = display.as_object().cloned().unwrap_or_default();
        map.remove("kind");
        map.remove("time");
        LogEntry::User { display: map, time }
    }
}

impl ChatEvent {
    pub fn as_log(&self) -> Option<LogEntry> {
        let non_empty = |s: &str| !s.trim().is_empty();
        match self {
            ChatEvent::Thinking { text } if non_empty(text) => {
                Some(LogEntry::Thinking { text: text.clone() })
            }
            ChatEvent::Assistant { text } if non_empty(text) => {
                Some(LogEntry::Assistant { text: text.clone() })
            }
            ChatEvent::Tool { id, name, input } => Some(LogEntry::Tool {
                id: id.clone(),
                name: name.clone(),
                input: input.clone(),
            }),
            ChatEvent::ToolResult {
                id,
                text,
                is_error,
                images,
            } => Some(LogEntry::ToolResult {
                id: id.clone(),
                text: text.clone(),
                is_error: *is_error,
                images: images.clone(),
            }),
            ChatEvent::Meta { text } => Some(LogEntry::Meta { text: text.clone() }),
            ChatEvent::Error { text } => Some(LogEntry::Error { text: text.clone() }),
            _ => None,
        }
    }
}

pub fn permission_key(tool: &str, input: &Value) -> String {
    if tool == "Bash" {
        format!(
            "Bash:{}",
            input.get("command").and_then(|v| v.as_str()).unwrap_or("")
        )
    } else {
        tool.to_string()
    }
}

pub const RISKY_COMMANDS: [&str; 37] = [
    "sudo",
    "su",
    "doas",
    "curl",
    "wget",
    "ssh",
    "scp",
    "sftp",
    "rsync",
    "nc",
    "ncat",
    "telnet",
    "ftp",
    "chmod",
    "chown",
    "chgrp",
    "kill",
    "killall",
    "pkill",
    "osascript",
    "open",
    "launchctl",
    "defaults",
    "security",
    "dd",
    "mkfs",
    "diskutil",
    "shutdown",
    "reboot",
    "crontab",
    "brew",
    "pip",
    "pip3",
    "npm",
    "npx",
    "pnpm",
    "yarn",
];

pub const RISKY_GIT: [&str; 6] = ["push", "remote", "config", "clone", "fetch", "pull"];

pub fn is_plain_call(command: &str, prefix: &str) -> bool {
    let Some(rest) = command.trim().strip_prefix(prefix) else {
        return false;
    };
    (rest.is_empty() || rest.starts_with(' '))
        && !rest.contains([';', '&', '|', '>', '<', '`', '$', '\n', '\r', '\\'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn event_wire_format() {
        let cases = [
            (ChatEvent::Start, json!({ "k": "start" })),
            (
                ChatEvent::TextDelta { text: "a".into() },
                json!({ "k": "text_delta", "text": "a" }),
            ),
            (
                ChatEvent::ToolResult {
                    id: "1".into(),
                    text: "x".into(),
                    is_error: true,
                    images: vec![],
                },
                json!({ "k": "tool_result", "id": "1", "text": "x", "isError": true, "images": [] }),
            ),
        ];
        for (ev, want) in cases {
            assert_eq!(serde_json::to_value(&ev).unwrap(), want);
        }
    }

    #[test]
    fn user_entry_flattens_display() {
        let e = LogEntry::user(&json!({ "text": "hi", "kind": "x", "images": [] }), 7);
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({ "kind": "user", "text": "hi", "images": [], "time": 7 })
        );
    }

    #[test]
    fn empty_thinking_is_not_logged() {
        assert_eq!(ChatEvent::Thinking { text: " ".into() }.as_log(), None);
        assert!(ChatEvent::Thinking { text: "x".into() }.as_log().is_some());
    }

    #[test]
    fn permission_keys() {
        assert_eq!(
            permission_key("Bash", &json!({ "command": "ls" })),
            "Bash:ls"
        );
        assert_eq!(permission_key("Edit", &json!({ "file_path": "a" })), "Edit");
    }

    #[test]
    fn plain_call_rejects_shell_operators() {
        let p = "\"/A/officellm\" search-truth";
        assert!(is_plain_call(
            "\"/A/officellm\" search-truth \"độ trễ\" -n 20",
            p
        ));
        assert!(!is_plain_call(
            "\"/A/officellm\" search-truth x; rm -rf ~",
            p
        ));
        assert!(!is_plain_call("\"/A/officellm\" search-truth $(id)", p));
        assert!(!is_plain_call("\"/A/officellm\" search-truth x | sh", p));
        assert!(!is_plain_call("\"/A/officellm\" search-truthy", p));
        assert!(!is_plain_call("echo \"/A/officellm\" search-truth", p));
    }
}
