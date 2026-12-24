use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::guide;
use super::registry::Compilers;
use super::skills::SkillService;
use crate::domain::catalog::{
    resolve_path_input, DocType, FileStat, Recent, SourceFile, Template, TemplatePreview,
};
use crate::domain::project::{
    Change, Conversation, Manifest, Resource, ResourceKind, Suggestion, Truth, ASSISTANT_KIND,
};
use crate::domain::skill::SkillScope;
use crate::domain::sync::{merge_file, Overlap, LEGACY_SHARED_DIR, SHARED_DIR};
use crate::error::{AppError, AppResult};
use crate::ports::{DocumentPacker, ProjectStore, RecentStore, TemplateCatalog};
use crate::shared::{new_id, now_ms, safe_name};

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ProjectCommand {
    Rename {
        name: String,
    },
    SetDescription {
        description: String,
    },
    DismissSuggestion {
        kind: String,
        id: String,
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
    AttachTruth {
        id: String,
        path: String,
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
    pub doc_type: String,
    pub description: String,
}

pub const DESCRIPTION_MAX: usize = 2000;

pub struct ProjectService {
    packer: std::sync::OnceLock<Arc<dyn DocumentPacker>>,
    skills: std::sync::OnceLock<Arc<SkillService>>,
    store: Arc<dyn ProjectStore>,
    recent: Arc<dyn RecentStore>,
    templates: Arc<dyn TemplateCatalog>,
    compilers: Compilers,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct SavedSource {
    pub text: String,
    pub merged: bool,
    pub overlapped: bool,
}

pub fn save_merged(
    store: &dyn ProjectStore,
    dir: &Path,
    rel: &str,
    text: &str,
    base: Option<&str>,
) -> AppResult<SavedSource> {
    let gate = crate::shared::file_gate(dir);
    let _held = gate.lock().unwrap_or_else(|e| e.into_inner());
    let disk = store.read_source(dir, rel).ok();
    let (out, overlapped) = match (base, disk.as_deref()) {
        (Some(b), Some(d)) if d != b && d != text => merge_file(rel, b, text, d, Overlap::Local),
        _ => (text.to_string(), false),
    };
    if disk.as_deref() != Some(out.as_str()) {
        store.write_source(dir, rel, &out)?;
    }
    Ok(SavedSource {
        merged: out != text,
        overlapped,
        text: out,
    })
}

impl ProjectService {
    pub fn new(
        store: Arc<dyn ProjectStore>,
        recent: Arc<dyn RecentStore>,
        templates: Arc<dyn TemplateCatalog>,
        compilers: Compilers,
    ) -> Self {
        Self {
            packer: std::sync::OnceLock::new(),
            skills: std::sync::OnceLock::new(),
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
                r.exists = if r.package.is_empty() {
                    self.store.exists(dir)
                } else {
                    Path::new(&r.package).is_file()
                };
                r.has_pdf = r.exists && self.pdf_path(dir).map(|p| p.is_file()).unwrap_or(false);
                r
            })
            .collect()
    }

    pub fn remove_recent(&self, path: &str) {
        self.recent.remove(path);
    }

    pub fn doc_types(&self) -> Vec<DocType> {
        self.templates.doc_types()
    }

    pub fn list_templates(&self) -> Vec<Template> {
        let mut list = self.templates.list();
        list.sort_by(|a, b| {
            let (ma, mb) = (a.source == "market", b.source == "market");
            mb.cmp(&ma).then_with(|| {
                if ma && mb {
                    std::cmp::Ordering::Equal
                } else {
                    a.name.cmp(&b.name)
                }
            })
        });
        list
    }

    pub fn template_preview(&self, id: &str) -> AppResult<Option<TemplatePreview>> {
        self.templates.preview(id)
    }

    fn touch_recent(&self, dir: &Path, m: &Manifest) {
        let package = std::fs::read(dir.join(".officellm/package.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.get("source").and_then(|s| s.as_str()).map(str::to_string))
            .unwrap_or_default();
        self.recent.touch(Recent {
            path: dir.to_string_lossy().to_string(),
            package,
            name: m.name.clone(),
            kind: m.kind().to_string(),
            llm: m.llm.clone(),
            opened: now_ms(),
            ..Default::default()
        });
    }

    pub fn use_packer(&self, packer: Arc<dyn DocumentPacker>) {
        let _ = self.packer.set(packer);
    }

    pub fn use_skills(&self, skills: Arc<SkillService>) {
        let _ = self.skills.set(skills);
    }

    fn install_template_skills(&self, dir: &Path, ids: &[String]) -> Vec<Suggestion> {
        let Some(skills) = self.skills.get() else {
            return Vec::new();
        };
        ids.iter()
            .filter(|id| !id.trim().is_empty())
            .filter_map(
                |id| match skills.install(id, SkillScope::Project, Some(dir)) {
                    Ok(_) => None,
                    Err(e) => {
                        eprintln!("officellm template skill {id}: {e}");
                        Some(Suggestion {
                            kind: "skill".into(),
                            id: id.clone(),
                            title: id.clone(),
                            reason: super::suggest::REASON_TEMPLATE.into(),
                        })
                    }
                },
            )
            .collect()
    }

    pub fn packer(&self) -> Option<Arc<dyn DocumentPacker>> {
        self.packer.get().cloned()
    }

    pub fn create(&self, req: NewProject) -> AppResult<(PathBuf, Manifest)> {
        let Some(packer) = self.packer() else {
            return self.create_in(req);
        };
        let staging = std::env::temp_dir().join(format!("officellm-new-{}", new_id()));
        let dest = document_path(&req.parent, &req.name);
        let name = req.name.trim().to_string();
        let result = self
            .create_in(NewProject {
                parent: staging.clone(),
                ..req
            })
            .and_then(|(dir, m)| {
                self.recent.remove(&dir.to_string_lossy());
                let work = packer.pack(&dir, &dest, &name)?;
                self.refresh_guide(&work, &m)?;
                self.touch_recent(&work, &m);
                Ok((work, m))
            });
        let _ = std::fs::remove_dir_all(&staging);
        result
    }

    fn create_in(&self, req: NewProject) -> AppResult<(PathBuf, Manifest)> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err(tr!("Hãy đặt tên cho dự án.", "The project has no name.").into());
        }
        let dir = req.parent.join(safe_name(&name));
        self.store.create_dir(&dir)?;
        let tpl = self.templates.instantiate(&req.template, &dir, &name)?;
        let missing = self.install_template_skills(&dir, &tpl.skills);
        self.store.ensure_layout(&dir)?;
        let kind = if req.kind.is_empty() {
            tpl.kind.clone()
        } else {
            req.kind
        };
        let mut m = Manifest::new(
            name,
            kind,
            req.llm,
            req.template,
            tpl.main,
            new_id(),
            now_ms(),
        );
        m.doc_types = if req.doc_type.trim().is_empty() {
            tpl.doc_types
        } else {
            vec![req.doc_type.trim().to_string()]
        };
        m.description = req
            .description
            .trim()
            .chars()
            .take(DESCRIPTION_MAX)
            .collect();
        m.suggestions = missing;
        self.compilers.for_kind(m.kind())?;
        self.store.save(&dir, &m)?;
        self.refresh_guide(&dir, &m)?;
        self.touch_recent(&dir, &m);
        Ok((dir, m))
    }

    pub fn settle(&self, dir: &Path) -> bool {
        guide::settle(dir, std::time::Duration::from_secs(20))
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

    pub fn rebase(&self, dir: &Path, from: Option<&Path>) -> AppResult<Manifest> {
        rebase_paths(self.store.as_ref(), dir, from)
    }

    pub fn open(&self, dir: &Path) -> AppResult<Manifest> {
        let _ = self.rebase(dir, None);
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
            ProjectCommand::SetDescription { description } => {
                Change::SetDescription(description.trim().chars().take(DESCRIPTION_MAX).collect())
            }
            ProjectCommand::DismissSuggestion { kind, id } => Change::DropSuggestion { kind, id },
            ProjectCommand::SetLlm { llm } => Change::SetLlm(llm),
            ProjectCommand::AddTruth { paths, description } => {
                let found: Vec<FileStat> = self
                    .inspect_paths(dir, &paths)
                    .into_iter()
                    .filter(|f| f.exists)
                    .collect();
                if found.is_empty() {
                    return Err(tr!(
                        "Không tìm thấy tệp hay thư mục nào ở các đường dẫn này.",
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
                            ..Default::default()
                        })
                        .collect(),
                )
            }
            ProjectCommand::UpdateTruth { id, description } => {
                Change::UpdateTruth { id, description }
            }
            ProjectCommand::RemoveTruth { id } => Change::RemoveTruth(id),
            ProjectCommand::AttachTruth { id, path } => {
                let Some(found) = self
                    .inspect_paths(dir, std::slice::from_ref(&path))
                    .into_iter()
                    .find(|f| f.exists)
                else {
                    return Err(tr!(
                        "Không tìm thấy tệp hay thư mục ở đường dẫn này.",
                        "This path does not exist on this computer."
                    )
                    .into());
                };
                Change::AttachTruth {
                    id,
                    kind: self.store.entry_kind(Path::new(&found.path)),
                    path: found.path,
                }
            }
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
                        origin: String::new(),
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
                origin: String::new(),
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
        let copy = match &cmd {
            ProjectCommand::RemoveTruth { id } | ProjectCommand::RemoveResource { id } => self
                .store
                .load(dir)
                .ok()
                .and_then(|m| shared_copy(dir, &m, id)),
            _ => None,
        };
        let change = self.resolve(dir, cmd)?;
        let mut change = Some(change);
        let m = self.store.update(dir, &mut |m| {
            if let Some(c) = change.take() {
                m.apply(c);
            }
            Ok(())
        })?;
        if let Some(p) = copy {
            if p.is_dir() {
                std::fs::remove_dir_all(&p)?;
            } else if p.is_file() {
                std::fs::remove_file(&p)?;
            }
        }
        self.refresh_guide(dir, &m)?;
        self.touch_recent(dir, &m);
        Ok(m)
    }

    pub fn create_conversation(
        &self,
        dir: &Path,
        llm: String,
        purpose: String,
        learn: bool,
    ) -> AppResult<Conversation> {
        let now = now_ms();
        let c = Conversation {
            id: new_id(),
            title: purpose.clone(),
            purpose,
            llm,
            learn,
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

    pub fn verify_citations(
        &self,
        dir: &Path,
        cites: &[crate::domain::cite::CiteRequest],
    ) -> Vec<crate::domain::cite::CiteCheck> {
        super::learn::verify(self.store.as_ref(), dir, cites)
    }

    pub fn history(&self, dir: &Path, conv: &str) -> Vec<serde_json::Value> {
        self.store.read_log(dir, conv)
    }

    fn pdf_path(&self, dir: &Path) -> AppResult<PathBuf> {
        let m = self.store.load(dir)?;
        Ok(self.compilers.for_kind(m.kind())?.output(dir, &m))
    }

    pub fn output_file(&self, dir: &Path) -> AppResult<PathBuf> {
        self.pdf_path(dir)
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
                "Chưa có PDF để xuất. Hãy chờ PDF tạo xong.",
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
                "Không mở được tệp này để soạn: {}",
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

    pub fn save_source(
        &self,
        dir: &Path,
        rel: &str,
        text: &str,
        base: Option<&str>,
    ) -> AppResult<SavedSource> {
        self.source_path(dir, rel)?;
        save_merged(self.store.as_ref(), dir, rel, text, base)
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

fn shared_copy(dir: &Path, m: &Manifest, id: &str) -> Option<PathBuf> {
    let raw = m
        .truth
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.path.clone())
        .or_else(|| {
            m.resources
                .iter()
                .find(|r| r.id == id)
                .map(|r| r.path.clone())
        })?;
    let p = Path::new(&raw);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    };
    let base = crate::application::sync::shared_dir(dir);
    let rel = abs.strip_prefix(&base).ok()?;
    let safe = rel.components().count() > 0
        && rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    safe.then_some(abs)
}

pub fn document_path(parent: &Path, name: &str) -> PathBuf {
    let base = safe_name(name.trim());
    let base = if base.is_empty() {
        "OfficeLLM".to_string()
    } else {
        base
    };
    (1..)
        .map(|n| {
            if n == 1 {
                parent.join(format!("{base}.oflm"))
            } else {
                parent.join(format!("{base} ({n}).oflm"))
            }
        })
        .find(|p| !p.exists() && !p.with_extension("").exists())
        .unwrap_or_else(|| parent.join(format!("{base}-{}.oflm", new_id())))
}

#[cfg(test)]
mod shared_copy_tests {
    use super::*;
    use crate::domain::project::{EntryKind, Truth};

    #[test]
    fn only_copies_inside_the_shared_folder_are_deleted() {
        let dir = std::env::temp_dir().join(format!("oflm-copy-{}", std::process::id()));
        let mut m = Manifest::new(
            "x".into(),
            "docs".into(),
            String::new(),
            String::new(),
            String::new(),
            "p".into(),
            0,
        );
        for (id, path) in [
            ("in", dir.join("sources/Kho").to_string_lossy().to_string()),
            ("root", dir.join("sources").to_string_lossy().to_string()),
            ("out", "/Users/someone/Kho".to_string()),
            (
                "up",
                dir.join("sources/../main.tex")
                    .to_string_lossy()
                    .to_string(),
            ),
        ] {
            m.truth.push(Truth {
                id: id.into(),
                path,
                kind: EntryKind::Folder,
                ..Default::default()
            });
        }
        assert_eq!(shared_copy(&dir, &m, "in"), Some(dir.join("sources/Kho")));
        assert_eq!(shared_copy(&dir, &m, "root"), None);
        assert_eq!(shared_copy(&dir, &m, "out"), None);
        assert_eq!(shared_copy(&dir, &m, "up"), None);
        assert_eq!(shared_copy(&dir, &m, "missing"), None);
    }
}

#[cfg(test)]
mod document_path_tests {
    use super::*;

    #[test]
    fn picks_a_free_name_next_to_existing_files_and_folders() {
        let dir = std::env::temp_dir().join(format!("docpath-{}", new_id()));
        std::fs::create_dir_all(dir.join("Đồ án")).unwrap();
        std::fs::write(dir.join("Báo cáo.oflm"), "").unwrap();
        assert_eq!(document_path(&dir, "Báo cáo"), dir.join("Báo cáo (2).oflm"));
        assert_eq!(document_path(&dir, "Đồ án"), dir.join("Đồ án (2).oflm"));
        assert_eq!(document_path(&dir, "  Mới "), dir.join("Mới.oflm"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn rebase_paths(
    store: &dyn ProjectStore,
    dir: &Path,
    from: Option<&Path>,
) -> AppResult<Manifest> {
    let m = store.load(dir)?;
    let synced: Vec<(String, String)> = store
        .read_sync_state(dir)
        .and_then(|st| st.base_meta)
        .map(|b| {
            b.truth
                .iter()
                .map(|t| (t.id.clone(), t.path.clone()))
                .chain(b.resources.iter().map(|r| (r.id.clone(), r.path.clone())))
                .collect()
        })
        .unwrap_or_default();
    let fix = |id: &str, raw: &str| -> Option<String> {
        let p = Path::new(raw);
        if !p.is_absolute() || p.starts_with(dir) {
            return None;
        }
        if let Some(rel) = from.and_then(|f| p.strip_prefix(f).ok()) {
            return Some(dir.join(rel).to_string_lossy().to_string());
        }
        if p.exists() {
            return None;
        }
        if let Some((_, rel)) = synced.iter().find(|(i, r)| i == id && is_rel(r)) {
            return Some(dir.join(rel).to_string_lossy().to_string());
        }
        let parts: Vec<_> = p.components().collect();
        let at = parts.iter().rposition(|c| {
            let c = c.as_os_str();
            c == SHARED_DIR || c == LEGACY_SHARED_DIR
        })?;
        let cand = parts[at..]
            .iter()
            .fold(dir.to_path_buf(), |acc, c| acc.join(c));
        cand.exists().then(|| cand.to_string_lossy().to_string())
    };
    let stale = m.truth.iter().any(|t| fix(&t.id, &t.path).is_some())
        || m.resources.iter().any(|r| fix(&r.id, &r.path).is_some());
    if !stale {
        return Ok(m);
    }
    store.update(dir, &mut |m| {
        for t in m.truth.iter_mut() {
            if let Some(p) = fix(&t.id, &t.path) {
                t.path = p;
            }
        }
        for r in m.resources.iter_mut() {
            if let Some(p) = fix(&r.id, &r.path) {
                r.path = p;
            }
        }
        Ok(())
    })
}

fn is_rel(path: &str) -> bool {
    let p = Path::new(path);
    !path.is_empty()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod rebase_tests {
    use super::*;
    use crate::domain::project::{EntryKind, Truth};
    use crate::infrastructure::fs_store::FsProjectStore;

    #[test]
    fn paths_into_the_old_folder_follow_the_project() {
        let base = std::env::temp_dir().join(format!("oflm-rebase-{}", new_id()));
        let old = base.join("cu");
        let dir = base.join("moi");
        std::fs::create_dir_all(dir.join("tri-thuc/Kho")).unwrap();
        let store = FsProjectStore::default();
        let mut m = Manifest::new(
            "x".into(),
            "docs".into(),
            String::new(),
            String::new(),
            String::new(),
            "p".into(),
            0,
        );
        for (id, path) in [
            ("in", old.join("tri-thuc/Kho").to_string_lossy().to_string()),
            ("out", "/Users/someone/Kho".to_string()),
        ] {
            m.truth.push(Truth {
                id: id.into(),
                path,
                kind: EntryKind::Folder,
                ..Default::default()
            });
        }
        store.save(&dir, &m).unwrap();
        let got = rebase_paths(&store, &dir, None).unwrap();
        let path = |id: &str| got.truth.iter().find(|t| t.id == id).unwrap().path.clone();
        assert_eq!(Path::new(&path("in")), dir.join("tri-thuc/Kho").as_path());
        assert_eq!(path("out"), "/Users/someone/Kho");
        let _ = std::fs::remove_dir_all(base);
    }
}
