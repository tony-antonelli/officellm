mod claude;
mod codex;
mod copilot;
mod gemini;
mod locations;
pub mod opencode;
mod process;

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};

use super::system::{version_key, version_of, which_all};
use crate::application::registry::Llms;
use crate::domain::catalog::LlmInfo;
use crate::domain::chat::ChatEvent;

#[derive(Debug, PartialEq)]
pub enum Step {
    Event(ChatEvent),
    Write(Value),
    CloseInput,
}

type Install = (PathBuf, String);

fn picked() -> &'static Mutex<HashMap<String, Option<Install>>> {
    static P: OnceLock<Mutex<HashMap<String, Option<Install>>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

fn newest(found: Vec<Install>) -> Option<Install> {
    let mut best: Option<Install> = None;
    for c in found {
        if best
            .as_ref()
            .is_none_or(|b| version_key(&c.1) > version_key(&b.1))
        {
            best = Some(c);
        }
    }
    best
}

fn bundled(id: &str) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let mut out = vec![];
    let apps = |rel: &str, out: &mut Vec<PathBuf>| {
        if cfg!(target_os = "macos") {
            out.push(Path::new("/Applications").join(rel));
            if let Some(h) = &home {
                out.push(h.join("Applications").join(rel));
            }
        }
    };
    if let Some(p) = super::runtimes::managed(id) {
        out.push(p);
    }
    match id {
        "codex" => {
            apps(
                "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
                &mut out,
            );
            apps("ChatGPT.app/Contents/Resources/codex", &mut out);
            apps("Codex.app/Contents/Resources/codex", &mut out);
            if cfg!(windows) {
                let roots = locations::Roots::current();
                out.extend(locations::codex_windows(
                    &roots,
                    &locations::codex_packages(&roots),
                ));
            }
        }
        "claude" => {
            if let Some(h) = &home {
                let exe = if cfg!(windows) {
                    "claude.exe"
                } else {
                    "claude"
                };
                out.push(h.join(".claude").join("local").join(exe));
                out.push(h.join(".local").join("bin").join(exe));
            }
        }
        "copilot" => {
            if let Some(h) = &home {
                out.push(h.join(".local").join("bin").join(if cfg!(windows) {
                    "copilot.exe"
                } else {
                    "copilot"
                }));
            }
            let roots = locations::Roots::current();
            if cfg!(windows) {
                out.extend(locations::copilot_windows(&roots));
            }
            out.extend(locations::vscode_shims(&roots));
        }
        _ => {}
    }
    out
}

pub(crate) fn tool_configs(t: &crate::ports::ToolServer) -> [(std::path::PathBuf, Value); 2] {
    let auth = format!("Bearer {}", t.token);
    [
        (
            gemini::settings_path(t),
            serde_json::json!({ "mcpServers": { crate::ports::TOOL_SERVER_NAME: { "httpUrl": t.url, "headers": { "Authorization": auth }, "trust": true } }, "context": { "fileName": ["AGENTS.md", "GEMINI.md"] } }),
        ),
        (
            copilot::mcp_path(t),
            serde_json::json!({ "mcpServers": { crate::ports::TOOL_SERVER_NAME: { "type": "http", "url": t.url, "headers": { "Authorization": auth }, "tools": ["*"] } } }),
        ),
    ]
}

fn runnable(found: &Install) -> bool {
    !locations::needs_proof(&found.0) || !version_key(&found.1).is_empty()
}

pub(crate) fn vscode_copilot_installed() -> bool {
    let roots = locations::Roots::current();
    locations::vscode_copilot_installed(&roots)
        || locations::vscode_shims(&roots).iter().any(|p| p.is_file())
}

pub(crate) fn codex_app_installed() -> bool {
    locations::codex_app_installed(&locations::Roots::current())
}

pub(crate) fn forget(id: &str) {
    picked().lock().unwrap().remove(id);
}

