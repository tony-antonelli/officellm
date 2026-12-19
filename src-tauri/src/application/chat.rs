use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::agents::{AgentService, Legacy, SessionService};
use super::guide;
use super::history::{Checkpoint, HistoryService};
use super::plugins::PluginService;
use super::registry::{Compilers, Hosts, Llms};
use super::scope::ProjectScope;
use super::skills::SkillService;
use super::study;
use super::suggest;
use crate::domain::catalog::{Access, LlmInfo, RuntimeChoices, StudyItem, TurnOptions};
use crate::domain::chat::{
    is_plain_call, permission_key, ChatEvent, FileRef, LogEntry, UsageRecord,
};
use crate::domain::history::Origin;
use crate::domain::project::{Change, EntryKind, Suggestion, ASSISTANT_KIND};
use crate::domain::skill::SkillScope;
use crate::error::{AppError, AppResult};
use crate::ports::{
    EventSink, ProjectStore, RunSpec, RunWorkspace, ToolServer, TurnHandle, TurnRequest, TurnSink,
};
use crate::shared::{head, now_ms};

const LAST_PREVIEW: usize = 160;
const LABEL_LEN: usize = 80;
const DEFAULT_PURPOSE: &str = "discuss the document";

#[derive(Default)]
struct Turn {
    handle: Option<Arc<dyn TurnHandle>>,
    pending: HashMap<String, (String, Value)>,
}

#[derive(Default)]
struct Shared {
    turns: Mutex<HashMap<String, Turn>>,
    always: Mutex<HashSet<String>>,
}

pub struct AgentDeps {
    pub agents: Arc<AgentService>,
    pub sessions: Arc<SessionService>,
    pub skills: Arc<SkillService>,
    pub plugins: Option<Arc<PluginService>>,
    pub hosts: Hosts,
}

pub struct ChatService {
    store: Arc<dyn ProjectStore>,
    llms: Llms,
    agents: AgentDeps,
    compilers: Compilers,
    sink: Arc<dyn EventSink>,
    history: Arc<HistoryService>,
    clock_label: fn() -> String,
    shared: Arc<Shared>,
    tools: OnceLock<ToolServer>,
    questions: Mutex<HashMap<PathBuf, (String, Vec<String>)>>,
    study: Arc<study::Jobs>,
}

pub struct StudyRequest {
    pub dir: PathBuf,
    pub tool: String,
    pub title: String,
    pub source: String,
    pub prompt: String,
    pub llm: String,
}

pub struct SendTurn {
    pub dir: PathBuf,
    pub conv: String,
    pub prompt: String,
    pub files: Vec<FileRef>,
    pub display: Value,
    pub options: TurnOptions,
}

impl ChatService {
    pub fn new(
        store: Arc<dyn ProjectStore>,
        llms: Llms,
        agents: AgentDeps,
        compilers: Compilers,
        sink: Arc<dyn EventSink>,
        history: Arc<HistoryService>,
        clock_label: fn() -> String,
    ) -> Self {
        Self {
            store,
            llms,
            agents,
            compilers,
            sink,
            history,
            clock_label,
            shared: Default::default(),
            tools: OnceLock::new(),
            questions: Mutex::new(HashMap::new()),
            study: Arc::default(),
        }
    }

    pub fn attach_tools(&self, server: ToolServer) {
        let _ = self.tools.set(server);
    }

    pub fn tools(&self) -> Option<&ToolServer> {
        self.tools.get()
    }

    pub fn choices(&self, llm: &str) -> AppResult<RuntimeChoices> {
        Ok(self.llms.get(llm)?.choices())
    }

    fn helper_runtime(&self, llm: &str) -> AppResult<Arc<dyn crate::ports::AgentRuntime>> {
        match self.llms.get(llm) {
            Ok(r) if r.info().available => Ok(r),
            _ => self
                .llms
                .all()
                .iter()
                .find(|r| r.info().available)
                .cloned()
                .ok_or_else(|| {
                    AppError::msg(tr!(
                        "Chưa có AI nào trên máy để gợi ý.",
                        "No AI is installed on this computer to make suggestions."
                    ))
                }),
        }
    }

