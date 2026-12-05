use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::domain::skill::{
    brief_section, fits_language, InstalledSkill, MarketSkill, SkillScope, SkillSource,
};
use crate::error::AppResult;
use crate::ports::{SkillMarket, SkillStore};
use crate::shared::now_ms;

pub struct SkillService {
    store: Arc<dyn SkillStore>,
    market: Arc<dyn SkillMarket>,
    global_home: PathBuf,
}

pub struct GlobalContext {
    pub home: Option<PathBuf>,
    pub brief: String,
}

fn skills_dir(home: &Path) -> PathBuf {
    home.join(".claude").join("skills")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl SkillService {
    pub fn new(
        store: Arc<dyn SkillStore>,
        market: Arc<dyn SkillMarket>,
        global_home: PathBuf,
    ) -> Self {
        Self {
            store,
            market,
            global_home,
        }
    }

    fn root(&self, scope: SkillScope, project: Option<&Path>) -> AppResult<PathBuf> {
        match (scope, project) {
            (SkillScope::Global, _) => Ok(skills_dir(&self.global_home)),
            (SkillScope::Project, Some(dir)) => Ok(skills_dir(dir)),
            (SkillScope::Project, None) => Err(tr!(
                "Hãy mở một dự án để quản lý kỹ năng của dự án đó.",
                "Open a project to manage its skills."
            )
            .into()),
        }
    }

    pub fn list(
        &self,
        scope: SkillScope,
        project: Option<&Path>,
    ) -> AppResult<Vec<InstalledSkill>> {
        Ok(self.store.list(&self.root(scope, project)?, scope))
    }

    pub fn market(&self, query: &str) -> AppResult<Vec<MarketSkill>> {
        let lang = crate::shared::language();
        Ok(self
            .market
            .list(query)?
            .into_iter()
            .filter(|s| fits_language(&s.languages, lang))
            .collect())
    }

    pub fn install(
        &self,
        id: &str,
        scope: SkillScope,
        project: Option<&Path>,
    ) -> AppResult<InstalledSkill> {
        let root = self.root(scope, project)?;
        let archive = self.market.archive(id)?;
        if !archive.sha256.is_empty() && hex(&Sha256::digest(&archive.bytes)) != archive.sha256 {
            return Err(tr!(
                "Kỹ năng tải về bị lỗi. Hãy thử lại.",
                "The downloaded skill package does not match its checksum. Please try again."
            )
            .into());
        }
        let source = SkillSource {
            id: id.into(),
            version: archive.version,
            installed: now_ms(),
        };
        self.store.install(&root, id, &archive.bytes, &source)?;
        self.store
            .list(&root, scope)
            .into_iter()
            .find(|s| s.name == id)
            .ok_or_else(|| {
                tr!(
                    "Chưa thêm được kỹ năng. Hãy thử lại.",
                    "The skill could not be installed."
                )
                .into()
            })
    }

    pub fn import(
        &self,
        from: &Path,
        scope: SkillScope,
        project: Option<&Path>,
    ) -> AppResult<Vec<InstalledSkill>> {
        let root = self.root(scope, project)?;
        let names = self.store.import(&root, from, now_ms())?;
        Ok(self
            .store
            .list(&root, scope)
            .into_iter()
            .filter(|s| names.contains(&s.name))
            .collect())
    }

    pub fn remove(&self, name: &str, scope: SkillScope, project: Option<&Path>) -> AppResult<()> {
        self.store.remove(&self.root(scope, project)?, name)
    }

    pub fn global_dir(&self) -> PathBuf {
        skills_dir(&self.global_home)
    }

    pub fn global_context(&self) -> GlobalContext {
        let skills = self
            .store
            .list(&skills_dir(&self.global_home), SkillScope::Global);
        GlobalContext {
            home: (!skills.is_empty()).then(|| self.global_home.clone()),
            brief: brief_section(&skills),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::fs_skills::{zip_of, FsSkillStore};
    use crate::ports::SkillArchive;
    use crate::shared::new_id;
    use std::sync::Mutex;

    struct FakeMarket {
        bytes: Vec<u8>,
        sha: Mutex<String>,
    }

    impl SkillMarket for FakeMarket {
        fn list(&self, _: &str) -> AppResult<Vec<MarketSkill>> {
            Ok(vec![MarketSkill {
                id: "demo".into(),
                ..Default::default()
            }])
        }
        fn archive(&self, _: &str) -> AppResult<SkillArchive> {
            Ok(SkillArchive {
                bytes: self.bytes.clone(),
                version: "1.2.0".into(),
                sha256: self.sha.lock().unwrap().clone(),
            })
        }
    }

    fn setup() -> (SkillService, Arc<FakeMarket>, PathBuf) {
        let base = std::env::temp_dir().join(format!("officellm-skillsvc-{}", new_id()));
        let bytes = zip_of(&[("SKILL.md", b"---\nname: demo\ndescription: D\n---\n")]);
        let sha = hex(&Sha256::digest(&bytes));
        let market = Arc::new(FakeMarket {
            bytes,
            sha: Mutex::new(sha),
        });
        let svc = SkillService::new(Arc::new(FsSkillStore), market.clone(), base.join("home"));
        (svc, market, base)
    }

    #[test]
    fn installs_into_global_or_project_and_feeds_runs() {
        let (svc, _, base) = setup();
        let project = base.join("project");
        assert!(svc.global_context().home.is_none());
        assert!(svc.install("demo", SkillScope::Project, None).is_err());

        let p = svc
            .install("demo", SkillScope::Project, Some(&project))
            .unwrap();
        assert_eq!(p.source.unwrap().version, "1.2.0");
        assert!(project.join(".claude/skills/demo/SKILL.md").is_file());
        assert!(svc.global_context().home.is_none());

        svc.install("demo", SkillScope::Global, None).unwrap();
        let ctx = svc.global_context();
        assert_eq!(ctx.home.as_deref(), Some(base.join("home").as_path()));
        assert!(ctx.brief.contains("- demo: "));
        assert_eq!(svc.list(SkillScope::Global, None).unwrap().len(), 1);

        svc.remove("demo", SkillScope::Global, None).unwrap();
        assert!(svc.global_context().brief.is_empty());
        assert_eq!(svc.market("").unwrap()[0].id, "demo");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn refuses_a_package_with_the_wrong_checksum() {
        let (svc, market, base) = setup();
        *market.sha.lock().unwrap() = "00".into();
        assert!(svc.install("demo", SkillScope::Global, None).is_err());
        assert!(svc.list(SkillScope::Global, None).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(base);
    }
}
