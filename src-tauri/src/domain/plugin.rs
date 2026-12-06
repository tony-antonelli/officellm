use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub use crate::domain::skill::SkillScope as PluginScope;

pub const PLUGIN_FILE: &str = "plugin.json";
pub const SOURCE_FILE: &str = ".officellm-plugin.json";
pub const BIN_DIR: &str = "bin";
pub const PLATFORMS_DIR: &str = "platforms";

pub fn per_machine(top: &str) -> bool {
    top == BIN_DIR || top == PLATFORMS_DIR
}
pub const API_VERSION: u32 = 1;
pub const DEFAULT_TIMEOUT_SECS: u64 = 120;
pub const MAX_TIMEOUT_SECS: u64 = 1800;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginManifest {
    pub name: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub api: u32,
    pub contributes: Contributes,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Contributes {
    pub skills: Vec<String>,
    pub commands: Vec<CommandDef>,
    pub menus: Vec<MenuDef>,
    pub panels: Vec<PanelDef>,
    pub binaries: Vec<BinaryDef>,
    pub requires: Vec<Requirement>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub when: When,
    pub run: Action,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum When {
    #[default]
    Project,
    Always,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    #[serde(rename_all = "camelCase")]
    Exec {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default)]
        timeout_secs: Option<u64>,
    },
    Prompt {
        text: String,
    },
    Panel {
        panel: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MenuDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub items: Vec<MenuItem>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuItem {
    pub command: Option<String>,
    pub separator: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PanelDef {
    pub id: String,
    pub title: String,
    pub entry: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BinaryDef {
    pub id: String,
    pub platforms: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Requirement {
    pub program: String,
    #[serde(default)]
    pub hint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginSource {
    pub id: String,
    pub version: String,
    pub platform: String,
    pub installed: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPlugin {
    pub name: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub scope: PluginScope,
    pub path: String,
    pub source: Option<PluginSource>,
    pub enabled: bool,
    pub trusted: bool,
    pub problems: Vec<String>,
    pub missing: Vec<String>,
    pub counts: Counts,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub skills: usize,
    pub commands: usize,
    pub menus: usize,
    pub panels: usize,
    pub binaries: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MarketPlugin {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub description: String,
    pub version: String,
    pub tags: Vec<String>,
    pub languages: Vec<String>,
    pub platforms: Vec<String>,
    pub author: String,
    pub size: u64,
    pub files: u64,
    pub updated_at: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContributedCommand {
    pub plugin: String,
    pub scope: PluginScope,
    pub id: String,
    pub title: String,
    pub description: String,
    pub when: When,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContributedMenu {
    pub plugin: String,
    pub scope: PluginScope,
    pub id: String,
    pub title: String,
    pub items: Vec<MenuItem>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContributedPanel {
    pub plugin: String,
    pub scope: PluginScope,
    pub id: String,
    pub title: String,
    pub entry: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Contributions {
    pub menus: Vec<ContributedMenu>,
    pub commands: Vec<ContributedCommand>,
    pub panels: Vec<ContributedPanel>,
    pub untrusted: Vec<InstalledPlugin>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RunOutcome {
    #[serde(rename_all = "camelCase")]
    Exec {
        code: Option<i32>,
        stdout: String,
        stderr: String,
        timed_out: bool,
        millis: u64,
    },
    Prompt {
        text: String,
    },
    Panel {
        panel: String,
    },
}

pub fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

pub fn inside(rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    if rel.is_empty() || p.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

pub fn skill_dirs(m: &PluginManifest, dir: &Path) -> Vec<PathBuf> {
    let listed: Vec<PathBuf> = if m.contributes.skills.is_empty() {
        std::fs::read_dir(dir.join("skills"))
            .map(|rd| {
                let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                v.sort();
                v
            })
            .unwrap_or_default()
    } else {
        m.contributes
            .skills
            .iter()
            .filter_map(|s| inside(s).map(|r| dir.join(r)))
            .collect()
    };
    listed
        .into_iter()
        .filter(|d| d.join(crate::domain::skill::SKILL_FILE).is_file())
        .collect()
}

pub fn binary_path(m: &PluginManifest, dir: &Path, id: &str, platform: &str) -> Option<PathBuf> {
    let b = m.contributes.binaries.iter().find(|b| b.id == id)?;
    let rel = b
        .platforms
        .get(platform)
        .or_else(|| b.platforms.get("any"))?;
    inside(rel).map(|r| dir.join(r))
}

pub fn counts(m: &PluginManifest, dir: &Path) -> Counts {
    Counts {
        skills: skill_dirs(m, dir).len(),
        commands: m.contributes.commands.len(),
        menus: m.contributes.menus.len(),
        panels: m.contributes.panels.len(),
        binaries: m.contributes.binaries.len(),
    }
}

pub fn problems(m: &PluginManifest, dir: &Path, folder: &str) -> Vec<String> {
    let mut out = vec![];
    if !valid_id(&m.name) {
        out.push(tr!(
            "Tên plugin \"{}\" không hợp lệ (chỉ chữ thường, số, - và _).",
            "Plugin name \"{}\" is invalid (lowercase letters, digits, - and _ only).",
            m.name
        ));
    } else if m.name != folder {
        out.push(tr!(
            "Tên plugin \"{}\" khác tên thư mục \"{}\".",
            "Plugin name \"{}\" does not match its folder \"{}\".",
            m.name,
            folder
        ));
    }
    if m.api == 0 || m.api > API_VERSION {
        out.push(tr!(
            "Plugin cần API phiên bản {}, app này hỗ trợ tới {}.",
            "The plugin needs API version {}, this app supports up to {}.",
            m.api,
            API_VERSION
        ));
    }
    let mut ids = HashSet::new();
    for c in &m.contributes.commands {
        if !valid_id(&c.id) || !ids.insert(c.id.as_str()) {
            out.push(tr!(
                "Lệnh \"{}\" có mã trùng hoặc không hợp lệ.",
                "Command \"{}\" has a duplicate or invalid id.",
                c.id
            ));
        }
        match &c.run {
            Action::Exec { program, cwd, .. } => {
                if program.trim().is_empty() {
                    out.push(tr!(
                        "Lệnh \"{}\" chưa có chương trình để chạy.",
                        "Command \"{}\" has no program to run.",
                        c.id
                    ));
                }
                if let Some(cwd) = cwd {
                    if !cwd.starts_with("${") && inside(cwd).is_none() {
                        out.push(tr!(
                            "Lệnh \"{}\" có thư mục chạy nằm ngoài plugin.",
                            "Command \"{}\" runs in a folder outside the plugin.",
                            c.id
                        ));
                    }
                }
            }
            Action::Panel { panel } => {
                if !m.contributes.panels.iter().any(|p| &p.id == panel) {
                    out.push(tr!(
                        "Lệnh \"{}\" mở panel \"{}\" không có.",
                        "Command \"{}\" opens a panel \"{}\" that does not exist.",
                        c.id,
                        panel
                    ));
                }
            }
            Action::Prompt { text } => {
                if text.trim().is_empty() {
                    out.push(tr!(
                        "Lệnh \"{}\" có prompt rỗng.",
                        "Command \"{}\" has an empty prompt.",
                        c.id
                    ));
                }
            }
        }
    }
    for menu in &m.contributes.menus {
        for item in &menu.items {
            if let Some(cmd) = &item.command {
                if !ids.contains(cmd.as_str()) {
                    out.push(tr!(
                        "Menu \"{}\" trỏ tới lệnh \"{}\" không có.",
                        "Menu \"{}\" points to a missing command \"{}\".",
                        menu.title,
                        cmd
                    ));
                }
            }
        }
    }
    for p in &m.contributes.panels {
        match inside(&p.entry) {
            Some(rel) if dir.join(&rel).is_file() => {}
            _ => out.push(tr!(
                "Panel \"{}\" thiếu tệp {}.",
                "Panel \"{}\" is missing {}.",
                p.id,
                p.entry
            )),
        }
    }
    for b in &m.contributes.binaries {
        if b.platforms.values().any(|v| inside(v).is_none()) {
            out.push(tr!(
                "Binary \"{}\" có đường dẫn nằm ngoài plugin.",
                "Binary \"{}\" points outside the plugin.",
                b.id
            ));
        }
    }
    out
}

pub fn missing_binaries(m: &PluginManifest, dir: &Path, platform: &str) -> Vec<String> {
    m.contributes
        .binaries
        .iter()
        .filter(|b| match binary_path(m, dir, &b.id, platform) {
            Some(p) => !p.is_file(),
            None => true,
        })
        .map(|b| b.id.clone())
        .collect()
}

pub struct Vars<'a> {
    pub plugin: &'a Path,
    pub project: Option<&'a Path>,
    pub file: Option<&'a str>,
    pub platform: &'a str,
    pub manifest: &'a PluginManifest,
}

pub fn expand(s: &str, v: &Vars<'_>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(s.to_string());
        };
        let key = &after[..end];
        let value = match key {
            "plugin" => v.plugin.to_string_lossy().to_string(),
            "project" => v
                .project
                .map(|p| p.to_string_lossy().to_string())
                .ok_or_else(|| key.to_string())?,
            "file" => v.file.map(str::to_string).ok_or_else(|| key.to_string())?,
            "platform" => v.platform.to_string(),
            _ => match key.strip_prefix("bin:") {
                Some(id) => binary_path(v.manifest, v.plugin, id, v.platform)
                    .map(|p| p.to_string_lossy().to_string())
                    .ok_or_else(|| key.to_string())?,
                None => return Err(key.to_string()),
            },
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn brief_section(skills: &[(String, PathBuf)]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "Skill do plugin cung cấp. Khi việc đang làm khớp mô tả, đọc SKILL.md của skill đó và làm theo:",
    );
    for (name, path) in skills {
        s.push_str(&format!("\n- {}: {}", name, path.to_string_lossy()));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_plugins_have_no_problems() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/resources/plugins");
        if !root.is_dir() {
            return;
        }
        let mut seen = 0;
        for e in std::fs::read_dir(&root).unwrap().flatten() {
            let dir = e.path();
            let Ok(text) = std::fs::read_to_string(dir.join("plugin.json")) else {
                continue;
            };
            let m: PluginManifest = serde_json::from_str(&text).unwrap();
            let folder = e.file_name().to_string_lossy().to_string();
            assert_eq!(
                problems(&m, &dir, &folder),
                Vec::<String>::new(),
                "{folder}"
            );
            for s in skill_dirs(&m, &dir) {
                assert!(s.join("SKILL.md").is_file(), "{}", s.display());
            }
            seen += 1;
        }
        assert!(seen >= 2);
    }

    fn manifest(json: &str) -> PluginManifest {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn parses_a_manifest_with_every_contribution() {
        let m = manifest(
            r#"{"name":"uml","title":"UML","version":"1.0.0","api":1,
            "contributes":{
              "commands":[
                {"id":"render","title":"Vẽ lại","run":{"kind":"exec","program":"${bin:java}","args":["-jar","${plugin}/bin/plantuml.jar","${project}"],"timeoutSecs":60}},
                {"id":"ask","title":"Hỏi","when":"always","run":{"kind":"prompt","text":"Vẽ sơ đồ"}},
                {"id":"view","title":"Xem","run":{"kind":"panel","panel":"preview"}}],
              "menus":[{"id":"uml","title":"UML","items":[{"command":"render"},{"separator":true},{"command":"ask"}]}],
              "panels":[{"id":"preview","title":"Xem trước","entry":"ui/index.html"}],
              "binaries":[{"id":"java","platforms":{"darwin-aarch64":"bin/mac/java","windows-x86_64":"bin/win/java.exe"}}],
              "requires":[{"program":"java","hint":"Cài Java 17"}]}}"#,
        );
        assert_eq!(m.contributes.commands.len(), 3);
        assert_eq!(m.contributes.commands[1].when, When::Always);
        assert!(matches!(
            m.contributes.commands[0].run,
            Action::Exec {
                timeout_secs: Some(60),
                ..
            }
        ));
        assert!(m.contributes.menus[0].items[1].separator);
        assert_eq!(m.contributes.binaries[0].platforms.len(), 2);
    }

    #[test]
    fn reports_broken_references_and_unsafe_paths() {
        let dir = std::env::temp_dir();
        let m = manifest(
            r#"{"name":"Bad Name","api":9,"contributes":{
              "commands":[{"id":"a","title":"A","run":{"kind":"panel","panel":"nope"}},
                          {"id":"a","title":"B","run":{"kind":"exec","program":"x","cwd":"../up"}}],
              "menus":[{"id":"m","title":"M","items":[{"command":"ghost"}]}],
              "panels":[{"id":"p","title":"P","entry":"../../etc/passwd"}],
              "binaries":[{"id":"b","platforms":{"any":"/usr/bin/env"}}]}}"#,
        );
        let p = problems(&m, &dir, "bad");
        assert!(p.len() >= 7, "{p:?}");
    }

    #[test]
    fn expands_variables_and_refuses_unknown_ones() {
        let m = manifest(
            r#"{"name":"x","api":1,"contributes":{"binaries":[{"id":"tool","platforms":{"any":"bin/tool"}}]}}"#,
        );
        let plugin = Path::new("/p/x");
        let v = Vars {
            plugin,
            project: Some(Path::new("/proj")),
            file: None,
            platform: "darwin-aarch64",
            manifest: &m,
        };
        assert_eq!(
            expand("${plugin}/a ${project}", &v).unwrap(),
            "/p/x/a /proj"
        );
        assert_eq!(
            expand("${bin:tool}", &v).unwrap(),
            Path::new("/p/x").join("bin/tool").to_string_lossy()
        );
        assert_eq!(expand("${file}", &v), Err("file".into()));
        assert_eq!(expand("${home}", &v), Err("home".into()));
        assert_eq!(expand("${bin:nope}", &v), Err("bin:nope".into()));
    }

    #[test]
    fn keeps_paths_inside_the_plugin() {
        assert_eq!(inside("bin/a"), Some(PathBuf::from("bin/a")));
        assert_eq!(
            inside("./ui/index.html"),
            Some(PathBuf::from("ui/index.html"))
        );
        assert_eq!(inside("../x"), None);
        assert_eq!(inside("/abs"), None);
        assert_eq!(inside(""), None);
    }

    #[test]
    fn names_the_platform() {
        let p = platform();
        assert!(p.contains('-'));
        assert!(!p.starts_with("macos"));
    }
}