    pub fn learn_sources(&self, dir: &Path) -> Vec<crate::domain::catalog::LearnSource> {
        let own = self.store.source_files(dir, &["tex", "md", "typ"]);
        super::learn::source_list(self.store.as_ref(), dir, &own)
    }

    pub fn study_list(&self, dir: &Path) -> Vec<StudyItem> {
        self.study.list(self.store.as_ref(), dir)
    }

    pub fn study_delete(&self, dir: &Path, id: &str) -> AppResult<()> {
        self.study.remove(self.store.as_ref(), dir, id)
    }

    pub fn study_create(&self, req: StudyRequest) -> AppResult<StudyItem> {
        let StudyRequest {
            dir,
            tool,
            title,
            source,
            prompt,
            llm,
        } = req;
        let m = self.store.load(&dir)?;
        if !matches!(m.kind(), "docs" | "slides") {
            return Err(tr!(
                "Chế độ học chỉ có ở dự án tài liệu và slide.",
                "Learn mode is only for document and slide projects."
            )
            .into());
        }
        let runtime = self.helper_runtime(&llm)?;
        let src = guide::sources_with_texts(self.store.as_ref(), &dir, &m);
        let _ = guide::write_guide(self.store.as_ref(), &self.compilers, &dir, &m, &src);
        let label = self
            .compilers
            .for_kind(m.kind())
            .map(|x| x.label().to_string())
            .unwrap_or_else(|_| m.kind().to_string());
        let body = guide::context_body(
            &m,
            &src,
            "make study material from the project",
            runtime.id(),
            &label,
            &(self.clock_label)(),
        );
        let mut extra_dirs = vec![self.store.attachments_dir(&dir)];
        for t in &src.present {
            let p = Path::new(&t.path);
            let d = if t.kind != EntryKind::File {
                Some(p.to_path_buf())
            } else {
                p.parent().map(Path::to_path_buf)
            };
            extra_dirs.extend(d.filter(|d| !d.as_os_str().is_empty()));
        }
        let mut note = guide::learn_note(m.kind(), self.store.search_command().as_deref());
        note.push_str("\n\n");
        note.push_str(&guide::reply_language(crate::shared::language()));
        let turn = TurnRequest {
            dir: dir.clone(),
            session: String::new(),
            text: format!("{}\n\n{prompt}", guide::wrap_context(&body)),
            files: Vec::new(),
            extra_dirs,
            system_note: note,
            env: Vec::new(),
            options: TurnOptions {
                access: Some(Access::Plan),
                ..TurnOptions::default()
            }
            .clean(),
            tools: None,
            learn: true,
        };
        let item = StudyItem {
            id: crate::shared::new_id(),
            tool,
            title,
            source,
            prompt,
            created: now_ms(),
            ..StudyItem::default()
        };
        self.study.add(self.store.as_ref(), &dir, item.clone())?;
        study::Job {
            store: self.store.clone(),
            jobs: self.study.clone(),
            dir,
            id: item.id.clone(),
            runtime,
        }
        .spawn(turn);
        Ok(item)
    }

    pub fn learn_questions(&self, dir: &Path) -> AppResult<Vec<String>> {
        let m = self.store.load(dir)?;
        let own = if m.kind() == "sheets" {
            super::learn::sheets_outline(self.store.as_ref(), dir, m.main_file())
        } else {
            super::learn::headings(&self.store.source_files(dir, &["tex", "md", "typ"]))
        };
        let knowledge = super::learn::knowledge_outline(self.store.as_ref(), dir);
        if own.is_empty() && knowledge.is_empty() {
            return Ok(vec![]);
        }
        let prompt =
            super::learn::questions_prompt(m.kind(), &own, &knowledge, crate::shared::language());
        if let Some((key, list)) = self.questions.lock().unwrap().get(dir) {
            if *key == prompt {
                return Ok(list.clone());
            }
        }
        let runtime = self.helper_runtime(&m.llm)?;
        let list = super::learn::parse_questions(&suggest::ask(&runtime, prompt.clone())?);
        if !list.is_empty() {
            self.questions
                .lock()
                .unwrap()
                .insert(dir.to_path_buf(), (prompt, list.clone()));
        }
        Ok(list)
    }

