use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::guide;
use super::registry::Compilers;
use crate::domain::catalog::{resolve_path_input, FileStat, Recent, SourceFile, Template};
use crate::domain::project::{
    Change, Conversation, Manifest, Resource, ResourceKind, Truth, ASSISTANT_KIND,
};
use crate::error::{AppError, AppResult};
use crate::ports::{ProjectStore, RecentStore, TemplateCatalog};
use crate::shared::{new_id, now_ms, safe_name};

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ProjectCommand {
    Rename {
        name: String,
    },
    SetLlm {
        llm: String,
    },
    AddTruth {
        paths: Vec<String>,
        description: String,
    },
    UpdateTruth {
        id: String,
        description: String,
    },
    RemoveTruth {
        id: String,
    },
    AddResourceFiles {
        paths: Vec<String>,
        title: String,
        description: String,
    },
    AddResourceLink {
        url: String,
        title: String,
        description: String,
    },
    UpdateResource {
        id: String,
        title: String,
        description: String,
    },
    RemoveResource {
        id: String,
    },
    UpdateConversation {
        id: String,
        title: Option<String>,
        pinned: Option<bool>,
        archived: Option<bool>,
    },
    DeleteConversation {
        id: String,
    },
}

pub struct NewProject {
    pub name: String,
    pub parent: PathBuf,
    pub llm: String,
    pub template: String,
    pub kind: String,
}

pub struct ProjectService {
    store: Arc<dyn ProjectStore>,
    recent: Arc<dyn RecentStore>,
    templates: Arc<dyn TemplateCatalog>,
    compilers: Compilers,
}

impl ProjectService {
    pub fn new(
        store: Arc<dyn ProjectStore>,
        recent: Arc<dyn RecentStore>,
        templates: Arc<dyn TemplateCatalog>,
        compilers: Compilers,
    ) -> Self {
        Self {
            store,
            recent,
            templates,
            compilers,
        }
    }

    pub fn list_recent(&self) -> Vec<Recent> {
        self.recent
            .list()
            .into_iter()
            .map(|mut r| {
                let dir = Path::new(&r.path);
                r.exists = self.store.exists(dir);
                r.has_pdf = r.exists && self.pdf_path(dir).map(|p| p.is_file()).unwrap_or(false);
                r
            })
            .collect()
    }

    pub fn remove_recent(&self, path: &str) {
        self.recent.remove(path);
    }

