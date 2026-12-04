use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppResult;
use crate::ports::{RunHost, RunSpec, RunWorkspace};
use crate::shared::now_ms;

pub const LOCAL: &str = "local";
const BRIEF: &str = "brief.md";
const RUN: &str = "run.json";

pub struct LocalRunHost {
    root: PathBuf,
}

impl LocalRunHost {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

struct LocalWorkspace {
    workdir: PathBuf,
    run_dir: PathBuf,
    extra_dirs: Vec<PathBuf>,
    env: Vec<(String, String)>,
    record: serde_json::Value,
}

impl RunHost for LocalRunHost {
    fn id(&self) -> &str {
        LOCAL
    }

    fn prepare(&self, spec: RunSpec<'_>) -> AppResult<Box<dyn RunWorkspace>> {
        let run_dir = self.root.join(&spec.session.id);
        fs::create_dir_all(&run_dir)?;
        fs::write(run_dir.join(BRIEF), spec.brief)?;
        let env = spec.session.env(&run_dir.to_string_lossy());
        let record = json!({
            "managedBy": "officellm",
            "host": LOCAL,
            "sessionId": spec.session.id,
            "agentId": spec.agent.id,
            "runtime": spec.session.runtime,
            "project": spec.session.project,
            "conversation": spec.session.conversation,
            "startedAt": now_ms(),
        });
        fs::write(run_dir.join(RUN), serde_json::to_vec_pretty(&record)?)?;
        Ok(Box::new(LocalWorkspace {
            workdir: spec.project_dir.to_path_buf(),
            run_dir,
            extra_dirs: spec.extra_dirs,
            env,
            record,
        }))
    }
}

impl RunWorkspace for LocalWorkspace {
    fn workdir(&self) -> &Path {
        &self.workdir
    }

    fn extra_dirs(&self) -> Vec<PathBuf> {
        self.extra_dirs.clone()
    }

    fn env(&self) -> Vec<(String, String)> {
        self.env.clone()
    }

    fn release(&self, ok: bool) {
        let mut record = self.record.clone();
        record["finishedAt"] = json!(now_ms());
        record["ok"] = json!(ok);
        if let Ok(bytes) = serde_json::to_vec_pretty(&record) {
            let _ = fs::write(self.run_dir.join(RUN), bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::agent::{Agent, AgentSession, ENV_AGENT, ENV_RUN_DIR, ENV_SESSION};

    #[test]
    fn prepares_a_run_dir_with_brief_record_and_env() {
        let root = std::env::temp_dir().join(format!("officellm-runs-{}", now_ms()));
        let host = LocalRunHost::new(root.clone());
        let session = AgentSession {
            id: "s1".into(),
            project: "/p".into(),
            conversation: "c1".into(),
            agent_id: "writer".into(),
            runtime: "claude".into(),
            host: LOCAL.into(),
            ..Default::default()
        };
        let ws = host
            .prepare(RunSpec {
                session: &session,
                agent: &Agent::writer(),
                project_dir: Path::new("/p"),
                extra_dirs: vec![PathBuf::from("/a")],
                brief: "hello",
            })
            .unwrap();
        assert_eq!(ws.workdir(), Path::new("/p"));
        assert_eq!(ws.extra_dirs(), vec![PathBuf::from("/a")]);
        let env: std::collections::HashMap<_, _> = ws.env().into_iter().collect();
        assert_eq!(env[ENV_SESSION], "s1");
        assert_eq!(env[ENV_AGENT], "writer");
        assert_eq!(env[ENV_RUN_DIR], root.join("s1").to_string_lossy());
        assert_eq!(
            fs::read_to_string(root.join("s1").join(BRIEF)).unwrap(),
            "hello"
        );
        ws.release(true);
        let rec: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("s1").join(RUN)).unwrap()).unwrap();
        assert_eq!(rec["ok"], true);
        assert_eq!(rec["conversation"], "c1");
        let _ = fs::remove_dir_all(root);
    }
}