    pub fn suggest_extensions(&self, dir: &Path, refresh: bool) -> AppResult<Vec<Suggestion>> {
        let m = self.store.load(dir)?;
        if m.description.trim().is_empty() || (m.suggested > 0 && !refresh) {
            return Ok(m.suggestions);
        }
        let runtime = self.helper_runtime(&m.llm)?;
        let skills = &self.agents.skills;
        let mut installed: HashSet<(String, String)> = skills
            .list(SkillScope::Project, Some(dir))
            .unwrap_or_default()
            .into_iter()
            .chain(skills.list(SkillScope::Global, None).unwrap_or_default())
            .map(|s| ("skill".to_string(), s.name))
            .collect();
        let mut plugin_market = Vec::new();
        if let Some(plugins) = &self.agents.plugins {
            for scope in [SkillScope::Project, SkillScope::Global] {
                let project = (scope == SkillScope::Project).then_some(dir);
                for p in plugins.list(scope, project).unwrap_or_default() {
                    installed.insert(("plugin".to_string(), p.name));
                }
            }
            plugin_market = plugins.market("").unwrap_or_default();
        }
        let list = suggest::candidates(skills.market("")?, plugin_market, &m.doc_types, &installed);
        if list.is_empty() {
            record(
                self.store.as_ref(),
                dir,
                Change::SetSuggestions {
                    list: m.suggestions.clone(),
                    at: now_ms(),
                },
            )?;
            return Ok(m.suggestions);
        }
        let answer = suggest::ask(
            &runtime,
            suggest::prompt(&m.description, m.kind(), &m.doc_types, &list),
        )?;
        let merged = suggest::merge(&m.suggestions, suggest::parse(&answer, &list));
        record(
            self.store.as_ref(),
            dir,
            Change::SetSuggestions {
                list: merged.clone(),
                at: now_ms(),
            },
        )?;
        Ok(merged)
    }

    pub fn detect(&self) -> Vec<LlmInfo> {
        std::thread::scope(|s| {
            let jobs: Vec<_> = self
                .llms
                .all()
                .iter()
                .map(|p| s.spawn(move || p.info()))
                .collect();
            jobs.into_iter()
                .zip(self.llms.all())
                .map(|(j, p)| j.join().unwrap_or_else(|_| p.info()))
                .collect()
        })
    }

    pub fn detect_one(&self, id: &str) -> AppResult<LlmInfo> {
        Ok(self.llms.get(id)?.info())
    }

    pub fn running(&self) -> Vec<String> {
        self.shared.turns.lock().unwrap().keys().cloned().collect()
    }

    pub fn running_in(&self, dir: &Path) -> bool {
        let Ok(m) = self.store.load(dir) else {
            return false;
        };
        let turns = self.shared.turns.lock().unwrap();
        m.conversations.iter().any(|c| turns.contains_key(&c.id))
    }

