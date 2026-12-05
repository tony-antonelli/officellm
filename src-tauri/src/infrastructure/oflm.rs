use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Binary, Integer, Text};
use diesel::sqlite::SqliteConnection;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

pub const EXTENSION: &str = "oflm";
pub const MIME: &str = "application/vnd.officellm.project+sqlite3";
const APP_ID: i32 = 0x4F46_4C4D;
const FORMAT: &str = "1";
const LEVEL: i32 = 6;
const RAW: i32 = 0;
const ZSTD: i32 = 1;
const PACKED: [&str; 22] = [
    "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "pdf", "zip", "gz", "tgz", "xz", "zst",
    "7z", "docx", "xlsx", "pptx", "odt", "mp3", "mp4", "mov", "woff2",
];
const SKIP_NAMES: [&str; 5] = [
    ".git",
    "node_modules",
    "__pycache__",
    ".DS_Store",
    "Thumbs.db",
];
const SKIP_PREFIXES: [&str; 5] = [
    "build/",
    ".officellm/truth-text/",
    ".officellm/search.db",
    ".officellm/usage.jsonl",
    ".officellm/package.json",
];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS blobs (hash TEXT PRIMARY KEY, codec INTEGER NOT NULL, size INTEGER NOT NULL, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS files (path TEXT PRIMARY KEY, hash TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS previews (name TEXT PRIMARY KEY, data BLOB NOT NULL);
";

pub fn skipped(rel: &str) -> bool {
    if SKIP_PREFIXES.iter().any(|p| rel.starts_with(p)) {
        return true;
    }
    if rel.split('/').any(|part| SKIP_NAMES.contains(&part)) || rel.ends_with(".pyc") {
        return true;
    }
    !rel.contains('/') && (rel.ends_with(".pdf") || rel.ends_with(".synctex.gz"))
}

fn bad(e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!(
        "Tệp .oflm bị lỗi: {}",
        "The .oflm file is damaged: {}",
        e
    ))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn stamp(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn compressible(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    !PACKED.contains(&ext.as_str())
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, fs::Metadata)>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if !skipped(&format!("{rel}/")) {
                walk(root, &path, out);
            }
        } else if meta.is_file() && !skipped(&rel) {
            out.push((rel, path, meta));
        }
    }
}

#[derive(QueryableByName)]
struct FileRow {
    #[diesel(sql_type = Text)]
    path: String,
    #[diesel(sql_type = Text)]
    hash: String,
    #[diesel(sql_type = BigInt)]
    size: i64,
    #[diesel(sql_type = BigInt)]
    mtime: i64,
}

#[derive(QueryableByName)]
struct BlobRow {
    #[diesel(sql_type = Integer)]
    codec: i32,
    #[diesel(sql_type = BigInt)]
    size: i64,
    #[diesel(sql_type = Binary)]
    data: Vec<u8>,
}

#[derive(QueryableByName)]
struct ValueRow {
    #[diesel(sql_type = Text)]
    value: String,
}

#[derive(QueryableByName)]
struct NumRow {
    #[diesel(sql_type = BigInt)]
    n: i64,
}

#[derive(QueryableByName)]
struct PreviewRow {
    #[diesel(sql_type = Binary)]
    data: Vec<u8>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Scan {
    pub changed: usize,
    pub removed: usize,
}

pub struct Package {
    conn: Mutex<SqliteConnection>,
}

fn connect(path: &Path) -> AppResult<SqliteConnection> {
    SqliteConnection::establish(&path.to_string_lossy()).map_err(bad)
}

fn app_id(conn: &mut SqliteConnection) -> i64 {
    diesel::sql_query("SELECT application_id AS n FROM pragma_application_id()")
        .get_result::<NumRow>(conn)
        .map(|r| r.n)
        .unwrap_or(0)
}

pub fn is_package(path: &Path) -> bool {
    let mut head = [0u8; 72];
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    if f.read_exact(&mut head).is_err() || &head[..16] != b"SQLite format 3\0" {
        return false;
    }
    i32::from_be_bytes([head[68], head[69], head[70], head[71]]) == APP_ID
}

impl Package {
    pub fn create(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let _ = fs::remove_file(path);
        let mut conn = connect(path)?;
        conn.batch_execute(&format!(
            "PRAGMA auto_vacuum = INCREMENTAL; PRAGMA application_id = {APP_ID}; PRAGMA journal_mode = DELETE; {SCHEMA}"
        ))
        .map_err(bad)?;
        let me = Self {
            conn: Mutex::new(conn),
        };
        me.set_meta("format", FORMAT)?;
        me.set_meta("mime", MIME)?;
        Ok(me)
    }

