use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::oflm::{skipped, Package, EXTENSION};
use crate::error::{AppError, AppResult};
use crate::shared::{new_id, now_ms, safe_name};

const QUIET: Duration = Duration::from_millis(1500);
const TICK: Duration = Duration::from_millis(500);
const HEARTBEAT_MS: u64 = 30_000;
const STALE_MS: u64 = 120_000;
pub const MARKER: &str = ".officellm/package.json";
const PROJECT_META: &str = "project";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageEvent {
    pub work: String,
    pub source: String,
    pub state: String,
    pub at: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum Opened {
    Ready { path: String, source: String },
    Locked { source: String, holder: String },
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Stat {
    size: u64,
    mtime: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    source: String,
    work: String,
    published: Option<Stat>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Lock {
    owner: String,
    user: String,
    at: u64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Marker {
    pub source: String,
}

struct Open {
    key: PathBuf,
    work: PathBuf,
    source: Mutex<PathBuf>,
    live: Package,
    published: Mutex<Option<Stat>>,
    dirty: Arc<AtomicBool>,
    touched: Arc<Mutex<Instant>>,
    beat: Mutex<u64>,
    _watcher: Mutex<Option<RecommendedWatcher>>,
}

type Emit = Arc<dyn Fn(PackageEvent) + Send + Sync>;

pub struct PackageHub {
    root: PathBuf,
    owner: String,
    open: Mutex<HashMap<PathBuf, Arc<Open>>>,
    emit: Emit,
    pending: Mutex<Vec<PathBuf>>,
    running: AtomicBool,
}

fn stat(path: &Path) -> Option<Stat> {
    let m = fs::metadata(path).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as i64;
    Some(Stat {
        size: m.len(),
        mtime,
    })
}

fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let full = fs::canonicalize(path)?;
    #[cfg(windows)]
    if let Some(plain) = full
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|s| !s.starts_with("UNC\\"))
    {
        return Ok(PathBuf::from(plain));
    }
    Ok(full)
}

fn lock_path(source: &Path) -> PathBuf {
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    source
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!(".~lock.{name}#"))
}

fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "OfficeLLM".into())
}

