use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::registry::Compilers;
use crate::domain::history::{
    compare, file_diff, summarize, Author, ChangedFile, FileDiff, FileMap, Origin, Version,
    VersionSummary,
};
use crate::error::AppResult;
use crate::ports::{HistoryStore, ProjectStore};
use crate::shared::{new_id, now_ms};

const AUTO_GAP_MS: u64 = 10 * 60 * 1000;
const CONTEXT: usize = 3;
const KEEP_PDFS: usize = 20;
const TIDY_GAP_MS: u64 = 60 * 60 * 1000;
const ATTACHMENT_GRACE_MS: u64 = 24 * 60 * 60 * 1000;
const SYNC_STATE: &str = ".officellm/sync.json";

pub type AuthorFn = Arc<dyn Fn(&Path) -> Option<Author> + Send + Sync>;

pub struct HistoryService {
    author: Mutex<Option<AuthorFn>>,
    store: Arc<dyn ProjectStore>,
    history: Arc<dyn HistoryStore>,
    compilers: Compilers,
    lock: Mutex<()>,
    tidied: Mutex<HashMap<PathBuf, u64>>,
}

pub struct Checkpoint<'a> {
    pub origin: Origin,
    pub label: &'a str,
    pub conv: Option<&'a str>,
    pub author: Option<&'a Author>,
}

