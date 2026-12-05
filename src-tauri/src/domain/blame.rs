use serde::Serialize;
use similar::{DiffTag, TextDiff};

use super::history::{as_text, line_diff, DiffLine, FileChange, LineKind};
use super::sync::Author;

const PREVIEW_LINES: usize = 4;
const PREVIEW_CHARS: usize = 160;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub version: Option<String>,
    pub author: Option<Author>,
    pub at: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlameRange {
    pub start: usize,
    pub end: usize,
    #[serde(flatten)]
    pub stamp: Stamp,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineFile {
    pub path: String,
    pub change: FileChange,
    pub added: usize,
    pub removed: usize,
    pub first_line: Option<usize>,
    pub preview: Vec<DiffLine>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntry {
    pub id: String,
    pub parent: Option<String>,
    pub at: u64,
    pub author: Option<Author>,
    pub message: String,
    pub current: bool,
    pub files: Vec<TimelineFile>,
    pub more: usize,
}

pub fn carry(old: &str, new: &str) -> Vec<Option<usize>> {
    let diff = TextDiff::from_lines(old, new);
    let mut out = vec![None; diff.new_slices().len()];
    for op in diff.ops() {
        let (tag, o, n) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            for (k, j) in n.enumerate() {
                out[j] = Some(o.start + k);
            }
        }
    }
    out
}

pub fn blame(current: &str, local: &Stamp, chain: &[(Stamp, Option<String>)]) -> Vec<BlameRange> {
    let n = TextDiff::from_lines("", current).new_slices().len();
    let mut owner: Vec<Option<&Stamp>> = vec![None; n];
    let mut pos: Vec<usize> = (0..n).collect();
    let mut text = current.to_string();
    let mut newer = local;
    for (stamp, older) in chain {
        if owner.iter().all(Option::is_some) {
            break;
        }
        let older = older.as_deref().unwrap_or("");
        let map = carry(older, &text);
        for j in 0..n {
            if owner[j].is_some() {
                continue;
            }
            match map.get(pos[j]).copied().flatten() {
                Some(p) => pos[j] = p,
                None => owner[j] = Some(newer),
            }
        }
        text = older.to_string();
        newer = stamp;
    }
    let mut out: Vec<BlameRange> = vec![];
    for (j, o) in owner.into_iter().enumerate() {
        let stamp = o.unwrap_or(newer);
        match out.last_mut() {
            Some(r) if r.stamp == *stamp && r.end == j => r.end = j + 1,
            _ => out.push(BlameRange {
                start: j + 1,
                end: j + 1,
                stamp: stamp.clone(),
            }),
        }
    }
    out
}

fn clip(mut s: String) -> String {
    if s.chars().count() > PREVIEW_CHARS {
        s = s.chars().take(PREVIEW_CHARS).collect::<String>() + "…";
    }
    s
}

pub fn file_change(
    path: &str,
    change: FileChange,
    old: Option<&[u8]>,
    new: Option<&[u8]>,
) -> TimelineFile {
    let texts = (
        as_text(old.unwrap_or_default()),
        as_text(new.unwrap_or_default()),
    );
    let (Some(a), Some(b)) = texts else {
        return TimelineFile {
            path: path.to_string(),
            change,
            added: 0,
            removed: 0,
            first_line: None,
            preview: vec![],
        };
    };
    let (lines, added, removed) = line_diff(a, b, 0);
    let first_line = lines
        .iter()
        .find(|l| l.kind == LineKind::Add)
        .and_then(|l| l.new);
    let preview = lines
        .into_iter()
        .filter(|l| matches!(l.kind, LineKind::Add | LineKind::Del) && !l.text.trim().is_empty())
        .take(PREVIEW_LINES)
        .map(|l| DiffLine {
            text: clip(l.text.trim_end().to_string()),
            ..l
        })
        .collect();
    TimelineFile {
        path: path.to_string(),
        change,
        added,
        removed,
        first_line,
        preview,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(v: &str, who: &str, at: u64) -> Stamp {
        Stamp {
            version: Some(v.into()),
            author: Some(Author {
                id: who.into(),
                name: who.into(),
            }),
            at,
        }
    }

    fn who(r: &BlameRange) -> String {
        r.stamp
            .author
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "local".into())
    }

    #[test]
    fn each_line_goes_to_the_version_that_introduced_it() {
        let v1 = "a\nb\nc\n";
        let v2 = "a\nB\nc\n";
        let v3 = "a\nB\nc\nd\n";
        let now = "x\na\nB\nc\nd\n";
        let local = Stamp {
            version: None,
            author: None,
            at: 9,
        };
        let chain = vec![
            (stamp("v3", "an", 3), Some(v3.to_string())),
            (stamp("v2", "binh", 2), Some(v2.to_string())),
            (stamp("v1", "an", 1), Some(v1.to_string())),
        ];
        let r = blame(now, &local, &chain);
        let flat: Vec<(usize, usize, String)> =
            r.iter().map(|x| (x.start, x.end, who(x))).collect();
        assert_eq!(
            flat,
            vec![
                (1, 1, "local".into()),
                (2, 2, "an".into()),
                (3, 3, "binh".into()),
                (4, 4, "an".into()),
                (5, 5, "an".into()),
            ]
        );
        assert_eq!(r[3].stamp.version.as_deref(), Some("v1"));
        assert_eq!(r[4].stamp.version.as_deref(), Some("v3"));
    }

    #[test]
    fn lines_older_than_the_kept_history_belong_to_the_oldest_version() {
        let chain = vec![(stamp("v9", "an", 9), Some("a\nb\n".to_string()))];
        let local = Stamp {
            version: None,
            author: None,
            at: 10,
        };
        let r = blame("a\nb\n", &local, &chain);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].start, r[0].end), (1, 2));
        assert_eq!(r[0].stamp.version.as_deref(), Some("v9"));
        assert!(blame("", &local, &chain).is_empty());
    }

    #[test]
    fn a_file_change_keeps_a_short_preview() {
        let long = "y".repeat(400);
        let f = file_change(
            "c.tex",
            FileChange::Modified,
            Some(b"a\nb\n"),
            Some(format!("a\n{long}\nc\n").as_bytes()),
        );
        assert_eq!((f.added, f.removed), (2, 1));
        assert_eq!(f.first_line, Some(2));
        assert_eq!(f.preview.len(), 3);
        assert!(f
            .preview
            .iter()
            .all(|l| l.text.chars().count() <= PREVIEW_CHARS + 1));
        let bin = file_change("a.png", FileChange::Added, None, Some(&[0u8, 1, 0]));
        assert!(bin.preview.is_empty());
    }
}
