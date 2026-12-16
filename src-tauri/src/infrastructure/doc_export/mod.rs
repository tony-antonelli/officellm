mod nd30;
mod numbers;
mod tex;
mod word;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::runtimes;
use super::system::{command, which};
use crate::error::{AppError, AppResult};
use crate::shared::{new_id, tail};
use numbers::Numbers;
use tex::Verbatim;

const TIDY: &str = include_str!("tidy.lua");
const NUMERIC: &str = include_str!("numeric.csl");
const FILTER: &str = include_str!("filter.lua");
const RASTER: [&str; 3] = ["png", "jpg", "jpeg"];
const VECTOR: [&str; 2] = ["pdf", "eps"];
const FIGURES: [&str; 3] = ["figure", "figure*", "sidewaysfigure"];
const EQUATIONS: [&str; 10] = [
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "eqnarray",
    "eqnarray*",
];
const SOURCE_EXT: [&str; 22] = [
    "tex", "bib", "bbl", "sty", "cls", "bst", "def", "cfg", "clo", "png", "jpg", "jpeg", "pdf",
    "eps", "svg", "ttf", "otf", "csv", "tsv", "dat", "puml", "tikz",
];
const SKIP_DIRS: [&str; 3] = ["build", "node_modules", "sources"];
const STALE: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Docx,
    Md,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub id: String,
    pub figures: Option<String>,
}

#[derive(Deserialize)]
pub struct Picture {
    pub data: String,
    pub width: f64,
}

#[derive(Serialize, Deserialize)]
struct State {
    figures: usize,
    page: word::Page,
    citeproc: bool,
    warnings: Vec<String>,
}

fn base() -> PathBuf {
    std::env::temp_dir().join("officellm-export")
}

fn sweep() {
    for e in std::fs::read_dir(base()).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|d| d > STALE));
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn tectonic(work: &Path, project: &Path, file: &str, extra: &[&str]) -> Result<(), String> {
    let bin = which("tectonic").ok_or_else(|| "tectonic".to_string())?;
    let out = command(&bin)
        .args([
            "-X",
            "compile",
            file,
            "--outdir",
            "out",
            "--keep-intermediates",
        ])
        .args(extra)
        .arg("-Z")
        .arg(format!("search-path={}", project.display()))
        .current_dir(work)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(tail(&String::from_utf8_lossy(&out.stderr), 1500))
    }
}

struct Images<'a> {
    project: &'a Path,
    work: &'a Path,
    roots: Vec<String>,
    copied: BTreeMap<PathBuf, String>,
    missing: Vec<String>,
}

impl Images<'_> {
    fn locate(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim().trim_matches('"');
        for root in &self.roots {
            let Some(p) = tex::inside(self.project, &format!("{root}{name}")) else {
                continue;
            };
            if p.is_file() {
                return Some(p);
            }
            for ext in RASTER.iter().chain(&VECTOR) {
                let q = PathBuf::from(format!("{}.{ext}", p.display()));
                if q.is_file() {
                    return Some(q);
                }
            }
        }
        None
    }

    fn is_vector(&self, name: &str) -> bool {
        self.locate(name)
            .is_some_and(|p| VECTOR.contains(&extension(&p).as_str()))
    }

    fn copy(&mut self, name: &str) -> Option<String> {
        let path = self.locate(name)?;
        if let Some(done) = self.copied.get(&path) {
            return Some(done.clone());
        }
        let ext = extension(&path);
        if !RASTER.contains(&ext.as_str()) {
            return None;
        }
        let stem: String = path
            .file_stem()?
            .to_string_lossy()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let taken = |n: &str| self.copied.values().any(|v| v == n);
        let mut to = format!("images/{stem}.{ext}");
        let mut n = 2;
        while taken(&to) {
            to = format!("images/{stem}-{n}.{ext}");
            n += 1;
        }
        std::fs::copy(&path, self.work.join(&to)).ok()?;
        self.copied.insert(path, to.clone());
        Some(to)
    }
}

