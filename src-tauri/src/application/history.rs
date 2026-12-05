use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::registry::Compilers;
use crate::domain::history::{
    as_text, Author, compare, line_diff, summarize, ChangedFile, FileDiff, FileMap, Origin, Version,
    VersionSummary,
};
use crate::error::AppResult;
use crate::ports::{HistoryStore, ProjectStore};
use crate::shared::{new_id, now_ms};

const AUTO_GAP_MS: u64 = 10 * 60 * 1000;
const CONTEXT: usize = 3;

pub type AuthorFn = Arc<dyn Fn(&Path) -> Option<Author> + Send + Sync>;

pub struct HistoryService {
    author: Mutex<Option<AuthorFn>>,
    store: Arc<dyn ProjectStore>,
    history: Arc<dyn HistoryStore>,
    compilers: Compilers,
    lock: Mutex<()>,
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
        Ok(Some(v))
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