    pub fn send(&self, req: SendTurn) -> AppResult<()> {
        let SendTurn {
            dir,
            conv,
            prompt,
            files,
            display,
            options,
        } = req;
        if self.shared.turns.lock().unwrap().contains_key(&conv) {
            return Err(tr!(
                "AI đang trả lời trong hội thoại này. Hãy chờ xong hoặc bấm Dừng.",
                "This conversation is running. Wait for it to finish or press Stop."
            )
            .into());
        }
        let m = self.store.load(&dir)?;
        let c = m.conversation(&conv).cloned().ok_or(tr!(
            "Không tìm thấy hội thoại này.",
            "Conversation not found."
        ))?;
        let mut session = self.agents.sessions.ensure(
            &dir,
            &conv,
            Legacy {
                runtime: &c.llm,
                session: &c.session_id,
            },
        )?;
        let agent = self.agents.agents.resolve(&session.agent_id)?;
        let runtime = self.llms.get(agent.runtime_for(&c.llm))?;
        let host = self.agents.hosts.get(&session.host)?;
        self.agents
            .sessions
            .start(&mut session, runtime.id(), host.id())?;

        let assistant = m.kind() == ASSISTANT_KIND;
        let learn = c.learn && !assistant && matches!(m.kind(), "docs" | "slides" | "sheets");
        let mut options = options;
        if learn {
            options.access = Some(Access::Plan);
        }
        let src = guide::sources_with_texts(self.store.as_ref(), &dir, &m);
        if !assistant {
            let _ = guide::write_guide(self.store.as_ref(), &self.compilers, &dir, &m, &src);
            guide::sync_sources(self.store.clone(), self.compilers.clone(), dir.clone());
        }
        let mut text = prompt;
        if !assistant && session.is_fresh() {
            let purpose = if c.purpose.is_empty() {
                if m.kind() == "sheets" {
                    "discuss the spreadsheet"
                } else {
                    DEFAULT_PURPOSE
                }
            } else {
                &c.purpose
            };
            let label = self
                .compilers
                .for_kind(m.kind())
                .map(|x| x.label().to_string())
                .unwrap_or_else(|_| m.kind().to_string());
            let body =
                guide::context_body(&m, &src, purpose, &c.llm, &label, &(self.clock_label)());
            if !self.store.has_log(&dir, &conv) {
                self.store.append_log(
                    &dir,
                    &conv,
                    &LogEntry::Context {
                        text: body.clone(),
                        purpose: c.purpose.clone(),
                    },
                );
            }
            text = format!("{}\n\n{text}", guide::wrap_context(&body));
        } else if let Some(note) = (!assistant)
            .then(|| self.store.read_truth_seen(&dir, &conv))
            .flatten()
            .and_then(|before| guide::truth_changes(&before, &src))
        {
            text = format!("{}\n\n{text}", guide::wrap_context(&note));
        }
        let seen = src.seen();
        self.store
            .append_log(&dir, &conv, &LogEntry::user(&display, now_ms()));
        let said = display.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let last = head(said, LAST_PREVIEW);
        let label = head(said.trim(), LABEL_LEN);
        if !assistant && !learn {
            let _ = self.history.checkpoint(
                &dir,
                Checkpoint {
                    origin: Origin::BeforeAi,
                    label: &label,
                    conv: Some(&conv),
                    author: None,
                },
            );
        }
        let _ = self.record(
            &dir,
            Change::RecordActivity {
                id: conv.clone(),
                at: now_ms(),
                last: Some(last),
            },
        );

        let mut extra_dirs = vec![self.store.attachments_dir(&dir)];
        for t in &src.present {
            let p = Path::new(&t.path);
            let d = if t.kind != EntryKind::File {
                Some(p.to_path_buf())
            } else {
                p.parent().map(Path::to_path_buf)
            };
            extra_dirs.extend(d.filter(|d| !d.as_os_str().is_empty()));
        }

        let global = self.agents.skills.global_context();
        extra_dirs.extend(global.home);
        let kind = self
            .store
            .load(&dir)
            .map(|m| m.kind().to_string())
            .unwrap_or_default();
        let note = if learn {
            guide::learn_note(&kind, self.store.search_command().as_deref())
        } else {
            guide::system_note(&kind)
        };
        let mut brief = agent.brief(if assistant {
            guide::ASSISTANT_NOTE
        } else {
            &note
        });
        brief.push_str("\n\n");
        brief.push_str(&guide::reply_language(crate::shared::language()));
        if !global.brief.is_empty() {
            brief.push_str("\n\n");
            brief.push_str(&global.brief);
        }
        if let Some(plugins) = &self.agents.plugins {
            let p = plugins.skills(Some(&dir));
            extra_dirs.extend(p.dirs);
            if !p.brief.is_empty() {
                brief.push_str("\n\n");
                brief.push_str(&p.brief);
            }
        }
        let workspace = match host.prepare(RunSpec {
            session: &session,
            agent: &agent,
            project_dir: &dir,
            extra_dirs,
            brief: &brief,
        }) {
            Ok(w) => w,
            Err(e) => {
                let _ = self.agents.sessions.finish(&session.id, false);
                return Err(e);
            }
        };
        let attachments = self.store.attachments_dir(&dir);
        let options = options.clean();
        let scope = (options.access != Some(Access::Plan)).then(|| {
            ProjectScope::new(
                workspace.workdir(),
                vec![dir.clone(), attachments.clone()],
                workspace.extra_dirs(),
            )
        });
        let turn = TurnRequest {
            dir: workspace.workdir().to_path_buf(),
            session: session.runtime_session.clone(),
            text,
            files,
            extra_dirs: workspace.extra_dirs(),
            system_note: brief,
            env: workspace.env(),
            options,
            tools: self.tools.get().cloned(),
            learn,
        };

        self.shared
            .turns
            .lock()
            .unwrap()
            .insert(conv.clone(), Turn::default());
        let recorder = Arc::new(TurnRecorder {
            conv: conv.clone(),
            dir: dir.clone(),
            store: self.store.clone(),
            sink: self.sink.clone(),
            history: self.history.clone(),
            sessions: self.agents.sessions.clone(),
            session_id: session.id.clone(),
            workspace: Mutex::new(Some(workspace)),
            label,
            runtime: runtime.id().to_string(),
            shared: self.shared.clone(),
            scope,
            buf: Default::default(),
        });
        self.sink.chat(&conv, &ChatEvent::Start);
        match runtime.start(turn, recorder.clone()) {
            Ok(h) => {
                if let Some(t) = self.shared.turns.lock().unwrap().get_mut(&conv) {
                    t.handle = Some(Arc::from(h));
                }
                self.store.write_truth_seen(&dir, &conv, &seen);
                Ok(())
            }
            Err(e) => {
                recorder.release(false);
                self.shared.turns.lock().unwrap().remove(&conv);
                self.sink.chat(
                    &conv,
                    &ChatEvent::End {
                        code: None,
                        stderr: e.to_string(),
                    },
                );
                Err(e)
            }
        }
    }

