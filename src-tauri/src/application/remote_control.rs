use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::builds::BuildService;
use super::chat::{ChatService, SendTurn};
use super::projects::ProjectService;
use crate::domain::build::BuildState;
use crate::domain::catalog::{Access, Recent, TurnOptions};
use crate::domain::chat::ChatEvent;
use crate::domain::sync::{FetchProgress, Presence, SyncStatus, Transfer};
use crate::error::{AppError, AppResult};
use crate::ports::{CloudFail, CloudResult, EventSink, LocalDb};
use crate::shared::new_id;

const ON: &str = "remote.on";
const ID: &str = "remote.id";
const KEY: &str = "remote.key";
const NAME: &str = "remote.name";

const BUSY_TICK: Duration = Duration::from_millis(80);
const IDLE_TICK: Duration = Duration::from_secs(1);
const PING: Duration = Duration::from_secs(20);
const SILENT: Duration = Duration::from_secs(55);
const ACCOUNT_CHECK: Duration = Duration::from_secs(3);
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(30);
const REFUSED_RETRY: Duration = Duration::from_secs(60);

const MAX_JOBS: usize = 16;
const MAX_NAME: usize = 60;
const MAX_PROMPT: usize = 40_000;
const MAX_TEXT: usize = 20_000;
const MAX_FIELD: usize = 2_000;
const MAX_HISTORY: usize = 500 * 1024;
const MAX_ENTRIES: usize = 300;
const MAX_RESULT: usize = 30 * 1024 * 1024;
const CHUNK: usize = 240 * 1024;

pub trait HubConn: Send {
    fn next(&mut self, wait: Duration) -> CloudResult<Option<String>>;
    fn send(&mut self, text: &str) -> CloudResult<()>;
}

pub struct Seat {
    pub id: String,
    pub name: String,
    pub os: String,
}

pub struct ResultFile {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

pub type Dial = Arc<dyn Fn(&Seat, &str) -> CloudResult<Box<dyn HubConn>> + Send + Sync>;
pub type Pack = Arc<dyn Fn(&str, &Path, &Path) -> AppResult<ResultFile> + Send + Sync>;
pub type Open = Arc<dyn Fn(&Path) -> AppResult<PathBuf> + Send + Sync>;
pub type Tell = Arc<dyn Fn(Value) + Send + Sync>;

#[derive(Serialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Off,
    Signin,
    Connecting,
    Online,
    Offline,
}

#[derive(Serialize, Clone, Debug)]
pub struct ControlState {
    pub enabled: bool,
    pub status: Status,
    pub name: String,
    pub link: Option<String>,
    pub phones: usize,
}

enum Out {
    To(String, Value),
    Chat(Vec<String>, String, ChatEvent),
    Ended(PathBuf),
}

#[derive(Default)]
struct Watchers {
    out: Option<Sender<Out>>,
    phones: HashMap<String, (String, PathBuf)>,
}

pub struct RemoteTap {
    inner: Arc<dyn EventSink>,
    watch: Mutex<Watchers>,
}

impl RemoteTap {
    pub fn new(inner: Arc<dyn EventSink>) -> Self {
        Self {
            inner,
            watch: Mutex::default(),
        }
    }
}

impl EventSink for RemoteTap {
    fn chat(&self, conv: &str, ev: &ChatEvent) {
        self.inner.chat(conv, ev);
        let w = self.watch.lock().unwrap();
        let Some(out) = &w.out else { return };
        let watching: Vec<_> = w.phones.iter().filter(|(_, (c, _))| c == conv).collect();
        let Some((_, (_, dir))) = watching.first() else {
            return;
        };
        let dir = dir.clone();
        let phones = watching.iter().map(|(p, _)| p.to_string()).collect();
        let _ = out.send(Out::Chat(phones, conv.into(), slim(ev)));
        if matches!(ev, ChatEvent::End { .. }) {
            let _ = out.send(Out::Ended(dir));
        }
    }

    fn build(&self, state: &BuildState) {
        self.inner.build(state);
        let w = self.watch.lock().unwrap();
        let Some(out) = &w.out else { return };
        for (phone, (_, dir)) in &w.phones {
            if dir.to_string_lossy() == state.project {
                let body = json!({ "ev": "build", "path": state.project, "status": state.status, "version": state.version });
                let _ = out.send(Out::To(phone.clone(), body));
            }
        }
    }

