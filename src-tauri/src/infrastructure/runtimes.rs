use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

static ROOT: OnceLock<PathBuf> = OnceLock::new();

const RELEASES: &str = "https://api.github.com/repos/openai/codex/releases/latest";
const LOGIN_HOSTS: [&str; 4] = [
    "https://auth.openai.com/",
    "https://claude.ai/",
    "https://claude.com/",
    "https://console.anthropic.com/",
];
const LOGIN_TIMEOUT: Duration = Duration::from_secs(600);

pub fn init(dir: PathBuf) {
    let _ = ROOT.set(dir);
}

pub fn root() -> Option<PathBuf> {
    ROOT.get().cloned()
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn managed(id: &str) -> Option<PathBuf> {
    let p = ROOT.get()?.join(id).join(exe(id));
    p.is_file().then_some(p)
}

fn target() -> Option<(String, &'static str)> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86_64" => "x86_64",
        _ => return None,
    };
    let (os, ext) = match std::env::consts::OS {
        "macos" => ("apple-darwin", ".tar.gz"),
        "linux" => ("unknown-linux-musl", ".tar.gz"),
        "windows" => ("pc-windows-msvc", ".exe.zip"),
        _ => return None,
    };
    Some((format!("codex-{arch}-{os}"), ext))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

fn fail(e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!("Không tải được: {}", "Download failed: {}", e))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .build()
        .into()
}

enum Pack {
    Raw,
    TarGz(String),
    Zip(String),
}

struct Source {
    version: String,
    url: String,
    sha256: String,
    size: u64,
    pack: Pack,
}

fn codex_source(http: &ureq::Agent) -> AppResult<Source> {
    let (stem, ext) = target().ok_or_else(unsupported)?;
    let release: Release = http
        .get(RELEASES)
        .header("user-agent", "OfficeLLM")
        .header("accept", "application/vnd.github+json")
        .call()
        .map_err(fail)?
        .body_mut()
        .read_json()
        .map_err(fail)?;
    let want = format!("{stem}{ext}");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == want)
        .ok_or_else(|| fail(format!("{want} not in {}", release.tag_name)))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_lowercase)
        .ok_or_else(|| fail("release has no checksum"))?;
    Ok(Source {
        version: release.tag_name,
        url: asset.browser_download_url,
        sha256,
        size: asset.size,
        pack: if ext == ".tar.gz" {
            Pack::TarGz(stem)
        } else {
            Pack::Zip(format!("{stem}.exe"))
        },
    })
}

const COPILOT_RELEASES: &str = "https://api.github.com/repos/github/copilot-cli/releases/latest";

fn copilot_source(http: &ureq::Agent) -> AppResult<Source> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return Err(unsupported()),
    };
    let musl = Path::new("/lib/libc.musl-x86_64.so.1").exists()
        || Path::new("/lib/libc.musl-aarch64.so.1").exists();
    let (os, ext) = match std::env::consts::OS {
        "macos" => ("darwin", ".tar.gz"),
        "linux" if musl => ("linuxmusl", ".tar.gz"),
        "linux" => ("linux", ".tar.gz"),
        "windows" => ("win32", ".zip"),
        _ => return Err(unsupported()),
    };
    let release: Release = http
        .get(COPILOT_RELEASES)
        .header("user-agent", "OfficeLLM")
        .header("accept", "application/vnd.github+json")
        .call()
        .map_err(fail)?
        .body_mut()
        .read_json()
        .map_err(fail)?;
    let want = format!("copilot-{os}-{arch}{ext}");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == want)
        .ok_or_else(|| fail(format!("{want} not in {}", release.tag_name)))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_lowercase)
        .ok_or_else(|| fail("release has no checksum"))?;
    Ok(Source {
        version: release.tag_name,
        url: asset.browser_download_url,
        sha256,
        size: asset.size,
        pack: if ext == ".zip" {
            Pack::Zip(exe("copilot"))
        } else {
            Pack::TarGz("copilot".into())
        },
    })
}

pub const OPENCODE_VERSION: &str = "v1.19.6";

