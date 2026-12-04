use std::fs;
use std::io::Read;
use std::path::Path;

use crate::domain::catalog::{OutlineEntry, TextStatus};

pub const DOC_EXTENSIONS: [&str; 2] = ["pdf", "docx"];

pub struct Extracted {
    pub text: String,
    pub pages: usize,
    pub status: TextStatus,
    pub outline: Vec<OutlineEntry>,
}

const MAX_OUTLINE: usize = 400;

impl Extracted {
    pub fn failed(pages: usize, status: TextStatus) -> Self {
        Extracted {
            text: String::new(),
            pages,
            status,
            outline: vec![],
        }
    }
}

pub fn is_document(path: &Path) -> bool {
    path.extension()
        .map(|x| DOC_EXTENSIONS.iter().any(|w| x.eq_ignore_ascii_case(w)))
        .unwrap_or(false)
}

pub fn extract(path: &Path) -> Extracted {
    let ext = path
        .extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let read = match ext.as_str() {
        "pdf" => std::panic::catch_unwind(|| pdf_pages(path)).ok().flatten(),
        "docx" => docx_text(path).map(|t| (vec![t], vec![])),
        _ => None,
    };
    let Some((pages, marks)) = read else {
        return Extracted::failed(0, TextStatus::Failed);
    };
    let count = pages.len();
    let solid: usize = pages
        .iter()
        .map(|p| p.chars().filter(|c| !c.is_whitespace()).count())
        .sum();
    if solid < (count * 10).max(40) {
        return Extracted::failed(count, TextStatus::NoText);
    }
    let text = if ext == "pdf" {
        pages
            .iter()
            .enumerate()
            .map(|(i, p)| format!("## Trang {}\n\n{}\n", i + 1, tidy(p)))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        pages.concat()
    };
    let outline = if ext == "pdf" {
        pdf_outline(marks, &pages)
    } else {
        markdown_outline(&text)
    };
    Extracted {
        text,
        pages: count,
        status: TextStatus::Ready,
        outline,
    }
}

pub struct Mark {
    level: usize,
    title: String,
    page: Option<usize>,
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn pdf_outline(marks: Vec<Mark>, pages: &[String]) -> Vec<OutlineEntry> {
    let flat: Vec<String> = pages.iter().map(|p| squash(p)).collect();
    let mut from = 0;
    marks
        .into_iter()
        .take(MAX_OUTLINE)
        .map(|m| {
            let key = squash(&m.title);
            let page = m.page.or_else(|| {
                (!key.is_empty())
                    .then(|| (from..flat.len()).find(|&i| flat[i].contains(&key)))
                    .flatten()
            });
            if let Some(p) = page {
                from = p;
            }
            OutlineEntry {
                level: m.level,
                title: m.title.split_whitespace().collect::<Vec<_>>().join(" "),
                page: page.map(|p| p + 1),
                line: None,
            }
        })
        .collect()
}

pub fn markdown_outline(text: &str) -> Vec<OutlineEntry> {
    text.lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let level = l.chars().take_while(|&c| c == '#').count();
            let title = l[level..].trim();
            (level > 0 && level <= 6 && l[level..].starts_with(' ') && !title.is_empty()).then(
                || OutlineEntry {
                    level,
                    title: title.to_string(),
                    page: None,
                    line: Some(i + 1),
                },
            )
        })
        .take(MAX_OUTLINE)
        .collect()
}

fn flatten(items: Vec<pdf_oxide::OutlineItem>, level: usize, out: &mut Vec<Mark>) {
    for it in items {
        if out.len() >= MAX_OUTLINE {
            return;
        }
        let page = match it.dest {
            Some(pdf_oxide::Destination::PageIndex(i)) => Some(i),
            _ => None,
        };
        if it.title.trim().is_empty() {
            flatten(it.children, level, out);
            continue;
        }
        out.push(Mark {
            level,
            title: it.title,
            page,
        });
        flatten(it.children, level + 1, out);
    }
}

fn tidy(page: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for line in page.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            if !blank && !out.is_empty() {
                out.push('\n');
            }
            blank = true;
        } else {
            out.push_str(l);
            out.push('\n');
            blank = false;
        }
    }
    out.trim_end().to_string()
}

fn pdf_pages(path: &Path) -> Option<(Vec<String>, Vec<Mark>)> {
    let doc = pdf_oxide::PdfDocument::open(path).ok()?;
    let n = doc.page_count().ok()?;
    let pages = (0..n)
        .map(|i| doc.extract_text(i).unwrap_or_default())
        .collect();
    let mut marks = vec![];
    if let Ok(Some(items)) = doc.get_outline() {
        flatten(items, 1, &mut marks);
    }
    Some((pages, marks))
}

