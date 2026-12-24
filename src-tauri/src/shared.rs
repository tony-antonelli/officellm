use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_language(code: &str) {
    ENGLISH.store(code.eq_ignore_ascii_case("en"), Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn language() -> &'static str {
    if english() {
        "en"
    } else {
        "vi"
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn safe_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    if s.is_empty() {
        "Du-an".into()
    } else {
        s
    }
}

pub fn tail(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

pub fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_name_cases() {
        let cases = [
            ("Đồ án: A/B", "Đồ án- A-B"),
            ("  ", "Du-an"),
            ("..x..", "x"),
        ];
        for (input, want) in cases {
            assert_eq!(safe_name(input), want, "input {input:?}");
        }
    }

    #[test]
    fn tail_head() {
        assert_eq!(tail("abcdef", 2), "ef");
        assert_eq!(tail("ab", 5), "ab");
        assert_eq!(head("ạbc", 1), "ạ");
    }
}

pub fn file_gate(dir: &std::path::Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    static GATES: std::sync::OnceLock<
        std::sync::Mutex<
            std::collections::HashMap<std::path::PathBuf, std::sync::Arc<std::sync::Mutex<()>>>,
        >,
    > = std::sync::OnceLock::new();
    GATES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(dir.to_path_buf())
        .or_default()
        .clone()
}
