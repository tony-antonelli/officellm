use serde::Serialize;

#[derive(Serialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum BuildStatus {
    #[default]
    Idle,
    Building,
    Ok,
    Error,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BuildState {
    pub project: String,
    pub status: BuildStatus,
    pub version: u64,
    pub errors: Vec<String>,
    pub log: String,
    pub started_at: u64,
    pub finished_at: u64,
    pub duration_ms: u64,
    pub reason: String,
}

#[derive(Clone, Default, Debug)]
pub struct CompileOutput {
    pub ok: bool,
    pub errors: Vec<String>,
    pub log: String,
}

impl BuildState {
    pub fn started(project: &str, reason: &str, at: u64, version: u64) -> Self {
        Self {
            project: project.into(),
            status: BuildStatus::Building,
            started_at: at,
            reason: reason.into(),
            version,
            ..Default::default()
        }
    }

    pub fn finish(&mut self, out: CompileOutput, at: u64, version: u64) {
        self.status = if out.ok {
            BuildStatus::Ok
        } else {
            BuildStatus::Error
        };
        self.errors = out.errors;
        self.log = if out.ok { String::new() } else { out.log };
        self.finished_at = at;
        self.duration_ms = at.saturating_sub(self.started_at);
        self.version = version;
    }

    pub fn has_run(&self) -> bool {
        self.started_at != 0
    }
}
