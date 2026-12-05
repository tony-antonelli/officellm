use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::history::{Checkpoint, HistoryService};
use crate::domain::blame::{blame, file_change, BlameRange, Stamp, TimelineEntry};
use crate::domain::history::{as_text, compare, file_diff, ChangedFile, FileDiff, FileMap, Origin};
use crate::domain::project::{EntryKind, Manifest, Resource, Truth};
use crate::domain::sync::{
    has_markers, merge_meta, merge_with, plan_path, CloudProject, CloudVersion, CloudVersionInfo,
    ExternalItem, ExternalSource, Invite, Members, Overlap, Page, PathPlan, Peer, Presence, Role,
    SharePreview, SyncMeta, SyncPhase, SyncState, SyncStatus, SHARED_DIR, SHARE_LIMIT,
};
use crate::error::{AppError, AppResult};
use crate::ports::{
    CloudFail, EventSink, FileWatcher, HistoryStore, LiveEvent, ProjectCloud, ProjectStore,
};
use crate::shared::{new_id, now_ms};

const POLL: Duration = Duration::from_secs(30);
const SETTLE: Duration = Duration::from_millis(1000);
const QUICK: Duration = Duration::from_millis(150);
const PING: Duration = Duration::from_secs(25);
const BACKOFF_MIN: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(60);
const QUIET_DIRS: [&str; 5] = [".officellm", ".git", "node_modules", "build", "target"];

fn relevant(root: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(root) else {
        return false;
    };
    let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
    match parts.next() {
        None => false,
        Some(first) if QUIET_DIRS.contains(&first.as_ref()) => false,
        Some(first) => {
            !first.ends_with(".tmp")
                && rel
                    .components()
                    .all(|c| c.as_os_str() != "node_modules" && c.as_os_str() != ".git")
        }
    }
}
const ATTEMPTS: usize = 4;
const LIST_MAX: usize = 200;
const TIMELINE_FILES: usize = 12;
const BINARY_EXT: [&str; 9] = [
    ".png", ".jpg", ".jpeg", ".gif", ".pdf", ".webp", ".zip", ".ttf", ".otf",
];

fn app(e: Fail) -> AppError {
    match e {
        Fail::Cloud(c) => AppError::from(c),
        Fail::App(a) => a,
    }
}

pub type TokenFn = Arc<dyn Fn() -> Option<String> + Send + Sync>;
pub type BusyFn = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

pub struct SyncService {
    store: Arc<dyn ProjectStore>,
    files: Arc<dyn HistoryStore>,
    history: Arc<HistoryService>,
    cloud: Arc<dyn ProjectCloud>,
    sink: Arc<dyn EventSink>,
    token: TokenFn,
    busy: BusyFn,
    me: Mutex<std::sync::Weak<SyncService>>,
    locks: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    watcher: Arc<dyn FileWatcher>,
    watchers: Mutex<HashMap<PathBuf, Sender<bool>>>,
    focus: Mutex<HashMap<PathBuf, Option<String>>>,
    people: Mutex<HashMap<PathBuf, Vec<Peer>>>,
    last: Mutex<HashMap<PathBuf, SyncStatus>>,
    known: Mutex<HashMap<String, CloudVersion>>,
}

enum Fail {
    Cloud(CloudFail),
    App(AppError),
}

impl From<CloudFail> for Fail {
    fn from(e: CloudFail) -> Self {
        Fail::Cloud(e)
    }
}

impl From<AppError> for Fail {
    fn from(e: AppError) -> Self {
        Fail::App(e)
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::App(e.into())
    }
}

