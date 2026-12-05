use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::history_store::safe_rel;
use sha2::{Digest, Sha256};

use super::system::{find_documents, folder_map, text_files, walk_files};
use super::{code_map, doc_text, search_index};
use crate::domain::catalog::{
    CodeMap, FileStat, FolderMap, IndexItem, SearchStats, SeenTruth, SourceFile, TextCopy,
    TextStatus,
};
use crate::domain::chat::{LogEntry, UsageRecord};
use crate::domain::project::{EntryKind, Manifest};
use crate::domain::sync::SyncState;
use crate::error::{AppError, AppResult};
use crate::ports::ProjectStore;
use crate::shared::{now_ms, safe_name};

const MANIFEST: &str = "officellm.json";
const DATA: &str = ".officellm";
const RESOURCES: &str = "resources";
const MAP_DEPTH: usize = 3;
const MAP_BUDGET: usize = 4000;
const GITIGNORE: &str =
    "build/*\n!build/*.pdf\n.officellm/attachments/\n.officellm/history/\n.officellm/truth-text/\n.officellm/search.db*\n.officellm/usage.jsonl\n.officellm/sync.json\n";
const TEXT_DIR: &str = ".officellm/truth-text";
const SYNC_FILE: &str = ".officellm/sync.json";
const SEARCH_DB: &str = ".officellm/search.db";
const MAX_DOC_BYTES: u64 = 100 * 1024 * 1024;
const INDEX_OUTLINE: usize = 60;

#[derive(serde::Serialize, serde::Deserialize)]
struct CodeCache {
    root: String,
    stamp: String,
    map: CodeMap,
}

#[derive(Default)]
pub struct FsProjectStore {
    io: Mutex<()>,
}

impl FsProjectStore {
    fn conversations(dir: &Path) -> PathBuf {
        dir.join(DATA).join("conversations")
    }

    fn text_index(dir: &Path) -> PathBuf {
        dir.join(TEXT_DIR).join("index.json")
    }

