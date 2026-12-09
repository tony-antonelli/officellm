use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::chat::ChatService;
use super::plugins::PluginService;
use super::projects::{NewProject, ProjectCommand, ProjectService};
use super::skills::SkillService;
use crate::domain::catalog::LlmInfo;
use crate::domain::project::Manifest;
use crate::domain::skill::SkillScope;
use crate::error::{AppError, AppResult};
use crate::ports::{AppUi, ToolHost};
use crate::shared::safe_name;

pub type LlmList = Arc<dyn Fn() -> Vec<LlmInfo> + Send + Sync>;

pub struct AppTools {
    pub projects: Arc<ProjectService>,
    pub skills: Arc<SkillService>,
    pub plugins: Option<Arc<PluginService>>,
    pub chats: Option<Arc<ChatService>>,
    pub ui: Arc<dyn AppUi>,
    pub llms: LlmList,
    pub projects_dir: PathBuf,
    pub assistant_dir: PathBuf,
}

fn tool(name: &str, description: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": props, "required": required },
        "annotations": { "readOnlyHint": read_only }
    })
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn need<'a>(args: &'a Value, key: &str) -> AppResult<&'a str> {
    str_arg(args, key).ok_or_else(|| AppError::msg(format!("Missing argument: {key}")))
}

fn list_arg(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn scope_arg(args: &Value) -> AppResult<SkillScope> {
    match str_arg(args, "scope").unwrap_or("global") {
        "global" => Ok(SkillScope::Global),
        "project" => Ok(SkillScope::Project),
        other => Err(AppError::msg(format!("Unknown scope: {other}"))),
    }
}

fn summary(dir: &Path, m: &Manifest) -> Value {
    json!({
        "path": dir.to_string_lossy(),
        "name": m.name,
        "kind": m.kind(),
        "llm": m.llm,
        "template": m.template,
        "docTypes": m.doc_types,
        "description": m.description,
        "suggestions": m.suggestions.iter().map(|s| json!({ "kind": s.kind, "id": s.id, "title": s.title, "reason": s.reason })).collect::<Vec<_>>(),
        "truth": m.truth.iter().map(|t| json!({ "id": t.id, "path": t.path, "description": t.description })).collect::<Vec<_>>(),
        "resources": m.resources.iter().map(|r| json!({ "id": r.id, "title": r.title, "path": r.path, "url": r.url })).collect::<Vec<_>>(),
        "conversations": m.conversations.iter().filter(|c| !c.archived).map(|c| json!({ "id": c.id, "title": c.title, "llm": c.llm })).collect::<Vec<_>>(),
    })
}

const PROJECT: &str = "Absolute path of the project folder (from list_projects).";

impl AppTools {
    fn project(&self, args: &Value) -> AppResult<(PathBuf, Manifest)> {
        let dir = PathBuf::from(need(args, "path")?);
        if dir == self.assistant_dir {
            return Err(AppError::msg(
                "That folder is the assistant's own workspace, not a project.",
            ));
        }
        let m = self.projects.manifest(&dir).map_err(|_| {
            AppError::msg(format!("{} is not an OfficeLLM project.", dir.display()))
        })?;
        Ok((dir, m))
    }

    fn change(&self, args: &Value, cmd: ProjectCommand) -> AppResult<Value> {
        let (dir, _) = self.project(args)?;
        let m = self.projects.apply(&dir, cmd)?;
        self.ui
            .action(json!({ "type": "refresh", "path": dir.to_string_lossy() }));
        Ok(summary(&dir, &m))
    }

    fn skill_project(&self, args: &Value, scope: SkillScope) -> AppResult<Option<PathBuf>> {
        match scope {
            SkillScope::Global => Ok(None),
            SkillScope::Project => Ok(Some(self.project(args)?.0)),
        }
    }

    fn plugin_service(&self) -> AppResult<&Arc<PluginService>> {
        self.plugins
            .as_ref()
            .ok_or_else(|| AppError::msg("Plugins are not available here."))
    }

    fn confirm(&self, vi: String, en: String) -> AppResult<()> {
        let ask = if crate::shared::english() { en } else { vi };
        if self.ui.confirm(&ask) {
            Ok(())
        } else {
            Err(AppError::msg("The user declined. Do not retry."))
        }
    }

    fn plugins_changed(&self, dir: Option<&Path>) {
        if let Some(d) = dir {
            let _ = self.projects.refresh(d);
            self.ui
                .action(json!({ "type": "refresh", "path": d.to_string_lossy() }));
        }
        self.ui.action(json!({ "type": "plugins" }));
    }

    fn usable_llm(&self, wanted: Option<&str>) -> AppResult<String> {
        let all = (self.llms)();
        let ready: Vec<&LlmInfo> = all.iter().filter(|l| l.available && l.supported).collect();
        if let Some(w) = wanted {
            return ready
                .iter()
                .find(|l| l.id == w)
                .map(|l| l.id.clone())
                .ok_or_else(|| AppError::msg(format!("{w} is not installed on this computer.")));
        }
        ready
            .first()
            .map(|l| l.id.clone())
            .ok_or_else(|| AppError::msg("No supported LLM is installed."))
    }

    fn create(&self, args: &Value) -> AppResult<Value> {
        let name = need(args, "name")?.to_string();
        let kind = str_arg(args, "kind").unwrap_or("docs").to_string();
        let doc_type = str_arg(args, "doc_type").unwrap_or_default().to_string();
        let templates = self.projects.list_templates();
        let template = match str_arg(args, "template") {
            Some(id) => templates
                .iter()
                .find(|t| t.id == id)
                .ok_or_else(|| AppError::msg(format!("Unknown template: {id}")))?,
            None => templates
                .iter()
                .find(|t| t.kind == kind && t.doc_types.contains(&doc_type))
                .or_else(|| templates.iter().find(|t| t.kind == kind))
                .ok_or_else(|| AppError::msg(format!("No template for kind {kind}")))?,
        };
        let parent = str_arg(args, "parent")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.projects_dir.clone());
        if parent.join(safe_name(&name)).exists()
            || parent.join(format!("{}.oflm", safe_name(&name))).exists()
        {
            return Err(AppError::msg(format!(
                "{} already exists; pick another name.",
                parent.join(safe_name(&name)).display()
            )));
        }
        let llm = self.usable_llm(str_arg(args, "llm"))?;
        let (dir, m) = self.projects.create(NewProject {
            name,
            parent,
            llm,
            template: template.id.clone(),
            kind: template.kind.clone(),
            doc_type,
            description: str_arg(args, "description").unwrap_or_default().to_string(),
        })?;
        let path = dir.to_string_lossy().to_string();
        if args.get("open").and_then(Value::as_bool).unwrap_or(true) {
            self.ui
                .action(json!({ "type": "open", "path": path, "prompt": str_arg(args, "prompt") }));
        } else {
            self.ui.action(json!({ "type": "refresh", "path": path }));
        }
        Ok(summary(&dir, &m))
    }

    fn delete(&self, args: &Value) -> AppResult<Value> {
        let (dir, m) = self.project(args)?;
        let ask = if crate::shared::english() {
            format!(
                "Move the project \"{}\" to the Trash?\n{}",
                m.name,
                dir.display()
            )
        } else {
            format!(
                "Chuyển dự án \"{}\" vào Thùng rác?\n{}",
                m.name,
                dir.display()
            )
        };
        if !self.ui.confirm(&ask) {
            return Err(AppError::msg("The user declined. Do not retry."));
        }
        let path = dir.to_string_lossy().to_string();
        self.ui.action(json!({ "type": "closed", "path": path }));
        if !self.projects.settle(&dir) {
            return Err(AppError::msg(
                "The project is still being indexed; try again in a moment.",
            ));
        }
        self.ui.trash(&dir)?;
        self.projects.remove_recent(&path);
        self.ui.action(json!({ "type": "refresh", "path": path }));
        Ok(json!(format!("Moved {path} to the Trash.")))
    }
}

