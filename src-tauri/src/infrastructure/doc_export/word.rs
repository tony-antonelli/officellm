use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::tex;
use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone)]
pub struct Page {
    pub font: String,
    pub size: f64,
    pub width: f64,
    pub height: f64,
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
    pub indent: f64,
    pub spacing: f64,
    pub stretch: f64,
    pub chapters: bool,
}

impl Page {
    pub fn text_width_pt(&self) -> f64 {
        (self.width - self.left - self.right) * 72.27 / 2.54
    }

    pub fn text_width_twips(&self) -> i64 {
        twips(self.width - self.left - self.right)
    }
}

fn class(preamble: &str) -> (String, String) {
    let Some((_, at)) = tex::find(preamble, "documentclass", 0) else {
        return Default::default();
    };
    let (opts, at) = tex::option(preamble, at).unwrap_or(("", at));
    (
        tex::group(preamble, at)
            .map_or("", |g| g.0)
            .trim()
            .to_string(),
        opts.to_string(),
    )
}

fn number_before(s: &str, unit: &str) -> Option<f64> {
    s.split(',')
        .filter_map(|o| {
            o.rsplit('=')
                .next()?
                .trim()
                .strip_suffix(unit)?
                .trim()
                .parse()
                .ok()
        })
        .next()
}

fn geometry(text: &str) -> Option<String> {
    let mut out: Option<String> = None;
    for name in ["usepackage", "RequirePackage"] {
        let mut from = 0;
        while let Some((_, at)) = tex::find(text, name, from) {
            from = at;
            if let Some((opts, next)) = tex::option(text, at) {
                if tex::group(text, next).is_some_and(|(p, _)| p.trim() == "geometry") {
                    out = Some(opts.to_string());
                }
            }
        }
    }
    if let Some((g, _)) = tex::find(text, "geometry", 0).and_then(|(_, at)| tex::group(text, at)) {
        out = Some(format!("{},{g}", out.unwrap_or_default()));
    }
    out
}

fn length(text: &str, name: &str) -> Option<f64> {
    let mut from = 0;
    let mut found = None;
    while let Some((_, at)) = tex::find(text, "setlength", from) {
        from = at;
        if let Some((what, next)) = tex::group(text, at) {
            if what.trim() == name {
                found = tex::group(text, next).and_then(|(d, _)| tex::centimetres(d));
            }
        }
    }
    found
}

pub fn page(preamble: &str, class_source: &str, vietnamese: bool) -> Page {
    let all = format!("{class_source}\n{preamble}");
    let (name, opts) = class(preamble);
    let inner = tex::find(class_source, "LoadClass", 0)
        .and_then(|(_, at)| tex::option(class_source, at))
        .map_or("", |o| o.0);
    let size = number_before(&opts, "pt")
        .or_else(|| number_before(inner, "pt"))
        .unwrap_or(11.0)
        .clamp(9.0, 20.0);
    let mut p = Page {
        font: tex::find(&all, "setmainfont", 0)
            .and_then(|(_, at)| tex::group(&all, at))
            .map(|(f, _)| f.trim().to_string())
            .filter(|f| !f.is_empty() && !f.contains(['.', '\\', '<', '&', '"']))
            .unwrap_or_else(|| "Times New Roman".into()),
        size,
        width: 21.0,
        height: 29.7,
        top: 2.5,
        bottom: 2.5,
        left: 2.5,
        right: 2.5,
        indent: length(&all, "\\parindent").unwrap_or(if vietnamese { 1.0 } else { 0.0 }),
        spacing: length(&all, "\\parskip").map_or(6.0, |c| c * 72.27 / 2.54),
        stretch: tex::find(&all, "setstretch", 0)
            .and_then(|(_, at)| tex::group(&all, at))
            .and_then(|(v, _)| v.trim().parse().ok())
            .unwrap_or(if tex::has(&all, "onehalfspacing") {
                1.35_f64
            } else {
                1.1
            })
            .clamp(1.0, 2.5),
        chapters: chapters(&name),
    };
    let geo = geometry(&all).unwrap_or_default();
    if opts.contains("letterpaper") || geo.contains("letterpaper") {
        (p.width, p.height) = (21.59, 27.94);
    }
    for o in geo.split(',') {
        let Some((k, v)) = o.split_once('=') else {
            continue;
        };
        let Some(v) = tex::centimetres(v).filter(|v| (0.0..8.0).contains(v)) else {
            continue;
        };
        match k.trim() {
            "margin" => (p.top, p.bottom, p.left, p.right) = (v, v, v, v),
            "vmargin" => (p.top, p.bottom) = (v, v),
            "hmargin" => (p.left, p.right) = (v, v),
            "top" | "tmargin" => p.top = v,
            "bottom" | "bmargin" => p.bottom = v,
            "left" | "lmargin" | "inner" => p.left = v,
            "right" | "rmargin" | "outer" => p.right = v,
            _ => {}
        }
    }
    p
}

