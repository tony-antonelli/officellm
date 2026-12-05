use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use diesel::sqlite::SqliteConnection;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::domain::catalog::{IndexItem, SearchHit, SearchStats};
use crate::error::AppResult;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, stamp TEXT NOT NULL, bytes INTEGER NOT NULL);
CREATE VIRTUAL TABLE IF NOT EXISTS chunks USING fts5(
  plain, body UNINDEXED, path UNINDEXED, origin UNINDEXED, line UNINDEXED, page UNINDEXED,
  tokenize = 'unicode61 remove_diacritics 2'
);";
const CHUNK_LINES: usize = 30;
const CHUNK_STEP: usize = 25;
const CHUNK_CHARS: usize = 3000;
const MAX_FILE: u64 = 512 * 1024;
const PAGE_MARKS: [&str; 2] = ["## Page ", "## Trang "];
const SNIPPET: usize = 220;
const PER_FILE: usize = 2;

#[derive(QueryableByName)]
struct FileRow {
    #[diesel(sql_type = Text)]
    path: String,
    #[diesel(sql_type = Text)]
    stamp: String,
}

#[derive(QueryableByName)]
struct Totals {
    #[diesel(sql_type = BigInt)]
    files: i64,
    #[diesel(sql_type = Nullable<BigInt>)]
    bytes: Option<i64>,
}

#[derive(QueryableByName)]
struct HitRow {
    #[diesel(sql_type = Text)]
    body: String,
    #[diesel(sql_type = Text)]
    path: String,
    #[diesel(sql_type = Text)]
    origin: String,
    #[diesel(sql_type = Integer)]
    line: i32,
    #[diesel(sql_type = Nullable<Integer>)]
    page: Option<i32>,
}

fn open(db: &Path) -> AppResult<SqliteConnection> {
    if let Some(d) = db.parent() {
        fs::create_dir_all(d)?;
    }
    let mut c = SqliteConnection::establish(&db.to_string_lossy())?;
    c.batch_execute(SCHEMA)?;
    Ok(c)
}

fn stamp(path: &Path) -> Option<(String, u64)> {
    let md = fs::metadata(path).ok()?;
    let t = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((format!("{}:{t}", md.len()), md.len()))
}

fn page_of(line: &str) -> Option<usize> {
    PAGE_MARKS
        .iter()
        .find_map(|m| line.strip_prefix(m))?
        .trim()
        .parse()
        .ok()
}

fn chunks(text: &str) -> Vec<(usize, Option<usize>, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pages = Vec::with_capacity(lines.len());
    let mut page = None;
    for l in &lines {
        page = page_of(l).or(page);
        pages.push(page);
    }
    let mut out = vec![];
    let mut start = 0;
    while start < lines.len() {
        let end = (start + CHUNK_LINES).min(lines.len());
        let mut body = String::new();
        for l in &lines[start..end] {
            if body.len() + l.len() > CHUNK_CHARS && !body.is_empty() {
                break;
            }
            body.push_str(l);
            body.push('\n');
        }
        if !body.trim().is_empty() {
            out.push((start + 1, pages[start], body));
        }
        if end == lines.len() {
            break;
        }
        start += CHUNK_STEP;
    }
    out
}

