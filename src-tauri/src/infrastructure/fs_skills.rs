use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use crate::domain::skill::{
    frontmatter, valid_name, InstalledSkill, SkillScope, SkillSource, SKILL_FILE, SOURCE_FILE,
};
use crate::error::{AppError, AppResult};
use crate::ports::SkillStore;
use crate::shared::new_id;

const MAX_ENTRIES: usize = 5_000;
const MAX_UNPACKED: u64 = 200 * 1024 * 1024;

pub struct FsSkillStore;

fn read_source(dir: &Path) -> Option<SkillSource> {
    serde_json::from_slice(&fs::read(dir.join(SOURCE_FILE)).ok()?).ok()
}

fn describe(dir: &Path, scope: SkillScope) -> Option<InstalledSkill> {
    let skill_md = dir.join(SKILL_FILE);
    let text = fs::read_to_string(&skill_md).ok()?;
    let fm = frontmatter(&text);
    Some(InstalledSkill {
        name: dir.file_name()?.to_string_lossy().to_string(),
        description: fm.description.unwrap_or_default(),
        scope,
        path: skill_md.to_string_lossy().to_string(),
        source: read_source(dir),
        languages: fm.languages,
    })
}

pub(crate) fn unpack(archive: &[u8], dest: &Path) -> AppResult<()> {
    unpack_limited(archive, dest, MAX_UNPACKED)
}

pub(crate) fn unpack_limited(archive: &[u8], dest: &Path, max: u64) -> AppResult<()> {
    let bad = |e: zip::result::ZipError| {
        AppError::msg(tr!(
            "Gói tải về bị lỗi: {}",
            "The package is damaged: {}",
            e
        ))
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(bad)?;
    if zip.len() > MAX_ENTRIES {
        return Err(tr!("Gói có quá nhiều tệp.", "The package has too many files.").into());
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad)?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(tr!(
                "Gói có tệp không an toàn nên không được thêm.",
                "The package contains an unsafe path."
            )
            .into());
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if entry.is_symlink() {
            continue;
        }
        total += entry.size();
        if total > max {
            return Err(tr!("Gói quá lớn.", "The package is too large.").into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf)?;
        fs::write(&out, buf)?;
    }
    Ok(())
}

fn staging(root: &Path, name: &str) -> PathBuf {
    root.join(format!(".{name}.{}", new_id()))
}

impl SkillStore for FsSkillStore {
    fn list(&self, root: &Path, scope: SkillScope) -> Vec<InstalledSkill> {
        let mut out: Vec<InstalledSkill> = fs::read_dir(root)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter_map(|e| describe(&e.path(), scope))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn install(
        &self,
        root: &Path,
        name: &str,
        archive: &[u8],
        source: &SkillSource,
    ) -> AppResult<()> {
        if !valid_name(name) {
            return Err(tr!("Tên kỹ năng không hợp lệ.", "Invalid skill name.").into());
        }
        fs::create_dir_all(root)?;
        let tmp = staging(root, name);
        let result = (|| {
            fs::create_dir_all(&tmp)?;
            unpack(archive, &tmp)?;
            if !tmp.join(SKILL_FILE).is_file() {
                return Err(AppError::msg(tr!(
                    "Kỹ năng bị thiếu tệp SKILL.md.",
                    "The skill package has no SKILL.md."
                )));
            }
            fs::write(tmp.join(SOURCE_FILE), serde_json::to_vec_pretty(source)?)?;
            let target = root.join(name);
            if target.exists() {
                fs::remove_dir_all(&target)?;
            }
            fs::rename(&tmp, &target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&tmp);
        }
        result
    }

    fn remove(&self, root: &Path, name: &str) -> AppResult<()> {
        if !valid_name(name) {
            return Err(tr!("Tên kỹ năng không hợp lệ.", "Invalid skill name.").into());
        }
        let target = root.join(name);
        if target.join(SKILL_FILE).is_file() {
            fs::remove_dir_all(target)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::now_ms;

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("officellm-skills-{}", new_id()))
    }

    fn source() -> SkillSource {
        SkillSource {
            id: "demo".into(),
            version: "1.0.0".into(),
            installed: now_ms(),
        }
    }

    #[test]
    fn installs_lists_replaces_and_removes() {
        let r = root();
        let store = FsSkillStore;
        let v1 = zip_of(&[
            (
                "SKILL.md",
                b"---\nname: demo\ndescription: Demo skill\n---\n",
            ),
            ("references/a.md", b"a"),
        ]);
        store.install(&r, "demo", &v1, &source()).unwrap();
        let listed = store.list(&r, SkillScope::Global);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].description, "Demo skill");
        assert_eq!(listed[0].source.as_ref().unwrap().version, "1.0.0");
        assert!(r.join("demo/references/a.md").is_file());

        let v2 = zip_of(&[("SKILL.md", b"---\nname: demo\n---\n")]);
        store.install(&r, "demo", &v2, &source()).unwrap();
        assert!(!r.join("demo/references").exists());
        assert_eq!(fs::read_dir(&r).unwrap().count(), 1);

        store.remove(&r, "demo").unwrap();
        assert!(store.list(&r, SkillScope::Global).is_empty());
        let _ = fs::remove_dir_all(r);
    }

    #[test]
    fn rejects_unsafe_or_incomplete_packages_without_leftovers() {
        let r = root();
        let store = FsSkillStore;
        let evil = zip_of(&[("../escape.md", b"x"), ("SKILL.md", b"x")]);
        assert!(store.install(&r, "evil", &evil, &source()).is_err());
        assert!(!r.parent().unwrap().join("escape.md").exists());
        let empty = zip_of(&[("README.md", b"x")]);
        assert!(store.install(&r, "empty", &empty, &source()).is_err());
        assert!(store.install(&r, "Bad/Name", &empty, &source()).is_err());
        assert!(store.install(&r, "junk", b"not a zip", &source()).is_err());
        assert_eq!(fs::read_dir(&r).map(|d| d.count()).unwrap_or(0), 0);
        let _ = fs::remove_dir_all(r);
    }
}
