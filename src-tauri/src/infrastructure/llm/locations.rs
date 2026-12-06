use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PACKAGES_KEY: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const CODEX_PACKAGE: &str = "OpenAI.Codex_";
const CODEX_PACKAGES: [&str; 2] = [CODEX_PACKAGE, "OpenAI.ChatGPT"];
const VSCODE_DIRS: [&str; 2] = ["Microsoft VS Code", "Microsoft VS Code Insiders"];
const VSCODE_MAC_APPS: [&str; 2] = [
    "Visual Studio Code.app",
    "Visual Studio Code - Insiders.app",
];
const VSCODE_LINUX_DIRS: [&str; 3] = [
    "/usr/share/code",
    "/usr/share/code-insiders",
    "/snap/code/current/usr/share/code",
];
const SHIM_DIR: &str = "copilot-shim";

pub(super) struct Roots {
    pub home: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub config: Option<PathBuf>,
    pub program_files: Vec<PathBuf>,
}

impl Roots {
    pub fn current() -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .or_else(dirs::home_dir);
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(dirs::data_local_dir);
        let program_files = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .fold(vec![], |mut out, p| {
                if !out.contains(&p) {
                    out.push(p);
                }
                out
            });
        Roots {
            home,
            local,
            config: dirs::config_dir(),
            program_files,
        }
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn starts_with_ci(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(prefix))
}

fn named(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    subdirs(dir)
        .into_iter()
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| starts_with_ci(n, prefix))
        })
        .collect()
}

pub(super) fn codex_windows(roots: &Roots, packages: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Some(p) = std::env::var_os("CODEX_CLI_PATH").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(p));
    }
    if let Some(local) = &roots.local {
        let bin = local.join("OpenAI").join("Codex").join("bin");
        out.push(bin.join("codex.exe"));
        for d in subdirs(&bin) {
            out.push(d.join("codex.exe"));
        }
        out.push(
            local
                .join("Programs")
                .join("OpenAI")
                .join("Codex")
                .join("bin")
                .join("codex.exe"),
        );
    }
    for root in packages {
        let res = root.join("app").join("resources");
        out.push(res.join("codex.exe"));
        out.push(res.join("bin").join("codex.exe"));
        out.push(res.join("codex-cli").join("bin").join("codex.exe"));
    }
    out
}

pub(super) fn copilot_windows(roots: &Roots) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Some(local) = &roots.local {
        let winget = local.join("Microsoft").join("WinGet");
        out.push(winget.join("Links").join("copilot.exe"));
        for d in named(&winget.join("Packages"), "GitHub.Copilot") {
            out.push(d.join("copilot.exe"));
        }
    }
    out
}

pub(super) fn vscode_shims(roots: &Roots) -> Vec<PathBuf> {
    let mut out = vec![];
    if cfg!(windows) {
        let bases = roots
            .local
            .iter()
            .map(|l| l.join("Programs"))
            .chain(roots.program_files.iter().cloned());
        for base in bases {
            for dir in VSCODE_DIRS {
                out.push(
                    base.join(dir)
                        .join("bin")
                        .join(SHIM_DIR)
                        .join("copilot.exe"),
                );
            }
        }
    } else if cfg!(target_os = "macos") {
        let bases = std::iter::once(PathBuf::from("/Applications"))
            .chain(roots.home.iter().map(|h| h.join("Applications")));
        for base in bases {
            for app in VSCODE_MAC_APPS {
                out.push(
                    base.join(app)
                        .join("Contents/Resources/app/bin")
                        .join(SHIM_DIR)
                        .join("copilot"),
                );
            }
        }
    } else {
        for dir in VSCODE_LINUX_DIRS {
            out.push(Path::new(dir).join("bin").join(SHIM_DIR).join("copilot"));
        }
    }
    out
}

pub(super) fn vscode_copilot_installed(roots: &Roots) -> bool {
    let extensions = roots
        .home
        .iter()
        .flat_map(|h| [".vscode", ".vscode-insiders"].map(|d| h.join(d).join("extensions")));
    let storage = roots.config.iter().flat_map(|c| {
        ["Code", "Code - Insiders"].map(|d| {
            c.join(d)
                .join("User")
                .join("globalStorage")
                .join("github.copilot-chat")
        })
    });
    extensions
        .into_iter()
        .any(|d| !named(&d, "github.copilot").is_empty())
        || storage.into_iter().any(|d| d.is_dir())
}

pub(super) fn needs_proof(p: &Path) -> bool {
    let in_store = p.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("WindowsApps")
    });
    let shim = p
        .parent()
        .and_then(|d| d.file_name())
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(SHIM_DIR));
    in_store || shim
}

fn reg(args: &[&str]) -> Option<String> {
    let out = super::super::system::quiet(Command::new("reg").args(args))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn reg_subkeys(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| starts_with_ci(l, "HKEY_"))
        .filter_map(|l| l.rsplit('\\').next())
        .map(str::to_string)
        .collect()
}

fn reg_value(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let l = l.trim_start();
        let rest = l.get(name.len()..).filter(|_| starts_with_ci(l, name))?;
        let (_, value) = rest
            .trim_start()
            .strip_prefix("REG_")?
            .split_once(char::is_whitespace)?;
        Some(value.trim().to_string()).filter(|v| !v.is_empty())
    })
}

fn package_roots(
    listing: &str,
    prefixes: &[&str],
    root_of: &dyn Fn(&str) -> Option<String>,
    store: &[PathBuf],
) -> Vec<PathBuf> {
    let mut out = vec![];
    for name in reg_subkeys(listing) {
        if !prefixes.iter().any(|p| starts_with_ci(&name, p)) {
            continue;
        }
        match root_of(&name) {
            Some(root) => out.push(PathBuf::from(root)),
            None => out.extend(store.iter().map(|s| s.join("WindowsApps").join(&name))),
        }
    }
    out
}

