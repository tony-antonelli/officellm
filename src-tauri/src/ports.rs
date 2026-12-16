use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::domain::account::{Account, Callback, Session};
use crate::domain::agent::{Agent, AgentSession};
use crate::domain::build::{BuildState, CompileOutput};
use crate::domain::catalog::{
    CodeMap, DocType, FileStat, FolderMap, IndexItem, LlmInfo, Recent, RemoteCatalog,
    RuntimeChoices, SearchStats, SeenTruth, SourceFile, Template, TemplatePreview, TextCopy,
    TurnOptions,
};
use crate::domain::chat::{ChatEvent, FileRef, LogEntry, UsageRecord};
use crate::domain::history::{FileMap, Version};
use crate::domain::plugin::{MarketPlugin, PluginManifest, PluginSource, RunOutcome};
use crate::domain::project::{EntryKind, Manifest};
use crate::domain::skill::{InstalledSkill, MarketSkill, SkillScope, SkillSource};
use crate::domain::sync::{
    Author, CloudProject, CloudVersion, Comment, EventPage, EventQuery, Invite, InviteInfo, Limits,
    Members, Peer, Presence, Role, SyncMeta, SyncState, SyncStatus,
};
use crate::error::AppResult;

pub trait ProjectStore: Send + Sync {
    fn exists(&self, dir: &Path) -> bool;
    fn create_dir(&self, dir: &Path) -> AppResult<()>;
    fn ensure_layout(&self, dir: &Path) -> AppResult<()>;
    fn load(&self, dir: &Path) -> AppResult<Manifest>;
    fn save(&self, dir: &Path, m: &Manifest) -> AppResult<()>;
    fn update(
        &self,
        dir: &Path,
        f: &mut dyn FnMut(&mut Manifest) -> AppResult<()>,
    ) -> AppResult<Manifest>;

    fn write_agent_guide(&self, dir: &Path, content: &str) -> AppResult<()>;
    fn list_skills(&self, dir: &Path) -> Vec<String>;

    fn entry_kind(&self, path: &Path) -> EntryKind;
    fn import_resource(&self, dir: &Path, src: &Path) -> AppResult<String>;
    fn save_attachment(&self, dir: &Path, name: &str, bytes: &[u8]) -> AppResult<PathBuf>;
    fn attachments_dir(&self, dir: &Path) -> PathBuf;
    fn prune_attachments(&self, _dir: &Path, _min_age_ms: u64) -> usize {
        0
    }
    fn source_files(&self, dir: &Path, extensions: &[&str]) -> Vec<SourceFile>;
    fn changed_after(&self, _dir: &Path, _at_ms: u64, _wanted: &dyn Fn(&Path) -> bool) -> bool {
        false
    }
    fn read_source(&self, dir: &Path, rel: &str) -> AppResult<String>;
    fn write_source(&self, dir: &Path, rel: &str, text: &str) -> AppResult<()>;
    fn stat(&self, paths: &[String]) -> Vec<FileStat>;
    fn read_bytes(&self, path: &Path) -> AppResult<Vec<u8>>;
    fn copy_file(&self, from: &Path, to: &Path) -> AppResult<()>;

    fn append_log(&self, dir: &Path, conv: &str, entry: &LogEntry);
    fn read_log(&self, dir: &Path, conv: &str) -> Vec<Value>;
    fn has_log(&self, dir: &Path, conv: &str) -> bool;
    fn delete_log(&self, dir: &Path, conv: &str);
    fn read_truth_seen(&self, dir: &Path, conv: &str) -> Option<Vec<SeenTruth>>;
    fn write_truth_seen(&self, dir: &Path, conv: &str, seen: &[SeenTruth]);
    fn folder_map(&self, path: &Path) -> FolderMap;
    fn find_documents(&self, folder: &Path, limit: usize) -> Vec<PathBuf>;
    fn text_lookup(&self, dir: &Path, docs: &[PathBuf]) -> Vec<TextCopy>;
    fn text_extract(&self, dir: &Path, docs: &[PathBuf]);
    fn code_map(&self, dir: &Path, folder: &Path) -> Option<CodeMap>;
    fn code_maps_sync(&self, dir: &Path, folders: &[PathBuf]);
    fn text_files(&self, folder: &Path, limit: usize) -> Vec<PathBuf>;
    fn search_sync(&self, dir: &Path, items: &[IndexItem]);
    fn search_stats(&self, dir: &Path) -> Option<SearchStats>;
    fn search_command(&self) -> Option<String>;
    fn append_usage(&self, dir: &Path, record: &UsageRecord);
    fn read_sync_state(&self, dir: &Path) -> Option<SyncState>;
    fn write_sync_state(&self, dir: &Path, state: Option<&SyncState>) -> AppResult<()>;
}

