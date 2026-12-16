use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::tex;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Entry {
    pub level: String,
    pub number: String,
    pub title: String,
    pub page: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Label {
    pub number: String,
    pub page: String,
    pub kind: String,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Numbers {
    pub found: bool,
    pub labels: BTreeMap<String, Label>,
    pub cites: BTreeMap<String, Vec<String>>,
    pub toc: Vec<Entry>,
    pub lof: Vec<Entry>,
    pub lot: Vec<Entry>,
}

fn groups(s: &str, mut at: usize, max: usize) -> Vec<&str> {
    let mut out = vec![];
    while out.len() < max {
        let Some((g, next)) = tex::group(s, at) else {
            break;
        };
        out.push(g);
        at = next;
    }
    out
}

fn plain_number(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '{' | '}'))
        .collect::<String>()
        .trim()
        .to_string()
}

fn entry(body: &str) -> Option<Entry> {
    let (_, at) = tex::find(body, "contentsline", 0)?;
    let g = groups(body, at, 3);
    let (level, text, page) = (g.first()?, g.get(1)?, g.get(2)?);
    let (number, title) = match tex::find(text, "numberline", 0).filter(|(i, _)| *i == 0) {
        Some((_, after)) => {
            let (n, end) = tex::group(text, after)?;
            (plain_number(n), text[end..].to_string())
        }
        None => (String::new(), text.to_string()),
    };
    let title = ["ignorespaces", "relax", "nonumberline", "protect"]
        .iter()
        .fold(title, |t, c| {
            tex::replace(&t, c, |_, end| Some((String::new(), end)))
        });
    Some(Entry {
        level: level.to_string(),
        number,
        title: title.trim().to_string(),
        page: page.to_string(),
    })
}

pub fn parse(aux: &str) -> Numbers {
    let mut n = Numbers {
        found: true,
        ..Default::default()
    };
    for line in aux.lines() {
        if let Some(rest) = line.strip_prefix("\\@writefile") {
            let g = groups(rest, 0, 2);
            if let (Some(list), Some(e)) = (g.first(), g.get(1).and_then(|b| entry(b))) {
                match *list {
                    "toc" => n.toc.push(e),
                    "lof" => n.lof.push(e),
                    "lot" => n.lot.push(e),
                    _ => {}
                }
            }
        } else if let Some(rest) = line.strip_prefix("\\newlabel") {
            let g = groups(rest, 0, 2);
            if let (Some(key), Some(value)) = (g.first(), g.get(1)) {
                let v = groups(value, 0, 4);
                if let Some(number) = v.first() {
                    n.labels.insert(
                        key.to_string(),
                        Label {
                            number: plain_number(number),
                            page: v.get(1).unwrap_or(&"").to_string(),
                            kind: v
                                .get(3)
                                .and_then(|a| a.split('.').next())
                                .unwrap_or("")
                                .trim_end_matches('*')
                                .to_string(),
                        },
                    );
                }
            }
        } else if let Some(rest) = line.strip_prefix("\\bibcite") {
            let g = groups(rest, 0, 2);
            if let (Some(key), Some(value)) = (g.first(), g.get(1)) {
                let v = groups(value, 0, 4);
                n.cites.insert(
                    key.to_string(),
                    if v.len() > 1 {
                        v.iter().map(|x| plain_number(x)).collect()
                    } else {
                        vec![plain_number(value)]
                    },
                );
            }
        }
    }
    n
}