    fn sync(&self, status: &SyncStatus) {
        self.inner.sync(status)
    }
    fn presence(&self, presence: &Presence) {
        self.inner.presence(presence)
    }
    fn fetch(&self, progress: &FetchProgress) {
        self.inner.fetch(progress)
    }
    fn transfer(&self, transfer: &Transfer) {
        self.inner.transfer(transfer)
    }
}

fn cut(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn trim(v: &Value, max: usize) -> Value {
    match v {
        Value::String(s) => Value::String(cut(s, max)),
        Value::Array(a) => Value::Array(a.iter().take(50).map(|x| trim(x, max)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .take(50)
                .map(|(k, x)| (k.clone(), trim(x, max)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn slim(ev: &ChatEvent) -> ChatEvent {
    match ev {
        ChatEvent::Tool { id, name, input } => ChatEvent::Tool {
            id: id.clone(),
            name: name.clone(),
            input: trim(input, MAX_FIELD),
        },
        ChatEvent::ToolResult {
            id, text, is_error, ..
        } => ChatEvent::ToolResult {
            id: id.clone(),
            text: cut(text, MAX_FIELD),
            is_error: *is_error,
            images: vec![],
        },
        ChatEvent::Permission {
            id,
            tool,
            input,
            description,
        } => ChatEvent::Permission {
            id: id.clone(),
            tool: tool.clone(),
            input: trim(input, MAX_TEXT),
            description: trim(description, MAX_FIELD),
        },
        ChatEvent::End { code, stderr } => ChatEvent::End {
            code: *code,
            stderr: cut(stderr, MAX_FIELD),
        },
        other => other.clone(),
    }
}

fn recent_log(log: Vec<Value>) -> Vec<Value> {
    let mut left = MAX_HISTORY;
    let mut kept: Vec<Value> = log
        .into_iter()
        .rev()
        .filter(|e| e["kind"] != "context")
        .take(MAX_ENTRIES)
        .map(|e| {
            let max = match e["kind"].as_str() {
                Some("tool" | "tool_result" | "thinking") => MAX_FIELD,
                _ => MAX_TEXT,
            };
            let mut e = trim(&e, max);
            if let Some(o) = e.as_object_mut() {
                o.remove("images");
            }
            e
        })
        .take_while(|e| {
            let size = e.to_string().len();
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .collect();
    kept.reverse();
    kept
}

fn same_key(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a), Sha256::digest(b));
    a.iter().zip(b.iter()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn fresh_key() -> String {
    let mut raw = Vec::with_capacity(32);
    raw.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    raw.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Wire {
    Ready { web: String },
    Msg { from: String, body: Value },
    Left { id: String },
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Ask {
    id: u64,
    key: String,
    op: String,
    path: String,
    conv: String,
    prompt: String,
    llm: String,
    model: Option<String>,
    access: Option<Access>,
    permission: String,
    allow: bool,
    file: String,
    offset: usize,
}

enum Refusal {
    Key,
    Failed(AppError),
}

impl From<AppError> for Refusal {
    fn from(e: AppError) -> Self {
        Refusal::Failed(e)
    }
}

struct Held {
    token: String,
    bytes: Arc<Vec<u8>>,
}

#[derive(Default)]
struct Live {
    status: Status,
    web: String,
    phones: HashSet<String>,
    held: HashMap<String, Held>,
    turn: u64,
}

pub struct Deps {
    pub db: Arc<dyn LocalDb>,
    pub projects: Arc<ProjectService>,
    pub chats: Arc<ChatService>,
    pub builds: Arc<BuildService>,
    pub ready: Open,
    pub tap: Arc<RemoteTap>,
    pub token: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub dial: Dial,
    pub pack: Pack,
    pub tell: Tell,
    pub default_name: String,
}

pub struct RemoteControl {
    d: Deps,
    open: OnceLock<Open>,
    live: Mutex<Live>,
    changed: Condvar,
    jobs: AtomicUsize,
}

enum Over {
    Changed,
    SignedOut,
    Lost,
    Replaced,
}

impl RemoteControl {
    pub fn new(d: Deps) -> Arc<Self> {
        Arc::new(Self {
            d,
            open: OnceLock::new(),
            live: Mutex::default(),
            changed: Condvar::new(),
            jobs: AtomicUsize::new(0),
        })
    }

    pub fn use_packages(&self, open: Open) {
        let _ = self.open.set(open);
    }

    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || me.run());
    }

    fn read(&self, key: &str) -> Option<String> {
        self.d.db.get(key).ok().flatten().filter(|v| !v.is_empty())
    }

    fn ensure(&self, key: &str, make: impl Fn() -> String) -> AppResult<String> {
        if let Some(v) = self.read(key) {
            return Ok(v);
        }
        let v = make();
        self.d.db.set(key, &v)?;
        Ok(v)
    }

    fn enabled(&self) -> bool {
        self.read(ON).as_deref() == Some("1")
    }

    fn name(&self) -> String {
        self.read(NAME)
            .unwrap_or_else(|| self.d.default_name.clone())
    }

    pub fn state(&self) -> ControlState {
        let enabled = self.enabled();
        let live = self.live.lock().unwrap();
        let link = match (self.read(ID), self.read(KEY)) {
            (Some(id), Some(key)) if enabled && !live.web.is_empty() => {
                Some(format!("{}/app/remote#{id}.{key}", live.web))
            }
            _ => None,
        };
        ControlState {
            enabled,
            status: match live.status {
                _ if !enabled => Status::Off,
                Status::Off => Status::Connecting,
                s => s,
            },
            name: self.name(),
            link,
            phones: live.phones.len(),
        }
    }

    pub fn set(&self, on: Option<bool>, name: Option<String>) -> AppResult<ControlState> {
        if let Some(n) = name {
            let n: String = n.trim().chars().take(MAX_NAME).collect();
            self.d.db.set(NAME, &n)?;
        }
        if let Some(on) = on {
            if on {
                self.ensure(ID, new_id)?;
                self.ensure(KEY, fresh_key)?;
            }
            self.d.db.set(ON, if on { "1" } else { "0" })?;
        }
        self.restart();
        Ok(self.state())
    }

    pub fn renew(&self) -> AppResult<ControlState> {
        self.d.db.set(KEY, &fresh_key())?;
        let phones: Vec<String> = {
            let mut live = self.live.lock().unwrap();
            live.held.clear();
            live.phones.drain().collect()
        };
        let mut w = self.d.tap.watch.lock().unwrap();
        w.phones.clear();
        if let Some(out) = &w.out {
            for p in phones {
                let _ = out.send(Out::To(p, json!({ "ev": "bye" })));
            }
        }
        drop(w);
        self.report();
        Ok(self.state())
    }

    fn restart(&self) {
        self.live.lock().unwrap().turn += 1;
        self.changed.notify_all();
    }

    fn report(&self) {
        (self.d.tell)(json!({ "type": "control", "state": self.state() }));
    }

    fn mark(&self, status: Status) {
        {
            let mut live = self.live.lock().unwrap();
            if live.status == status {
                return;
            }
            live.status = status;
        }
        self.report();
    }

    fn wait(&self, turn: u64, longest: Option<Duration>, token: Option<&str>) {
        let begun = Instant::now();
        let mut live = self.live.lock().unwrap();
        while live.turn == turn {
            let step = longest.map(|l| l.saturating_sub(begun.elapsed()).min(ACCOUNT_CHECK));
            if step == Some(Duration::ZERO) {
                return;
            }
            live = match step {
                Some(s) => self.changed.wait_timeout(live, s).unwrap().0,
                None => self.changed.wait(live).unwrap(),
            };
            if step.is_some() {
                drop(live);
                if (self.d.token)().as_deref() != token {
                    return;
                }
                live = self.live.lock().unwrap();
            }
        }
    }

    fn run(self: Arc<Self>) {
        let mut retry = FIRST_RETRY;
        loop {
            let turn = self.live.lock().unwrap().turn;
            if !self.enabled() {
                self.mark(Status::Off);
                self.wait(turn, None, None);
                retry = FIRST_RETRY;
                continue;
            }
            let Some(token) = (self.d.token)() else {
                self.mark(Status::Signin);
                self.wait(turn, Some(Duration::from_secs(3600)), None);
                continue;
            };
            let seat = match self.ensure(ID, new_id) {
                Ok(id) => Seat {
                    id,
                    name: self.name(),
                    os: std::env::consts::OS.into(),
                },
                Err(_) => {
                    self.wait(turn, Some(LAST_RETRY), Some(&token));
                    continue;
                }
            };
            if retry == FIRST_RETRY {
                self.mark(Status::Connecting);
            }
            let mut conn = match (self.d.dial)(&seat, &token) {
                Ok(c) => c,
                Err(CloudFail::Unauthorized) => {
                    self.mark(Status::Signin);
                    self.wait(turn, Some(REFUSED_RETRY), Some(&token));
                    continue;
                }
                Err(_) => {
                    self.mark(Status::Offline);
                    self.wait(turn, Some(retry), Some(&token));
                    retry = (retry * 2).min(LAST_RETRY);
                    continue;
                }
            };
            let (tx, rx) = channel();
            self.d.tap.watch.lock().unwrap().out = Some(tx);
            let over = self.serve(conn.as_mut(), &rx, turn, &token);
            *self.d.tap.watch.lock().unwrap() = Watchers::default();
            let online = {
                let mut live = self.live.lock().unwrap();
                live.phones.clear();
                live.held.clear();
                live.status == Status::Online
            };
            if online {
                retry = FIRST_RETRY;
            }
            match over {
                Over::Changed => {
                    if !self.enabled() {
                        let _ = conn.send(r#"{"type":"off"}"#);
                    }
                }
                Over::SignedOut => {
                    self.mark(Status::Signin);
                    self.wait(turn, Some(REFUSED_RETRY), Some(&token));
                }
                Over::Replaced => {
                    self.mark(Status::Offline);
                    self.wait(turn, Some(REFUSED_RETRY), Some(&token));
                }
                Over::Lost => {
                    self.mark(Status::Offline);
                    self.wait(turn, Some(retry), Some(&token));
                    retry = (retry * 2).min(LAST_RETRY);
                }
            }
        }
    }

    fn serve(
        self: &Arc<Self>,
        conn: &mut dyn HubConn,
        rx: &Receiver<Out>,
        turn: u64,
        token: &str,
    ) -> Over {
        let mut pinged = Instant::now();
        let mut heard = Instant::now();
        let mut checked = Instant::now();
        loop {
            let phones = {
                let live = self.live.lock().unwrap();
                if live.turn != turn {
                    return Over::Changed;
                }
                live.phones.len()
            };
            if checked.elapsed() > ACCOUNT_CHECK {
                checked = Instant::now();
                if (self.d.token)().as_deref() != Some(token) {
                    return Over::Changed;
                }
            }
            if heard.elapsed() > SILENT {
                return Over::Lost;
            }
            if pinged.elapsed() > PING {
                pinged = Instant::now();
                if conn.send("ping").is_err() {
                    return Over::Lost;
                }
            }
            if self.flush(conn, rx).is_err() {
                return Over::Lost;
            }
            let tick = if phones > 0 || self.jobs.load(Ordering::SeqCst) > 0 {
                BUSY_TICK
            } else {
                IDLE_TICK
            };
            match conn.next(tick) {
                Ok(None) => {}
                Ok(Some(text)) => {
                    heard = Instant::now();
                    if let Ok(w) = serde_json::from_str::<Wire>(&text) {
                        self.heard(w);
                    }
                }
                Err(CloudFail::Unauthorized) => return Over::SignedOut,
                Err(CloudFail::Conflict) => return Over::Replaced,
                Err(_) => return Over::Lost,
            }
        }
    }

    fn flush(self: &Arc<Self>, conn: &mut dyn HubConn, rx: &Receiver<Out>) -> CloudResult<()> {
        let mut waiting: Option<(Vec<String>, String, ChatEvent)> = None;
        while let Ok(out) = rx.try_recv() {
            let out = match (waiting.take(), out) {
                (Some((p, c, mut old)), Out::Chat(p2, c2, new)) if p == p2 && c == c2 => {
                    if joined(&mut old, &new) {
                        waiting = Some((p, c, old));
                        continue;
                    }
                    say(conn, &p, &c, &old)?;
                    Out::Chat(p2, c2, new)
                }
                (Some((p, c, old)), out) => {
                    say(conn, &p, &c, &old)?;
                    out
                }
                (None, out) => out,
            };
            match out {
                Out::To(phone, body) => tell(conn, &phone, body)?,
                Out::Chat(p, c, ev) => waiting = Some((p, c, ev)),
                Out::Ended(dir) => self.rebuild(&dir),
            }
        }
        match waiting {
            Some((p, c, ev)) => say(conn, &p, &c, &ev),
            None => Ok(()),
        }
    }

    fn rebuild(&self, dir: &Path) {
        let project = dir.to_string_lossy();
        if !self.d.builds.watched(&project) {
            self.d.builds.request(&project, "remote");
        }
    }

    fn heard(self: &Arc<Self>, wire: Wire) {
        match wire {
            Wire::Ready { web } => {
                self.live.lock().unwrap().web = web;
                self.mark(Status::Online);
            }
            Wire::Left { id } => {
                self.d.tap.watch.lock().unwrap().phones.remove(&id);
                let known = {
                    let mut live = self.live.lock().unwrap();
                    live.held.remove(&id);
                    live.phones.remove(&id)
                };
                if known {
                    self.report();
                }
            }
            Wire::Msg { from, body } => {
                let Ok(ask) = serde_json::from_value::<Ask>(body) else {
                    return;
                };
                if self.jobs.fetch_add(1, Ordering::SeqCst) >= MAX_JOBS {
                    self.jobs.fetch_sub(1, Ordering::SeqCst);
                    self.reply(
                        &from,
                        json!({ "id": ask.id, "error": "busy", "code": "busy" }),
                    );
                    return;
                }
                let me = self.clone();
                std::thread::spawn(move || {
                    let id = ask.id;
                    let run = std::panic::AssertUnwindSafe(|| me.answer(&from, ask));
                    let body = match std::panic::catch_unwind(run) {
                        Ok(Ok(data)) => json!({ "id": id, "data": data }),
                        Ok(Err(Refusal::Key)) => json!({ "id": id, "error": "key", "code": "key" }),
                        Ok(Err(Refusal::Failed(e))) => json!({ "id": id, "error": e.to_string() }),
                        Err(_) => json!({ "id": id, "error": "internal" }),
                    };
                    me.reply(&from, body);
                    me.jobs.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    }

    fn reply(&self, phone: &str, body: Value) {
        if let Some(out) = &self.d.tap.watch.lock().unwrap().out {
            let _ = out.send(Out::To(phone.into(), body));
        }
    }

    fn known(&self, path: &str) -> AppResult<Recent> {
        self.d
            .projects
            .list_recent()
            .into_iter()
            .find(|r| r.exists && r.path == path)
            .ok_or_else(|| {
                AppError::msg(tr!(
                    "Không tìm thấy dự án này trên máy.",
                    "This project is not on the computer."
                ))
            })
    }

    fn enter(&self, path: &str) -> AppResult<PathBuf> {
        let r = self.known(path)?;
        match self.open.get() {
            Some(open) if !r.package.is_empty() => open(Path::new(&r.package)),
            _ => Ok(PathBuf::from(r.path)),
        }
    }

    fn answer(&self, phone: &str, a: Ask) -> Result<Value, Refusal> {
        let key = self.read(KEY).ok_or(Refusal::Key)?;
        if !self.enabled() || !same_key(&key, &a.key) {
            return Err(Refusal::Key);
        }
        if self.live.lock().unwrap().phones.insert(phone.into()) {
            self.report();
        }
        Ok(match a.op.as_str() {
            "projects" => json!({
                "name": self.name(),
                "projects": self.d.projects.list_recent().into_iter().filter(|r| r.exists)
                    .map(|r| json!({ "path": r.path, "name": r.name, "kind": r.kind, "opened": r.opened }))
                    .collect::<Vec<_>>(),
            }),
            "open" => self.op_open(phone, &a)?,
            "llms" => json!(self
                .d
                .chats
                .detect()
                .into_iter()
                .filter(|l| l.available && l.supported)
                .map(|l| json!({ "id": l.id, "name": l.name }))
                .collect::<Vec<_>>()),
            "choices" => {
                let c = self.d.chats.choices(&a.llm)?;
                json!({ "models": c.models })
            }
            "history" => self.op_history(phone, &a)?,
            "unwatch" => {
                self.d.tap.watch.lock().unwrap().phones.remove(phone);
                Value::Null
            }
            "send" => self.op_send(phone, a)?,
            "permission" => {
                self.in_project(&a)?;
                self.d
                    .chats
                    .answer_permission(&a.conv, &a.permission, a.allow, false)?;
                Value::Null
            }
            "stop" => {
                self.in_project(&a)?;
                self.d.chats.stop(&a.conv);
                Value::Null
            }
            "result" => self.op_result(phone, &a)?,
            "chunk" => self.op_chunk(phone, &a)?,
            _ => return Err(AppError::msg("unknown operation").into()),
        })
    }

    fn in_project(&self, a: &Ask) -> AppResult<PathBuf> {
        let dir = PathBuf::from(self.known(&a.path)?.path);
        if self
            .d
            .projects
            .manifest(&dir)?
            .conversation(&a.conv)
            .is_none()
        {
            return Err(AppError::msg(tr!(
                "Không tìm thấy hội thoại này.",
                "Conversation not found."
            )));
        }
        Ok(dir)
    }

    fn op_open(&self, phone: &str, a: &Ask) -> AppResult<Value> {
        let dir = self.enter(&a.path)?;
        {
            let mut w = self.d.tap.watch.lock().unwrap();
            if w.phones.get(phone).is_none_or(|(_, d)| *d != dir) {
                w.phones
                    .insert(phone.into(), (String::new(), dir.clone()));
            }
        }
        let m = self.d.projects.manifest(&dir)?;
        let running = self.d.chats.running();
        let mut list: Vec<_> = m.conversations.iter().filter(|c| !c.archived).collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.updated));
        let project = dir.to_string_lossy();
        let build = self.d.builds.current(&project);
        if build.version == 0 {
            self.d.builds.request(&project, "remote");
        }
        Ok(json!({
            "path": project,
            "name": m.name,
            "kind": m.kind(),
            "llm": m.llm,
            "version": build.version,
            "status": build.status,
            "conversations": list.iter().take(100).map(|c| json!({
                "id": c.id, "title": cut(&c.title, 200), "last": cut(&c.last, 200), "llm": c.llm,
                "updated": c.updated, "running": running.contains(&c.id),
            })).collect::<Vec<_>>(),
        }))
    }

    fn watch(&self, phone: &str, conv: &str, dir: &Path) {
        self.d
            .tap
            .watch
            .lock()
            .unwrap()
            .phones
            .insert(phone.into(), (conv.into(), dir.into()));
    }

    fn op_history(&self, phone: &str, a: &Ask) -> AppResult<Value> {
        let dir = self.in_project(a)?;
        self.watch(phone, &a.conv, &dir);
        let log = recent_log(self.d.projects.history(&dir, &a.conv));
        let pending: Vec<Value> = self
            .d
            .chats
            .waiting(&a.conv)
            .into_iter()
            .map(|(id, tool, input)| {
                json!({ "k": "permission", "id": id, "tool": tool, "input": trim(&input, MAX_TEXT), "description": null })
            })
            .collect();
        Ok(json!({
            "log": log,
            "running": self.d.chats.running().contains(&a.conv),
            "pending": pending,
        }))
    }

    fn op_send(&self, phone: &str, a: Ask) -> AppResult<Value> {
        let prompt = a.prompt.trim().to_string();
        if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT {
            return Err(AppError::msg(tr!(
                "Yêu cầu trống hoặc quá dài.",
                "The message is empty or too long."
            )));
        }
        let dir = self.enter(&a.path)?;
        let dir = (self.d.ready)(&dir)?;
        let m = self.d.projects.manifest(&dir)?;
        let fresh = a.conv.is_empty();
        let conv = if fresh {
            let llm = if a.llm.is_empty() { &m.llm } else { &a.llm };
            let info = self.d.chats.detect_one(llm)?;
            if !info.available || !info.supported {
                return Err(AppError::msg(tr!(
                    "{} chưa dùng được trên máy này.",
                    "{} is not ready on this computer.",
                    info.name
                )));
            }
            let title = cut(prompt.lines().next().unwrap_or(&prompt), 60);
            self.d
                .projects
                .create_conversation(&dir, llm.clone(), title, false)?
                .id
        } else {
            m.conversation(&a.conv)
                .map(|c| c.id.clone())
                .ok_or_else(|| {
                    AppError::msg(tr!(
                        "Không tìm thấy hội thoại này.",
                        "Conversation not found."
                    ))
                })?
        };
        if self.d.chats.running().contains(&conv) {
            return Err(AppError::msg(tr!(
                "AI đang trả lời trong hội thoại này. Hãy chờ xong hoặc bấm Dừng.",
                "This conversation is running. Wait for it to finish or press Stop."
            )));
        }
        let path = dir.to_string_lossy().to_string();
        self.watch(phone, &conv, &dir);
        let display = json!({ "text": prompt, "attachments": [], "images": [] });
        (self.d.tell)(json!({ "type": "prompt", "path": path, "conv": conv, "text": prompt }));
        self.d.chats.send(SendTurn {
            dir,
            conv: conv.clone(),
            prompt,
            files: vec![],
            display,
            options: TurnOptions {
                model: a.model,
                effort: None,
                access: Some(match a.access {
                    Some(Access::Plan) => Access::Plan,
                    _ => Access::Edit,
                }),
            }
            .clean(),
        })?;
        (self.d.tell)(json!({ "type": "refresh", "path": path }));
        Ok(json!({ "conv": conv }))
    }

    fn op_result(&self, phone: &str, a: &Ask) -> AppResult<Value> {
        let dir = PathBuf::from(self.known(&a.path)?.path);
        let m = self.d.projects.manifest(&dir)?;
        let file = self.d.projects.output_file(&dir)?;
        if !file.is_file() {
            return Err(AppError::msg(tr!(
                "Chưa có kết quả để xem. Hãy chờ dựng xong rồi thử lại.",
                "There is nothing to show yet. Wait for the build to finish and try again."
            )));
        }
        let out = (self.d.pack)(m.kind(), &dir, &file)?;
        if out.bytes.len() > MAX_RESULT {
            return Err(AppError::msg(tr!(
                "Kết quả quá lớn để xem từ xa. Hãy mở trên máy tính.",
                "The result is too large to view remotely. Open it on the computer."
            )));
        }
        let token = new_id();
        let size = out.bytes.len();
        self.live.lock().unwrap().held.insert(
            phone.into(),
            Held {
                token: token.clone(),
                bytes: Arc::new(out.bytes),
            },
        );
        Ok(json!({ "file": token, "kind": out.kind, "size": size }))
    }

    fn op_chunk(&self, phone: &str, a: &Ask) -> AppResult<Value> {
        let bytes = {
            let live = self.live.lock().unwrap();
            live.held
                .get(phone)
                .filter(|h| h.token == a.file)
                .map(|h| h.bytes.clone())
        }
        .ok_or_else(|| AppError::msg("expired"))?;
        let from = a.offset.min(bytes.len());
        let to = (from + CHUNK).min(bytes.len());
        if to == bytes.len() {
            let mut live = self.live.lock().unwrap();
            if live.held.get(phone).is_some_and(|h| h.token == a.file) {
                live.held.remove(phone);
            }
        }
        Ok(json!({
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes[from..to]),
            "next": to,
        }))
    }
}

fn joined(old: &mut ChatEvent, new: &ChatEvent) -> bool {
    match (old, new) {
        (ChatEvent::TextDelta { text }, ChatEvent::TextDelta { text: more })
        | (ChatEvent::ThinkingDelta { text }, ChatEvent::ThinkingDelta { text: more }) => {
            text.push_str(more);
            true
        }
        _ => false,
    }
}

fn tell(conn: &mut dyn HubConn, phone: &str, body: Value) -> CloudResult<()> {
    conn.send(&json!({ "type": "msg", "to": phone, "body": body }).to_string())
}

fn say(conn: &mut dyn HubConn, phones: &[String], conv: &str, ev: &ChatEvent) -> CloudResult<()> {
    for p in phones {
        tell(conn, p, json!({ "ev": "chat", "conv": conv, "data": ev }))?;
    }
    Ok(())
}
