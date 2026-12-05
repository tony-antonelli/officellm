mod math;
mod xml;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;

use serde::Serialize;

use crate::error::{AppError, AppResult};
use xml::El;

pub const CHECK: &str = "% docx: cần kiểm tra";
const PAGE_EMU: f64 = 5_760_000.0;

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Converted {
    pub tex: String,
    pub images: Vec<String>,
    pub headings: usize,
    pub tables: usize,
    pub equations: usize,
    pub checks: usize,
}

#[derive(Debug)]
enum Block {
    Heading(usize, String),
    Para(String, Vec<String>),
    Item {
        ordered: bool,
        level: usize,
        text: String,
        notes: Vec<String>,
    },
    Figure {
        files: Vec<(String, f64)>,
        caption: Option<String>,
        notes: Vec<String>,
    },
    Table {
        rows: Vec<Vec<Cell>>,
        cols: usize,
        caption: Option<String>,
        notes: Vec<String>,
    },
    Caption(String),
    Raw(String),
    Math(String, Vec<String>),
    PageBreak,
}

#[derive(Debug, Clone)]
struct Cell {
    text: String,
    span: usize,
    merged: bool,
}

struct Doc<'z> {
    zip: &'z mut zip::ZipArchive<fs::File>,
    rels: HashMap<String, (String, bool)>,
    styles: HashMap<String, (String, Option<usize>)>,
    numbering: HashMap<(String, usize), bool>,
    footnotes: HashMap<String, El>,
    out_dir: &'z Path,
    image_rel: String,
    images: Vec<String>,
    saved: HashMap<String, String>,
    equations: usize,
}

fn read(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let mut s = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut s).ok()?;
    Some(s)
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' | '}' | '$' | '&' | '%' | '#' | '_' => {
                out.push('\\');
                out.push(c);
            }
            '^' => out.push_str("\\^{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '\u{a0}' => out.push('~'),
            '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn heading_from_name(name: &str) -> Option<usize> {
    let n = name.to_lowercase();
    if n == "title" {
        return Some(0);
    }
    for p in ["heading", "tiêu đề", "titre", "überschrift"] {
        if let Some(rest) = n.strip_prefix(p) {
            if let Ok(v) = rest.trim().parse::<usize>() {
                return Some(v.clamp(1, 9));
            }
        }
    }
    None
}

fn strip_number(s: &str) -> String {
    let t = s.trim();
    let lower = t.to_lowercase();
    for p in ["chương", "chapter", "phần", "part"] {
        if let Some(rest) = lower.strip_prefix(p) {
            let Some(rest_orig) = t.get(t.len() - rest.len()..) else {
                continue;
            };
            let r = rest_orig.trim_start();
            let after = r.trim_start_matches(|c: char| {
                c.is_ascii_digit() || matches!(c, 'I' | 'V' | 'X' | 'L' | '.')
            });
            if after.len() < r.len() {
                return after
                    .trim_start_matches([':', '.', '-', '–', ' '])
                    .trim()
                    .to_string();
            }
        }
    }
    let after = t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    if after.len() < t.len() && after.starts_with([' ', '\t']) {
        return after.trim().to_string();
    }
    t.to_string()
}

fn caption_text(s: &str) -> Option<String> {
    let t = s.trim();
    let lower = t.to_lowercase();
    for p in [
        "hình",
        "bảng",
        "figure",
        "fig.",
        "table",
        "biểu đồ",
        "sơ đồ",
    ] {
        if let Some(rest) = lower.strip_prefix(p) {
            let Some(orig) = t.get(t.len() - rest.len()..).map(str::trim_start) else {
                continue;
            };
            let after = orig
                .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '–'));
            if after.len() < orig.len() {
                return Some(
                    after
                        .trim_start_matches([':', '.', '-', '–', ' '])
                        .trim()
                        .to_string(),
                );
            }
        }
    }
    None
}

