use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::agents::{AgentService, SessionService};
use super::builds::BuildService;
use super::chat::{AgentDeps, ChatService, SendTurn};
use super::history::HistoryService;
use super::projects::{NewProject, ProjectCommand, ProjectService};
use super::registry::{Compilers, Hosts, Llms};
use super::skills::SkillService;
use crate::domain::agent::{SessionStatus, ENV_SESSION};
use crate::domain::build::{BuildState, BuildStatus};
use crate::domain::catalog::{Access, LlmInfo, StudyStatus, TurnOptions};
use crate::domain::chat::ChatEvent;
use crate::domain::cite::CiteRequest;
use crate::domain::history::Origin;
use crate::domain::project::Manifest;
use crate::domain::skill::MarketSkill;
use crate::error::AppResult;
use crate::infrastructure::catalog::{BundledCatalog, JsonRecentStore};
use crate::infrastructure::db::Database;
use crate::infrastructure::fs_skills::FsSkillStore;
use crate::infrastructure::fs_store::FsProjectStore;
use crate::infrastructure::history_store::FsHistoryStore;
use crate::infrastructure::run_host::LocalRunHost;
use crate::infrastructure::system::which;
use crate::infrastructure::tectonic::TectonicCompiler;
use crate::infrastructure::watcher::NotifyWatcher;
use crate::ports::{AgentRuntime, EventSink, TurnHandle, TurnRequest, TurnSink};
use crate::ports::{ProjectStore, SkillArchive, SkillMarket};
use crate::shared::now_ms;

#[derive(Default)]
pub(super) struct Collect {
    pub(super) chat: Mutex<Vec<(String, ChatEvent)>>,
    builds: Mutex<Vec<BuildState>>,
}

impl EventSink for Collect {
    fn chat(&self, conv: &str, ev: &ChatEvent) {
        self.chat.lock().unwrap().push((conv.into(), ev.clone()));
    }
    fn build(&self, s: &BuildState) {
        self.builds.lock().unwrap().push(s.clone());
    }
}

type Env = Vec<(String, String)>;

#[derive(Default)]
pub(super) struct FakeLlm {
    seen: Arc<Mutex<Vec<String>>>,
    envs: Arc<Mutex<Vec<Env>>>,
    pub(super) options: Arc<Mutex<Vec<TurnOptions>>>,
    notes: Arc<Mutex<Vec<String>>>,
}

struct NoopHandle;
impl TurnHandle for NoopHandle {
    fn stop(&self) {}
    fn answer_permission(&self, _: &str, _: bool, _: &Value) -> AppResult<()> {
        Ok(())
    }
}

impl AgentRuntime for FakeLlm {
    fn id(&self) -> &str {
        "fake"
    }
    fn info(&self) -> LlmInfo {
        LlmInfo {
            id: "fake".into(),
            name: "Fake".into(),
            available: true,
            supported: true,
            ..Default::default()
        }
    }
    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        self.seen.lock().unwrap().push(turn.text.clone());
        self.envs.lock().unwrap().push(turn.env.clone());
        self.options.lock().unwrap().push(turn.options.clone());
        self.notes.lock().unwrap().push(turn.system_note.clone());
        let main = turn.dir.join("main.tex");
        std::thread::spawn(move || {
            if let Ok(t) = std::fs::read_to_string(&main) {
                let _ = std::fs::write(&main, format!("{t}\n% AI {}\n", now_ms()));
            }
            for ev in [
                ChatEvent::Session {
                    id: "phien-1".into(),
                },
                ChatEvent::ThinkingStart,
                ChatEvent::ThinkingEnd,
                ChatEvent::TextStart,
                ChatEvent::TextDelta {
                    text: "Đã ".into()
                },
                ChatEvent::TextDelta {
                    text: "sửa.".into(),
                },
                ChatEvent::TextEnd,
                ChatEvent::Tool {
                    id: "t1".into(),
                    name: "Edit".into(),
                    input: json!({ "file_path": "main.tex" }),
                },
                ChatEvent::ToolResult {
                    id: "t1".into(),
                    text: "ok".into(),
                    is_error: false,
                    images: vec![],
                },
                ChatEvent::Meta { text: "1 s".into() },
            ] {
                sink.event(ev);
            }
            sink.finish(Some(0), String::new());
        });
        Ok(Box::new(NoopHandle))
    }
}

