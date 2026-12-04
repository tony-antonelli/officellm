pub mod account;
pub mod agents;
pub mod build;
pub mod chat;
pub mod history;
pub mod projects;
pub mod settings;
pub mod skills;
pub mod sync;

use std::sync::Arc;

use crate::application::account::AccountService;
use crate::application::agents::{AgentService, SessionService};
use crate::application::builds::BuildService;
use crate::application::chat::ChatService;
use crate::application::history::HistoryService;
use crate::application::projects::ProjectService;
use crate::application::skills::SkillService;
use crate::application::sync::SyncService;

pub struct AppState {
    pub projects: Arc<ProjectService>,
    pub builds: Arc<BuildService>,
    pub chats: Arc<ChatService>,
    pub history: Arc<HistoryService>,
    pub accounts: Arc<AccountService>,
    pub agents: Arc<AgentService>,
    pub sessions: Arc<SessionService>,
    pub skills: Arc<SkillService>,
    pub sync: Arc<SyncService>,
}