impl Doc<'_> {
    fn load(&mut self) {
        if let Some(x) = read(self.zip, "word/_rels/document.xml.rels") {
            for r in xml::parse(&x)
                .els()
                .flat_map(|e| e.els().collect::<Vec<_>>())
            {
                if let (Some(id), Some(t)) = (r.attr("Id"), r.attr("Target")) {
                    self.rels.insert(
                        id.into(),
                        (t.into(), r.attr("TargetMode") == Some("External")),
                    );
                }
            }
        }
        if let Some(x) = read(self.zip, "word/styles.xml") {
            let root = xml::parse(&x);
            let mut all = vec![];
            root.find_all("w:style", &mut all);
            for s in all {
                let Some(id) = s.attr("w:styleId") else {
                    continue;
                };
                let name = s.val("w:name").unwrap_or(id).to_string();
                let lvl = s
                    .child("w:pPr")
                    .and_then(|p| p.val("w:outlineLvl"))
                    .and_then(|v| v.parse::<usize>().ok());
                self.styles.insert(id.into(), (name, lvl));
            }
        }
        if let Some(x) = read(self.zip, "word/numbering.xml") {
            let root = xml::parse(&x);
            let mut abs: HashMap<String, HashMap<usize, bool>> = HashMap::new();
            let mut list = vec![];
            root.find_all("w:abstractNum", &mut list);
            for a in list {
                let Some(id) = a.attr("w:abstractNumId") else {
                    continue;
                };
                let mut lv = HashMap::new();
                for l in a.children("w:lvl") {
                    let i = l.attr("w:ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
                    let fmt = l.val("w:numFmt").unwrap_or("bullet");
                    lv.insert(i, !matches!(fmt, "bullet" | "none"));
                }
                abs.insert(id.into(), lv);
            }
            let mut nums = vec![];
            root.find_all("w:num", &mut nums);
            for n in nums {
                let (Some(id), Some(a)) = (n.attr("w:numId"), n.val("w:abstractNumId")) else {
                    continue;
                };
                if let Some(lv) = abs.get(a) {
                    for (i, o) in lv {
                        self.numbering.insert((id.into(), *i), *o);
                    }
                }
            }
        }
        if let Some(x) = read(self.zip, "word/footnotes.xml") {
            let root = xml::parse(&x);
            let mut list = vec![];
            root.find_all("w:footnote", &mut list);
            for f in list {
                if let Some(id) = f.attr("w:id") {
                    self.footnotes.insert(id.into(), f.clone());
                }
            }
        }
    }

    fn style_level(&self, p: &El) -> Option<usize> {
        let ppr = p.child("w:pPr")?;
        if let Some(v) = ppr
            .val("w:outlineLvl")
            .and_then(|v| v.parse::<usize>().ok())
        {
            if v < 9 {
                return Some(v + 1);
            }
        }
        let id = ppr.val("w:pStyle")?;
        let (name, lvl) = self
            .styles
            .get(id)
            .cloned()
            .unwrap_or((id.to_string(), None));
        heading_from_name(&name)
            .or_else(|| heading_from_name(id))
            .or(lvl.filter(|l| *l < 9).map(|l| l + 1))
    }

    fn style_name(&self, p: &El) -> String {
        let Some(id) = p.child("w:pPr").and_then(|x| x.val("w:pStyle")) else {
            return String::new();
        };
        self.styles
            .get(id)
            .map(|s| s.0.to_lowercase())
            .unwrap_or_else(|| id.to_lowercase())
    }

    fn is_caption(&self, p: &El) -> bool {
        let Some(id) = p.child("w:pPr").and_then(|x| x.val("w:pStyle")) else {
            return false;
        };
        let name = self
            .styles
            .get(id)
            .map(|s| s.0.to_lowercase())
            .unwrap_or_else(|| id.to_lowercase());
        name == "caption" || name.contains("chú thích") || id.eq_ignore_ascii_case("caption")
    }

    fn save_image(&mut self, rid: &str) -> Option<(String, bool)> {
        let (target, ext) = self.rels.get(rid)?.clone();
        if ext {
            return None;
        }
        if let Some(done) = self.saved.get(&target) {
            return Some((done.clone(), true));
        }
        let mut parts: Vec<&str> = vec!["word"];
        for seg in target.trim_start_matches('/').split('/') {
            match seg {
                ".." => {
                    parts.pop();
                }
                "." | "" => {}
                s => parts.push(s),
            }
        }
        let inner = parts.join("/");
        let inner = if target.starts_with('/') {
            target.trim_start_matches('/').to_string()
        } else {
            inner
        };
        let mut bytes = vec![];
        self.zip
            .by_name(&inner)
            .ok()?
            .read_to_end(&mut bytes)
            .ok()?;
        let file = inner.rsplit('/').next().unwrap_or("image").to_string();
        let dir = self.out_dir.join(&self.image_rel);
        fs::create_dir_all(&dir).ok()?;
        fs::write(dir.join(&file), &bytes).ok()?;
        let rel = format!("{}/{}", self.image_rel, file);
        self.saved.insert(target, rel.clone());
        self.images.push(rel.clone());
        let ok = matches!(
            file.rsplit('.').next().map(|e| e.to_lowercase()).as_deref(),
            Some("png" | "jpg" | "jpeg" | "pdf")
        );
        Some((rel, ok))
    }

    fn drawing(&mut self, e: &El, figs: &mut Vec<(String, f64)>, notes: &mut Vec<String>) {
        let mut blips = vec![];
        e.find_all("a:blip", &mut blips);
        let mut ids: Vec<String> = blips
            .iter()
            .filter_map(|b| b.attr("r:embed").or_else(|| b.attr("r:link")))
            .map(String::from)
            .collect();
        let mut vml = vec![];
        e.find_all("v:imagedata", &mut vml);
        ids.extend(vml.iter().filter_map(|v| v.attr("r:id")).map(String::from));
        let width = e
            .find("wp:extent")
            .and_then(|x| x.attr("cx"))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|cx| ((cx / PAGE_EMU).clamp(0.15, 1.0) * 100.0).round() / 100.0)
            .unwrap_or(0.8);
        if ids.is_empty() {
            notes.push("hình vẽ/khung chữ trong Word chưa chuyển được".into());
        }
        for id in ids {
            match self.save_image(&id) {
                Some((rel, true)) => figs.push((rel, width)),
                Some((rel, false)) => notes.push(format!(
                    "ảnh {rel} có định dạng LaTeX không đọc được, cần đổi sang PNG"
                )),
                None => notes.push("ảnh liên kết ngoài hoặc không đọc được".into()),
            }
        }
    }

    fn inline(
        &mut self,
        e: &El,
        out: &mut String,
        figs: &mut Vec<(String, f64)>,
        notes: &mut Vec<String>,
        brk: &mut bool,
    ) {
        for k in e.els() {
            match k.name.as_str() {
                "w:r" => self.run(k, out, figs, notes, brk),
                "w:hyperlink" => {
                    let mut inner = String::new();
                    self.inline(k, &mut inner, figs, notes, brk);
                    match k
                        .attr("r:id")
                        .and_then(|id| self.rels.get(id))
                        .filter(|r| r.1)
                    {
                        Some((url, _)) => out.push_str(&format!(
                            "\\href{{{}}}{{{}}}",
                            url.replace('%', "\\%").replace('#', "\\#"),
                            inner
                        )),
                        None => out.push_str(&inner),
                    }
                }
                "m:oMath" => {
                    let m = math::omml(k);
                    self.equations += 1;
                    if m.unsure {
                        notes.push("công thức có phần chưa chắc chắn".into());
                    }
                    if !m.tex.is_empty() {
                        out.push_str(&format!("${}$", m.tex));
                    }
                }
                "m:oMathPara" => {
                    let m = math::omml(k);
                    self.equations += 1;
                    if m.unsure {
                        notes.push("công thức có phần chưa chắc chắn".into());
                    }
                    out.push_str(&format!("\u{1}{}\u{1}", m.tex));
                }
                "w:ins" | "w:smartTag" | "w:fldSimple" | "w:sdt" | "w:sdtContent"
                | "w:customXml" => self.inline(k, out, figs, notes, brk),
                _ => {}
            }
        }
    }

    fn run(
        &mut self,
        r: &El,
        out: &mut String,
        figs: &mut Vec<(String, f64)>,
        notes: &mut Vec<String>,
        brk: &mut bool,
    ) {
        let pr = r.child("w:rPr");
        let b = pr.is_some_and(|p| p.flag("w:b"));
        let i = pr.is_some_and(|p| p.flag("w:i"));
        let u = pr.is_some_and(|p| {
            p.child("w:u")
                .is_some_and(|x| x.attr("w:val") != Some("none"))
        });
        let s = pr.is_some_and(|p| p.flag("w:strike"));
        let va = pr.and_then(|p| p.val("w:vertAlign"));
        let mut text = String::new();
        for k in r.els() {
            match k.name.as_str() {
                "w:t" => text.push_str(&escape(&k.text())),
                "w:tab" => text.push(' '),
                "w:noBreakHyphen" => text.push('-'),
                "w:sym" => text.push_str(&escape(
                    &k.attr("w:char")
                        .and_then(|c| u32::from_str_radix(c, 16).ok())
                        .and_then(char::from_u32)
                        .map(String::from)
                        .unwrap_or_default(),
                )),
                "w:br" | "w:cr" => {
                    if k.attr("w:type") == Some("page") {
                        *brk = true;
                    } else {
                        text.push_str("\\\\\n");
                    }
                }
                "w:drawing" | "w:pict" | "w:object" => self.drawing(k, figs, notes),
                "w:footnoteReference" => {
                    if let Some(f) = k
                        .attr("w:id")
                        .and_then(|id| self.footnotes.get(id).cloned())
                    {
                        let mut body = String::new();
                        for p in f.children("w:p") {
                            let mut part = String::new();
                            let mut nb = false;
                            self.inline(p, &mut part, figs, notes, &mut nb);
                            if !body.is_empty() {
                                body.push(' ');
                            }
                            body.push_str(part.trim());
                        }
                        text.push_str(&format!("\\footnote{{{}}}", body.trim()));
                    }
                }
                _ => {}
            }
        }
        if text.trim().is_empty() {
            out.push_str(&text);
            return;
        }
        let mut t = text;
        if let Some(v) = va {
            if v == "superscript" {
                t = format!("\\textsuperscript{{{t}}}");
            } else if v == "subscript" {
                t = format!("\\textsubscript{{{t}}}");
            }
        }
        if s {
            t = format!("\\sout{{{t}}}");
            notes.push("chữ gạch ngang cần gói ulem".into());
        }
        if u {
            t = format!("\\underline{{{t}}}");
        }
        if i {
            t = format!("\\textit{{{t}}}");
        }
        if b {
            t = format!("\\textbf{{{t}}}");
        }
        out.push_str(&t);
    }

    fn paragraph(&mut self, p: &El, blocks: &mut Vec<Block>, next_tbl: bool) {
        let mut text = String::new();
        let mut figs = vec![];
        let mut notes = vec![];
        let mut brk = false;
        self.inline(p, &mut text, &mut figs, &mut notes, &mut brk);
        let text = merge_marks(text.trim());
        let plain = plain_text(p);
        let style = self.style_name(p);
        if style.starts_with("toc") || style == "table of figures" {
            return;
        }
        let level = self.style_level(p);
        if let Some(l) = level.filter(|_| !plain.trim().is_empty()) {
            let h = strip_number(&plain);
            let key = h.to_lowercase();
            if key == "mục lục" || key == "table of contents" || key == "contents" {
                blocks.push(Block::Raw("\\tableofcontents".into()));
            } else if key.starts_with("danh mục hình") || key == "list of figures" {
                blocks.push(Block::Raw("\\listoffigures".into()));
            } else if key.starts_with("danh mục bảng") || key == "list of tables" {
                blocks.push(Block::Raw("\\listoftables".into()));
            } else {
                blocks.push(Block::Heading(l, escape(&h)));
            }
        } else if figs.is_empty()
            && !plain.trim().is_empty()
            && (self.is_caption(p)
                || (plain.len() < 260
                    && caption_text(&plain).is_some()
                    && adjacent_float(blocks, next_tbl)))
        {
            let c = caption_text(&plain).unwrap_or_else(|| plain.trim().to_string());
            blocks.push(Block::Caption(escape(&c)));
        } else if let Some((num, lvl)) = list_info(p) {
            let ordered = self.numbering.get(&(num, lvl)).copied().unwrap_or(false);
            if !text.is_empty() {
                blocks.push(Block::Item {
                    ordered,
                    level: lvl,
                    text: display_math(&text, true),
                    notes: std::mem::take(&mut notes),
                });
            }
        } else if let Some(math) = display_only(&text) {
            blocks.push(Block::Math(math, std::mem::take(&mut notes)));
        } else if !text.is_empty() {
            blocks.push(Block::Para(
                display_math(&text, false),
                std::mem::take(&mut notes),
            ));
        }
        if !figs.is_empty() {
            blocks.push(Block::Figure {
                files: figs,
                caption: None,
                notes: std::mem::take(&mut notes),
            });
        } else if !notes.is_empty() {
            match blocks.last_mut() {
                Some(Block::Para(_, n)) if !text.is_empty() => n.extend(notes),
                _ => blocks.push(Block::Para(String::new(), notes)),
            }
        }
        if brk {
            blocks.push(Block::PageBreak);
        }
    }

    fn table(&mut self, t: &El, blocks: &mut Vec<Block>) {
        let mut rows = vec![];
        let mut notes = vec![];
        let mut cols = 0;
        let mut cell_figs = vec![];
        let mut texts: Vec<String> = vec![];
        for tr in t.children("w:tr") {
            let mut row = vec![];
            for tc in tr.children("w:tc") {
                let pr = tc.child("w:tcPr");
                let span = pr
                    .and_then(|p| p.val("w:gridSpan"))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1usize);
                let merged = pr
                    .and_then(|p| p.child("w:vMerge"))
                    .is_some_and(|v| v.attr("w:val") != Some("restart"));
                let mut parts = vec![];
                for k in tc.els() {
                    match k.name.as_str() {
                        "w:p" => {
                            let mut s = String::new();
                            let mut figs = vec![];
                            let mut nb = false;
                            self.inline(k, &mut s, &mut figs, &mut notes, &mut nb);
                            let s = display_math(&merge_marks(s.trim()), true);
                            cell_figs.extend(figs);
                            if !s.is_empty() {
                                texts.push(s.clone());
                                parts.push(s);
                            }
                        }
                        "w:tbl" => notes.push("bảng lồng trong bảng chưa chuyển được".into()),
                        _ => {}
                    }
                }
                row.push(Cell {
                    text: if merged {
                        String::new()
                    } else {
                        parts.join(" \\newline ")
                    },
                    span,
                    merged,
                });
            }
            cols = cols.max(row.iter().map(|c| c.span).sum());
            rows.push(row);
        }
        if !cell_figs.is_empty() && texts.len() <= 1 {
            let caption = texts
                .first()
                .map(|t| caption_text(t).unwrap_or_else(|| t.clone()));
            blocks.push(Block::Figure {
                files: cell_figs,
                caption,
                notes,
            });
        } else if cols > 0 {
            if !cell_figs.is_empty() {
                notes.push("bảng có ảnh trong ô, ảnh được đặt ngay sau bảng".into());
            }
            blocks.push(Block::Table {
                rows,
                cols,
                caption: None,
                notes,
            });
            if !cell_figs.is_empty() {
                blocks.push(Block::Figure {
                    files: cell_figs,
                    caption: None,
                    notes: vec![],
                });
            }
        }
    }

    fn body(&mut self, e: &El, blocks: &mut Vec<Block>) {
        let kids: Vec<&El> = e.els().collect();
        for (i, k) in kids.iter().enumerate() {
            let k = *k;
            match k.name.as_str() {
                "w:p" => self.paragraph(
                    k,
                    blocks,
                    kids.get(i + 1).is_some_and(|n| n.name == "w:tbl"),
                ),
                "w:tbl" => self.table(k, blocks),
                "w:sdt" | "w:sdtContent" | "w:customXml" => self.body(k, blocks),
                _ => {}
            }
        }
    }
}

