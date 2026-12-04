use diesel::prelude::*;
use diesel::upsert::excluded;

use super::entities::{AccountEntity, AgentEntity, KvEntry, SessionEntity, ACCOUNT_SLOT};
use super::schema::{account, agent_sessions, agents, kv};
use super::Database;
use crate::domain::account::Session;
use crate::domain::agent::{Agent, AgentSession};
use crate::error::AppResult;
use crate::ports::{AgentCatalog, LocalDb, SessionStore};
use crate::shared::now_ms;

impl LocalDb for Database {
    fn get(&self, key: &str) -> AppResult<Option<String>> {
        self.with(|c| kv::table.find(key).select(kv::value).first(c).optional())
    }

    fn set(&self, key: &str, value: &str) -> AppResult<()> {
        let row = KvEntry {
            key: key.into(),
            value: value.into(),
        };
        self.with(|c| {
            diesel::insert_into(kv::table)
                .values(&row)
                .on_conflict(kv::key)
                .do_update()
                .set(kv::value.eq(excluded(kv::value)))
                .execute(c)
        })
        .map(drop)
    }

    fn load_session(&self) -> AppResult<Option<Session>> {
        self.with(|c| {
            account::table
                .find(ACCOUNT_SLOT)
                .select(AccountEntity::as_select())
                .first(c)
                .optional()
        })
        .map(|row| row.map(Session::from))
    }

    fn save_session(&self, s: &Session) -> AppResult<()> {
        let row = AccountEntity::from_session(s, now_ms());
        self.with(|c| {
            diesel::insert_into(account::table)
                .values(&row)
                .on_conflict(account::slot)
                .do_update()
                .set(&row)
                .execute(c)
        })
        .map(drop)
    }

    fn clear_session(&self) -> AppResult<()> {
        self.with(|c| diesel::delete(account::table).execute(c))
            .map(drop)
    }
}

impl AgentCatalog for Database {
    fn list(&self) -> AppResult<Vec<Agent>> {
        self.with(|c| {
            agents::table
                .order((agents::created_at.asc(), agents::id.asc()))
                .select(AgentEntity::as_select())
                .load(c)
        })
        .map(|rows| rows.into_iter().map(Agent::from).collect())
    }

    fn get(&self, id: &str) -> AppResult<Option<Agent>> {
        self.with(|c| {
            agents::table
                .find(id)
                .select(AgentEntity::as_select())
                .first(c)
                .optional()
        })
        .map(|row| row.map(Agent::from))
    }

    fn save(&self, agent: &Agent) -> AppResult<()> {
        let row = AgentEntity::from(agent);
        self.with(|c| {
            diesel::insert_into(agents::table)
                .values(&row)
                .on_conflict(agents::id)
                .do_update()
                .set((
                    agents::name.eq(excluded(agents::name)),
                    agents::description.eq(excluded(agents::description)),
                    agents::runtime.eq(excluded(agents::runtime)),
                    agents::instructions.eq(excluded(agents::instructions)),
                    agents::skills.eq(excluded(agents::skills)),
                    agents::updated_at.eq(excluded(agents::updated_at)),
                ))
                .execute(c)
        })
        .map(drop)
    }

    fn delete(&self, id: &str) -> AppResult<()> {
        self.with(|c| diesel::delete(agents::table.find(id)).execute(c))
            .map(drop)
    }
}

impl SessionStore for Database {
    fn get(&self, id: &str) -> AppResult<Option<AgentSession>> {
        self.with(|c| {
            agent_sessions::table
                .find(id)
                .select(SessionEntity::as_select())
                .first(c)
                .optional()
        })
        .map(|row| row.map(AgentSession::from))
    }

    fn find(&self, project: &str, conversation: &str) -> AppResult<Option<AgentSession>> {
        self.with(|c| {
            agent_sessions::table
                .filter(agent_sessions::project.eq(project))
                .filter(agent_sessions::conversation.eq(conversation))
                .select(SessionEntity::as_select())
                .first(c)
                .optional()
        })
        .map(|row| row.map(AgentSession::from))
    }

    fn list(&self, project: &str) -> AppResult<Vec<AgentSession>> {
        self.with(|c| {
            agent_sessions::table
                .filter(agent_sessions::project.eq(project))
                .order(agent_sessions::updated_at.desc())
                .select(SessionEntity::as_select())
                .load(c)
        })
        .map(|rows| rows.into_iter().map(AgentSession::from).collect())
    }

    fn save(&self, session: &AgentSession) -> AppResult<()> {
        let row = SessionEntity::from(session);
        self.with(|c| {
            diesel::insert_into(agent_sessions::table)
                .values(&row)
                .on_conflict(agent_sessions::id)
                .do_update()
                .set((
                    agent_sessions::agent_id.eq(excluded(agent_sessions::agent_id)),
                    agent_sessions::runtime.eq(excluded(agent_sessions::runtime)),
                    agent_sessions::host.eq(excluded(agent_sessions::host)),
                    agent_sessions::runtime_session.eq(excluded(agent_sessions::runtime_session)),
                    agent_sessions::status.eq(excluded(agent_sessions::status)),
                    agent_sessions::updated_at.eq(excluded(agent_sessions::updated_at)),
                ))
                .execute(c)
        })
        .map(drop)
    }