fn installed_packages(prefixes: &[&str], roots: &Roots) -> Vec<PathBuf> {
    if !cfg!(windows) {
        return vec![];
    }
    let Some(listing) = reg(&["query", PACKAGES_KEY]) else {
        return vec![];
    };
    let root_of = |name: &str| {
        reg(&[
            "query",
            &format!(r"{PACKAGES_KEY}\{name}"),
            "/v",
            "PackageRootFolder",
        ])
        .and_then(|t| reg_value(&t, "PackageRootFolder"))
    };
    package_roots(&listing, prefixes, &root_of, &roots.program_files)
}

pub(super) fn codex_packages(roots: &Roots) -> Vec<PathBuf> {
    installed_packages(&CODEX_PACKAGES, roots)
}

pub(super) fn codex_app_installed(roots: &Roots) -> bool {
    if !cfg!(windows) {
        return false;
    }
    roots
        .local
        .as_ref()
        .is_some_and(|l| l.join("OpenAI").join("Codex").is_dir())
        || !installed_packages(&[CODEX_PACKAGE], roots).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-loc-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn roots(base: &Path) -> Roots {
        Roots {
            home: Some(base.join("home")),
            local: Some(base.join("local")),
            config: Some(base.join("config")),
            program_files: vec![base.join("pf")],
        }
    }

    #[test]
    fn codex_paths_cover_the_desktop_app_copy_and_package() {
        let base = tmp("codex");
        let r = roots(&base);
        let bin = base.join("local/OpenAI/Codex/bin");
        std::fs::create_dir_all(bin.join("d0097be4feba73d0")).unwrap();
        let pkg = base.join("pf/WindowsApps/OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0");
        let got = codex_windows(&r, std::slice::from_ref(&pkg));
        for want in [
            bin.join("codex.exe"),
            bin.join("d0097be4feba73d0").join("codex.exe"),
            base.join("local/Programs/OpenAI/Codex/bin/codex.exe"),
            pkg.join("app").join("resources").join("codex.exe"),
        ] {
            assert!(got.contains(&want), "missing {}", want.display());
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn copilot_paths_cover_winget() {
        let base = tmp("copilot");
        let r = roots(&base);
        let pkg = base.join(
            "local/Microsoft/WinGet/Packages/GitHub.Copilot_Microsoft.Winget.Source_8wekyb3d8bbwe",
        );
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(base.join("local/Microsoft/WinGet/Packages/Other.Tool_x")).unwrap();
        let got = copilot_windows(&r);
        assert_eq!(
            got,
            vec![
                base.join("local/Microsoft/WinGet/Links/copilot.exe"),
                pkg.join("copilot.exe"),
            ]
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn vscode_copilot_is_seen_from_extension_or_storage() {
        let base = tmp("vscode");
        let r = roots(&base);
        assert!(!vscode_copilot_installed(&r));
        std::fs::create_dir_all(base.join("home/.vscode/extensions/github.copilot-chat-0.33.1"))
            .unwrap();
        assert!(vscode_copilot_installed(&r));
        std::fs::remove_dir_all(base.join("home")).unwrap();
        std::fs::create_dir_all(base.join("config/Code/User/globalStorage/github.copilot-chat"))
            .unwrap();
        assert!(vscode_copilot_installed(&r));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn store_and_shim_binaries_must_prove_they_run() {
        assert!(needs_proof(&PathBuf::from(
            "/x/WindowsApps/OpenAI.Codex_1/app/resources/codex.exe"
        )));
        assert!(needs_proof(&PathBuf::from(
            "/x/Microsoft VS Code/bin/copilot-shim/copilot.exe"
        )));
        assert!(!needs_proof(&PathBuf::from(
            "/x/OpenAI/Codex/bin/abc/codex.exe"
        )));
        assert!(!needs_proof(&PathBuf::from("/x/WinGet/Links/copilot.exe")));
    }

    #[test]
    fn package_roots_come_from_the_registry() {
        let listing = "\r\nHKEY_CURRENT_USER\\Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages\\Microsoft.WindowsCalculator_11.2405.2.0_x64__8wekyb3d8bbwe\r\nHKEY_CURRENT_USER\\Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages\\OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0\r\nHKEY_CURRENT_USER\\Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages\\openai.chatgpt-desktop_1.0.0.0_x64__2p2nqsd0c76g0\r\n";
        let value = "\r\nHKEY_CURRENT_USER\\...\\OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0\r\n    PackageRootFolder    REG_SZ    F:\\WindowsApps\\OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0\r\n\r\n";
        assert_eq!(
            reg_value(value, "PackageRootFolder").as_deref(),
            Some(r"F:\WindowsApps\OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0")
        );
        let root_of = |name: &str| {
            name.starts_with("OpenAI.Codex_")
                .then(|| reg_value(value, "PackageRootFolder"))
                .flatten()
        };
        let pf = PathBuf::from("PF");
        let got = package_roots(
            listing,
            &CODEX_PACKAGES,
            &root_of,
            std::slice::from_ref(&pf),
        );
        assert_eq!(
            got,
            vec![
                PathBuf::from(r"F:\WindowsApps\OpenAI.Codex_26.820.7780.0_x64__2p2nqsd0c76g0"),
                pf.join("WindowsApps")
                    .join("openai.chatgpt-desktop_1.0.0.0_x64__2p2nqsd0c76g0"),
            ]
        );
        assert!(package_roots(listing, &[CODEX_PACKAGE], &|_| None, &[]).is_empty());
    }
}
