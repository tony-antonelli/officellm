use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Ứng dụng mở từ Finder/Dock không thừa hưởng PATH của shell, nên không thấy `claude`, `codex`,
/// `tectonic` cài qua Homebrew/npm. Lấy PATH từ shell đăng nhập của người dùng rồi gộp thêm các thư mục hay gặp.
pub fn fix_path_env() {
    let mut parts: Vec<String> = std::env::var("PATH").unwrap_or_default().split(':').filter(|s| !s.is_empty()).map(String::from).collect();
    if cfg!(unix) {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        if let Ok(out) = Command::new(&shell)
            .args(["-ilc", "printf '__OFFICELLM__%s__OFFICELLM__' \"$PATH\""])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(p) = s.split("__OFFICELLM__").nth(1) {
                for d in p.split(':').rev() {
                    if !d.is_empty() && !parts.iter().any(|x| x == d) {
                        parts.insert(0, d.to_string());
                    }
                }
            }
        }
        let home = dirs::home_dir().unwrap_or_default();
        for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            if !parts.iter().any(|x| x == d) {
                parts.push(d.to_string());
            }
        }
        for rel in [".local/bin", ".cargo/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"] {
            let d = home.join(rel).to_string_lossy().to_string();
            if !parts.iter().any(|x| *x == d) {
                parts.push(d);
            }
        }
    }
    std::env::set_var("PATH", parts.join(":"));
}

/// Tìm một chương trình trên PATH (đã sửa ở trên).
pub fn which(bin: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    for dir in path.split(':') {
        let p = Path::new(dir).join(bin);
        if p.is_file() {
            return Some(p);
        }
        #[cfg(windows)]
        {
            let pe = Path::new(dir).join(format!("{bin}.exe"));
            if pe.is_file() {
                return Some(pe);
            }
        }
    }
    None
}

pub fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let name = e.file_name();
        if name.to_string_lossy().starts_with(".DS_Store") {
            continue;
        }
        let from = e.path();
        let to = dst.join(&name);
        if e.file_type()?.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Tên thư mục an toàn từ tên dự án (giữ chữ có dấu, bỏ ký tự cấm trên các hệ điều hành).
pub fn safe_dir_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '-' } else { c })
        .collect();
    let s = s.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    if s.is_empty() { "Du-an".into() } else { s }
}

pub fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}
