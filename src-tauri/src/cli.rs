use std::path::{Path, PathBuf};

use crate::domain::catalog::SearchHit;
use crate::infrastructure::search_index;

const MANIFEST: &str = "officellm.json";
const SEARCH_DB: &str = ".officellm/search.db";
const DEFAULT_LIMIT: usize = 8;
const MAX_LIMIT: usize = 50;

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
            meta.push(format!("tr. {p}"));
        }
        if h.origin != h.path {
            meta.push(format!("gốc {}", h.origin));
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
        eprintln!("Cách dùng: search-truth [-n 8] [--project thư-mục] \"từ khóa\"");
        return 2;
    }
    let start = project.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let Some(root) = project_root(&start) else {
        eprintln!(
            "Không thấy {MANIFEST} ở {} hay thư mục cha.",
            start.display()
        );
        return 2;
    };
    match search_index::search(&root.join(SEARCH_DB), &query, limit.clamp(1, MAX_LIMIT)) {
        Ok(hits) if hits.is_empty() => {
            println!("Không thấy kết quả cho \"{query}\". Thử từ khóa khác, ít từ hơn, hoặc grep.");
            0
        }
        Ok(hits) => {
            print!("{}", format_hits(&hits));
            0
        }
        Err(e) => {
            eprintln!("Lỗi tìm kiếm: {e}");
            1
        }
    }
}

pub fn run(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("search-truth") => Some(search(&args[2..])),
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
            "1. .officellm/truth-text/r.md:46 (tr. 2; gốc /d/r.pdf)\n   a «b»\n2. /c/x.go:2\n   func X()\n"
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
}
