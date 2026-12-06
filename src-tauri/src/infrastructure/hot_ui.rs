use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{Assets, Runtime};

use crate::error::{AppError, AppResult};

const STATE_FILE: &str = "state.json";
const BUILTIN: &str = "builtin";
const MAX_ENTRIES: usize = 10_000;
const MAX_UNPACKED: u64 = 300 * 1024 * 1024;

pub type Root = Arc<RwLock<Option<PathBuf>>>;

pub struct HotAssets<R: Runtime> {
    embedded: Box<dyn Assets<R>>,
    root: Root,
}

struct NoAssets;

impl<R: Runtime> Assets<R> for NoAssets {
    fn get(&self, _: &AssetKey) -> Option<Cow<'_, [u8]>> {
        None
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }
    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

pub fn install<R: Runtime>(ctx: &mut tauri::Context<R>, root: Root) {
    let embedded = ctx.set_assets(Box::new(NoAssets));
    ctx.set_assets(Box::new(HotAssets { embedded, root }));
}

fn safe_rel(key: &str) -> Option<PathBuf> {
    let rel = Path::new(key.trim_start_matches('/'));
    rel.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| rel.to_path_buf())
}

impl<R: Runtime> Assets<R> for HotAssets<R> {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        let dir = self.root.read().ok().and_then(|g| g.clone());
        match dir {
            Some(dir) => {
                let rel = safe_rel(key.as_ref())?;
                fs::read(dir.join(rel)).ok().map(Cow::Owned)
            }
            None => self.embedded.get(key),
        }
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        self.embedded.iter()
    }
    fn csp_hashes(&self, key: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        self.embedded.csp_hashes(key)
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BundleState {
    pub active: Option<String>,
    pub previous: Option<String>,
    pub next: Option<String>,
    pub pending: bool,
    pub tries: u32,
    pub failed: Vec<String>,
    pub versions: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleRef {
    pub id: String,
    pub version: String,
}

fn release(version: &str) -> Vec<u64> {
    version
        .split(['+', '-'])
        .next()
        .unwrap_or_default()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn older_than_app(bundle: &str, app: &str) -> bool {
    let (mut b, mut a) = (release(bundle), release(app));
    let n = b.len().max(a.len());
    b.resize(n, 0);
    a.resize(n, 0);
    b < a
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub struct BundleStore {
    dir: PathBuf,
    root: Root,
    state: Mutex<BundleState>,
}

impl BundleStore {
    pub fn boot(dir: PathBuf) -> Self {
        let mut s: BundleState = fs::read(dir.join(STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let store = Self {
            dir,
            root: Arc::new(RwLock::new(None)),
            state: Mutex::new(BundleState::default()),
        };
        if let Some(next) = s.next.take() {
            let target = (next != BUILTIN).then_some(next);
            if target.as_deref().is_none_or(|id| store.ready(id)) {
                store.shift(&mut s, target);
            }
        }
        if s.pending {
            if s.tries >= 1 {
                store.fall_back(&mut s);
            } else {
                s.tries += 1;
            }
        }
        if s.active.as_deref().is_some_and(|id| !store.ready(id)) {
            s.active = s.previous.take().filter(|id| store.ready(id));
            s.pending = false;
        }
        store.commit(s);
        store.sweep();
        store
    }

    pub fn retire_older(&self, app_version: &str) -> bool {
        let Some(active) = self.active() else {
            return false;
        };
        if !older_than_app(&active.version, app_version) {
            return false;
        }
        self.edit(|_, s| {
            s.active = None;
            s.previous = None;
            s.next = None;
            s.pending = false;
            s.tries = 0;
        });
        true
    }

    pub fn root(&self) -> Root {
        self.root.clone()
    }

    fn ready(&self, id: &str) -> bool {
        valid_id(id) && self.dir.join(id).join("index.html").is_file()
    }

    fn shift(&self, s: &mut BundleState, target: Option<String>) {
        if s.active == target {
            return;
        }
        if !s.pending {
            s.previous = s.active.take();
        }
        s.pending = target.is_some();
        s.active = target;
        s.tries = 0;
    }

    fn fall_back(&self, s: &mut BundleState) {
        if let Some(bad) = s.active.take() {
            if !s.failed.contains(&bad) {
                s.failed.push(bad);
            }
        }
        s.active = s.previous.take().filter(|id| self.ready(id));
        s.pending = false;
        s.tries = 0;
    }

    fn commit(&self, s: BundleState) {
        if let Ok(mut root) = self.root.write() {
            *root = s.active.as_ref().map(|id| self.dir.join(id));
        }
        let _ = fs::create_dir_all(&self.dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(&s) {
            let tmp = self.dir.join(format!("{STATE_FILE}.tmp"));
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, self.dir.join(STATE_FILE));
            }
        }
        if let Ok(mut g) = self.state.lock() {
            *g = s;
        }
    }

    fn edit<T>(&self, f: impl FnOnce(&Self, &mut BundleState) -> T) -> T {
        let mut s = self.snapshot();
        let out = f(self, &mut s);
        self.commit(s);
        out
    }

    pub fn snapshot(&self) -> BundleState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn named(s: &BundleState, id: &Option<String>) -> Option<BundleRef> {
        id.as_ref().map(|id| BundleRef {
            id: id.clone(),
            version: s.versions.get(id).cloned().unwrap_or_default(),
        })
    }

    pub fn active(&self) -> Option<BundleRef> {
        let s = self.snapshot();
        Self::named(&s, &s.active)
    }

    pub fn staged(&self) -> Option<Option<BundleRef>> {
        let s = self.snapshot();
        s.next.as_ref().map(|n| {
            if n == BUILTIN {
                None
            } else {
                Self::named(&s, &Some(n.clone()))
            }
        })
    }

    pub fn pending(&self) -> bool {
        self.snapshot().pending
    }

    pub fn failed(&self, id: &str) -> bool {
        self.snapshot().failed.iter().any(|f| f == id)
    }

    pub fn has(&self, id: &str) -> bool {
        self.ready(id)
    }

    pub fn add(&self, id: &str, version: &str, archive: &[u8], sha256: &str) -> AppResult<()> {
        if !valid_id(id) {
            return Err(AppError::msg(tr!(
                "Mã bản cập nhật không hợp lệ.",
                "The update has an invalid id."
            )));
        }
        let got = hex(&Sha256::digest(archive));
        if !got.eq_ignore_ascii_case(sha256) {
            return Err(AppError::msg(tr!(
                "Bản cập nhật tải về bị hỏng.",
                "The downloaded update is corrupted."
            )));
        }
        let tmp = self.dir.join(format!("{id}.tmp"));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp)?;
        if let Err(e) = unzip(archive, &tmp).and_then(|_| {
            if tmp.join("index.html").is_file() {
                Ok(())
            } else {
                Err(AppError::msg(tr!(
                    "Bản cập nhật thiếu index.html.",
                    "The update has no index.html."
                )))
            }
        }) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
        let dest = self.dir.join(id);
        let _ = fs::remove_dir_all(&dest);
        fs::rename(&tmp, &dest)?;
        self.edit(|_, s| {
            s.versions.insert(id.to_string(), version.to_string());
        });
        Ok(())
    }

    pub fn stage(&self, target: Option<&str>) {
        self.edit(|_, s| {
            s.next = Some(target.unwrap_or(BUILTIN).to_string());
        });
    }

    pub fn unstage(&self) {
        self.edit(|_, s| s.next = None);
    }

    pub fn switch(&self, target: Option<&str>) -> bool {
        let target = target.map(str::to_string);
        if target.as_deref().is_some_and(|id| !self.ready(id)) {
            return false;
        }
        self.edit(|me, s| {
            s.next = None;
            me.shift(s, target);
        });
        self.sweep();
        true
    }

    pub fn confirm(&self) -> bool {
        self.edit(|_, s| {
            let was = s.pending;
            s.pending = false;
            s.tries = 0;
            was
        })
    }

    pub fn revert_if_pending(&self, id: &str) -> bool {
        self.edit(|me, s| {
            if s.pending && s.active.as_deref() == Some(id) {
                me.fall_back(s);
                true
            } else {
                false
            }
        })
    }

    fn sweep(&self) {
        let s = self.snapshot();
        let keep: Vec<&String> = [&s.active, &s.previous, &s.next]
            .into_iter()
            .flatten()
            .collect();
        let Ok(rd) = fs::read_dir(&self.dir) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let id = name.strip_suffix(".tmp").unwrap_or(&name);
            if valid_id(id)
                && e.path().is_dir()
                && (name.ends_with(".tmp") || !keep.iter().any(|k| *k == id))
            {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unzip(archive: &[u8], dest: &Path) -> AppResult<()> {
    let bad = |e: zip::result::ZipError| {
        AppError::msg(tr!(
            "Bản cập nhật bị lỗi: {}",
            "The update archive is damaged: {}",
            e
        ))
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(bad)?;
    if zip.len() > MAX_ENTRIES {
        return Err(AppError::msg(tr!(
            "Bản cập nhật có quá nhiều tệp.",
            "The update has too many files."
        )));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(AppError::msg(tr!(
                "Bản cập nhật có đường dẫn không an toàn.",
                "The update contains an unsafe path."
            )));
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if entry.is_symlink() {
            continue;
        }
        total += entry.size();
        if total > MAX_UNPACKED {
            return Err(AppError::msg(tr!(
                "Bản cập nhật quá lớn.",
                "The update is too large."
            )));
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf)?;
        fs::write(&out, buf)?;
    }
    Ok(())
}

#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "bbbbbbbb-0000-4000-8000-000000000002";

    fn archive(body: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("index.html", o).unwrap();
            z.write_all(body.as_bytes()).unwrap();
            z.start_file("assets/app.js", o).unwrap();
            z.write_all(b"js").unwrap();
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("hot-ui-{}", crate::shared::new_id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn add(store: &BundleStore, id: &str, v: &str) {
        let z = archive(v);
        store.add(id, v, &z, &sha256_hex(&z)).unwrap();
    }

    fn served(store: &BundleStore) -> Option<String> {
        store
            .root()
            .read()
            .unwrap()
            .as_ref()
            .map(|p| fs::read_to_string(p.join("index.html")).unwrap())
    }

    #[test]
    fn compares_bundle_with_app_release() {
        assert!(older_than_app("0.1.7+20261206.0013", "0.1.10"));
        assert!(!older_than_app("0.1.10+20261206.1359", "0.1.10"));
        assert!(!older_than_app("0.1.11+1", "0.1.10"));
        assert!(older_than_app("0.1.9", "0.1.10"));
    }

    #[test]
    fn retires_a_bundle_older_than_the_app() {
        let dir = temp();
        let store = BundleStore::boot(dir.clone());
        add(&store, A, "0.1.7+20261206.0013");
        store.switch(Some(A));
        store.confirm();
        assert!(!store.retire_older("0.1.7"));
        assert_eq!(served(&store).as_deref(), Some("0.1.7+20261206.0013"));
        assert!(store.retire_older("0.1.10"));
        assert!(served(&store).is_none());
        let again = BundleStore::boot(dir);
        assert!(again.active().is_none());
    }

    #[test]
    fn rejects_a_corrupted_archive() {
        let dir = temp();
        let store = BundleStore::boot(dir.clone());
        let z = archive("1");
        assert!(store.add(A, "1", &z, "00").is_err());
        assert!(!store.has(A));
        assert!(store.add("../x", "1", &z, &sha256_hex(&z)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn staged_bundle_starts_on_next_launch_and_is_confirmed() {
        let dir = temp();
        let store = BundleStore::boot(dir.clone());
        add(&store, A, "1");
        store.stage(Some(A));
        assert_eq!(served(&store), None);
        let store = BundleStore::boot(dir.clone());
        assert_eq!(served(&store).as_deref(), Some("1"));
        assert!(store.pending());
        assert!(store.confirm());
        let store = BundleStore::boot(dir.clone());
        assert_eq!(store.active().map(|b| b.version).as_deref(), Some("1"));
        assert!(!store.pending());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unconfirmed_bundle_falls_back_after_a_failed_launch() {
        let dir = temp();
        let store = BundleStore::boot(dir.clone());
        add(&store, A, "1");
        assert!(store.switch(Some(A)));
        store.confirm();
        add(&store, B, "2");
        assert!(store.switch(Some(B)));
        assert_eq!(served(&store).as_deref(), Some("2"));
        let store = BundleStore::boot(dir.clone());
        assert_eq!(served(&store).as_deref(), Some("2"));
        let store = BundleStore::boot(dir.clone());
        assert_eq!(served(&store).as_deref(), Some("1"));
        assert!(store.failed(B));
        assert!(!dir.join(B).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn watchdog_revert_and_builtin_switch() {
        let dir = temp();
        let store = BundleStore::boot(dir.clone());
        add(&store, A, "1");
        store.switch(Some(A));
        assert!(!store.revert_if_pending(B));
        assert!(store.revert_if_pending(A));
        assert_eq!(served(&store), None);
        assert!(store.failed(A));
        add(&store, B, "2");
        store.switch(Some(B));
        store.confirm();
        store.stage(None);
        assert_eq!(store.staged(), Some(None));
        assert!(store.switch(None));
        assert_eq!(served(&store), None);
        assert!(!store.pending());
        assert!(!store.switch(Some(A)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn serves_files_only_inside_the_bundle() {
        assert!(safe_rel("/assets/app.js").is_some());
        assert!(safe_rel("/../secret").is_none());
        assert!(safe_rel("/a/../../b").is_none());
    }
}
