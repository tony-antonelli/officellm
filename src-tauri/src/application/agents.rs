use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;

use crate::domain::agent::{Agent, AgentSession, SessionStatus, WRITER};
use crate::error::AppResult;
use crate::ports::{AgentCatalog, SessionStore};
use crate::shared::{new_id, now_ms};

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentDraft {
    pub id: Option<String>,
    pub name: String,
    pub description: String,
    pub runtime: Option<String>,
    pub instructions: String,
    pub skills: Vec<String>,
}

pub struct AgentService {
    catalog: Arc<dyn AgentCatalog>,
}

impl AgentService {
    pub fn new(catalog: Arc<dyn AgentCatalog>) -> Self {
        Self { catalog }
    }

    pub fn list(&self) -> AppResult<Vec<Agent>> {
        let mut writer = Agent::writer();
        let mut rest = vec![];
        for a in self.catalog.list()? {
            if a.id == WRITER {
                writer = as_builtin(a);
            } else {
                rest.push(a);
            }
        }
        let mut all = vec![writer];
        all.extend(rest);
        Ok(all)
    }

    pub fn resolve(&self, id: &str) -> AppResult<Agent> {
        let id = if id.is_empty() { WRITER } else { id };
        match self.catalog.get(id)? {
            Some(a) if a.id == WRITER => Ok(as_builtin(a)),
            Some(a) => Ok(a),
            None if id == WRITER => Ok(Agent::writer()),
            None => self.resolve(WRITER),
        }
    }

    pub fn reset(&self, id: &str) -> AppResult<Agent> {
        if id != WRITER {
            return Err(tr!(
                "Chỉ trợ lý có sẵn mới khôi phục được.",
                "Only built-in agents can be reset."
            )
            .into());
        }
        self.catalog.delete(WRITER)?;
        Ok(Agent::writer())
    }

    pub fn save(&self, d: AgentDraft) -> AppResult<Agent> {
        let name = d.name.trim();
        if name.is_empty() {
            return Err(tr!("Hãy đặt tên cho trợ lý.", "An agent needs a name.").into());
        }
        let id = d.id.filter(|i| !i.trim().is_empty());
        let now = now_ms();
        let existing = match &id {
            Some(i) => self.catalog.get(i)?,
            None => None,
        };
        let agent = Agent {
            id: id.unwrap_or_else(new_id),
            name: name.into(),
            description: d.description.trim().into(),
            runtime: d.runtime.filter(|r| !r.trim().is_empty()),
            instructions: d.instructions.trim().into(),
            skills: d
                .skills
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            builtin: false,
            created: existing.as_ref().map(|a| a.created).unwrap_or(now),
            updated: now,
        };
        self.catalog.save(&agent)?;
        Ok(if agent.id == WRITER {
            as_builtin(agent)
        } else {
            agent
        })
    }

    pub fn delete(&self, id: &str) -> AppResult<()> {
        if id == WRITER {
            return Err(tr!(
                "Không xoá được trợ lý có sẵn.",
                "Built-in agents cannot be deleted."
            )
            .into());
        }
        self.catalog.delete(id)
    }
}

fn as_builtin(mut a: Agent) -> Agent {
    a.builtin = true;
    a
}

pub struct SessionService {
    store: Arc<dyn SessionStore>,
}

pub struct Legacy<'a> {
    pub runtime: &'a str,
    pub session: &'a str,
}

pub fn project_key(dir: &Path) -> String {
    dir.to_string_lossy().to_string()
}

impl SessionService {
    pub fn new(store: Arc<dyn SessionStore>) -> Self {
        Self { store }
    }

    pub fn ensure(&self, dir: &Path, conv: &str, legacy: Legacy<'_>) -> AppResult<AgentSession> {
        let project = project_key(dir);
        if let Some(s) = self.store.find(&project, conv)? {
            return Ok(s);
        }
        let now = now_ms();
        let s = AgentSession {
            id: new_id(),
            project,
            conversation: conv.into(),
            agent_id: WRITER.into(),
            runtime: legacy.runtime.into(),
            host: String::new(),
            runtime_session: legacy.session.into(),
            status: SessionStatus::Idle,
            created: now,
            updated: now,
        };
        self.store.save(&s)?;
        Ok(s)
    }

    pub fn start(&self, s: &mut AgentSession, runtime: &str, host: &str) -> AppResult<()> {
        if s.host.is_empty() {
            s.host = host.into();
        }
        s.retarget(runtime, host);
        s.status = SessionStatus::Running;
        s.updated = now_ms();
        self.store.save(s)
    }

    pub fn bind(&self, id: &str, runtime_session: &str) -> AppResult<()> {
        self.modify(id, |s| s.runtime_session = runtime_session.into())
    }

    pub fn finish(&self, id: &str, ok: bool) -> AppResult<()> {
        self.modify(id, |s| {
            s.status = if ok {
                SessionStatus::Idle
            } else {
                SessionStatus::Failed
            }
        })
    }

