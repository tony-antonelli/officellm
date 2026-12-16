use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

const VERBATIM: [&str; 6] = [
    "verbatim",
    "verbatim*",
    "lstlisting",
    "minted",
    "Verbatim",
    "comment",
];
const MAX_DEPTH: usize = 12;

#[derive(Default)]
pub struct Verbatim(Vec<String>);

impl Verbatim {
    fn keep(&mut self, text: &str) -> String {
        self.0.push(text.to_string());
        format!("\\ollmverb{{{}}}", self.0.len() - 1)
    }

    pub fn restore(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (i, v) in self.0.iter().enumerate().rev() {
            out = out.replace(&format!("\\ollmverb{{{i}}}"), v);
        }
        out
    }
}

fn char_len(b: u8) -> usize {
    match b {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    }
}

pub fn clean(src: &str, kept: &mut Verbatim) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let end = src[i..].find('\n').map_or(b.len(), |n| i + n);
            out.push('%');
            i = end;
            continue;
        }
        if b[i] != b'\\' {
            let n = char_len(b[i]);
            out.push_str(&src[i..i + n]);
            i += n;
            continue;
        }
        if let Some((_, after)) = command(src, i).filter(|(n, _)| *n == "begin") {
            if let Some((env, body)) = group(src, after) {
                if VERBATIM.contains(&env) {
                    let close = format!("\\end{{{env}}}");
                    let end = src[body..]
                        .find(&close)
                        .map_or(b.len(), |n| body + n + close.len());
                    if env != "comment" {
                        out.push_str(&kept.keep(&src[i..end]));
                    }
                    i = end;
                    continue;
                }
            }
        }
        if let Some((name, after)) = command(src, i) {
            if (name == "verb" || name == "lstinline") && after < b.len() {
                let start = after + usize::from(b[after] == b'*');
                if let Some(d) = src[start..]
                    .chars()
                    .next()
                    .filter(|c| !c.is_alphanumeric() && *c != '{' && *c != '[')
                {
                    let from = start + d.len_utf8();
                    if let Some(n) = src[from..].find(d) {
                        let end = from + n + d.len_utf8();
                        out.push_str(&kept.keep(&src[i..end]));
                        i = end;
                        continue;
                    }
                }
            }
            out.push_str(&src[i..after]);
            i = after;
            continue;
        }
        let n = src[i + 1..].chars().next().map_or(0, char::len_utf8);
        out.push_str(&src[i..i + 1 + n]);
        i += 1 + n;
    }
    out
}

pub fn command(s: &str, at: usize) -> Option<(&str, usize)> {
    let rest = s.get(at..)?.strip_prefix('\\')?;
    let n = rest
        .bytes()
        .take_while(|c| c.is_ascii_alphabetic() || *c == b'@')
        .count();
    (n > 0).then(|| (&rest[..n], at + 1 + n))
}

fn skip_space(s: &str, mut at: usize) -> usize {
    let b = s.as_bytes();
    let mut lines = 0;
    while at < b.len() {
        match b[at] {
            b'\n' if lines > 0 => break,
            b'\n' => {
                lines += 1;
                at += 1;
            }
            b' ' | b'\t' | b'\r' => at += 1,
            b'%' => {
                at = s[at..].find('\n').map_or(b.len(), |n| at + n + 1);
            }
            _ => break,
        }
    }
    at
}

fn delimited(s: &str, at: usize, open: u8, close: u8) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let start = skip_space(s, at);
    if b.get(start) != Some(&open) {
        return None;
    }
    let (mut depth, mut i) = (0i32, start + 1);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            c if c == close && depth == 0 => return Some((&s[start + 1..i], i + 1)),
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

pub fn group(s: &str, at: usize) -> Option<(&str, usize)> {
    delimited(s, at, b'{', b'}')
}

pub fn option(s: &str, at: usize) -> Option<(&str, usize)> {
    delimited(s, at, b'[', b']')
}