fn conflict_path(source: &Path) -> PathBuf {
    let dir = source.parent().unwrap_or(Path::new("."));
    let base = stem(source);
    (1..)
        .map(|n| {
            let label = if n == 1 {
                tr!("bản xung đột", "conflicted copy")
            } else {
                tr!("bản xung đột {}", "conflicted copy {}", n)
            };
            dir.join(format!("{base} ({label}).{EXTENSION}"))
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{base}-{}.{EXTENSION}", new_id())))
}

fn manifest_id(dir: &Path) -> Option<String> {
    fs::read(dir.join("officellm.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("id").and_then(|s| s.as_str()).map(str::to_string))
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

fn package_id(source: &Path) -> Option<String> {
    Package::open(source)
        .ok()?
        .meta(PROJECT_META)
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

pub fn read_marker(work: &Path) -> Option<Marker> {
    fs::read(work.join(MARKER))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

fn write_json<T: Serialize>(path: &Path, v: &T) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        let _ = fs::write(path, b);
    }
}

impl PackageHub {
    pub fn new(root: PathBuf, emit: Emit) -> Arc<Self> {
        Arc::new(Self {
            root,
            owner: new_id(),
            open: Mutex::new(HashMap::new()),
            emit,
            pending: Mutex::new(Vec::new()),
            running: AtomicBool::new(false),
        })
    }

    fn key(&self, source: &Path) -> PathBuf {
        let shown = source.to_string_lossy();
        let owner = |k: &Path| {
            fs::read(k.join("state.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<State>(&b).ok())
                .map(|s| s.source)
        };
        let known = fs::read_dir(&self.root).ok().and_then(|dir| {
            dir.flatten()
                .map(|e| e.path())
                .find(|k| owner(k).is_some_and(|s| s == shown))
        });
        if let Some(k) = known {
            return k;
        }
        if let Some(id) = package_id(source) {
            let free = |k: &Path| owner(k).is_none_or(|s| s == shown || !Path::new(&s).is_file());
            if let Some(k) = (1..50)
                .map(|n| {
                    self.root.join(if n == 1 {
                        id.clone()
                    } else {
                        format!("{id}-{n}")
                    })
                })
                .find(|k| free(k))
            {
                return k;
            }
        }
        {
            let h = Sha256::digest(shown.as_bytes());
            let id: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
            (1..)
                .map(|n| {
                    self.root.join(if n == 1 {
                        id.clone()
                    } else {
                        format!("{id}-{n}")
                    })
                })
                .find(|k| owner(k).is_none_or(|s| s == shown))
                .unwrap_or_else(|| self.root.join(new_id()))
        }
    }

    fn event(&self, o: &Open, state: &str, message: String) {
        (self.emit)(PackageEvent {
            work: o.work.to_string_lossy().to_string(),
            source: o
                .source
                .lock()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            state: state.into(),
            at: now_ms(),
            message,
        });
    }

    fn holder(&self, source: &Path) -> Option<String> {
        let lock: Lock = fs::read(lock_path(source))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())?;
        let fresh = now_ms().saturating_sub(lock.at) < STALE_MS;
        (fresh && lock.owner != self.owner).then(|| {
            if lock.user.is_empty() {
                tr!("một máy khác", "another computer")
            } else {
                lock.user
            }
        })
    }

    fn write_lock(&self, source: &Path) {
        write_json(
            &lock_path(source),
            &Lock {
                owner: self.owner.clone(),
                user: user(),
                at: now_ms(),
            },
        );
    }

    fn drop_lock(&self, source: &Path) {
        let path = lock_path(source);
        let mine = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Lock>(&b).ok())
            .is_some_and(|l| l.owner == self.owner);
        if mine {
            let _ = fs::remove_file(path);
        }
    }

    pub fn source_of(&self, work: &Path) -> Option<PathBuf> {
        let open = self.open.lock().ok()?;
        open.get(work)
            .and_then(|o| o.source.lock().ok().map(|s| s.clone()))
    }

    pub fn attach(self: &Arc<Self>, work: &Path) -> Option<PathBuf> {
        if let Some(s) = self.source_of(work) {
            return Some(s);
        }
        if !work.starts_with(&self.root) {
            return None;
        }
        let source = PathBuf::from(read_marker(work)?.source);
        if !source.is_file() {
            return None;
        }
        match self.open(&source, false).ok()? {
            Opened::Ready { path, .. } if Path::new(&path) == work => self.source_of(work),
            _ => None,
        }
    }

    pub fn open(self: &Arc<Self>, source: &Path, force: bool) -> AppResult<Opened> {
        let source = canonical(source)?;
        let shown = source.to_string_lossy().to_string();
        if let Some(o) = self.open.lock().ok().and_then(|m| {
            m.values()
                .find(|o| o.source.lock().is_ok_and(|s| *s == source))
                .cloned()
        }) {
            return Ok(Opened::Ready {
                path: o.work.to_string_lossy().to_string(),
                source: shown,
            });
        }
        if !force {
            if let Some(holder) = self.holder(&source) {
                return Ok(Opened::Locked {
                    source: shown,
                    holder,
                });
            }
        }
        let current = stat(&source).ok_or_else(|| {
            AppError::msg(tr!(
                "Không đọc được tệp .oflm.",
                "Could not read the .oflm file."
            ))
        })?;
        let key = self.key(&source);
        let live_path = key.join("live.oflm");
        let state: State = fs::read(key.join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let reusable = live_path.is_file()
            && state.published.as_ref() == Some(&current)
            && Path::new(&state.work).is_dir();
        let (live, work) = if reusable {
            let live = Package::open(&live_path)?;
            (live, PathBuf::from(&state.work))
        } else {
            if live_path.is_file() && Path::new(&state.work).is_dir() {
                if let Ok(old) = Package::open(&live_path) {
                    let unsaved = old
                        .scan(Path::new(&state.work))
                        .map(|s| s.changed + s.removed > 0)
                        .unwrap_or(false)
                        || old.meta("dirty").as_deref() == Some("1");
                    if unsaved {
                        let _ = old.publish(&conflict_path(&source));
                    }
                }
            }
            fs::create_dir_all(&key)?;
            let fresh = Package::open(&source)?;
            fresh.publish(&live_path)?;
            drop(fresh);
            let live = Package::open(&live_path)?;
            let name = live
                .meta("name")
                .map(|n| safe_name(&n))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| safe_name(&stem(&source)));
            let work = key.join(name);
            if work.exists() {
                fs::remove_dir_all(&work)?;
            }
            fs::create_dir_all(&work)?;
            live.materialize(&work)?;
            (live, work)
        };
        live.set_meta("dirty", "0")?;
        if live.meta(PROJECT_META).is_none() {
            if let Some(id) = manifest_id(&work) {
                live.set_meta(PROJECT_META, &id)?;
            }
        }
        write_json(
            &work.join(MARKER),
            &Marker {
                source: shown.clone(),
            },
        );
        write_json(
            &key.join("state.json"),
            &State {
                source: shown.clone(),
                work: work.to_string_lossy().to_string(),
                published: Some(current.clone()),
            },
        );
        self.write_lock(&source);
        let open = Arc::new(Open {
            key,
            work: work.clone(),
            source: Mutex::new(source),
            live,
            published: Mutex::new(Some(current)),
            dirty: Arc::new(AtomicBool::new(false)),
            touched: Arc::new(Mutex::new(Instant::now())),
            beat: Mutex::new(now_ms()),
            _watcher: Mutex::new(None),
        });
        self.watch(&open);
        if let Ok(mut m) = self.open.lock() {
            m.insert(work.clone(), open);
        }
        self.start();
        Ok(Opened::Ready {
            path: work.to_string_lossy().to_string(),
            source: shown,
        })
    }

    fn watch(&self, o: &Arc<Open>) {
        let dirty = o.dirty.clone();
        let touched = o.touched.clone();
        let root = o.work.clone();
        let w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else {
                return;
            };
            let relevant = ev.paths.iter().any(|p| {
                p.strip_prefix(&root)
                    .map(|r| !skipped(&r.to_string_lossy().replace('\\', "/")))
                    .unwrap_or(false)
            });
            if relevant {
                dirty.store(true, Ordering::SeqCst);
                if let Ok(mut t) = touched.lock() {
                    *t = Instant::now();
                }
            }
        });
        if let Ok(mut w) = w {
            if w.watch(&o.work, RecursiveMode::Recursive).is_ok() {
                if let Ok(mut g) = o._watcher.lock() {
                    *g = Some(w);
                }
            }
        }
    }

    fn start(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(TICK);
            let all: Vec<Arc<Open>> = me
                .open
                .lock()
                .map(|m| m.values().cloned().collect())
                .unwrap_or_default();
            for o in all {
                let quiet = o
                    .touched
                    .lock()
                    .map(|t| t.elapsed() >= QUIET)
                    .unwrap_or(true);
                if o.dirty.load(Ordering::SeqCst) && quiet {
                    me.save(&o, false);
                }
                let due = o
                    .beat
                    .lock()
                    .map(|b| now_ms().saturating_sub(*b) >= HEARTBEAT_MS)
                    .unwrap_or(false);
                if due {
                    if let Ok(s) = o.source.lock() {
                        me.write_lock(&s);
                    }
                    if let Ok(mut b) = o.beat.lock() {
                        *b = now_ms();
                    }
                }
            }
        });
    }

    fn save(&self, o: &Open, force: bool) {
        o.dirty.store(false, Ordering::SeqCst);
        let scan = match o.live.scan(&o.work) {
            Ok(s) => s,
            Err(e) => return self.event(o, "error", e.to_string()),
        };
        if scan.changed + scan.removed == 0 && !force {
            return;
        }
        let _ = o.live.set_meta("dirty", "1");
        if let Err(e) = self.publish(o) {
            self.event(o, "error", e.to_string());
        }
    }

    fn publish(&self, o: &Open) -> AppResult<()> {
        let mut source = o.source.lock().map_err(|_| AppError::msg("lock"))?.clone();
        let expected = o.published.lock().ok().and_then(|p| p.clone());
        let now = stat(&source);
        let conflict = now.is_some() && now != expected;
        if conflict {
            self.drop_lock(&source);
            source = conflict_path(&source);
            if let Ok(mut s) = o.source.lock() {
                *s = source.clone();
            }
        }
        let _ = o.live.set_meta("dirty", "0");
        o.live.publish(&source)?;
        let after = stat(&source);
        if let Ok(mut p) = o.published.lock() {
            *p = after.clone();
        }
        write_json(
            &o.key.join("state.json"),
            &State {
                source: source.to_string_lossy().to_string(),
                work: o.work.to_string_lossy().to_string(),
                published: after,
            },
        );
        write_json(
            &o.work.join(MARKER),
            &Marker {
                source: source.to_string_lossy().to_string(),
            },
        );
        self.write_lock(&source);
        if conflict {
            self.event(
                o,
                "conflict",
                tr!(
                    "Tệp đã bị sửa ở nơi khác nên thay đổi được lưu sang {}.",
                    "The file was changed elsewhere, so your changes were saved to {}.",
                    source
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                ),
            );
        } else {
            self.event(o, "saved", String::new());
        }
        Ok(())
    }

    pub fn flush(&self, work: &Path) {
        let o = self.open.lock().ok().and_then(|m| m.get(work).cloned());
        if let Some(o) = o {
            self.save(&o, false);
        }
    }

    pub fn set_preview(&self, work: &Path, png: &[u8]) -> AppResult<()> {
        let o = self.open.lock().ok().and_then(|m| m.get(work).cloned());
        let Some(o) = o else {
            return Ok(());
        };
        if o.live.preview("thumbnail.png").as_deref() == Some(png) {
            return Ok(());
        }
        o.live.set_preview("thumbnail.png", png)?;
        o.dirty.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn close_all(&self) {
        let all: Vec<Arc<Open>> = self
            .open
            .lock()
            .map(|mut m| m.drain().map(|(_, o)| o).collect())
            .unwrap_or_default();
        for o in all {
            self.save(&o, false);
            if let Ok(s) = o.source.lock() {
                self.drop_lock(&s);
            }
        }
    }

    pub fn export(
        &self,
        work: &Path,
        dest: &Path,
        name: &str,
        png: Option<&[u8]>,
    ) -> AppResult<()> {
        let tmp = self.root.join(format!("export-{}.oflm", new_id()));
        let result = (|| {
            let p = Package::create(&tmp)?;
            p.set_meta("name", name)?;
            p.set_meta("created", &now_ms().to_string())?;
            if let Some(id) = manifest_id(work) {
                p.set_meta(PROJECT_META, &id)?;
            }
            if let Some(png) = png {
                p.set_preview("thumbnail.png", png)?;
            }
            p.scan(work)?;
            p.publish(dest)
        })();
        let _ = fs::remove_file(&tmp);
        result
    }

    pub fn pack(self: &Arc<Self>, dir: &Path, dest: &Path, name: &str) -> AppResult<PathBuf> {
        self.export(dir, dest, name, None)?;
        match self.open(dest, true)? {
            Opened::Ready { path, .. } => Ok(PathBuf::from(path)),
            Opened::Locked { .. } => Err(AppError::msg(tr!(
                "Tệp đang được mở ở nơi khác.",
                "The file is open somewhere else."
            ))),
        }
    }

    pub fn is_work(&self, dir: &Path) -> bool {
        dir.starts_with(&self.root)
    }

    pub fn queue(&self, source: PathBuf) {
        if let Ok(mut p) = self.pending.lock() {
            p.push(source);
        }
    }

    pub fn take_pending(&self) -> Vec<PathBuf> {
        self.pending
            .lock()
            .map(|mut p| std::mem::take(&mut *p))
            .unwrap_or_default()
    }
}

pub struct HubPacker(pub Arc<PackageHub>);

impl crate::ports::DocumentPacker for HubPacker {
    fn pack(&self, dir: &Path, dest: &Path, name: &str) -> AppResult<PathBuf> {
        self.0.pack(dir, dest, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("pkg-{}", new_id()));
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(d).unwrap()
    }

    fn hub(root: &Path) -> (Arc<PackageHub>, Arc<Mutex<Vec<PackageEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let h = PackageHub::new(
            root.join("packages"),
            Arc::new(move |e| sink.lock().unwrap().push(e)),
        );
        (h, events)
    }

    fn sample(base: &Path) -> PathBuf {
        let src = base.join("folder");
        fs::create_dir_all(src.join("chuong")).unwrap();
        fs::write(src.join("officellm.json"), "{}").unwrap();
        fs::write(src.join("chuong/c1.tex"), "một").unwrap();
        let dest = base.join("Đồ án.oflm");
        let (h, _) = hub(base);
        h.export(&src, &dest, "Đồ án", Some(b"png")).unwrap();
        dest
    }

    fn ready(o: Opened) -> PathBuf {
        match o {
            Opened::Ready { path, .. } => PathBuf::from(path),
            Opened::Locked { .. } => panic!("locked"),
        }
    }

    #[test]
    fn legacy_folder_is_packed_and_keeps_share_state() {
        let base = temp();
        let src = base.join("Báo cáo");
        fs::create_dir_all(src.join("tri-thuc")).unwrap();
        fs::create_dir_all(src.join(".officellm/history")).unwrap();
        fs::write(
            src.join("officellm.json"),
            r#"{"id":"p-legacy","name":"Báo cáo"}"#,
        )
        .unwrap();
        fs::write(src.join("tri-thuc/a.md"), "nguồn").unwrap();
        fs::write(src.join(".officellm/sync.json"), r#"{"remote":"r1"}"#).unwrap();
        fs::write(src.join(".officellm/history/v1"), "blob").unwrap();
        let dest = base.join("Báo cáo.oflm");
        let (h, _) = hub(&base);
        let work = h.pack(&src, &dest, "Báo cáo").unwrap();
        assert!(dest.is_file());
        assert!(h.is_work(&work));
        assert!(!h.is_work(&src));
        assert_eq!(
            fs::read_to_string(work.join("tri-thuc/a.md")).unwrap(),
            "nguồn"
        );
        assert_eq!(
            fs::read_to_string(work.join(".officellm/sync.json")).unwrap(),
            r#"{"remote":"r1"}"#
        );
        assert!(work.join(".officellm/history/v1").is_file());
        h.close_all();
        fs::remove_dir_all(&src).unwrap();
        let (h2, _) = hub(&base);
        let again = ready(h2.open(&dest, true).unwrap());
        assert_eq!(again, work);
        assert!(again.join(".officellm/sync.json").is_file());
    }

    #[test]
    fn opens_edits_and_writes_back() {
        let base = temp();
        let dest = sample(&base);
        let (h, events) = hub(&base);
        let work = ready(h.open(&dest, false).unwrap());
        assert!(work.ends_with("Đồ án"));
        assert_eq!(
            fs::read_to_string(work.join("chuong/c1.tex")).unwrap(),
            "một"
        );
        assert_eq!(read_marker(&work).unwrap().source, dest.to_string_lossy());
        assert!(lock_path(&dest).exists());

        fs::write(work.join("chuong/c1.tex"), "hai").unwrap();
        h.flush(&work);
        assert_eq!(events.lock().unwrap().last().unwrap().state, "saved");
        let again = Package::open(&dest).unwrap();
        let dst = base.join("check");
        again.materialize(&dst).unwrap();
        assert_eq!(
            fs::read_to_string(dst.join("chuong/c1.tex")).unwrap(),
            "hai"
        );
        assert!(!dst.join(MARKER).exists());

        let (other, _) = hub(&base);
        assert!(matches!(
            other.open(&dest, false).unwrap(),
            Opened::Locked { .. }
        ));
        h.close_all();
        assert!(!lock_path(&dest).exists());

        let (h2, _) = hub(&base);
        let reopened = ready(h2.open(&dest, false).unwrap());
        assert_eq!(reopened, work);
        h2.close_all();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn external_change_saves_a_conflicted_copy() {
        let base = temp();
        let dest = sample(&base);
        let (h, events) = hub(&base);
        let work = ready(h.open(&dest, false).unwrap());
        std::thread::sleep(Duration::from_millis(20));
        let other = base.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("officellm.json"), "{\"x\":1}").unwrap();
        let (h2, _) = hub(&base);
        h2.export(&other, &dest, "Khác", None).unwrap();
        fs::write(work.join("chuong/c1.tex"), "của tôi").unwrap();
        h.flush(&work);
        let last = events.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last.state, "conflict");
        assert!(last.source.contains("xung đột") || last.source.contains("conflicted"));
        assert!(Path::new(&last.source).is_file());
        assert!(Package::open(&dest).unwrap().meta("name").as_deref() == Some("Khác"));
        h.close_all();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn reopening_after_an_outside_edit_rebuilds_the_work_copy() {
        let base = temp();
        let dest = sample(&base);
        let (h, _) = hub(&base);
        let work = ready(h.open(&dest, false).unwrap());
        h.close_all();
        std::thread::sleep(Duration::from_millis(20));
        let other = base.join("other");
        fs::create_dir_all(other.join("chuong")).unwrap();
        fs::write(other.join("chuong/c1.tex"), "bản mới").unwrap();
        let (h2, _) = hub(&base);
        h2.export(&other, &dest, "Đồ án", None).unwrap();
        let (h3, _) = hub(&base);
        let work2 = ready(h3.open(&dest, false).unwrap());
        assert_eq!(work2, work);
        assert_eq!(
            fs::read_to_string(work2.join("chuong/c1.tex")).unwrap(),
            "bản mới"
        );
        assert!(!work2.join("officellm.json").exists());
        h3.close_all();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_restored_work_copy_reattaches_to_its_conflicted_copy() {
        let base = temp();
        let dest = sample(&base);
        let (h, events) = hub(&base);
        let work = ready(h.open(&dest, false).unwrap());
        std::thread::sleep(Duration::from_millis(20));
        let other = base.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("officellm.json"), "{}").unwrap();
        let (h2, _) = hub(&base);
        h2.export(&other, &dest, "Khác", None).unwrap();
        fs::write(work.join("chuong/c1.tex"), "của tôi").unwrap();
        h.flush(&work);
        let copy = PathBuf::from(events.lock().unwrap().last().unwrap().source.clone());
        h.close_all();
        assert!(!lock_path(&copy).exists());

        let (h3, _) = hub(&base);
        assert_eq!(h3.attach(&work), Some(fs::canonicalize(&copy).unwrap()));
        assert!(lock_path(&copy).exists());
        assert_eq!(
            fs::read_to_string(work.join("chuong/c1.tex")).unwrap(),
            "của tôi"
        );
        h3.close_all();

        let (h4, _) = hub(&base);
        assert_eq!(ready(h4.open(&copy, false).unwrap()), work);
        assert_eq!(h4.attach(&other), None);
        let original = ready(h4.open(&dest, false).unwrap());
        assert_ne!(original, work);
        assert_eq!(
            fs::read_to_string(work.join("chuong/c1.tex")).unwrap(),
            "của tôi"
        );
        h4.close_all();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_moved_file_keeps_its_working_copy_and_cloud_link() {
        let base = temp();
        let src = base.join("folder");
        fs::create_dir_all(src.join(".officellm")).unwrap();
        fs::write(src.join("officellm.json"), r#"{"id":"p-123","name":"A"}"#).unwrap();
        fs::write(src.join("main.tex"), "x").unwrap();
        fs::write(src.join(".officellm/sync.json"), r#"{"cloudId":"c1"}"#).unwrap();
        let (h, _) = hub(&base);
        let dest = base.join("A.oflm");
        let work = h.pack(&src, &dest, "A").unwrap();
        assert!(work.ends_with("p-123/A"));
        assert_eq!(
            fs::read_to_string(work.join(".officellm/sync.json")).unwrap(),
            r#"{"cloudId":"c1"}"#
        );
        h.close_all();
        let moved_dir = base.join("moved");
        fs::create_dir_all(&moved_dir).unwrap();
        let moved = moved_dir.join("A renamed.oflm");
        fs::rename(&dest, &moved).unwrap();
        let (h2, _) = hub(&base);
        let again = ready(h2.open(&moved, false).unwrap());
        assert_eq!(again, work);
        assert!(again.join(".officellm/sync.json").is_file());
    }

    #[test]
    fn a_copy_next_to_the_original_gets_its_own_working_copy() {
        let base = temp();
        let src = base.join("folder");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("officellm.json"), r#"{"id":"p-9","name":"B"}"#).unwrap();
        let (h, _) = hub(&base);
        let dest = base.join("B.oflm");
        let work = h.pack(&src, &dest, "B").unwrap();
        let copy = base.join("B copy.oflm");
        fs::copy(&dest, &copy).unwrap();
        let other = ready(h.open(&copy, false).unwrap());
        assert_ne!(other, work);
        assert!(other.starts_with(base.join("packages")));
    }
}