    fn delete(&self, id: &str) -> AppResult<()> {
        self.with(|c| diesel::delete(agent_sessions::table.find(id)).execute(c))
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Account;
    use crate::domain::agent::SessionStatus;
    use diesel::connection::SimpleConnection;
    use diesel::sqlite::SqliteConnection;

    fn session(name: &str) -> Session {
        Session {
            account: Account {
                id: "u1".into(),
                name: name.into(),
                email: None,
                avatar_url: Some("https://img/a.png".into()),
                provider: "github".into(),
            },
            token: "olm_x".into(),
            expires_at: 42,
        }
    }

    #[test]
    fn stores_values_and_one_session() {
        let db = Database::memory().unwrap();
        assert_eq!(LocalDb::get(&db, "onboarded").unwrap(), None);
        LocalDb::set(&db, "onboarded", "1").unwrap();
        LocalDb::set(&db, "onboarded", "2").unwrap();
        assert_eq!(
            LocalDb::get(&db, "onboarded").unwrap().as_deref(),
            Some("2")
        );

        assert_eq!(db.load_session().unwrap(), None);
        db.save_session(&session("A")).unwrap();
        db.save_session(&session("B")).unwrap();
        assert_eq!(db.load_session().unwrap(), Some(session("B")));
        db.clear_session().unwrap();
        assert_eq!(db.load_session().unwrap(), None);
    }

    #[test]
    fn reopening_keeps_data_and_skips_applied_migrations() {
        let path =
            std::env::temp_dir().join(format!("officellm-db-{}.sqlite", crate::shared::new_id()));
        LocalDb::set(&Database::open(&path).unwrap(), "k", "v").unwrap();
        let db = Database::open(&path).unwrap();
        assert_eq!(LocalDb::get(&db, "k").unwrap().as_deref(), Some("v"));
        drop(db);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    #[test]
    fn agents_round_trip_and_update_in_place() {
        let db = Database::memory().unwrap();
        let mut a = Agent {
            id: "rev".into(),
            name: "Phản biện".into(),
            runtime: Some("claude".into()),
            skills: vec!["review".into()],
            created: 1,
            updated: 1,
            ..Default::default()
        };
        AgentCatalog::save(&db, &a).unwrap();
        a.name = "Phản biện 2".into();
        a.updated = 2;
        AgentCatalog::save(&db, &a).unwrap();
        let got = AgentCatalog::get(&db, "rev").unwrap().unwrap();
        assert_eq!(got, a);
        assert_eq!(AgentCatalog::list(&db).unwrap().len(), 1);
        AgentCatalog::delete(&db, "rev").unwrap();
        assert!(AgentCatalog::get(&db, "rev").unwrap().is_none());
    }

    #[test]
    fn sessions_are_unique_per_conversation_and_listed_newest_first() {
        let db = Database::memory().unwrap();
        let s = |id: &str, conv: &str, updated: u64| AgentSession {
            id: id.into(),
            project: "/p".into(),
            conversation: conv.into(),
            agent_id: "writer".into(),
            runtime: "claude".into(),
            host: "local".into(),
            updated,
            ..Default::default()
        };
        SessionStore::save(&db, &s("a", "c1", 1)).unwrap();
        SessionStore::save(&db, &s("b", "c2", 5)).unwrap();
        assert!(SessionStore::save(&db, &s("dup", "c1", 9)).is_err());
        let mut a = SessionStore::find(&db, "/p", "c1").unwrap().unwrap();
        a.runtime_session = "rs".into();
        a.status = SessionStatus::Running;
        SessionStore::save(&db, &a).unwrap();
        assert_eq!(SessionStore::get(&db, "a").unwrap().unwrap(), a);
        let ids: Vec<String> = SessionStore::list(&db, "/p")
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(ids, ["b", "a"]);
        SessionStore::delete(&db, "a").unwrap();
        assert!(SessionStore::find(&db, "/p", "c1").unwrap().is_none());
    }

    #[test]
    fn upgrades_a_database_created_before_the_orm() {
        let path = std::env::temp_dir().join(format!(
            "officellm-legacy-{}.sqlite",
            crate::shared::new_id()
        ));
        {
            let mut c = SqliteConnection::establish(&path.to_string_lossy()).unwrap();
            c.batch_execute(
                "CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE account (slot INTEGER PRIMARY KEY CHECK (slot = 1), user_id TEXT NOT NULL,
                   name TEXT NOT NULL, email TEXT, avatar_url TEXT, provider TEXT NOT NULL, token TEXT NOT NULL,
                   expires_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
                 INSERT INTO kv VALUES ('onboarded', '1');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(
            LocalDb::get(&db, "onboarded").unwrap().as_deref(),
            Some("1")
        );
        assert!(AgentCatalog::list(&db).unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }
}
