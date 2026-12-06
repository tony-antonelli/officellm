use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::runtimes::{self, Progress};
use crate::error::{AppError, AppResult};

const DIR: &str = "reels";
const CFT: &str =
    "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub ffmpeg: Option<PathBuf>,
    pub chrome: Option<PathBuf>,
    pub ffmpeg_managed: bool,
    pub chrome_managed: bool,
    pub can_install: bool,
}

fn base() -> Option<PathBuf> {
    runtimes::root().map(|r| r.join(DIR))
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn find_named(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_file() && p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
        if p.is_dir() && depth > 0 {
            if let Some(f) = find_named(&p, name, depth - 1) {
                return Some(f);
            }
        }
    }
    None
}

fn managed(id: &str, bin: &str) -> Option<PathBuf> {
    find_named(&base()?.join(id), &exe(bin), 3)
}

fn on_path(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if cfg!(windows) {
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            dirs.push(home.join("scoop").join("shims"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            let pkgs = local.join("Microsoft").join("WinGet").join("Packages");
            for e in std::fs::read_dir(&pkgs).into_iter().flatten().flatten() {
                if e.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains("ffmpeg")
                {
                    if let Some(parent) = find_named(&e.path(), &exe(name), 3)
                        .and_then(|f| f.parent().map(Path::to_path_buf))
                    {
                        dirs.push(parent);
                    }
                }
            }
        }
    }
    dirs.into_iter()
        .map(|d| d.join(exe(name)))
        .find(|p| p.is_file())
}

fn system_chrome() -> Option<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        list.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
        list.push("/Applications/Chromium.app/Contents/MacOS/Chromium".into());
        list.push("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge".into());
        list.push("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser".into());
        list.push("/Applications/Google Chrome Beta.app/Contents/MacOS/Google Chrome Beta".into());
        list.push(
            "/Applications/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary".into(),
        );
    } else if cfg!(windows) {
        for v in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(b) = std::env::var_os(v) {
                let b = PathBuf::from(b);
                list.push(b.join("Google\\Chrome\\Application\\chrome.exe"));
                list.push(b.join("Microsoft\\Edge\\Application\\msedge.exe"));
                list.push(b.join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
            }
        }
    } else {
        for n in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "brave-browser",
        ] {
            if let Some(p) = on_path(n) {
                list.push(p);
            }
        }
    }
    list.into_iter().find(|p| p.is_file())
}

pub fn locate() -> Tools {
    let mf = managed("ffmpeg", "ffmpeg");
    let mc = managed("chrome", "chrome-headless-shell");
    Tools {
        ffmpeg_managed: mf.is_some(),
        chrome_managed: mc.is_some(),
        ffmpeg: mf.or_else(|| on_path("ffmpeg")),
        chrome: mc.or_else(system_chrome),
        can_install: ffmpeg_url().is_some() && cft_platform().is_some(),
    }
}

fn ffmpeg_url() -> Option<String> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => return None,
    };
    match std::env::consts::OS {
        "macos" | "linux" => Some(format!(
            "https://ffmpeg.martin-riedl.de/redirect/latest/{}/{arch}/release/ffmpeg.zip",
            if cfg!(target_os = "macos") { "macos" } else { "linux" }
        )),
        "windows" if arch == "amd64" => Some(
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
                .into(),
        ),
        _ => None,
    }
}

fn cft_platform() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "mac-arm64",
        ("macos", "x86_64") => "mac-x64",
        ("linux", "x86_64") => "linux64",
        ("windows", "x86_64") => "win64",
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Cft {
    channels: std::collections::HashMap<String, Channel>,
}

#[derive(Deserialize)]
struct Channel {
    downloads: std::collections::HashMap<String, Vec<Download>>,
}

#[derive(Deserialize)]
struct Download {
    platform: String,
    url: String,
}