pub fn chapters(class: &str) -> bool {
    ["report", "book", "scrreprt", "scrbook", "memoir"].contains(&class)
}

pub fn class_name(preamble: &str) -> String {
    class(preamble).0
}

fn twips(cm: f64) -> i64 {
    (cm * 1440.0 / 2.54).round() as i64
}

fn style(kind: &str, id: &str, name: &str, based: &str, ppr: &str, rpr: &str) -> String {
    let based = if based.is_empty() {
        String::new()
    } else {
        format!("<w:basedOn w:val=\"{based}\"/>")
    };
    let default = if id == "Normal" {
        " w:default=\"1\""
    } else {
        ""
    };
    format!(
        "<w:style w:type=\"{kind}\"{default} w:styleId=\"{id}\"><w:name w:val=\"{name}\"/>{based}<w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>"
    )
}

fn styles(xml: &str, p: &Page) -> String {
    let half = |s: f64| (s * 2.0).round() as i64;
    let font = format!(
        "<w:rFonts w:ascii=\"{0}\" w:hAnsi=\"{0}\" w:eastAsia=\"{0}\" w:cs=\"{0}\"/>",
        p.font
    );
    let sized = |s: f64| format!("<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(s));
    let gap = (p.spacing * 20.0).round() as i64;
    let line = (240.0 * p.stretch).round() as i64;
    let body = format!(
        "<w:spacing w:before=\"0\" w:after=\"{gap}\" w:line=\"{line}\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"{}\"/><w:jc w:val=\"both\"/>",
        twips(p.indent)
    );
    let flat = "<w:spacing w:before=\"0\" w:after=\"40\"/><w:ind w:firstLine=\"0\"/>";
    let centre = "<w:spacing w:before=\"60\" w:after=\"60\"/><w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/>";
    let black = "<w:color w:val=\"000000\"/>";
    let mut list = vec![
        ("Normal", style("paragraph", "Normal", "Normal", "", "", &format!("{font}{}", sized(p.size)))),
        ("BodyText", style("paragraph", "BodyText", "Body Text", "Normal", &body, "")),
        ("FirstParagraph", style("paragraph", "FirstParagraph", "First Paragraph", "BodyText", "", "")),
        ("Compact", style("paragraph", "Compact", "Compact", "Normal", flat, "")),
        ("Title", style("paragraph", "Title", "Title", "Normal", centre, &format!("<w:b/>{black}{}", sized(p.size + 5.0)))),
        ("Author", style("paragraph", "Author", "Author", "Normal", centre, "")),
        ("Date", style("paragraph", "Date", "Date", "Normal", centre, "")),
        ("TableCaption", style("paragraph", "TableCaption", "Table Caption", "Normal", &format!("<w:keepNext/>{centre}"), black)),
        ("ImageCaption", style("paragraph", "ImageCaption", "Image Caption", "Normal", centre, black)),
        ("CaptionedFigure", style("paragraph", "CaptionedFigure", "Captioned Figure", "Normal", &format!("<w:keepNext/>{centre}"), "")),
        ("Hyperlink", "<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/></w:style>".into()),
        ("Table", "<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"Table\"><w:name w:val=\"Table\"/><w:tblPr><w:jc w:val=\"center\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/><w:left w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/><w:right w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"000000\"/></w:tblBorders><w:tblCellMar><w:top w:w=\"40\" w:type=\"dxa\"/><w:left w:w=\"90\" w:type=\"dxa\"/><w:bottom w:w=\"40\" w:type=\"dxa\"/><w:right w:w=\"90\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblStylePr w:type=\"firstRow\"><w:rPr><w:b/></w:rPr></w:tblStylePr></w:style>".into()),
        ("OllmPlain", "<w:style w:type=\"table\" w:customStyle=\"1\" w:styleId=\"OllmPlain\"><w:name w:val=\"Ollm Plain\"/><w:tblPr><w:jc w:val=\"center\"/><w:tblCellMar><w:left w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"0\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>".into()),
        ("OllmCenter", style("paragraph", "OllmCenter", "Ollm Center", "Normal", centre, "")),
        ("OllmFlat", style("paragraph", "OllmFlat", "Ollm Flat", "Normal", "<w:spacing w:before=\"60\" w:after=\"60\"/>", "")),
        ("OllmSmall", style("paragraph", "OllmSmall", "Ollm Small", "Normal", "<w:spacing w:before=\"0\" w:after=\"20\"/>", &sized(p.size - 1.0))),
        ("OllmSmallCenter", style("paragraph", "OllmSmallCenter", "Ollm Small Center", "OllmSmall", "<w:jc w:val=\"center\"/>", "")),
        ("OllmContentsTitle", style("paragraph", "OllmContentsTitle", "Ollm Contents Title", "Normal", centre, &format!("<w:b/>{}", sized(p.size + 1.0)))),
        ("OllmContents", style("paragraph", "OllmContents", "Ollm Contents", "Normal", &format!("<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{}\"/></w:tabs><w:spacing w:before=\"0\" w:after=\"40\"/>", twips(p.width - p.left - p.right)), "")),
    ];
    let ids = ["Heading1", "Heading2", "Heading3", "Heading4", "Heading5"];
    for (i, id) in ids.into_iter().enumerate() {
        let top = i == 0 && p.chapters;
        let ppr = format!(
            "<w:keepNext/><w:keepLines/>{}<w:spacing w:before=\"{}\" w:after=\"{}\"/><w:ind w:firstLine=\"0\"/>{}<w:outlineLvl w:val=\"{i}\"/>",
            if top { "<w:pageBreakBefore/>" } else { "" },
            if top { 0 } else { 240 },
            if top { 360 } else { 120 },
            if top { "<w:jc w:val=\"center\"/>" } else { "" },
        );
        let extra = [1.0, 0.0, 0.0, 0.0, 0.0][i] + if p.chapters { 0.0 } else { 1.0 };
        let slant = if i > 2 { "<w:i/>" } else { "" };
        list.push((
            id,
            style(
                "paragraph",
                id,
                &format!("heading {}", i + 1),
                "Normal",
                &ppr,
                &format!("{font}<w:b/>{slant}{black}{}", sized(p.size + extra)),
            ),
        ));
    }
    let mut out = xml.to_string();
    for (id, new) in list {
        let old = out.find(&format!("w:styleId=\"{id}\"")).and_then(|i| {
            let start = out[..i].rfind("<w:style ")?;
            let end = i + out[i..].find("</w:style>")? + "</w:style>".len();
            Some((start, end))
        });
        match old {
            Some((a, b)) => out.replace_range(a..b, &new),
            None => {
                if let Some(i) = out.rfind("</w:styles>") {
                    out.insert_str(i, &new);
                }
            }
        }
    }
    out
}

const FOOTER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:ftr>";

pub fn reference(default: &[u8], p: &Page, dest: &Path) -> AppResult<()> {
    let bad = |e: &dyn std::fmt::Display| AppError::msg(e.to_string());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(default)).map_err(|e| bad(&e))?;
    let mut out = zip::ZipWriter::new(std::fs::File::create(dest)?);
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| bad(&e))?;
        let name = e.name().map_err(|e| bad(&e))?.to_string();
        let mut data = vec![];
        e.read_to_end(&mut data)?;
        let text = || String::from_utf8_lossy(&data).into_owned();
        let data = match name.as_str() {
            "word/styles.xml" => styles(&text(), p).into_bytes(),
            "word/document.xml" => {
                let t = text();
                let section = format!(
                    "<w:sectPr><w:footerReference xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" w:type=\"default\" r:id=\"rIdOllmFooter\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/><w:titlePg/></w:sectPr>",
                    twips(p.width), twips(p.height), twips(p.top), twips(p.right), twips(p.bottom), twips(p.left)
                );
                match (t.rfind("<w:sectPr"), t.rfind("</w:sectPr>")) {
                    (Some(a), Some(b)) => format!("{}{section}{}", &t[..a], &t[b + "</w:sectPr>".len()..]),
                    _ => t.replace("</w:body>", &format!("{section}</w:body>")),
                }
                .into_bytes()
            }
            "word/_rels/document.xml.rels" => text()
                .replace("</Relationships>", "<Relationship Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Id=\"rIdOllmFooter\" Target=\"footer1.xml\"/></Relationships>")
                .into_bytes(),
            "[Content_Types].xml" => text()
                .replace("</Types>", "<Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/></Types>")
                .into_bytes(),
            _ => data,
        };
        out.start_file(name, opts).map_err(|e| bad(&e))?;
        out.write_all(&data)?;
    }
    out.start_file("word/footer1.xml", opts)
        .map_err(|e| bad(&e))?;
    out.write_all(FOOTER.as_bytes())?;
    out.finish().map_err(|e| bad(&e))?;
    Ok(())
}
