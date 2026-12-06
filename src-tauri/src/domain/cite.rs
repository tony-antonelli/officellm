use serde::{Deserialize, Serialize};

use super::text::{fold_char, page_of};

const MIN_PIECE: usize = 6;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CiteRequest {
    pub src: String,
    pub loc: String,
    pub quote: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CiteCheck {
    pub ok: bool,
    pub found: bool,
    pub file: String,
    pub name: String,
    pub rel: String,
    pub page: Option<usize>,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub line: usize,
    pub page: Option<usize>,
}

struct Folded {
    text: Vec<char>,
    at: Vec<Spot>,
}

fn fold_with_spots(text: &str) -> Folded {
    let mut out = Folded {
        text: vec![],
        at: vec![],
    };
    let mut page = None;
    let mut gap = true;
    for (i, raw) in text.lines().enumerate() {
        if let Some(p) = page_of(raw) {
            page = Some(p);
            continue;
        }
        let spot = Spot { line: i + 1, page };
        for c in raw.chars().flat_map(char::to_lowercase).map(fold_char) {
            if c.is_alphanumeric() {
                out.text.push(c);
                out.at.push(spot);
                gap = false;
            } else if !gap {
                out.text.push(' ');
                out.at.push(spot);
                gap = true;
            }
        }
        if !gap {
            out.text.push(' ');
            out.at.push(spot);
            gap = true;
        }
    }
    out
}

fn fold_quote(quote: &str) -> Vec<Vec<char>> {
    quote
        .split(['…', '|'])
        .flat_map(|s| s.split("..."))
        .map(|piece| {
            let mut v: Vec<char> = vec![];
            for c in piece.chars().flat_map(char::to_lowercase).map(fold_char) {
                if c.is_alphanumeric() {
                    v.push(c);
                } else if v.last().is_some_and(|l| *l != ' ') {
                    v.push(' ');
                }
            }
            while v.last() == Some(&' ') {
                v.pop();
            }
            v
        })
        .filter(|v| v.iter().filter(|c| c.is_alphanumeric()).count() >= MIN_PIECE)
        .collect()
}

fn find(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

pub fn locate(text: &str, quote: &str) -> Option<Spot> {
    let pieces = fold_quote(quote);
    if pieces.is_empty() {
        return None;
    }
    let doc = fold_with_spots(text);
    let mut from = 0;
    let mut first = None;
    for p in &pieces {
        let i = find(&doc.text, p, from)?;
        first.get_or_insert(doc.at[i]);
        from = i + p.len();
    }
    first
}

pub fn page_hint(loc: &str) -> Option<usize> {
    let digits: String = loc
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "## Page 1\nGiới thiệu chung.\n## Page 2\nDoanh thu quý 3 đạt 10,47 tỷ đồng,\ntăng 12% so với quý trước.\n";

    #[test]
    fn finds_quote_across_lines_without_marks() {
        let s = locate(DOC, "doanh thu quy 3 dat 10,47 ty dong, tang 12%").unwrap();
        assert_eq!(s.page, Some(2));
        assert_eq!(s.line, 4);
    }

    #[test]
    fn accepts_ellipsis_in_order_only() {
        assert!(locate(DOC, "Doanh thu quý 3 … so với quý trước").is_some());
        assert!(locate(DOC, "so với quý trước … Doanh thu quý 3").is_none());
    }

    #[test]
    fn rejects_made_up_or_tiny_quotes() {
        assert!(locate(DOC, "doanh thu quý 4 đạt 20 tỷ").is_none());
        assert!(locate(DOC, "quý").is_none());
    }

    #[test]
    fn reads_page_hints() {
        assert_eq!(page_hint("p.12"), Some(12));
        assert_eq!(page_hint("trang 3"), Some(3));
        assert_eq!(page_hint(""), None);
    }
}