fn fail(e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!("Không tải được: {}", "Download failed: {}", e))
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn chrome_url(http: &ureq::Agent) -> AppResult<String> {
    let platform = cft_platform().ok_or_else(|| fail("platform"))?;
    let cft: Cft = http
        .get(CFT)
        .call()
        .map_err(fail)?
        .body_mut()
        .read_json()
        .map_err(fail)?;
    cft.channels
        .get("Stable")
        .and_then(|c| c.downloads.get("chrome-headless-shell"))
        .and_then(|l| l.iter().find(|d| d.platform == platform))
        .map(|d| d.url.clone())
        .ok_or_else(|| fail("chrome-headless-shell"))
}

fn download(
    http: &ureq::Agent,
    url: &str,
    to: &Path,
    id: &str,
    progress: &dyn Fn(Progress),
) -> AppResult<()> {
    let mut res = http
        .get(url)
        .header("user-agent", "OfficeLLM")
        .call()
        .map_err(fail)?;
    let total = res
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = res.body_mut().with_config().limit(1 << 32).reader();
    let mut out = std::fs::File::create(to).map_err(fail)?;
    let mut buf = vec![0u8; 1 << 16];
    let (mut done, mut last) = (0u64, Instant::now());
    loop {
        let n = body.read(&mut buf).map_err(fail)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(fail)?;
        done += n as u64;
        if last.elapsed() > Duration::from_millis(150) {
            progress(Progress {
                id: id.into(),
                stage: "download".into(),
                done,
                total,
            });
            last = Instant::now();
        }
    }
    Ok(())
}

fn unzip(archive: &Path, dest: &Path) -> AppResult<()> {
    let file = std::fs::File::open(archive).map_err(fail)?;
    let mut zip = zip::ZipArchive::new(file).map_err(fail)?;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(fail)?;
        let Some(rel) = e.enclosed_name() else {
            continue;
        };
        let path = dest.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&path).map_err(fail)?;
            continue;
        }
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(fail)?;
        }
        let mut out = std::fs::File::create(&path).map_err(fail)?;
        std::io::copy(&mut e, &mut out).map_err(fail)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = e.unix_mode().unwrap_or(0o644) | 0o600;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode & 0o7777));
        }
    }
    Ok(())
}

fn install_one(
    http: &ureq::Agent,
    id: &str,
    url: &str,
    bin: &str,
    progress: &dyn Fn(Progress),
) -> AppResult<()> {
    let root = base().ok_or_else(|| fail("no data dir"))?;
    std::fs::create_dir_all(&root).map_err(fail)?;
    let part = root.join(format!("{id}.zip.part"));
    download(http, url, &part, id, progress)?;
    progress(Progress {
        id: id.into(),
        stage: "extract".into(),
        done: 0,
        total: 0,
    });
    let staged = root.join(format!("{id}.new"));
    if staged.exists() {
        std::fs::remove_dir_all(&staged).map_err(fail)?;
    }
    std::fs::create_dir_all(&staged).map_err(fail)?;
    let unpacked = unzip(&part, &staged);
    let _ = std::fs::remove_file(&part);
    unpacked?;
    let found = find_named(&staged, &exe(bin), 3).ok_or_else(|| fail("binary not found"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&found, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&staged)
            .output();
    }
    let dest = root.join(id);
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(fail)?;
    }
    std::fs::rename(&staged, &dest).map_err(fail)?;
    Ok(())
}

pub fn install(progress: &dyn Fn(Progress)) -> AppResult<Tools> {
    let http = http();
    let now = locate();
    if now.ffmpeg.is_none() {
        let url = ffmpeg_url().ok_or_else(|| fail("ffmpeg"))?;
        install_one(&http, "ffmpeg", &url, "ffmpeg", progress)?;
    }
    if now.chrome.is_none() {
        let url = chrome_url(&http)?;
        install_one(&http, "chrome", &url, "chrome-headless-shell", progress)?;
    }
    progress(Progress {
        id: "reels".into(),
        stage: "done".into(),
        done: 1,
        total: 1,
    });
    Ok(locate())
}
