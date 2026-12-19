use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::domain::catalog::{FolderMap, MapNode};

pub fn fix_path_env() {
    let mut parts = path_dirs();
    let mut add = |d: PathBuf, front: bool| {
        if !d.as_os_str().is_empty() && !parts.contains(&d) {
            if front {
                parts.insert(0, d);
            } else {
                parts.push(d);
            }
        }
    };
    let home = dirs::home_dir().unwrap_or_default();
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
                    add(PathBuf::from(d), true);
                }
            }
        }
        for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            add(PathBuf::from(d), false);
        }
        for rel in [
            ".local/bin",
            ".cargo/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
        ] {
            add(home.join(rel), false);
        }
    }
    if cfg!(windows) {
        for d in registry_path() {
            add(d, false);
        }
        add(home.join(".local").join("bin"), false);
        add(home.join(".bun").join("bin"), false);
        add(home.join(".cargo").join("bin"), false);
        if let Some(d) = dirs::data_dir() {
            add(d.join("npm"), false);
        }
        if let Some(d) = dirs::data_local_dir() {
            add(d.join("Volta").join("bin"), false);
            add(d.join("Microsoft").join("WinGet").join("Links"), false);
            add(d.join("pnpm"), false);
        }
        if let Some(d) = std::env::var_os("ProgramFiles") {
            add(PathBuf::from(d).join("nodejs"), false);
        }
    }
    if let Some(dir) = bundled_dir() {
        parts.retain(|d| d != &dir);
        parts.insert(0, dir);
    }
    if let Ok(joined) = std::env::join_paths(&parts) {
        std::env::set_var("PATH", joined);
    }
}

fn bundled_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let names = names_for("tectonic");
    names.iter().any(|n| dir.join(n).is_file()).then_some(dir)
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| !d.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

const WINDOWS_ENV_KEYS: [&str; 2] = [
    r"HKCU\Environment",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
];

fn registry_path() -> Vec<PathBuf> {
    let mut out = vec![];
    for key in WINDOWS_ENV_KEYS {
        let Ok(o) = quiet(Command::new("reg").args(["query", key, "/v", "Path"]))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        out.extend(parse_reg_path(&String::from_utf8_lossy(&o.stdout)));
    }
    out
}

fn parse_reg_path(text: &str) -> Vec<PathBuf> {
    let Some(value) = text.lines().find_map(|l| {
        let l = l.trim_start();
        l.get(..4)
            .filter(|h| h.eq_ignore_ascii_case("path"))
            .and_then(|_| l.split_once("REG_"))
            .and_then(|(_, rest)| rest.split_once(char::is_whitespace))
            .map(|(_, v)| v.trim().to_string())
    }) else {
        return vec![];
    };
    value
        .split(';')
        .map(|d| expand_env(d.trim()))
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let name = &after[..j];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

const RUNNABLE: [&str; 4] = [".exe", ".cmd", ".bat", ".com"];

fn names_for(bin: &str) -> Vec<String> {
    if !cfg!(windows) || Path::new(bin).extension().is_some() {
        return vec![bin.to_string()];
    }
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let mut names: Vec<String> = exts
        .split(';')
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| RUNNABLE.contains(&e.as_str()))
        .map(|e| format!("{bin}{e}"))
        .collect();
    if names.is_empty() {
        names = RUNNABLE.iter().map(|e| format!("{bin}{e}")).collect();
    }
    names
}

pub fn which_all(bin: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let mut seen = std::collections::HashSet::new();
    let names = names_for(bin);
    for dir in path_dirs() {
        for name in &names {
            let p = dir.join(name);
            if p.is_file() && seen.insert(std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone())) {
                out.push(p);
            }
        }
    }
    out
}

pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

pub fn command(bin: &Path) -> Command {
    let mut cmd = match shim_target(bin) {
        Some((program, script)) => {
            let mut c = Command::new(program);
            c.args(script);
            c
        }
        None => Command::new(bin),
    };
    quiet(&mut cmd);
    cmd
}

fn shim_target(bin: &Path) -> Option<(PathBuf, Option<PathBuf>)> {
    let ext = bin.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "cmd" && ext != "bat" {
        return None;
    }
    let dir = bin.parent()?;
    let target = shim_script(&std::fs::read_to_string(bin).ok()?, dir)?;
    let kind = target.extension()?.to_str()?.to_ascii_lowercase();
    if kind == "exe" {
        return Some((target, None));
    }
    let local = dir.join("node.exe");
    let node = if local.is_file() {
        local
    } else {
        which("node")?
    };
    Some((node, Some(target)))
}

