use diesel::prelude::*;

use super::schema::{account, agent_sessions, agents, kv};
use crate::domain::account::{Account, Session};
use crate::domain::agent::{Agent, AgentSession, SessionStatus};

pub const ACCOUNT_SLOT: i32 = 1;

#[derive(Queryable, Selectable, Insertable, AsChangeset, Debug, Clone)]
#[diesel(table_name = kv, check_for_backend(diesel::sqlite::Sqlite))]
pub struct KvEntry {
    pub key: String,
    pub value: String,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset, Debug, Clone)]
#[diesel(table_name = account, check_for_backend(diesel::sqlite::Sqlite), treat_none_as_null = true)]
pub struct AccountEntity {
    pub slot: i32,
    pub user_id: String,
    pub name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub provider: String,
    pub token: String,
    pub expires_at: i64,
    pub updated_at: i64,
}

impl AccountEntity {
    pub fn from_session(s: &Session, now: u64) -> Self {
        let a = &s.account;
        Self {
            slot: ACCOUNT_SLOT,
            user_id: a.id.clone(),
            name: a.name.clone(),
            email: a.email.clone(),
            avatar_url: a.avatar_url.clone(),
            provider: a.provider.clone(),
            token: s.token.clone(),
            expires_at: s.expires_at as i64,
            updated_at: now as i64,
        }
    }
}

impl From<AccountEntity> for Session {
    fn from(e: AccountEntity) -> Self {
        Session {
            account: Account {
                id: e.user_id,
                name: e.name,
                email: e.email,
                avatar_url: e.avatar_url,
                provider: e.provider,
            },
            token: e.token,
            expires_at: e.expires_at as u64,
        }
    }
}

#[derive(Queryable, Selectable, Insertable, AsChangeset, Debug, Clone)]
#[diesel(table_name = agents, check_for_backend(diesel::sqlite::Sqlite), treat_none_as_null = true)]
pub struct AgentEntity {
    pub id: String,
    pub name: String,
    pub description: String,
    pub runtime: Option<String>,
    pub instructions: String,
    pub skills: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<&Agent> for AgentEntity {
    fn from(a: &Agent) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            description: a.description.clone(),
            runtime: a.runtime.clone(),
            instructions: a.instructions.clone(),
            skills: serde_json::to_string(&a.skills).unwrap_or_else(|_| "[]".into()),
            created_at: a.created as i64,
            updated_at: a.updated as i64,
        }
    }
}

impl From<AgentEntity> for Agent {
    fn from(e: AgentEntity) -> Self {
        Agent {
            id: e.id,
            name: e.name,
            description: e.description,
            runtime: e.runtime,
            instructions: e.instructions,
            skills: serde_json::from_str(&e.skills).unwrap_or_default(),
            builtin: false,
            created: e.created_at as u64,
            updated: e.updated_at as u64,
        }
    }
}

#[derive(Queryable, Selectable, Insertable, AsChangeset, Debug, Clone)]
#[diesel(table_name = agent_sessions, check_for_backend(diesel::sqlite::Sqlite))]
pub struct SessionEntity {
    pub id: String,
    pub project: String,
    pub conversation: String,
    pub agent_id: String,
    pub runtime: String,
    pub host: String,
    pub runtime_session: String,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<&AgentSession> for SessionEntity {
    fn from(s: &AgentSession) -> Self {
        Self {
            id: s.id.clone(),
            project: s.project.clone(),
            conversation: s.conversation.clone(),
            agent_id: s.agent_id.clone(),
            runtime: s.runtime.clone(),
            host: s.host.clone(),
            runtime_session: s.runtime_session.clone(),
            status: s.status.as_str().into(),
            created_at: s.created as i64,
            updated_at: s.updated as i64,
        }
    }
}

impl From<SessionEntity> for AgentSession {
    fn from(e: SessionEntity) -> Self {
        AgentSession {
            id: e.id,
            project: e.project,
            conversation: e.conversation,
            agent_id: e.agent_id,
            runtime: e.runtime,
            host: e.host,
            runtime_session: e.runtime_session,
            status: SessionStatus::parse(&e.status),
            created: e.created_at as u64,
            updated: e.updated_at as u64,
        }
    }
}
