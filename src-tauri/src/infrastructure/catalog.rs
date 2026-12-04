use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use super::system::{copy_dir, walk_files};
use crate::domain::catalog::{Recent, Template};
use crate::error::{AppError, AppResult};
use crate::ports::{RecentStore, TemplateCatalog};

const RECENT_LIMIT: usize = 50;
const NAME_PLACEHOLDER: &str = "{{TEN_DU_AN}}";
const TEXT_EXT: [&str; 7] = ["tex", "md", "txt", "bib", "html", "css", "json"];

pub struct JsonRecentStore {
    file: PathBuf,
    io: Mutex<()>,
}

impl JsonRecentStore {
    pub fn new(file: PathBuf) -> Self {
        if let Some(d) = file.parent() {
            let _ = fs::create_dir_all(d);
        }
        Self {
            file,
            io: Mutex::new(()),
        }
    }

    fn read(&self) -> Vec<Recent> {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn write(&self, list: &[Recent]) {
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = fs::write(&self.file, s);
        }
    }
}

impl RecentStore for JsonRecentStore {
    fn list(&self) -> Vec<Recent> {
        self.read()
    }

    fn touch(&self, entry: Recent) {
        let _g = self.io.lock().unwrap();
        let mut list = self.read();
        list.retain(|r| r.path != entry.path);
        list.insert(0, entry);
        list.truncate(RECENT_LIMIT);
        self.write(&list);
    }

    fn remove(&self, path: &str) {
        let _g = self.io.lock().unwrap();
        let mut list = self.read();
        list.retain(|r| r.path != path);
        self.write(&list);
    }
}

pub struct BundledCatalog {
    root: PathBuf,
}

impl BundledCatalog {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn templates_dir(&self) -> PathBuf {
        self.root.join("templates")
    }

    fn read_template(&self, id: &str) -> Option<Template> {
        let t = fs::read_to_string(self.templates_dir().join(id).join("template.json")).ok()?;
        let mut tpl: Template = serde_json::from_str(&t).ok()?;
        tpl.id = id.to_string();
        Some(tpl)
    }
}

impl TemplateCatalog for BundledCatalog {
    fn list(&self) -> Vec<Template> {
        fs::read_dir(self.templates_dir())
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| self.read_template(&e.file_name().to_string_lossy()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn instantiate(
        &self,
        id: &str,
        dest: &std::path::Path,
        project_name: &str,
    ) -> AppResult<Template> {
        let tpl = self.read_template(id).ok_or_else(|| {
            AppError::msg(tr!(
                "Không thấy mẫu \"{}\".",
                "Template \"{}\" not found.",
                id
            ))
        })?;
        let files = self.templates_dir().join(id).join("files");
        if files.is_dir() {
            copy_dir(&files, dest)?;
        }
        for f in walk_files(dest, &TEXT_EXT) {
            if let Ok(t) = fs::read_to_string(&f) {
                if t.contains(NAME_PLACEHOLDER) {
                    fs::write(&f, t.replace(NAME_PLACEHOLDER, project_name))?;
                }
            }
        }
        Ok(tpl)
    }

    fn install_skills(&self, dest: &std::path::Path) -> AppResult<()> {
        let skills = self.root.join("skills");
        if skills.is_dir() {
            copy_dir(&skills, &dest.join(".claude").join("skills"))?;
        }
        Ok(())
    }
}