pub fn sync(db: &Path, items: &[IndexItem]) -> AppResult<SearchStats> {
    let mut c = open(db)?;
    let known: HashMap<String, String> = diesel::sql_query("SELECT path, stamp FROM files")
        .load::<FileRow>(&mut c)?
        .into_iter()
        .map(|r| (r.path, r.stamp))
        .collect();
    let wanted: HashMap<&str, &IndexItem> = items.iter().map(|i| (i.show.as_str(), i)).collect();
    c.transaction::<_, diesel::result::Error, _>(|c| {
        for path in known.keys().filter(|p| !wanted.contains_key(p.as_str())) {
            diesel::sql_query("DELETE FROM chunks WHERE path = ?")
                .bind::<Text, _>(path)
                .execute(c)?;
            diesel::sql_query("DELETE FROM files WHERE path = ?")
                .bind::<Text, _>(path)
                .execute(c)?;
        }
        Ok(())
    })?;
    for item in items {
        let Some((st, bytes)) = stamp(&item.read) else {
            continue;
        };
        if known.get(&item.show) == Some(&st) || bytes > MAX_FILE {
            continue;
        }
        let Ok(text) = fs::read_to_string(&item.read) else {
            continue;
        };
        c.transaction::<_, diesel::result::Error, _>(|c| {
            diesel::sql_query("DELETE FROM chunks WHERE path = ?")
                .bind::<Text, _>(&item.show)
                .execute(c)?;
            for (line, page, body) in chunks(&text) {
                diesel::sql_query(
                    "INSERT INTO chunks(plain, body, path, origin, line, page) VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind::<Text, _>(fold(&body))
                .bind::<Text, _>(&body)
                .bind::<Text, _>(&item.show)
                .bind::<Text, _>(&item.origin)
                .bind::<Integer, _>(line as i32)
                .bind::<Nullable<Integer>, _>(page.map(|p| p as i32))
                .execute(c)?;
            }
            diesel::sql_query("INSERT OR REPLACE INTO files(path, stamp, bytes) VALUES (?, ?, ?)")
                .bind::<Text, _>(&item.show)
                .bind::<Text, _>(&st)
                .bind::<BigInt, _>(bytes as i64)
                .execute(c)?;
            Ok(())
        })?;
    }
    Ok(stats_of(&mut c)?)
}

fn stats_of(c: &mut SqliteConnection) -> QueryResult<SearchStats> {
    let t: Totals = diesel::sql_query("SELECT COUNT(*) AS files, SUM(bytes) AS bytes FROM files")
        .get_result(c)?;
    Ok(SearchStats {
        files: t.files as usize,
        bytes: t.bytes.unwrap_or(0) as u64,
    })
}

pub fn stats(db: &Path) -> Option<SearchStats> {
    if !db.is_file() {
        return None;
    }
    stats_of(&mut open(db).ok()?).ok()
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

fn hit(word: &str, terms: &[String]) -> bool {
    let w = fold(word);
    terms
        .iter()
        .any(|t| w == *t || (t.chars().count() >= 4 && w.starts_with(t.as_str())))
}

fn snippet(line: &str, terms: &[String]) -> String {
    let mut out = String::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        let start = rest
            .find(|c: char| c.is_alphanumeric() || c == '_')
            .unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let w = &rest[..end];
        if !w.is_empty() && hit(w, terms) {
            out.push_str(&format!("«{w}»"));
        } else {
            out.push_str(w);
        }
        rest = &rest[end..];
    }
    let flat = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= SNIPPET {
        return flat;
    }
    let at = flat.find('«').unwrap_or(0);
    let from = flat[..at]
        .char_indices()
        .rev()
        .nth(SNIPPET / 3)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let body: String = flat[from..].chars().take(SNIPPET).collect();
    format!("{}{body}…", if from > 0 { "…" } else { "" })
}

fn terms(query: &str) -> Vec<String> {
    let mut seen = vec![];
    for w in words(query) {
        let w = fold(w);
        if w.chars().count() >= 2 && !seen.contains(&w) {
            seen.push(w);
        }
    }
    seen
}

pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            c => c,
        })
        .collect()
}