pub fn find(s: &str, name: &str, from: usize) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() {
        if b[i] == b'\\' {
            match command(s, i) {
                Some((n, after)) if n == name => return Some((i, after)),
                Some((_, after)) => i = after,
                None => i += 2,
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn has(s: &str, name: &str) -> bool {
    find(s, name, 0).is_some()
}

pub fn replace(
    s: &str,
    name: &str,
    mut with: impl FnMut(&str, usize) -> Option<(String, usize)>,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut from = 0;
    while let Some((at, after)) = find(s, name, from) {
        from = after;
        if let Some((text, end)) = with(s, after) {
            out.push_str(&s[last..at]);
            out.push_str(&text);
            last = end;
            from = end;
        }
    }
    out.push_str(&s[last..]);
    out
}

pub struct Env<'a> {
    pub start: usize,
    pub body: &'a str,
    pub end: usize,
}

pub fn env<'a>(s: &'a str, name: &str, from: usize) -> Option<Env<'a>> {
    let open = format!("\\begin{{{name}}}");
    let close = format!("\\end{{{name}}}");
    let start = from + s.get(from..)?.find(&open)?;
    let body = start + open.len();
    let (mut depth, mut at) = (1, body);
    loop {
        let end = at + s[at..].find(&close)?;
        depth += s[at..end].matches(&open).count() as i32 - 1;
        at = end + close.len();
        if depth == 0 {
            return Some(Env {
                start,
                body: &s[body..end],
                end: at,
            });
        }
    }
}

pub fn replace_env(s: &str, name: &str, mut with: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    while let Some(e) = env(s, name, at) {
        out.push_str(&s[at..e.start]);
        match with(e.body) {
            Some(t) => out.push_str(&t),
            None => out.push_str(&s[e.start..e.end]),
        }
        at = e.end;
    }
    out.push_str(&s[at..]);
    out
}

pub fn inside(root: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel.trim().trim_matches('"'));
    p.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        .then(|| root.join(p))
}

pub fn flatten(
    root: &Path,
    main: &str,
    kept: &mut Verbatim,
    missing: &mut Vec<String>,
) -> Option<String> {
    let text = std::fs::read_to_string(inside(root, main)?).ok()?;
    Some(expand(root, &clean(&text, kept), kept, missing, 0))
}

fn expand(
    root: &Path,
    text: &str,
    kept: &mut Verbatim,
    missing: &mut Vec<String>,
    depth: usize,
) -> String {
    let mut out = text.to_string();
    for name in ["input", "include", "subfile"] {
        out = replace(&out, name, |s, at| {
            let (file, end) = group(s, at)?;
            if depth >= MAX_DEPTH || file.contains(['#', '\\']) {
                return None;
            }
            let found = [format!("{file}.tex"), file.to_string()]
                .iter()
                .filter_map(|f| inside(root, f))
                .find(|p| p.is_file());
            let Some(path) = found else {
                missing.push(file.to_string());
                return None;
            };
            let mut body = clean(&std::fs::read_to_string(path).ok()?, kept);
            if name == "subfile" {
                if let Some(e) = env(&body, "document", 0) {
                    body = e.body.to_string();
                }
            }
            let body = expand(root, &body, kept, missing, depth + 1);
            Some((
                if name == "include" {
                    format!("\\clearpage\n{body}\\clearpage\n")
                } else {
                    body
                },
                end,
            ))
        });
    }
    out
}

pub fn centimetres(dim: &str) -> Option<f64> {
    let d = dim.trim();
    let split = d.find(|c: char| c.is_ascii_alphabetic())?;
    let n: f64 = d[..split].trim().parse().ok()?;
    let unit: String = d[split..].chars().take(2).collect();
    Some(match unit.as_str() {
        "cm" => n,
        "mm" => n / 10.0,
        "in" => n * 2.54,
        "pt" => n * 2.54 / 72.27,
        "bp" => n * 2.54 / 72.0,
        _ => return None,
    })
}

const TABLES: [(&str, usize); 8] = [
    ("tabular", 0),
    ("longtable", 0),
    ("supertabular", 0),
    ("tabular*", 1),
    ("tabularx", 1),
    ("tabulary", 1),
    ("xltabular", 1),
    ("array", 0),
];

pub struct Column {
    name: char,
    args: usize,
    body: String,
}

