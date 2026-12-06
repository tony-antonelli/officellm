use std::path::{Path, PathBuf};

use crate::domain::catalog::{SearchHit, TextCopy, TextStatus};
use crate::domain::text::page_range;
use crate::infrastructure::search_index;

const MANIFEST: &str = "officellm.json";
const SEARCH_DB: &str = ".officellm/search.db";
const DEFAULT_LIMIT: usize = 8;
const MAX_LIMIT: usize = 50;
const TEXT_INDEX: &str = ".officellm/truth-text/index.json";
const MAX_PAGES: usize = 5;
const MAX_CHARS: usize = 16_000;

fn project_root(from: &Path) -> Option<PathBuf> {
    from.ancestors()
        .find(|d| d.join(MANIFEST).is_file())
        .map(Path::to_path_buf)
}

pub fn format_hits(hits: &[SearchHit]) -> String {
    let mut s = String::new();
    for (i, h) in hits.iter().enumerate() {
        let mut meta = vec![];
        if let Some(p) = h.page {
            meta.push(format!("p. {p}"));
        }
        if h.origin != h.path {
            meta.push(format!("from {}", h.origin));
        }
        let meta = if meta.is_empty() {
            String::new()
        } else {
            format!(" ({})", meta.join("; "))
        };
        s.push_str(&format!(
            "{}. {}:{}{meta}\n   {}\n",
            i + 1,
            h.path,
            h.line,
            h.snippet
        ));
    }
    s
}

fn search(args: &[String]) -> i32 {
    let mut limit = DEFAULT_LIMIT;
    let mut project: Option<PathBuf> = None;
    let mut words = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-n" => limit = it.next().and_then(|v| v.parse().ok()).unwrap_or(limit),
            "--project" => project = it.next().map(PathBuf::from),
            _ => words.push(a.clone()),
        }
    }
    let query = words.join(" ");
    if query.trim().is_empty() {
        eprintln!("Usage: search-truth [-n 8] [--project folder] \"keywords\"");
        return 2;
    }
    let start = project.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let Some(root) = project_root(&start) else {
        eprintln!(
            "No {MANIFEST} found in {} or its parent folders.",
            start.display()
        );
        return 2;
    };
    match search_index::search(&root.join(SEARCH_DB), &query, limit.clamp(1, MAX_LIMIT)) {
        Ok(hits) if hits.is_empty() => {
            println!("No results for \"{query}\". Try other keywords, fewer words, or grep.");
            0
        }
        Ok(hits) => {
            print!("{}", format_hits(&hits));
            0
        }
        Err(e) => {
            eprintln!("Search failed: {e}");
            1
        }
    }
}

fn parse_range(s: &str) -> Option<(usize, usize)> {
    let s = s.trim().trim_start_matches(['p', 'P', '.']);
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let (a, b): (usize, usize) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a >= 1 && b >= a).then_some((a, b))
}

fn pick<'a>(copies: &'a [TextCopy], name: &str) -> Option<&'a TextCopy> {
    let name = name.trim().trim_start_matches("./");
    let ready = || copies.iter().filter(|c| c.status == TextStatus::Ready);
    ready()
        .find(|c| c.file == name || c.source == name)
        .or_else(|| ready().find(|c| c.source.ends_with(&format!("/{name}"))))
        .or_else(|| {
            let n = name.to_lowercase();
            ready().find(|c| {
                Path::new(&c.source)
                    .file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == n)
            })
        })
}

fn clip(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

fn read_pages(args: &[String]) -> i32 {
    let mut project: Option<PathBuf> = None;
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--project" => project = it.next().map(PathBuf::from),
            _ => rest.push(a.clone()),
        }
    }
    let range = rest.last().and_then(|r| parse_range(r));
    let (Some((from, to)), true) = (range, rest.len() >= 2) else {
        eprintln!("Usage: read-pages [--project folder] <document> <page>[-<page>]");
        return 2;
    };
    let name = rest[..rest.len() - 1].join(" ");
    let start = project.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let Some(root) = project_root(&start) else {
        eprintln!(
            "No {MANIFEST} found in {} or its parent folders.",
            start.display()
        );
        return 2;
    };
    let copies: Vec<TextCopy> = std::fs::read(root.join(TEXT_INDEX))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let Some(copy) = pick(&copies, &name) else {
        eprintln!(
            "No text copy matches \"{name}\". Use the path or file name shown by search-truth."
        );
        return 2;
    };
    let to = to.min(from + MAX_PAGES - 1);
    let text = match std::fs::read_to_string(root.join(&copy.file)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Cannot read {}: {e}", copy.file);
            return 1;
        }
    };
    let part = page_range(&text, from, to);
    if part.is_empty() {
        println!(
            "No pages {from}-{to} in {} ({} pages).",
            copy.file, copy.pages
        );
        return 0;
    }
    let (shown, cut) = clip(&part, MAX_CHARS);
    print!("{shown}");
    if cut {
        println!("\n[cut at {MAX_CHARS} characters; read fewer pages]");
    }
    0
}

pub fn run(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("search-truth") => Some(search(&args[2..])),
        Some("read-pages") => Some(read_pages(&args[2..])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_page_and_origin() {
        let hits = vec![
            SearchHit {
                path: ".officellm/truth-text/r.md".into(),
                origin: "/d/r.pdf".into(),
                line: 46,
                page: Some(2),
                snippet: "a «b»".into(),
            },
            SearchHit {
                path: "/c/x.go".into(),
                origin: "/c/x.go".into(),
                line: 2,
                page: None,
                snippet: "func X()".into(),
            },
        ];
        assert_eq!(
            format_hits(&hits),
            "1. .officellm/truth-text/r.md:46 (p. 2; from /d/r.pdf)\n   a «b»\n2. /c/x.go:2\n   func X()\n"
        );
    }

    #[test]
    fn finds_project_root_upwards() {
        let root = std::env::temp_dir().join(format!("officellm-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join(MANIFEST), "{}").unwrap();
        assert_eq!(project_root(&root.join("a/b")), Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_page_ranges() {
        assert_eq!(parse_range("12"), Some((12, 12)));
        assert_eq!(parse_range("p.3-5"), Some((3, 5)));
        assert_eq!(parse_range("5-3"), None);
        assert_eq!(parse_range("0"), None);
    }

    #[test]
    fn picks_copies_by_path_or_name() {
        let c = |source: &str, file: &str| TextCopy {
            source: source.into(),
            file: file.into(),
            status: TextStatus::Ready,
            ..Default::default()
        };
        let copies = vec![c("/d/Giáo trình.pdf", ".officellm/truth-text/gt-1.md")];
        for n in [
            "/d/Giáo trình.pdf",
            ".officellm/truth-text/gt-1.md",
            "Giáo trình.pdf",
            "giáo trình",
        ] {
            assert!(pick(&copies, n).is_some(), "{n}");
        }
        assert!(pick(&copies, "khác.pdf").is_none());
    }
}