fn shim_script(text: &str, dir: &Path) -> Option<PathBuf> {
    text.split('"')
        .filter_map(|s| {
            s.strip_prefix("%dp0%\\")
                .or_else(|| s.strip_prefix("%~dp0\\"))
                .or_else(|| s.strip_prefix("%~dp0"))
        })
        .map(|rel| {
            rel.split('\\')
                .filter(|c| !c.is_empty())
                .fold(dir.to_path_buf(), |p, c| p.join(c))
        })
        .rfind(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "js" | "mjs" | "cjs" | "exe"))
                && p.file_stem().is_some_and(|s| s != "node")
                && p.is_file()
        })
}

pub fn version_key(text: &str) -> Vec<u64> {
    let start = text.find(|c: char| c.is_ascii_digit());
    let Some(start) = start else { return vec![] };
    text[start..]
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .next()
        .unwrap_or("")
        .split('.')
        .filter_map(|p| p.parse().ok())
        .collect()
}

pub fn which(bin: &str) -> Option<PathBuf> {
    which_all(bin).into_iter().next()
}

pub fn version_of(bin: &Path) -> String {
    command(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

pub fn computer_name() -> String {
    let shown = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !name.is_empty()).then_some(name)
    };
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "macos") {
        shown("/usr/sbin/scutil", &["--get", "ComputerName"])
    } else {
        shown("hostname", &[])
    };
    name.filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "OfficeLLM".into())
}

pub fn default_projects_dir() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default())
        .join("OfficeLLM")
}

pub fn local_time_label() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let name = e.file_name();
        if name.to_string_lossy() == ".DS_Store" {
            continue;
        }
        let (from, to) = (e.path(), dst.join(&name));
        if e.file_type()?.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

pub fn walk_files(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with('.') || n == "build" || n == "node_modules" {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            out.extend(walk_files(&p, extensions));
        } else if p
            .extension()
            .map(|x| extensions.iter().any(|w| x.eq_ignore_ascii_case(w)))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
    out
}

const MAP_SKIP: [&str; 7] = [
    "build",
    "node_modules",
    "target",
    "dist",
    "vendor",
    "__pycache__",
    "venv",
];

const KEY_FILES: [&str; 12] = [
    "main.tex",
    "package.json",
    "cargo.toml",
    "go.mod",
    "pyproject.toml",
    "setup.py",
    "pom.xml",
    "build.gradle",
    "makefile",
    "dockerfile",
    "index.md",
    "main.typ",
];

const KEY_PER_DIR: usize = 3;

fn is_key_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("readme") || KEY_FILES.contains(&n.as_str())
}

struct MapScan {
    nodes: Vec<MapNode>,
    budget: usize,
    truncated: bool,
    max_depth: usize,
}

impl MapScan {
    fn visit(&mut self, dir: &Path, name: String, depth: usize) -> usize {
        let at = (depth <= self.max_depth).then(|| {
            self.nodes.push(MapNode {
                name,
                depth,
                ..Default::default()
            });
            self.nodes.len() - 1
        });
        let mut entries: Vec<_> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.flatten().collect(),
            Err(_) => return 0,
        };
        entries.sort_by_key(|e| e.file_name());
        let mut files = 0;
        let mut key = vec![];
        let mut dirs = vec![];
        for e in entries {
            if self.budget == 0 {
                self.truncated = true;
                break;
            }
            self.budget -= 1;
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !MAP_SKIP.contains(&n.to_ascii_lowercase().as_str()) {
                        dirs.push((e.path(), n));
                    }
                }
                Ok(t) if t.is_file() => {
                    files += 1;
                    if is_key_file(&n) {
                        key.push(n);
                    }
                }
                _ => {}
            }
        }
        for (p, n) in dirs {
            files += self.visit(&p, n, depth + 1);
        }
        key.sort_by_key(|n: &String| !n.to_ascii_lowercase().starts_with("readme"));
        key.truncate(KEY_PER_DIR);
        if let Some(i) = at {
            self.nodes[i].files = files;
            self.nodes[i].key = key;
        }
        files
    }
}

fn git_files(root: &Path, skip: &[&str]) -> Option<Vec<PathBuf>> {
    if !root.join(".git").exists() {
        return None;
    }
    let out = quiet(&mut Command::new("git"))
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-co", "--exclude-standard", "-z"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let mut files: Vec<PathBuf> = out
        .stdout
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .map(|r| PathBuf::from(String::from_utf8_lossy(r).as_ref()))
        .filter(|rel| {
            rel.components().all(|c| {
                let n = c.as_os_str().to_string_lossy().to_ascii_lowercase();
                !n.starts_with('.') && !skip.contains(&n.as_str())
            })
        })
        .map(|rel| root.join(rel))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    Some(files)
}

