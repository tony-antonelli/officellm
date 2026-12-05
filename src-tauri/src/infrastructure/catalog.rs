use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::system::{copy_dir, walk_files};
use crate::domain::catalog::{DocType, Recent, Template, TemplatePreview, LOCALES_DIR};
use crate::domain::skill::{fits_language, frontmatter, SKILL_FILE};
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

pub(crate) fn instantiate_dir(
    dir: &Path,
    tpl: Template,
    dest: &Path,
    project_name: &str,
) -> AppResult<Template> {
    let files = dir.join("files");
    if files.is_dir() {
        copy_dir(&files, dest)?;
    }
    let overlay = dir.join(LOCALES_DIR).join(crate::shared::language());
    if overlay.is_dir() {
        copy_dir(&overlay, dest)?;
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

const PREVIEW_SLIDES: usize = 6;
const PREVIEW_MAX: u64 = 256 * 1024;

fn read_small(base: &Path, rel: &str) -> Option<String> {
    if rel.is_empty() || rel.starts_with('/') || rel.split(['/', '\\']).any(|p| p == "..") {
        return None;
    }
    let path = base.join(rel);
    if fs::metadata(&path).ok()?.len() > PREVIEW_MAX {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub(crate) fn preview_dir(dir: &Path, tpl: &Template) -> Option<TemplatePreview> {
    if tpl.kind != "slides" && tpl.kind != "reels" {
        return None;
    }
    let files = dir.join("files");
    let overlay = dir.join(LOCALES_DIR).join(crate::shared::language());
    let read = |rel: &str| read_small(&overlay, rel).or_else(|| read_small(&files, rel));
    let deck: serde_json::Value = serde_json::from_str(&read(&tpl.main)?).ok()?;
    let theme = deck
        .get("theme")
        .and_then(|v| v.as_str())
        .and_then(read)
        .unwrap_or_default();
    let list = deck.get(if tpl.kind == "reels" { "scenes" } else { "slides" })?;
    let slides: Vec<String> = list
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().or_else(|| v.get("file").and_then(|f| f.as_str())))
        .filter_map(read)
        .take(PREVIEW_SLIDES)
        .collect();
    (!slides.is_empty()).then_some(TemplatePreview { theme, slides })
}

pub(crate) fn not_found(id: &str) -> AppError {
    AppError::msg(tr!(
        "Không tìm thấy mẫu \"{}\".",
        "Template \"{}\" not found.",
        id
    ))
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
        tpl.source = "bundled".into();
        Some(tpl.localized(crate::shared::language()))
    }
}

impl TemplateCatalog for BundledCatalog {
    fn list(&self) -> Vec<Template> {
        fs::read_dir(self.templates_dir())
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| self.read_template(&e.file_name().to_string_lossy()))
                    .filter(|t| t.offered_in(crate::shared::language()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn doc_types(&self) -> Vec<DocType> {
        fs::read_to_string(self.root.join("doc-types.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn instantiate(&self, id: &str, dest: &Path, project_name: &str) -> AppResult<Template> {
        let tpl = self.read_template(id).ok_or_else(|| not_found(id))?;
        instantiate_dir(&self.templates_dir().join(id), tpl, dest, project_name)
    }

    fn preview(&self, id: &str) -> AppResult<Option<TemplatePreview>> {
        let tpl = self.read_template(id).ok_or_else(|| not_found(id))?;
        Ok(preview_dir(&self.templates_dir().join(id), &tpl))
    }

    fn install_skills(&self, dest: &Path) -> AppResult<()> {
        install_skills_for(&self.root.join("skills"), dest, crate::shared::language())
    }
}

fn install_skills_for(src: &Path, dest: &Path, lang: &str) -> AppResult<()> {
    let Ok(entries) = fs::read_dir(src) else {
        return Ok(());
    };
    let out = dest.join(".claude").join("skills");
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let Ok(text) = fs::read_to_string(dir.join(SKILL_FILE)) else {
            continue;
        };
        if !fits_language(&frontmatter(&text).languages, lang) {
            continue;
        }
        if let Some(name) = dir.file_name() {
            copy_dir(&dir, &out.join(name))?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn test_resources() -> Option<PathBuf> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let content = base.join("content").join("resources");
    if !content.join("templates").is_dir() || !content.join("skills").is_dir() {
        return None;
    }
    let root =
        std::env::temp_dir().join(format!("officellm-resources-{}", crate::shared::new_id()));
    copy_dir(&content.join("templates"), &root.join("templates")).ok()?;
    copy_dir(&content.join("skills"), &root.join("skills")).ok()?;
    fs::copy(
        base.join("resources").join("doc-types.json"),
        root.join("doc-types.json"),
    )
    .ok()?;
    Some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_only_skills_for_the_language() {
        let root =
            std::env::temp_dir().join(format!("officellm-skills-{}", crate::shared::new_id()));
        let src = root.join("src");
        for (name, langs) in [
            ("both", "languages: [vi, en]\n"),
            ("vi-only", "languages: [vi]\n"),
            ("any", ""),
        ] {
            fs::create_dir_all(src.join(name)).unwrap();
            fs::write(
                src.join(name).join(SKILL_FILE),
                format!("---\nname: {name}\n{langs}---\n"),
            )
            .unwrap();
        }
        for (lang, want) in [
            ("en", vec!["any", "both"]),
            ("vi", vec!["any", "both", "vi-only"]),
        ] {
            let dest = root.join(lang);
            install_skills_for(&src, &dest, lang).unwrap();
            let mut got: Vec<String> = fs::read_dir(dest.join(".claude").join("skills"))
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            got.sort();
            assert_eq!(got, want);
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