fn extension(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn copy_bib_files(project: &Path, work: &Path, source: &str) -> Option<String> {
    let mut missing = vec![];
    let mut from = 0;
    while let Some((_, at)) = tex::find(source, "addbibresource", from) {
        from = at;
        let at = tex::option(source, at).map_or(at, |o| o.1);
        let Some((name, _)) = tex::group(source, at) else {
            continue;
        };
        let copied = tex::inside(project, name)
            .zip(tex::inside(work, name))
            .is_some_and(|(a, b)| {
                b.parent()
                    .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
                    && std::fs::copy(a, b).is_ok()
            });
        if !copied {
            missing.push(name.trim().to_string());
        }
    }
    (!missing.is_empty()).then(|| {
        tr!(
            "Không thấy tệp: {}",
            "Missing files: {}",
            missing.join(", ")
        )
    })
}

fn graphics_paths(preamble: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    if let Some((list, _)) =
        tex::find(preamble, "graphicspath", 0).and_then(|(_, at)| tex::group(preamble, at))
    {
        let mut at = 0;
        while let Some((p, next)) = tex::group(list, at) {
            let p = p.trim().trim_start_matches("./");
            out.push(if p.is_empty() || p.ends_with('/') {
                p.to_string()
            } else {
                format!("{p}/")
            });
            at = next;
        }
    }
    out
}

fn image_arg(s: &str, at: usize) -> Option<(&str, &str, usize)> {
    let at = at + usize::from(s[at..].starts_with('*'));
    let (opts, at) = tex::option(s, at).unwrap_or(("", at));
    let (file, end) = tex::group(s, at)?;
    Some((opts, file, end))
}

fn image_names(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut from = 0;
    while let Some((_, at)) = tex::find(s, "includegraphics", from) {
        from = at;
        if let Some((_, f, _)) = image_arg(s, at) {
            out.push(f.to_string());
        }
    }
    out
}

fn split_caption(body: &str) -> (String, String) {
    let mut rest = body.to_string();
    let mut tail = String::new();
    for name in ["caption", "label"] {
        let mut from = 0;
        while let Some((i, at)) = tex::find(&rest, name, from) {
            from = at;
            let open = rest[..i].matches("\\begin{sub").count();
            if open != rest[..i].matches("\\end{sub").count() {
                continue;
            }
            let star = at + usize::from(rest[at..].starts_with('*'));
            let after = tex::option(&rest, star).map_or(star, |o| o.1);
            let Some((_, end)) = tex::group(&rest, after) else {
                continue;
            };
            tail.push_str(&rest[i..end]);
            rest.replace_range(i..end, "");
            from = i;
        }
    }
    (rest, tail)
}

fn drawn(body: &str, images: &Images) -> bool {
    if ["tikzpicture", "axis", "forest", "pspicture", "tikzcd"]
        .iter()
        .any(|e| body.contains(&format!("\\begin{{{e}}}")))
    {
        return true;
    }
    let names = image_names(body);
    if !names.is_empty() {
        return names.iter().any(|n| images.is_vector(n));
    }
    if body.contains("\\ollmverb{")
        || body.contains("\\begin{tab")
        || body.contains("\\begin{algorithm")
        || tex::has(body, "lstinputlisting")
    {
        return false;
    }
    let mut at = 0;
    while let Some(i) = body[at..].find('\\') {
        match tex::command(body, at + i) {
            Some((n, after)) => {
                if ![
                    "centering",
                    "small",
                    "footnotesize",
                    "par",
                    "vspace",
                    "hspace",
                ]
                .contains(&n)
                {
                    return true;
                }
                at = after;
            }
            None => at += i + 2,
        }
        if at >= body.len() {
            break;
        }
    }
    false
}

fn placeholder(list: &mut Vec<String>, source: String) -> String {
    list.push(source);
    let n = list.len();
    format!("\\includegraphics[width=ollmwidth{n}x]{{images/figure-{n}.png}}")
}

fn figures(body: &str, images: &mut Images, kept: &Verbatim) -> (String, Vec<String>) {
    let mut list = vec![];
    let mut out = tex::replace_env(body, "tikzpicture", |b| {
        b.trim_start()
            .starts_with('[')
            .then(|| tex::option(b, 0))
            .flatten()
            .filter(|(o, _)| o.contains("overlay"))
            .map(|_| String::new())
    });
    for name in FIGURES {
        out = tex::replace_env(&out, name, |b| {
            let start = tex::option(b, 0).map_or(0, |o| o.1);
            let (inner, tail) = split_caption(&b[start..]);
            drawn(&inner, images).then(|| {
                let image = placeholder(&mut list, kept.restore(&inner));
                format!("\\begin{{{name}}}\n{image}\n{tail}\n\\end{{{name}}}")
            })
        });
    }
    for name in ["tikzpicture", "tikzcd", "forest"] {
        out = tex::replace_env(&out, name, |b| {
            Some(placeholder(
                &mut list,
                kept.restore(&format!("\\begin{{{name}}}{b}\\end{{{name}}}")),
            ))
        });
    }
    out = tex::replace(&out, "includegraphics", |s, at| {
        let (opts, file, end) = image_arg(s, at)?;
        if file.starts_with("images/figure-") && opts.starts_with("width=ollmwidth") {
            return None;
        }
        if images.is_vector(file) {
            return Some((
                placeholder(&mut list, format!("\\includegraphics[{opts}]{{{file}}}")),
                end,
            ));
        }
        match images.copy(file) {
            Some(to) => Some((format!("\\includegraphics[{opts}]{{{to}}}"), end)),
            None => {
                images.missing.push(file.to_string());
                None
            }
        }
    });
    (out, list)
}

fn render_figures(
    work: &Path,
    project: &Path,
    preamble: &str,
    list: &[String],
) -> AppResult<Vec<bool>> {
    let doc = |items: &[&String]| {
        let mut s = format!(
            "{preamble}\n\\usepackage[active,tightpage]{{preview}}\n\\setlength\\PreviewBorder{{2pt}}\n\\begin{{document}}\n\\pagestyle{{empty}}\n"
        );
        for i in items {
            s.push_str(&format!(
                "\\begin{{preview}}\n\\makeatletter\\def\\@captype{{figure}}\\makeatother\n{i}\n\\end{{preview}}\n"
            ));
        }
        s + "\\end{document}\n"
    };
    let build = |items: &[&String]| -> AppResult<bool> {
        std::fs::write(work.join("figures.tex"), doc(items))?;
        Ok(tectonic(work, project, "figures.tex", &[]).is_ok())
    };
    let all: Vec<&String> = list.iter().collect();
    if build(&all)? {
        return Ok(vec![true; list.len()]);
    }
    let mut good = vec![];
    for item in list {
        good.push(build(&[item])?);
    }
    let left: Vec<&String> = list
        .iter()
        .zip(&good)
        .filter(|(_, g)| **g)
        .map(|(i, _)| i)
        .collect();
    if left.is_empty() || !build(&left)? {
        return Ok(vec![false; list.len()]);
    }
    Ok(good)
}

fn bibliography(body: &str, numbers: &Numbers, title: &str, chapters: bool) -> String {
    let head = if chapters { "chapter" } else { "section" };
    let mut last = 0;
    tex::replace_env(body, "thebibliography", |b| {
        let (_, start) = tex::group(b, 0)?;
        let b = &b[start..];
        let mut out = format!("\n\\{head}*{{{title}}}\n\n\\renewcommand{{\\item}}[1][]{{}}\n");
        let mut from = tex::find(b, "bibitem", 0).map_or(b.len(), |(i, _)| i);
        out.push_str(&b[..from]);
        while let Some((_, at)) = tex::find(b, "bibitem", from) {
            let at = tex::option(b, at).map_or(at, |o| o.1);
            let (key, at) = tex::group(b, at)?;
            let end = tex::find(b, "bibitem", at).map_or(b.len(), |(i, _)| i);
            last += 1;
            let n = numbers
                .cites
                .get(key.trim())
                .and_then(|v| v.first().cloned())
                .unwrap_or_else(|| last.to_string());
            out.push_str(&format!("\n\n{{[}}{n}{{]}} {}\n\n", b[at..end].trim()));
            from = end;
        }
        Some(out)
    })
}

fn numbered_rows(b: &str, numbers: &Numbers) -> String {
    let mut out = String::new();
    let mut number: Option<String> = None;
    let (mut i, mut last, mut depth) = (0, 0, 0);
    let flush = |out: &mut String, number: &mut Option<String>| {
        if let Some(n) = number.take() {
            out.truncate(out.trim_end().len());
            out.push_str(&format!(" \\qquad ({n})"));
        }
    };
    while i < b.len() {
        if b[i..].starts_with("\\\\") {
            if depth == 0 {
                out.push_str(&b[last..i]);
                last = i;
                flush(&mut out, &mut number);
            }
            i += 2;
            continue;
        }
        let Some((name, after)) = tex::command(b, i) else {
            i += if b.as_bytes()[i] == b'\\' { 2 } else { 1 };
            continue;
        };
        match (name, tex::group(b, after)) {
            ("begin", _) => depth += 1,
            ("end", _) => depth -= 1,
            ("label", Some((key, end))) => {
                if let Some(l) = numbers.labels.get(key) {
                    out.push_str(&b[last..i]);
                    number = Some(l.number.clone());
                    last = end;
                    i = end;
                    continue;
                }
            }
            _ => {}
        }
        i = after;
    }
    out.push_str(&b[last..]);
    flush(&mut out, &mut number);
    out
}

fn equations(body: &str, numbers: &Numbers) -> String {
    EQUATIONS.iter().fold(body.to_string(), |text, name| {
        tex::replace_env(&text, name, |b| {
            let inner = numbered_rows(b, numbers);
            Some(format!("\\begin{{{name}}}{inner}\\end{{{name}}}"))
        })
    })
}

fn marks(body: &str) -> String {
    let mut out = body.to_string();
    for (name, mark) in [
        ("tableofcontents", "contents"),
        ("listoffigures", "figurelist"),
        ("listoftables", "tablelist"),
        ("newpage", "pagebreak"),
        ("clearpage", "pagebreak"),
        ("cleardoublepage", "pagebreak"),
        ("pagebreak", "pagebreak"),
    ] {
        out = tex::replace(&out, name, |s, at| {
            Some((
                format!("\n\nollm{mark}\n\n"),
                tex::option(s, at).map_or(at, |o| o.1),
            ))
        });
    }
    for (name, to) in [
        ("addchap", "chapter"),
        ("addsec", "section"),
        ("addpart", "part"),
    ] {
        out = tex::replace(&out, name, |s, at| {
            let at = at + usize::from(s[at..].starts_with('*'));
            let at = tex::option(s, at).map_or(at, |o| o.1);
            let (t, end) = tex::group(s, at)?;
            Some((format!("\\{to}*{{{t}}}"), end))
        });
    }
    out
}

fn renamed(preamble: &str, name: &str) -> Option<String> {
    let mut from = 0;
    let mut found = None;
    while let Some((_, at)) = tex::find(preamble, "renewcommand", from) {
        from = at;
        let at = at + usize::from(preamble[at..].starts_with('*'));
        let Some((what, next)) = tex::group(preamble, at) else {
            continue;
        };
        if what.trim().trim_start_matches('\\') == name {
            found = tex::group(preamble, next)
                .map(|(v, _)| v.trim().to_string())
                .filter(|v| !v.contains('\\') && !v.is_empty());
        }
    }
    found
}

fn contents_depth(preamble: &str, chapters: bool) -> i64 {
    let mut from = 0;
    let mut depth = if chapters { 2 } else { 3 };
    while let Some((_, at)) = tex::find(preamble, "setcounter", from) {
        from = at;
        if let Some((name, next)) = tex::group(preamble, at) {
            if name.trim() == "tocdepth" {
                depth = tex::group(preamble, next)
                    .and_then(|(v, _)| v.trim().parse().ok())
                    .unwrap_or(depth);
            }
        }
    }
    (if chapters { depth + 1 } else { depth }).clamp(1, 6)
}

fn loose_alignment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = text[from..].find("{\\centering") {
        let at = from + i;
        from = at + 1;
        let Some((inner, end)) = tex::group(text, at).filter(|_| !text[..at].ends_with('>')) else {
            continue;
        };
        if inner.contains("\\par") && !inner.contains("\\caption") {
            out.push_str(&text[last..at]);
            let inner = &inner["\\centering".len()..];
            out.push_str(&format!("\\begin{{center}}{inner}\\end{{center}}"));
            last = end;
            from = end;
        }
    }
    out.push_str(&text[last..]);
    let out = tex::replace(&out, "centering", |s, at| {
        tex::group(s, at).map(|(g, end)| (format!("\\begin{{center}}{g}\\end{{center}}"), end))
    });
    let out = ["raggedright", "raggedleft"].iter().fold(
        tex::replace(&out, "enspace", |_, at| Some(("\\ ".into(), at))),
        |t, name| {
            tex::replace(&t, name, |s, at| {
                tex::group(s, at).is_some().then(|| (String::new(), at))
            })
        },
    );
    [
        "centering",
        "raggedright",
        "raggedleft",
        "arraybackslash",
        "hfill",
        "noindent",
    ]
    .iter()
    .fold(out, |t, name| {
        tex::replace(&t, name, |s, at| {
            s[at..]
                .trim_start()
                .starts_with(['[', '{'])
                .then(|| (String::new(), at))
        })
    })
}