fn opencode_asset() -> Option<(&'static str, &'static str, u64)> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "opencode-darwin-arm64.zip",
            "c0be3f34dde2fdcb31b25120f303c6ed5b69b828f16e5e0fbecff21a882adda1",
            64493115,
        ),
        ("macos", "x86_64") => (
            "opencode-darwin-x64-baseline.zip",
            "5f08d3f7d7555fdef8025f57aef89c5bc2448460827d4e225f815a308ce6976b",
            69315248,
        ),
        ("windows", "x86_64") => (
            "opencode-windows-x64-baseline.zip",
            "d4fc63f09bd14ee2308c05d34c231a8d09c3e945fd2e86ef4ea1a41b31dd1830",
            81943750,
        ),
        ("windows", "aarch64") => (
            "opencode-windows-arm64.zip",
            "dc72cf0cc9d5b434607e83efc4d172b19020bbc749842681fa195a4c051a4deb",
            75991503,
        ),
        ("linux", "x86_64") => (
            "opencode-linux-x64-baseline.tar.gz",
            "8443113b3f3dfebf8b0fa91c4377e5519a62b9231732d9344a5df001e4a852b3",
            79862500,
        ),
        ("linux", "aarch64") => (
            "opencode-linux-arm64.tar.gz",
            "5b68c1f4c5e75b4134e664cc8f36d634d64208d4fcfe5bcf3b48bab699c2dbac",
            78729407,
        ),
        _ => return None,
    })
}

fn opencode_source() -> AppResult<Source> {
    let (name, sha256, size) = opencode_asset().ok_or_else(unsupported)?;
    Ok(Source {
        version: OPENCODE_VERSION.into(),
        url: format!(
            "https://github.com/anomalyco/opencode/releases/download/{OPENCODE_VERSION}/{name}"
        ),
        sha256: sha256.into(),
        size,
        pack: if name.ends_with(".zip") {
            Pack::Zip(exe("opencode"))
        } else {
            Pack::TarGz("opencode".into())
        },
    })
}

pub const PANDOC_VERSION: &str = "3.14";

fn pandoc_asset() -> Option<(&'static str, &'static str, u64)> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "pandoc-3.14-arm64-macOS.zip",
            "58d6593884fec9d4424b641b92503c316d9c36decb2891ff8d73ae74dd3b6304",
            43712865,
        ),
        ("macos", "x86_64") => (
            "pandoc-3.14-x86_64-macOS.zip",
            "891708579061e7b1c1a6ce0df30ebb3cb2b6d0ca045ed3c8554ab830c1e0c270",
            27490795,
        ),
        ("windows", _) => (
            "pandoc-3.14-windows-x86_64.zip",
            "0144b96e8c7b023fd382ec5ef5bdc475e873f1019d6fa72502492df2c9a94a3b",
            43614099,
        ),
        ("linux", "x86_64") => (
            "pandoc-3.14-linux-amd64.tar.gz",
            "c5f4720cdefb3f7bdc5d07202ef579feef0d1370773c873804dd8fdaa8c4f1b8",
            36635549,
        ),
        ("linux", "aarch64") => (
            "pandoc-3.14-linux-arm64.tar.gz",
            "c692f3d78a415741bbbac4cdbbbe26fa7edca1f43d2301b982fbf4009cc8cf7f",
            39208196,
        ),
        _ => return None,
    })
}

fn pandoc_source() -> AppResult<Source> {
    let (name, sha256, size) = pandoc_asset().ok_or_else(unsupported)?;
    Ok(Source {
        version: PANDOC_VERSION.into(),
        url: format!("https://github.com/jgm/pandoc/releases/download/{PANDOC_VERSION}/{name}"),
        sha256: sha256.into(),
        size,
        pack: if name.ends_with(".zip") {
            Pack::Zip(exe("pandoc"))
        } else {
            Pack::TarGz("pandoc".into())
        },
    })
}

pub fn installed_version(id: &str) -> Option<String> {
    let v = std::fs::read_to_string(ROOT.get()?.join(id).join("version")).ok()?;
    Some(v.trim().to_string())
}

const CLAUDE_BASE: &str = "https://downloads.claude.ai/claude-code-releases";