    pub fn open(path: &Path) -> AppResult<Self> {
        if !is_package(path) {
            return Err(AppError::msg(tr!(
                "Đây không phải tệp dự án OfficeLLM (.oflm).",
                "This is not an OfficeLLM project file (.oflm)."
            )));
        }
        let mut conn = connect(path)?;
        conn.batch_execute("PRAGMA journal_mode = DELETE; PRAGMA busy_timeout = 5000;")
            .map_err(bad)?;
        if app_id(&mut conn) != APP_ID as i64 {
            return Err(bad("application_id"));
        }
        let me = Self {
            conn: Mutex::new(conn),
        };
        let format = me.meta("format").unwrap_or_default();
        if format.parse::<u32>().unwrap_or(0) > FORMAT.parse::<u32>().unwrap_or(1) {
            return Err(AppError::msg(tr!(
                "Tệp này được tạo bằng phiên bản OfficeLLM mới hơn. Hãy cập nhật ứng dụng.",
                "This file was made by a newer OfficeLLM. Please update the app."
            )));
        }
        Ok(me)
    }

    fn with<T>(&self, f: impl FnOnce(&mut SqliteConnection) -> AppResult<T>) -> AppResult<T> {
        let mut conn = self.conn.lock().map_err(|_| bad("lock"))?;
        f(&mut conn)
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.with(|c| {
            Ok(diesel::sql_query("SELECT value FROM meta WHERE key = ?")
                .bind::<Text, _>(key)
                .get_result::<ValueRow>(c)
                .ok()
                .map(|r| r.value))
        })
        .ok()
        .flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> AppResult<()> {
        self.with(|c| {
            diesel::sql_query("INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value")
                .bind::<Text, _>(key)
                .bind::<Text, _>(value)
                .execute(c)
                .map_err(bad)?;
            Ok(())
        })
    }

    pub fn set_preview(&self, name: &str, data: &[u8]) -> AppResult<()> {
        self.with(|c| {
            diesel::sql_query("INSERT INTO previews (name, data) VALUES (?, ?) ON CONFLICT (name) DO UPDATE SET data = excluded.data")
                .bind::<Text, _>(name)
                .bind::<Binary, _>(data)
                .execute(c)
                .map_err(bad)?;
            Ok(())
        })
    }

    pub fn preview(&self, name: &str) -> Option<Vec<u8>> {
        self.with(|c| {
            Ok(
                diesel::sql_query("SELECT data FROM previews WHERE name = ?")
                    .bind::<Text, _>(name)
                    .get_result::<PreviewRow>(c)
                    .ok()
                    .map(|r| r.data),
            )
        })
        .ok()
        .flatten()
    }

    fn rows(c: &mut SqliteConnection) -> AppResult<Vec<FileRow>> {
        diesel::sql_query("SELECT path, hash, size, mtime FROM files ORDER BY path")
            .load::<FileRow>(c)
            .map_err(bad)
    }

    #[cfg(test)]
    pub fn files(&self) -> AppResult<Vec<(String, String, u64)>> {
        self.with(|c| {
            Ok(Self::rows(c)?
                .into_iter()
                .map(|r| (r.path, r.hash, r.size as u64))
                .collect())
        })
    }

    pub fn scan(&self, root: &Path) -> AppResult<Scan> {
        let mut found = Vec::new();
        walk(root, root, &mut found);
        self.with(|c| {
            c.transaction(|c| {
                let known: HashMap<String, FileRow> = Self::rows(c)?
                    .into_iter()
                    .map(|r| (r.path.clone(), r))
                    .collect();
                let mut out = Scan::default();
                let mut seen = std::collections::HashSet::new();
                for (rel, path, meta) in &found {
                    seen.insert(rel.clone());
                    let size = meta.len() as i64;
                    let mtime = stamp(meta);
                    if known.get(rel).is_some_and(|r| r.size == size && r.mtime == mtime) {
                        continue;
                    }
                    let Ok(bytes) = fs::read(path) else {
                        continue;
                    };
                    let hash = hex(&Sha256::digest(&bytes));
                    if known.get(rel).is_some_and(|r| r.hash == hash) {
                        diesel::sql_query("UPDATE files SET size = ?, mtime = ? WHERE path = ?")
                            .bind::<BigInt, _>(size)
                            .bind::<BigInt, _>(mtime)
                            .bind::<Text, _>(rel)
                            .execute(c)
                            .map_err(bad)?;
                        continue;
                    }
                    Self::put_blob(c, &hash, rel, &bytes)?;
                    diesel::sql_query(
                        "INSERT INTO files (path, hash, size, mtime) VALUES (?, ?, ?, ?)
                         ON CONFLICT (path) DO UPDATE SET hash = excluded.hash, size = excluded.size, mtime = excluded.mtime",
                    )
                    .bind::<Text, _>(rel)
                    .bind::<Text, _>(&hash)
                    .bind::<BigInt, _>(bytes.len() as i64)
                    .bind::<BigInt, _>(mtime)
                    .execute(c)
                    .map_err(bad)?;
                    out.changed += 1;
                }
                for rel in known.keys().filter(|k| !seen.contains(*k)) {
                    diesel::sql_query("DELETE FROM files WHERE path = ?")
                        .bind::<Text, _>(rel)
                        .execute(c)
                        .map_err(bad)?;
                    out.removed += 1;
                }
                if out.removed > 0 || out.changed > 0 {
                    diesel::sql_query("DELETE FROM blobs WHERE hash NOT IN (SELECT hash FROM files)")
                        .execute(c)
                        .map_err(bad)?;
                }
                Ok(out)
            })
        })
        .inspect(|s| {
            if s.removed > 0 || s.changed > 0 {
                let _ = self.with(|c| c.batch_execute("PRAGMA incremental_vacuum;").map_err(bad));
            }
        })
    }

    fn put_blob(c: &mut SqliteConnection, hash: &str, rel: &str, bytes: &[u8]) -> AppResult<()> {
        let exists = diesel::sql_query("SELECT COUNT(*) AS n FROM blobs WHERE hash = ?")
            .bind::<Text, _>(hash)
            .get_result::<NumRow>(c)
            .map(|r| r.n > 0)
            .map_err(bad)?;
        if exists {
            return Ok(());
        }
        let packed = compressible(rel)
            .then(|| zstd::bulk::compress(bytes, LEVEL).ok())
            .flatten()
            .filter(|p| p.len() * 10 < bytes.len() * 9);
        let (codec, data) = match packed {
            Some(p) => (ZSTD, p),
            None => (RAW, bytes.to_vec()),
        };
        diesel::sql_query("INSERT INTO blobs (hash, codec, size, data) VALUES (?, ?, ?, ?)")
            .bind::<Text, _>(hash)
            .bind::<Integer, _>(codec)
            .bind::<BigInt, _>(bytes.len() as i64)
            .bind::<Binary, _>(data)
            .execute(c)
            .map_err(bad)?;
        Ok(())
    }

    fn blob(c: &mut SqliteConnection, hash: &str) -> AppResult<Vec<u8>> {
        let row = diesel::sql_query("SELECT codec, size, data FROM blobs WHERE hash = ?")
            .bind::<Text, _>(hash)
            .get_result::<BlobRow>(c)
            .map_err(bad)?;
        let bytes = match row.codec {
            ZSTD => zstd::bulk::decompress(&row.data, row.size as usize).map_err(bad)?,
            _ => row.data,
        };
        if hex(&Sha256::digest(&bytes)) != hash {
            return Err(bad(hash));
        }
        Ok(bytes)
    }

    pub fn materialize(&self, root: &Path) -> AppResult<usize> {
        self.with(|c| {
            let rows = Self::rows(c)?;
            let mut written = 0;
            for r in &rows {
                let rel = Path::new(&r.path);
                if rel
                    .components()
                    .any(|p| !matches!(p, std::path::Component::Normal(_)))
                {
                    return Err(bad(&r.path));
                }
                let out = root.join(rel);
                let current = fs::metadata(&out).ok();
                let same = current.as_ref().is_some_and(|m| {
                    m.len() as i64 == r.size
                        && fs::read(&out)
                            .map(|b| hex(&Sha256::digest(&b)) == r.hash)
                            .unwrap_or(false)
                });
                if !same {
                    if let Some(parent) = out.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&out, Self::blob(c, &r.hash)?)?;
                    written += 1;
                }
                let mtime = fs::metadata(&out).map(|m| stamp(&m)).unwrap_or(0);
                diesel::sql_query("UPDATE files SET mtime = ? WHERE path = ?")
                    .bind::<BigInt, _>(mtime)
                    .bind::<Text, _>(&r.path)
                    .execute(c)
                    .map_err(bad)?;
            }
            Ok(written)
        })
    }