fn docx_text(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .ok()?
        .read_to_string(&mut xml)
        .ok()?;
    Some(docx_xml_to_markdown(&xml))
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let len = tag[at..].find('"')?;
    Some(&tag[at..at + len])
}

fn heading_level(style: &str) -> Option<usize> {
    let s = style.to_ascii_lowercase();
    if s == "title" {
        return Some(1);
    }
    let n = s.strip_prefix("heading")?.trim_start_matches(['-', ' ']);
    n.parse::<usize>().ok().map(|n| n.clamp(1, 6))
}

pub fn docx_xml_to_markdown(xml: &str) -> String {
    let mut out = String::new();
    let mut para = String::new();
    let mut level: Option<usize> = None;
    let mut row: Vec<String> = vec![];
    let mut cell = String::new();
    let mut depth_tc = 0usize;
    let mut in_text = false;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        if in_text {
            let t = unescape(&rest[..lt]);
            if depth_tc > 0 {
                cell.push_str(&t);
            } else {
                para.push_str(&t);
            }
        }
        let Some(gt) = rest[lt..].find('>') else {
            break;
        };
        let tag = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        let name = tag
            .trim_start_matches('/')
            .split([' ', '/'])
            .next()
            .unwrap_or("");
        let closing = tag.starts_with('/');
        let target = if depth_tc > 0 { &mut cell } else { &mut para };
        match (name, closing) {
            ("w:t", false) => in_text = !tag.ends_with('/'),
            ("w:t", true) => in_text = false,
            ("w:tab", false) => target.push('\t'),
            ("w:br", false) | ("w:cr", false) => target.push('\n'),
            ("w:pStyle", false) if depth_tc == 0 => {
                level = attr(tag, "w:val").and_then(heading_level);
            }
            ("w:tc", false) => {
                depth_tc += 1;
                cell.clear();
            }
            ("w:tc", true) => {
                depth_tc = depth_tc.saturating_sub(1);
                row.push(cell.trim().replace('\n', " "));
                cell.clear();
            }
            ("w:p", true) if depth_tc > 0 => cell.push(' '),
            ("w:tr", true) => {
                if row.iter().any(|c| !c.is_empty()) {
                    out.push_str(&format!("| {} |\n", row.join(" | ")));
                }
                row.clear();
            }
            ("w:tbl", true) => out.push('\n'),
            ("w:p", true) => {
                let text = para.trim();
                if !text.is_empty() {
                    if let Some(l) = level {
                        out.push_str(&format!("{} {}\n\n", "#".repeat(l), text));
                    } else {
                        out.push_str(text);
                        out.push_str("\n\n");
                    }
                }
                para.clear();
                level = None;
            }
            _ => {}
        }
    }
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_xml_keeps_headings_paragraphs_and_tables() {
        let xml = r#"<w:document><w:body>
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chương 1</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Độ trễ &lt;5 ms </w:t></w:r><w:r><w:t>&amp; ổn định</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Máy</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Lõi</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>8</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>1.1 Bối cảnh</w:t></w:r></w:p>
</w:body></w:document>"#;
        let md = docx_xml_to_markdown(xml);
        assert_eq!(
            md,
            "# Chương 1\n\nĐộ trễ <5 ms & ổn định\n\n| Máy | Lõi |\n| A | 8 |\n\n## 1.1 Bối cảnh\n"
        );
    }

    #[test]
    fn pdf_outline_finds_named_pages_by_title() {
        let pages = vec![
            "Mục lục".to_string(),
            "Chương 1  Giới thiệu\nnội dung".to_string(),
            "tiếp".to_string(),
            "CHƯƠNG 2: Thiết kế".to_string(),
        ];
        let marks = vec![
            Mark {
                level: 1,
                title: "Chương 1 Giới thiệu".into(),
                page: None,
            },
            Mark {
                level: 1,
                title: "Chương 2: Thiết  kế".into(),
                page: None,
            },
            Mark {
                level: 2,
                title: "Không có".into(),
                page: Some(3),
            },
        ];
        let o = pdf_outline(marks, &pages);
        assert_eq!(o[0].page, Some(2));
        assert_eq!(o[1].page, Some(4));
        assert_eq!(o[1].title, "Chương 2: Thiết kế");
        assert_eq!(o[2].page, Some(4));
    }

    #[test]
    fn markdown_outline_reads_heading_lines() {
        let o = markdown_outline("# A\n\ntext #x\n## B\n#nope\n");
        let got: Vec<_> = o
            .iter()
            .map(|e| (e.level, e.title.as_str(), e.line))
            .collect();
        assert_eq!(got, [(1, "A", Some(1)), (2, "B", Some(4))]);
    }

    #[test]
    fn unescape_handles_numeric_and_unknown() {
        assert_eq!(unescape("a&#7841;&#x1EA1;&foo;&"), "aạạ&foo;&");
    }
}
