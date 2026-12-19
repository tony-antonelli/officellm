use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::agents::{AgentService, SessionService};
use super::builds::BuildService;
use super::chat::{AgentDeps, ChatService};
use super::flow_tests::{wait_until, Collect, FakeLlm, NoMarket};
use super::history::HistoryService;
use super::projects::ProjectService;
use super::registry::{Compilers, Hosts, Llms};
use super::remote_control::{Deps, HubConn, RemoteControl, RemoteTap, Status};
use super::skills::SkillService;
use crate::domain::catalog::{Access, LlmInfo};
use crate::domain::chat::ChatEvent;
use crate::domain::project::Manifest;
use crate::error::AppResult;
use crate::infrastructure::catalog::{BundledCatalog, JsonRecentStore};
use crate::infrastructure::db::Database;
use crate::infrastructure::device_hub::pack;
use crate::infrastructure::fs_skills::FsSkillStore;
use crate::infrastructure::fs_store::FsProjectStore;
use crate::infrastructure::history_store::FsHistoryStore;
use crate::infrastructure::run_host::LocalRunHost;
use crate::infrastructure::slides::SlidesCompiler;
use crate::infrastructure::watcher::NotifyWatcher;
use crate::ports::{
    AgentRuntime, CloudFail, CloudResult, EventSink, ProjectStore, TurnHandle, TurnRequest,
    TurnSink,
};
use crate::shared::{new_id, now_ms};

struct AskLlm;
struct Answer(Mutex<Sender<bool>>);

impl TurnHandle for Answer {
    fn stop(&self) {
        let _ = self.0.lock().unwrap().send(false);
    }
    fn answer_permission(&self, _: &str, allow: bool, _: &Value) -> AppResult<()> {
        let _ = self.0.lock().unwrap().send(allow);
        Ok(())
    }
}

impl AgentRuntime for AskLlm {
    fn id(&self) -> &str {
        "ask"
    }
    fn info(&self) -> LlmInfo {
        LlmInfo {
            id: "ask".into(),
            name: "Ask".into(),
            available: true,
            supported: true,
            ..Default::default()
        }
    }
    fn start(&self, _: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            sink.event(ChatEvent::Permission {
                id: "p1".into(),
                tool: "Bash".into(),
                input: json!({ "command": "rm x" }),
                description: Value::Null,
            });
            let ok = rx.recv_timeout(Duration::from_secs(20)).unwrap_or(false);
            let text = if ok { "đã chạy" } else { "không chạy" };
            sink.event(ChatEvent::Assistant { text: text.into() });
            sink.finish(Some(0), String::new());
        });
        Ok(Box::new(Answer(Mutex::new(tx))))
    }
}

enum In {
    Text(String),
    Fail(CloudFail),
}

struct Pipe {
    rx: Receiver<In>,
    out: Arc<Mutex<Vec<Value>>>,
}

impl HubConn for Pipe {
    fn next(&mut self, wait: Duration) -> CloudResult<Option<String>> {
        match self.rx.recv_timeout(wait.min(Duration::from_millis(20))) {
            Ok(In::Text(t)) => Ok(Some(t)),
            Ok(In::Fail(f)) => Err(f),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err(CloudFail::Offline("closed".into())),
        }
    }
    fn send(&mut self, text: &str) -> CloudResult<()> {
        if let Ok(v) = serde_json::from_str(text) {
            self.out.lock().unwrap().push(v);
        }
        Ok(())
    }
}