pub fn project_files(root: &Path, skip: &[&str], limit: usize) -> (Vec<PathBuf>, bool) {
    if let Some(mut files) = git_files(root, skip) {
        let full = files.len() > limit;
        files.truncate(limit);
        return (files, full);
    }
    fn walk(dir: &Path, skip: &[&str], limit: usize, out: &mut Vec<PathBuf>, full: &mut bool) {
        let mut entries: Vec<_> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.flatten().collect(),
            Err(_) => return,
        };
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if out.len() >= limit {
                *full = true;
                return;
            }
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !skip.contains(&n.to_ascii_lowercase().as_str()) {
                        walk(&e.path(), skip, limit, out, full);
                    }
                }
                Ok(t) if t.is_file() => out.push(e.path()),
                _ => {}
            }
        }
    }
    let mut out = vec![];
    let mut full = false;
    walk(root, skip, limit, &mut out, &mut full);
    (out, full)
}

pub const TEXT_EXTENSIONS: [&str; 36] = [
    "md", "markdown", "txt", "rst", "tex", "bib", "csv", "tsv", "json", "yaml", "yml", "toml",
    "ini", "html", "go", "rs", "ts", "tsx", "js", "jsx", "py", "java", "kt", "swift", "dart", "cs",
    "c", "h", "cpp", "hpp", "sql", "sh", "proto", "rb", "php", "typ",
];

pub fn text_files(root: &Path, limit: usize) -> Vec<PathBuf> {
    let (files, _) = project_files(root, &MAP_SKIP, limit * 4);
    files
        .into_iter()
        .filter(|p| {
            p.extension()
                .map(|x| TEXT_EXTENSIONS.iter().any(|w| x.eq_ignore_ascii_case(w)))
                .unwrap_or(false)
                && !p.to_string_lossy().ends_with(".min.js")
        })
        .take(limit)
        .collect()
}

pub fn find_documents(root: &Path, limit: usize) -> Vec<PathBuf> {
    fn walk(dir: &Path, limit: usize, budget: &mut usize, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.flatten().collect(),
            Err(_) => return,
        };
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = vec![];
        for e in entries {
            if out.len() >= limit || *budget == 0 {
                return;
            }
            *budget -= 1;
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !MAP_SKIP.contains(&n.to_ascii_lowercase().as_str()) {
                        dirs.push(e.path());
                    }
                }
                Ok(t) if t.is_file() && super::doc_text::is_document(&e.path()) => {
                    out.push(e.path())
                }
                _ => {}
            }
        }
        for d in dirs {
            walk(&d, limit, budget, out);
        }
    }
    let mut out = vec![];
    let mut budget = 20_000;
    walk(root, limit, &mut budget, &mut out);
    out
}

fn map_from_list(root: &Path, files: &[PathBuf], max_depth: usize, truncated: bool) -> FolderMap {
    let mut nodes: Vec<MapNode> = vec![MapNode::default()];
    let mut paths: Vec<Vec<String>> = vec![vec![]];
    let mut index: std::collections::HashMap<Vec<String>, usize> = Default::default();
    index.insert(vec![], 0);
    for f in files {
        let Ok(rel) = f.strip_prefix(root) else {
            continue;
        };
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect();
        let Some((name, dirs)) = parts.split_last() else {
            continue;
        };
        nodes[0].files += 1;
        if dirs.is_empty() && is_key_file(name) {
            nodes[0].key.push(name.clone());
        }
        for d in 1..=dirs.len().min(max_depth) {
            let key = dirs[..d].to_vec();
            let i = *index.entry(key.clone()).or_insert_with(|| {
                nodes.push(MapNode {
                    name: dirs[d - 1].clone(),
                    depth: d,
                    ..Default::default()
                });
                paths.push(key);
                nodes.len() - 1
            });
            nodes[i].files += 1;
            if d == dirs.len() && is_key_file(name) {
                nodes[i].key.push(name.clone());
            }
        }
    }
    let mut order: Vec<usize> = (1..nodes.len()).collect();
    order.sort_by(|a, b| paths[*a].cmp(&paths[*b]));
    let mut out = vec![nodes[0].clone()];
    out.extend(order.into_iter().map(|i| nodes[i].clone()));
    for n in &mut out {
        n.key
            .sort_by_key(|k| !k.to_ascii_lowercase().starts_with("readme"));
        n.key.truncate(KEY_PER_DIR);
    }
    FolderMap {
        nodes: out,
        truncated,
    }
}