pub fn search(db: &Path, query: &str, limit: usize) -> AppResult<Vec<SearchHit>> {
    let terms = terms(query);
    if terms.is_empty() || !db.is_file() {
        return Ok(vec![]);
    }
    let expr = terms
        .iter()
        .map(|w| {
            let q = format!("\"{}\"", w.replace('"', ""));
            if w.chars().count() >= 4 {
                q + "*"
            } else {
                q
            }
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    let mut c = open(db)?;
    let rows: Vec<HitRow> = diesel::sql_query(
        "SELECT body, path, origin, line, page FROM chunks
         WHERE chunks MATCH ? ORDER BY bm25(chunks) LIMIT ?",
    )
    .bind::<Text, _>(&expr)
    .bind::<Integer, _>((limit * 3) as i32)
    .load(&mut c)?;
    let mut hits: Vec<SearchHit> = vec![];
    for r in rows {
        let mut page = r.page.map(|p| p as usize);
        let mut line = r.line as usize;
        let mut text = r.body.lines().next().unwrap_or("").to_string();
        let mut best = 0;
        let mut at_page = page;
        for (i, l) in r.body.lines().enumerate() {
            at_page = page_of(l).or(at_page);
            let n = {
                let mut found: Vec<&String> = vec![];
                for w in words(l) {
                    if let Some(t) = terms.iter().find(|t| hit(w, std::slice::from_ref(t))) {
                        if !found.contains(&t) {
                            found.push(t);
                        }
                    }
                }
                found.len()
            };
            if n > best {
                best = n;
                line = r.line as usize + i;
                text = l.to_string();
                page = at_page;
            }
        }
        let same: Vec<&SearchHit> = hits.iter().filter(|h| h.path == r.path).collect();
        if same.len() >= PER_FILE || same.iter().any(|h| h.line.abs_diff(line) < CHUNK_LINES) {
            continue;
        }
        hits.push(SearchHit {
            path: r.path,
            origin: r.origin,
            line,
            page,
            snippet: snippet(&text, &terms),
        });
        if hits.len() >= limit {
            break;
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_incrementally_and_finds_without_diacritics() {
        let root = std::env::temp_dir().join(format!("officellm-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let db = root.join("search.db");
        let copy = root.join("report.md");
        let mut text = String::from("## Page 1\n\nMở đầu.\n");
        for i in 0..40 {
            text.push_str(&format!("dòng đệm {i}\n"));
        }
        text.push_str("## Page 2\n\nBộ lập lịch P2C chọn máy có độ trễ thấp nhất.\n");
        fs::write(&copy, &text).unwrap();
        let code = root.join("sched.go");
        fs::write(&code, "package sched\nfunc PickWorker() {}\n").unwrap();
        let items = vec![
            IndexItem {
                read: copy.clone(),
                show: ".officellm/truth-text/report.md".into(),
                origin: "/docs/report.pdf".into(),
            },
            IndexItem {
                read: code.clone(),
                show: code.to_string_lossy().into(),
                origin: code.to_string_lossy().into(),
            },
        ];
        let st = sync(&db, &items).unwrap();
        assert_eq!(st.files, 2);

        let hits = search(&db, "lap lich do tre", 5).unwrap();
        assert_eq!(hits[0].path, ".officellm/truth-text/report.md");
        assert_eq!(hits[0].origin, "/docs/report.pdf");
        assert_eq!(hits[0].page, Some(2));
        assert_eq!(hits[0].line, 46);
        assert_eq!(
            hits[0].snippet,
            "Bộ «lập» «lịch» P2C chọn máy có «độ» «trễ» thấp nhất."
        );

        assert!(search(&db, "đệm", 5).unwrap()[0].snippet.contains("«đệm»"));
        let hits = search(&db, "pickworker", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);

        let st = sync(&db, &items[..1]).unwrap();
        assert_eq!(st.files, 1);
        assert!(search(&db, "PickWorker", 5).unwrap().is_empty());
        assert_eq!(stats(&db).unwrap().files, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn chunks_overlap_and_track_pages() {
        let text: String = (1..=60)
            .map(|i| {
                if i == 28 {
                    "## Trang 3\n".to_string()
                } else {
                    format!("l{i}\n")
                }
            })
            .collect();
        let c = chunks(&text);
        let starts: Vec<(usize, Option<usize>)> = c.iter().map(|(l, p, _)| (*l, *p)).collect();
        assert_eq!(starts, [(1, None), (26, None), (51, Some(3))]);
    }
}