impl ToolHost for AppTools {
    fn tools(&self) -> Vec<Value> {
        let path = json!({ "type": "string", "description": PROJECT });
        let scope = json!({ "type": "string", "enum": ["global", "project"], "description": "global: every project on this computer. project: only the project at path." });
        vec![
            tool("list_projects", "List the user's recent OfficeLLM projects with their paths.", json!({}), &[], true),
            tool("list_templates", "List project templates (id, name, kind, docTypes, skills installed with it) and the document types (docTypes) they are meant for, such as thesis, report, admin (Vietnamese official documents per Decree 30/2020) or defense.", json!({}), &[], true),
            tool("list_llms", "List the coding agents (LLMs) detected on this computer.", json!({}), &[], true),
            tool("project_info", "Show a project's settings, trusted sources, resources and conversations.", json!({ "path": path }), &["path"], true),
            tool(
                "create_project",
                "Create a new project and, by default, open it in a new tab. kind is docs (LaTeX document to PDF), slides, reels (short vertical video), or sheets (spreadsheet workbook). Pick the template from list_templates by kind and doc type; its skills are installed with it. Always pass a description when the user said what the project is for. If prompt is given it is sent as the first chat message in the new project.",
                json!({
                    "name": { "type": "string" },
                    "kind": { "type": "string", "enum": ["docs", "slides", "reels", "sheets"] },
                    "template": { "type": "string", "description": "Template id from list_templates." },
                    "doc_type": { "type": "string", "description": "Document type id from list_templates, such as thesis, report or defense." },
                    "description": { "type": "string", "description": "What the project is for, in one or two sentences. Stored in the project and shown to every agent." },
                    "llm": { "type": "string", "description": "LLM id from list_llms." },
                    "parent": { "type": "string", "description": "Folder to create it in. Defaults to the user's projects folder." },
                    "open": { "type": "boolean" },
                    "prompt": { "type": "string" }
                }),
                &["name"],
                false,
            ),
            tool("open_project", "Open a project in a tab.", json!({ "path": path, "prompt": { "type": "string", "description": "Optional first message to send in a new conversation there." } }), &["path"], false),
            tool("rename_project", "Rename a project (its display name).", json!({ "path": path, "name": { "type": "string" } }), &["path", "name"], false),
            tool("set_project_llm", "Change the default LLM of a project.", json!({ "path": path, "llm": { "type": "string" } }), &["path", "llm"], false),
            tool(
                "add_truth",
                "Attach files or folders as trusted sources of a project.",
                json!({ "path": path, "paths": { "type": "array", "items": { "type": "string" } }, "description": { "type": "string" } }),
                &["path", "paths"],
                false,
            ),
            tool(
                "add_resource",
                "Add reference material to a project: local files (copied in) or a web link.",
                json!({ "path": path, "files": { "type": "array", "items": { "type": "string" } }, "url": { "type": "string" }, "title": { "type": "string" }, "description": { "type": "string" } }),
                &["path"],
                false,
            ),
            tool("delete_project", "Move a project folder to the Trash. The app asks the user to confirm.", json!({ "path": path }), &["path"], false),
            tool("list_skills", "List installed skills.", json!({ "scope": scope, "path": path }), &[], true),
            tool("search_skills", "Search the OfficeLLM skill marketplace.", json!({ "query": { "type": "string" } }), &[], true),
            tool("install_skill", "Install a skill from the marketplace by id.", json!({ "id": { "type": "string" }, "scope": scope, "path": path }), &["id"], false),
            tool("remove_skill", "Uninstall a skill. The app asks the user to confirm.", json!({ "name": { "type": "string" }, "scope": scope, "path": path }), &["name"], false),
            tool("set_project_description", "Set what a project is for, in one or two sentences. Every agent in the project reads it, and add-on suggestions are based on it.", json!({ "path": path, "description": { "type": "string" } }), &["path", "description"], false),
            tool("suggest_extensions", "Suggest marketplace skills and plugins that fit a project, based on its description. Returns the stored list unless refresh is true; a refresh asks an LLM and can take a minute.", json!({ "path": path, "refresh": { "type": "boolean" } }), &["path"], false),
            tool("dismiss_suggestion", "Hide one suggested skill or plugin in a project.", json!({ "path": path, "kind": { "type": "string", "enum": ["skill", "plugin"] }, "id": { "type": "string" } }), &["path", "kind", "id"], false),
            tool("update_truth", "Change the description of a trusted source of a project (id from project_info).", json!({ "path": path, "id": { "type": "string" }, "description": { "type": "string" } }), &["path", "id", "description"], false),
            tool("remove_truth", "Detach a trusted source from a project. Files on disk are kept.", json!({ "path": path, "id": { "type": "string" } }), &["path", "id"], false),
            tool("update_resource", "Change the title or description of a project resource (id from project_info).", json!({ "path": path, "id": { "type": "string" }, "title": { "type": "string" }, "description": { "type": "string" } }), &["path", "id"], false),
            tool("remove_resource", "Remove a resource from a project, including files copied into it. The app asks the user to confirm.", json!({ "path": path, "id": { "type": "string" } }), &["path", "id"], false),
            tool("list_plugins", "List installed plugins with whether they are enabled and trusted.", json!({ "scope": scope, "path": path }), &[], true),
            tool("search_plugins", "Search the OfficeLLM plugin marketplace (diagrams, voices, exporters and other add-ons).", json!({ "query": { "type": "string" } }), &[], true),
            tool("install_plugin", "Install a plugin from the marketplace by id. The user may still need to trust it in the app before it runs.", json!({ "id": { "type": "string" }, "scope": scope, "path": path }), &["id"], false),
            tool("remove_plugin", "Uninstall a plugin. The app asks the user to confirm.", json!({ "name": { "type": "string" }, "scope": scope, "path": path }), &["name"], false),
            tool("set_plugin_enabled", "Turn an installed plugin on or off.", json!({ "name": { "type": "string" }, "enabled": { "type": "boolean" }, "scope": scope, "path": path }), &["name", "enabled"], false),
            tool("set_language", "Change the app language.", json!({ "lang": { "type": "string", "enum": ["vi", "en"] } }), &["lang"], false),
        ]
    }