pub struct Capture {
    pub files: FileMap,
    pub pdf: Option<String>,
}

pub trait HistoryStore: Send + Sync {
    fn capture(&self, dir: &Path, pdf: Option<&Path>) -> AppResult<Capture>;
    fn read_blob(&self, dir: &Path, hash: &str) -> AppResult<Vec<u8>>;
    fn put_blob(&self, dir: &Path, bytes: &[u8]) -> AppResult<String>;
    fn has_blob(&self, dir: &Path, hash: &str) -> bool {
        self.read_blob(dir, hash).is_ok()
    }
    fn project_files(&self, dir: &Path) -> Vec<(PathBuf, u64)>;
    fn tree_files(&self, root: &Path) -> Vec<(PathBuf, u64)>;
    fn save(&self, dir: &Path, v: &Version) -> AppResult<()>;
    fn list(&self, dir: &Path) -> Vec<Version>;
    fn read_file(&self, dir: &Path, rel: &str) -> Option<Vec<u8>>;
    fn write_file(&self, dir: &Path, rel: &str, bytes: &[u8]) -> AppResult<()>;
    fn remove_file(&self, dir: &Path, rel: &str) -> AppResult<()>;
    fn remove_blob(&self, _dir: &Path, _hash: &str) -> AppResult<()> {
        Ok(())
    }
}

pub trait DocumentPacker: Send + Sync {
    fn pack(&self, dir: &Path, dest: &Path, name: &str) -> AppResult<PathBuf>;
}

pub trait RecentStore: Send + Sync {
    fn list(&self) -> Vec<Recent>;
    fn touch(&self, entry: Recent);
    fn remove(&self, path: &str);
}

pub trait CatalogSource: Send + Sync {
    fn catalog(&self) -> AppResult<RemoteCatalog>;
    fn template_archive(&self, id: &str) -> AppResult<SkillArchive>;
    fn template_preview(&self, _id: &str) -> AppResult<Option<TemplatePreview>> {
        Ok(None)
    }
}

pub trait TemplateCatalog: Send + Sync {
    fn list(&self) -> Vec<Template>;
    fn doc_types(&self) -> Vec<DocType>;
    fn instantiate(&self, id: &str, dest: &Path, project_name: &str) -> AppResult<Template>;
    fn preview(&self, _id: &str) -> AppResult<Option<TemplatePreview>> {
        Ok(None)
    }
}

pub trait DocumentCompiler: Send + Sync {
    fn kind(&self) -> &str;
    fn label(&self) -> &str;
    fn source_extensions(&self) -> &[&str];
    fn is_source(&self, rel: &Path) -> bool;
    fn output(&self, dir: &Path, m: &Manifest) -> PathBuf;
    fn compile(&self, dir: &Path, m: &Manifest) -> CompileOutput;
    fn agent_notes(&self, m: &Manifest) -> String;
}

pub trait WatchGuard: Send {}

pub trait FileWatcher: Send + Sync {
    fn watch(
        &self,
        dir: &Path,
        on_change: Box<dyn Fn(PathBuf) + Send>,
    ) -> AppResult<Box<dyn WatchGuard>>;
}

pub trait EventSink: Send + Sync {
    fn chat(&self, conv: &str, ev: &ChatEvent);
    fn build(&self, state: &BuildState);
    fn sync(&self, _status: &SyncStatus) {}
    fn presence(&self, _presence: &Presence) {}
    fn fetch(&self, _progress: &crate::domain::sync::FetchProgress) {}
    fn transfer(&self, _transfer: &crate::domain::sync::Transfer) {}
}

pub struct TurnRequest {
    pub dir: PathBuf,
    pub session: String,
    pub text: String,
    pub files: Vec<FileRef>,
    pub extra_dirs: Vec<PathBuf>,
    pub system_note: String,
    pub env: Vec<(String, String)>,
    pub options: TurnOptions,
    pub tools: Option<ToolServer>,
    pub learn: bool,
}

pub const TOOL_SERVER_NAME: &str = "officellm";
pub const TOOL_TOKEN_ENV: &str = "OFFICELLM_MCP_TOKEN";

#[derive(Clone, Debug, PartialEq)]
pub struct ToolServer {
    pub url: String,
    pub token: String,
    pub config: PathBuf,
}

pub trait ToolHost: Send + Sync {
    fn tools(&self) -> Vec<Value>;
    fn call(&self, name: &str, args: Value) -> AppResult<Value>;
}

