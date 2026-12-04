use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::domain::catalog::LlmInfo;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SetupStatus {
    Ok,
    Fixed,
    Missing,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SetupItem {
    pub id: String,
    pub status: SetupStatus,
    pub detail: String,
}

pub trait SetupEnv {
    fn llms(&self) -> Vec<LlmInfo>;
    fn has_bin(&self, bin: &str) -> bool;
    fn ensure_dir(&self, dir: &Path) -> std::io::Result<bool>;
    fn ensure_tools(&self) -> Result<bool, String>;
}

pub struct SetupPaths {
    pub projects: PathBuf,
    pub skills: PathBuf,
}

fn item(id: &str, status: SetupStatus, detail: impl Into<String>) -> SetupItem {
    SetupItem {
        id: id.into(),
        status,
        detail: detail.into(),
    }
}

fn folder(env: &dyn SetupEnv, id: &str, dir: &Path) -> SetupItem {
    let shown = dir.to_string_lossy().to_string();
    match env.ensure_dir(dir) {
        Ok(true) => item(id, SetupStatus::Fixed, shown),
        Ok(false) => item(id, SetupStatus::Ok, shown),
        Err(e) => item(id, SetupStatus::Missing, format!("{shown}: {e}")),
    }
}

pub fn prepare(env: &dyn SetupEnv, llm: &str, paths: &SetupPaths) -> Vec<SetupItem> {
    let llms = env.llms();
    let ready: Vec<&LlmInfo> = llms.iter().filter(|l| l.available && l.supported).collect();
    let chosen = ready.iter().find(|l| l.id == llm).or_else(|| ready.first());
    let llm_item = match chosen {
        Some(l) => {
            let v = l
                .version
                .split_whitespace()
                .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
                .map(|v| format!(" v{v}"))
                .unwrap_or_default();
            item("llm", SetupStatus::Ok, format!("{}{v}", l.name))
        }
        None => item("llm", SetupStatus::Missing, ""),
    };
    let latex = if env.has_bin("tectonic") {
        item("latex", SetupStatus::Ok, "tectonic")
    } else {
        item("latex", SetupStatus::Missing, "")
    };
    vec![
        llm_item,
        latex,
        folder(env, "projects", &paths.projects),
        folder(env, "skills", &paths.skills),
        match env.ensure_tools() {
            Ok(true) => item("mcp", SetupStatus::Fixed, ""),
            Ok(false) => item("mcp", SetupStatus::Ok, ""),
            Err(e) => item("mcp", SetupStatus::Missing, e),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        llms: Vec<LlmInfo>,
        bins: Vec<&'static str>,
        made: RefCell<Vec<PathBuf>>,
        tools: RefCell<bool>,
    }

    impl SetupEnv for Fake {
        fn llms(&self) -> Vec<LlmInfo> {
            self.llms.clone()
        }
        fn has_bin(&self, bin: &str) -> bool {
            self.bins.contains(&bin)
        }
        fn ensure_dir(&self, dir: &Path) -> std::io::Result<bool> {
            if dir.ends_with("bad") {
                return Err(std::io::Error::other("denied"));
            }
            let fresh = !self.made.borrow().contains(&dir.to_path_buf());
            self.made.borrow_mut().push(dir.to_path_buf());
            Ok(fresh)
        }
        fn ensure_tools(&self) -> Result<bool, String> {
            Ok(!self.tools.replace(true))
        }
    }

    fn llm(id: &str, available: bool) -> LlmInfo {
        LlmInfo {
            id: id.into(),
            name: id.to_uppercase(),
            available,
            supported: true,
            version: "codex-cli 1.0".into(),
            ..Default::default()
        }
    }

    #[test]
    fn reports_and_fixes_what_it_can() {
        let env = Fake {
            llms: vec![llm("claude", false), llm("codex", true)],
            bins: vec![],
            made: RefCell::new(vec![]),
            tools: RefCell::new(false),
        };
        let paths = SetupPaths {
            projects: "/p".into(),
            skills: "/bad".into(),
        };
        let got = prepare(&env, "claude", &paths);
        let status: Vec<_> = got.iter().map(|i| (i.id.as_str(), i.status)).collect();
        assert_eq!(
            status,
            [
                ("llm", SetupStatus::Ok),
                ("latex", SetupStatus::Missing),
                ("projects", SetupStatus::Fixed),
                ("skills", SetupStatus::Missing),
                ("mcp", SetupStatus::Fixed),
            ]
        );
        assert_eq!(got[0].detail, "CODEX v1.0");
        let again = prepare(&env, "codex", &paths);
        assert_eq!(again[2].status, SetupStatus::Ok);
        assert_eq!(again[4].status, SetupStatus::Ok);
    }

    #[test]
    fn no_llm_is_missing() {
        let env = Fake {
            llms: vec![llm("claude", false)],
            bins: vec!["tectonic"],
            made: RefCell::new(vec![]),
            tools: RefCell::new(false),
        };
        let paths = SetupPaths {
            projects: "/p".into(),
            skills: "/s".into(),
        };
        let got = prepare(&env, "", &paths);
        assert_eq!(got[0].status, SetupStatus::Missing);
        assert_eq!(got[1].status, SetupStatus::Ok);
    }
}
