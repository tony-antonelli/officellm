use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, UNIX_EPOCH};

use super::history::HistoryService;
use super::registry::Compilers;
use crate::domain::build::{BuildState, BuildStatus, CompileOutput};
use crate::error::AppResult;
use crate::ports::{EventSink, FileWatcher, ProjectStore, WatchGuard};
use crate::shared::now_ms;

const DEBOUNCE: Duration = Duration::from_millis(350);

#[derive(Default)]
struct Queue {
    building: bool,
    pending: Option<String>,
    state: BuildState,
}

pub struct BuildService {
    store: Arc<dyn ProjectStore>,
    compilers: Compilers,
    sink: Arc<dyn EventSink>,
    watcher: Arc<dyn FileWatcher>,
    history: Arc<HistoryService>,
    queues: Mutex<HashMap<String, Arc<Mutex<Queue>>>>,
    watches: Mutex<HashMap<String, Box<dyn WatchGuard>>>,
    me: Weak<BuildService>,
}

fn modified_ms(p: &Path) -> u64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl BuildService {
    pub fn new(
        store: Arc<dyn ProjectStore>,
        compilers: Compilers,
        sink: Arc<dyn EventSink>,
        watcher: Arc<dyn FileWatcher>,
        history: Arc<HistoryService>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            store,
            compilers,
            sink,
            watcher,
            history,
            queues: Default::default(),
            watches: Default::default(),
            me: me.clone(),
        })
    }

    fn queue(&self, project: &str) -> Arc<Mutex<Queue>> {
        self.queues
            .lock()
            .unwrap()
            .entry(project.to_string())
            .or_default()
            .clone()
    }

    fn pdf_version(&self, dir: &Path) -> u64 {
        self.store
            .load(dir)
            .ok()
            .and_then(|m| {
                self.compilers
                    .for_kind(m.kind())
                    .ok()
                    .map(|c| c.output(dir, &m))
            })
            .map(|p| modified_ms(&p))
            .unwrap_or(0)
    }

    pub fn request(&self, project: &str, reason: &str) {
        let q = self.queue(project);
        {
            let mut g = q.lock().unwrap();
            if g.building {
                g.pending = Some(reason.to_string());
                return;
            }
            g.building = true;
        }
        let Some(me) = self.me.upgrade() else { return };
        let project = project.to_string();
        let mut reason = reason.to_string();
        std::thread::spawn(move || loop {
            let st = me.run_once(&project, &reason, &q);
            let mut g = q.lock().unwrap();
            g.state = st;
            match g.pending.take() {
                Some(r) => reason = r,
                None => {
                    g.building = false;
                    break;
                }
            }
        });
    }

    fn run_once(&self, project: &str, reason: &str, q: &Mutex<Queue>) -> BuildState {
        let dir = PathBuf::from(project);
        let mut st = BuildState::started(project, reason, now_ms(), self.pdf_version(&dir));
        q.lock().unwrap().state = st.clone();
        self.sink.build(&st);
        let out = match self
            .store
            .load(&dir)
            .and_then(|m| Ok((self.compilers.for_kind(m.kind())?, m)))
        {
            Ok((compiler, m)) => compiler.compile(&dir, &m),
            Err(e) => CompileOutput {
                ok: false,
                errors: vec![e.to_string()],
                log: String::new(),
            },
        };
        let ok = out.ok;
        st.finish(out, now_ms(), self.pdf_version(&dir));
        if ok {
            let _ = self.history.note_build(&dir);
        }
        self.sink.build(&st);
        st
    }

    pub fn watch(&self, project: &str) -> AppResult<BuildState> {
        let dir = PathBuf::from(project);
        let m = self.store.load(&dir)?;
        let compiler = self.compilers.for_kind(m.kind())?;
        let sources = compiler.clone();
        let mut resumed = false;
        {
            let mut watches = self.watches.lock().unwrap();
            if !watches.contains_key(project) {
                let (tx, rx) = channel::<PathBuf>();
                let guard = self.watcher.watch(
                    &dir,
                    Box::new(move |p| {
                        let _ = tx.send(p);
                    }),
                )?;
                watches.insert(project.to_string(), guard);
                resumed = true;
                let me = self.me.clone();
                let project = project.to_string();
                let dir = dir.clone();
                std::thread::spawn(move || {
                    let mut changed: Option<String> = None;
                    loop {
                        match rx.recv_timeout(DEBOUNCE) {
                            Ok(p) => {
                                if let Ok(rel) = p.strip_prefix(&dir) {
                                    if compiler.is_source(rel) {
                                        changed = Some(rel.to_string_lossy().replace('\\', "/"));
                                    }
                                }
                            }
                            Err(RecvTimeoutError::Timeout) => {
                                if let Some(rel) = changed.take() {
                                    match me.upgrade() {
                                        Some(s) => {
                                            s.request(&project, &tr!("đổi {}", "changed {}", rel))
                                        }
                                        None => break,
                                    }
                                }
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                });
            }
        }
        let st = self.queue(project).lock().unwrap().state.clone();
        if !st.has_run() {
            self.request(project, &tr!("mở dự án", "project opened"));
        } else if resumed
            && self
                .store
                .changed_after(&dir, st.started_at, &|rel| sources.is_source(rel))
        {
            self.request(project, &tr!("đổi khi tab ngủ", "changed while asleep"));
        }
        let status = if st.has_run() {
            st.status
        } else {
            BuildStatus::Idle
        };
        Ok(BuildState {
            project: project.to_string(),
            status,
            version: self.pdf_version(&dir),
            ..st
        })
    }

    pub fn watched(&self, project: &str) -> bool {
        self.watches.lock().unwrap().contains_key(project)
    }

    pub fn current(&self, project: &str) -> BuildState {
        let st = self.queue(project).lock().unwrap().state.clone();
        BuildState {
            project: project.to_string(),
            version: self.pdf_version(Path::new(project)),
            ..st
        }
    }

    pub fn unwatch(&self, project: &str) {
        self.watches.lock().unwrap().remove(project);
    }
}