fn claude_platform() -> Option<String> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return None,
    };
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "win32",
        _ => return None,
    };
    let musl = os == "linux"
        && (Path::new("/lib/libc.musl-x86_64.so.1").exists()
            || Path::new("/lib/libc.musl-aarch64.so.1").exists());
    Some(format!("{os}-{arch}{}", if musl { "-musl" } else { "" }))
}

#[derive(Deserialize)]
struct Manifest {
    platforms: std::collections::HashMap<String, ManifestEntry>,
}

#[derive(Deserialize)]
struct ManifestEntry {
    checksum: String,
    size: u64,
    binary: Option<String>,
}

fn claude_source(http: &ureq::Agent) -> AppResult<Source> {
    let platform = claude_platform().ok_or_else(unsupported)?;
    let version = http
        .get(&format!("{CLAUDE_BASE}/latest"))
        .call()
        .map_err(fail)?
        .body_mut()
        .read_to_string()
        .map_err(fail)?
        .trim()
        .to_string();
    if version.is_empty()
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(fail("bad version"));
    }
    let manifest: Manifest = http
        .get(&format!("{CLAUDE_BASE}/{version}/manifest.json"))
        .call()
        .map_err(fail)?
        .body_mut()
        .read_json()
        .map_err(fail)?;
    let entry = manifest.platforms.get(&platform).ok_or_else(unsupported)?;
    let binary = entry.binary.clone().unwrap_or_else(|| exe("claude"));
    Ok(Source {
        url: format!("{CLAUDE_BASE}/{version}/{platform}/{binary}"),
        sha256: entry.checksum.to_lowercase(),
        size: entry.size,
        version,
        pack: Pack::Raw,
    })
}

fn unsupported() -> AppError {
    AppError::msg(tr!(
        "Máy này chưa có bản phù hợp.",
        "There is no build for this computer."
    ))
}

pub fn install(id: &str, progress: &dyn Fn(Progress)) -> AppResult<PathBuf> {
    let root = ROOT.get().ok_or_else(|| fail("no data dir"))?.join(id);
    let step = |stage: &str, done: u64, total: u64| {
        progress(Progress {
            id: id.into(),
            stage: stage.into(),
            done,
            total,
        })
    };
    step("resolve", 0, 0);
    let http = agent();
    let src = match id {
        "codex" => codex_source(&http)?,
        "claude" => claude_source(&http)?,
        "copilot" => copilot_source(&http)?,
        "opencode" => opencode_source()?,
        "pandoc" => pandoc_source()?,
        _ => return Err(unsupported()),
    };
    std::fs::create_dir_all(&root).map_err(fail)?;
    let download = root.join("download.part");
    {
        let mut res = http
            .get(&src.url)
            .header("user-agent", "OfficeLLM")
            .call()
            .map_err(fail)?;
        let mut body = res.body_mut().with_config().limit(1 << 32).reader();
        let mut out = std::fs::File::create(&download).map_err(fail)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 1 << 16];
        let (mut done, mut last) = (0u64, Instant::now());
        loop {
            let n = body.read(&mut buf).map_err(fail)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(fail)?;
            done += n as u64;
            if last.elapsed() > Duration::from_millis(150) {
                step("download", done, src.size);
                last = Instant::now();
            }
        }
        step("download", done, src.size);
        if hex(&hash.finalize()) != src.sha256 {
            let _ = std::fs::remove_file(&download);
            return Err(fail("checksum mismatch"));
        }
    }
    step("extract", 0, 0);
    let staged = root.join(exe(&format!("{id}.new")));
    match &src.pack {
        Pack::Raw => std::fs::rename(&download, &staged).map_err(fail)?,
        Pack::TarGz(name) => extract_tar(&download, name, &staged)?,
        Pack::Zip(name) => extract_zip(&download, name, &staged)?,
    }
    let _ = std::fs::remove_file(&download);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    let dest = root.join(exe(id));
    replace(&staged, &dest)?;
    let _ = std::fs::write(root.join("version"), &src.version);
    step("done", 1, 1);
    Ok(dest)
}