    pub fn publish(&self, dest: &Path) -> AppResult<()> {
        let dir = dest.parent().unwrap_or(Path::new("."));
        let name = dest
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let tmp = dir.join(format!(".~{name}.tmp"));
        let _ = fs::remove_file(&tmp);
        self.with(|c| {
            diesel::sql_query("VACUUM INTO ?")
                .bind::<Text, _>(tmp.to_string_lossy())
                .execute(c)
                .map_err(bad)?;
            Ok(())
        })?;
        if let Err(e) = fs::OpenOptions::new()
            .write(true)
            .open(&tmp)
            .and_then(|f| f.sync_all())
        {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        fs::rename(&tmp, dest).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("oflm-{}", crate::shared::new_id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn project(root: &Path) {
        fs::create_dir_all(root.join("chuong")).unwrap();
        fs::create_dir_all(root.join("hinh")).unwrap();
        fs::create_dir_all(root.join("build")).unwrap();
        fs::create_dir_all(root.join(".officellm/truth-text")).unwrap();
        fs::create_dir_all(root.join(".officellm/history/blobs")).unwrap();
        fs::write(root.join("officellm.json"), r#"{"name":"Đồ án"}"#).unwrap();
        fs::write(
            root.join("main.tex"),
            "\\documentclass{report}\n".repeat(200),
        )
        .unwrap();
        fs::write(root.join("chuong/c1.tex"), "Chương 1\n".repeat(300)).unwrap();
        fs::write(root.join("chuong/c1-copy.tex"), "Chương 1\n".repeat(300)).unwrap();
        fs::write(root.join("hinh/a.png"), [0x89, b'P', b'N', b'G', 1, 2, 3]).unwrap();
        fs::write(root.join("build/main.aux"), "aux").unwrap();
        fs::write(root.join("Đồ án.pdf"), "%PDF").unwrap();
        fs::write(root.join(".officellm/search.db"), "index").unwrap();
        fs::write(root.join(".officellm/truth-text/x.md"), "text").unwrap();
        fs::write(root.join(".officellm/history/blobs/ab"), "v1").unwrap();
    }

    #[test]
    fn skips_rebuildable_data() {
        assert!(skipped("build/main.aux"));
        assert!(skipped(".officellm/search.db-wal"));
        assert!(skipped(".officellm/truth-text/a.md"));
        assert!(skipped("Đồ án.pdf"));
        assert!(skipped("tools/__pycache__/x.pyc"));
        assert!(!skipped("tri-thuc/bai-bao.pdf"));
        assert!(!skipped(".officellm/history/blobs/ab"));
        assert!(!skipped(".officellm/sync.json"));
        assert!(!skipped(".officellm/conversations/c.jsonl"));
    }

    #[test]
    fn round_trips_a_project_and_deduplicates() {
        let base = temp();
        let src = base.join("src");
        project(&src);
        let live = base.join("live.oflm");
        let pkg = Package::create(&live).unwrap();
        pkg.set_preview("thumbnail.png", b"png").unwrap();
        let scan = pkg.scan(&src).unwrap();
        assert_eq!(
            scan,
            Scan {
                changed: 6,
                removed: 0
            }
        );
        let out = base.join("Đồ án.oflm");
        pkg.publish(&out).unwrap();
        assert!(is_package(&out));
        assert!(!is_package(&src.join("main.tex")));

        let opened = Package::open(&out).unwrap();
        assert_eq!(opened.meta("mime").as_deref(), Some(MIME));
        assert_eq!(
            opened.preview("thumbnail.png").as_deref(),
            Some(&b"png"[..])
        );
        let files = opened.files().unwrap();
        assert_eq!(files.len(), 6);
        assert!(files.iter().any(|f| f.0 == ".officellm/history/blobs/ab"));
        let hashes: std::collections::HashSet<_> = files.iter().map(|f| &f.1).collect();
        assert_eq!(hashes.len(), 5);
        let dst = base.join("dst");
        assert_eq!(opened.materialize(&dst).unwrap(), 6);
        assert_eq!(
            fs::read_to_string(dst.join(".officellm/history/blobs/ab")).unwrap(),
            "v1"
        );
        assert_eq!(
            fs::read_to_string(dst.join("chuong/c1.tex")).unwrap(),
            "Chương 1\n".repeat(300)
        );
        assert!(!dst.join("build").exists());
        assert!(!dst.join(".officellm/search.db").exists());
        assert_eq!(opened.materialize(&dst).unwrap(), 0);
        assert!(fs::metadata(&out).unwrap().len() < 64_000);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn scan_tracks_edits_and_removals() {
        let base = temp();
        let src = base.join("src");
        project(&src);
        let pkg = Package::create(&base.join("live.oflm")).unwrap();
        pkg.scan(&src).unwrap();
        assert_eq!(pkg.scan(&src).unwrap(), Scan::default());
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(src.join("main.tex"), "changed").unwrap();
        fs::remove_file(src.join("chuong/c1-copy.tex")).unwrap();
        assert_eq!(
            pkg.scan(&src).unwrap(),
            Scan {
                changed: 1,
                removed: 1
            }
        );
        let dst = base.join("dst");
        pkg.materialize(&dst).unwrap();
        assert_eq!(fs::read_to_string(dst.join("main.tex")).unwrap(), "changed");
        assert!(dst.join("chuong/c1.tex").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn refuses_foreign_files() {
        let base = temp();
        let f = base.join("x.oflm");
        fs::write(&f, "not sqlite").unwrap();
        assert!(Package::open(&f).is_err());
        fs::remove_dir_all(base).unwrap();
    }
}
