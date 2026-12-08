use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub main: String,
    pub doc_types: Vec<String>,
    pub version: String,
    pub source: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub i18n: std::collections::BTreeMap<String, TemplateText>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct TemplateText {
    pub name: String,
    pub description: String,
}

impl Template {
    pub fn offered_in(&self, lang: &str) -> bool {
        self.languages.is_empty() || self.languages.iter().any(|l| l.eq_ignore_ascii_case(lang))
    }

    pub fn localized(mut self, lang: &str) -> Self {
        if let Some(t) = self.i18n.remove(lang) {
            if !t.name.is_empty() {
                self.name = t.name;
            }
            if !t.description.is_empty() {
                self.description = t.description;
            }
        }
        self.i18n.clear();
        self
    }
}

pub const LOCALES_DIR: &str = "locales";

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplatePreview {
    pub theme: String,
    pub slides: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Localized {
    pub vi: String,
    pub en: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DocType {
    pub id: String,
    pub kind: String,
    pub label: Localized,
    pub hint: Localized,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteTemplate {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub kind: String,
    pub doc_types: Vec<String>,
    pub main: String,
    pub version: String,
    pub sha256: String,
    pub skills: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteCatalog {
    pub doc_types: Vec<DocType>,
    pub templates: Vec<RemoteTemplate>,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Recent {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub llm: String,
    pub opened: u64,
    pub exists: bool,
    pub has_pdf: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub package: String,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LlmInfo {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub supported: bool,
    pub path: String,
    pub version: String,
    pub hint: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notice: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileStat {
    pub path: String,
    pub exists: bool,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LearnSource {
    pub name: String,
    pub path: String,
    pub document: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum StudyStatus {
    #[default]
    Running,
    Done,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct StudyItem {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub source: String,
    pub prompt: String,
    pub created: u64,
    pub status: StudyStatus,
    pub text: String,
    pub error: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct SourceFile {
    pub file: String,
    pub text: String,
}

fn clean_path_input(line: &str) -> String {
    let t = line.trim();
    let t = t
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(t);
    let t = t.strip_prefix("file://").unwrap_or(t);
    let t = t.replace("\\ ", " ");
    percent_decode(&t)
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

pub fn resolve_path_input(input: &str, base: &Path, home: &Path) -> PathBuf {
    let raw = clean_path_input(input);
    let p = if raw == "~" {
        home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(&raw)
    };
    let joined = if p.is_absolute() { p } else { base.join(p) };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn resolves_home_relative_quoted_and_file_urls() {
        let base = Path::new("/work/thesis");
        let home = Path::new("/Users/an");
        let r = |s: &str| resolve_path_input(s, base, home);
        assert_eq!(r("~/code/app"), PathBuf::from("/Users/an/code/app"));
        assert_eq!(r("~"), PathBuf::from("/Users/an"));
        assert_eq!(
            r("  \"/opt/My Docs/a.pdf\"  "),
            PathBuf::from("/opt/My Docs/a.pdf")
        );
        assert_eq!(r("'/tmp/x'"), PathBuf::from("/tmp/x"));
        assert_eq!(
            r("file:///Users/an/T%C3%A0i%20li%E1%BB%87u/b.md"),
            PathBuf::from("/Users/an/Tài liệu/b.md")
        );
        assert_eq!(
            r("/Users/an/My\\ Code/"),
            PathBuf::from("/Users/an/My Code")
        );
        assert_eq!(r("../api/src"), PathBuf::from("/work/api/src"));
        assert_eq!(r("./docs"), PathBuf::from("/work/thesis/docs"));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapNode {
    pub name: String,
    pub depth: usize,
    pub files: usize,
    pub key: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct FolderMap {
    pub nodes: Vec<MapNode>,
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SeenTruth {
    pub path: String,
    pub description: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextStatus {
    #[default]
    Pending,
    Ready,
    NoText,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OutlineEntry {
    pub level: usize,
    pub title: String,
    pub page: Option<usize>,
    pub line: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TextCopy {
    pub source: String,
    pub file: String,
    pub size: u64,
    pub modified: u64,
    pub pages: usize,
    pub chars: usize,
    pub status: TextStatus,
    pub outline: Vec<OutlineEntry>,
}

impl TextCopy {
    pub fn outline_lines(&self, budget: usize) -> Vec<String> {
        let o = &self.outline;
        if o.is_empty() || budget == 0 {
            return vec![];
        }
        let top = o.iter().map(|e| e.level).min().unwrap_or(1);
        let mut depth = top;
        while o.iter().filter(|e| e.level <= depth + 1).count() <= budget
            && o.iter().any(|e| e.level > depth)
        {
            depth += 1;
        }
        let shown: Vec<usize> = (0..o.len()).filter(|&i| o[i].level <= depth).collect();
        let mut out: Vec<String> = shown
            .iter()
            .take(budget)
            .map(|&i| {
                let e = &o[i];
                let at = match (e.page, e.line) {
                    (Some(p), _) => {
                        let end = o[i + 1..]
                            .iter()
                            .find(|n| n.level <= e.level && n.page.is_some())
                            .and_then(|n| n.page)
                            .map(|n| n.saturating_sub(1).max(p))
                            .unwrap_or(self.pages.max(p));
                        if end > p {
                            format!(" — p. {p}–{end}")
                        } else {
                            format!(" — p. {p}")
                        }
                    }
                    (None, Some(l)) => format!(" — line {l}"),
                    _ => String::new(),
                };
                format!("{}- {}{at}", "  ".repeat(e.level - top), e.title)
            })
            .collect();
        if shown.len() > budget {
            out.push(format!("- … {} more entries", shown.len() - budget));
        }
        out
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeSymbol {
    pub sig: String,
    pub refs: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeFile {
    pub path: String,
    pub score: usize,
    pub symbols: Vec<CodeSymbol>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeMap {
    pub files: Vec<CodeFile>,
    pub scanned: usize,
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchStats {
    pub files: usize,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchHit {
    pub path: String,
    pub origin: String,
    pub line: usize,
    pub page: Option<usize>,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IndexItem {
    pub read: PathBuf,
    pub show: String,
    pub origin: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: usize, title: &str, page: usize) -> OutlineEntry {
        OutlineEntry {
            level,
            title: title.into(),
            page: Some(page),
            line: None,
        }
    }

    #[test]
    fn outline_lines_show_page_ranges_within_budget() {
        let c = TextCopy {
            pages: 30,
            outline: vec![
                entry(1, "Chương 1", 3),
                entry(2, "1.1", 4),
                entry(2, "1.2", 6),
                entry(1, "Chương 2", 10),
                entry(2, "2.1", 10),
            ],
            ..Default::default()
        };
        assert_eq!(
            c.outline_lines(10),
            [
                "- Chương 1 — p. 3–9",
                "  - 1.1 — p. 4–5",
                "  - 1.2 — p. 6–9",
                "- Chương 2 — p. 10–30",
                "  - 2.1 — p. 10–30",
            ]
        );
        assert_eq!(
            c.outline_lines(3),
            ["- Chương 1 — p. 3–9", "- Chương 2 — p. 10–30"]
        );
        assert_eq!(
            c.outline_lines(1),
            ["- Chương 1 — p. 3–9", "- … 1 more entries"]
        );
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Plan,
    Edit,
    Auto,
    Full,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct TurnOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Option<Access>,
}

impl TurnOptions {
    pub fn clean(self) -> Self {
        let ok = |v: Option<String>| {
            v.filter(|s| {
                !s.is_empty()
                    && s.len() <= 80
                    && s.chars().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']')
                    })
            })
        };
        Self {
            model: ok(self.model),
            effort: ok(self.effort),
            access: self.access,
        }
    }
}

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
}

#[derive(Serialize, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeChoices {
    pub models: Vec<ModelChoice>,
    pub efforts: Vec<String>,
    pub access: Vec<Access>,
    pub default_access: Option<Access>,
}

#[cfg(test)]
mod option_tests {
    use super::*;

    #[test]
    fn unsafe_option_values_are_dropped() {
        let o = TurnOptions {
            model: Some("claude-opus-5-5[1m]".into()),
            effort: Some("high\" evil=\"1".into()),
            access: Some(Access::Full),
        }
        .clean();
        assert_eq!(o.model.as_deref(), Some("claude-opus-5-5[1m]"));
        assert_eq!(o.effort, None);
        assert_eq!(o.access, Some(Access::Full));
    }
}

#[cfg(test)]
mod template_language_tests {
    use super::*;

    #[test]
    fn picks_the_language_text_and_keeps_the_base_when_missing() {
        let t: Template = serde_json::from_str(
            r#"{"name":"Báo cáo","description":"Gọn","i18n":{"en":{"name":"Report","description":"Compact"}}}"#,
        )
        .unwrap();
        let en = t.clone().localized("en");
        assert_eq!(
            (en.name.as_str(), en.description.as_str()),
            ("Report", "Compact")
        );
        assert!(en.i18n.is_empty());
        let vi = t.localized("vi");
        assert_eq!(vi.name, "Báo cáo");
    }

    #[test]
    fn limits_templates_to_their_languages() {
        let only_vi: Template = serde_json::from_str(r#"{"languages":["vi"]}"#).unwrap();
        assert!(only_vi.offered_in("vi"));
        assert!(!only_vi.offered_in("en"));
        assert!(Template::default().offered_in("en"));
    }
}
