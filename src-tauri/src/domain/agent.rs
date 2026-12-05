use serde::{Deserialize, Serialize};

pub const WRITER: &str = "writer";

pub const ENV_SESSION: &str = "OFFICELLM_SESSION_ID";
pub const ENV_AGENT: &str = "OFFICELLM_AGENT_ID";
pub const ENV_PROJECT: &str = "OFFICELLM_PROJECT_DIR";
pub const ENV_RUN_DIR: &str = "OFFICELLM_RUN_DIR";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub description: String,
    pub runtime: Option<String>,
    pub instructions: String,
    pub skills: Vec<String>,
    pub builtin: bool,
    pub created: u64,
    pub updated: u64,
}

impl Agent {
    pub fn writer() -> Self {
        Self {
            id: WRITER.into(),
            name: "Writing assistant".into(),
            description:
                "Writes, edits and checks the document against the project's trusted sources."
                    .into(),
            runtime: None,
            instructions: String::new(),
            skills: vec![],
            builtin: true,
            created: 0,
            updated: 0,
        }
    }

    pub fn runtime_for<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.runtime
            .as_deref()
            .filter(|r| !r.is_empty())
            .unwrap_or(fallback)
    }

    pub fn brief(&self, base: &str) -> String {
        let mut out = base.trim().to_string();
        if !self.builtin || !self.instructions.trim().is_empty() {
            out.push_str(&format!("\n\nYour role: {}.", self.name.trim()));
        }
        if !self.instructions.trim().is_empty() {
            out.push_str("\n\n");
            out.push_str(self.instructions.trim());
        }
        let skills: Vec<&str> = self
            .skills
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !skills.is_empty() {
            out.push_str(&format!("\n\nPreferred skills: {}.", skills.join(", ")));
        }
        out
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    #[default]
    Idle,
    Running,
    Failed,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "failed" => Self::Failed,
            _ => Self::Idle,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSession {
    pub id: String,
    pub project: String,
    pub conversation: String,
    pub agent_id: String,
    pub runtime: String,
    pub host: String,
    pub runtime_session: String,
    pub status: SessionStatus,
    pub created: u64,
    pub updated: u64,
}

impl AgentSession {
    pub fn is_fresh(&self) -> bool {
        self.runtime_session.is_empty()
    }

    pub fn retarget(&mut self, runtime: &str, host: &str) -> bool {
        if self.runtime == runtime && self.host == host {
            return false;
        }
        self.runtime = runtime.into();
        self.host = host.into();
        self.runtime_session.clear();
        true
    }

    pub fn env(&self, run_dir: &str) -> Vec<(String, String)> {
        vec![
            (ENV_SESSION.into(), self.id.clone()),
            (ENV_AGENT.into(), self.agent_id.clone()),
            (ENV_PROJECT.into(), self.project.clone()),
            (ENV_RUN_DIR.into(), run_dir.into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_brief_is_the_base_note() {
        assert_eq!(Agent::writer().brief(" base "), "base");
    }

    #[test]
    fn custom_agent_brief_adds_role_instructions_and_skills() {
        let a = Agent {
            name: "Phản biện".into(),
            instructions: "Chỉ ra lỗi lập luận.".into(),
            skills: vec!["review".into(), " ".into()],
            ..Agent::writer()
        };
        let b = Agent {
            builtin: false,
            ..a
        }
        .brief("base");
        assert!(b.starts_with("base\n\nYour role: Phản biện."));
        assert!(b.contains("Chỉ ra lỗi lập luận."));
        assert!(b.ends_with("Preferred skills: review."));
    }

    #[test]
    fn runtime_falls_back_to_the_conversation_choice() {
        let mut a = Agent::writer();
        assert_eq!(a.runtime_for("codex"), "codex");
        a.runtime = Some("claude".into());
        assert_eq!(a.runtime_for("codex"), "claude");
    }

    #[test]
    fn retarget_clears_the_runtime_session_only_on_change() {
        let mut s = AgentSession {
            runtime: "claude".into(),
            host: "local".into(),
            runtime_session: "abc".into(),
            ..Default::default()
        };
        assert!(!s.retarget("claude", "local"));
        assert_eq!(s.runtime_session, "abc");
        assert!(s.retarget("codex", "local"));
        assert!(s.is_fresh());
    }

    #[test]
    fn status_round_trips() {
        for st in [
            SessionStatus::Idle,
            SessionStatus::Running,
            SessionStatus::Failed,
        ] {
            assert_eq!(SessionStatus::parse(st.as_str()), st);
        }
    }
}