pub trait AppUi: Send + Sync {
    fn confirm(&self, message: &str) -> bool;
    fn action(&self, action: Value);
    fn trash(&self, path: &Path) -> AppResult<()>;
}

pub trait TurnSink: Send + Sync {
    fn event(&self, ev: ChatEvent);
    fn auto_allow(&self, tool: &str, input: &Value) -> bool;
    fn finish(&self, code: Option<i32>, stderr: String);
}

pub trait TurnHandle: Send + Sync {
    fn stop(&self);
    fn answer_permission(&self, request_id: &str, allow: bool, input: &Value) -> AppResult<()>;
}

pub trait AgentRuntime: Send + Sync {
    fn id(&self) -> &str;
    fn info(&self) -> LlmInfo;
    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>>;
    fn choices(&self) -> RuntimeChoices {
        RuntimeChoices::default()
    }
}

pub trait AgentCatalog: Send + Sync {
    fn list(&self) -> AppResult<Vec<Agent>>;
    fn get(&self, id: &str) -> AppResult<Option<Agent>>;
    fn save(&self, agent: &Agent) -> AppResult<()>;
    fn delete(&self, id: &str) -> AppResult<()>;
}

pub trait SessionStore: Send + Sync {
    fn get(&self, id: &str) -> AppResult<Option<AgentSession>>;
    fn find(&self, project: &str, conversation: &str) -> AppResult<Option<AgentSession>>;
    fn list(&self, project: &str) -> AppResult<Vec<AgentSession>>;
    fn save(&self, session: &AgentSession) -> AppResult<()>;
    fn delete(&self, id: &str) -> AppResult<()>;
}

pub struct RunSpec<'a> {
    pub session: &'a AgentSession,
    pub agent: &'a Agent,
    pub project_dir: &'a Path,
    pub extra_dirs: Vec<PathBuf>,
    pub brief: &'a str,
}

pub trait RunWorkspace: Send + Sync {
    fn workdir(&self) -> &Path;
    fn extra_dirs(&self) -> Vec<PathBuf>;
    fn env(&self) -> Vec<(String, String)>;
    fn release(&self, ok: bool);
}

pub trait RunHost: Send + Sync {
    fn id(&self) -> &str;
    fn prepare(&self, spec: RunSpec<'_>) -> AppResult<Box<dyn RunWorkspace>>;
}

pub trait SkillStore: Send + Sync {
    fn list(&self, root: &Path, scope: SkillScope) -> Vec<InstalledSkill>;
    fn install(
        &self,
        root: &Path,
        name: &str,
        archive: &[u8],
        source: &SkillSource,
    ) -> AppResult<()>;
    fn remove(&self, root: &Path, name: &str) -> AppResult<()>;
    fn import(&self, root: &Path, from: &Path, installed: u64) -> AppResult<Vec<String>>;
}

pub struct SkillArchive {
    pub bytes: Vec<u8>,
    pub version: String,
    pub sha256: String,
}

pub trait SkillMarket: Send + Sync {
    fn list(&self, query: &str) -> AppResult<Vec<MarketSkill>>;
    fn archive(&self, id: &str) -> AppResult<SkillArchive>;
}

pub struct PluginArchive {
    pub bytes: Vec<u8>,
    pub version: String,
    pub sha256: String,
    pub platform: String,
}

pub trait PluginMarket: Send + Sync {
    fn list(&self, query: &str, platform: &str) -> AppResult<Vec<MarketPlugin>>;
    fn archive(&self, id: &str, platform: &str) -> AppResult<PluginArchive>;
    fn archive_with(
        &self,
        id: &str,
        platform: &str,
        progress: &dyn Fn(u64, u64),
    ) -> AppResult<PluginArchive> {
        let a = self.archive(id, platform)?;
        let n = a.bytes.len() as u64;
        progress(n, n);
        Ok(a)
    }
}

pub trait PluginStore: Send + Sync {
    fn folders(&self, root: &Path) -> Vec<PathBuf>;
    fn read(&self, dir: &Path) -> Option<(PluginManifest, Option<PluginSource>)>;
    fn install_archive(
        &self,
        root: &Path,
        name: &str,
        archive: &[u8],
        source: &PluginSource,
    ) -> AppResult<()>;
    fn install_folder(&self, root: &Path, from: &Path, platform: &str) -> AppResult<String>;
    fn install_bin(&self, dir: &Path, archive: &[u8]) -> AppResult<()>;
    fn remove(&self, root: &Path, name: &str) -> AppResult<()>;
    fn fingerprint(&self, dir: &Path) -> String;
}

pub struct ExecSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub timeout: std::time::Duration,
}

