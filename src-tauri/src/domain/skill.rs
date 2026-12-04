use serde::{Deserialize, Serialize};

pub const SKILL_FILE: &str = "SKILL.md";
pub const SOURCE_FILE: &str = ".officellm-skill.json";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SkillScope {
    Global,
    Project,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillSource {
    pub id: String,
    pub version: String,
    pub installed: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSkill {
    pub name: String,
    pub description: String,
    pub scope: SkillScope,
    pub path: String,
    pub source: Option<SkillSource>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MarketSkill {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub description: String,
    pub version: String,
    pub tags: Vec<String>,
    pub author: String,
    pub size: u64,
    pub files: u64,
    pub sha256: String,
    pub updated_at: u64,
}

pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

pub struct Frontmatter {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub fn frontmatter(text: &str) -> Frontmatter {
    let mut out = Frontmatter {
        name: None,
        description: None,
    };
    let Some(rest) = text.strip_prefix("---") else {
        return out;
    };
    let body = rest.split("\n---").next().unwrap_or("");
    for line in body.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        match k.trim() {
            "name" if !v.is_empty() => out.name = Some(v),
            "description" if !v.is_empty() => out.description = Some(v),
            _ => {}
        }
    }
    out
}

pub fn brief_section(skills: &[InstalledSkill]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "Skill dùng chung (cài cho mọi dự án). Khi việc đang làm khớp mô tả, đọc SKILL.md của skill đó và làm theo:",
    );
    for k in skills {
        s.push_str(&format!("\n- {}: {}", k.name, k.path));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_directory_names() {
        for ok in ["ptit-do-an", "a", "academic_prose2"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "-x", "A", "a/b", "..", "a b", &"x".repeat(65)] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn reads_frontmatter() {
        let f = frontmatter(
            "---\nname: ptit-do-an\ndescription: \"Quy cách: bìa\"\nlicense: MIT\n---\n# x",
        );
        assert_eq!(f.name.as_deref(), Some("ptit-do-an"));
        assert_eq!(f.description.as_deref(), Some("Quy cách: bìa"));
        assert!(frontmatter("# no frontmatter").name.is_none());
    }

    #[test]
    fn brief_lists_paths_or_is_empty() {
        assert_eq!(brief_section(&[]), "");
        let s = brief_section(&[InstalledSkill {
            name: "a".into(),
            description: String::new(),
            scope: SkillScope::Global,
            path: "/g/a/SKILL.md".into(),
            source: None,
        }]);
        assert!(s.ends_with("\n- a: /g/a/SKILL.md"));
    }
}