fn adjacent_float(blocks: &[Block], next_tbl: bool) -> bool {
    next_tbl
        || matches!(
            blocks.last(),
            Some(Block::Figure { caption: None, .. } | Block::Table { caption: None, .. })
        )
}

fn display_math(text: &str, inline: bool) -> String {
    let mut out = String::new();
    for (i, part) in text.split('\u{1}').enumerate() {
        if i % 2 == 0 {
            out.push_str(part);
        } else if inline {
            out.push_str(&format!("${part}$"));
        } else {
            out.push_str(&format!("\n\\[\n{part}\n\\]\n"));
        }
    }
    out.trim().to_string()
}

fn plain_text(e: &El) -> String {
    let mut s = String::new();
    for k in e.els() {
        match k.name.as_str() {
            "w:t" => s.push_str(&k.text()),
            "w:tab" => s.push(' '),
            "w:instrText" | "w:delText" | "w:del" | "w:pPr" | "w:rPr" | "w:footnoteReference" => {}
            _ => s.push_str(&plain_text(k)),
        }
    }
    s
}

fn list_info(p: &El) -> Option<(String, usize)> {
    let n = p.child("w:pPr")?.child("w:numPr")?;
    let id = n.val("w:numId")?;
    if id == "0" {
        return None;
    }
    Some((
        id.to_string(),
        n.val("w:ilvl").and_then(|v| v.parse().ok()).unwrap_or(0),
    ))
}

