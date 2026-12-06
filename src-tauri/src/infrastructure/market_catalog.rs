use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::catalog::{instantiate_dir, not_found, BundledCatalog};
use super::fs_skills::unpack;
use crate::domain::catalog::{DocType, RemoteCatalog, RemoteTemplate, Template, TemplatePreview};
use crate::error::AppResult;
use crate::ports::{CatalogSource, TemplateCatalog};
use crate::shared::new_id;

const FRESH: Duration = Duration::from_secs(60);
const CACHE_FILE: &str = "catalog.json";

fn cache_file() -> String {
    match crate::shared::language() {
        "vi" => CACHE_FILE.to_string(),
        lang => format!("catalog.{lang}.json"),
    }
}

pub struct MarketCatalog {
    bundled: BundledCatalog,
    source: Arc<dyn CatalogSource>,
    cache: PathBuf,
    last: Mutex<Option<(Instant, &'static str, RemoteCatalog)>>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '+'))
        && !s.starts_with('.')
}

fn to_template(r: &RemoteTemplate) -> Template {
    Template {
        id: r.id.clone(),
        name: r.title.clone(),
        description: r.summary.clone(),
        kind: r.kind.clone(),
        main: r.main.clone(),
        doc_types: r.doc_types.clone(),
        version: r.version.clone(),
        source: "market".into(),
        skills: r.skills.clone(),
        ..Template::default()
    }
}

impl MarketCatalog {
    pub fn new(bundled: BundledCatalog, source: Arc<dyn CatalogSource>, cache: PathBuf) -> Self {
        Self {
            bundled,
            source,
            cache,
            last: Mutex::new(None),
        }
    }

    fn read_cache(&self) -> Option<RemoteCatalog> {
        let t = fs::read_to_string(self.cache.join(cache_file())).ok()?;
        serde_json::from_str(&t).ok()
    }

    fn remote(&self) -> Option<RemoteCatalog> {
        let lang = crate::shared::language();
        if let Some((at, l, c)) = self.last.lock().unwrap().as_ref() {
            if at.elapsed() < FRESH && *l == lang {
                return Some(c.clone());
            }
        }
        match self.source.catalog() {
            Ok(c) => {
                let _ = fs::create_dir_all(&self.cache);
                if let Ok(t) = serde_json::to_string(&c) {
                    let _ = fs::write(self.cache.join(cache_file()), t);
                }
                *self.last.lock().unwrap() = Some((Instant::now(), lang, c.clone()));
                Some(c)
            }
            Err(_) => self.read_cache(),
        }
    }

    fn unpacked(&self, t: &RemoteTemplate) -> AppResult<PathBuf> {
        if !safe_segment(&t.id) || !safe_segment(&t.version) {
            return Err(not_found(&t.id));
        }
        let dir = self.cache.join("templates").join(&t.id).join(&t.version);
        if dir.join("template.json").is_file() || dir.join("files").is_dir() {
            return Ok(dir);
        }
        let archive = self.source.template_archive(&t.id)?;
        let expected = if t.sha256.is_empty() {
            &archive.sha256
        } else {
            &t.sha256
        };
        if !expected.is_empty() && hex(&Sha256::digest(&archive.bytes)) != *expected {
            return Err(tr!(
                "Mẫu tải về bị lỗi. Hãy thử lại.",
                "The downloaded template does not match its checksum. Please try again."
            )
            .into());
        }
        let staging = self.cache.join("templates").join(format!(".{}", new_id()));
        fs::create_dir_all(&staging)?;
        if let Err(e) = unpack(&archive.bytes, &staging) {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&staging, &dir)?;
        Ok(dir)
    }
}

impl TemplateCatalog for MarketCatalog {
    fn list(&self) -> Vec<Template> {
        let remote: Vec<Template> = self
            .remote()
            .map(|c| c.templates.iter().map(to_template).collect())
            .unwrap_or_default();
        let mut list = remote.clone();
        list.extend(
            self.bundled
                .list()
                .into_iter()
                .filter(|b| !remote.iter().any(|r| r.id == b.id)),
        );
        list
    }