    pub fn assign(&self, dir: &Path, conv: &str, agent_id: &str) -> AppResult<AgentSession> {
        let mut s = self.ensure(
            dir,
            conv,
            Legacy {
                runtime: "",
                session: "",
            },
        )?;
        if s.agent_id != agent_id {
            s.agent_id = agent_id.into();
            s.runtime_session.clear();
            s.updated = now_ms();
            self.store.save(&s)?;
        }
        Ok(s)
    }

    pub fn find(&self, dir: &Path, conv: &str) -> AppResult<Option<AgentSession>> {
        self.store.find(&project_key(dir), conv)
    }

    pub fn list(&self, dir: &Path) -> AppResult<Vec<AgentSession>> {
        self.store.list(&project_key(dir))
    }

    pub fn retarget(&self, from: &Path, to: &Path) -> AppResult<usize> {
        let moved = self.store.list(&project_key(from))?;
        for mut s in moved.iter().cloned() {
            s.project = project_key(to);
            self.store.save(&s)?;
        }
        Ok(moved.len())
    }

    pub fn forget(&self, dir: &Path, conv: &str) -> AppResult<()> {
        match self.store.find(&project_key(dir), conv)? {
            Some(s) => self.store.delete(&s.id),
            None => Ok(()),
        }
    }

    fn modify(&self, id: &str, f: impl FnOnce(&mut AgentSession)) -> AppResult<()> {
        let Some(mut s) = self.store.get(id)? else {
            return Ok(());
        };
        f(&mut s);
        s.updated = now_ms();
        self.store.save(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::Database;

    fn services() -> (AgentService, SessionService) {
        let db = Arc::new(Database::memory().unwrap());
        (AgentService::new(db.clone()), SessionService::new(db))
    }

    #[test]
    fn writer_is_always_listed_cannot_be_deleted_and_can_be_customised() {
        let (agents, _) = services();
        assert_eq!(agents.list().unwrap()[0], Agent::writer());
        assert!(agents.delete(WRITER).is_err());
        assert_eq!(agents.resolve("missing").unwrap().id, WRITER);

        let edited = agents
            .save(AgentDraft {
                id: Some(WRITER.into()),
                name: "Trợ lý viết".into(),
                instructions: "Viết giọng trang trọng.".into(),
                skills: vec!["ptit-do-an".into()],
                ..Default::default()
            })
            .unwrap();
        assert!(edited.builtin);
        let listed = agents.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].instructions, "Viết giọng trang trọng.");
        assert!(listed[0].builtin && listed[0].updated > 0);
        assert_eq!(agents.resolve(WRITER).unwrap().skills, ["ptit-do-an"]);

        assert_eq!(agents.reset(WRITER).unwrap(), Agent::writer());
        assert_eq!(agents.resolve(WRITER).unwrap(), Agent::writer());
        assert!(agents.reset("other").is_err());
    }

    #[test]
    fn save_trims_keeps_created_and_resolves() {
        let (agents, _) = services();
        let a = agents
            .save(AgentDraft {
                name: "  Phản biện ".into(),
                runtime: Some(" ".into()),
                skills: vec![" review ".into(), "".into()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!((a.name.as_str(), a.runtime.clone()), ("Phản biện", None));
        assert_eq!(a.skills, ["review"]);
        assert!(agents.save(AgentDraft::default()).is_err());
        let b = agents
            .save(AgentDraft {
                id: Some(a.id.clone()),
                name: "Phản biện 2".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(b.created, a.created);
        assert_eq!(agents.resolve(&a.id).unwrap().name, "Phản biện 2");
        agents.delete(&a.id).unwrap();
        assert_eq!(agents.list().unwrap().len(), 1);
    }

    #[test]
    fn session_lifecycle_imports_legacy_and_tracks_status() {
        let (_, sessions) = services();
        let dir = Path::new("/p");
        let mut s = sessions
            .ensure(
                dir,
                "c1",
                Legacy {
                    runtime: "claude",
                    session: "old",
                },
            )
            .unwrap();
        assert_eq!(
            (s.agent_id.as_str(), s.runtime_session.as_str()),
            (WRITER, "old")
        );
        sessions.start(&mut s, "claude", "local").unwrap();
        assert_eq!(s.runtime_session, "old");
        assert_eq!(s.status, SessionStatus::Running);
        sessions.bind(&s.id, "new").unwrap();
        sessions.finish(&s.id, false).unwrap();
        let got = sessions.find(dir, "c1").unwrap().unwrap();
        assert_eq!(
            (got.runtime_session.as_str(), got.status),
            ("new", SessionStatus::Failed)
        );

        let mut again = sessions
            .ensure(
                dir,
                "c1",
                Legacy {
                    runtime: "claude",
                    session: "ignored",
                },
            )
            .unwrap();
        assert_eq!(again.id, s.id);
        sessions.start(&mut again, "codex", "local").unwrap();
        assert!(again.is_fresh());

        let moved = sessions.assign(dir, "c1", "rev").unwrap();
        assert_eq!(moved.agent_id, "rev");
        assert_eq!(sessions.list(dir).unwrap().len(), 1);
        sessions.forget(dir, "c1").unwrap();
        assert!(sessions.find(dir, "c1").unwrap().is_none());
    }
}