pub(super) struct NoMarket;
impl SkillMarket for NoMarket {
    fn list(&self, _: &str) -> AppResult<Vec<MarketSkill>> {
        Ok(vec![])
    }
    fn archive(&self, _: &str) -> AppResult<SkillArchive> {
        Err("offline".to_string().into())
    }
}

pub(super) fn wait_until(what: &str, timeout: Duration, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < timeout, "hết giờ chờ: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn create_build_and_chat() {
    let Some(resources) = crate::infrastructure::catalog::test_resources() else {
        return;
    };
    let root = std::env::temp_dir().join(format!("officellm-flow-{}", now_ms()));
    let store = Arc::new(FsProjectStore::default());
    let sink = Arc::new(Collect::default());
    let compilers = Compilers::default().with(Arc::new(TectonicCompiler));
    let llm = Arc::new(FakeLlm::default());
    let projects = ProjectService::new(
        store.clone(),
        Arc::new(JsonRecentStore::new(root.join("recent.json"))),
        Arc::new(BundledCatalog::new(resources)),
        compilers.clone(),
    );
    let history = Arc::new(HistoryService::new(
        store.clone(),
        Arc::new(FsHistoryStore),
        compilers.clone(),
    ));
    let builds = BuildService::new(
        store.clone(),
        compilers.clone(),
        sink.clone(),
        Arc::new(NotifyWatcher),
        history.clone(),
    );
    let db = Arc::new(Database::memory().unwrap());
    let sessions = Arc::new(SessionService::new(db.clone()));
    let chats = ChatService::new(
        store.clone(),
        Llms::default().with(llm.clone()),
        AgentDeps {
            agents: Arc::new(AgentService::new(db)),
            sessions: sessions.clone(),
            skills: Arc::new(SkillService::new(
                Arc::new(FsSkillStore),
                Arc::new(NoMarket),
                root.join("skills-home"),
            )),
            plugins: None,
            hosts: Hosts::default().with(Arc::new(LocalRunHost::new(root.join("runs")))),
        },
        compilers,
        sink.clone(),
        history.clone(),
        || "2026-12-04 10:00".into(),
    );

    let (dir, m) = projects
        .create(NewProject {
            name: "Bài thử".into(),
            parent: root.clone(),
            llm: "fake".into(),
            template: "bao-cao-chung".into(),
            kind: String::new(),
            doc_type: String::new(),
            description: String::new(),
        })
        .unwrap();
    assert_eq!((m.kind(), m.main_file()), ("docs", "main.tex"));
    assert!(std::fs::read_to_string(dir.join("main.tex"))
        .unwrap()
        .contains("Bài thử"));
    assert!(!dir.join(".claude/skills").exists());
    assert_eq!(projects.list_recent()[0].name, "Bài thử");

    let src = root.join("ma-nguon");
    std::fs::create_dir_all(&src).unwrap();
    projects
        .apply(
            &dir,
            ProjectCommand::AddTruth {
                paths: vec![src.to_string_lossy().into()],
                description: "mã nguồn hệ thống".into(),
            },
        )
        .unwrap();
    let agents = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
    assert!(
        agents.contains("(folder): mã nguồn hệ thống") && agents.contains("Tectonic"),
        "{agents}"
    );

    let path = dir.to_string_lossy().to_string();
    builds.watch(&path).unwrap();
    wait_until("build xong", Duration::from_secs(180), || {
        sink.builds
            .lock()
            .unwrap()
            .iter()
            .any(|b| b.status != BuildStatus::Building)
    });
    let last = sink.builds.lock().unwrap().last().cloned().unwrap();
    if which("tectonic").is_some() {
        assert_eq!(
            last.status,
            BuildStatus::Ok,
            "lỗi build: {:?}\n{}",
            last.errors,
            last.log
        );
        assert!(last.version > 0 && dir.join("build/main.pdf").is_file());
        assert!(!projects.pdf_bytes(&dir).unwrap().is_empty());
    } else {
        assert_eq!(last.status, BuildStatus::Error);
    }

    let c = projects
        .create_conversation(&dir, "fake".into(), "viết chương 1".into(), false)
        .unwrap();
    chats
        .send(SendTurn {
            dir: dir.clone(),
            conv: c.id.clone(),
            prompt: "Viết mở đầu".into(),
            files: vec![],
            display: json!({ "text": "Viết mở đầu", "attachments": [], "images": [] }),
            options: TurnOptions {
                model: Some("opus".into()),
                effort: Some("bad value".into()),
                access: Some(Access::Plan),
            },
        })
        .unwrap();
    wait_until("lượt kết thúc", Duration::from_secs(5), || {
        sink.chat
            .lock()
            .unwrap()
            .iter()
            .any(|(_, e)| matches!(e, ChatEvent::End { .. }))
    });
    assert!(chats.running().is_empty());

    assert_eq!(
        llm.options.lock().unwrap()[0],
        TurnOptions {
            model: Some("opus".into()),
            effort: None,
            access: Some(Access::Plan),
        }
    );
    let prompt = llm.seen.lock().unwrap()[0].clone();
    assert!(
        prompt.starts_with("<officellm-context>")
            && prompt.contains("Purpose: viết chương 1")
            && prompt.ends_with("Viết mở đầu")
    );

    let kinds: Vec<String> = projects
        .history(&dir, &c.id)
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        kinds,
        [
            "context",
            "user",
            "assistant",
            "tool",
            "tool_result",
            "meta"
        ]
    );
    assert_eq!(projects.history(&dir, &c.id)[2]["text"], "Đã sửa.");

    let original = std::fs::read_to_string(dir.join("main.tex"))
        .unwrap()
        .split("\n% AI")
        .next()
        .unwrap()
        .to_string();
    let versions = history.list(&dir);
    assert_eq!(versions[0].origin, Origin::AfterAi);
    assert_eq!(versions[0].label, "Viết mở đầu");
    assert_eq!(versions[0].changes.modified, 1);
    let before = &versions[1];
    let changed = history.files(&dir, &versions[0].id, false).unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].path, "main.tex");
    let d = history
        .diff(&dir, &versions[0].id, "main.tex", false)
        .unwrap();
    assert!(!d.binary && d.added >= 1);
    let restored = history.restore(&dir, &before.id).unwrap();
    assert_eq!(restored.origin, Origin::Restore);
    assert_eq!(
        std::fs::read_to_string(dir.join("main.tex")).unwrap(),
        original
    );
    assert!(history.files(&dir, &before.id, true).unwrap().is_empty());
    assert_eq!(
        history.list(&dir)[1].origin,
        Origin::AfterAi,
        "{:?}",
        history.list(&dir)
    );

    let saved = sessions.find(&dir, &c.id).unwrap().unwrap();
    assert_eq!(saved.runtime_session, "phien-1");
    assert_eq!(saved.status, SessionStatus::Idle);
    assert_eq!(last_of(&projects, &dir, &c.id), "Đã sửa.");
    let env: std::collections::HashMap<_, _> =
        llm.envs.lock().unwrap()[0].iter().cloned().collect();
    assert_eq!(env[ENV_SESSION], saved.id);
    let run: Value = serde_json::from_slice(
        &std::fs::read(root.join("runs").join(&saved.id).join("run.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(run["ok"], true);

    chats
        .send(SendTurn {
            dir: dir.clone(),
            conv: c.id.clone(),
            prompt: "Tiếp".into(),
            files: vec![],
            display: json!({ "text": "Tiếp" }),
            options: Default::default(),
        })
        .unwrap();
    wait_until("lượt hai kết thúc", Duration::from_secs(5), || {
        chats.running().is_empty() && llm.seen.lock().unwrap().len() == 2
    });
    assert_eq!(llm.seen.lock().unwrap()[1], "Tiếp");
    assert!(!llm.notes.lock().unwrap()[1].contains("Learn mode"));

    let study = projects
        .create_conversation(&dir, "fake".into(), "ôn chương 1".into(), true)
        .unwrap();
    assert!(
        projects
            .open(&dir)
            .unwrap()
            .conversation(&study.id)
            .unwrap()
            .learn
    );
    chats
        .send(SendTurn {
            dir: dir.clone(),
            conv: study.id.clone(),
            prompt: "Giải thích mở đầu".into(),
            files: vec![],
            display: json!({ "text": "Giải thích mở đầu" }),
            options: TurnOptions {
                access: Some(Access::Edit),
                ..Default::default()
            },
        })
        .unwrap();
    wait_until("lượt học kết thúc", Duration::from_secs(5), || {
        chats.running().is_empty() && llm.seen.lock().unwrap().len() == 3
    });
    assert_eq!(llm.options.lock().unwrap()[2].access, Some(Access::Plan));
    let note = llm.notes.lock().unwrap()[2].clone();
    assert!(note.contains("Learn mode") && note.contains("[[cite|"));
    let sources = chats.learn_sources(&dir);
    assert!(!sources.is_empty());
    assert!(sources.iter().all(|x| !x.document && !x.name.contains('/')));

    let item = chats
        .study_create(super::chat::StudyRequest {
            dir: dir.clone(),
            tool: "guide".into(),
            title: "Đề cương".into(),
            source: String::new(),
            prompt: "Make a study guide".into(),
            llm: "fake".into(),
        })
        .unwrap();
    assert_eq!(chats.study_list(&dir)[0].id, item.id);
    wait_until("tài liệu học xong", Duration::from_secs(5), || {
        chats.study_list(&dir)[0].status == StudyStatus::Done
    });
    let done = chats.study_list(&dir).remove(0);
    assert_eq!(done.text, "Đã sửa.");
    assert_eq!(llm.options.lock().unwrap()[3].access, Some(Access::Plan));
    assert!(llm.seen.lock().unwrap()[3].ends_with("Make a study guide"));
    chats.study_delete(&dir, &item.id).unwrap();
    assert!(chats.study_list(&dir).is_empty());

    let sheets = root.join("budget");
    store.ensure_layout(&sheets).unwrap();
    store
        .save(
            &sheets,
            &Manifest {
                name: "Ngân sách".into(),
                kind: "sheets".into(),
                main: "book.json".into(),
                llm: "fake".into(),
                ..Default::default()
            },
        )
        .unwrap();
    store
        .write_source(
            &sheets,
            "book.json",
            r#"{"sheets":[{"name":"Chi","file":"sheets/chi.csv"},"sheets/thu.csv"]}"#,
        )
        .unwrap();
    store
        .write_source(&sheets, "sheets/chi.csv", "Khoản,Số tiền\nThuê nhà,5000000\n")
        .unwrap();
    store
        .write_source(&sheets, "sheets/thu.csv", "Nguồn,Thu nhập\n")
        .unwrap();
    chats.learn_questions(&sheets).unwrap();
    let prompt = llm.seen.lock().unwrap()[3].clone();
    assert!(prompt.contains(
        "Outline of the spreadsheet:\n- Chi: Khoản,Số tiền\n- thu: Nguồn,Thu nhập\n"
    ));
    assert!(!prompt.contains("Thuê nhà,5000000"));

    let study = projects
        .create_conversation(&sheets, "fake".into(), "ôn bảng tính".into(), true)
        .unwrap();
    chats
        .send(SendTurn {
            dir: sheets.clone(),
            conv: study.id,
            prompt: "Chi phí thuê nhà là bao nhiêu?".into(),
            files: vec![],
            display: json!({ "text": "Chi phí thuê nhà là bao nhiêu?" }),
            options: TurnOptions {
                access: Some(Access::Edit),
                ..Default::default()
            },
        })
        .unwrap();
    wait_until("lượt học bảng tính kết thúc", Duration::from_secs(5), || {
        chats.running().is_empty()
    });
    assert_eq!(llm.options.lock().unwrap()[4].access, Some(Access::Plan));
    assert!(llm.notes.lock().unwrap()[4].contains("project's spreadsheet"));

    let cites = projects.verify_citations(
        &sheets,
        &[CiteRequest {
            src: "sheets/chi.csv".into(),
            loc: "line 2".into(),
            quote: "Thuê nhà,5000000".into(),
        }],
    );
    assert!(cites[0].ok);
    assert_eq!(
        (cites[0].rel.as_str(), cites[0].line),
        ("sheets/chi.csv", Some(2))
    );

    projects
        .apply(
            &dir,
            ProjectCommand::DeleteConversation { id: c.id.clone() },
        )
        .unwrap();
    assert!(projects.history(&dir, &c.id).is_empty());

    builds.unwatch(&path);
    let _ = std::fs::remove_dir_all(root);
}

fn last_of(projects: &ProjectService, dir: &Path, id: &str) -> String {
    projects
        .open(dir)
        .unwrap()
        .conversation(id)
        .unwrap()
        .last
        .clone()
}