    fn doc_types(&self) -> Vec<DocType> {
        let bundled = self.bundled.doc_types();
        match self.remote() {
            Some(c) if !c.doc_types.is_empty() => {
                let mut list = c.doc_types;
                for d in bundled {
                    if !list.iter().any(|x| x.id == d.id) {
                        list.push(d);
                    }
                }
                list
            }
            _ => bundled,
        }
    }

    fn instantiate(&self, id: &str, dest: &Path, project_name: &str) -> AppResult<Template> {
        let found = self
            .remote()
            .and_then(|c| c.templates.into_iter().find(|t| t.id == id));
        let Some(remote) = found else {
            return self.bundled.instantiate(id, dest, project_name);
        };
        match self.unpacked(&remote) {
            Ok(dir) => instantiate_dir(&dir, to_template(&remote), dest, project_name),
            Err(e) => self
                .bundled
                .instantiate(id, dest, project_name)
                .map_err(|_| e),
        }
    }

    fn preview(&self, id: &str) -> AppResult<Option<TemplatePreview>> {
        let found = self
            .remote()
            .and_then(|c| c.templates.into_iter().find(|t| t.id == id));
        let Some(remote) = found else {
            return self.bundled.preview(id);
        };
        if !matches!(remote.kind.as_str(), "slides" | "reels")
            || !safe_segment(&remote.id)
            || !safe_segment(&remote.version)
        {
            return Ok(None);
        }
        let file = self
            .cache
            .join("templates")
            .join(&remote.id)
            .join(format!("{}.preview.json", remote.version));
        if let Some(p) = fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<TemplatePreview>(&t).ok())
        {
            return Ok(Some(p));
        }
        let Some(p) = self.source.template_preview(&remote.id)? else {
            return Ok(None);
        };
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(t) = serde_json::to_string(&p) {
            let _ = fs::write(&file, t);
        }
        Ok(Some(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::Localized;
    use crate::infrastructure::fs_skills::zip_of;
    use crate::ports::SkillArchive;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct FakeSource {
        online: AtomicBool,
        downloads: AtomicUsize,
        previews: AtomicUsize,
        zip: Vec<u8>,
    }

    impl FakeSource {
        fn catalog_value(&self) -> RemoteCatalog {
            RemoteCatalog {
                doc_types: vec![DocType {
                    id: "cv".into(),
                    kind: "docs".into(),
                    label: Localized {
                        vi: "CV".into(),
                        en: "Résumé".into(),
                    },
                    hint: Localized::default(),
                }],
                templates: vec![
                    RemoteTemplate {
                        id: "cv-mau".into(),
                        title: "CV mẫu".into(),
                        summary: "Một trang".into(),
                        kind: "docs".into(),
                        doc_types: vec!["cv".into()],
                        main: "main.tex".into(),
                        version: "1.0.0-abc".into(),
                        sha256: hex(&Sha256::digest(&self.zip)),
                        skills: vec![],
                    },
                    RemoteTemplate {
                        id: "slides-mau".into(),
                        title: "Slide mẫu".into(),
                        summary: "Bìa".into(),
                        kind: "slides".into(),
                        doc_types: vec![],
                        main: "deck.json".into(),
                        version: "1.0.0-def".into(),
                        sha256: String::new(),
                        skills: vec![],
                    },
                ],
            }
        }
    }

    impl CatalogSource for FakeSource {
        fn catalog(&self) -> AppResult<RemoteCatalog> {
            if self.online.load(Ordering::SeqCst) {
                Ok(self.catalog_value())
            } else {
                Err(crate::error::AppError::msg("offline"))
            }
        }
        fn template_archive(&self, _: &str) -> AppResult<SkillArchive> {
            self.downloads.fetch_add(1, Ordering::SeqCst);
            Ok(SkillArchive {
                bytes: self.zip.clone(),
                version: "1.0.0-abc".into(),
                sha256: String::new(),
            })
        }
        fn template_preview(&self, id: &str) -> AppResult<Option<TemplatePreview>> {
            self.previews.fetch_add(1, Ordering::SeqCst);
            Ok((id == "slides-mau").then(|| TemplatePreview {
                theme: ".slide{}".into(),
                slides: vec!["<section class=\"slide\">A</section>".into()],
            }))
        }
    }

    #[test]
    fn merges_server_templates_caches_them_and_works_offline() {
        let Some(bundled) = crate::infrastructure::catalog::test_resources() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("officellm-catalog-{}", new_id()));
        let source = Arc::new(FakeSource {
            online: AtomicBool::new(true),
            downloads: AtomicUsize::new(0),
            previews: AtomicUsize::new(0),
            zip: zip_of(&[
                ("template.json", br#"{"name":"CV"}"#),
                ("files/main.tex", b"\\title{{{TEN_DU_AN}}}"),
            ]),
        });
        let catalog = MarketCatalog::new(
            BundledCatalog::new(bundled.clone()),
            source.clone(),
            root.join("cache"),
        );

        let list = catalog.list();
        let cv = list.iter().find(|t| t.id == "cv-mau").unwrap();
        assert_eq!(
            (cv.source.as_str(), cv.doc_types.clone()),
            ("market", vec!["cv".to_string()])
        );
        assert!(list
            .iter()
            .any(|t| t.id == "do-an-ptit" && t.source == "bundled" && t.doc_types == ["thesis"]));
        assert_eq!(catalog.doc_types()[0].id, "cv");

        let dest = root.join("p1");
        fs::create_dir_all(&dest).unwrap();
        let tpl = catalog.instantiate("cv-mau", &dest, "Nguyễn A").unwrap();
        assert_eq!(tpl.doc_types, ["cv"]);
        assert_eq!(
            fs::read_to_string(dest.join("main.tex")).unwrap(),
            "\\title{Nguyễn A}"
        );

        source.online.store(false, Ordering::SeqCst);
        let offline = MarketCatalog::new(
            BundledCatalog::new(bundled.clone()),
            source.clone(),
            root.join("cache"),
        );
        assert!(offline.list().iter().any(|t| t.id == "cv-mau"));
        let dest2 = root.join("p2");
        fs::create_dir_all(&dest2).unwrap();
        offline.instantiate("cv-mau", &dest2, "B").unwrap();
        assert_eq!(source.downloads.load(Ordering::SeqCst), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn falls_back_to_bundled_without_a_server() {
        let Some(bundled) = crate::infrastructure::catalog::test_resources() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("officellm-catalog-{}", new_id()));
        let source = Arc::new(FakeSource {
            online: AtomicBool::new(false),
            downloads: AtomicUsize::new(0),
            previews: AtomicUsize::new(0),
            zip: Vec::new(),
        });
        let catalog =
            MarketCatalog::new(BundledCatalog::new(bundled.clone()), source, root.clone());
        assert!(catalog.list().iter().all(|t| t.source == "bundled"));
        let ids: Vec<String> = catalog.doc_types().into_iter().map(|d| d.id).collect();
        assert_eq!(
            ids,
            ["thesis", "report", "paper", "essay", "defense", "talk", "short"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn previews_come_from_the_server_and_are_cached_per_version() {
        let Some(bundled) = crate::infrastructure::catalog::test_resources() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("officellm-catalog-{}", new_id()));
        let source = Arc::new(FakeSource {
            online: AtomicBool::new(true),
            downloads: AtomicUsize::new(0),
            previews: AtomicUsize::new(0),
            zip: Vec::new(),
        });
        let catalog = MarketCatalog::new(
            BundledCatalog::new(bundled.clone()),
            source.clone(),
            root.join("cache"),
        );
        assert_eq!(catalog.preview("cv-mau").unwrap(), None);
        assert_eq!(source.previews.load(Ordering::SeqCst), 0);
        let p = catalog.preview("slides-mau").unwrap().unwrap();
        assert_eq!(p.slides.len(), 1);
        assert_eq!(catalog.preview("slides-mau").unwrap(), Some(p));
        assert_eq!(source.previews.load(Ordering::SeqCst), 1);
        assert_eq!(source.downloads.load(Ordering::SeqCst), 0);

        source.online.store(false, Ordering::SeqCst);
        let offline = MarketCatalog::new(
            BundledCatalog::new(bundled.clone()),
            source.clone(),
            root.join("cache2"),
        );
        let bundled = offline.preview("trinh-chieu").unwrap().unwrap();
        assert!(!bundled.slides.is_empty() && bundled.theme.contains(".slide"));
        fs::remove_dir_all(&root).unwrap();
    }
}
