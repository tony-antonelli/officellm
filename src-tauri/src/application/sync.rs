use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::history::{Checkpoint, HistoryService};
use crate::domain::blame::{blame, file_change, BlameRange, Stamp, TimelineEntry};
use crate::domain::history::{as_text, compare, file_diff, ChangedFile, FileDiff, FileMap, Origin};
use crate::domain::project::{EntryKind, Manifest, Resource, Truth};
use crate::domain::sync::{
    copy_name, fold_same_name, has_markers, merge_file, merge_meta, plan_path, shield_from_legacy,
    sort_truth, summarize_incoming, CloudProject, CloudVersion, CloudVersionInfo, Comment,
    EventPage, EventQuery, ExternalItem, ExternalSource, FetchProgress, FetchStage, Invite,
    InviteInfo, Limits, Members, Overlap, Page, PathPlan, Peer, Presence, Role, SharePreview,
    SyncMeta, SyncPhase, SyncState, SyncStatus, Transfer, TransferKind, LEGACY_SHARED_DIR,
    LOCAL_ONLY, SHARED_DIR, SYNC_FORMAT,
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
const LOCAL_ONLY_KINDS: [&str; 1] = ["reels"];
const QUIET_DIRS: [&str; 5] = [".officellm", ".git", "node_modules", "build", "target"];

pub(super) fn relevant(root: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(root) else {
        return false;
    };
    let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
    match parts.next() {
        None => false,
        Some(first) if QUIET_DIRS.contains(&first.as_ref()) => false,
        Some(first) if LOCAL_ONLY.contains(&first.as_ref()) && parts.next().is_none() => false,
        Some(first) if first == ".claude" => {
            let rest: Vec<_> = parts.collect();
            !(rest.len() >= 3
                && rest[0] == "plugins"
                && crate::domain::plugin::per_machine(&rest[2]))
        }
        Some(first) => {
            !first.ends_with(".tmp")
                && rel
                    .components()
                    .all(|c| c.as_os_str() != "node_modules" && c.as_os_str() != ".git")
        }
    }
}
const ATTEMPTS: usize = 4;
const BLOB_TRIES: usize = 3;
const LANES: usize = 6;
const ANNOUNCE_FILES: usize = 10;
const LIMITS_TTL: Duration = Duration::from_secs(300);
const ANNOUNCE_BYTES: u64 = 2 * 1024 * 1024;

fn lanes<T: Sync>(items: &[T], each: impl Fn(&T) -> Result<(), Fail> + Sync) -> Result<(), Fail> {
    let next = AtomicUsize::new(0);
    let failed: Mutex<Option<Fail>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..LANES.min(items.len()) {
            s.spawn(|| loop {
                if failed.lock().unwrap().is_some() {
                    break;
                }
                let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                if let Err(e) = each(item) {
                    failed.lock().unwrap().get_or_insert(e);
                    break;
                }
            });
        }
    });
    match failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
const LIST_MAX: usize = 200;
const TIMELINE_FILES: usize = 12;
const BINARY_EXT: [&str; 9] = [
    ".png", ".jpg", ".jpeg", ".gif", ".pdf", ".webp", ".zip", ".ttf", ".otf",
];

fn app(e: Fail) -> AppError {
    match e {
        Fail::Cloud(c) => AppError::from(c),
        Fail::App(a) => a,
        Fail::ReadOnly => AppError::msg(read_only_note()),
    }
}

fn read_only_note() -> String {
    tr!(
        "Bạn chỉ có quyền xem nên những gì bạn sửa trên máy này không được đồng bộ. Bạn vẫn bình luận được; hãy Fork để có bản riêng mà sửa.",
        "You can only view this project, so changes on this machine are not synced. You can still comment; fork it to keep your own copy and edit."
    )
}

fn copy_tree(from: &Path, to: &Path, skip: &[PathBuf]) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        if skip.iter().any(|s| s == &src) {
            continue;
        }
        let dest = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&src, &dest, skip)?;
        } else if kind.is_file() {
            std::fs::copy(&src, &dest)?;
        }
    }
    Ok(())
}

pub type TokenFn = Arc<dyn Fn() -> Option<String> + Send + Sync>;
pub type BusyFn = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

pub fn shared_dir(dir: &Path) -> PathBuf {
    let legacy = dir.join(LEGACY_SHARED_DIR);
    if legacy.is_dir() && !dir.join(SHARED_DIR).exists() {
        legacy
    } else {
        dir.join(SHARED_DIR)
    }
}

type Focus = (Option<String>, u64, u64);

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
    focus: Mutex<HashMap<PathBuf, Focus>>,
    people: Mutex<HashMap<PathBuf, Vec<Peer>>>,
    last: Mutex<HashMap<PathBuf, SyncStatus>>,
    known: Mutex<HashMap<String, CloudVersion>>,
    limits: Mutex<HashMap<String, (Limits, Instant)>>,
}

enum Fail {
    Cloud(CloudFail),
    App(AppError),
    ReadOnly,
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

fn lost_sources(dir: &Path, base: Option<&SyncMeta>, local: &SyncMeta) -> Vec<String> {
    let Some(base) = base else {
        return vec![];
    };
    let kept: HashSet<(&str, &str)> = local
        .truth
        .iter()
        .map(|t| (t.id.as_str(), t.path.as_str()))
        .chain(
            local
                .resources
                .iter()
                .map(|r| (r.id.as_str(), r.path.as_str())),
        )
        .collect();
    base.truth
        .iter()
        .map(|t| (t.id.as_str(), t.path.as_str()))
        .chain(
            base.resources
                .iter()
                .map(|r| (r.id.as_str(), r.path.as_str())),
        )
        .filter(|(_, p)| !p.is_empty() && safe_rel(p))
        .filter(|k| kept.contains(k))
        .filter(|(_, p)| !dir.join(p).exists())
        .map(|(_, p)| p.to_string())
        .collect()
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
        incoming: vec![],
        format: SYNC_FORMAT,
    }
    .canonical()
}

