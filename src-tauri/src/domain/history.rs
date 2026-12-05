use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use std::collections::BTreeMap;

pub use super::sync::Author;

pub type FileMap = BTreeMap<String, String>;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Manual,
    BeforeAi,
    AfterAi,
    Auto,
    BeforeRestore,
    Restore,
    BeforeSync,
    Sync,
}

impl Origin {
    pub fn keeps_duplicates(self) -> bool {
        matches!(self, Origin::Manual | Origin::Restore)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: String,
    pub at: u64,
    pub origin: Origin,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conv: Option<String>,
    pub files: FileMap,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Author>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Modified,
    Removed,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeStats {
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub id: String,
    pub at: u64,
    pub origin: Origin,
    pub label: String,
    pub conv: Option<String>,
    pub author: Option<Author>,
    pub file_count: usize,
    pub has_pdf: bool,
    pub changes: ChangeStats,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub change: FileChange,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Same,
    Add,
    Del,
    Gap,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub binary: bool,
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
}

pub fn compare(old: &FileMap, new: &FileMap) -> Vec<ChangedFile> {
    let mut out = vec![];
    for (path, hash) in new {
        match old.get(path) {
            None => out.push(ChangedFile {
                path: path.clone(),
                change: FileChange::Added,
            }),
            Some(h) if h != hash => out.push(ChangedFile {
                path: path.clone(),
                change: FileChange::Modified,
            }),
            _ => {}
        }
    }
    for path in old.keys().filter(|p| !new.contains_key(*p)) {
        out.push(ChangedFile {
            path: path.clone(),
            change: FileChange::Removed,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

pub fn stats(changes: &[ChangedFile]) -> ChangeStats {
    let mut s = ChangeStats::default();
    for c in changes {
        match c.change {
            FileChange::Added => s.added += 1,
            FileChange::Modified => s.modified += 1,
            FileChange::Removed => s.removed += 1,
        }
    }
    s
}

pub fn summarize(v: &Version, previous: Option<&Version>) -> VersionSummary {
    let empty = FileMap::new();
    let before = previous.map(|p| &p.files).unwrap_or(&empty);
    VersionSummary {
        id: v.id.clone(),
        at: v.at,
        origin: v.origin,
        label: v.label.clone(),
        conv: v.conv.clone(),
        author: v.author.clone(),
        file_count: v.files.len(),
        has_pdf: v.pdf.is_some(),
        changes: stats(&compare(before, &v.files)),
    }
}

pub fn file_diff(path: &str, old: &[u8], new: &[u8], context: usize) -> FileDiff {
    let (Some(a), Some(b)) = (as_text(old), as_text(new)) else {
        return FileDiff {
            path: path.to_string(),
            binary: true,
            ..Default::default()
        };
    };
    let (lines, added, removed) = line_diff(a, b, context);
    FileDiff {
        path: path.to_string(),
        binary: false,
        lines,
        added,
        removed,
    }
}

pub fn as_text(bytes: &[u8]) -> Option<&str> {
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

pub fn line_diff(old: &str, new: &str, context: usize) -> (Vec<DiffLine>, usize, usize) {
    let diff = TextDiff::from_lines(old, new);
    let mut lines = vec![];
    let (mut added, mut removed) = (0, 0);
    for (i, group) in diff.grouped_ops(context).iter().enumerate() {
        if i > 0 {
            lines.push(DiffLine {
                kind: LineKind::Gap,
                old: None,
                new: None,
                text: String::new(),
            });
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let kind = match change.tag() {
                    ChangeTag::Equal => LineKind::Same,
                    ChangeTag::Insert => {
                        added += 1;
                        LineKind::Add
                    }
                    ChangeTag::Delete => {
                        removed += 1;
                        LineKind::Del
                    }
                };
                lines.push(DiffLine {
                    kind,
                    old: change.old_index().map(|n| n + 1),
                    new: change.new_index().map(|n| n + 1),
                    text: change.value().trim_end_matches(['\n', '\r']).to_string(),
                });
            }
        }
    }
    (lines, added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(items: &[(&str, &str)]) -> FileMap {
        items
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn compare_finds_added_modified_removed() {
        let old = map(&[("a.tex", "1"), ("b.tex", "2"), ("c.tex", "3")]);
        let new = map(&[("a.tex", "1"), ("b.tex", "9"), ("d.tex", "4")]);
        let got = compare(&old, &new);
        assert_eq!(
            got,
            vec![
                ChangedFile {
                    path: "b.tex".into(),
                    change: FileChange::Modified
                },
                ChangedFile {
                    path: "c.tex".into(),
                    change: FileChange::Removed
                },
                ChangedFile {
                    path: "d.tex".into(),
                    change: FileChange::Added
                },
            ]
        );
        assert_eq!(
            stats(&got),
            ChangeStats {
                added: 1,
                modified: 1,
                removed: 1
            }
        );
    }

    #[test]
    fn line_diff_counts_and_numbers_lines() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
        let new = "a\nb\nC\nd\ne\nf\ng\nh\ni\nj\nk\n";
        let (lines, added, removed) = line_diff(old, new, 1);
        assert_eq!((added, removed), (2, 1));
        assert!(lines.iter().any(|l| l.kind == LineKind::Gap));
        let del = lines.iter().find(|l| l.kind == LineKind::Del).unwrap();
        assert_eq!((del.old, del.text.as_str()), (Some(3), "c"));
        let add = lines.iter().rfind(|l| l.kind == LineKind::Add).unwrap();
        assert_eq!((add.new, add.text.as_str()), (Some(11), "k"));
    }

    #[test]
    fn binary_is_not_text() {
        assert!(as_text(b"abc\0def").is_none());
        assert_eq!(as_text("Chương 1".as_bytes()), Some("Chương 1"));
    }
}
