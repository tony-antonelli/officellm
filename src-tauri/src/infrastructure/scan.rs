use ignore::WalkBuilder;
use std::path::{Path, PathBuf};

use crate::domain::plugin::per_machine;

pub const MAX_FILE: u64 = 100 * 1024 * 1024;
const SKIP_ANYWHERE: [&str; 4] = ["node_modules", ".git", "target", "__pycache__"];
const SKIP_TOP: [&str; 2] = ["build", ".officellm"];
const MANIFEST: &str = "officellm.json";
const GENERATED: &str = "AGENTS.md";
const SKILLS: &str = ".claude/skills";
const PLUGINS: &str = ".claude/plugins";

fn walker(root: &Path) -> WalkBuilder {
    let mut b = WalkBuilder::new(root);
    b.hidden(true)
        .require_git(false)
        .git_global(false)
        .git_exclude(false)
        .parents(false)
        .follow_links(false);
    let top = root.to_path_buf();
    b.filter_entry(move |e| {
        let name = e.file_name().to_string_lossy();
        if e.file_type().is_some_and(|t| t.is_dir()) {
            if SKIP_ANYWHERE.contains(&name.as_ref()) {
                return false;
            }
            if e.path().parent() == Some(top.as_path()) && SKIP_TOP.contains(&name.as_ref()) {
                return false;
            }
        }
        true
    });
    b
}

fn collect(b: WalkBuilder, out: &mut Vec<(PathBuf, u64)>) {
    for e in b.build().flatten() {
        if !e.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.len() <= MAX_FILE {
            out.push((e.into_path(), m.len()));
        }
    }
}

pub fn project_files(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    collect(walker(dir), &mut out);
    let skills = dir.join(SKILLS);
    if skills.is_dir() {
        collect(walker(&skills), &mut out);
    }
    let plugins = dir.join(PLUGINS);
    if plugins.is_dir() {
        let mut b = walker(&plugins);
        let top = plugins.clone();
        b.filter_entry(move |e| {
            let name = e.file_name().to_string_lossy();
            if SKIP_ANYWHERE.contains(&name.as_ref()) {
                return false;
            }
            !(per_machine(&name) && e.path().parent().and_then(Path::parent) == Some(top.as_path()))
        });
        collect(b, &mut out);
    }
    out.retain(|(p, _)| {
        p.parent() != Some(dir)
            || p.file_name()
                .is_none_or(|n| n != MANIFEST && n != GENERATED)
    });
    out.sort();
    out.dedup();
    out
}

pub fn tree_files(root: &Path) -> Vec<(PathBuf, u64)> {
    if root.is_file() {
        let len = root.metadata().map(|m| m.len()).unwrap_or(0);
        return if len <= MAX_FILE {
            vec![(root.to_path_buf(), len)]
        } else {
            vec![]
        };
    }
    let mut out = vec![];
    collect(walker(root), &mut out);
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-scan-{}", crate::shared::new_id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(dir: &Path, files: &[(PathBuf, u64)]) -> Vec<String> {
        files
            .iter()
            .map(|(p, _)| {
                p.strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn respects_gitignore_and_keeps_project_skills() {
        let dir = temp();
        for (p, body) in [
            ("main.tex", "x"),
            (".gitignore", "*.log\ncache/\n"),
            ("a.log", "x"),
            ("cache/x.txt", "x"),
            ("node_modules/m/i.js", "x"),
            ("src/node_modules/m/i.js", "x"),
            ("build/main.pdf", "x"),
            (".officellm/sync.json", "x"),
            (".claude/skills/viet/SKILL.md", "x"),
            (".claude/settings.json", "x"),
            (".claude/plugins/uml/plugin.json", "x"),
            (".claude/plugins/uml/bin/java", "x"),
            (
                ".claude/plugins/uml/platforms/windows-x86_64/bin/java.exe",
                "x",
            ),
            (".claude/plugins/uml/scripts/bin/keep.sh", "x"),
            ("officellm.json", "{}"),
            ("hinh/a.png", "xx"),
        ] {
            let f = dir.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, body).unwrap();
        }
        let files = project_files(&dir);
        assert_eq!(
            names(&dir, &files),
            vec![
                ".claude/plugins/uml/plugin.json",
                ".claude/plugins/uml/scripts/bin/keep.sh",
                ".claude/skills/viet/SKILL.md",
                "hinh/a.png",
                "main.tex"
            ]
        );
        assert_eq!(files.iter().map(|(_, n)| n).sum::<u64>(), 6);
        let _ = fs::remove_dir_all(&dir);
    }
}
