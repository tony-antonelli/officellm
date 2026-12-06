use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::domain::history::{FileMap, Version};
use crate::error::{AppError, AppResult};
use crate::ports::{Capture, HistoryStore};

const ROOT: &str = ".officellm/history";
#[cfg(test)]
const MANIFEST: &str = "officellm.json";

const INDEX: &str = "index.json";
const SETTLED: Duration = Duration::from_secs(2);

type Stamp = (u64, u64, String);

#[derive(Default)]
pub struct FsHistoryStore;

fn stamp_of(meta: &fs::Metadata) -> Option<u64> {
    let t = meta.modified().ok()?;
    if SystemTime::now().duration_since(t).unwrap_or_default() < SETTLED {
        return None;
    }
    t.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_nanos() as u64)
}

fn load_index(dir: &Path) -> HashMap<String, Stamp> {
    fs::read(root(dir).join(INDEX))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_index(dir: &Path, index: &HashMap<String, Stamp>) {
    let p = root(dir).join(INDEX);
    let Ok(bytes) = serde_json::to_vec(index) else {
        return;
    };
    if fs::create_dir_all(root(dir)).is_err() {
        return;
    }
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, &p);
    }
}

fn root(dir: &Path) -> PathBuf {
    dir.join(ROOT)
}

fn blob_path(dir: &Path, hash: &str) -> PathBuf {
    let (a, b) = hash.split_at(2.min(hash.len()));
    root(dir).join("blobs").join(a).join(b)
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn mtime(p: &Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn safe_rel(dir: &Path, rel: &str) -> AppResult<PathBuf> {
    let p = Path::new(rel);
    if rel.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(AppError::msg(tr!(
            "Đường dẫn không hợp lệ: {}",
            "Invalid path: {}",
            rel
        )));
    }
    Ok(dir.join(p))
}

fn rel_key(dir: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(dir).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    Some(parts.join("/"))
}

impl HistoryStore for FsHistoryStore {
    fn capture(&self, dir: &Path, pdf: Option<&Path>) -> AppResult<Capture> {
        let paths = super::scan::project_files(dir);
        let old = load_index(dir);
        let mut index = HashMap::with_capacity(paths.len());
        let mut files = FileMap::new();
        let mut newest = 0;
        for (p, size) in paths {
            let Some(key) = rel_key(dir, &p) else {
                continue;
            };
            let Ok(meta) = fs::metadata(&p) else { continue };
            newest = newest.max(mtime(&p));
            let stamp = stamp_of(&meta);
            let cached = match (stamp, old.get(&key)) {
                (Some(t), Some((s, m, h)))
                    if *s == size && *m == t && blob_path(dir, h).is_file() =>
                {
                    Some(h.clone())
                }
                _ => None,
            };
            let h = match cached {
                Some(h) => h,
                None => {
                    let Ok(bytes) = fs::read(&p) else { continue };
                    self.put_blob(dir, &bytes)?
                }
            };
            if let Some(t) = stamp {
                index.insert(key.clone(), (size, t, h.clone()));
            }
            files.insert(key, h);
        }
        if index != old {
            save_index(dir, &index);
        }
        let pdf = match pdf {
            Some(p) if p.is_file() && mtime(p) >= newest => {
                Some(self.put_blob(dir, &fs::read(p)?)?)
            }
            _ => None,
        };
        Ok(Capture { files, pdf })
    }

    fn project_files(&self, dir: &Path) -> Vec<(PathBuf, u64)> {
        super::scan::project_files(dir)
    }

    fn tree_files(&self, root: &Path) -> Vec<(PathBuf, u64)> {
        super::scan::tree_files(root)
    }

    fn read_blob(&self, dir: &Path, hash: &str) -> AppResult<Vec<u8>> {
        if hash.len() < 3 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::msg(tr!(
                "Phiên bản này bị lỗi.",
                "Invalid content hash."
            )));
        }
        fs::read(blob_path(dir, hash)).map_err(|e| {
            AppError::msg(tr!(
                "Không đọc được phiên bản đã lưu: {}",
                "Could not read the saved copy: {}",
                e
            ))
        })
    }

    fn has_blob(&self, dir: &Path, hash: &str) -> bool {
        hash.len() >= 3
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && blob_path(dir, hash).is_file()
    }

    fn put_blob(&self, dir: &Path, bytes: &[u8]) -> AppResult<String> {
        let h = hash(bytes);
        let p = blob_path(dir, &h);
        let whole = fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64);
        if !whole {
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            let tmp = p.with_extension(format!("{}.tmp", crate::shared::new_id()));
            fs::write(&tmp, bytes)?;
            if let Err(e) = fs::rename(&tmp, &p) {
                let _ = fs::remove_file(&tmp);
                let landed = fs::read(&p).is_ok_and(|b| hash(&b) == h);
                if !landed {
                    return Err(e.into());
                }
            }
        }
        Ok(h)
    }

    fn save(&self, dir: &Path, v: &Version) -> AppResult<()> {
        let d = root(dir).join("versions");
        fs::create_dir_all(&d)?;
        let p = d.join(format!("{}.json", v.id));
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(v)?)?;
        fs::rename(&tmp, &p)?;
        Ok(())
    }

    fn list(&self, dir: &Path) -> Vec<Version> {
        let Ok(rd) = fs::read_dir(root(dir).join("versions")) else {
            return vec![];
        };
        let mut out: Vec<Version> = rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read(e.path()).ok())
            .filter_map(|b| serde_json::from_slice(&b).ok())
            .collect();
        out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
        out
    }

    fn read_file(&self, dir: &Path, rel: &str) -> Option<Vec<u8>> {
        fs::read(safe_rel(dir, rel).ok()?).ok()
    }

    fn write_file(&self, dir: &Path, rel: &str, bytes: &[u8]) -> AppResult<()> {
        let p = safe_rel(dir, rel)?;
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, bytes)?;
        Ok(())
    }

    fn remove_file(&self, dir: &Path, rel: &str) -> AppResult<()> {
        let p = safe_rel(dir, rel)?;
        if p.is_file() {
            fs::remove_file(&p)?;
        }
        let root = dir.to_path_buf();
        let mut up = p.parent().map(Path::to_path_buf);
        while let Some(d) = up {
            if d == root || !d.starts_with(&root) || fs::remove_dir(&d).is_err() {
                break;
            }
            up = d.parent().map(Path::to_path_buf);
        }
        Ok(())
    }

    fn remove_blob(&self, dir: &Path, hash: &str) -> AppResult<()> {
        if !self.has_blob(dir, hash) {
            return Ok(());
        }
        let p = blob_path(dir, hash);
        fs::remove_file(&p)?;
        if let Some(parent) = p.parent() {
            let _ = fs::remove_dir(parent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-hist-{}", crate::shared::new_id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn put_blob_repairs_a_truncated_copy_and_leaves_no_temp_files() {
        let dir = temp();
        let s = FsHistoryStore;
        let body = b"\\documentclass{article}\n".repeat(50);
        let h = s.put_blob(&dir, &body).unwrap();
        let p = blob_path(&dir, &h);
        fs::write(&p, &body[..10]).unwrap();
        assert_eq!(s.put_blob(&dir, &body).unwrap(), h);
        assert_eq!(s.read_blob(&dir, &h).unwrap(), body);
        let left: Vec<_> = fs::read_dir(p.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.path() != p)
            .collect();
        assert!(left.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_reuses_hashes_of_unchanged_files() {
        let dir = temp();
        let f = dir.join("main.tex");
        let old = SystemTime::now() - Duration::from_secs(120);
        let touch = |body: &str, at: SystemTime| {
            fs::write(&f, body).unwrap();
            fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        let s = FsHistoryStore;
        touch("aaaa", old);
        let first = s.capture(&dir, None).unwrap().files["main.tex"].clone();
        touch("bbbb", old);
        assert_eq!(s.capture(&dir, None).unwrap().files["main.tex"], first);
        touch("bbbb", old + Duration::from_secs(1));
        let second = s.capture(&dir, None).unwrap().files["main.tex"].clone();
        assert_ne!(second, first);
        assert_eq!(s.read_blob(&dir, &second).unwrap(), b"bbbb");
        touch("cccc", SystemTime::now());
        let fresh = s.capture(&dir, None).unwrap().files["main.tex"].clone();
        assert_eq!(s.read_blob(&dir, &fresh).unwrap(), b"cccc");
        touch("dddd", SystemTime::now());
        let again = s.capture(&dir, None).unwrap().files["main.tex"].clone();
        assert_eq!(s.read_blob(&dir, &again).unwrap(), b"dddd");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn capture_skips_internal_files_and_dedups() {
        let dir = temp();
        fs::write(dir.join("main.tex"), "x").unwrap();
        fs::write(dir.join("copy.tex"), "x").unwrap();
        fs::write(dir.join(MANIFEST), "{}").unwrap();
        fs::create_dir_all(dir.join("build")).unwrap();
        fs::create_dir_all(dir.join(".officellm")).unwrap();
        fs::write(dir.join(".officellm/x"), "y").unwrap();
        fs::create_dir_all(dir.join("chuong")).unwrap();
        fs::write(dir.join("chuong/c1.tex"), "c1").unwrap();
        let s = FsHistoryStore;
        let stale = s.capture(&dir, Some(&dir.join("build/main.pdf"))).unwrap();
        assert!(stale.pdf.is_none());
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(dir.join("build/main.pdf"), "pdf").unwrap();
        let c = s.capture(&dir, Some(&dir.join("build/main.pdf"))).unwrap();
        let keys: Vec<&str> = c.files.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["chuong/c1.tex", "copy.tex", "main.tex"]);
        assert_eq!(c.files["copy.tex"], c.files["main.tex"]);
        assert_eq!(s.read_blob(&dir, &c.files["chuong/c1.tex"]).unwrap(), b"c1");
        assert!(c.pdf.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_escaping_paths() {
        let dir = temp();
        let s = FsHistoryStore;
        assert!(s.write_file(&dir, "../evil.tex", b"x").is_err());
        assert!(s.write_file(&dir, "/etc/evil", b"x").is_err());
        assert!(s.read_blob(&dir, "../../x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