pub fn prepare(project: &Path, main: &str) -> AppResult<Prepared> {
    sweep();
    let id = new_id();
    let work = base().join(&id);
    std::fs::create_dir_all(work.join("images"))?;
    std::fs::create_dir_all(work.join("out"))?;
    let result = prepare_in(&work, project, main);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    Ok(Prepared {
        id,
        figures: result?,
    })
}

fn prepare_in(work: &Path, project: &Path, main: &str) -> AppResult<Option<String>> {
    let mut kept = Verbatim::default();
    let mut missing = vec![];
    let source = tex::flatten(project, main, &mut kept, &mut missing)
        .ok_or_else(|| AppError::msg(tr!("Không đọc được {}.", "Cannot read {}.", main)))?;
    let mut warnings = vec![];
    if !missing.is_empty() {
        warnings.push(tr!(
            "Không thấy tệp: {}",
            "Missing files: {}",
            missing.join(", ")
        ));
    }
    let document = tex::env(&source, "document", 0).ok_or_else(|| {
        AppError::msg(tr!(
            "{} chưa có \\begin{{document}}.",
            "{} has no \\begin{{document}}.",
            main
        ))
    })?;
    let mut preamble = source[..document.start].to_string();
    let mut body = document.body.to_string();

    std::fs::write(work.join("raw.tex"), kept.restore(&source))?;
    let passes: &[&str] = if tex::has(&body, "bibliography") {
        &[]
    } else {
        &["--outfmt", "aux"]
    };
    let compiled = tectonic(work, project, "raw.tex", passes);
    let numbers = std::fs::read_to_string(work.join("out/raw.aux"))
        .ok()
        .filter(|_| compiled.is_ok())
        .map(|a| numbers::parse(&a))
        .unwrap_or_default();
    if !numbers.found {
        warnings.push(tr!(
            "Tài liệu đang có lỗi LaTeX nên số chương, hình và trích dẫn có thể thiếu.",
            "The document has LaTeX errors, so chapter, figure and citation numbers may be missing."
        ));
    }

    let class = word::class_name(&preamble);
    let chapters = word::chapters(&class);
    let class_source = tex::inside(project, &format!("{class}.cls"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| tex::clean(&t, &mut Verbatim::default()))
        .unwrap_or_default();
    let vietnamese = preamble.contains("vietnam") || class_source.contains("vietnam");
    let page = word::page(&preamble, &class_source, vietnamese);

    let drawing = kept.restore(&preamble);
    let citeproc = tex::has(&body, "printbibliography");
    if let Ok(bbl) = std::fs::read_to_string(work.join("out/raw.bbl")) {
        if !citeproc {
            let bbl = tex::replace(&tex::clean(&bbl, &mut kept), "newblock", |_, at| {
                Some((String::new(), at))
            });
            body = tex::replace(&body, "bibliography", |s, at| {
                tex::group(s, at).map(|(_, end)| (bbl.clone(), end))
            });
        }
    }
    if citeproc {
        warnings.extend(copy_bib_files(project, work, &source));
        if !["authoryear", "apa", "alphabetic", "mla", "chicago"]
            .iter()
            .any(|s| preamble.contains(s))
        {
            std::fs::write(work.join("numeric.csl"), NUMERIC)?;
        }
    }
    if nd30::used(&preamble) {
        body = nd30::rewrite(&mut preamble, &body);
    }

    let mut images = Images {
        project,
        work,
        roots: graphics_paths(&preamble),
        copied: BTreeMap::new(),
        missing: vec![],
    };
    let (next, list) = figures(&body, &mut images, &kept);
    body = next;
    images.missing.sort();
    images.missing.dedup();
    if !images.missing.is_empty() {
        warnings.push(tr!(
            "Không chèn được ảnh: {}",
            "Images left out: {}",
            images.missing.join(", ")
        ));
    }

    let word = |vi: &str, en: &str| {
        if vietnamese {
            vi.to_string()
        } else {
            en.to_string()
        }
    };
    let name =
        |key: &str, vi: &str, en: &str| renamed(&preamble, key).unwrap_or_else(|| word(vi, en));
    let references = if chapters {
        name("bibname", "Tài liệu tham khảo", "Bibliography")
    } else {
        name("refname", "Tài liệu tham khảo", "References")
    };
    body = tex::replace(&body, "printbibliography", |s, at| {
        let (opts, end) = tex::option(s, at).unwrap_or(("", at));
        let title = opts
            .find("title=")
            .map(|i| &opts[i + 6..])
            .map(|t| tex::group(t, 0).map_or_else(|| t.split(',').next().unwrap_or(""), |g| g.0))
            .unwrap_or(&references);
        let head = if opts.contains("heading=none") {
            String::new()
        } else {
            format!(
                "\\{}*{{{title}}}",
                if chapters { "chapter" } else { "section" }
            )
        };
        Some((format!("\n\n{head}\n\nollmrefs\n\n"), end))
    });
    body = tex::expand_columns(&body, &tex::columns(&format!("{class_source}\n{preamble}")));
    body = tex::single_table_head(&tex::count(&preamble, &body));
    body = equations(
        &marks(&bibliography(&body, &numbers, &references, chapters)),
        &numbers,
    );
    let has_title = tex::has(&body, "maketitle");
    let meta = json!({
        "numbers": numbers,
        "chapters": chapters,
        "tab": page.text_width_twips(),
        "depth": contents_depth(&preamble, chapters),
        "separator": if preamble.contains("labelsep=period") { "." } else { ":" },
        "authoryear": preamble.contains("natbib") && !preamble.contains("numbers"),
        "citeproc": citeproc,
        "title": has_title,
        "lang": word("vi-VN", "en-US"),
        "names": {
            "figure": name("figurename", "Hình", "Figure"),
            "table": name("tablename", "Bảng", "Table"),
            "chapter": name("chaptername", "Chương", "Chapter"),
            "appendix": name("appendixname", "Phụ lục", "Appendix"),
            "section": word("Mục", "Section"),
            "equation": word("Công thức", "Equation"),
            "abstract": name("abstractname", "Tóm tắt", "Abstract"),
            "contents": name("contentsname", "Mục lục", "Contents"),
            "figures": name("listfigurename", "Danh sách hình vẽ", "List of Figures"),
            "tables": name("listtablename", "Danh sách bảng", "List of Tables"),
        },
    });
    std::fs::write(work.join("numbers.json"), serde_json::to_vec(&meta)?)?;

    let mut pdf = None;
    let mut shown = 0;
    if !list.is_empty() {
        let good = render_figures(work, project, &drawing, &list)?;
        let failed = good.iter().filter(|g| !**g).count();
        for (i, ok) in good.iter().enumerate() {
            let n = i + 1;
            let from = format!("\\includegraphics[width=ollmwidth{n}x]{{images/figure-{n}.png}}");
            let to = if *ok {
                shown += 1;
                format!("\\includegraphics[width=ollmsize{shown}x]{{images/figure-{shown}.png}}")
            } else {
                word("[Hình chưa xuất được]", "[Figure not exported]")
            };
            body = body.replace(&from, &to);
        }
        if failed > 0 {
            warnings.push(tr!(
                "{} hình chưa dựng được",
                "{} figures could not be drawn",
                failed
            ));
        }
        if shown > 0 {
            use base64::Engine;
            pdf = Some(
                base64::engine::general_purpose::STANDARD
                    .encode(std::fs::read(work.join("out/figures.pdf"))?),
            );
        }
    }
    std::fs::write(
        work.join("doc.tex"),
        kept.restore(&loose_alignment(&format!(
            "{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n"
        ))),
    )?;
    let state = State {
        figures: shown,
        page,
        citeproc,
        warnings,
    };
    std::fs::write(work.join("state.json"), serde_json::to_vec(&state)?)?;
    Ok(pdf)
}

fn pandoc(bin: &Path, work: &Path, args: &[String]) -> Result<String, String> {
    let out = command(bin)
        .args(args)
        .current_dir(work)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = tail(&String::from_utf8_lossy(&out.stderr), 2000);
    if out.status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}

fn definitions(preamble: &str) -> String {
    let mut out = String::new();
    if let Some((i, at)) = tex::find(preamble, "documentclass", 0) {
        let at = tex::option(preamble, at).map_or(at, |o| o.1);
        if let Some((_, end)) = tex::group(preamble, at) {
            out.push_str(&preamble[i..end]);
            out.push('\n');
        }
    }
    for name in [
        "newcommand",
        "renewcommand",
        "providecommand",
        "DeclareMathOperator",
        "title",
        "author",
        "date",
    ] {
        let mut from = 0;
        while let Some((i, at)) = tex::find(preamble, name, from) {
            from = at;
            let mut end = at + usize::from(preamble[at..].starts_with('*'));
            let simple = ["title", "author", "date"].contains(&name);
            if !simple {
                let Some((_, next)) = tex::group(preamble, end) else {
                    continue;
                };
                end = next;
            }
            while let Some((_, next)) = tex::option(preamble, end) {
                end = next;
            }
            let Some((_, next)) = tex::group(preamble, end) else {
                continue;
            };
            out.push_str(&preamble[i..next]);
            out.push('\n');
            from = next;
        }
    }
    out
}

pub fn work_dir(id: &str) -> AppResult<PathBuf> {
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let dir = base().join(id);
    if ok && dir.join("state.json").is_file() {
        Ok(dir)
    } else {
        Err(AppError::msg(tr!(
            "Phiên xuất đã hết hạn. Hãy xuất lại.",
            "This export has expired. Export again."
        )))
    }
}

pub fn finish(
    id: &str,
    format: Format,
    pictures: &[Picture],
    dest: &Path,
) -> AppResult<Vec<String>> {
    let work = work_dir(id)?;
    let result = finish_in(&work, format, pictures, dest);
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn finish_in(
    work: &Path,
    format: Format,
    pictures: &[Picture],
    dest: &Path,
) -> AppResult<Vec<String>> {
    use base64::Engine;
    let want = if format == Format::Docx { "docx" } else { "md" };
    if !dest.is_absolute() || extension(dest) != want {
        return Err(AppError::msg(tr!(
            "Đường dẫn xuất không hợp lệ.",
            "The export path is not valid."
        )));
    }
    let state: State = serde_json::from_slice(&std::fs::read(work.join("state.json"))?)?;
    if pictures.len() != state.figures {
        return Err(AppError::msg(tr!(
            "Chưa dựng đủ hình.",
            "Some figures were not drawn."
        )));
    }
    let bin = runtimes::managed("pandoc")
        .ok_or_else(|| AppError::msg(tr!("Chưa có Pandoc.", "Pandoc is not installed.")))?;
    let mut doc = std::fs::read_to_string(work.join("doc.tex"))?;
    for (i, p) in pictures.iter().enumerate() {
        let n = i + 1;
        let bytes = base64::engine::general_purpose::STANDARD.decode(p.data.as_bytes())?;
        std::fs::write(work.join(format!("images/figure-{n}.png")), bytes)?;
        let width = p.width.clamp(1.0, state.page.text_width_pt());
        doc = doc.replace(
            &format!("width=ollmsize{n}x"),
            &format!("width={width:.1}pt"),
        );
    }
    std::fs::write(work.join("doc.tex"), &doc)?;
    std::fs::write(work.join("filter.lua"), FILTER)?;

    let out = format!("result.{want}");
    std::fs::write(work.join("tidy.lua"), TIDY)?;
    let mut args: Vec<String> = [
        "-f",
        "latex",
        "doc.tex",
        "-o",
        &out,
        "--lua-filter",
        "filter.lua",
    ]
    .map(String::from)
    .to_vec();
    if state.citeproc {
        args.push("--citeproc".into());
        if work.join("numeric.csl").is_file() {
            args.extend(["--csl", "numeric.csl"].map(String::from));
        }
    }
    args.extend(["--lua-filter", "tidy.lua"].map(String::from));
    match format {
        Format::Docx => {
            let default = command(&bin)
                .args(["--print-default-data-file", "reference.docx"])
                .stdin(Stdio::null())
                .output()?
                .stdout;
            word::reference(&default, &state.page, &work.join("reference.docx"))?;
            args.extend(["-t", "docx", "--reference-doc", "reference.docx"].map(String::from));
        }
        Format::Md => args
            .extend(["-t", "gfm+tex_math_dollars-tex_math_gfm", "--wrap=none"].map(String::from)),
    }
    let mut warnings = state.warnings;
    if let Err(first) = pandoc(&bin, work, &args) {
        let at = doc.find("\\begin{document}").unwrap_or(0);
        std::fs::write(
            work.join("doc.tex"),
            format!("{}{}", definitions(&doc[..at]), &doc[at..]),
        )?;
        pandoc(&bin, work, &args).map_err(|_| {
            AppError::msg(tr!(
                "Chưa chuyển đổi được: {}",
                "Could not convert: {}",
                first
            ))
        })?;
    }

    if format == Format::Docx {
        std::fs::copy(work.join(&out), dest)?;
        return Ok(warnings);
    }
    let mut text = std::fs::read_to_string(work.join(&out))?;
    let stem = dest
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = format!("{stem}-images");
    let target = dest.with_file_name(&folder);
    let link: String = folder
        .chars()
        .flat_map(|c| match c {
            ' ' => "%20".chars().collect::<Vec<_>>(),
            '(' => "%28".chars().collect(),
            ')' => "%29".chars().collect(),
            c => vec![c],
        })
        .collect();
    let mut copied = 0;
    for e in std::fs::read_dir(work.join("images"))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let from = format!("images/{name}");
        if !text.contains(&from) {
            continue;
        }
        std::fs::create_dir_all(&target)?;
        std::fs::copy(e.path(), target.join(&name))?;
        text = text.replace(&format!("({from}"), &format!("({link}/{name}"));
        text = text.replace(&format!("\"{from}"), &format!("\"{link}/{name}"));
        copied += 1;
    }
    std::fs::write(dest, text)?;
    if copied > 0 {
        warnings.insert(
            0,
            tr!(
                "Ảnh nằm trong thư mục {}",
                "Images are in the folder {}",
                folder
            ),
        );
    }
    Ok(warnings)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else {
            continue;
        };
        if name.starts_with('.') && name != ".latexmkrc" || kind.is_symlink() {
            continue;
        }
        let path = e.path();
        if kind.is_dir() {
            if dir != root || !SKIP_DIRS.contains(&name.as_str()) {
                collect(root, &path, out);
            }
        } else if SOURCE_EXT.contains(&extension(&path).as_str()) || name.ends_with("latexmkrc") {
            out.push(path);
        }
    }
}