impl HistoryService {
    pub fn new(
        store: Arc<dyn ProjectStore>,
        history: Arc<dyn HistoryStore>,
        compilers: Compilers,
    ) -> Self {
        Self {
            author: Mutex::new(None),
            store,
            history,
            compilers,
            lock: Mutex::new(()),
            tidied: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_author(&self, f: AuthorFn) {
        *self.author.lock().unwrap() = Some(f);
    }

    fn author_of(&self, dir: &Path, given: Option<&Author>) -> Option<Author> {
        given.cloned().or_else(|| {
            let f = self.author.lock().unwrap().clone();
            f.and_then(|f| f(dir))
        })
    }

    fn pdf_path(&self, dir: &Path) -> Option<PathBuf> {
        let m = self.store.load(dir).ok()?;
        let c = self.compilers.for_kind(m.kind()).ok()?;
        Some(c.output(dir, &m))
    }

    fn find(&self, dir: &Path, id: &str) -> AppResult<(Version, Option<Version>)> {
        let all = self.history.list(dir);
        let i = all
            .iter()
            .position(|v| v.id == id)
            .ok_or(tr!("Không tìm thấy phiên bản này.", "Version not found."))?;
        let prev = i.checked_sub(1).map(|j| all[j].clone());
        Ok((all[i].clone(), prev))
    }

    fn current(&self, dir: &Path) -> AppResult<FileMap> {
        Ok(self.history.capture(dir, None)?.files)
    }

    fn save_locked(&self, dir: &Path, cp: Checkpoint) -> AppResult<Option<Version>> {
        let pdf = self.pdf_path(dir);
        let cap = self.history.capture(dir, pdf.as_deref())?;
        let last = self.history.list(dir).pop();
        if !cp.origin.keeps_duplicates() {
            if let Some(l) = &last {
                if l.files == cap.files {
                    if l.pdf.is_none() && cap.pdf.is_some() {
                        let mut l = l.clone();
                        l.pdf = cap.pdf;
                        self.history.save(dir, &l)?;
                    }
                    return Ok(None);
                }
            }
        }
        let at = now_ms();
        let v = Version {
            id: format!("{at:013}-{}", &new_id()[..8]),
            at,
            origin: cp.origin,
            label: cp.label.trim().to_string(),
            conv: cp.conv.map(str::to_string),
            files: cap.files,
            pdf: cap.pdf,
            author: self.author_of(dir, cp.author),
        };
        self.history.save(dir, &v)?;
        self.tidy_locked(dir);
        Ok(Some(v))
    }

    fn tidy_locked(&self, dir: &Path) {
        let now = now_ms();
        {
            let mut t = self.tidied.lock().unwrap();
            if t.get(dir)
                .is_some_and(|&at| now.saturating_sub(at) < TIDY_GAP_MS)
            {
                return;
            }
            t.insert(dir.to_path_buf(), now);
        }
        let _ = self.prune_pdfs(dir);
        self.store.prune_attachments(dir, ATTACHMENT_GRACE_MS);
    }

    fn prune_pdfs(&self, dir: &Path) -> AppResult<usize> {
        let mut all = self.history.list(dir);
        let mut kept = 0;
        let mut dropped = HashSet::new();
        for v in all.iter_mut().rev() {
            let Some(h) = v.pdf.clone() else { continue };
            if v.origin == Origin::Manual {
                continue;
            }
            kept += 1;
            if kept <= KEEP_PDFS {
                continue;
            }
            v.pdf = None;
            self.history.save(dir, v)?;
            dropped.insert(h);
        }
        if dropped.is_empty() {
            return Ok(0);
        }
        for v in &all {
            for h in v.files.values().chain(v.pdf.iter()) {
                dropped.remove(h);
            }
        }
        let synced = self
            .history
            .read_file(dir, SYNC_STATE)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        Ok(dropped
            .into_iter()
            .filter(|h| !synced.contains(h.as_str()))
            .filter(|h| self.history.remove_blob(dir, h).is_ok())
            .count())
    }

    pub fn checkpoint(&self, dir: &Path, cp: Checkpoint) -> AppResult<Option<VersionSummary>> {
        let _g = self.lock.lock().unwrap();
        let prev = self.history.list(dir).pop();
        Ok(self
            .save_locked(dir, cp)?
            .map(|v| summarize(&v, prev.as_ref())))
    }

    pub fn note_build(&self, dir: &Path) -> AppResult<()> {
        let _g = self.lock.lock().unwrap();
        let last = self.history.list(dir).pop();
        let stale = last
            .as_ref()
            .map(|l| now_ms().saturating_sub(l.at) >= AUTO_GAP_MS)
            .unwrap_or(true);
        if stale {
            let label = if last.is_none() {
                tr!("Phiên bản đầu tiên", "First version")
            } else {
                tr!("Tự lưu sau khi tạo PDF", "Saved after build")
            };
            self.save_locked(
                dir,
                Checkpoint {
                    origin: Origin::Auto,
                    label: &label,
                    conv: None,
                    author: None,
                },
            )?;
        } else if let Some(l) = last {
            let pdf = self.pdf_path(dir);
            let cap = self.history.capture(dir, pdf.as_deref())?;
            if l.files == cap.files && l.pdf.is_none() && cap.pdf.is_some() {
                let mut l = l;
                l.pdf = cap.pdf;
                self.history.save(dir, &l)?;
            }
        }
        Ok(())
    }

    pub fn list(&self, dir: &Path) -> Vec<VersionSummary> {
        let all = self.history.list(dir);
        let mut out: Vec<VersionSummary> = all
            .iter()
            .enumerate()
            .map(|(i, v)| summarize(v, i.checked_sub(1).map(|j| &all[j])))
            .collect();
        out.reverse();
        out
    }

    pub fn files(
        &self,
        dir: &Path,
        id: &str,
        against_current: bool,
    ) -> AppResult<Vec<ChangedFile>> {
        let (v, prev) = self.find(dir, id)?;
        if against_current {
            return Ok(compare(&v.files, &self.current(dir)?));
        }
        Ok(compare(
            &prev.map(|p| p.files).unwrap_or_default(),
            &v.files,
        ))
    }

    fn content(&self, dir: &Path, files: &FileMap, path: &str) -> AppResult<Option<Vec<u8>>> {
        files
            .get(path)
            .map(|h| self.history.read_blob(dir, h))
            .transpose()
    }

    pub fn diff(
        &self,
        dir: &Path,
        id: &str,
        path: &str,
        against_current: bool,
    ) -> AppResult<FileDiff> {
        let (v, prev) = self.find(dir, id)?;
        let (old, new) = if against_current {
            (
                self.content(dir, &v.files, path)?,
                self.history.read_file(dir, path),
            )
        } else {
            let before = prev.map(|p| p.files).unwrap_or_default();
            (
                self.content(dir, &before, path)?,
                self.content(dir, &v.files, path)?,
            )
        };
        Ok(file_diff(
            path,
            &old.unwrap_or_default(),
            &new.unwrap_or_default(),
            CONTEXT,
        ))
    }

    fn label_of(v: &Version) -> String {
        if v.label.is_empty() {
            tr!("phiên bản cũ", "an earlier version")
        } else {
            tr!("“{}”", "“{}”", v.label)
        }
    }

    pub fn restore(&self, dir: &Path, id: &str) -> AppResult<VersionSummary> {
        let _g = self.lock.lock().unwrap();
        let (target, _) = self.find(dir, id)?;
        self.save_locked(
            dir,
            Checkpoint {
                origin: Origin::BeforeRestore,
                label: &tr!("Trước khi quay về bản cũ", "Before restore"),
                conv: None,
                author: None,
            },
        )?;
        let now = self.current(dir)?;
        for path in now.keys().filter(|p| !target.files.contains_key(*p)) {
            self.history.remove_file(dir, path)?;
        }
        for (path, h) in &target.files {
            if now.get(path) != Some(h) {
                let bytes = self.history.read_blob(dir, h)?;
                self.history.write_file(dir, path, &bytes)?;
            }
        }
        self.finish_restore(
            dir,
            tr!("Quay về {}", "Restored to {}", Self::label_of(&target)),
        )
    }

    pub fn restore_file(&self, dir: &Path, id: &str, path: &str) -> AppResult<VersionSummary> {
        let _g = self.lock.lock().unwrap();
        let (target, _) = self.find(dir, id)?;
        self.save_locked(
            dir,
            Checkpoint {
                origin: Origin::BeforeRestore,
                label: &tr!("Trước khi quay về bản cũ", "Before restore"),
                conv: None,
                author: None,
            },
        )?;
        match target.files.get(path) {
            Some(h) => {
                let bytes = self.history.read_blob(dir, h)?;
                self.history.write_file(dir, path, &bytes)?;
            }
            None => self.history.remove_file(dir, path)?,
        }
        self.finish_restore(
            dir,
            tr!(
                "Đưa {} về {}",
                "Restored {} to {}",
                path,
                Self::label_of(&target)
            ),
        )
    }

    fn finish_restore(&self, dir: &Path, label: String) -> AppResult<VersionSummary> {
        let prev = self.history.list(dir).pop();
        let v = self
            .save_locked(
                dir,
                Checkpoint {
                    origin: Origin::Restore,
                    label: &label,
                    conv: None,
                    author: None,
                },
            )?
            .ok_or(tr!(
                "Chưa quay về được phiên bản cũ. Hãy thử lại.",
                "Could not save the restored version."
            ))?;
        Ok(summarize(&v, prev.as_ref()))
    }

    pub fn pdf(&self, dir: &Path, id: &str) -> AppResult<Vec<u8>> {
        let (v, _) = self.find(dir, id)?;
        let h = v.pdf.ok_or(tr!(
            "Phiên bản này chưa có PDF.",
            "This version has no PDF."
        ))?;
        self.history.read_blob(dir, &h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::fs_store::FsProjectStore;
    use crate::infrastructure::history_store::FsHistoryStore;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-tidy-{tag}-{}", new_id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn service() -> (HistoryService, Arc<FsHistoryStore>) {
        let h = Arc::new(FsHistoryStore);
        (
            HistoryService::new(
                Arc::new(FsProjectStore::default()),
                h.clone(),
                Compilers::default(),
            ),
            h,
        )
    }

    fn version(i: u64, origin: Origin, files: FileMap, pdf: Option<String>) -> Version {
        Version {
            id: format!("{i:013}-test"),
            at: i,
            origin,
            label: String::new(),
            conv: None,
            files,
            pdf,
            author: None,
        }
    }

    #[test]
    fn old_pdfs_leave_history_but_named_and_recent_ones_stay() {
        let dir = temp("pdf");
        let (svc, h) = service();
        let shared = h.put_blob(&dir, b"%PDF shared with a source file").unwrap();
        let synced = h.put_blob(&dir, b"%PDF the cloud still points at").unwrap();
        let mut files = FileMap::new();
        files.insert("build/main.pdf".into(), shared.clone());
        fs::create_dir_all(dir.join(".officellm")).unwrap();
        fs::write(dir.join(SYNC_STATE), format!("{{\"base\":\"{synced}\"}}")).unwrap();
        let mut pdfs = vec![];
        for i in 0..30u64 {
            let p = match i {
                0 => shared.clone(),
                1 => synced.clone(),
                _ => h.put_blob(&dir, format!("%PDF {i}").as_bytes()).unwrap(),
            };
            let origin = if i == 2 { Origin::Manual } else { Origin::Auto };
            h.save(
                &dir,
                &version(i + 1, origin, files.clone(), Some(p.clone())),
            )
            .unwrap();
            pdfs.push(p);
        }
        let removed = svc.prune_pdfs(&dir).unwrap();
        let after = h.list(&dir);
        let with_pdf: Vec<u64> = after
            .iter()
            .filter(|v| v.pdf.is_some())
            .map(|v| v.at)
            .collect();
        assert_eq!(with_pdf.len(), KEEP_PDFS + 1);
        assert!(with_pdf.contains(&3));
        assert!(with_pdf.contains(&30));
        assert!(!with_pdf.contains(&4));
        assert!(h.has_blob(&dir, &shared));
        assert!(h.has_blob(&dir, &synced));
        assert!(!h.has_blob(&dir, &pdfs[3]));
        assert!(h.has_blob(&dir, &pdfs[2]));
        assert!(h.has_blob(&dir, &pdfs[29]));
        assert_eq!(removed, 7);
        assert_eq!(svc.prune_pdfs(&dir).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_old_attachments_nothing_points_at_are_removed() {
        let dir = temp("att");
        let store = FsProjectStore::default();
        let att = store.attachments_dir(&dir);
        fs::create_dir_all(&att).unwrap();
        fs::create_dir_all(dir.join(".officellm/conversations")).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        for name in ["1-sent.png", "2-unsent.png", "3-in-doc.png", "4-fresh.png"] {
            let p = att.join(name);
            fs::write(&p, b"png").unwrap();
            if name != "4-fresh.png" {
                fs::File::options()
                    .write(true)
                    .open(&p)
                    .unwrap()
                    .set_modified(old)
                    .unwrap();
            }
        }
        fs::write(
            dir.join(".officellm/conversations/c.jsonl"),
            "{\"display\":{\"attachments\":[{\"url\":\"/x/.officellm/attachments/1-sent.png\"}]}}\n",
        )
        .unwrap();
        fs::write(
            dir.join("main.tex"),
            "\\includegraphics{.officellm/attachments/3-in-doc.png}",
        )
        .unwrap();
        assert_eq!(store.prune_attachments(&dir, ATTACHMENT_GRACE_MS), 1);
        assert!(att.join("1-sent.png").is_file());
        assert!(!att.join("2-unsent.png").exists());
        assert!(att.join("3-in-doc.png").is_file());
        assert!(att.join("4-fresh.png").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
