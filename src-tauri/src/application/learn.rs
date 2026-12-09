use std::path::{Component, Path, PathBuf};

use super::guide;
use crate::domain::catalog::{LearnSource, SourceFile, TextCopy, TextStatus};
use crate::domain::cite::{locate, page_hint, CiteCheck, CiteRequest};
use crate::domain::project::EntryKind;
use crate::ports::ProjectStore;

const MAX_CITES: usize = 200;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const PRIVATE: &str = ".officellm";
const MAX_HEADINGS: usize = 60;
const MAX_DOC_HEADINGS: usize = 8;
const QUESTIONS: usize = 4;
const MAX_QUESTION: usize = 90;
const TEX_HEADS: [&str; 4] = ["\\part", "\\chapter", "\\section", "\\subsection"];

struct Target {
    original: PathBuf,
    text: PathBuf,
    document: bool,
}

fn clean(src: &str) -> &str {
    src.trim().trim_matches(['`', '"', '\'']).trim()
}

fn climbs(p: &Path) -> bool {
    p.components().any(|c| matches!(c, Component::ParentDir))
}

fn resolve(dir: &Path, src: &str, copies: &[&TextCopy], roots: &[PathBuf]) -> Option<Target> {
    let s = clean(src);
    if s.is_empty() {
        return None;
    }
    let copy = |c: &&TextCopy| Target {
        original: PathBuf::from(&c.source),
        text: dir.join(&c.file),
        document: true,
    };
    if let Some(c) = copies
        .iter()
        .find(|c| c.file == s || dir.join(&c.file) == Path::new(s))
    {
        return Some(copy(c));
    }
    let raw = Path::new(s);
    if climbs(raw) {
        return None;
    }
    let p = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        dir.join(raw)
    };
    if let Some(c) = copies.iter().find(|c| Path::new(&c.source) == p) {
        return Some(copy(c));
    }
    let allowed = (p.starts_with(dir) && !p.starts_with(dir.join(PRIVATE)))
        || roots.iter().any(|r| p == *r || p.starts_with(r));
    if allowed && !guide_document(&p) {
        return Some(Target {
            original: p.clone(),
            text: p,
            document: false,
        });
    }
    let tail = format!("/{}", s.trim_start_matches("./"));
    copies.iter().find(|c| c.source.ends_with(&tail)).map(copy)
}

fn guide_document(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase();
    s.ends_with(".pdf") || s.ends_with(".docx")
}

