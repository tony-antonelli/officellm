use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::domain::catalog::{StudyItem, StudyStatus};
use crate::domain::chat::{is_plain_call, ChatEvent};
use crate::error::AppResult;
use crate::ports::{AgentRuntime, ProjectStore, TurnHandle, TurnRequest, TurnSink};

pub const FILE: &str = ".officellm/study.json";
const TIMEOUT: Duration = Duration::from_secs(900);
const MARK: &str = "```study-";

#[derive(Default)]
pub struct Jobs {
    file: Mutex<()>,
    running: Mutex<HashMap<String, Option<Arc<dyn TurnHandle>>>>,
}

fn key(dir: &Path, id: &str) -> String {
    format!("{}\u{0}{id}", dir.display())
}

fn load(store: &dyn ProjectStore, dir: &Path) -> Vec<StudyItem> {
    store
        .read_source(dir, FILE)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(store: &dyn ProjectStore, dir: &Path, items: &[StudyItem]) -> AppResult<()> {
    let text = serde_json::to_string_pretty(items)?;
    store.write_source(dir, FILE, &text)
}

impl Jobs {
    fn edit<T>(
        &self,
        store: &dyn ProjectStore,
        dir: &Path,
        f: impl FnOnce(&mut Vec<StudyItem>) -> T,
    ) -> AppResult<T> {
        let _guard = self.file.lock().unwrap();
        let mut items = load(store, dir);
        let out = f(&mut items);
        save(store, dir, &items)?;
        Ok(out)
    }

    fn track(&self, dir: &Path, id: &str, h: Arc<dyn TurnHandle>) -> bool {
        match self.running.lock().unwrap().get_mut(&key(dir, id)) {
            Some(slot) => {
                *slot = Some(h);
                true
            }
            None => false,
        }
    }

    fn is_running(&self, dir: &Path, id: &str) -> bool {
        self.running.lock().unwrap().contains_key(&key(dir, id))
    }

    pub fn list(&self, store: &dyn ProjectStore, dir: &Path) -> Vec<StudyItem> {
        let items = {
            let _guard = self.file.lock().unwrap();
            load(store, dir)
        };
        let orphan =
            |i: &StudyItem| i.status == StudyStatus::Running && !self.is_running(dir, &i.id);
        if !items.iter().any(orphan) {
            return items;
        }
        let lost = tr!(
            "Bị gián đoạn khi ứng dụng đóng.",
            "Interrupted when the app closed."
        );
        self.edit(store, dir, |items| {
            for i in items.iter_mut().filter(|i| orphan(i)) {
                i.status = StudyStatus::Failed;
                i.error = lost.to_string();
            }
            items.clone()
        })
        .unwrap_or(items)
    }

    pub fn add(&self, store: &dyn ProjectStore, dir: &Path, item: StudyItem) -> AppResult<()> {
        self.running
            .lock()
            .unwrap()
            .insert(key(dir, &item.id), None);
        let added = self.edit(store, dir, |items| items.insert(0, item.clone()));
        if added.is_err() {
            self.running.lock().unwrap().remove(&key(dir, &item.id));
        }
        added
    }

    pub fn remove(&self, store: &dyn ProjectStore, dir: &Path, id: &str) -> AppResult<()> {
        if let Some(Some(h)) = self.running.lock().unwrap().remove(&key(dir, id)) {
            h.stop();
        }
        self.edit(store, dir, |items| items.retain(|i| i.id != id))
    }

    fn settle(
        &self,
        store: &dyn ProjectStore,
        dir: &Path,
        id: &str,
        result: Result<String, String>,
    ) {
        if self.running.lock().unwrap().remove(&key(dir, id)).is_none() {
            return;
        }
        let _ = self.edit(store, dir, |items| {
            if let Some(i) = items.iter_mut().find(|i| i.id == id) {
                match result {
                    Ok(text) => {
                        i.status = StudyStatus::Done;
                        i.text = text;
                    }
                    Err(e) => {
                        i.status = StudyStatus::Failed;
                        i.error = e;
                    }
                }
            }
        });
    }
}

struct Collector {
    search: Option<String>,
    messages: Mutex<Vec<String>>,
    deltas: Mutex<String>,
    done: Mutex<Option<mpsc::Sender<Option<String>>>>,
    handle: Mutex<Option<Arc<dyn TurnHandle>>>,
    waiting: Mutex<Vec<(String, Value)>>,
}

impl Collector {
    fn deny(&self, id: String, input: Value) {
        match self.handle.lock().unwrap().as_ref() {
            Some(h) => {
                let _ = h.answer_permission(&id, false, &input);
            }
            None => self.waiting.lock().unwrap().push((id, input)),
        }
    }

    fn attach(&self, h: Arc<dyn TurnHandle>) {
        *self.handle.lock().unwrap() = Some(h.clone());
        for (id, input) in self.waiting.lock().unwrap().drain(..) {
            let _ = h.answer_permission(&id, false, &input);
        }
    }

    fn answer(&self) -> String {
        let messages = self.messages.lock().unwrap();
        let pick = messages
            .iter()
            .rev()
            .find(|m| m.contains(MARK))
            .or_else(|| messages.last());
        match pick {
            Some(m) => m.trim().to_string(),
            None => self.deltas.lock().unwrap().trim().to_string(),
        }
    }
}

impl TurnSink for Collector {
    fn event(&self, ev: ChatEvent) {
        match ev {
            ChatEvent::Assistant { text } if !text.trim().is_empty() => {
                self.messages.lock().unwrap().push(text)
            }
            ChatEvent::TextDelta { text } => self.deltas.lock().unwrap().push_str(&text),
            ChatEvent::Permission { id, input, .. } => self.deny(id, input),
            _ => {}
        }
    }

    fn auto_allow(&self, tool: &str, input: &Value) -> bool {
        tool == "Bash"
            && self.search.as_deref().is_some_and(|prefix| {
                input
                    .get("command")
                    .and_then(|v| v.as_str())
                    .is_some_and(|c| is_plain_call(c, prefix))
            })
    }

    fn finish(&self, code: Option<i32>, stderr: String) {
        let failed = code.is_some_and(|c| c != 0) && !stderr.trim().is_empty();
        if let Some(tx) = self.done.lock().unwrap().take() {
            let _ = tx.send(failed.then(|| stderr.trim().to_string()));
        }
    }
}

pub struct Job {
    pub store: Arc<dyn ProjectStore>,
    pub jobs: Arc<Jobs>,
    pub dir: PathBuf,
    pub id: String,
    pub runtime: Arc<dyn AgentRuntime>,
}

impl Job {
    fn execute(&self, turn: TurnRequest) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        let sink = Arc::new(Collector {
            search: self.store.search_command(),
            messages: Mutex::new(Vec::new()),
            deltas: Mutex::new(String::new()),
            done: Mutex::new(Some(tx)),
            handle: Mutex::new(None),
            waiting: Mutex::new(Vec::new()),
        });
        let started = self.runtime.start(turn, sink.clone());
        let handle: Arc<dyn TurnHandle> = Arc::from(started.map_err(|e| e.to_string())?);
        sink.attach(handle.clone());
        if !self.jobs.track(&self.dir, &self.id, handle.clone()) {
            handle.stop();
            return Err(String::new());
        }
        match rx.recv_timeout(TIMEOUT) {
            Ok(None) => {}
            Ok(Some(err)) => return Err(err),
            Err(_) => {
                handle.stop();
                return Err(tr!(
                    "AI làm quá lâu nên đã dừng.",
                    "The AI took too long and was stopped."
                )
                .to_string());
            }
        }
        let text = sink.answer();
        if text.is_empty() {
            return Err(
                tr!("AI không trả về nội dung nào.", "The AI returned nothing.").to_string(),
            );
        }
        Ok(text)
    }

    pub fn spawn(self, turn: TurnRequest) {
        std::thread::spawn(move || {
            let result = self.execute(turn);
            self.jobs
                .settle(self.store.as_ref(), &self.dir, &self.id, result);
        });
    }
}
