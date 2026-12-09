use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::projects::ProjectService;
use super::registry::Compilers;
use super::skills::SkillService;
use super::tools::AppTools;
use crate::domain::catalog::LlmInfo;
use crate::domain::skill::MarketSkill;
use crate::error::AppResult;
use crate::infrastructure::catalog::{BundledCatalog, JsonRecentStore};
use crate::infrastructure::fs_skills::FsSkillStore;
use crate::infrastructure::fs_store::FsProjectStore;
use crate::infrastructure::slides::SlidesCompiler;
use crate::infrastructure::tectonic::TectonicCompiler;
use crate::ports::{AppUi, SkillArchive, SkillMarket, ToolHost};
use crate::shared::new_id;

struct Ui {
    yes: Mutex<bool>,
    asked: Mutex<Vec<String>>,
    actions: Mutex<Vec<Value>>,
    trash: PathBuf,
}

impl AppUi for Ui {
    fn confirm(&self, message: &str) -> bool {
        self.asked.lock().unwrap().push(message.into());
        *self.yes.lock().unwrap()
    }
    fn action(&self, action: Value) {
        self.actions.lock().unwrap().push(action);
    }
    fn trash(&self, path: &Path) -> AppResult<()> {
        crate::infrastructure::app_ui::move_to_trash(path, &self.trash).map(|_| ())
    }
}

struct NoMarket;

impl SkillMarket for NoMarket {
    fn list(&self, _query: &str) -> AppResult<Vec<MarketSkill>> {
        Ok(vec![])
    }
    fn archive(&self, _id: &str) -> AppResult<SkillArchive> {
        Err("offline".into())
    }
}

fn setup() -> (PathBuf, AppTools, Arc<Ui>) {
    let root = std::env::temp_dir().join(format!("officellm-tools-{}", new_id()));
    let ui = Arc::new(Ui {
        yes: Mutex::new(false),
        asked: Default::default(),
        actions: Default::default(),
        trash: root.join("trash"),
    });
    let projects = Arc::new(ProjectService::new(
        Arc::new(FsProjectStore::default()),
        Arc::new(JsonRecentStore::new(root.join("recent.json"))),
        Arc::new(BundledCatalog::new(
            crate::infrastructure::catalog::test_resources()
                .unwrap_or_else(|| root.join("no-resources")),
        )),
        Compilers::default()
            .with(Arc::new(TectonicCompiler))
            .with(Arc::new(SlidesCompiler)),
    ));
    let tools = AppTools {
        projects,
        skills: Arc::new(SkillService::new(
            Arc::new(FsSkillStore),
            Arc::new(NoMarket),
            root.join("skills-home"),
        )),
        plugins: None,
        chats: None,
        ui: ui.clone(),
        llms: Arc::new(|| {
            vec![LlmInfo {
                id: "claude".into(),
                name: "Claude Code".into(),
                available: true,
                supported: true,
                ..Default::default()
            }]
        }),
        projects_dir: root.join("projects"),
        assistant_dir: root.join("assistant"),
    };
    (root, tools, ui)
}