fn read_text(store: &dyn ProjectStore, p: &Path) -> Option<String> {
    let bytes = store.read_bytes(p).ok()?;
    if bytes.len() > MAX_TEXT || bytes.contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn verify(store: &dyn ProjectStore, dir: &Path, cites: &[CiteRequest]) -> Vec<CiteCheck> {
    let Ok(m) = store.load(dir) else {
        return cites.iter().map(|_| CiteCheck::default()).collect();
    };
    let src = guide::sources_with_texts(store, dir, &m);
    let copies: Vec<&TextCopy> = src
        .texts
        .values()
        .flatten()
        .filter(|c| c.status == TextStatus::Ready && !c.file.is_empty())
        .collect();
    let roots: Vec<PathBuf> = src.present.iter().map(|t| PathBuf::from(&t.path)).collect();
    cites
        .iter()
        .take(MAX_CITES)
        .map(|c| check(store, dir, c, &copies, &roots))
        .collect()
}

fn check(
    store: &dyn ProjectStore,
    dir: &Path,
    c: &CiteRequest,
    copies: &[&TextCopy],
    roots: &[PathBuf],
) -> CiteCheck {
    let Some(t) = resolve(dir, &c.src, copies, roots) else {
        return CiteCheck::default();
    };
    let name = t
        .original
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let rel = t
        .original
        .strip_prefix(dir)
        .map(|r| r.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = CiteCheck {
        found: true,
        file: t.original.to_string_lossy().into_owned(),
        name,
        rel,
        page: t.document.then(|| page_hint(&c.loc)).flatten(),
        ..Default::default()
    };
    let Some(text) = read_text(store, &t.text) else {
        out.found = false;
        return out;
    };
    if let Some(spot) = locate(&text, &c.quote) {
        out.ok = true;
        if t.document {
            out.page = spot.page.or(out.page);
        } else {
            out.line = Some(spot.line);
        }
    }
    out
}

fn tex_heading(line: &str) -> Option<String> {
    let l = line.trim_start();
    let rest = TEX_HEADS.iter().find_map(|h| l.strip_prefix(h))?;
    let rest = rest.strip_prefix('*').unwrap_or(rest);
    let rest = rest.strip_prefix('{')?;
    let mut depth = 1;
    let mut out = String::new();
    for c in rest.chars() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    let clean = out
        .replace(['{', '}', '~'], " ")
        .split_whitespace()
        .filter(|w| !w.starts_with('\\'))
        .collect::<Vec<_>>()
        .join(" ");
    (!clean.is_empty()).then_some(clean)
}

fn mark_heading(line: &str) -> Option<String> {
    let l = line.trim_start();
    let t = l
        .strip_prefix("## ")
        .or_else(|| l.strip_prefix("# "))
        .or_else(|| l.strip_prefix("== "))
        .or_else(|| l.strip_prefix("= "))?
        .trim();
    (!t.is_empty()).then(|| t.to_string())
}

pub fn headings(sources: &[SourceFile]) -> Vec<String> {
    sources
        .iter()
        .flat_map(|f| f.text.lines())
        .filter_map(|l| tex_heading(l).or_else(|| mark_heading(l)))
        .take(MAX_HEADINGS)
        .collect()
}

pub fn sheets_outline(store: &dyn ProjectStore, dir: &Path, main: &str) -> Vec<String> {
    let Ok(text) = store.read_source(dir, main) else {
        return vec![];
    };
    let Ok(book) = serde_json::from_str::<serde_json::Value>(&text) else {
        return vec![];
    };
    let Some(sheets) = book["sheets"].as_array() else {
        return vec![];
    };
    sheets
        .iter()
        .take(MAX_HEADINGS)
        .filter_map(|s| {
            let file = s.as_str().or_else(|| s["file"].as_str())?;
            let path = Path::new(file);
            if !path.starts_with("sheets") {
                return None;
            }
            let name = s["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .or_else(|| path.file_stem()?.to_str())?;
            let csv = store.read_source(dir, file).ok()?;
            let header = csv.trim_start_matches('\u{feff}').lines().next().unwrap_or("");
            Some(if header.is_empty() {
                name.to_string()
            } else {
                format!("{name}: {header}")
            })
        })
        .collect()
}

pub fn knowledge_outline(store: &dyn ProjectStore, dir: &Path) -> Vec<String> {
    let Ok(m) = store.load(dir) else {
        return vec![];
    };
    let src = guide::sources_with_texts(store, dir, &m);
    let mut out = vec![];
    for c in src.texts.values().flatten() {
        if c.status != TextStatus::Ready {
            continue;
        }
        let name = Path::new(&c.source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let heads: Vec<&str> = c
            .outline
            .iter()
            .filter(|o| o.level <= 1)
            .take(MAX_DOC_HEADINGS)
            .map(|o| o.title.as_str())
            .collect();
        out.push(if heads.is_empty() {
            name
        } else {
            format!("{name}: {}", heads.join("; "))
        });
    }
    out.sort();
    out.dedup();
    out
}

fn file_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

pub fn source_list(store: &dyn ProjectStore, dir: &Path, own: &[SourceFile]) -> Vec<LearnSource> {
    let mut out: Vec<LearnSource> = own
        .iter()
        .map(|f| LearnSource {
            name: file_name(&f.file),
            path: f.file.clone(),
            document: false,
        })
        .collect();
    let Ok(m) = store.load(dir) else {
        return out;
    };
    let src = guide::sources_with_texts(store, dir, &m);
    let mut docs: Vec<LearnSource> = src
        .texts
        .values()
        .flatten()
        .filter(|c| c.status == TextStatus::Ready && !c.file.is_empty())
        .map(|c| LearnSource {
            name: file_name(&c.source),
            path: c.source.clone(),
            document: true,
        })
        .chain(
            src.present
                .iter()
                .filter(|t| t.kind == EntryKind::File && !guide_document(Path::new(&t.path)))
                .map(|t| LearnSource {
                    name: file_name(&t.path),
                    path: t.path.clone(),
                    document: true,
                }),
        )
        .collect();
    docs.sort_by(|a, b| a.name.cmp(&b.name));
    docs.dedup_by(|a, b| a.path == b.path);
    out.extend(docs);
    out
}

pub fn questions_prompt(kind: &str, own: &[String], knowledge: &[String], lang: &str) -> String {
    let what = match kind {
        "slides" => "slide deck",
        "sheets" => "spreadsheet",
        _ => "document",
    };
    let language = if lang == "en" {
        "English"
    } else {
        "Vietnamese"
    };
    let mut s = format!("A student is studying a {what}. Suggest {QUESTIONS} short, specific questions they would ask an AI tutor to understand and review it, each under 12 words, written in {language}. Refer to real topics below, mix kinds (summary, explain a concept, compare, check yourself). Reply with only a JSON array of strings.\n\nOutline of the {what}:\n");
    for h in own {
        s.push_str(&format!("- {h}\n"));
    }
    if !knowledge.is_empty() {
        s.push_str("\nLinked reference documents:\n");
        for k in knowledge {
            s.push_str(&format!("- {k}\n"));
        }
    }
    s
}

pub fn parse_questions(answer: &str) -> Vec<String> {
    let (Some(a), Some(b)) = (answer.find('['), answer.rfind(']')) else {
        return vec![];
    };
    if b <= a {
        return vec![];
    }
    serde_json::from_str::<Vec<String>>(&answer[a..=b])
        .unwrap_or_default()
        .into_iter()
        .map(|q| q.trim().to_string())
        .filter(|q| q.chars().count() >= 4 && q.chars().count() <= MAX_QUESTION)
        .take(QUESTIONS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(source: &str, file: &str) -> TextCopy {
        TextCopy {
            source: source.into(),
            file: file.into(),
            status: TextStatus::Ready,
            ..Default::default()
        }
    }

    #[test]
    fn resolves_documents_by_original_copy_or_name() {
        let dir = Path::new("/p");
        let c = copy("/docs/Giáo trình.pdf", ".officellm/truth-text/gt-ab.md");
        let copies = vec![&c];
        for src in [
            "/docs/Giáo trình.pdf",
            ".officellm/truth-text/gt-ab.md",
            "Giáo trình.pdf",
        ] {
            let t = resolve(dir, src, &copies, &[]).unwrap();
            assert!(t.document);
            assert_eq!(t.text, Path::new("/p/.officellm/truth-text/gt-ab.md"));
        }
    }

    #[test]
    fn keeps_plain_files_inside_the_project_or_sources() {
        let dir = Path::new("/p");
        let roots = vec![PathBuf::from("/notes")];
        assert!(resolve(dir, "chapters/c1.tex", &[], &roots).is_some());
        assert!(resolve(dir, "/notes/a.md", &[], &roots).is_some());
        assert!(resolve(dir, "/etc/passwd", &[], &roots).is_none());
        assert!(resolve(dir, "../secret.txt", &[], &roots).is_none());
        assert!(resolve(dir, ".officellm/sync.json", &[], &roots).is_none());
    }

    #[test]
    fn reads_headings_from_sources() {
        let f = SourceFile {
            file: "c1.tex".into(),
            text: "\\chapter{Tổng quan}\n\\section*{Bối cảnh \\emph{AI}}\ntext\n# Ghi chú\n".into(),
        };
        assert_eq!(headings(&[f]), vec!["Tổng quan", "Bối cảnh AI", "Ghi chú"]);
    }

    #[test]
    fn asks_about_the_spreadsheet_outline() {
        let prompt = questions_prompt("sheets", &["Chi: Khoản,Số tiền".into()], &[], "en");
        assert!(prompt.contains("studying a spreadsheet"));
        assert!(prompt.contains("Outline of the spreadsheet:\n- Chi: Khoản,Số tiền\n"));
    }

    #[test]
    fn parses_question_arrays() {
        let a = "Sure:\n[\"Chương 1 nói gì?\", \"x\", \"So sánh P2C và LeastLoaded?\"]";
        assert_eq!(
            parse_questions(a),
            vec!["Chương 1 nói gì?", "So sánh P2C và LeastLoaded?"]
        );
        assert!(parse_questions("no json").is_empty());
    }
}