fn display_only(text: &str) -> Option<String> {
    let t = text.trim();
    let inner = t.strip_prefix('\u{1}')?.strip_suffix('\u{1}')?;
    (!inner.contains('\u{1}')).then(|| inner.to_string())
}

fn merge_marks(s: &str) -> String {
    let mut out = s.to_string();
    for cmd in ["textbf", "textit", "underline"] {
        let pat = format!("}}\\{cmd}{{");
        loop {
            let open = format!("\\{cmd}{{");
            let mut changed = false;
            if let Some(pos) = out.find(&pat) {
                let before = &out[..pos];
                if before
                    .rfind(&open)
                    .is_some_and(|o| !before[o + open.len()..].contains('}'))
                {
                    out.replace_range(pos..pos + pat.len(), "");
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    out
}

fn notes_tex(notes: &[String]) -> String {
    let mut seen = HashSet::new();
    notes
        .iter()
        .filter(|n| seen.insert(n.as_str()))
        .map(|n| format!("{CHECK}: {n}\n"))
        .collect()
}

fn render(blocks: Vec<Block>, top: &str) -> (String, usize, usize) {
    let levels: Vec<usize> = blocks
        .iter()
        .filter_map(|b| {
            if let Block::Heading(l, _) = b {
                Some(*l).filter(|l| *l > 0)
            } else {
                None
            }
        })
        .collect();
    let min = levels.iter().copied().min().unwrap_or(1);
    let cmds: &[&str] = if top == "section" {
        &[
            "section",
            "subsection",
            "subsubsection",
            "paragraph",
            "subparagraph",
        ]
    } else {
        &[
            "chapter",
            "section",
            "subsection",
            "subsubsection",
            "paragraph",
        ]
    };
    let mut blocks = blocks;
    let mut i = 0;
    while i < blocks.len() {
        if let Block::Caption(c) = &blocks[i] {
            let c = c.clone();
            let prev = i.checked_sub(1);
            let next = i + 1;
            let took = match prev.map(|p| &mut blocks[p]) {
                Some(Block::Figure {
                    caption: cap @ None,
                    ..
                }) => {
                    *cap = Some(c.clone());
                    true
                }
                _ => false,
            } || match blocks.get_mut(next) {
                Some(Block::Table {
                    caption: cap @ None,
                    ..
                })
                | Some(Block::Figure {
                    caption: cap @ None,
                    ..
                }) => {
                    *cap = Some(c.clone());
                    true
                }
                _ => false,
            } || match prev.map(|p| &mut blocks[p]) {
                Some(Block::Table {
                    caption: cap @ None,
                    ..
                }) => {
                    *cap = Some(c.clone());
                    true
                }
                _ => false,
            };
            if took {
                blocks.remove(i);
                continue;
            }
            blocks[i] = Block::Para(c, vec![]);
        }
        i += 1;
    }
    let mut out = String::new();
    let mut lists: Vec<(usize, bool)> = vec![];
    let mut checks = 0;
    let mut tables = 0;
    let close_to = |lists: &mut Vec<(usize, bool)>, out: &mut String, level: Option<usize>| {
        while let Some(&(l, o)) = lists.last() {
            if level.is_some_and(|lv| lv >= l) {
                break;
            }
            lists.pop();
            out.push_str(if o {
                "\\end{enumerate}\n"
            } else {
                "\\end{itemize}\n"
            });
        }
    };
    for b in blocks {
        if !matches!(b, Block::Item { .. }) && !lists.is_empty() {
            close_to(&mut lists, &mut out, None);
            out.push('\n');
        }
        match b {
            Block::Heading(0, t) => out.push_str(&format!("% Tiêu đề tài liệu: {t}\n\n")),
            Block::Heading(l, t) => {
                let cmd = cmds[(l - min).min(cmds.len() - 1)];
                out.push_str(&format!("\\{cmd}{{{t}}}\n\n"));
            }
            Block::Para(t, n) => {
                checks += n.len();
                out.push_str(&notes_tex(&n));
                out.push_str(&t);
                out.push_str("\n\n");
            }
            Block::Math(m, n) => {
                checks += n.len();
                out.push_str(&notes_tex(&n));
                out.push_str(&format!("\\[\n{m}\n\\]\n\n"));
            }
            Block::Item {
                ordered,
                level,
                text,
                notes,
            } => {
                close_to(&mut lists, &mut out, Some(level));
                if lists.last().is_none_or(|&(l, _)| l < level) {
                    lists.push((level, ordered));
                    out.push_str(if ordered {
                        "\\begin{enumerate}\n"
                    } else {
                        "\\begin{itemize}\n"
                    });
                }
                checks += notes.len();
                out.push_str(&notes_tex(&notes));
                out.push_str(&format!("  \\item {text}\n"));
            }
            Block::Figure {
                files,
                caption,
                notes,
            } => {
                checks += notes.len();
                out.push_str(&notes_tex(&notes));
                out.push_str("\\begin{figure}[htbp]\n  \\centering\n");
                for (f, w) in &files {
                    out.push_str(&format!(
                        "  \\includegraphics[width={w}\\linewidth]{{{f}}}\n"
                    ));
                }
                if let Some(c) = caption {
                    out.push_str(&format!("  \\caption{{{c}}}\n"));
                }
                out.push_str("\\end{figure}\n\n");
            }
            Block::Table {
                rows,
                cols,
                caption,
                notes,
            } => {
                tables += 1;
                checks += notes.len();
                out.push_str(&notes_tex(&notes));
                let w = format!("{:.2}", 0.94 / cols as f64);
                out.push_str("\\begin{table}[htbp]\n  \\centering\n");
                if let Some(c) = &caption {
                    out.push_str(&format!("  \\caption{{{c}}}\n"));
                }
                out.push_str(&format!(
                    "  \\begin{{tabular}}{{|{}}}\n  \\hline\n",
                    format!("p{{{w}\\linewidth}}|").repeat(cols)
                ));
                for row in rows {
                    let mut cells = vec![];
                    let mut used = 0;
                    for c in row {
                        used += c.span;
                        if c.span > 1 {
                            let ww = format!("{:.2}", 0.94 / cols as f64 * c.span as f64);
                            cells.push(format!(
                                "\\multicolumn{{{}}}{{|p{{{ww}\\linewidth}}|}}{{{}}}",
                                c.span, c.text
                            ));
                        } else {
                            cells.push(if c.merged { String::new() } else { c.text });
                        }
                    }
                    while used < cols {
                        cells.push(String::new());
                        used += 1;
                    }
                    out.push_str(&format!("    {} \\\\ \\hline\n", cells.join(" & ")));
                }
                out.push_str("  \\end{tabular}\n\\end{table}\n\n");
            }
            Block::Caption(c) => out.push_str(&format!("{c}\n\n")),
            Block::Raw(t) => out.push_str(&format!("{t}\n\n")),
            Block::PageBreak => out.push_str("\\clearpage\n\n"),
        }
    }
    close_to(&mut lists, &mut out, None);
    (out.trim_end().to_string() + "\n", checks, tables)
}

pub fn convert(docx: &Path, out_dir: &Path, image_rel: &str, top: &str) -> AppResult<Converted> {
    let file = fs::File::open(docx)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| AppError::msg(format!("Không đọc được tệp Word: {e}")))?;
    let body = read(&mut zip, "word/document.xml")
        .ok_or_else(|| AppError::msg("Tệp Word không có nội dung (word/document.xml)"))?;
    let root = xml::parse(&body);
    let mut doc = Doc {
        zip: &mut zip,
        rels: HashMap::new(),
        styles: HashMap::new(),
        numbering: HashMap::new(),
        footnotes: HashMap::new(),
        out_dir,
        image_rel: image_rel.trim_matches('/').to_string(),
        images: vec![],
        saved: HashMap::new(),
        equations: 0,
    };
    doc.load();
    let mut blocks = vec![];
    if let Some(b) = root.find("w:body") {
        doc.body(b, &mut blocks);
    }
    let headings = blocks
        .iter()
        .filter(|b| matches!(b, Block::Heading(l, _) if *l > 0))
        .count();
    let (tex, checks, tables) = render(blocks, top);
    Ok(Converted {
        tex,
        images: doc.images,
        headings,
        tables,
        equations: doc.equations,
        checks,
    })
}

#[cfg(test)]
mod tests;