#[test]
fn assistant_tools_manage_projects() {
    if crate::infrastructure::catalog::test_resources().is_none() {
        return;
    }
    let (root, tools, ui) = setup();
    let defs = tools.tools();
    let create = defs.iter().find(|t| t["name"] == "create_project").unwrap();
    assert_eq!(
        create["inputSchema"]["properties"]["kind"]["enum"],
        json!(["docs", "slides", "reels", "sheets"])
    );
    assert!(defs.iter().any(|t| t["name"] == "delete_project"));

    let made = tools
        .call(
            "create_project",
            json!({ "name": "Đồ án AI", "prompt": "Viết dàn ý" }),
        )
        .unwrap();
    let path = made["path"].as_str().unwrap().to_string();
    assert!(Path::new(&path).join("main.tex").is_file());
    assert_eq!(
        (made["kind"].as_str(), made["llm"].as_str()),
        (Some("docs"), Some("claude"))
    );
    assert_eq!(
        ui.actions.lock().unwrap().pop().unwrap(),
        json!({ "type": "open", "path": path, "prompt": "Viết dàn ý" })
    );
    assert!(tools
        .call("create_project", json!({ "name": "Đồ án AI" }))
        .unwrap_err()
        .to_string()
        .contains("already exists"));
    let slides = tools
        .call(
            "create_project",
            json!({ "name": "Bảo vệ", "kind": "slides", "open": false }),
        )
        .unwrap();
    assert_eq!(slides["kind"], "slides");

    let listed = tools.call("list_projects", json!({})).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 2);

    let renamed = tools
        .call(
            "rename_project",
            json!({ "path": path, "name": "Đồ án học máy" }),
        )
        .unwrap();
    assert_eq!(renamed["name"], "Đồ án học máy");
    assert_eq!(ui.actions.lock().unwrap().pop().unwrap()["type"], "refresh");
    assert!(tools
        .call("set_project_llm", json!({ "path": path, "llm": "codex" }))
        .is_err());

    assert!(tools
        .call("project_info", json!({ "path": root.to_string_lossy() }))
        .is_err());
    assert!(tools
        .call(
            "project_info",
            json!({ "path": root.join("assistant").to_string_lossy() })
        )
        .is_err());

    assert!(tools
        .call("delete_project", json!({ "path": path }))
        .is_err());
    assert!(Path::new(&path).is_dir());
    *ui.yes.lock().unwrap() = true;
    tools
        .call("delete_project", json!({ "path": path }))
        .unwrap();
    let left_over: Vec<_> = walk(Path::new(&path));
    assert!(!Path::new(&path).exists(), "{left_over:?}");
    assert!(root
        .join("trash")
        .join("Đồ án AI")
        .join("main.tex")
        .is_file());
    assert_eq!(ui.asked.lock().unwrap().len(), 2);
    let left = tools.call("list_projects", json!({})).unwrap();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert!(ui
        .actions
        .lock()
        .unwrap()
        .contains(&json!({ "type": "closed", "path": path })));

    assert!(tools.call("set_language", json!({ "lang": "fr" })).is_err());
    tools.call("set_language", json!({ "lang": "en" })).unwrap();
    assert_eq!(
        ui.actions.lock().unwrap().pop().unwrap(),
        json!({ "type": "settings", "patch": { "lang": "en" } })
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn assistant_tools_edit_project_details() {
    if crate::infrastructure::catalog::test_resources().is_none() {
        return;
    }
    let (root, tools, ui) = setup();
    let names: Vec<String> = tools
        .tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for n in [
        "set_project_description",
        "suggest_extensions",
        "install_plugin",
        "remove_resource",
    ] {
        assert!(names.contains(&n.to_string()), "{n}");
    }
    let made = tools
        .call(
            "create_project",
            json!({ "name": "Công văn", "open": false, "description": "Công văn xin tài trợ" }),
        )
        .unwrap();
    let path = made["path"].as_str().unwrap().to_string();
    assert_eq!(made["description"], "Công văn xin tài trợ");

    let set = tools
        .call(
            "set_project_description",
            json!({ "path": path, "description": "Công văn gửi Sở" }),
        )
        .unwrap();
    assert_eq!(set["description"], "Công văn gửi Sở");
    assert!(tools
        .call("suggest_extensions", json!({ "path": path }))
        .unwrap_err()
        .to_string()
        .contains("not available"));
    assert!(tools
        .call("search_plugins", json!({}))
        .unwrap_err()
        .to_string()
        .contains("not available"));

    let link = tools
        .call(
            "add_resource",
            json!({ "path": path, "url": "https://example.com", "title": "Mẫu" }),
        )
        .unwrap();
    let id = link["resources"][0]["id"].as_str().unwrap().to_string();
    let renamed = tools
        .call(
            "update_resource",
            json!({ "path": path, "id": id, "title": "Mẫu công văn" }),
        )
        .unwrap();
    assert_eq!(renamed["resources"][0]["title"], "Mẫu công văn");
    assert!(tools
        .call("remove_resource", json!({ "path": path, "id": id }))
        .is_err());
    *ui.yes.lock().unwrap() = true;
    let gone = tools
        .call("remove_resource", json!({ "path": path, "id": id }))
        .unwrap();
    assert!(gone["resources"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

fn walk(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else {
        return vec![];
    };
    rd.flatten()
        .flat_map(|e| {
            let mut v = vec![e.path()];
            v.extend(walk(&e.path()));
            v
        })
        .collect()
}