pub trait PluginRunner: Send + Sync {
    fn exec(&self, spec: ExecSpec) -> AppResult<RunOutcome>;
    fn which(&self, program: &str) -> Option<PathBuf>;
}

pub trait LocalDb: Send + Sync {
    fn get(&self, key: &str) -> AppResult<Option<String>>;
    fn set(&self, key: &str, value: &str) -> AppResult<()>;
    fn load_session(&self) -> AppResult<Option<Session>>;
    fn save_session(&self, s: &Session) -> AppResult<()>;
    fn clear_session(&self) -> AppResult<()>;
}

pub struct Exchanged {
    pub token: String,
    pub expires_at: u64,
    pub account: Account,
}

pub enum Remote<T> {
    Ok(T),
    Unauthorized,
}

pub trait CloudAuth: Send + Sync {
    fn base_url(&self) -> String;
    fn providers(&self) -> AppResult<Vec<String>>;
    fn exchange(&self, code: &str, verifier: &str, device: &str) -> AppResult<Exchanged>;
    fn me(&self, token: &str) -> AppResult<Remote<Account>>;
    fn logout(&self, token: &str) -> AppResult<()>;
}

pub trait PendingRedirect: Send {
    fn port(&self) -> u16;
    fn wait(&self, stop: &dyn Fn() -> bool) -> AppResult<Callback>;
}

pub trait RedirectListener: Send + Sync {
    fn bind(&self) -> AppResult<Box<dyn PendingRedirect>>;
}

pub trait UrlOpener: Send + Sync {
    fn open(&self, url: &str) -> AppResult<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudFail {
    Offline(String),
    Unauthorized,
    NotFound,
    Forbidden,
    Conflict,
    Other(String),
}

pub type CloudResult<T> = Result<T, CloudFail>;

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Head {
        head: String,
        author: Option<Author>,
    },
    Presence(Vec<Peer>),
    Tick,
}

pub trait LiveConn: Send {
    fn next(&mut self) -> CloudResult<LiveEvent>;
    fn send(&mut self, text: &str) -> CloudResult<()>;
}

impl From<CloudFail> for crate::error::AppError {
    fn from(f: CloudFail) -> Self {
        crate::error::AppError::msg(match f {
            CloudFail::Offline(e) => tr!(
                "Không kết nối được OfficeLLM. Hãy kiểm tra mạng rồi thử lại. ({})",
                "Could not reach the OfficeLLM server ({}).",
                e
            ),
            CloudFail::Unauthorized => tr!(
                "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại.",
                "Your session expired. Please sign in again."
            ),
            CloudFail::NotFound => tr!(
                "Dự án không còn trên đám mây, hoặc bạn không còn quyền mở dự án này.",
                "The project is no longer in the cloud or you lost access."
            ),
            CloudFail::Forbidden => tr!(
                "Bạn không có quyền làm việc này trong dự án.",
                "You do not have permission to do this in the project."
            ),
            CloudFail::Conflict => tr!(
                "Dự án vừa được người khác cập nhật. Hãy thử lại.",
                "The cloud project just changed. Please try again."
            ),
            CloudFail::Other(e) => e,
        })
    }
}