    fn record(&self, dir: &Path, change: Change) -> AppResult<()> {
        record(self.store.as_ref(), dir, change)
    }

    pub fn answer_permission(
        &self,
        conv: &str,
        id: &str,
        allow: bool,
        always: bool,
    ) -> AppResult<()> {
        let (handle, tool, input) = {
            let mut turns = self.shared.turns.lock().unwrap();
            let t = turns
                .get_mut(conv)
                .ok_or(tr!("Hội thoại đã dừng.", "The conversation has stopped."))?;
            let (tool, input) = t.pending.remove(id).ok_or(tr!(
                "Yêu cầu đã được trả lời.",
                "That request was already answered."
            ))?;
            (
                t.handle.clone().ok_or(tr!(
                    "AI đang khởi động, chờ một chút.",
                    "The conversation is still starting."
                ))?,
                tool,
                input,
            )
        };
        if allow && always {
            self.shared
                .always
                .lock()
                .unwrap()
                .insert(permission_key(&tool, &input));
        }
        handle.answer_permission(id, allow, &input)?;
        let behavior = if allow { "allow" } else { "deny" };
        self.sink.chat(
            conv,
            &ChatEvent::PermissionResolved {
                id: id.into(),
                behavior: behavior.into(),
                always,
            },
        );
        Ok(())
    }