pub fn columns(preamble: &str) -> Vec<Column> {
    let mut out: Vec<Column> = vec![];
    let mut from = 0;
    while let Some((_, at)) = find(preamble, "newcolumntype", from) {
        from = at;
        let Some((name, next)) = group(preamble, at) else {
            continue;
        };
        let (args, next) = option(preamble, next).unwrap_or(("0", next));
        let (Some(name), Some((body, _))) = (name.trim().chars().next(), group(preamble, next))
        else {
            continue;
        };
        out.push(Column {
            name,
            args: args.trim().parse().unwrap_or(0),
            body: body.to_string(),
        });
    }
    out
}

fn spec(s: &str, list: &[Column], depth: usize) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = s[i..].chars().next() {
        if c == '{' {
            if let Some((g, end)) = group(s, i) {
                out.push_str(&format!("{{{g}}}"));
                i = end;
                continue;
            }
        }
        i += c.len_utf8();
        let Some(col) = list.iter().find(|x| x.name == c).filter(|_| depth < 5) else {
            out.push(c);
            continue;
        };
        let mut body = col.body.clone();
        for n in 1..=col.args {
            let Some((g, end)) = group(s, i) else {
                break;
            };
            body = body.replace(&format!("#{n}"), g);
            i = end;
        }
        out.push_str(&spec(&body, list, depth + 1));
    }
    out
}

fn plain_spec(s: &str) -> String {
    let mut out = String::new();
    let mut align = None;
    let mut i = 0;
    while let Some(c) = s[i..].chars().next() {
        let at = i + c.len_utf8();
        i = at;
        let arg = group(s, skip_space(s, at));
        match (c, arg) {
            ('>', Some((g, end))) => {
                i = end;
                if has(g, "centering") {
                    align = Some('c');
                } else if has(g, "raggedleft") {
                    align = Some('r');
                } else if !has(g, "raggedright") && !has(g, "arraybackslash") {
                    out.push_str(&format!(">{{{g}}}"));
                }
            }
            ('<', Some((g, end))) => {
                i = end;
                if !has(g, "rule") {
                    out.push_str(&format!("<{{{g}}}"));
                }
            }
            ('p' | 'm' | 'b', Some((_, end))) if align.is_some() => {
                out.extend(align.take());
                i = end;
            }
            ('X' | 'L' | 'C' | 'R' | 'J', _) if align.is_some() => out.extend(align.take()),
            ('@' | '!' | '*' | 'p' | 'm' | 'b', Some((_, end))) => {
                out.push_str(&s[at - 1..end]);
                i = end;
            }
            _ => out.push(c),
        }
    }
    out
}

pub fn expand_columns(s: &str, list: &[Column]) -> String {
    replace(s, "begin", |t, at| {
        let (name, mut at) = group(t, at)?;
        let skip = TABLES.iter().find(|(n, _)| *n == name)?.1;
        let from = at;
        for _ in 0..skip {
            at = group(t, at)?.1;
        }
        at = option(t, at).map_or(at, |o| o.1);
        let (cols, end) = group(t, at)?;
        Some((
            format!(
                "\\begin{{{name}}}{}{{{}}}",
                &t[from..at],
                plain_spec(&spec(cols, list, 0))
            ),
            end,
        ))
    })
}

pub fn single_table_head(s: &str) -> String {
    replace_env(s, "longtable", |body| {
        let at = option(body, 0).map_or(0, |o| o.1);
        let (_, at) = group(body, at)?;
        let mut head = None;
        let mut first = None;
        let mut rows = at;
        let mut i = at;
        while i < body.len() {
            let Some((name, after)) = command(body, i) else {
                i += if body.as_bytes()[i] == b'\\' { 2 } else { 1 };
                continue;
            };
            match name {
                "endfirsthead" => first = Some(&body[rows..i]),
                "endhead" => head = Some(&body[rows..i]),
                "endfoot" | "endlastfoot" => {}
                _ => {
                    i = after;
                    continue;
                }
            }
            rows = after;
            i = after;
        }
        (rows != at).then(|| {
            let head = first
                .or(head)
                .map(|h| format!("{h}\\endhead"))
                .unwrap_or_default();
            format!(
                "\\begin{{longtable}}{}{head}{}\\end{{longtable}}",
                &body[..at],
                &body[rows..]
            )
        })
    })
}