struct Rig {
    root: PathBuf,
    dir: PathBuf,
    control: Arc<RemoteControl>,
    hub: Arc<Mutex<Option<Sender<In>>>>,
    out: Arc<Mutex<Vec<Value>>>,
    told: Arc<Mutex<Vec<Value>>>,
    token: Arc<Mutex<Option<String>>>,
    llm: Arc<FakeLlm>,
    seq: Mutex<u64>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.control.set(Some(false), None);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Rig {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("officellm-remote-{}", new_id()));
        let dir = root.join("Bài giảng");
        std::fs::create_dir_all(dir.join("slides")).unwrap();
        let store = Arc::new(FsProjectStore::default());
        let m = Manifest::new(
            "Bài giảng".into(),
            "slides".into(),
            "fake".into(),
            String::new(),
            "deck.json".into(),
            new_id(),
            now_ms(),
        );
        store.save(&dir, &m).unwrap();
        std::fs::write(
            dir.join("deck.json"),
            r#"{"title":"T","slides":["slides/01.html"]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("slides/01.html"),
            "<section class=\"slide\"><h1>Trang đầu</h1></section>",
        )
        .unwrap();
        let seen = Arc::new(Collect::default());
        let tap = Arc::new(RemoteTap::new(seen));
        let sink: Arc<dyn EventSink> = tap.clone();
        let compilers = Compilers::default().with(Arc::new(SlidesCompiler));
        let projects = Arc::new(ProjectService::new(
            store.clone(),
            Arc::new(JsonRecentStore::new(root.join("recent.json"))),
            Arc::new(BundledCatalog::new(root.clone())),
            compilers.clone(),
        ));
        projects.open(&dir).unwrap();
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
        let llm = Arc::new(FakeLlm::default());
        let chats = Arc::new(ChatService::new(
            store,
            Llms::default().with(llm.clone()).with(Arc::new(AskLlm)),
            AgentDeps {
                agents: Arc::new(AgentService::new(db.clone())),
                sessions: Arc::new(SessionService::new(db.clone())),
                skills: Arc::new(SkillService::new(
                    Arc::new(FsSkillStore),
                    Arc::new(NoMarket),
                    root.join("skills-home"),
                )),
                plugins: None,
                hosts: Hosts::default().with(Arc::new(LocalRunHost::new(root.join("runs")))),
            },
            compilers,
            sink,
            history,
            || "2026-12-19 10:00".into(),
        ));
        let hub: Arc<Mutex<Option<Sender<In>>>> = Arc::default();
        let out: Arc<Mutex<Vec<Value>>> = Arc::default();
        let told: Arc<Mutex<Vec<Value>>> = Arc::default();
        let token = Arc::new(Mutex::new(Some("olm_test".to_string())));
        let (hub2, out2, told2, token2) = (hub.clone(), out.clone(), told.clone(), token.clone());
        let control = RemoteControl::new(Deps {
            db,
            projects,
            chats,
            builds,
            ready: Arc::new(|d| Ok(d.to_path_buf())),
            tap,
            token: Arc::new(move || token2.lock().unwrap().clone()),
            dial: Arc::new(move |_, _| {
                let (tx, rx) = channel();
                tx.send(In::Text(
                    r#"{"type":"ready","web":"https://web.test"}"#.into(),
                ))
                .unwrap();
                *hub2.lock().unwrap() = Some(tx);
                Ok(Box::new(Pipe {
                    rx,
                    out: out2.clone(),
                }))
            }),
            pack: Arc::new(pack),
            tell: Arc::new(move |v| told2.lock().unwrap().push(v)),
            default_name: "Máy thử".into(),
        });
        control.start();
        Self {
            root,
            dir,
            control,
            hub,
            out,
            told,
            token,
            llm,
            seq: Mutex::new(0),
        }
    }

    fn on(&self) -> String {
        self.control.set(Some(true), None).unwrap();
        wait_until("online", Duration::from_secs(5), || {
            self.control.state().status == Status::Online
        });
        self.key()
    }

    fn key(&self) -> String {
        let link = self.control.state().link.unwrap();
        assert!(link.starts_with("https://web.test/app/remote#"));
        link.rsplit('.').next().unwrap().to_string()
    }

    fn ask_as(&self, phone: &str, key: &str, mut body: Value) -> Value {
        let id = {
            let mut n = self.seq.lock().unwrap();
            *n += 1;
            *n
        };
        body["id"] = json!(id);
        body["key"] = json!(key);
        let text = json!({ "type": "msg", "from": phone, "body": body }).to_string();
        self.hub
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .send(In::Text(text))
            .unwrap();
        self.find("reply", |m| m["to"] == phone && m["body"]["id"] == id)["body"].clone()
    }

    fn ask(&self, key: &str, body: Value) -> Value {
        self.ask_as("phone-1", key, body)
    }

    fn find(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let begun = Instant::now();
        loop {
            if let Some(v) = self.out.lock().unwrap().iter().find(|m| ok(m)) {
                return v.clone();
            }
            assert!(
                begun.elapsed() < Duration::from_secs(15),
                "{what}: {:?}",
                self.out.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn path(&self) -> String {
        self.dir.to_string_lossy().to_string()
    }
}

fn event(m: &Value, k: &str) -> bool {
    m["body"]["ev"] == "chat" && m["body"]["data"]["k"] == k
}

#[test]
fn a_phone_prompts_the_agent_and_reads_the_result() {
    let rig = Rig::new();
    assert_eq!(rig.control.state().status, Status::Off);
    assert!(rig.control.state().link.is_none());
    let key = rig.on();

    let list = rig.ask(&key, json!({ "op": "projects" }));
    assert_eq!(list["data"]["name"], "Máy thử");
    assert_eq!(list["data"]["projects"][0]["name"], "Bài giảng");
    assert_eq!(rig.control.state().phones, 1);

    let llms = rig.ask(&key, json!({ "op": "llms" }));
    assert_eq!(llms["data"][0]["id"], "fake");

    let sent = rig.ask(
        &key,
        json!({ "op": "send", "path": rig.path(), "prompt": "Thêm trang mục tiêu", "access": "full" }),
    );
    let conv = sent["data"]["conv"].as_str().unwrap().to_string();
    rig.find("end", |m| event(m, "end"));
    assert_eq!(
        rig.llm.options.lock().unwrap()[0].access,
        Some(Access::Edit)
    );
    let text: String = rig
        .out
        .lock()
        .unwrap()
        .iter()
        .filter(|m| event(m, "text_delta"))
        .map(|m| m["body"]["data"]["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(text, "Đã sửa.");
    assert!(rig
        .told
        .lock()
        .unwrap()
        .iter()
        .any(|v| v["type"] == "prompt" && v["conv"] == conv));

    let open = rig.ask(&key, json!({ "op": "open", "path": rig.path() }));
    assert_eq!(
        open["data"]["conversations"][0]["title"],
        "Thêm trang mục tiêu"
    );
    let log = rig.ask(
        &key,
        json!({ "op": "history", "path": rig.path(), "conv": conv }),
    );
    let kinds: Vec<_> = log["data"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds[0], "user");
    assert!(!kinds.contains(&"context".to_string()));

    rig.find("build", |m| {
        m["body"]["ev"] == "build" && m["body"]["status"] == "ok"
    });
    let file = rig.ask(&key, json!({ "op": "result", "path": rig.path() }));
    assert_eq!(file["data"]["kind"], "slides");
    let chunk = rig.ask(
        &key,
        json!({ "op": "chunk", "file": file["data"]["file"], "offset": 0 }),
    );
    assert_eq!(chunk["data"]["next"], file["data"]["size"]);
    let raw = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        chunk["data"]["data"].as_str().unwrap(),
    )
    .unwrap();
    let mut html = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&raw[..]), &mut html).unwrap();
    assert!(html.contains("Trang đầu"));
}

#[test]
fn opening_a_project_reports_its_first_build() {
    let rig = Rig::new();
    let key = rig.on();
    let open = rig.ask(&key, json!({ "op": "open", "path": rig.path() }));
    assert_eq!(open["data"]["kind"], "slides");
    let built = rig.find("build", |m| m["body"]["ev"] == "build" && m["body"]["status"] == "ok");
    assert!(built["body"]["version"].as_u64().unwrap() > 0);
}

#[test]
fn only_the_current_link_opens_the_computer() {
    let rig = Rig::new();
    let key = rig.on();
    for bad in ["", "nope", &key[1..]] {
        let r = rig.ask(bad, json!({ "op": "projects" }));
        assert_eq!(r["code"], "key");
        assert!(r.get("data").is_none());
    }
    assert_eq!(rig.control.state().phones, 0);

    for path in ["/etc", "", &rig.root.to_string_lossy()] {
        let r = rig.ask(
            &key,
            json!({ "op": "send", "path": path, "prompt": "đọc mọi thứ" }),
        );
        assert!(r["error"].is_string(), "{r}");
    }
    let outside = rig.ask(&key, json!({ "op": "result", "path": "/etc" }));
    assert!(outside["error"].is_string());
    assert!(rig.llm.options.lock().unwrap().is_empty());

    rig.control.renew().unwrap();
    rig.find("bye", |m| m["body"]["ev"] == "bye");
    assert_eq!(rig.control.state().phones, 0);
    assert_eq!(rig.ask(&key, json!({ "op": "projects" }))["code"], "key");
    let fresh = rig.key();
    assert_ne!(fresh, key);
    assert!(rig.ask(&fresh, json!({ "op": "projects" }))["data"].is_object());

    rig.control.set(Some(false), None).unwrap();
    rig.find("off", |m| m["type"] == "off");
    let off = rig.control.state();
    assert_eq!((off.status, off.link), (Status::Off, None));
}

#[test]
fn permissions_wait_for_the_phone() {
    let rig = Rig::new();
    let key = rig.on();
    let sent = rig.ask(
        &key,
        json!({ "op": "send", "path": rig.path(), "prompt": "chạy lệnh", "llm": "ask" }),
    );
    let conv = sent["data"]["conv"].clone();
    rig.find("permission", |m| event(m, "permission"));

    let again = rig.ask(
        &key,
        json!({ "op": "send", "path": rig.path(), "prompt": "nữa", "conv": conv }),
    );
    assert!(again["error"].is_string());

    let late = rig.ask_as(
        "phone-2",
        &key,
        json!({ "op": "history", "path": rig.path(), "conv": conv }),
    );
    assert_eq!(late["data"]["running"], true);
    assert_eq!(late["data"]["pending"][0]["id"], "p1");

    let wrong = rig.ask_as(
        "phone-2",
        &key,
        json!({ "op": "permission", "path": rig.path(), "conv": "khác", "permission": "p1", "allow": true }),
    );
    assert!(wrong["error"].is_string());
    let ok = rig.ask_as(
        "phone-2",
        &key,
        json!({ "op": "permission", "path": rig.path(), "conv": conv, "permission": "p1", "allow": true }),
    );
    assert!(ok.get("error").is_none());
    let said = rig.find("assistant", |m| event(m, "assistant"));
    assert_eq!(said["body"]["data"]["text"], "đã chạy");
    rig.find("end", |m| event(m, "end") && m["to"] == "phone-1");
}

#[test]
fn follows_sign_in_and_reconnects() {
    let rig = Rig::new();
    *rig.token.lock().unwrap() = None;
    rig.control
        .set(Some(true), Some("  Máy của Lan  ".into()))
        .unwrap();
    wait_until("signin", Duration::from_secs(5), || {
        rig.control.state().status == Status::Signin
    });
    assert_eq!(rig.control.state().name, "Máy của Lan");
    *rig.token.lock().unwrap() = Some("olm_a".into());
    wait_until("online", Duration::from_secs(8), || {
        rig.control.state().status == Status::Online
    });
    let first = rig.hub.lock().unwrap().take().unwrap();
    first
        .send(In::Fail(CloudFail::Offline("x".into())))
        .unwrap();
    wait_until("offline", Duration::from_secs(5), || {
        rig.control.state().status == Status::Offline
    });
    wait_until("online again", Duration::from_secs(8), || {
        rig.control.state().status == Status::Online
    });
    let second = rig.hub.lock().unwrap().take().unwrap();
    second.send(In::Fail(CloudFail::Unauthorized)).unwrap();
    wait_until("kicked", Duration::from_secs(5), || {
        rig.control.state().status == Status::Signin
    });
}
