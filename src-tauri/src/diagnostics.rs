use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const KEEP: usize = 500;
const FIELD_MAX: usize = 8000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ErrorEntry {
    pub at: u64,
    pub last: u64,
    pub count: u32,
    pub source: String,
    pub message: String,
    pub detail: String,
    pub version: String,
    pub os: String,
}

impl Default for ErrorEntry {
    fn default() -> Self {
        Self {
            at: 0,
            last: 0,
            count: 1,
            source: String::new(),
            message: String::new(),
            detail: String::new(),
            version: String::new(),
            os: String::new(),
        }
    }
}

struct Log {
    file: Option<PathBuf>,
    entries: VecDeque<ErrorEntry>,
}

fn log() -> &'static Mutex<Log> {
    static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
    LOG.get_or_init(|| {
        Mutex::new(Log {
            file: None,
            entries: VecDeque::new(),
        })
    })
}

fn clip(s: &str) -> String {
    crate::shared::head(s, FIELD_MAX)
}

fn load(file: &Path) -> VecDeque<ErrorEntry> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return VecDeque::new();
    };
    let mut out: VecDeque<ErrorEntry> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    while out.len() > KEEP {
        out.pop_front();
    }
    out
}

fn save(file: &Path, entries: &VecDeque<ErrorEntry>) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut text = String::new();
    for e in entries {
        if let Ok(line) = serde_json::to_string(e) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    let tmp = file.with_extension("jsonl.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

pub fn init(file: PathBuf) {
    let mut l = log().lock().unwrap_or_else(|e| e.into_inner());
    let mut loaded = load(&file);
    loaded.extend(l.entries.drain(..));
    while loaded.len() > KEEP {
        loaded.pop_front();
    }
    l.entries = loaded;
    l.file = Some(file);
}

pub fn file() -> Option<PathBuf> {
    log().lock().unwrap_or_else(|e| e.into_inner()).file.clone()
}

pub fn record(source: &str, message: &str, detail: &str) {
    let now = crate::shared::now_ms();
    let entry = ErrorEntry {
        at: now,
        last: now,
        count: 1,
        source: clip(source),
        message: clip(message),
        detail: clip(detail),
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    };
    let mut l = log().lock().unwrap_or_else(|e| e.into_inner());
    let same = l.entries.back_mut().filter(|b| {
        b.source == entry.source && b.message == entry.message && b.detail == entry.detail
    });
    match same {
        Some(b) => {
            b.last = now;
            b.count = b.count.saturating_add(1);
        }
        None => {
            l.entries.push_back(entry);
            while l.entries.len() > KEEP {
                l.entries.pop_front();
            }
        }
    }
    if let Some(f) = l.file.clone() {
        save(&f, &l.entries);
    }
}

pub fn list() -> Vec<ErrorEntry> {
    let l = log().lock().unwrap_or_else(|e| e.into_inner());
    l.entries.iter().rev().cloned().collect()
}

pub fn clear() {
    let mut l = log().lock().unwrap_or_else(|e| e.into_inner());
    l.entries.clear();
    if let Some(f) = l.file.clone() {
        let _ = std::fs::remove_file(f);
    }
}

pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        record(
            "panic",
            &message,
            &format!("{place} (thread {thread})\n{backtrace}"),
        );
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_merges_repeats_and_persists() {
        let dir = std::env::temp_dir().join(format!("officellm-diag-{}", crate::shared::new_id()));
        let file = dir.join("errors.jsonl");
        init(file.clone());
        clear();
        record("sync", "boom", "a");
        record("sync", "boom", "a");
        record("ui", "other", "");
        let all = list();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].source, "ui");
        assert_eq!(all[1].count, 2);
        let back = load(&file);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].count, 2);
        clear();
        assert!(list().is_empty());
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