fn key(dir: &Path) -> String {
    dir.to_string_lossy().to_string()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn inside(dir: &Path, path: &str) -> Option<String> {
    let p = Path::new(path);
    if path.is_empty() {
        return Some(String::new());
    }
    if !p.is_absolute() {
        return safe_rel(path).then(|| path.replace('\\', "/"));
    }
    let rel = p.strip_prefix(dir).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    Some(parts.join("/"))
}

fn safe_rel(path: &str) -> bool {
    let p = Path::new(path);
    !p.is_absolute()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn local_path(dir: &Path, rel: &str) -> Option<String> {
    if rel.is_empty() {
        return Some(String::new());
    }
    safe_rel(rel).then(|| dir.join(rel).to_string_lossy().to_string())
}

pub fn meta_of(dir: &Path, m: &Manifest) -> SyncMeta {
    SyncMeta {
        name: m.name.clone(),
        kind: m.kind().to_string(),
        main: m.main_file().to_string(),
        template: m.template.clone(),
        truth: m
            .truth
            .iter()
            .map(|t| match inside(dir, &t.path) {
                Some(path) => Truth {
                    path,
                    origin: String::new(),
                    ..t.clone()
                },
                None => t.unshared(),
            })
            .collect(),
        resources: m
            .resources
            .iter()
            .filter_map(|r| {
                let path = inside(dir, &r.path)?;
                Some(Resource {
                    path,
                    origin: String::new(),
                    ..r.clone()
                })
            })
            .collect(),
    }
}

fn apply_meta(dir: &Path, m: &mut Manifest, meta: &SyncMeta) {
    if !meta.name.trim().is_empty() {
        m.name = meta.name.clone();
    }
    if !meta.kind.is_empty() {
        m.kind = meta.kind.clone();
    }
    if !meta.main.is_empty() {
        m.main = meta.main.clone();
    }
    m.template = meta.template.clone();
    let own_truth: Vec<Truth> = m
        .truth
        .iter()
        .filter(|t| inside(dir, &t.path).is_none())
        .cloned()
        .collect();
    let own_res: Vec<Resource> = m
        .resources
        .iter()
        .filter(|r| inside(dir, &r.path).is_none())
        .cloned()
        .collect();
    let origins: HashMap<String, String> = m
        .truth
        .iter()
        .map(|t| (t.id.clone(), t.origin.clone()))
        .chain(m.resources.iter().map(|r| (r.id.clone(), r.origin.clone())))
        .filter(|(_, o)| !o.is_empty())
        .collect();
    let origin_of = |id: &str| origins.get(id).cloned().unwrap_or_default();
    let own_ids: Vec<String> = own_truth.iter().map(|t| t.id.clone()).collect();
    m.truth = meta
        .truth
        .iter()
        .filter(|t| !own_ids.contains(&t.id))
        .filter_map(|t| {
            let path = local_path(dir, &t.path)?;
            Some(Truth {
                path,
                origin: origin_of(&t.id),
                ..t.clone()
            })
        })
        .chain(own_truth)
        .collect();
    m.resources = meta
        .resources
        .iter()
        .filter(|r| safe_rel(&r.path) || r.path.is_empty())
        .map(|r| Resource {
            origin: origin_of(&r.id),
            ..r.clone()
        })
        .chain(own_res)
        .collect();
}

fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let t = cleaned.trim().trim_matches('.').to_string();
    if t.is_empty() {
        "Du an".into()
    } else {
        t
    }
}

impl SyncService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: Arc<dyn ProjectStore>,
        files: Arc<dyn HistoryStore>,
        history: Arc<HistoryService>,
        cloud: Arc<dyn ProjectCloud>,
        sink: Arc<dyn EventSink>,
        token: TokenFn,
        busy: BusyFn,
        watcher: Arc<dyn FileWatcher>,
    ) -> Arc<Self> {
        let me = Arc::new(Self {
            store,
            files,
            history,
            cloud,
            sink,
            token,
            busy,
            me: Mutex::new(std::sync::Weak::new()),
            locks: Mutex::new(HashMap::new()),
            watcher,
            watchers: Mutex::new(HashMap::new()),
            focus: Mutex::new(HashMap::new()),
            people: Mutex::new(HashMap::new()),
            last: Mutex::new(HashMap::new()),
            known: Mutex::new(HashMap::new()),
        });
        *me.me.lock().unwrap() = Arc::downgrade(&me);
        me
    }

    fn token(&self) -> AppResult<String> {
        (self.token)().ok_or_else(|| {
            AppError::msg(tr!(
                "Hãy đăng nhập để đồng bộ dự án lên đám mây.",
                "Sign in to sync projects to the cloud."
            ))
        })
    }

    fn status_of(
        &self,
        dir: &Path,
        st: Option<&SyncState>,
        phase: SyncPhase,
        message: String,
    ) -> SyncStatus {
        SyncStatus {
            project: key(dir),
            phase,
            cloud_id: st.map(|s| s.cloud_id.clone()),
            role: st.map(|s| s.role),
            last_sync: st.map(|s| s.last_sync).unwrap_or(0),
            conflicts: st.map(|s| s.conflicts.clone()).unwrap_or_default(),
            message,
        }
    }

    fn publish(&self, status: SyncStatus) -> SyncStatus {
        self.last
            .lock()
            .unwrap()
            .insert(PathBuf::from(&status.project), status.clone());
        self.sink.sync(&status);
        status
    }

    pub fn status(&self, dir: &Path) -> SyncStatus {
        let st = self.store.read_sync_state(dir);
        if let Some(s) = self.last.lock().unwrap().get(dir) {
            if st.as_ref().map(|x| &x.cloud_id) == s.cloud_id.as_ref() {
                return s.clone();
            }
        }
        let phase = match (&st, (self.token)()) {
            (None, _) => SyncPhase::Off,
            (Some(_), None) => SyncPhase::SignedOut,
            (Some(s), Some(_)) if !s.conflicts.is_empty() => SyncPhase::Conflict,
            _ => SyncPhase::Idle,
        };
        self.status_of(dir, st.as_ref(), phase, String::new())
    }

    pub fn link(&self, dir: &Path) -> AppResult<SyncStatus> {
        if self.store.read_sync_state(dir).is_some() {
            return Ok(self.sync(dir));
        }
        let token = self.token()?;
        let m = self.store.load(dir)?;
        let p = self.cloud.create(&token, &m.name, m.kind())?;
        let st = SyncState {
            cloud_id: p.id,
            role: p.role,
            ..Default::default()
        };
        self.store.write_sync_state(dir, Some(&st))?;
        let status = self.sync(dir);
        self.watch(dir);
        Ok(status)
    }

    fn item(
        &self,
        id: &str,
        source: ExternalSource,
        origin: &str,
        copy: Option<&Path>,
        kind: EntryKind,
    ) -> ExternalItem {
        let p = Path::new(origin);
        let files = self.files.tree_files(copy.unwrap_or(p));
        ExternalItem {
            id: id.to_string(),
            source,
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| origin.to_string()),
            path: origin.to_string(),
            kind,
            exists: p.exists(),
            files: files.len() as u64,
            bytes: files.iter().map(|(_, n)| n).sum(),
            shared: copy.is_some(),
        }
    }

    fn copies(dir: &Path, m: &Manifest) -> Vec<(String, ExternalSource, String, PathBuf)> {
        let base = dir.join(SHARED_DIR);
        let truth = m.truth.iter().filter(|t| !t.origin.is_empty()).map(|t| {
            (
                t.id.clone(),
                ExternalSource::Truth,
                t.origin.clone(),
                PathBuf::from(&t.path),
            )
        });
        let res = m
            .resources
            .iter()
            .filter(|r| !r.origin.is_empty() && safe_rel(&r.path))
            .map(|r| {
                (
                    r.id.clone(),
                    ExternalSource::Resource,
                    r.origin.clone(),
                    dir.join(&r.path),
                )
            });
        truth
            .chain(res)
            .filter(|(_, _, _, copy)| copy.starts_with(&base) && copy != &base)
            .collect()
    }

    fn externals(&self, dir: &Path, m: &Manifest) -> Vec<ExternalItem> {
        let truth = m
            .truth
            .iter()
            .filter(|t| inside(dir, &t.path).is_none())
            .map(|t| self.item(&t.id, ExternalSource::Truth, &t.path, None, t.kind));
        let res = m
            .resources
            .iter()
            .filter(|r| inside(dir, &r.path).is_none())
            .map(|r| {
                self.item(
                    &r.id,
                    ExternalSource::Resource,
                    &r.path,
                    None,
                    self.store.entry_kind(Path::new(&r.path)),
                )
            });
        let shared = Self::copies(dir, m)
            .into_iter()
            .map(|(id, src, origin, copy)| {
                let kind = self.store.entry_kind(&copy);
                self.item(&id, src, &origin, Some(&copy), kind)
            });
        shared.chain(truth).chain(res).collect()
    }

    pub fn preview(&self, dir: &Path) -> AppResult<SharePreview> {
        let m = self.store.load(dir)?;
        let copies: Vec<PathBuf> = Self::copies(dir, &m).into_iter().map(|c| c.3).collect();
        let own: Vec<(PathBuf, u64)> = self
            .files
            .project_files(dir)
            .into_iter()
            .filter(|(f, _)| !copies.iter().any(|c| f.starts_with(c)))
            .collect();
        Ok(SharePreview {
            files: own.len() as u64,
            bytes: own.iter().map(|(_, n)| n).sum(),
            limit: SHARE_LIMIT,
            external: self.externals(dir, &m),
        })
    }

    fn too_big(bytes: u64) -> AppError {
        AppError::msg(tr!(
            "Dự án chia sẻ được tối đa {} MB, phần bạn chọn là {:.1} MB. Hãy bỏ chọn bớt.",
            "Shared projects can hold at most {} MB; the selection is {:.1} MB. Untick some resources or add heavy files to .gitignore.",
            SHARE_LIMIT / 1024 / 1024,
            bytes as f64 / 1024.0 / 1024.0
        ))
    }

    fn copy_in(&self, dir: &Path, src: &Path) -> AppResult<PathBuf> {
        let base = dir.join(SHARED_DIR);
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "tai-nguyen".into());
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if src.is_file() && !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        let mut dest = base.join(&name);
        let mut n = 2;
        while dest.exists() {
            dest = base.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        for (f, _) in self.files.tree_files(src) {
            let target = if src.is_file() {
                dest.clone()
            } else {
                dest.join(
                    f.strip_prefix(src)
                        .map_err(|e| AppError::msg(e.to_string()))?,
                )
            };
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&f, &target)?;
        }
        Ok(dest)
    }

    fn select(&self, dir: &Path, include: &[String]) -> AppResult<()> {
        let preview = self.preview(dir)?;
        let wanted = |e: &&ExternalItem| include.contains(&e.id) && (e.shared || e.exists);
        let total = preview.bytes
            + preview
                .external
                .iter()
                .filter(wanted)
                .map(|e| e.bytes)
                .sum::<u64>();
        if total > SHARE_LIMIT {
            return Err(Self::too_big(total));
        }
        let mut m = self.store.load(dir)?;
        let copies = Self::copies(dir, &m);
        let mut changed = false;
        for e in &preview.external {
            let keep = include.contains(&e.id);
            if !e.shared && keep && e.exists {
                let dest = self.copy_in(dir, Path::new(&e.path))?;
                let dest = dest.to_string_lossy().to_string();
                match e.source {
                    ExternalSource::Truth => {
                        if let Some(t) = m.truth.iter_mut().find(|t| t.id == e.id) {
                            t.path = dest;
                            t.origin = e.path.clone();
                        }
                    }
                    ExternalSource::Resource => {
                        if let Some(r) = m.resources.iter_mut().find(|r| r.id == e.id) {
                            r.path = inside(dir, &dest).unwrap_or(dest);
                            r.origin = e.path.clone();
                        }
                    }
                }
                changed = true;
            } else if e.shared && !keep && e.exists {
                if let Some((_, _, _, copy)) = copies.iter().find(|c| c.0 == e.id) {
                    if copy.is_dir() {
                        std::fs::remove_dir_all(copy)?;
                    } else if copy.exists() {
                        std::fs::remove_file(copy)?;
                    }
                }
                if let Some(t) = m.truth.iter_mut().find(|t| t.id == e.id) {
                    t.path = std::mem::take(&mut t.origin);
                }
                if let Some(r) = m.resources.iter_mut().find(|r| r.id == e.id) {
                    r.path = std::mem::take(&mut r.origin);
                }
                changed = true;
            }
        }
        if changed {
            self.store.save(dir, &m)?;
        }
        Ok(())
    }

    pub fn share(&self, dir: &Path, include: &[String]) -> AppResult<SyncStatus> {
        if self.store.read_sync_state(dir).is_none() {
            self.token()?;
            self.select(dir, include)?;
        }
        self.link(dir)
    }

    pub fn update_shared(&self, dir: &Path, include: &[String]) -> AppResult<SyncStatus> {
        if self.store.read_sync_state(dir).is_none() {
            return self.share(dir, include);
        }
        self.select(dir, include)?;
        Ok(self.sync(dir))
    }

    pub fn unlink(&self, dir: &Path) -> AppResult<SyncStatus> {
        self.store.write_sync_state(dir, None)?;
        if let Some(tx) = self.watchers.lock().unwrap().remove(dir) {
            let _ = tx.send(false);
        }
        self.last.lock().unwrap().remove(dir);
        Ok(self.publish(self.status_of(dir, None, SyncPhase::Off, String::new())))
    }

    pub fn watch(&self, dir: &Path) {
        if self.store.read_sync_state(dir).is_none() {
            return;
        }
        let mut w = self.watchers.lock().unwrap();
        if w.contains_key(dir) {
            return;
        }
        let Some(me) = self.me.lock().unwrap().upgrade() else {
            return;
        };
        let (tx, rx) = channel::<bool>();
        w.insert(dir.to_path_buf(), tx.clone());
        drop(w);
        let root = dir.to_path_buf();
        let edits = tx.clone();
        let guard = self
            .watcher
            .watch(
                dir,
                Box::new(move |p: PathBuf| {
                    if relevant(&root, &p) {
                        let _ = edits.send(false);
                    }
                }),
            )
            .ok();
        let dir = dir.to_path_buf();
        let poller = me.clone();
        let polled = dir.clone();
        std::thread::spawn(move || {
            let _guard = guard;
            loop {
                match rx.recv_timeout(POLL) {
                    Ok(true) => while rx.recv_timeout(QUICK).is_ok() {},
                    Ok(false) => while rx.recv_timeout(SETTLE).is_ok() {},
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if poller.store.read_sync_state(&polled).is_none() || !poller.watching(&polled) {
                    break;
                }
                poller.sync(&polled);
            }
        });
        std::thread::spawn(move || me.live_loop(&dir));
    }

    fn watching(&self, dir: &Path) -> bool {
        self.watchers.lock().unwrap().contains_key(dir)
    }

    fn nap(&self, dir: &Path, total: Duration) -> bool {
        let step = Duration::from_millis(250);
        let mut left = total;
        while !left.is_zero() {
            if !self.watching(dir) {
                return false;
            }
            let d = left.min(step);
            std::thread::sleep(d);
            left -= d;
        }
        self.watching(dir)
    }

    fn set_people(&self, dir: &Path, people: Vec<Peer>) {
        let changed = {
            let mut all = self.people.lock().unwrap();
            let before = all.get(dir).cloned().unwrap_or_default();
            if people.is_empty() {
                all.remove(dir);
            } else {
                all.insert(dir.to_path_buf(), people.clone());
            }
            before != people
        };
        if changed {
            self.sink.presence(&Presence {
                project: key(dir),
                people,
            });
        }
    }

    fn live_loop(&self, dir: &Path) {
        let mut backoff = BACKOFF_MIN;
        while self.watching(dir) {
            let (Some(st), Some(token)) = (self.store.read_sync_state(dir), (self.token)()) else {
                if !self.nap(dir, BACKOFF_MAX) {
                    break;
                }
                continue;
            };
            let mut conn = match self.cloud.live(&token, &st.cloud_id, std::env::consts::OS) {
                Ok(c) => c,
                Err(CloudFail::Other(_)) | Err(CloudFail::Unauthorized) => {
                    if !self.nap(dir, BACKOFF_MAX) {
                        break;
                    }
                    continue;
                }
                Err(_) => {
                    if !self.nap(dir, backoff) {
                        break;
                    }
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                    continue;
                }
            };
            backoff = BACKOFF_MIN;
            self.pull(dir);
            let mut sent: Option<Option<String>> = None;
            let mut pinged = std::time::Instant::now();
            let removed = loop {
                if !self.watching(dir) {
                    break false;
                }
                let want = self.focus.lock().unwrap().get(dir).cloned().unwrap_or(None);
                if sent.as_ref() != Some(&want) {
                    let msg = serde_json::json!({ "type": "focus", "file": want }).to_string();
                    if conn.send(&msg).is_err() {
                        break false;
                    }
                    sent = Some(want);
                }
                if pinged.elapsed() >= PING {
                    if conn.send("ping").is_err() {
                        break false;
                    }
                    pinged = std::time::Instant::now();
                }
                match conn.next() {
                    Ok(LiveEvent::Head { head, .. }) => {
                        let base = self.store.read_sync_state(dir).and_then(|s| s.base);
                        if base.as_deref() != Some(head.as_str()) {
                            self.pull(dir);
                        }
                    }
                    Ok(LiveEvent::Presence(people)) => self.set_people(dir, people),
                    Ok(LiveEvent::Tick) => {}
                    Err(CloudFail::Forbidden) | Err(CloudFail::NotFound) => break true,
                    Err(_) => break false,
                }
            };
            self.set_people(dir, vec![]);
            if removed {
                self.pull(dir);
                if !self.nap(dir, BACKOFF_MAX) {
                    break;
                }
            } else if !self.nap(dir, backoff) {
                break;
            }
        }
        self.set_people(dir, vec![]);
    }

    pub fn poke(&self, dir: &Path) {
        if let Some(tx) = self.watchers.lock().unwrap().get(dir) {
            let _ = tx.send(false);
            return;
        }
        self.watch(dir);
    }

    pub fn pull(&self, dir: &Path) {
        if let Some(tx) = self.watchers.lock().unwrap().get(dir) {
            let _ = tx.send(true);
        }
    }

    pub fn focus(&self, dir: &Path, file: Option<String>) {
        self.focus.lock().unwrap().insert(dir.to_path_buf(), file);
    }

    pub fn people(&self, dir: &Path) -> Vec<Peer> {
        self.people
            .lock()
            .unwrap()
            .get(dir)
            .cloned()
            .unwrap_or_default()
    }

    pub fn sync(&self, dir: &Path) -> SyncStatus {
        let st = self.store.read_sync_state(dir);
        let Some(_) = st else {
            return self.status_of(dir, None, SyncPhase::Off, String::new());
        };
        let Some(token) = (self.token)() else {
            return self.publish(self.status_of(
                dir,
                st.as_ref(),
                SyncPhase::SignedOut,
                String::new(),
            ));
        };
        if (self.busy)(dir) {
            return self.status(dir);
        }
        let lock = self
            .locks
            .lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_default()
            .clone();
        let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.publish(self.status_of(dir, st.as_ref(), SyncPhase::Syncing, String::new()));
        let result = self.run(dir, &token);
        let st = self.store.read_sync_state(dir);
        let status = match result {
            Ok(note) => {
                let phase = if st.as_ref().is_some_and(|s| !s.conflicts.is_empty()) {
                    SyncPhase::Conflict
                } else {
                    SyncPhase::Idle
                };
                self.status_of(dir, st.as_ref(), phase, note)
            }
            Err(Fail::Cloud(CloudFail::Offline(e))) => {
                self.status_of(dir, st.as_ref(), SyncPhase::Offline, e)
            }
            Err(Fail::Cloud(CloudFail::Unauthorized)) => {
                self.status_of(dir, st.as_ref(), SyncPhase::SignedOut, String::new())
            }
            Err(Fail::Cloud(e)) => {
                let msg = AppError::from(e).to_string();
                self.status_of(dir, st.as_ref(), SyncPhase::Error, msg)
            }
            Err(Fail::App(e)) => self.status_of(dir, st.as_ref(), SyncPhase::Error, e.to_string()),
        };
        self.publish(status)
    }

    fn ensure_blob(&self, token: &str, dir: &Path, id: &str, hash: &str) -> Result<Vec<u8>, Fail> {
        if let Ok(b) = self.files.read_blob(dir, hash) {
            return Ok(b);
        }
        let bytes = self.cloud.download(token, id, hash)?;
        if sha(&bytes) != hash {
            return Err(Fail::App(AppError::msg(tr!(
                "Tệp tải về bị lỗi. Hãy thử lại.",
                "A file downloaded from the cloud was corrupted. Please try again."
            ))));
        }
        self.files.put_blob(dir, &bytes)?;
        Ok(bytes)
    }

    fn push(
        &self,
        token: &str,
        dir: &Path,
        st: &SyncState,
        files: &FileMap,
        meta: &SyncMeta,
    ) -> Result<CloudVersion, Fail> {
        let hashes: Vec<String> = files
            .values()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for h in self.cloud.missing(token, &st.cloud_id, &hashes)? {
            let bytes = self.files.read_blob(dir, &h)?;
            self.cloud.upload(token, &st.cloud_id, &h, &bytes)?;
        }
        Ok(self
            .cloud
            .commit(token, &st.cloud_id, st.base.as_deref(), "", meta, files)?)
    }

    fn run(&self, dir: &Path, token: &str) -> Result<String, Fail> {
        let mut notes: Vec<String> = vec![];
        for _ in 0..ATTEMPTS {
            let Some(mut st) = self.store.read_sync_state(dir) else {
                return Ok(String::new());
            };
            let (project, head) = self.cloud.head(token, &st.cloud_id)?;
            st.role = project.role;
            st.conflicts.retain(|p| {
                self.files
                    .read_file(dir, p)
                    .is_some_and(|b| as_text(&b).is_some_and(has_markers))
            });
            let manifest = self.store.load(dir)?;
            let local_meta = meta_of(dir, &manifest);
            let local = self.files.capture(dir, None)?.files;
            let remote_id = head.as_ref().map(|v| v.id.clone());

            if remote_id == st.base {
                let dirty = local != st.base_files || st.base_meta.as_ref() != Some(&local_meta);
                let bytes: u64 = self.files.project_files(dir).iter().map(|(_, n)| n).sum();
                if dirty && st.role.can_write() && bytes > SHARE_LIMIT {
                    return Err(Fail::App(Self::too_big(bytes)));
                }
                if !dirty || !st.role.can_write() || !st.conflicts.is_empty() {
                    if dirty && !st.role.can_write() {
                        notes.push(tr!(
                            "Bạn chỉ có quyền xem, nên những gì bạn sửa trên máy này sẽ không được tải lên.",
                            "You can only view: changes on this machine are not uploaded."
                        ));
                    }
                    st.last_sync = now_ms();
                    self.store.write_sync_state(dir, Some(&st))?;
                    return Ok(notes.join(" "));
                }
                match self.push(token, dir, &st, &local, &local_meta) {
                    Ok(v) => {
                        st.base = Some(v.id);
                        st.base_files = local;
                        st.base_meta = Some(local_meta);
                        st.last_sync = now_ms();
                        self.store.write_sync_state(dir, Some(&st))?;
                        return Ok(notes.join(" "));
                    }
                    Err(Fail::Cloud(CloudFail::Conflict)) => continue,
                    Err(e) => return Err(e),
                }
            }

            let remote = head.unwrap_or(CloudVersion {
                id: String::new(),
                parent: None,
                author: None,
                message: String::new(),
                meta: st.base_meta.clone().unwrap_or_default(),
                files: FileMap::new(),
                file_count: 0,
                created_at: 0,
            });
            if local != remote.files {
                let _ = self.history.checkpoint(
                    dir,
                    Checkpoint {
                        origin: Origin::BeforeSync,
                        label: &tr!(
                            "Trước khi nhận thay đổi từ người khác",
                            "Before cloud changes"
                        ),
                        conv: None,
                        author: None,
                    },
                );
            }
            let paths: BTreeSet<&String> = st
                .base_files
                .keys()
                .chain(local.keys())
                .chain(remote.files.keys())
                .collect();
            let conflicts: Vec<String> = st.conflicts.clone();
            for path in paths {
                let (b, l, r) = (
                    st.base_files.get(path),
                    local.get(path),
                    remote.files.get(path),
                );
                match plan_path(b, l, r) {
                    PathPlan::Keep => {}
                    PathPlan::Delete => self.files.remove_file(dir, path)?,
                    PathPlan::Take(h) => {
                        let bytes = self.ensure_blob(token, dir, &st.cloud_id, &h)?;
                        self.files.write_file(dir, path, &bytes)?;
                    }
                    PathPlan::Merge => {
                        let theirs = self.ensure_blob(token, dir, &st.cloud_id, r.unwrap())?;
                        let mine = self.files.read_blob(dir, l.unwrap())?;
                        let base = match b {
                            Some(h) => self.ensure_blob(token, dir, &st.cloud_id, h).ok(),
                            None => Some(vec![]),
                        };
                        let texts = (
                            base.as_deref().and_then(as_text),
                            as_text(&mine),
                            as_text(&theirs),
                        );
                        let mine_wins = st.role.can_write();
                        let overlap = if mine_wins {
                            Overlap::Local
                        } else {
                            Overlap::Remote
                        };
                        let overlapped = if let (Some(bt), Some(mt), Some(tt)) = texts {
                            let (merged, overlapped) = merge_with(bt, mt, tt, overlap);
                            self.files.write_file(dir, path, merged.as_bytes())?;
                            overlapped
                        } else {
                            if !mine_wins {
                                self.files.write_file(dir, path, &theirs)?;
                            }
                            true
                        };
                        if overlapped && mine_wins {
                            notes.push(tr!(
                                "{}: có chỗ hai người cùng sửa, OfficeLLM giữ bản của bạn. Bản của người kia vẫn xem lại được trong Lịch sử phiên bản.",
                                "{}: where both of you edited the same place, your version was kept; the other is in the cloud history.",
                                path
                            ));
                        }
                    }
                }
            }
            let merged_meta = merge_meta(st.base_meta.as_ref(), &local_meta, &remote.meta);
            if merged_meta != local_meta {
                let mut m = self.store.load(dir)?;
                apply_meta(dir, &mut m, &merged_meta);
                self.store.save(dir, &m)?;
            }
            st.base = remote_id;
            st.base_files = remote.files;
            st.base_meta = Some(remote.meta);
            st.conflicts = conflicts;
            st.last_sync = now_ms();
            self.store.write_sync_state(dir, Some(&st))?;
            if let Some(a) = &remote.author {
                let label = tr!("Thay đổi từ người khác · {}", "Cloud changes · {}", a.name);
                let _ = self.history.checkpoint(
                    dir,
                    Checkpoint {
                        origin: Origin::Sync,
                        label: &label,
                        conv: None,
                        author: Some(a),
                    },
                );
            }
        }
        Err(Fail::Cloud(CloudFail::Conflict))
    }

    fn listed(&self, token: &str, id: &str, want: usize) -> AppResult<Vec<CloudVersion>> {
        Ok(self.cloud.versions(token, id, want.min(LIST_MAX))?)
    }

    pub fn cloud_versions(
        &self,
        dir: &Path,
        offset: usize,
        limit: usize,
    ) -> AppResult<Page<CloudVersionInfo>> {
        let token = self.token()?;
        let id = self.cloud_id(dir)?;
        let base = self.store.read_sync_state(dir).and_then(|s| s.base);
        let list = self.listed(&token, &id, offset + limit + 1)?;
        let more = list.len() > offset + limit;
        let items = list
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|v| CloudVersionInfo {
                current: base.as_deref() == Some(v.id.as_str()),
                id: v.id,
                at: v.created_at,
                author: v.author,
                message: v.message,
                file_count: v.file_count,
            })
            .collect();
        Ok(Page { items, more })
    }

    fn cloud_version(&self, dir: &Path, vid: &str) -> AppResult<(String, String, CloudVersion)> {
        let token = self.token()?;
        let id = self.cloud_id(dir)?;
        let mut v = self.cloud.version(&token, &id, vid)?;
        v.files.retain(|p, _| safe_rel(p));
        Ok((token, id, v))
    }

    pub fn cloud_files(&self, dir: &Path, vid: &str) -> AppResult<Vec<ChangedFile>> {
        let (_, _, v) = self.cloud_version(dir, vid)?;
        Ok(compare(&v.files, &self.files.capture(dir, None)?.files))
    }

    pub fn cloud_diff(&self, dir: &Path, vid: &str, path: &str) -> AppResult<FileDiff> {
        let (token, id, v) = self.cloud_version(dir, vid)?;
        let old = match v.files.get(path) {
            Some(h) => self.ensure_blob(&token, dir, &id, h).map_err(app)?,
            None => vec![],
        };
        let new = self.files.read_file(dir, path).unwrap_or_default();
        Ok(file_diff(path, &old, &new, 3))
    }

    pub fn cloud_restore(&self, dir: &Path, vid: &str, file: Option<&str>) -> AppResult<()> {
        let (token, id, v) = self.cloud_version(dir, vid)?;
        let lock = self
            .locks
            .lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_default()
            .clone();
        let held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let wanted: Vec<(String, String)> = match file {
            Some(p) => v
                .files
                .get(p)
                .map(|h| vec![(p.to_string(), h.clone())])
                .unwrap_or_default(),
            None => v
                .files
                .iter()
                .map(|(p, h)| (p.clone(), h.clone()))
                .collect(),
        };
        let mut blobs = Vec::with_capacity(wanted.len());
        for (p, h) in &wanted {
            blobs.push((
                p.clone(),
                self.ensure_blob(&token, dir, &id, h).map_err(app)?,
            ));
        }
        self.history.checkpoint(
            dir,
            Checkpoint {
                origin: Origin::BeforeRestore,
                label: &tr!("Trước khi lấy lại bản trên đám mây", "Before cloud restore"),
                conv: None,
                author: None,
            },
        )?;
        let now = self.files.capture(dir, None)?.files;
        let gone: Vec<&String> = match file {
            Some(p) => now
                .keys()
                .filter(|k| k.as_str() == p && !v.files.contains_key(p))
                .collect(),
            None => now.keys().filter(|k| !v.files.contains_key(*k)).collect(),
        };
        for p in gone {
            self.files.remove_file(dir, p)?;
        }
        for (p, bytes) in blobs {
            if now.get(&p).map(String::as_str) != v.files.get(&p).map(String::as_str) {
                self.files.write_file(dir, &p, &bytes)?;
            }
        }
        let who = v
            .author
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let label = match file {
            Some(p) => tr!(
                "Lấy lại {} từ bản của {}",
                "Restored {} from {}'s cloud version",
                p,
                who
            ),
            None => tr!(
                "Lấy lại bản trên đám mây của {}",
                "Restored {}'s cloud version",
                who
            ),
        };
        self.history.checkpoint(
            dir,
            Checkpoint {
                origin: Origin::Restore,
                label: &label,
                conv: None,
                author: None,
            },
        )?;
        drop(held);
        self.poke(dir);
        Ok(())
    }

    fn known_version(&self, token: &str, id: &str, vid: &str) -> AppResult<CloudVersion> {
        let key = format!("{id}/{vid}");
        if let Some(v) = self.known.lock().unwrap().get(&key) {
            return Ok(v.clone());
        }
        let mut v = self.cloud.version(token, id, vid)?;
        v.files.retain(|p, _| safe_rel(p));
        self.known.lock().unwrap().insert(key, v.clone());
        Ok(v)
    }

    fn text_in(
        &self,
        token: &str,
        dir: &Path,
        id: &str,
        v: &CloudVersion,
        path: &str,
    ) -> Option<String> {
        let h = v.files.get(path)?;
        let bytes = self.ensure_blob(token, dir, id, h).ok()?;
        as_text(&bytes).map(str::to_string)
    }

    pub fn blame(&self, dir: &Path, path: &str) -> AppResult<Vec<BlameRange>> {
        let token = self.token()?;
        let id = self.cloud_id(dir)?;
        let Some(current) = self.files.read_file(dir, path) else {
            return Ok(vec![]);
        };
        let Some(current) = as_text(&current) else {
            return Ok(vec![]);
        };
        let local = Stamp {
            version: None,
            author: None,
            at: std::fs::metadata(dir.join(path))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or_else(now_ms),
        };
        let list = self.listed(&token, &id, LIST_MAX)?;
        let older = |vid: &str| {
            list.iter()
                .position(|v| v.id == vid)
                .and_then(|i| list.get(i + 1))
                .map(|v| v.id.clone())
        };
        let mut chain = vec![];
        let mut seen = std::collections::HashSet::new();
        let mut next = self.store.read_sync_state(dir).and_then(|s| s.base);
        while let Some(vid) = next.take() {
            if !seen.insert(vid.clone()) || chain.len() > LIST_MAX {
                break;
            }
            let Ok(v) = self.known_version(&token, &id, &vid) else {
                next = older(&vid);
                continue;
            };
            let text = self.text_in(&token, dir, &id, &v, path);
            let absent = text.is_none();
            chain.push((
                Stamp {
                    version: Some(v.id.clone()),
                    author: v.author.clone(),
                    at: v.created_at,
                },
                text,
            ));
            if absent {
                break;
            }
            next = v
                .parent
                .clone()
                .filter(|p| {
                    list.iter().any(|x| &x.id == p) || self.known_version(&token, &id, p).is_ok()
                })
                .or_else(|| older(&v.id));
        }
        Ok(blame(current, &local, &chain))
    }

    pub fn timeline(
        &self,
        dir: &Path,
        offset: usize,
        limit: usize,
    ) -> AppResult<Page<TimelineEntry>> {
        let token = self.token()?;
        let id = self.cloud_id(dir)?;
        let base = self.store.read_sync_state(dir).and_then(|s| s.base);
        let list = self.listed(&token, &id, offset + limit + 1)?;
        let more = list.len() > offset + limit;
        let mut items = vec![];
        for (i, listed) in list.iter().enumerate().skip(offset).take(limit) {
            let v = self.known_version(&token, &id, &listed.id)?;
            let before = v
                .parent
                .as_deref()
                .and_then(|p| self.known_version(&token, &id, p).ok())
                .or_else(|| {
                    list.get(i + 1)
                        .and_then(|o| self.known_version(&token, &id, &o.id).ok())
                })
                .map(|p| p.files)
                .unwrap_or_default();
            let changes = compare(&before, &v.files);
            let hidden = changes.len().saturating_sub(TIMELINE_FILES);
            let read =
                |h: Option<&String>| h.and_then(|h| self.ensure_blob(&token, dir, &id, h).ok());
            let files = changes
                .into_iter()
                .take(TIMELINE_FILES)
                .map(|c| {
                    let text_like = !BINARY_EXT
                        .iter()
                        .any(|e| c.path.to_lowercase().ends_with(e));
                    let (old, new) = if text_like {
                        (read(before.get(&c.path)), read(v.files.get(&c.path)))
                    } else {
                        (None, None)
                    };
                    file_change(&c.path, c.change, old.as_deref(), new.as_deref())
                })
                .collect();
            items.push(TimelineEntry {
                current: base.as_deref() == Some(v.id.as_str()),
                id: v.id,
                parent: v.parent,
                at: v.created_at,
                author: v.author,
                message: v.message,
                files,
                more: hidden,
            });
        }
        Ok(Page { items, more })
    }

    pub fn list(&self) -> AppResult<Vec<CloudProject>> {
        Ok(self.cloud.list(&self.token()?)?)
    }

    pub fn clone_project(&self, id: &str, parent: &Path) -> AppResult<PathBuf> {
        let token = self.token()?;
        let (project, head) = self.cloud.head(&token, id)?;
        let meta = head.as_ref().map(|v| v.meta.clone()).unwrap_or_default();
        let name = if meta.name.trim().is_empty() {
            project.name.clone()
        } else {
            meta.name.clone()
        };
        let base = folder_name(&name);
        let mut dir = parent.join(&base);
        let mut n = 2;
        while dir.exists() {
            dir = parent.join(format!("{base} ({n})"));
            n += 1;
        }
        std::fs::create_dir_all(&dir)?;
        let mut m = Manifest::new(
            name,
            project.kind.clone(),
            String::new(),
            meta.template.clone(),
            meta.main.clone(),
            new_id(),
            now_ms(),
        );
        apply_meta(&dir, &mut m, &meta);
        self.store.save(&dir, &m)?;
        let st = SyncState {
            cloud_id: project.id,
            role: project.role,
            base_meta: Some(meta_of(&dir, &m)),
            ..Default::default()
        };
        self.store.write_sync_state(&dir, Some(&st))?;
        let status = self.sync(&dir);
        if matches!(status.phase, SyncPhase::Error | SyncPhase::Offline) {
            return Err(AppError::msg(status.message));
        }
        self.watch(&dir);
        Ok(dir)
    }

    pub fn accept(&self, invite: &str, parent: &Path) -> AppResult<PathBuf> {
        let token = self.token()?;
        let p = self.cloud.accept(&token, invite.trim())?;
        self.clone_project(&p.id, parent)
    }

    fn cloud_id(&self, dir: &Path) -> AppResult<String> {
        self.store
            .read_sync_state(dir)
            .map(|s| s.cloud_id)
            .ok_or_else(|| {
                AppError::msg(tr!(
                    "Dự án này chưa được đồng bộ lên đám mây.",
                    "This project is not synced to the cloud."
                ))
            })
    }

    pub fn members(&self, dir: &Path) -> AppResult<Members> {
        Ok(self.cloud.members(&self.token()?, &self.cloud_id(dir)?)?)
    }

    pub fn invite(&self, dir: &Path, role: Role) -> AppResult<Invite> {
        Ok(self
            .cloud
            .invite(&self.token()?, &self.cloud_id(dir)?, role)?)
    }

    pub fn set_role(&self, dir: &Path, user: &str, role: Role) -> AppResult<Members> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        self.cloud.set_role(&token, &id, user, role)?;
        Ok(self.cloud.members(&token, &id)?)
    }

    pub fn remove_member(&self, dir: &Path, user: &str) -> AppResult<Members> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        self.cloud.remove_member(&token, &id, user)?;
        Ok(self.cloud.members(&token, &id)?)
    }
}