    pub fn waiting(&self, conv: &str) -> Vec<(String, String, Value)> {
        self.shared
            .turns
            .lock()
            .unwrap()
            .get(conv)
            .map(|t| {
                t.pending
                    .iter()
                    .map(|(id, (tool, input))| (id.clone(), tool.clone(), input.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn forget(&self, dir: &Path, conv: &str) {
        let _ = self.agents.sessions.forget(dir, conv);
    }

    pub fn stop(&self, conv: &str) {
        let handle = self
            .shared
            .turns
            .lock()
            .unwrap()
            .get(conv)
            .and_then(|t| t.handle.clone());
        if let Some(h) = handle {
            h.stop();
        }
    }
}

fn record(store: &dyn ProjectStore, dir: &Path, change: Change) -> AppResult<()> {
    let mut change = Some(change);
    store
        .update(dir, &mut |m| {
            if let Some(c) = change.take() {
                m.apply(c);
            }
            Ok(())
        })
        .map(|_| ())
}

#[derive(Default)]
struct Buffers {
    text: String,
    thinking: String,
    last_text: String,
    session: String,
}

struct TurnRecorder {
    conv: String,
    dir: PathBuf,
    store: Arc<dyn ProjectStore>,
    sink: Arc<dyn EventSink>,
    history: Arc<HistoryService>,
    sessions: Arc<SessionService>,
    session_id: String,
    workspace: Mutex<Option<Box<dyn RunWorkspace>>>,
    label: String,
    runtime: String,
    shared: Arc<Shared>,
    scope: Option<ProjectScope>,
    buf: Mutex<Buffers>,
}

impl TurnRecorder {
    fn log(&self, e: LogEntry) {
        self.store.append_log(&self.dir, &self.conv, &e);
    }

    fn release(&self, ok: bool) {
        let _ = self.sessions.finish(&self.session_id, ok);
        if let Some(w) = self.workspace.lock().unwrap().take() {
            w.release(ok);
        }
    }
}

impl TurnSink for TurnRecorder {
    fn event(&self, ev: ChatEvent) {
        {
            let mut b = self.buf.lock().unwrap();
            match &ev {
                ChatEvent::Session { id } => {
                    if b.session != *id {
                        b.session = id.clone();
                        let _ = self.sessions.bind(&self.session_id, id);
                    }
                }
                ChatEvent::TextStart => b.text.clear(),
                ChatEvent::TextDelta { text } => b.text.push_str(text),
                ChatEvent::TextEnd => {
                    let t = std::mem::take(&mut b.text);
                    if !t.trim().is_empty() {
                        b.last_text = t.clone();
                        self.log(LogEntry::Assistant { text: t });
                    }
                }
                ChatEvent::ThinkingStart => b.thinking.clear(),
                ChatEvent::ThinkingDelta { text } => b.thinking.push_str(text),
                ChatEvent::ThinkingEnd => {
                    let t = std::mem::take(&mut b.thinking);
                    if !t.trim().is_empty() {
                        self.log(LogEntry::Thinking { text: t });
                    }
                }
                ChatEvent::Assistant { text } if !text.trim().is_empty() => {
                    b.last_text = text.clone()
                }
                ChatEvent::Usage(usage) => self.store.append_usage(
                    &self.dir,
                    &UsageRecord {
                        conv: self.conv.clone(),
                        at: now_ms(),
                        runtime: self.runtime.clone(),
                        usage: *usage,
                    },
                ),
                ChatEvent::Permission {
                    id, tool, input, ..
                } => {
                    if let Some(t) = self.shared.turns.lock().unwrap().get_mut(&self.conv) {
                        t.pending.insert(id.clone(), (tool.clone(), input.clone()));
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = ev.as_log() {
            self.log(e);
        }
        self.sink.chat(&self.conv, &ev);
    }

    fn auto_allow(&self, tool: &str, input: &Value) -> bool {
        let search = tool == "Bash"
            && self.store.search_command().is_some_and(|prefix| {
                input
                    .get("command")
                    .and_then(|v| v.as_str())
                    .is_some_and(|c| is_plain_call(c, &prefix))
            });
        search
            || self.scope.as_ref().is_some_and(|s| s.allows(tool, input))
            || self
                .shared
                .always
                .lock()
                .unwrap()
                .contains(&permission_key(tool, input))
    }

    fn finish(&self, code: Option<i32>, stderr: String) {
        let last = head(&self.buf.lock().unwrap().last_text, LAST_PREVIEW);
        let _ = record(
            self.store.as_ref(),
            &self.dir,
            Change::RecordActivity {
                id: self.conv.clone(),
                at: now_ms(),
                last: Some(last),
            },
        );
        let failed = code.map(|c| c != 0).unwrap_or(false);
        self.release(!failed);
        if failed && !stderr.trim().is_empty() {
            self.log(LogEntry::Error {
                text: stderr.trim().to_string(),
            });
        }
        let _ = self.history.checkpoint(
            &self.dir,
            Checkpoint {
                origin: Origin::AfterAi,
                label: &self.label,
                conv: Some(&self.conv),
                author: None,
            },
        );
        self.shared.turns.lock().unwrap().remove(&self.conv);
        self.sink.chat(
            &self.conv,
            &ChatEvent::End {
                code,
                stderr: if failed { stderr } else { String::new() },
            },
        );
    }
}