    fn read_text_index(dir: &Path) -> Vec<TextCopy> {
        fs::read_to_string(Self::text_index(dir))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn short_hash(s: &str) -> String {
        Sha256::digest(s.as_bytes())[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn code_cache(dir: &Path, folder: &Path) -> PathBuf {
        dir.join(TEXT_DIR).join(format!(
            "code-{}.json",
            Self::short_hash(&folder.to_string_lossy())
        ))
    }

    fn read_code_cache(dir: &Path, folder: &Path) -> Option<CodeCache> {
        serde_json::from_str(&fs::read_to_string(Self::code_cache(dir, folder)).ok()?).ok()
    }

    fn text_file_name(source: &Path) -> String {
        let stem = source
            .file_stem()
            .map(|s| s.to_string_lossy().replace(' ', "-"))
            .unwrap_or_default();
        let tag = Self::short_hash(&source.to_string_lossy());
        format!("{TEXT_DIR}/{}-{tag}.md", safe_name(&stem))
    }

    fn file_stamp(path: &Path) -> Option<(u64, u64)> {
        let md = fs::metadata(path).ok()?;
        let modified = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Some((md.len(), modified))
    }

    fn write_text_listing(dir: &Path, copies: &[TextCopy]) {
        let mut s = String::from("# Bản chữ của tài liệu trong nguồn tin cậy\n\nOfficeLLM tự tạo từ PDF/DOCX, đừng sửa tay. Grep hoặc đọc bản chữ thay vì tệp gốc.\n\n");
        for c in copies {
            let what = match c.status {
                TextStatus::Ready => format!("`{}` ({} trang)", c.file, c.pages),
                TextStatus::NoText => "PDF ảnh, không có lớp chữ".into(),
                TextStatus::Failed => "không trích được chữ".into(),
                TextStatus::Pending => "đang tạo".into(),
            };
            s.push_str(&format!("- `{}` → {what}\n", c.source));
            for l in c.outline_lines(INDEX_OUTLINE) {
                s.push_str(&format!("    {l}\n"));
            }
        }
        let _ = fs::write(dir.join(TEXT_DIR).join("INDEX.md"), s);
    }

    fn seen_path(dir: &Path, conv: &str) -> PathBuf {
        Self::conversations(dir).join(format!("{conv}.truth.json"))
    }

    fn log_path(dir: &Path, conv: &str) -> PathBuf {
        Self::conversations(dir).join(format!("{conv}.jsonl"))
    }

    fn read_manifest(dir: &Path) -> AppResult<Manifest> {
        let text = fs::read_to_string(dir.join(MANIFEST)).map_err(|e| {
            AppError::msg(tr!(
                "Không đọc được {}: {}",
                "Could not read {}: {}",
                MANIFEST,
                e
            ))
        })?;
        serde_json::from_str(&text)
            .map_err(|e| AppError::msg(tr!("{} bị lỗi: {}", "{} is corrupt: {}", MANIFEST, e)))
    }

    fn write_manifest(dir: &Path, m: &Manifest) -> AppResult<()> {
        let tmp = dir.join(format!("{MANIFEST}.tmp"));
        fs::write(&tmp, serde_json::to_string_pretty(m)?)?;
        fs::rename(&tmp, dir.join(MANIFEST))?;
        Ok(())
    }
}

impl ProjectStore for FsProjectStore {
    fn exists(&self, dir: &Path) -> bool {
        dir.join(MANIFEST).is_file()
    }

    fn create_dir(&self, dir: &Path) -> AppResult<()> {
        if dir.exists()
            && fs::read_dir(dir)
                .map(|mut r| r.next().is_some())
                .unwrap_or(false)
        {
            return Err(AppError::msg(tr!(
                "Thư mục {} đã có sẵn và đang chứa tệp khác. Hãy đặt tên khác.",
                "The folder {} already exists and is not empty.",
                dir.display()
            )));
        }
        fs::create_dir_all(dir)?;
        let _ = fs::write(dir.join(".gitignore"), GITIGNORE);
        Ok(())
    }

    fn ensure_layout(&self, dir: &Path) -> AppResult<()> {
        for sub in [
            RESOURCES,
            ".officellm/conversations",
            ".officellm/attachments",
        ] {
            fs::create_dir_all(dir.join(sub))?;
        }
        Ok(())
    }

    fn load(&self, dir: &Path) -> AppResult<Manifest> {
        Self::read_manifest(dir)
    }

    fn save(&self, dir: &Path, m: &Manifest) -> AppResult<()> {
        let _g = self.io.lock().unwrap();
        Self::write_manifest(dir, m)
    }

    fn update(
        &self,
        dir: &Path,
        f: &mut dyn FnMut(&mut Manifest) -> AppResult<()>,
    ) -> AppResult<Manifest> {
        let _g = self.io.lock().unwrap();
        let mut m = Self::read_manifest(dir)?;
        f(&mut m)?;
        Self::write_manifest(dir, &m)?;
        Ok(m)
    }

    fn write_agent_guide(&self, dir: &Path, content: &str) -> AppResult<()> {
        let path = dir.join("AGENTS.md");
        if fs::read_to_string(&path).ok().as_deref() != Some(content) {
            fs::write(path, content)?;
        }
        let claude_md = dir.join("CLAUDE.md");
        if !claude_md.exists() {
            fs::write(claude_md, "@AGENTS.md\n")?;
        }
        Ok(())
    }

    fn list_skills(&self, dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir.join(".claude").join("skills"))
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().join("SKILL.md").is_file())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn entry_kind(&self, path: &Path) -> EntryKind {
        if path.join(MANIFEST).is_file() {
            EntryKind::Project
        } else if path.is_dir() {
            EntryKind::Folder
        } else {
            EntryKind::File
        }
    }

    fn import_resource(&self, dir: &Path, src: &Path) -> AppResult<String> {
        let rdir = dir.join(RESOURCES);
        let rel = |p: &Path| {
            p.strip_prefix(dir)
                .map(|r| r.to_string_lossy().to_string())
                .map_err(AppError::from)
        };
        if src.starts_with(&rdir) {
            return rel(src);
        }
        fs::create_dir_all(&rdir)?;
        let fname = src
            .file_name()
            .ok_or(tr!("Tên tệp lạ", "Unusual file name"))?
            .to_string_lossy()
            .to_string();
        let stem = Path::new(&fname)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = Path::new(&fname)
            .extension()
            .map(|s| format!(".{}", s.to_string_lossy()))
            .unwrap_or_default();
        let mut target = rdir.join(&fname);
        let mut i = 2;
        while target.exists() {
            target = rdir.join(format!("{stem}-{i}{ext}"));
            i += 1;
        }
        fs::copy(src, &target)?;
        rel(&target)
    }

    fn save_attachment(&self, dir: &Path, name: &str, bytes: &[u8]) -> AppResult<PathBuf> {
        let adir = self.attachments_dir(dir);
        fs::create_dir_all(&adir)?;
        let p = adir.join(format!("{}-{}", now_ms(), safe_name(name)));
        fs::write(&p, bytes)?;
        Ok(p)
    }

    fn attachments_dir(&self, dir: &Path) -> PathBuf {
        dir.join(DATA).join("attachments")
    }

    fn source_files(&self, dir: &Path, extensions: &[&str]) -> Vec<SourceFile> {
        walk_files(dir, extensions)
            .into_iter()
            .filter_map(|f| {
                Some(SourceFile {
                    file: f.strip_prefix(dir).ok()?.to_string_lossy().to_string(),
                    text: fs::read_to_string(&f).ok()?,
                })
            })
            .collect()
    }

    fn read_source(&self, dir: &Path, rel: &str) -> AppResult<String> {
        Ok(fs::read_to_string(safe_rel(dir, rel)?)?)
    }

    fn write_source(&self, dir: &Path, rel: &str, text: &str) -> AppResult<()> {
        let p = safe_rel(dir, rel)?;
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let tmp = p.with_file_name(format!(".{}.{}.tmp", name, now_ms()));
        fs::write(&tmp, text)?;
        if let Err(e) = fs::rename(&tmp, &p) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }

    fn stat(&self, paths: &[String]) -> Vec<FileStat> {
        paths
            .iter()
            .map(|p| {
                let md = fs::metadata(p).ok();
                FileStat {
                    path: p.clone(),
                    exists: md.is_some(),
                    is_dir: md.as_ref().map(|m| m.is_dir()).unwrap_or(false),
                    size: md.map(|m| m.len()).unwrap_or(0),
                }
            })
            .collect()
    }

    fn read_bytes(&self, path: &Path) -> AppResult<Vec<u8>> {
        Ok(fs::read(path)?)
    }

    fn copy_file(&self, from: &Path, to: &Path) -> AppResult<()> {
        fs::copy(from, to)?;
        Ok(())
    }

    fn append_log(&self, dir: &Path, conv: &str, entry: &LogEntry) {
        let p = Self::log_path(dir, conv);
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let (Ok(mut f), Ok(line)) = (
            fs::OpenOptions::new().create(true).append(true).open(p),
            serde_json::to_string(entry),
        ) {
            let _ = writeln!(f, "{line}");
        }
    }

    fn read_log(&self, dir: &Path, conv: &str) -> Vec<Value> {
        fs::read_to_string(Self::log_path(dir, conv))
            .map(|t| {
                t.lines()
                    .filter_map(|l| serde_json::from_str(l).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn has_log(&self, dir: &Path, conv: &str) -> bool {
        Self::log_path(dir, conv).exists()
    }

    fn delete_log(&self, dir: &Path, conv: &str) {
        let _ = fs::remove_file(Self::log_path(dir, conv));
        let _ = fs::remove_file(Self::seen_path(dir, conv));
    }

    fn read_truth_seen(&self, dir: &Path, conv: &str) -> Option<Vec<SeenTruth>> {
        let text = fs::read_to_string(Self::seen_path(dir, conv)).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write_truth_seen(&self, dir: &Path, conv: &str, seen: &[SeenTruth]) {
        let path = Self::seen_path(dir, conv);
        if let Some(p) = path.parent() {
            let _ = fs::create_dir_all(p);
        }
        if let Ok(text) = serde_json::to_string(seen) {
            let _ = fs::write(path, text);
        }
    }

    fn folder_map(&self, path: &Path) -> FolderMap {
        folder_map(path, MAP_DEPTH, MAP_BUDGET)
    }

    fn code_map(&self, dir: &Path, folder: &Path) -> Option<CodeMap> {
        Self::read_code_cache(dir, folder).map(|c| c.map)
    }

    fn code_maps_sync(&self, dir: &Path, folders: &[PathBuf]) {
        let base = dir.join(TEXT_DIR);
        if fs::create_dir_all(&base).is_err() {
            return;
        }
        let mut keep = HashSet::new();
        for f in folders {
            let path = Self::code_cache(dir, f);
            keep.insert(path.clone());
            let stamp = code_map::stamp(f);
            if Self::read_code_cache(dir, f).map(|c| c.stamp) == Some(stamp.clone()) {
                continue;
            }
            let cache = CodeCache {
                root: f.to_string_lossy().to_string(),
                stamp,
                map: code_map::build(f),
            };
            if let Ok(text) = serde_json::to_string(&cache) {
                let tmp = path.with_extension(format!("{}.tmp", now_ms()));
                if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, &path).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
        if let Ok(rd) = fs::read_dir(&base) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("code-") && n.ends_with(".json") && !keep.contains(&e.path()) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }

    fn text_files(&self, folder: &Path, limit: usize) -> Vec<PathBuf> {
        text_files(folder, limit)
    }

    fn search_sync(&self, dir: &Path, items: &[IndexItem]) {
        let _ = search_index::sync(&dir.join(SEARCH_DB), items);
    }

    fn search_stats(&self, dir: &Path) -> Option<SearchStats> {
        search_index::stats(&dir.join(SEARCH_DB))
    }

    fn append_usage(&self, dir: &Path, record: &UsageRecord) {
        let Ok(line) = serde_json::to_string(record) else {
            return;
        };
        let _g = self.io.lock().unwrap();
        let path = dir.join(DATA).join("usage.jsonl");
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }

    fn read_sync_state(&self, dir: &Path) -> Option<SyncState> {
        let bytes = fs::read(dir.join(SYNC_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write_sync_state(&self, dir: &Path, state: Option<&SyncState>) -> AppResult<()> {
        let p = dir.join(SYNC_FILE);
        let Some(state) = state else {
            if p.is_file() {
                fs::remove_file(&p)?;
            }
            return Ok(());
        };
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(state)?)?;
        fs::rename(&tmp, &p)?;
        Ok(())
    }

    fn search_command(&self) -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        Some(format!("\"{}\" search-truth", exe.to_string_lossy()))
    }

    fn find_documents(&self, folder: &Path, limit: usize) -> Vec<PathBuf> {
        find_documents(folder, limit)
    }

    fn text_lookup(&self, dir: &Path, docs: &[PathBuf]) -> Vec<TextCopy> {
        let index = Self::read_text_index(dir);
        docs.iter()
            .map(|d| {
                let source = d.to_string_lossy().to_string();
                let stamp = Self::file_stamp(d);
                let hit = index.iter().find(|c| {
                    c.source == source
                        && Some((c.size, c.modified)) == stamp
                        && (c.status != TextStatus::Ready || dir.join(&c.file).is_file())
                });
                hit.cloned().unwrap_or(TextCopy {
                    source,
                    ..Default::default()
                })
            })
            .collect()
    }

    fn text_extract(&self, dir: &Path, docs: &[PathBuf]) {
        let base = dir.join(TEXT_DIR);
        if fs::create_dir_all(&base).is_err() {
            return;
        }
        let mut copies = self.text_lookup(dir, docs);
        for (c, d) in copies.iter_mut().zip(docs) {
            if c.status != TextStatus::Pending {
                continue;
            }
            let Some((size, modified)) = Self::file_stamp(d) else {
                continue;
            };
            let file = Self::text_file_name(d);
            let out = if size > MAX_DOC_BYTES {
                doc_text::Extracted::failed(0, TextStatus::Failed)
            } else {
                doc_text::extract(d)
            };
            if out.status == TextStatus::Ready {
                let head = format!(
                    "<!-- Bản chữ của {} ({} trang), OfficeLLM tự tạo. -->\n\n",
                    c.source, out.pages
                );
                if fs::write(dir.join(&file), head + &out.text).is_err() {
                    continue;
                }
            }
            let mut out = out;
            for e in &mut out.outline {
                e.line = e.line.map(|l| l + 2);
            }
            *c = TextCopy {
                source: c.source.clone(),
                file,
                size,
                modified,
                pages: out.pages,
                chars: out.text.chars().count(),
                status: out.status,
                outline: out.outline,
            };
        }
        let keep: Vec<&str> = copies.iter().map(|c| c.file.as_str()).collect();
        if let Ok(rd) = fs::read_dir(&base) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.ends_with(".md")
                    && n != "INDEX.md"
                    && !keep.contains(&format!("{TEXT_DIR}/{n}").as_str())
                {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        let done: Vec<TextCopy> = copies
            .into_iter()
            .filter(|c| c.status != TextStatus::Pending)
            .collect();
        if let Ok(text) = serde_json::to_string_pretty(&done) {
            let index = Self::text_index(dir);
            let tmp = index.with_extension(format!("{}.tmp", now_ms()));
            if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, &index).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
        Self::write_text_listing(dir, &done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::project::Change;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-test-{name}-{}", now_ms()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn write_docx(path: &Path, body: &str) {
        let f = fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file("word/document.xml", opts).unwrap();
        z.write_all(
            format!(
                "<w:document><w:body><w:p><w:r><w:t>{body}</w:t></w:r></w:p></w:body></w:document>"
            )
            .as_bytes(),
        )
        .unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn entry_kind_detects_linked_projects() {
        let dir = tmp("kind");
        let store = FsProjectStore::default();
        fs::create_dir_all(dir.join("plain")).unwrap();
        fs::create_dir_all(dir.join("proj")).unwrap();
        fs::write(dir.join("proj").join(MANIFEST), "{}").unwrap();
        fs::write(dir.join("f.txt"), "").unwrap();
        assert_eq!(store.entry_kind(&dir.join("proj")), EntryKind::Project);
        assert_eq!(store.entry_kind(&dir.join("plain")), EntryKind::Folder);
        assert_eq!(store.entry_kind(&dir.join("f.txt")), EntryKind::File);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_copies_are_cached_refreshed_and_collected() {
        let dir = tmp("texts");
        let src = tmp("texts-src");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&src).unwrap();
        let doc = src.join("Báo cáo 1.docx");
        write_docx(
            &doc,
            "Kết quả đo độ trễ trung bình là 42 ms trên cụm ba máy.",
        );
        let store = FsProjectStore::default();
        let docs = vec![doc.clone()];
        assert_eq!(
            store.text_lookup(&dir, &docs)[0].status,
            TextStatus::Pending
        );

        store.text_extract(&dir, &docs);
        let c = store.text_lookup(&dir, &docs).remove(0);
        assert_eq!(c.status, TextStatus::Ready);
        assert!(
            c.file.starts_with(".officellm/truth-text/Báo-cáo-1-"),
            "{}",
            c.file
        );
        let text = fs::read_to_string(dir.join(&c.file)).unwrap();
        assert!(text.contains("42 ms"));
        let listing = fs::read_to_string(dir.join(TEXT_DIR).join("INDEX.md")).unwrap();
        assert!(listing.contains(&c.file));

        std::thread::sleep(std::time::Duration::from_millis(5));
        write_docx(
            &doc,
            "Bản mới: độ trễ trung bình giảm còn 30 ms sau khi tối ưu.",
        );
        assert_eq!(
            store.text_lookup(&dir, &docs)[0].status,
            TextStatus::Pending
        );
        store.text_extract(&dir, &docs);
        let again = store.text_lookup(&dir, &docs).remove(0);
        assert!(fs::read_to_string(dir.join(&again.file))
            .unwrap()
            .contains("30 ms"));

        store.text_extract(&dir, &[]);
        assert!(!dir.join(&again.file).exists());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn truth_seen_round_trips_and_is_deleted_with_log() {
        let dir = tmp("seen");
        let store = FsProjectStore::default();
        assert!(store.read_truth_seen(&dir, "c1").is_none());
        let seen = vec![SeenTruth {
            path: "/a".into(),
            description: "x".into(),
        }];
        store.write_truth_seen(&dir, "c1", &seen);
        assert_eq!(store.read_truth_seen(&dir, "c1"), Some(seen));
        store.delete_log(&dir, "c1");
        assert!(store.read_truth_seen(&dir, "c1").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_write_is_atomic_and_confined() {
        let dir = tmp("source");
        fs::create_dir_all(dir.join("chuong")).unwrap();
        let s = FsProjectStore::default();
        s.write_source(&dir, "chuong/mo-dau.tex", "\\section{A}\n")
            .unwrap();
        assert_eq!(
            s.read_source(&dir, "chuong/mo-dau.tex").unwrap(),
            "\\section{A}\n"
        );
        s.write_source(&dir, "chuong/mo-dau.tex", "B").unwrap();
        assert_eq!(s.read_source(&dir, "chuong/mo-dau.tex").unwrap(), "B");
        let left: Vec<_> = fs::read_dir(dir.join("chuong"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(left.len(), 1);
        assert!(s.write_source(&dir, "../evil.tex", "x").is_err());
        assert!(s.write_source(&dir, "/tmp/evil.tex", "x").is_err());
        assert!(s.read_source(&dir, "../etc/passwd").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_roundtrip_and_update() {
        let dir = tmp("manifest");
        let s = FsProjectStore::default();
        s.create_dir(&dir).unwrap();
        s.save(
            &dir,
            &Manifest {
                name: "A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let m = s
            .update(&dir, &mut |m| {
                m.apply(Change::Rename("B".into()));
                Ok(())
            })
            .unwrap();
        assert_eq!(
            (m.name.as_str(), s.load(&dir).unwrap().name.as_str()),
            ("B", "B")
        );
        assert!(
            s.create_dir(&dir).is_err(),
            "thư mục không trống phải bị từ chối"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn import_resource_renames_on_clash() {
        let dir = tmp("res");
        let s = FsProjectStore::default();
        s.create_dir(&dir).unwrap();
        let src = dir.join("a.png");
        fs::write(&src, b"x").unwrap();
        assert_eq!(s.import_resource(&dir, &src).unwrap(), "resources/a.png");
        assert_eq!(s.import_resource(&dir, &src).unwrap(), "resources/a-2.png");
        assert_eq!(
            s.import_resource(&dir, &dir.join("resources/a.png"))
                .unwrap(),
            "resources/a.png"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn log_append_and_read() {
        let dir = tmp("log");
        let s = FsProjectStore::default();
        assert!(!s.has_log(&dir, "c"));
        s.append_log(&dir, "c", &LogEntry::Meta { text: "1 s".into() });
        assert_eq!(
            s.read_log(&dir, "c"),
            vec![serde_json::json!({ "kind": "meta", "text": "1 s" })]
        );
        s.delete_log(&dir, "c");
        assert!(!s.has_log(&dir, "c"));
        let _ = fs::remove_dir_all(dir);
    }
}