    fn call(&self, name: &str, args: Value) -> AppResult<Value> {
        let args = if args.is_object() { args } else { json!({}) };
        match name {
            "list_projects" => Ok(json!(self
                .projects
                .list_recent()
                .into_iter()
                .filter(|r| Path::new(&r.path) != self.assistant_dir)
                .map(|r| json!({ "path": r.path, "name": r.name, "kind": r.kind, "llm": r.llm, "exists": r.exists }))
                .collect::<Vec<_>>())),
            "list_templates" => Ok(json!({
                "templates": self
                    .projects
                    .list_templates()
                    .into_iter()
                    .map(|t| json!({ "id": t.id, "name": t.name, "kind": t.kind, "docTypes": t.doc_types, "skills": t.skills, "description": t.description }))
                    .collect::<Vec<_>>(),
                "docTypes": self
                    .projects
                    .doc_types()
                    .into_iter()
                    .map(|d| json!({ "id": d.id, "kind": d.kind, "name": d.label.en, "nameVi": d.label.vi }))
                    .collect::<Vec<_>>(),
            })),
            "list_llms" => Ok(json!((self.llms)()
                .into_iter()
                .map(|l| json!({ "id": l.id, "name": l.name, "installed": l.available && l.supported }))
                .collect::<Vec<_>>())),
            "project_info" => {
                let (dir, m) = self.project(&args)?;
                Ok(summary(&dir, &m))
            }
            "create_project" => self.create(&args),
            "open_project" => {
                let (dir, m) = self.project(&args)?;
                self.ui.action(json!({ "type": "open", "path": dir.to_string_lossy(), "prompt": str_arg(&args, "prompt") }));
                Ok(summary(&dir, &m))
            }
            "rename_project" => {
                let name = need(&args, "name")?.to_string();
                self.change(&args, ProjectCommand::Rename { name })
            }
            "set_project_llm" => {
                let llm = self.usable_llm(Some(need(&args, "llm")?))?;
                self.change(&args, ProjectCommand::SetLlm { llm })
            }
            "add_truth" => {
                let paths = list_arg(&args, "paths");
                if paths.is_empty() {
                    return Err(AppError::msg("Missing argument: paths"));
                }
                let description = str_arg(&args, "description").unwrap_or("").to_string();
                self.change(&args, ProjectCommand::AddTruth { paths, description })
            }
            "add_resource" => {
                let title = str_arg(&args, "title").unwrap_or("").to_string();
                let description = str_arg(&args, "description").unwrap_or("").to_string();
                let files = list_arg(&args, "files");
                let cmd = match str_arg(&args, "url") {
                    Some(url) if files.is_empty() => ProjectCommand::AddResourceLink {
                        url: url.to_string(),
                        title,
                        description,
                    },
                    None if !files.is_empty() => ProjectCommand::AddResourceFiles {
                        paths: files,
                        title,
                        description,
                    },
                    _ => return Err(AppError::msg("Give either files or url.")),
                };
                self.change(&args, cmd)
            }
            "delete_project" => self.delete(&args),
            "list_skills" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                Ok(json!(self
                    .skills
                    .list(scope, dir.as_deref())?
                    .into_iter()
                    .map(|s| json!({ "name": s.name, "description": s.description }))
                    .collect::<Vec<_>>()))
            }
            "search_skills" => Ok(json!(self
                .skills
                .market(str_arg(&args, "query").unwrap_or(""))?
                .into_iter()
                .map(|s| json!({ "id": s.id, "title": s.title, "summary": s.summary, "tags": s.tags }))
                .collect::<Vec<_>>())),
            "install_skill" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                let s = self.skills.install(need(&args, "id")?, scope, dir.as_deref())?;
                self.ui.action(json!({ "type": "skills" }));
                Ok(json!({ "installed": s.name, "description": s.description }))
            }
            "remove_skill" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                let name = need(&args, "name")?;
                let ask = if crate::shared::english() {
                    format!("Remove the skill \"{name}\"?")
                } else {
                    format!("Gỡ skill \"{name}\"?")
                };
                if !self.ui.confirm(&ask) {
                    return Err(AppError::msg("The user declined. Do not retry."));
                }
                self.skills.remove(name, scope, dir.as_deref())?;
                self.ui.action(json!({ "type": "skills" }));
                Ok(json!(format!("Removed {name}.")))
            }
            "set_project_description" => {
                let description = args
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                self.change(&args, ProjectCommand::SetDescription { description })
            }
            "suggest_extensions" => {
                let (dir, _) = self.project(&args)?;
                let chats = self
                    .chats
                    .as_ref()
                    .ok_or_else(|| AppError::msg("Suggestions are not available here."))?;
                let refresh = args.get("refresh").and_then(Value::as_bool).unwrap_or(false);
                let list = chats.suggest_extensions(&dir, refresh)?;
                self.ui
                    .action(json!({ "type": "refresh", "path": dir.to_string_lossy() }));
                Ok(json!(list
                    .iter()
                    .map(|s| json!({ "kind": s.kind, "id": s.id, "title": s.title, "reason": s.reason }))
                    .collect::<Vec<_>>()))
            }
            "dismiss_suggestion" => {
                let kind = need(&args, "kind")?.to_string();
                let id = need(&args, "id")?.to_string();
                self.change(&args, ProjectCommand::DismissSuggestion { kind, id })
            }
            "update_truth" => {
                let id = need(&args, "id")?.to_string();
                let description = str_arg(&args, "description").unwrap_or("").to_string();
                self.change(&args, ProjectCommand::UpdateTruth { id, description })
            }
            "remove_truth" => {
                let id = need(&args, "id")?.to_string();
                self.change(&args, ProjectCommand::RemoveTruth { id })
            }
            "update_resource" => {
                let (_, m) = self.project(&args)?;
                let id = need(&args, "id")?.to_string();
                let current = m
                    .resources
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or_else(|| AppError::msg(format!("No resource with id {id}.")))?;
                let title = str_arg(&args, "title").unwrap_or(&current.title).to_string();
                let description = str_arg(&args, "description")
                    .unwrap_or(&current.description)
                    .to_string();
                self.change(&args, ProjectCommand::UpdateResource { id, title, description })
            }
            "remove_resource" => {
                let (_, m) = self.project(&args)?;
                let id = need(&args, "id")?.to_string();
                let r = m
                    .resources
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or_else(|| AppError::msg(format!("No resource with id {id}.")))?;
                let label = if r.title.is_empty() { r.path.clone() } else { r.title.clone() };
                self.confirm(
                    format!("Xoá tài liệu \"{label}\" khỏi dự án?"),
                    format!("Remove the resource \"{label}\" from the project?"),
                )?;
                self.change(&args, ProjectCommand::RemoveResource { id })
            }
            "list_plugins" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                Ok(json!(self
                    .plugin_service()?
                    .list(scope, dir.as_deref())?
                    .into_iter()
                    .map(|p| json!({ "name": p.name, "title": p.title, "description": p.description, "version": p.version, "enabled": p.enabled, "trusted": p.trusted, "problems": p.problems }))
                    .collect::<Vec<_>>()))
            }
            "search_plugins" => Ok(json!(self
                .plugin_service()?
                .market(str_arg(&args, "query").unwrap_or(""))?
                .into_iter()
                .map(|p| json!({ "id": p.id, "title": p.title, "summary": p.summary, "tags": p.tags, "size": p.size }))
                .collect::<Vec<_>>())),
            "install_plugin" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                let p = self.plugin_service()?.install_with(
                    need(&args, "id")?,
                    scope,
                    dir.as_deref(),
                    &|_, _| {},
                )?;
                self.plugins_changed(dir.as_deref());
                Ok(json!({ "installed": p.name, "title": p.title, "trusted": p.trusted, "problems": p.problems, "missing": p.missing }))
            }
            "remove_plugin" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                let name = need(&args, "name")?;
                self.confirm(
                    format!("Gỡ plugin \"{name}\"?"),
                    format!("Remove the plugin \"{name}\"?"),
                )?;
                self.plugin_service()?.remove(name, scope, dir.as_deref())?;
                self.plugins_changed(dir.as_deref());
                Ok(json!(format!("Removed {name}.")))
            }
            "set_plugin_enabled" => {
                let scope = scope_arg(&args)?;
                let dir = self.skill_project(&args, scope)?;
                let enabled = args
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| AppError::msg("Missing argument: enabled"))?;
                let p = self.plugin_service()?.set_enabled(
                    need(&args, "name")?,
                    scope,
                    dir.as_deref(),
                    enabled,
                )?;
                self.plugins_changed(dir.as_deref());
                Ok(json!({ "name": p.name, "enabled": p.enabled }))
            }
            "set_language" => {
                let lang = need(&args, "lang")?;
                if lang != "vi" && lang != "en" {
                    return Err(AppError::msg("lang must be vi or en"));
                }
                self.ui.action(json!({ "type": "settings", "patch": { "lang": lang } }));
                Ok(json!(format!("Language set to {lang}.")))
            }
            other => Err(AppError::msg(format!("Unknown tool: {other}"))),
        }
    }
}