pub trait ProjectCloud: Send + Sync {
    fn create(&self, token: &str, name: &str, kind: &str) -> CloudResult<CloudProject>;
    fn list(&self, token: &str) -> CloudResult<Vec<CloudProject>>;
    fn head(&self, token: &str, id: &str) -> CloudResult<(CloudProject, Option<CloudVersion>)>;
    fn missing(&self, token: &str, id: &str, hashes: &[String]) -> CloudResult<Vec<String>>;
    fn upload(&self, token: &str, id: &str, hash: &str, bytes: &[u8]) -> CloudResult<()>;
    fn download(&self, token: &str, id: &str, hash: &str) -> CloudResult<Vec<u8>>;
    fn commit(
        &self,
        token: &str,
        id: &str,
        parent: Option<&str>,
        message: &str,
        meta: &SyncMeta,
        files: &FileMap,
    ) -> CloudResult<CloudVersion>;
    fn versions(&self, _token: &str, _id: &str, _limit: usize) -> CloudResult<Vec<CloudVersion>> {
        Err(CloudFail::Other("version list unavailable".into()))
    }
    fn version(&self, _token: &str, _id: &str, _vid: &str) -> CloudResult<CloudVersion> {
        Err(CloudFail::Other("version unavailable".into()))
    }
    fn limits(&self, _token: &str, _project: Option<&str>) -> CloudResult<Limits> {
        Err(CloudFail::Other("limits unavailable".into()))
    }
    fn members(&self, token: &str, id: &str) -> CloudResult<Members>;
    fn events(&self, _token: &str, _id: &str, _q: &EventQuery) -> CloudResult<EventPage> {
        Err(CloudFail::Other("audit log unavailable".into()))
    }
    fn set_role(&self, token: &str, id: &str, user: &str, role: Role) -> CloudResult<()>;
    fn remove_member(&self, token: &str, id: &str, user: &str) -> CloudResult<()>;
    fn invite(&self, token: &str, id: &str, role: Role) -> CloudResult<Invite>;
    fn invites(&self, _token: &str, _id: &str) -> CloudResult<Vec<InviteInfo>> {
        Err(CloudFail::Other("invite list unavailable".into()))
    }
    fn revoke_invite(&self, _token: &str, _id: &str, _invite: &str) -> CloudResult<()> {
        Err(CloudFail::Other("invite revoke unavailable".into()))
    }
    fn invitee(&self, _token: &str, _id: &str, _email: &str) -> CloudResult<serde_json::Value> {
        Err(CloudFail::Other("invite by email unavailable".into()))
    }
    fn invite_email(
        &self,
        _token: &str,
        _id: &str,
        _email: &str,
        _role: Role,
    ) -> CloudResult<serde_json::Value> {
        Err(CloudFail::Other("invite by email unavailable".into()))
    }
    fn invite_preview(&self, _token: &str, _invite: &str) -> CloudResult<serde_json::Value> {
        Err(CloudFail::Other("invite preview unavailable".into()))
    }
    fn seen(&self, _token: &str, _id: &str) -> CloudResult<()> {
        Err(CloudFail::Other("seen marker unavailable".into()))
    }
    fn comments(&self, _token: &str, _id: &str, _path: Option<&str>) -> CloudResult<Vec<Comment>> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn add_comment(
        &self,
        _token: &str,
        _id: &str,
        _path: &str,
        _line: u64,
        _quote: &str,
        _body: &str,
    ) -> CloudResult<Comment> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn edit_comment(
        &self,
        _token: &str,
        _id: &str,
        _cid: &str,
        _body: Option<&str>,
        _resolved: Option<bool>,
    ) -> CloudResult<Comment> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn delete_comment(&self, _token: &str, _id: &str, _cid: &str) -> CloudResult<()> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn reply_comment(
        &self,
        _token: &str,
        _id: &str,
        _parent: &str,
        _body: &str,
    ) -> CloudResult<Comment> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn react_comment(
        &self,
        _token: &str,
        _id: &str,
        _cid: &str,
        _emoji: &str,
    ) -> CloudResult<Comment> {
        Err(CloudFail::Other("comments unavailable".into()))
    }
    fn notifications(&self, _token: &str) -> CloudResult<serde_json::Value> {
        Err(CloudFail::Other("notifications unavailable".into()))
    }
    fn read_notifications(&self, _token: &str, _ids: Option<&[String]>) -> CloudResult<()> {
        Err(CloudFail::Other("notifications unavailable".into()))
    }
    fn notify_prefs(&self, _token: &str, _email: Option<bool>) -> CloudResult<serde_json::Value> {
        Err(CloudFail::Other("notifications unavailable".into()))
    }
    fn accept(&self, token: &str, invite: &str) -> CloudResult<CloudProject>;
    fn live(&self, _token: &str, _id: &str, _device: &str) -> CloudResult<Box<dyn LiveConn>> {
        Err(CloudFail::Other("live channel unavailable".into()))
    }
    fn share(&self, _token: &str, _id: &str) -> CloudResult<Value> {
        Err(CloudFail::Other("link sharing unavailable".into()))
    }
    fn set_share(&self, _token: &str, _id: &str, _on: bool) -> CloudResult<Value> {
        Err(CloudFail::Other("link sharing unavailable".into()))
    }
    fn upload_share_build(
        &self,
        _token: &str,
        _id: &str,
        _kind: &str,
        _bytes: &[u8],
    ) -> CloudResult<()> {
        Err(CloudFail::Other("link sharing unavailable".into()))
    }
    fn shared_access(&self, _token: &str, _share: &str) -> CloudResult<Value> {
        Err(CloudFail::Other("link sharing unavailable".into()))
    }
    fn shared_file(&self, _share: &str) -> CloudResult<Vec<u8>> {
        Err(CloudFail::Other("link sharing unavailable".into()))
    }
}