fn replace(from: &Path, to: &Path) -> AppResult<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if tries < 40 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(fail(e)),
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn extract_tar(archive: &Path, name: &str, to: &Path) -> AppResult<()> {
    let file = std::fs::File::open(archive).map_err(fail)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in tar.entries().map_err(fail)? {
        let mut e = entry.map_err(fail)?;
        let file_name = e
            .path()
            .map_err(fail)?
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if file_name == name {
            let mut out = std::fs::File::create(to).map_err(fail)?;
            std::io::copy(&mut e, &mut out).map_err(fail)?;
            return Ok(());
        }
    }
    Err(fail("binary not found in archive"))
}

fn extract_zip(archive: &Path, name: &str, to: &Path) -> AppResult<()> {
    let file = std::fs::File::open(archive).map_err(fail)?;
    let mut zip = zip::ZipArchive::new(file).map_err(fail)?;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(fail)?;
        let file_name = e
            .name()
            .map_err(fail)?
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        if file_name == name {
            let mut out = std::fs::File::create(to).map_err(fail)?;
            std::io::copy(&mut e, &mut out).map_err(fail)?;
            return Ok(());
        }
    }
    Err(fail("binary not found in archive"))
}

fn copilot_logged_in() -> bool {
    if ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
    {
        return true;
    }
    let home = std::env::var_os("COPILOT_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".copilot"))
        });
    let Some(text) = home.and_then(|h| std::fs::read_to_string(h.join("config.json")).ok()) else {
        return false;
    };
    text.find("\"loggedInUsers\"")
        .and_then(|at| text[at..].find('[').map(|b| at + b + 1))
        .and_then(|from| text[from..].trim_start().chars().next())
        .is_some_and(|c| c != ']')
}

pub fn logged_in(id: &str, bin: &Path) -> bool {
    if id == "copilot" {
        return copilot_logged_in();
    }
    let args: &[&str] = if id == "claude" {
        &["auth", "status", "--json"]
    } else {
        &["login", "status"]
    };
    let out = super::system::command(bin)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if id == "claude" => serde_json::from_slice::<serde_json::Value>(&o.stdout)
            .ok()
            .and_then(|v| v.get("loggedIn").and_then(|b| b.as_bool()))
            .unwrap_or(false),
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
}

pub fn login(id: &str, bin: &Path, open: &dyn Fn(&str)) -> AppResult<()> {
    let args: &[&str] = match id {
        "claude" => &["auth", "login", "--claudeai"],
        "copilot" => &["login", "--web-flow"],
        _ => &["login"],
    };
    let mut child = super::system::command(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AppError::msg(e.to_string()))?;
    let mut opened = false;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let readers: Vec<Box<dyn Read + Send>> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for r in readers {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(r).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
    }
    let start = Instant::now();
    loop {
        while let Ok(line) = rx.try_recv() {
            if !opened {
                if let Some(url) = line
                    .split_whitespace()
                    .find(|w| LOGIN_HOSTS.iter().any(|h| w.starts_with(h)))
                {
                    open(url);
                    opened = true;
                }
            }
        }
        if let Some(status) = child.try_wait().map_err(|e| AppError::msg(e.to_string()))? {
            return if status.success() && logged_in(id, bin) {
                Ok(())
            } else {
                Err(AppError::msg(tr!(
                    "Chưa đăng nhập xong. Hãy thử lại.",
                    "Sign-in did not finish. Please try again."
                )))
            };
        }
        if start.elapsed() > LOGIN_TIMEOUT {
            let _ = child.kill();
            return Err(AppError::msg(tr!(
                "Hết thời gian chờ đăng nhập.",
                "Sign-in timed out."
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn installs_codex_from_github() {
        let dir = std::env::temp_dir().join(format!("officellm-rt-{}", std::process::id()));
        init(dir.clone());
        let bin = install("codex", &|_| {}).unwrap();
        assert_eq!(managed("codex"), Some(bin.clone()));
        let out = std::process::Command::new(&bin)
            .arg("--version")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("codex-cli"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore]
    fn installs_claude_from_official_downloads() {
        let dir = std::env::temp_dir().join(format!("officellm-rtc-{}", std::process::id()));
        init(dir.clone());
        let bin = install("claude", &|_| {}).unwrap();
        let out = std::process::Command::new(&bin)
            .arg("--version")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("Claude Code"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