#[derive(Default)]
struct Counters {
    values: BTreeMap<String, i64>,
    macros: BTreeMap<String, String>,
}

const DEFINITIONS: [&str; 3] = ["newcommand", "renewcommand", "providecommand"];

fn definition(s: &str, at: usize) -> Option<(&str, bool, &str, usize)> {
    let at = at + usize::from(s[at..].starts_with('*'));
    let (name, mut at) = group(s, at).or_else(|| {
        let end = command(s, at)?.1;
        Some((&s[at..end], end))
    })?;
    let mut args = false;
    while let Some((_, next)) = option(s, at) {
        args = true;
        at = next;
    }
    let (body, end) = group(s, at)?;
    Some((name.trim().trim_start_matches('\\'), args, body, end))
}

impl Counters {
    fn read(s: &str) -> Self {
        let mut out = Self::default();
        let mut from = 0;
        while let Some((_, at)) = find(s, "newcounter", from) {
            from = at;
            if let Some((name, end)) = group(s, at) {
                if option(s, end).is_none() {
                    out.values.insert(name.trim().to_string(), 0);
                }
            }
        }
        for kind in DEFINITIONS {
            let mut from = 0;
            while let Some((_, at)) = find(s, kind, from) {
                from = at;
                let Some((name, false, body, _)) = definition(s, at) else {
                    continue;
                };
                let steps = ["stepcounter", "refstepcounter"].iter().any(|c| {
                    find(body, c, 0)
                        .and_then(|(_, at)| group(body, at))
                        .is_some_and(|(g, _)| out.values.contains_key(g))
                });
                if steps
                    || name
                        .strip_prefix("the")
                        .is_some_and(|c| out.values.contains_key(c))
                {
                    out.macros.insert(name.to_string(), body.to_string());
                }
            }
        }
        out
    }

    fn step(&mut self, s: &str, name: &str, at: usize, depth: usize) -> Option<(String, usize)> {
        if let Some(body) = self.macros.get(name).cloned() {
            return Some((self.run(&body, depth + 1), at));
        }
        if let Some(v) = name.strip_prefix("the").and_then(|c| self.values.get(c)) {
            return Some((v.to_string(), at));
        }
        let (counter, end) = group(s, at)?;
        let value = self.values.get_mut(counter.trim())?;
        match name {
            "newcounter" => Some((String::new(), end)),
            "stepcounter" | "refstepcounter" => {
                *value += 1;
                Some((String::new(), end))
            }
            "arabic" => Some((value.to_string(), end)),
            "setcounter" | "addtocounter" => {
                let (n, end) = group(s, end)?;
                let n: i64 = n.trim().parse().ok()?;
                *value = if name == "setcounter" { n } else { *value + n };
                Some((String::new(), end))
            }
            _ => None,
        }
    }

    fn run(&mut self, s: &str, depth: usize) -> String {
        let mut out = String::with_capacity(s.len());
        let (mut i, mut last) = (0, 0);
        while i < s.len() {
            let Some((name, after)) = command(s, i) else {
                i += if s.as_bytes()[i] == b'\\' { 2 } else { 1 };
                continue;
            };
            let next = if DEFINITIONS.contains(&name) {
                i = definition(s, after).map_or(after, |d| d.3);
                None
            } else if depth < MAX_DEPTH {
                self.step(s, name, after, depth)
            } else {
                None
            };
            match next {
                Some((text, end)) => {
                    out.push_str(&s[last..i]);
                    out.push_str(&text);
                    last = end;
                    i = end;
                }
                None => i = i.max(after),
            }
        }
        out.push_str(&s[last..]);
        out
    }
}

pub fn count(preamble: &str, body: &str) -> String {
    let mut counters = Counters::read(&format!("{preamble}\n{body}"));
    if counters.values.is_empty() {
        return body.to_string();
    }
    counters.run(body, 0)
}
