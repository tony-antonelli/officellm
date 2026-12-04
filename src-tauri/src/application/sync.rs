use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::history::{Checkpoint, HistoryService};
use crate::domain::history::{as_text, FileMap, Origin};
use crate::domain::project::{Manifest, Resource, Truth};
use crate::domain::sync::{
    forked_name, has_markers, merge_meta, merge_text, plan_path, CloudProject, CloudVersion,
    ExternalItem, ExternalSource, Invite, Members, PathPlan, Role, SharePreview, SyncMeta,
    SyncPhase, SyncState, SyncStatus, SHARED_DIR, SHARE_LIMIT,
};
use crate::error::{AppError, AppResult};
use crate::ports::{CloudFail, EventSink, HistoryStore, ProjectCloud, ProjectStore};
use crate::shared::{new_id, now_ms};

const POLL: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_millis(1500);
const ATTEMPTS: usize = 4;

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
    running: Mutex<HashSet<PathBuf>>,
    watchers: Mutex<HashMap<PathBuf, Sender<()>>>,
    last: Mutex<HashMap<PathBuf, SyncStatus>>,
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
            .filter_map(|t| {
                let path = inside(dir, &t.path)?;
                Some(Truth { path, ..t.clone() })
            })
            .collect(),
        resources: m
            .resources
            .iter()
            .filter_map(|r| {
                let path = inside(dir, &r.path)?;
                Some(Resource { path, ..r.clone() })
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
    m.truth = meta
        .truth
        .iter()
        .filter_map(|t| {
            let path = local_path(dir, &t.path)?;
            Some(Truth { path, ..t.clone() })
        })
        .chain(own_truth)
        .collect();
    m.resources = meta
        .resources
        .iter()
        .filter(|r| safe_rel(&r.path) || r.path.is_empty())
        .cloned()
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
            running: Mutex::new(HashSet::new()),
            watchers: Mutex::new(HashMap::new()),
            last: Mutex::new(HashMap::new()),
        });
        *me.me.lock().unwrap() = Arc::downgrade(&me);
        me
    }

    fn token(&self) -> AppResult<String> {
        (self.token)().ok_or_else(|| {
            AppError::msg(tr!(
                "Hãy đăng nhập để đồng bộ dự án lên cloud.",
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

    fn externals(&self, dir: &Path, m: &Manifest) -> Vec<ExternalItem> {
        let item = |id: &str, source: ExternalSource, path: &str, kind| {
            let p = Path::new(path);
            let files = self.files.tree_files(p);
            ExternalItem {
                id: id.to_string(),
                source,
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.to_string()),
                path: path.to_string(),
                kind,
                exists: p.exists(),
                files: files.len() as u64,
                bytes: files.iter().map(|(_, n)| n).sum(),
            }
        };
        let truth = m
            .truth
            .iter()
            .filter(|t| inside(dir, &t.path).is_none())
            .map(|t| item(&t.id, ExternalSource::Truth, &t.path, t.kind));
        let res = m
            .resources
            .iter()
            .filter(|r| inside(dir, &r.path).is_none())
            .map(|r| {
                item(
                    &r.id,
                    ExternalSource::Resource,
                    &r.path,
                    self.store.entry_kind(Path::new(&r.path)),
                )
            });
        truth.chain(res).collect()
    }

    pub fn preview(&self, dir: &Path) -> AppResult<SharePreview> {
        let m = self.store.load(dir)?;
        let own = self.files.project_files(dir);
        Ok(SharePreview {
            files: own.len() as u64,
            bytes: own.iter().map(|(_, n)| n).sum(),
            limit: SHARE_LIMIT,
            external: self.externals(dir, &m),
        })
    }

    fn too_big(bytes: u64) -> AppError {
        AppError::msg(tr!(
            "Dự án chia sẻ tối đa {} MB, phần đã chọn là {:.1} MB. Bỏ bớt tài nguyên hoặc thêm tệp nặng vào .gitignore.",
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

    pub fn share(&self, dir: &Path, include: &[String]) -> AppResult<SyncStatus> {
        if self.store.read_sync_state(dir).is_none() {
            self.token()?;
            let preview = self.preview(dir)?;
            let picked: Vec<&ExternalItem> = preview
                .external
                .iter()
                .filter(|e| e.exists && include.contains(&e.id))
                .collect();
            let total = preview.bytes + picked.iter().map(|e| e.bytes).sum::<u64>();
            if total > SHARE_LIMIT {
                return Err(Self::too_big(total));
            }
            if !picked.is_empty() {
                let mut m = self.store.load(dir)?;
                for e in picked {
                    let dest = self.copy_in(dir, Path::new(&e.path))?;
                    let dest = dest.to_string_lossy().to_string();
                    match e.source {
                        ExternalSource::Truth => {
                            if let Some(t) = m.truth.iter_mut().find(|t| t.id == e.id) {
                                t.path = dest;
                            }
                        }
                        ExternalSource::Resource => {
                            if let Some(r) = m.resources.iter_mut().find(|r| r.id == e.id) {
                                r.path = inside(dir, &dest).unwrap_or(dest);
                            }
                        }
                    }
                }
                self.store.save(dir, &m)?;
            }
        }
        self.link(dir)
    }

    pub fn unlink(&self, dir: &Path) -> AppResult<SyncStatus> {
        self.store.write_sync_state(dir, None)?;
        if let Some(tx) = self.watchers.lock().unwrap().remove(dir) {
            let _ = tx.send(());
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
        let (tx, rx) = channel::<()>();
        w.insert(dir.to_path_buf(), tx);
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            loop {
                match rx.recv_timeout(POLL) {
                    Ok(()) => while rx.recv_timeout(SETTLE).is_ok() {},
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if me.store.read_sync_state(&dir).is_none() {
                    break;
                }
                me.sync(&dir);
            }
            me.watchers.lock().unwrap().remove(&dir);
        });
    }

    pub fn poke(&self, dir: &Path) {
        if let Some(tx) = self.watchers.lock().unwrap().get(dir) {
            let _ = tx.send(());
            return;
        }
        self.watch(dir);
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
        if !self.running.lock().unwrap().insert(dir.to_path_buf()) {
            return self.status(dir);
        }
        self.publish(self.status_of(dir, st.as_ref(), SyncPhase::Syncing, String::new()));
        let result = self.run(dir, &token);
        self.running.lock().unwrap().remove(dir);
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
                "Tệp tải về từ cloud bị hỏng. Hãy thử lại.",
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
                            "Bạn chỉ có quyền xem: thay đổi trên máy này không được đưa lên cloud.",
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
                created_at: 0,
            });
            if local != remote.files {
                let _ = self.history.checkpoint(
                    dir,
                    Checkpoint {
                        origin: Origin::BeforeSync,
                        label: &tr!("Trước khi nhận thay đổi từ cloud", "Before cloud changes"),
                        conv: None,
                    },
                );
            }
            let paths: BTreeSet<&String> = st
                .base_files
                .keys()
                .chain(local.keys())
                .chain(remote.files.keys())
                .collect();
            let mut conflicts: Vec<String> = st.conflicts.clone();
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
                        if let (Some(bt), Some(mt), Some(tt)) = texts {
                            let (merged, conflict) = merge_text(bt, mt, tt);
                            self.files.write_file(dir, path, merged.as_bytes())?;
                            if conflict && !conflicts.contains(path) {
                                conflicts.push(path.clone());
                            }
                        } else {
                            let fork = forked_name(path);
                            self.files.write_file(dir, &fork, &theirs)?;
                            notes.push(tr!(
                                "{} bị sửa ở cả hai nơi; bản trên cloud được lưu thành {}.",
                                "{} changed in both places; the cloud copy was saved as {}.",
                                path,
                                fork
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
                let label = tr!("Thay đổi từ cloud · {}", "Cloud changes · {}", a.name);
                let _ = self.history.checkpoint(
                    dir,
                    Checkpoint {
                        origin: Origin::Sync,
                        label: &label,
                        conv: None,
                    },
                );
            }
        }
        Err(Fail::Cloud(CloudFail::Conflict))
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
                    "Dự án này chưa đồng bộ lên cloud.",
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