    pub fn list_templates(&self) -> Vec<Template> {
        let mut list = self.templates.list();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    fn touch_recent(&self, dir: &Path, m: &Manifest) {
        self.recent.touch(Recent {
            path: dir.to_string_lossy().to_string(),
            name: m.name.clone(),
            kind: m.kind().to_string(),
            llm: m.llm.clone(),
            opened: now_ms(),
            ..Default::default()
        });
    }

    pub fn create(&self, req: NewProject) -> AppResult<(PathBuf, Manifest)> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err(tr!("Chưa đặt tên dự án.", "The project has no name.").into());
        }
        let dir = req.parent.join(safe_name(&name));
        self.store.create_dir(&dir)?;
        let tpl = self.templates.instantiate(&req.template, &dir, &name)?;
        self.templates.install_skills(&dir)?;
        self.store.ensure_layout(&dir)?;
        let kind = if req.kind.is_empty() {
            tpl.kind.clone()
        } else {
            req.kind
        };
        let m = Manifest::new(
            name,
            kind,
            req.llm,
            req.template,
            tpl.main,
            new_id(),
            now_ms(),
        );
        self.compilers.for_kind(m.kind())?;
        self.store.save(&dir, &m)?;
        self.refresh_guide(&dir, &m)?;
        self.touch_recent(&dir, &m);
        Ok((dir, m))
    }

    pub fn manifest(&self, dir: &Path) -> AppResult<Manifest> {
        self.store.load(dir)
    }

    pub fn ensure_assistant(&self, dir: &Path, llm: &str) -> AppResult<Manifest> {
        if let Ok(m) = self.store.load(dir) {
            return Ok(m);
        }
        self.store.create_dir(dir)?;
        self.store.ensure_layout(dir)?;
        let m = Manifest::new(
            "OfficeLLM".into(),
            ASSISTANT_KIND.into(),
            llm.into(),
            String::new(),
            String::new(),
            new_id(),
            now_ms(),
        );
        self.store.save(dir, &m)?;
        Ok(m)
    }

    pub fn open(&self, dir: &Path) -> AppResult<Manifest> {
        let m = self.store.load(dir)?;
        self.store.ensure_layout(dir)?;
        self.refresh_guide(dir, &m)?;
        self.touch_recent(dir, &m);
        Ok(m)
    }

    pub fn refresh(&self, dir: &Path) -> AppResult<()> {
        let m = self.store.load(dir)?;
        self.refresh_guide(dir, &m)
    }

    fn refresh_guide(&self, dir: &Path, m: &Manifest) -> AppResult<()> {
        let src = guide::sources_with_texts(self.store.as_ref(), dir, m);
        guide::write_guide(self.store.as_ref(), &self.compilers, dir, m, &src)?;
        guide::sync_sources(
            self.store.clone(),
            self.compilers.clone(),
            dir.to_path_buf(),
        );
        Ok(())
    }

    fn resolve(&self, dir: &Path, cmd: ProjectCommand) -> AppResult<Change> {
        let now = now_ms();
        Ok(match cmd {
            ProjectCommand::Rename { name } => Change::Rename(name),
            ProjectCommand::SetLlm { llm } => Change::SetLlm(llm),
            ProjectCommand::AddTruth { paths, description } => {
                let found: Vec<FileStat> = self
                    .inspect_paths(dir, &paths)
                    .into_iter()
                    .filter(|f| f.exists)
                    .collect();
                if found.is_empty() {
                    return Err(tr!(
                        "Không tìm thấy đường dẫn nào trên máy.",
                        "None of these paths exist on this computer."
                    )
                    .into());
                }
                Change::AddTruth(
                    found
                        .into_iter()
                        .map(|f| Truth {
                            id: new_id(),
                            kind: self.store.entry_kind(Path::new(&f.path)),
                            path: f.path,
                            description: description.clone(),
                            added: now,
                        })
                        .collect(),
                )
            }
            ProjectCommand::UpdateTruth { id, description } => {
                Change::UpdateTruth { id, description }
            }
            ProjectCommand::RemoveTruth { id } => Change::RemoveTruth(id),
            ProjectCommand::AddResourceFiles {
                paths,
                title,
                description,
            } => {
                let many = paths.len() > 1;
                let mut items = vec![];
                for p in paths {
                    let src = PathBuf::from(&p);
                    let rel = self.store.import_resource(dir, &src)?;
                    let ext = src
                        .extension()
                        .map(|e| e.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let stem = src
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let title = if title.is_empty() || many {
                        stem
                    } else {
                        title.clone()
                    };
                    items.push(Resource {
                        id: new_id(),
                        kind: ResourceKind::from_extension(&ext),
                        path: rel,
                        url: String::new(),
                        title,
                        description: description.clone(),
                        added: now,
                    });
                }
                Change::AddResources(items)
            }
            ProjectCommand::AddResourceLink {
                url,
                title,
                description,
            } => Change::AddResources(vec![Resource {
                id: new_id(),
                kind: ResourceKind::Link,
                path: String::new(),
                url,
                title,
                description,
                added: now,
            }]),
            ProjectCommand::UpdateResource {
                id,
                title,
                description,
            } => Change::UpdateResource {
                id,
                title,
                description,
            },
            ProjectCommand::RemoveResource { id } => Change::RemoveResource(id),
            ProjectCommand::UpdateConversation {
                id,
                title,
                pinned,
                archived,
            } => Change::UpdateConversation {
                id,
                title,
                pinned,
                archived,
            },
            ProjectCommand::DeleteConversation { id } => {
                self.store.delete_log(dir, &id);
                Change::DeleteConversation(id)
            }
        })
    }

    pub fn apply(&self, dir: &Path, cmd: ProjectCommand) -> AppResult<Manifest> {
        let change = self.resolve(dir, cmd)?;
        let mut change = Some(change);
        let m = self.store.update(dir, &mut |m| {
            if let Some(c) = change.take() {
                m.apply(c);
            }
            Ok(())
        })?;
        self.refresh_guide(dir, &m)?;
        self.touch_recent(dir, &m);
        Ok(m)
    }

    pub fn create_conversation(
        &self,
        dir: &Path,
        llm: String,
        purpose: String,
    ) -> AppResult<Conversation> {
        let now = now_ms();
        let c = Conversation {
            id: new_id(),
            title: purpose.clone(),
            purpose,
            llm,
            created: now,
            updated: now,
            ..Default::default()
        };
        let add = c.clone();
        let mut change = Some(Change::AddConversation(add));
        self.store.update(dir, &mut |m| {
            if let Some(ch) = change.take() {
                m.apply(ch);
            }
            Ok(())
        })?;
        Ok(c)
    }

    pub fn history(&self, dir: &Path, conv: &str) -> Vec<serde_json::Value> {
        self.store.read_log(dir, conv)
    }

    fn pdf_path(&self, dir: &Path) -> AppResult<PathBuf> {
        let m = self.store.load(dir)?;
        Ok(self.compilers.for_kind(m.kind())?.output(dir, &m))
    }

    pub fn pdf_bytes(&self, dir: &Path) -> AppResult<Vec<u8>> {
        self.store
            .read_bytes(&self.pdf_path(dir)?)
            .map_err(|e| AppError::msg(tr!("Chưa có PDF: {}", "No PDF yet: {}", e)))
    }

    pub fn export_pdf(&self, dir: &Path, dest: &Path) -> AppResult<()> {
        let src = self.pdf_path(dir)?;
        if !src.is_file() {
            return Err(tr!(
                "Chưa có PDF để xuất. Hãy chờ build xong.",
                "There is no PDF to export yet. Wait for the build to finish."
            )
            .into());
        }
        self.store.copy_file(&src, dest)
    }

    pub fn source_files(&self, dir: &Path) -> AppResult<Vec<SourceFile>> {
        let m = self.store.load(dir)?;
        let c = self.compilers.for_kind(m.kind())?;
        Ok(self.store.source_files(dir, c.source_extensions()))
    }

    fn source_path(&self, dir: &Path, rel: &str) -> AppResult<()> {
        let m = self.store.load(dir)?;
        let c = self.compilers.for_kind(m.kind())?;
        if !c.is_source(Path::new(rel)) {
            return Err(tr!(
                "Không mở được tệp này trong trình soạn: {}",
                "This file cannot be opened in the editor: {}",
                rel
            )
            .into());
        }
        Ok(())
    }

    pub fn read_source(&self, dir: &Path, rel: &str) -> AppResult<String> {
        self.source_path(dir, rel)?;
        self.store.read_source(dir, rel)
    }

    pub fn write_source(&self, dir: &Path, rel: &str, text: &str) -> AppResult<()> {
        self.source_path(dir, rel)?;
        self.store.write_source(dir, rel, text)
    }

    pub fn save_attachment(&self, dir: &Path, name: &str, bytes: &[u8]) -> AppResult<PathBuf> {
        self.store.save_attachment(dir, name, bytes)
    }

    pub fn stat(&self, paths: &[String]) -> Vec<FileStat> {
        self.store.stat(paths)
    }

    pub fn inspect_paths(&self, dir: &Path, inputs: &[String]) -> Vec<FileStat> {
        let home = dirs::home_dir().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let resolved: Vec<String> = inputs
            .iter()
            .filter(|i| !i.trim().is_empty())
            .map(|i| {
                resolve_path_input(i, dir, &home)
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|p| seen.insert(p.clone()))
            .collect();
        self.store.stat(&resolved)
    }
}