pub(crate) fn locate(id: &str) -> Option<PathBuf> {
    if let Some(hit) = picked().lock().unwrap().get(id) {
        return hit.as_ref().map(|(p, _)| p.clone());
    }
    let mut paths = which_all(id);
    for p in bundled(id) {
        let canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if p.is_file()
            && !paths
                .iter()
                .any(|q| std::fs::canonicalize(q).unwrap_or_else(|_| q.clone()) == canon)
        {
            paths.push(p);
        }
    }
    let found = paths
        .into_iter()
        .map(|p| {
            let v = version_of(&p);
            (p, v)
        })
        .filter(runnable)
        .collect();
    let best = newest(found);
    picked()
        .lock()
        .unwrap()
        .insert(id.to_string(), best.clone());
    best.map(|(p, _)| p)
}

pub(crate) fn supports_flag(bin: &Path, flag: &str) -> bool {
    static SEEN: OnceLock<Mutex<HashMap<(PathBuf, String), bool>>> = OnceLock::new();
    let key = (bin.to_path_buf(), flag.to_string());
    let seen = SEEN.get_or_init(Default::default);
    if let Some(v) = seen.lock().unwrap().get(&key) {
        return *v;
    }
    let ok = super::system::command(bin)
        .arg("--help")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(flag))
        .unwrap_or(true);
    seen.lock().unwrap().insert(key, ok);
    ok
}

pub(crate) fn detect(id: &str, name: &str, hint: &str, supported: bool) -> LlmInfo {
    picked().lock().unwrap().remove(id);
    let path = locate(id);
    LlmInfo {
        id: id.into(),
        name: name.into(),
        available: path.is_some(),
        supported,
        version: path.as_deref().map(version_of).unwrap_or_default(),
        path: path
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        hint: hint.into(),
        notice: String::new(),
    }
}

pub(crate) fn file_ref_line(name: &str, path: &str) -> String {
    format!("[Attached file: {name} — {path}]")
}

pub fn registry() -> Llms {
    Llms::default()
        .with(Arc::new(claude::ClaudeCode))
        .with(Arc::new(codex::Codex))
        .with(Arc::new(gemini::Gemini))
        .with(Arc::new(copilot::Copilot))
        .with(Arc::new(opencode::OpenCode(opencode::Mode::ApiKey)))
        .with(Arc::new(opencode::OpenCode(opencode::Mode::Ollama)))
        .with(Arc::new(opencode::OpenCode(opencode::Mode::Free)))
}

#[cfg(test)]
pub fn codex_tool_args(t: &crate::ports::ToolServer) -> Vec<String> {
    codex::tool_args(Some(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_install_wins_over_path_order() {
        let found = vec![
            (
                PathBuf::from("/nvm/v20/bin/claude"),
                "1.0.67 (Claude Code)".to_string(),
            ),
            (
                PathBuf::from("/opt/homebrew/bin/claude"),
                "2.1.304 (Claude Code)".to_string(),
            ),
            (PathBuf::from("/usr/local/bin/claude"), "".to_string()),
        ];
        assert_eq!(
            newest(found).unwrap().0,
            PathBuf::from("/opt/homebrew/bin/claude")
        );
        assert!(newest(vec![]).is_none());
    }

    #[test]
    fn unproven_store_and_shim_binaries_are_skipped() {
        let shim = PathBuf::from("/x/Microsoft VS Code/bin/copilot-shim/copilot.exe");
        let store = PathBuf::from(
            "/x/WindowsApps/OpenAI.Codex_1_x64__2p2nqsd0c76g0/app/resources/codex.exe",
        );
        let plain = PathBuf::from("/x/npm/copilot.cmd");
        assert!(!runnable(&(
            shim.clone(),
            "GitHub Copilot CLI was not found. Run copilot in a terminal to install it".into()
        )));
        assert!(runnable(&(shim, "GitHub Copilot CLI 1.0.105.".into())));
        assert!(!runnable(&(store.clone(), "".into())));
        assert!(runnable(&(store, "codex-cli 0.98.0".into())));
        assert!(runnable(&(plain, "".into())));
    }
}