pub fn folder_map(root: &Path, max_depth: usize, budget: usize) -> FolderMap {
    if let Some(files) = git_files(root, &MAP_SKIP) {
        let truncated = files.len() > budget * 5;
        let files: Vec<PathBuf> = files.into_iter().take(budget * 5).collect();
        return map_from_list(root, &files, max_depth, truncated);
    }
    let mut scan = MapScan {
        nodes: vec![],
        budget,
        truncated: false,
        max_depth,
    };
    if root.is_dir() {
        scan.visit(root, String::new(), 0);
    }
    FolderMap {
        nodes: scan.nodes,
        truncated: scan.truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_key_orders_cli_versions() {
        assert_eq!(version_key("2.1.304 (Claude Code)"), vec![2, 1, 304]);
        assert_eq!(version_key("codex-cli 0.98.0"), vec![0, 98, 0]);
        assert!(version_key("2.1.304 (Claude Code)") > version_key("1.0.67 (Claude Code)"));
        assert!(version_key("1.0.100") > version_key("1.0.67"));
        assert!(version_key("").is_empty());
    }

    #[test]
    fn folder_map_counts_and_skips() {
        let root = std::env::temp_dir().join(format!("officellm-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["src/api/v1/deep", "node_modules/x", ".git", "docs"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in [
            "README.md",
            "go.mod",
            "src/main.go",
            "src/api/a.go",
            "src/api/v1/b.go",
            "src/api/v1/deep/c.go",
            "node_modules/x/i.js",
            ".git/HEAD",
            "docs/index.md",
        ] {
            std::fs::write(root.join(f), "").unwrap();
        }
        let map = folder_map(&root, 2, 1000);
        let names: Vec<(&str, usize, usize)> = map
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.depth, n.files))
            .collect();
        assert_eq!(
            names,
            [("", 0, 7), ("docs", 1, 1), ("src", 1, 4), ("api", 2, 3)]
        );
        assert_eq!(map.nodes[0].key, ["README.md", "go.mod"]);
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        std::fs::write(root.join("Dockerfile"), "").unwrap();
        assert_eq!(
            folder_map(&root, 2, 1000).nodes[0].key,
            ["README.md", "Cargo.toml", "Dockerfile"]
        );
        assert!(!map.truncated);
        assert!(folder_map(&root, 2, 3).truncated);
        let listed: Vec<PathBuf> = [
            "README.md",
            "go.mod",
            "src/main.go",
            "src/api/a.go",
            "src/api/v1/b.go",
            "src/api/v1/deep/c.go",
            "docs/index.md",
        ]
        .iter()
        .map(|f| root.join(f))
        .collect();
        let from_list = map_from_list(&root, &listed, 2, false);
        let got: Vec<(&str, usize, usize)> = from_list
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.depth, n.files))
            .collect();
        assert_eq!(got, names);
        assert_eq!(from_list.nodes[0].key, ["README.md", "go.mod"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_path_from_the_registry_is_split_and_expanded() {
        std::env::set_var("OFFICELLM_TEST_HOME", "C:\\Users\\an");
        let out = "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    %OFFICELLM_TEST_HOME%\\.local\\bin;C:\\Program Files\\nodejs;;%NOPE_UNSET%\\x\r\n\r\n";
        let got: Vec<String> = parse_reg_path(out)
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        assert_eq!(
            got,
            [
                "C:\\Users\\an\\.local\\bin",
                "C:\\Program Files\\nodejs",
                "%NOPE_UNSET%\\x"
            ]
        );
        assert!(parse_reg_path("ERROR: not found").is_empty());
    }

    #[test]
    fn an_npm_cmd_shim_runs_its_script_directly() {
        let dir = std::env::temp_dir().join(format!("officellm-shim-{}", std::process::id()));
        let pkg = dir
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("cli.js"), "").unwrap();
        let shim = "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*\r\n";
        assert_eq!(shim_script(shim, &dir), Some(pkg.join("cli.js")));
        assert_eq!(shim_script("@echo off\r\n", &dir), None);
        std::fs::write(dir.join("claude.cmd"), shim).unwrap();
        std::fs::write(dir.join("node.exe"), "").unwrap();
        assert_eq!(
            shim_target(&dir.join("claude.cmd")),
            Some((dir.join("node.exe"), Some(pkg.join("cli.js"))))
        );
        assert_eq!(shim_target(&dir.join("claude")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_lookup_uses_the_platform_separator() {
        let dir = std::env::temp_dir().join(format!("officellm-which-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if cfg!(windows) {
            "zz-officellm.cmd"
        } else {
            "zz-officellm"
        };
        std::fs::write(dir.join(name), "").unwrap();
        let before = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&before).collect();
        dirs.push(dir.clone());
        std::env::set_var("PATH", std::env::join_paths(&dirs).unwrap());
        let found = which("zz-officellm");
        std::env::set_var("PATH", before);
        assert_eq!(found, Some(dir.join(name)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