fn referenced(project: &Path, main: &str) -> Vec<PathBuf> {
    let Some(source) = tex::flatten(project, main, &mut Verbatim::default(), &mut vec![]) else {
        return vec![];
    };
    let mut names = image_names(&source);
    for name in [
        "lstinputlisting",
        "verbatiminput",
        "includepdf",
        "inputminted",
    ] {
        let mut from = 0;
        while let Some((_, at)) = tex::find(&source, name, from) {
            from = at;
            let at = tex::option(&source, at).map_or(at, |o| o.1);
            if let Some((a, next)) = tex::group(&source, at) {
                names.push(if name == "inputminted" {
                    tex::group(&source, next).map_or("", |g| g.0).to_string()
                } else {
                    a.to_string()
                });
            }
        }
    }
    let images = Images {
        project,
        work: project,
        roots: graphics_paths(&source),
        copied: BTreeMap::new(),
        missing: vec![],
    };
    names.iter().filter_map(|n| images.locate(n)).collect()
}

pub fn source_zip(project: &Path, main: &str, name: &str, dest: &Path) -> AppResult<()> {
    if !dest.is_absolute() || extension(dest) != "zip" {
        return Err(AppError::msg(tr!(
            "Đường dẫn xuất không hợp lệ.",
            "The export path is not valid."
        )));
    }
    let mut files = vec![];
    collect(project, project, &mut files);
    files.extend(referenced(project, main));
    files.sort();
    files.dedup();
    files.retain(|f| f != dest);
    let top: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let top = top.trim().trim_matches('.').to_string();
    let top = if top.is_empty() {
        "latex".to_string()
    } else {
        top
    };
    let part = dest.with_extension("zip.part");
    let write = || -> AppResult<()> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&part)?);
        let opts = zip::write::SimpleFileOptions::default();
        for f in &files {
            let rel = f
                .strip_prefix(project)
                .map_err(|e| AppError::msg(e.to_string()))?;
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            zip.start_file(format!("{top}/{rel}"), opts)
                .map_err(|e| AppError::msg(e.to_string()))?;
            zip.write_all(&std::fs::read(f)?)?;
        }
        zip.finish().map_err(|e| AppError::msg(e.to_string()))?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}