fn fold_twins(dir: &Path, m: &mut Manifest) -> bool {
    let (mut own, rest): (Vec<Truth>, Vec<Truth>) = m
        .truth
        .iter()
        .cloned()
        .partition(|t| !t.inactive && inside(dir, &t.path).is_none());
    let rest = fold_same_name(&mut own, rest);
    let mut next: Vec<Truth> = rest.into_iter().chain(own).collect();
    sort_truth(&mut next);
    let mut before = m.truth.clone();
    sort_truth(&mut before);
    if next == before {
        return false;
    }
    m.truth = next;
    true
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
    let mut own_truth: Vec<Truth> = m
        .truth
        .iter()
        .filter(|t| inside(dir, &t.path).is_none())
        .cloned()
        .collect();
    for o in own_truth.iter_mut() {
        if let Some(s) = meta
            .truth
            .iter()
            .find(|t| t.id == o.id && t.inactive && t.path.is_empty())
        {
            o.description = s.description.clone();
            o.added = s.added;
            o.label = s.label.clone();
        }
    }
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
    let incoming: Vec<Truth> = meta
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
        .collect();
    let incoming = fold_same_name(&mut own_truth, incoming);
    m.truth = incoming.into_iter().chain(own_truth).collect();
    sort_truth(&mut m.truth);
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

fn emptied(base: &FileMap, local: &FileMap) -> bool {
    let live = |f: &FileMap| {
        f.keys()
            .filter(|p| !LOCAL_ONLY.contains(&p.as_str()))
            .count()
    };
    live(base) > 0 && live(local) == 0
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
            limits: Mutex::new(HashMap::new()),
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
            incoming: st.map(|s| s.incoming.clone()).unwrap_or_default(),
            joining: st.is_some_and(|s| s.joining),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn moving(
        &self,
        dir: &Path,
        kind: TransferKind,
        item: Option<&str>,
        path: &str,
        done: usize,
        total: usize,
        bytes: u64,
    ) {
        self.sink.transfer(&Transfer {
            project: key(dir),
            kind,
            item: item.map(str::to_string),
            path: path.to_string(),
            done,
            total,
            bytes,
        });
    }

    fn publish(&self, status: SyncStatus) -> SyncStatus {
        if status.phase != SyncPhase::Syncing {
            self.moving(
                Path::new(&status.project),
                TransferKind::Idle,
                None,
                "",
                0,
                0,
                0,
            );
        }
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
            (Some(s), _) if s.paused => SyncPhase::Paused,
            (Some(s), Some(_)) if !s.conflicts.is_empty() => SyncPhase::Conflict,
            _ => SyncPhase::Idle,
        };
        self.status_of(dir, st.as_ref(), phase, String::new())
    }

    fn ensure_syncable(&self, dir: &Path) -> AppResult<()> {
        if self
            .store
            .load(dir)
            .is_ok_and(|m| LOCAL_ONLY_KINDS.contains(&m.kind()))
        {
            return Err(AppError::msg(tr!(
                "Dự án Reels chỉ lưu trên máy này, không đồng bộ hay chia sẻ lên cloud.",
                "Reels projects stay on this computer and cannot be synced or shared."
            )));
        }
        Ok(())
    }

    pub fn link(&self, dir: &Path) -> AppResult<SyncStatus> {
        self.ensure_syncable(dir)?;
        if self.store.read_sync_state(dir).is_some() {
            return Ok(self.sync(dir));
        }
        let token = self.token()?;
        let m = self.store.load(dir)?;
        let p = self.cloud.create(&token, &m.name, m.kind())?;
        let seen = self.externals(dir, &m).into_iter().map(|e| e.id).collect();
        let st = SyncState {
            cloud_id: p.id,
            role: p.role,
            outside_seen: Some(seen),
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
        let base = shared_dir(dir);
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
        self.ensure_syncable(dir)?;
        let m = self.store.load(dir)?;
        let copies: Vec<PathBuf> = Self::copies(dir, &m).into_iter().map(|c| c.3).collect();
        let own: Vec<(PathBuf, u64)> = self
            .files
            .project_files(dir)
            .into_iter()
            .filter(|(f, _)| !copies.iter().any(|c| f.starts_with(c)))
            .collect();
        let limits = self.limits(self.cloud_id(dir).ok().as_deref());
        Ok(SharePreview {
            files: own.len() as u64,
            bytes: own.iter().map(|(_, n)| n).sum(),
            limit: limits.project_bytes,
            resource_limit: limits.resource_bytes,
            external: self.externals(dir, &m),
        })
    }

    fn limits(&self, project: Option<&str>) -> Limits {
        let key = project.unwrap_or_default().to_string();
        let cached = self.limits.lock().ok().and_then(|m| m.get(&key).copied());
        if let Some((l, at)) = cached {
            if at.elapsed() < LIMITS_TTL {
                return l;
            }
        }
        let fetched = self
            .token()
            .ok()
            .and_then(|t| self.cloud.limits(&t, project).ok());
        match fetched {
            Some(l) => {
                if let Ok(mut m) = self.limits.lock() {
                    m.insert(key, (l, Instant::now()));
                }
                l
            }
            None => cached.map(|(l, _)| l).unwrap_or_default(),
        }
    }

    fn too_big(bytes: u64, limit: u64) -> AppError {
        AppError::msg(tr!(
            "Dự án chia sẻ được tối đa {} MB, phần bạn chọn là {:.1} MB. Hãy bỏ chọn bớt.",
            "Shared projects can hold at most {} MB; the selection is {:.1} MB. Untick some resources or add heavy files to .gitignore.",
            limit / 1024 / 1024,
            bytes as f64 / 1024.0 / 1024.0
        ))
    }

    fn too_many_resources(name: &str, bytes: u64, limit: u64) -> AppError {
        AppError::msg(tr!(
            "Mỗi tài nguyên bên ngoài được tối đa {} MB, \"{}\" là {:.1} MB. Hãy bỏ chọn nó.",
            "Each outside resource can be at most {} MB; \"{}\" is {:.1} MB. Untick it.",
            limit / 1024 / 1024,
            name,
            bytes as f64 / 1024.0 / 1024.0
        ))
    }

    fn copy_in(&self, dir: &Path, src: &Path, id: &str) -> AppResult<PathBuf> {
        let base = shared_dir(dir);
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "resource".into());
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
        let files = self.files.tree_files(src);
        let total = files.len();
        let mut copied = 0u64;
        for (k, (f, n)) in files.into_iter().enumerate() {
            let shown = match f.strip_prefix(src) {
                Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().to_string(),
                _ => f
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
            };
            self.moving(dir, TransferKind::Copy, Some(id), &shown, k, total, copied);
            copied += n;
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
        let picked: Vec<&ExternalItem> = preview.external.iter().filter(wanted).collect();
        if let Some(big) = picked.iter().find(|e| e.bytes > preview.resource_limit) {
            return Err(Self::too_many_resources(
                &big.name,
                big.bytes,
                preview.resource_limit,
            ));
        }
        let outside: u64 = picked.iter().map(|e| e.bytes).sum();
        let total = preview.bytes + outside;
        if total > preview.limit {
            return Err(Self::too_big(total, preview.limit));
        }
        let mut m = self.store.load(dir)?;
        let copies = Self::copies(dir, &m);
        let mut changed = false;
        for e in &preview.external {
            let keep = include.contains(&e.id);
            if !e.shared && keep && e.exists {
                let dest = self.copy_in(dir, Path::new(&e.path), &e.id)?;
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
        self.ensure_syncable(dir)?;
        if self.store.read_sync_state(dir).is_none() {
            self.token()?;
            self.select(dir, include)?;
        }
        self.link(dir)
    }

    pub fn update_shared(&self, dir: &Path, include: &[String]) -> AppResult<SyncStatus> {
        self.ensure_syncable(dir)?;
        if self.store.read_sync_state(dir).is_none() {
            return self.share(dir, include);
        }
        self.select(dir, include)?;
        if let Some(mut st) = self.store.read_sync_state(dir) {
            let m = self.store.load(dir)?;
            st.outside_seen = Some(self.externals(dir, &m).into_iter().map(|e| e.id).collect());
            self.store.write_sync_state(dir, Some(&st))?;
        }
        Ok(self.sync(dir))
    }

    pub fn fork(&self, dir: &Path) -> AppResult<PathBuf> {
        let mut m = self.store.load(dir)?;
        let parent = dir
            .parent()
            .ok_or_else(|| AppError::msg("no parent folder"))?;
        let name = tr!("{} (bản của tôi)", "{} (my copy)", m.name);
        let base = folder_name(&name);
        let mut dest = parent.join(&base);
        let mut n = 2;
        while dest.exists() {
            dest = parent.join(format!("{base} ({n})"));
            n += 1;
        }
        let data = dir.join(".officellm");
        let skip = [data.join("sync.json"), data.join("history")];
        if let Err(e) = copy_tree(dir, &dest, &skip) {
            let _ = std::fs::remove_dir_all(&dest);
            return Err(e.into());
        }
        for t in m.truth.iter_mut() {
            if !Path::new(&t.path).is_absolute() {
                continue;
            }
            if let Some(rel) = inside(dir, &t.path).filter(|r| !r.is_empty()) {
                t.path = dest.join(rel).to_string_lossy().to_string();
            }
        }
        m.id = new_id();
        m.name = name;
        m.created = now_ms();
        self.store.save(&dest, &m)?;
        Ok(dest)
    }

    pub fn unlink(&self, dir: &Path) -> AppResult<SyncStatus> {
        self.store.write_sync_state(dir, None)?;
        if let Some(tx) = self.watchers.lock().unwrap().remove(dir) {
            let _ = tx.send(false);
        }
        self.last.lock().unwrap().remove(dir);
        Ok(self.publish(self.status_of(dir, None, SyncPhase::Off, String::new())))
    }

    pub fn pause(&self, dir: &Path, on: bool) -> AppResult<SyncStatus> {
        let Some(mut st) = self.store.read_sync_state(dir) else {
            return Ok(self.status_of(dir, None, SyncPhase::Off, String::new()));
        };
        st.paused = on;
        self.store.write_sync_state(dir, Some(&st))?;
        self.last.lock().unwrap().remove(dir);
        if on {
            if let Some(tx) = self.watchers.lock().unwrap().remove(dir) {
                let _ = tx.send(false);
            }
            return Ok(self.publish(self.status_of(
                dir,
                Some(&st),
                SyncPhase::Paused,
                String::new(),
            )));
        }
        self.watch(dir);
        Ok(self.sync(dir))
    }

    pub fn watch(&self, dir: &Path) {
        if self.store.read_sync_state(dir).is_none_or(|s| s.paused)
            || self.ensure_syncable(dir).is_err()
        {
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
            let mut sent: Option<Focus> = None;
            let mut pinged = std::time::Instant::now();
            let removed = loop {
                if !self.watching(dir) {
                    break false;
                }
                let want = self
                    .focus
                    .lock()
                    .unwrap()
                    .get(dir)
                    .cloned()
                    .unwrap_or((None, 0, 0));
                if sent.as_ref() != Some(&want) {
                    let msg =
                        serde_json::json!({ "type": "focus", "file": want.0, "line": want.1, "page": want.2 })
                            .to_string();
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

    pub fn focus(&self, dir: &Path, file: Option<String>, line: u64, page: u64) {
        self.focus
            .lock()
            .unwrap()
            .insert(dir.to_path_buf(), (file, line, page));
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
        let Some(cur) = st.as_ref() else {
            return self.status_of(dir, None, SyncPhase::Off, String::new());
        };
        if cur.paused {
            return self.publish(self.status_of(
                dir,
                st.as_ref(),
                SyncPhase::Paused,
                String::new(),
            ));
        }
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
        if result.is_ok() {
            self.push_share(dir, &token, false);
        }
        match &result {
            Err(Fail::Cloud(CloudFail::Offline(e))) => {
                crate::diagnostics::record("sync.offline", e, &dir.to_string_lossy())
            }
            Err(Fail::Cloud(e)) if !matches!(e, CloudFail::Unauthorized | CloudFail::Conflict) => {
                crate::diagnostics::record("sync", &format!("{e:?}"), &dir.to_string_lossy())
            }
            Err(Fail::App(e)) => {
                crate::diagnostics::record("sync", &e.to_string(), &dir.to_string_lossy())
            }
            _ => {}
        }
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
            Err(Fail::ReadOnly) => {
                self.status_of(dir, st.as_ref(), SyncPhase::ReadOnly, read_only_note())
            }
        };
        self.publish(status)
    }

    fn ensure_blob(&self, token: &str, dir: &Path, id: &str, hash: &str) -> Result<Vec<u8>, Fail> {
        self.fetch_blob(token, dir, id, hash, "")
    }

    fn fetch_blob(
        &self,
        token: &str,
        dir: &Path,
        id: &str,
        hash: &str,
        name: &str,
    ) -> Result<Vec<u8>, Fail> {
        if let Ok(b) = self.files.read_blob(dir, hash) {
            if sha(&b) == hash {
                return Ok(b);
            }
        }
        let mut seen = vec![];
        for _ in 0..BLOB_TRIES {
            let bytes = self.cloud.download(token, id, hash)?;
            let got = sha(&bytes);
            if got == hash {
                self.files.put_blob(dir, &bytes)?;
                return Ok(bytes);
            }
            seen.push(format!("{} B sha256 {}", bytes.len(), &got[..12]));
        }
        let detail = format!(
            "project {id}, file \"{name}\", expected sha256 {hash}, received {}",
            seen.join("; ")
        );
        crate::diagnostics::record("sync.download", "hash mismatch", &detail);
        let shown = if name.is_empty() {
            &hash[..12.min(hash.len())]
        } else {
            name
        };
        Err(Fail::App(AppError::msg(tr!(
            "Tệp tải về bị lỗi ({}). Hãy thử lại.",
            "A file downloaded from the cloud was corrupted ({}). Please try again.",
            shown
        ))))
    }

    fn fetch_blobs(
        &self,
        token: &str,
        dir: &Path,
        id: &str,
        wanted: &[(String, String)],
        tick: impl Fn(&str, usize, usize, u64) + Sync,
    ) -> Result<u64, Fail> {
        let mut seen = HashSet::new();
        let todo: Vec<&(String, String)> = wanted
            .iter()
            .filter(|(_, h)| seen.insert(h.as_str()))
            .filter(|(_, h)| !self.files.has_blob(dir, h))
            .collect();
        let total = todo.len();
        if total == 0 {
            return Ok(0);
        }
        tick("", 0, total, 0);
        let done = Mutex::new((0usize, 0u64));
        lanes(&todo, |(path, hash)| {
            let n = self.fetch_blob(token, dir, id, hash, path)?.len() as u64;
            let mut d = done.lock().unwrap();
            d.0 += 1;
            d.1 += n;
            tick(path, d.0, total, d.1);
            Ok(())
        })?;
        let bytes = done.into_inner().unwrap_or_else(|e| e.into_inner()).1;
        Ok(bytes)
    }

    fn send_blobs(
        &self,
        token: &str,
        dir: &Path,
        id: &str,
        missing: &[String],
        names: &HashMap<&String, &String>,
    ) -> Result<(), Fail> {
        let total = missing.len();
        if total == 0 {
            return Ok(());
        }
        let name_of = |h: &String| names.get(h).map(|s| s.as_str()).unwrap_or_default();
        self.moving(
            dir,
            TransferKind::Upload,
            None,
            name_of(&missing[0]),
            0,
            total,
            0,
        );
        let done = Mutex::new((0usize, 0u64));
        lanes(missing, |h| {
            let bytes = self.files.read_blob(dir, h)?;
            self.cloud.upload(token, id, h, &bytes)?;
            let mut d = done.lock().unwrap();
            d.0 += 1;
            d.1 += bytes.len() as u64;
            self.moving(dir, TransferKind::Upload, None, name_of(h), d.0, total, d.1);
            Ok(())
        })
    }

    fn push(
        &self,
        token: &str,
        dir: &Path,
        st: &mut SyncState,
        files: &FileMap,
        meta: &SyncMeta,
    ) -> Result<CloudVersion, Fail> {
        let hashes: Vec<String> = files
            .values()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let names: HashMap<&String, &String> = files.iter().map(|(p, h)| (h, p)).collect();
        let missing = self.cloud.missing(token, &st.cloud_id, &hashes)?;
        let gone: HashSet<&String> = missing.iter().collect();
        let pending: Vec<(String, u64)> = files
            .iter()
            .filter(|(_, h)| gone.contains(h))
            .map(|(p, _)| {
                let n = std::fs::metadata(dir.join(p)).map(|m| m.len()).unwrap_or(0);
                (p.clone(), n)
            })
            .collect();
        let heavy = pending.len() > ANNOUNCE_FILES
            || pending.iter().map(|(_, n)| n).sum::<u64>() > ANNOUNCE_BYTES;
        if heavy {
            let early: FileMap = files
                .iter()
                .filter_map(|(p, h)| {
                    if gone.contains(h) {
                        st.base_files.get(p).map(|old| (p.clone(), old.clone()))
                    } else {
                        Some((p.clone(), h.clone()))
                    }
                })
                .collect();
            let mut told = meta.clone();
            told.incoming = summarize_incoming(&pending);
            let v =
                self.cloud
                    .commit(token, &st.cloud_id, st.base.as_deref(), "", &told, &early)?;
            st.base = Some(v.id);
            st.base_files = early;
            st.base_meta = Some(meta.clone());
            st.last_sync = now_ms();
            self.store.write_sync_state(dir, Some(st))?;
        }
        self.send_blobs(token, dir, &st.cloud_id, &missing, &names)?;
        Ok(self
            .cloud
            .commit(token, &st.cloud_id, st.base.as_deref(), "", meta, files)?)
    }

    fn list_copies(&self, dir: &Path, main: &str, copies: &[(String, String)]) -> Result<(), Fail> {
        if !main.ends_with(".json") {
            return Ok(());
        }
        let Some(bytes) = self.files.read_file(dir, main) else {
            return Ok(());
        };
        let Ok(mut deck) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Ok(());
        };
        let Some(slides) = deck.get_mut("slides").and_then(|s| s.as_array_mut()) else {
            return Ok(());
        };
        let mut changed = false;
        for (from, copy) in copies {
            if let Some(i) = slides.iter().position(|s| s.as_str() == Some(from)) {
                slides.insert(i + 1, serde_json::Value::String(copy.clone()));
                changed = true;
            }
        }
        if changed {
            let mut text = serde_json::to_string_pretty(&deck).map_err(AppError::from)?;
            text.push('\n');
            self.files.write_file(dir, main, text.as_bytes())?;
        }
        Ok(())
    }

    fn include_new(&self, dir: &Path, st: &mut SyncState) -> Option<String> {
        let preview = self.preview(dir).ok()?;
        let all: Vec<String> = preview.external.iter().map(|e| e.id.clone()).collect();
        let seen = st.outside_seen.replace(all)?;
        if !st.role.can_write() {
            return None;
        }
        let known: HashSet<&str> = st
            .base_meta
            .iter()
            .flat_map(|m| {
                m.truth
                    .iter()
                    .map(|t| t.id.as_str())
                    .chain(m.resources.iter().map(|r| r.id.as_str()))
            })
            .collect();
        let fresh: Vec<&str> = preview
            .external
            .iter()
            .filter(|e| !e.shared && e.exists && !seen.contains(&e.id))
            .filter(|e| !known.contains(e.id.as_str()))
            .map(|e| e.id.as_str())
            .collect();
        if fresh.is_empty() {
            return None;
        }
        let keep: Vec<String> = preview
            .external
            .iter()
            .filter(|e| e.shared || fresh.contains(&e.id.as_str()))
            .map(|e| e.id.clone())
            .collect();
        self.select(dir, &keep).err().map(|e| {
            tr!(
                "Tài liệu mới chưa được chia sẻ tự động: {}",
                "New knowledge was not shared automatically: {}",
                e
            )
        })
    }

    fn run(&self, dir: &Path, token: &str) -> Result<String, Fail> {
        let mut notes: Vec<String> = vec![];
        for _ in 0..ATTEMPTS {
            let Some(mut st) = self.store.read_sync_state(dir) else {
                return Ok(String::new());
            };
            let (project, head) = self.cloud.head(token, &st.cloud_id)?;
            st.role = project.role;
            if st.joining {
                return self.join_pull(dir, token, st, head);
            }
            if let Some(note) = self.include_new(dir, &mut st) {
                notes.push(note);
            }
            st.conflicts.retain(|p| {
                self.files
                    .read_file(dir, p)
                    .is_some_and(|b| as_text(&b).is_some_and(has_markers))
            });
            let mut manifest = self.store.load(dir)?;
            if fold_twins(dir, &mut manifest) {
                self.store.save(dir, &manifest)?;
            }
            let local_meta = meta_of(dir, &manifest);
            let local = self.files.capture(dir, None)?.files;
            let remote_id = head.as_ref().map(|v| v.id.clone());
            let lost = if emptied(&st.base_files, &local) {
                vec![]
            } else {
                lost_sources(dir, st.base_meta.as_ref(), &local_meta)
            };
            if !lost.is_empty() {
                st.base_files.retain(|p, _| {
                    !lost
                        .iter()
                        .any(|l| p == l || p.starts_with(&format!("{l}/")))
                });
            }

            if remote_id == st.base && lost.is_empty() {
                let same_meta = st
                    .base_meta
                    .as_ref()
                    .is_some_and(|b| b.same_as(&local_meta));
                let dirty = local != st.base_files || !same_meta;
                let bytes: u64 = self.files.project_files(dir).iter().map(|(_, n)| n).sum();
                let limit = if dirty && st.role.can_write() {
                    self.limits(Some(&st.cloud_id)).project_bytes
                } else {
                    u64::MAX
                };
                if bytes > limit {
                    return Err(Fail::App(Self::too_big(bytes, limit)));
                }
                if dirty && st.role.can_write() && emptied(&st.base_files, &local) {
                    return Err(Fail::App(AppError::msg(tr!(
                        "Thư mục dự án trên máy này đang trống nên OfficeLLM không đồng bộ, để không xoá dữ liệu của cả nhóm. Hãy kiểm tra lại thư mục, hoặc mở lại dự án từ mục Được chia sẻ.",
                        "This project folder is empty on this machine, so OfficeLLM will not sync it and wipe the team's work. Check the folder, or open the project again from Shared."
                    ))));
                }
                if !dirty || !st.role.can_write() || !st.conflicts.is_empty() {
                    st.last_sync = now_ms();
                    self.store.write_sync_state(dir, Some(&st))?;
                    if dirty && !st.role.can_write() {
                        return Err(Fail::ReadOnly);
                    }
                    return Ok(notes.join(" "));
                }
                match self.push(token, dir, &mut st, &local, &local_meta) {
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

            let mut remote = head.unwrap_or(CloudVersion {
                id: String::new(),
                parent: None,
                author: None,
                message: String::new(),
                meta: st.base_meta.clone().unwrap_or_default(),
                files: FileMap::new(),
                file_count: 0,
                created_at: 0,
            });
            let incoming = std::mem::take(&mut remote.meta.incoming);
            shield_from_legacy(&mut remote, &st.base_files);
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
                .filter(|p| !LOCAL_ONLY.contains(&p.as_str()))
                .collect();
            let conflicts: Vec<String> = st.conflicts.clone();
            let plan_of = |path: &String| {
                plan_path(
                    st.base_files.get(path),
                    local.get(path),
                    remote.files.get(path),
                )
            };
            let wanted: Vec<(String, String)> = paths
                .iter()
                .filter_map(|path| match plan_of(path) {
                    PathPlan::Take(h) => Some(((*path).clone(), h)),
                    PathPlan::Merge => remote
                        .files
                        .get(*path)
                        .map(|h| ((*path).clone(), h.clone())),
                    _ => None,
                })
                .collect();
            self.fetch_blobs(
                token,
                dir,
                &st.cloud_id,
                &wanted,
                |p, done, total, bytes| {
                    self.moving(dir, TransferKind::Download, None, p, done, total, bytes)
                },
            )?;
            let doomed = paths
                .iter()
                .filter(|p| matches!(plan_of(p), PathPlan::Delete))
                .count();
            let mut gone = 0;
            let mut copies: Vec<(String, String)> = vec![];
            let gate = crate::shared::file_gate(dir);
            for path in paths {
                let (b, r) = (st.base_files.get(path), remote.files.get(path));
                if let Some(h) = r.filter(|h| Some(*h) != b) {
                    self.ensure_blob(token, dir, &st.cloud_id, h)?;
                }
                let _held = gate.lock().unwrap_or_else(|e| e.into_inner());
                let mine = self.files.read_file(dir, path);
                let now = mine.as_deref().map(sha);
                match plan_path(b, now.as_ref(), r) {
                    PathPlan::Keep => {}
                    PathPlan::Delete => {
                        self.files.remove_file(dir, path)?;
                        gone += 1;
                        self.moving(dir, TransferKind::Remove, None, path, gone, doomed, 0);
                    }
                    PathPlan::Take(h) => {
                        let bytes = self.ensure_blob(token, dir, &st.cloud_id, &h)?;
                        self.files.write_file(dir, path, &bytes)?;
                    }
                    PathPlan::Merge => {
                        let theirs = self.ensure_blob(token, dir, &st.cloud_id, r.unwrap())?;
                        let mine = mine.unwrap_or_default();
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
                            let (merged, overlapped) = merge_file(path, bt, mt, tt, overlap);
                            self.files.write_file(dir, path, merged.as_bytes())?;
                            overlapped
                        } else {
                            if !mine_wins {
                                self.files.write_file(dir, path, &theirs)?;
                            }
                            true
                        };
                        if overlapped && mine_wins && path.ends_with(".json") {
                            notes.push(tr!(
                                "{}: có thiết lập hai người cùng đổi, OfficeLLM giữ giá trị của bạn.",
                                "{}: a setting both of you changed keeps your value.",
                                path
                            ));
                        } else if overlapped && mine_wins {
                            let who = remote
                                .author
                                .as_ref()
                                .map(|a| a.name.clone())
                                .filter(|n| !n.trim().is_empty())
                                .unwrap_or_else(|| tr!("bản trên cloud", "cloud copy"));
                            let copy = copy_name(path, &who, &|p| {
                                remote.files.contains_key(p)
                                    || local.contains_key(p)
                                    || self.files.read_file(dir, p).is_some()
                            });
                            self.files.write_file(dir, &copy, &theirs)?;
                            notes.push(tr!(
                                "{}: có chỗ hai người cùng sửa. OfficeLLM giữ bản của bạn và lưu bản của người kia thành \"{}\" để không ai mất nội dung.",
                                "{}: both of you edited the same place. Your version was kept and the other one was saved as \"{}\", so nothing is lost.",
                                path,
                                copy
                            ));
                            copies.push((path.clone(), copy));
                        }
                    }
                }
            }
            if !copies.is_empty() {
                let _held = gate.lock().unwrap_or_else(|e| e.into_inner());
                self.list_copies(dir, &manifest.main, &copies)?;
            }
            let merged_meta = merge_meta(st.base_meta.as_ref(), &local_meta, &remote.meta);
            if !merged_meta.same_as(&local_meta) {
                let mut m = self.store.load(dir)?;
                apply_meta(dir, &mut m, &merged_meta);
                self.store.save(dir, &m)?;
            }
            st.base = remote_id;
            st.base_files = remote.files;
            st.base_meta = Some(remote.meta);
            st.conflicts = conflicts;
            st.incoming = incoming;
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

    fn join_pull(
        &self,
        dir: &Path,
        token: &str,
        mut st: SyncState,
        head: Option<CloudVersion>,
    ) -> Result<String, Fail> {
        let Some(mut remote) = head else {
            st.joining = false;
            st.last_sync = now_ms();
            self.store.write_sync_state(dir, Some(&st))?;
            return Ok(String::new());
        };
        let incoming = std::mem::take(&mut remote.meta.incoming);
        let mut m = self.store.load(dir)?;
        apply_meta(dir, &mut m, &remote.meta);
        self.store.save(dir, &m)?;
        let local = self.files.capture(dir, None)?.files;
        let wanted: Vec<(String, String)> = remote
            .files
            .iter()
            .filter(|(p, _)| !LOCAL_ONLY.contains(&p.as_str()))
            .filter(|(p, h)| local.get(*p) != Some(*h))
            .map(|(p, h)| (p.clone(), h.clone()))
            .collect();
        self.fetch_blobs(
            token,
            dir,
            &st.cloud_id,
            &wanted,
            |p, done, total, bytes| {
                self.moving(dir, TransferKind::Download, None, p, done, total, bytes)
            },
        )?;
        for (path, hash) in &wanted {
            let bytes = self.ensure_blob(token, dir, &st.cloud_id, hash)?;
            self.files.write_file(dir, path, &bytes)?;
        }
        st.base = Some(remote.id);
        st.base_files = remote.files;
        st.base_meta = Some(meta_of(dir, &m));
        st.joining = !incoming.is_empty();
        st.incoming = incoming;
        st.last_sync = now_ms();
        self.store.write_sync_state(dir, Some(&st))?;
        Ok(String::new())
    }

    pub fn joining(&self, dir: &Path) -> bool {
        self.store.read_sync_state(dir).is_some_and(|s| s.joining)
    }

    pub fn ensure_ready(&self, dir: &Path) -> AppResult<()> {
        if self.joining(dir) {
            return Err(tr!(
                "Dự án đang được tải về máy này. Bạn chỉ xem được cho tới khi tải xong.",
                "This project is still downloading to this machine. It is view-only until the download finishes."
            )
            .into());
        }
        Ok(())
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

    fn report(
        &self,
        key: &str,
        stage: FetchStage,
        name: &str,
        done: usize,
        total: usize,
        bytes: u64,
    ) {
        self.sink.fetch(&FetchProgress {
            key: key.to_string(),
            stage,
            name: name.to_string(),
            done,
            total,
            bytes,
        });
    }

    #[cfg(test)]
    pub fn clone_project(&self, id: &str, parent: &Path, key: &str) -> AppResult<PathBuf> {
        let dir = self.begin_clone(id, parent, key)?;
        let status = self.sync(&dir);
        if matches!(status.phase, SyncPhase::Error | SyncPhase::Offline) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(AppError::msg(status.message));
        }
        self.watch(&dir);
        Ok(dir)
    }

    pub fn begin_clone(&self, id: &str, parent: &Path, key: &str) -> AppResult<PathBuf> {
        self.report(key, FetchStage::Project, "", 0, 0, 0);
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
        self.report(key, FetchStage::Prepare, &name, 0, 0, 0);
        let made = (|| -> AppResult<()> {
            let mut m = Manifest::new(
                name.clone(),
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
                cloud_id: project.id.clone(),
                role: project.role,
                outside_seen: Some(vec![]),
                joining: true,
                ..Default::default()
            };
            self.store.write_sync_state(&dir, Some(&st))?;
            Ok(())
        })();
        if let Err(e) = made {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        self.report(key, FetchStage::Done, "", 0, 0, 0);
        Ok(dir)
    }

    pub fn join_in_background(&self, dir: PathBuf) {
        let Some(me) = self.me.lock().unwrap().upgrade() else {
            return;
        };
        std::thread::spawn(move || {
            me.sync(&dir);
            me.watch(&dir);
        });
    }

    pub fn begin_accept(&self, invite: &str, parent: &Path, key: &str) -> AppResult<PathBuf> {
        self.report(key, FetchStage::Invite, "", 0, 0, 0);
        let token = self.token()?;
        let p = self.cloud.accept(&token, invite.trim())?;
        self.begin_clone(&p.id, parent, key)
    }

    #[cfg(test)]
    pub fn accept(&self, invite: &str, parent: &Path, key: &str) -> AppResult<PathBuf> {
        self.report(key, FetchStage::Invite, "", 0, 0, 0);
        let token = self.token()?;
        let p = self.cloud.accept(&token, invite.trim())?;
        self.clone_project(&p.id, parent, key)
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

    pub fn events(&self, dir: &Path, q: &EventQuery) -> AppResult<EventPage> {
        Ok(self.cloud.events(&self.token()?, &self.cloud_id(dir)?, q)?)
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

    fn share_build(&self, dir: &Path) -> Option<(&'static str, PathBuf)> {
        let m = self.store.load(dir).ok()?;
        match m.kind() {
            "slides" => Some(("html", dir.join("build").join("deck.html"))),
            "docs" => {
                let stem = Path::new(m.main_file())
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "main".into());
                Some(("pdf", dir.join("build").join(format!("{stem}.pdf"))))
            }
            _ => None,
        }
    }

    fn push_share(&self, dir: &Path, token: &str, force: bool) -> bool {
        let Some(mut st) = self.store.read_sync_state(dir) else {
            return false;
        };
        if !st.role.can_write() || st.joining {
            return false;
        }
        let Some((kind, file)) = self.share_build(dir) else {
            return false;
        };
        let Ok(bytes) = std::fs::read(&file) else {
            return false;
        };
        let hash = sha(&bytes);
        if !force && st.share_hash.as_deref() == Some(hash.as_str()) {
            return false;
        }
        match self
            .cloud
            .upload_share_build(token, &st.cloud_id, kind, &bytes)
        {
            Ok(()) | Err(CloudFail::NotFound) => {}
            Err(e) => {
                crate::diagnostics::record("share", &format!("{e:?}"), &dir.to_string_lossy());
                return false;
            }
        }
        st.share_hash = Some(hash);
        self.store.write_sync_state(dir, Some(&st)).is_ok()
    }

    pub fn link_share(&self, dir: &Path) -> AppResult<serde_json::Value> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.share(&token, &id)?)
    }

    pub fn set_link_share(&self, dir: &Path, on: bool) -> AppResult<serde_json::Value> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        let reply = self.cloud.set_share(&token, &id, on)?;
        if !on {
            return Ok(reply);
        }
        let lock = self
            .locks
            .lock()
            .unwrap()
            .entry(dir.to_path_buf())
            .or_default()
            .clone();
        let pushed = {
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            self.push_share(dir, &token, true)
        };
        if pushed {
            return Ok(self.cloud.share(&token, &id)?);
        }
        Ok(reply)
    }

    pub fn share_access(&self, share: &str) -> AppResult<serde_json::Value> {
        Ok(self.cloud.shared_access(&self.token()?, share.trim())?)
    }

    pub fn share_file(&self, share: &str) -> AppResult<Vec<u8>> {
        Ok(self.cloud.shared_file(share.trim())?)
    }

    pub fn invites(&self, dir: &Path) -> AppResult<Vec<InviteInfo>> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.invites(&token, &id)?)
    }

    pub fn invitee(&self, dir: &Path, email: &str) -> AppResult<serde_json::Value> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.invitee(&token, &id, email.trim())?)
    }

    pub fn invite_email(
        &self,
        dir: &Path,
        email: &str,
        role: Role,
    ) -> AppResult<serde_json::Value> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.invite_email(&token, &id, email.trim(), role)?)
    }

    pub fn invite_preview(&self, invite: &str) -> AppResult<serde_json::Value> {
        Ok(self.cloud.invite_preview(&self.token()?, invite.trim())?)
    }

    pub fn revoke_invite(&self, dir: &Path, invite: &str) -> AppResult<Vec<InviteInfo>> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        self.cloud.revoke_invite(&token, &id, invite)?;
        Ok(self.cloud.invites(&token, &id)?)
    }

    /// Marks a shared project as read; the home list uses it for the "new" dot.
    pub fn seen(&self, id: &str) -> AppResult<()> {
        Ok(self.cloud.seen(&self.token()?, id)?)
    }

    pub fn comments(&self, dir: &Path, path: Option<&str>) -> AppResult<Vec<Comment>> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.comments(&token, &id, path)?)
    }

    pub fn add_comment(
        &self,
        dir: &Path,
        path: &str,
        line: u64,
        quote: &str,
        body: &str,
    ) -> AppResult<Comment> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self
            .cloud
            .add_comment(&token, &id, path, line, quote, body)?)
    }

    pub fn edit_comment(
        &self,
        dir: &Path,
        cid: &str,
        body: Option<&str>,
        resolved: Option<bool>,
    ) -> AppResult<Comment> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.edit_comment(&token, &id, cid, body, resolved)?)
    }

    pub fn delete_comment(&self, dir: &Path, cid: &str) -> AppResult<()> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.delete_comment(&token, &id, cid)?)
    }

    pub fn reply_comment(&self, dir: &Path, parent: &str, body: &str) -> AppResult<Comment> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.reply_comment(&token, &id, parent, body)?)
    }

    pub fn react_comment(&self, dir: &Path, cid: &str, emoji: &str) -> AppResult<Comment> {
        let (token, id) = (self.token()?, self.cloud_id(dir)?);
        Ok(self.cloud.react_comment(&token, &id, cid, emoji)?)
    }

    pub fn notifications(&self) -> AppResult<serde_json::Value> {
        Ok(self.cloud.notifications(&self.token()?)?)
    }

    pub fn read_notifications(&self, ids: Option<&[String]>) -> AppResult<()> {
        Ok(self.cloud.read_notifications(&self.token()?, ids)?)
    }

    pub fn notify_prefs(&self, email: Option<bool>) -> AppResult<serde_json::Value> {
        Ok(self.cloud.notify_prefs(&self.token()?, email)?)
    }
}

#[cfg(test)]
mod shared_dir_tests {
    use super::*;

    #[test]
    fn old_projects_keep_their_vietnamese_folder() {
        let dir = std::env::temp_dir().join(format!("shared-{}", crate::shared::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(shared_dir(&dir), dir.join("sources"));
        std::fs::create_dir_all(dir.join("tri-thuc")).unwrap();
        assert_eq!(shared_dir(&dir), dir.join("tri-thuc"));
        std::fs::create_dir_all(dir.join("sources")).unwrap();
        assert_eq!(shared_dir(&dir), dir.join("sources"));
        assert_eq!(
            crate::domain::sync::incoming_group("tri-thuc/Kho/a.pdf"),
            "tri-thuc/Kho"
        );
        assert_eq!(
            crate::domain::sync::incoming_group("sources/Kho/a.pdf"),
            "sources/Kho"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
