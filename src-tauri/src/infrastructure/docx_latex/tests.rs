use super::*;
use std::io::Write;

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("officellm-docx-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

const NS: &str = r#"xmlns:w="w" xmlns:m="m" xmlns:r="r" xmlns:a="a" xmlns:wp="wp""#;

fn docx(dir: &Path, body: &str, extra: &[(&str, &[u8])]) -> std::path::PathBuf {
    let path = dir.join("in.docx");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("word/document.xml", o).unwrap();
    z.write_all(
        format!("<?xml version=\"1.0\"?><w:document {NS}><w:body>{body}</w:body></w:document>")
            .as_bytes(),
    )
    .unwrap();
    for (name, data) in extra {
        z.start_file(*name, o).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
    path
}

fn p(style: &str, runs: &str) -> String {
    let ppr = if style.is_empty() {
        String::new()
    } else {
        format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")
    };
    format!("<w:p>{ppr}{runs}</w:p>")
}

fn r(t: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r>")
}

const STYLES: &str = r#"<w:styles xmlns:w="w"><w:style w:styleId="Heading1"><w:name w:val="heading 1"/></w:style><w:style w:styleId="Heading2"><w:name w:val="heading 2"/></w:style><w:style w:styleId="Caption"><w:name w:val="caption"/></w:style></w:styles>"#;

#[test]
fn headings_paragraphs_and_formatting() {
    let d = tmp("basic");
    let body = [
        p("Heading1", &r("CHƯƠNG 1. Tổng quan")),
        p("Heading2", &r("1.1 Đặt vấn đề")),
        p("", &format!("{}<w:r><w:rPr><w:b/></w:rPr><w:t>đậm</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t> nghiêng</w:t></w:r>{}", r("Chi phí 50% & "), r(" x_1"))),
    ]
    .concat();
    let f = docx(&d, &body, &[("word/styles.xml", STYLES.as_bytes())]);
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    assert!(c.tex.contains("\\chapter{Tổng quan}"), "{}", c.tex);
    assert!(c.tex.contains("\\section{Đặt vấn đề}"));
    assert!(
        c.tex
            .contains("Chi phí 50\\% \\& \\textbf{đậm}\\textit{ nghiêng} x\\_1"),
        "{}",
        c.tex
    );
    assert_eq!(c.headings, 2);
}

#[test]
fn lists_follow_numbering_formats() {
    let d = tmp("lists");
    let num = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="5"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#;
    let item = |lvl: u8, t: &str| {
        format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"5\"/></w:numPr></w:pPr>{}</w:p>", r(t))
    };
    let body = [
        item(0, "Một"),
        item(1, "Con"),
        item(0, "Hai"),
        p("", &r("Sau")),
    ]
    .concat();
    let f = docx(&d, &body, &[("word/numbering.xml", num.as_bytes())]);
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    let want = "\\begin{enumerate}\n  \\item Một\n\\begin{itemize}\n  \\item Con\n\\end{itemize}\n  \\item Hai\n\\end{enumerate}\n\nSau";
    assert!(c.tex.contains(want), "{}", c.tex);
}

#[test]
fn tables_get_captions_and_spans() {
    let d = tmp("table");
    let tc =
        |t: &str, extra: &str| format!("<w:tc><w:tcPr>{extra}</w:tcPr>{}</w:tc>", p("", &r(t)));
    let tbl = format!(
        "<w:tbl><w:tr>{}</w:tr><w:tr>{}{}</w:tr></w:tbl>",
        tc("Gộp", "<w:gridSpan w:val=\"2\"/>"),
        tc("a", ""),
        tc("b", "")
    );
    let body = [p("Caption", &r("Bảng 2.1: Kết quả đo")), tbl].concat();
    let f = docx(&d, &body, &[("word/styles.xml", STYLES.as_bytes())]);
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    assert!(c.tex.contains("\\caption{Kết quả đo}"), "{}", c.tex);
    assert!(
        c.tex
            .contains("\\multicolumn{2}{|p{0.94\\linewidth}|}{Gộp}"),
        "{}",
        c.tex
    );
    assert!(c.tex.contains("a & b \\\\ \\hline"));
    assert_eq!(c.tables, 1);
}

#[test]
fn images_are_extracted_with_caption_below() {
    let d = tmp("img");
    let rels = r#"<Relationships><Relationship Id="rId7" Target="media/image1.png"/><Relationship Id="rId8" Target="media/image2.emf"/></Relationships>"#;
    let draw = |id: &str| {
        format!("<w:r><w:drawing><wp:inline><wp:extent cx=\"2880000\" cy=\"100\"/><a:graphic><a:blip r:embed=\"{id}\"/></a:graphic></wp:inline></w:drawing></w:r>")
    };
    let body = [
        p("", &draw("rId7")),
        p("", &r("Hình 1.2. Kiến trúc hệ thống")),
        p("", &draw("rId8")),
    ]
    .concat();
    let f = docx(
        &d,
        &body,
        &[
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/image1.png", b"png"),
            ("word/media/image2.emf", b"emf"),
        ],
    );
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    assert!(d.join("hinh/word/image1.png").exists());
    assert!(c.tex.contains("\\includegraphics[width=0.5\\linewidth]{hinh/word/image1.png}\n  \\caption{Kiến trúc hệ thống}"), "{}", c.tex);
    assert!(
        c.tex
            .contains("% docx: cần kiểm tra: ảnh hinh/word/image2.emf"),
        "{}",
        c.tex
    );
    assert_eq!(c.images.len(), 2);
}

#[test]
fn equations_become_latex() {
    let d = tmp("math");
    let mr = |t: &str| format!("<m:r><m:t>{t}</m:t></m:r>");
    let frac = format!(
        "<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>",
        mr("a"),
        mr("b")
    );
    let sup = format!(
        "<m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup>",
        mr("x"),
        mr("2")
    );
    let nary = format!(
        "<m:nary><m:naryPr><m:chr m:val=\"∑\"/></m:naryPr><m:sub>{}</m:sub><m:sup>{}</m:sup><m:e>{}</m:e></m:nary>",
        mr("i=1"),
        mr("n"),
        mr("α")
    );
    let sqrt = format!(
        "<m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/><m:e>{}</m:e></m:rad>",
        mr("y")
    );
    let body = [
        p(
            "",
            &format!("{}<m:oMath>{frac}{}{sup}</m:oMath>", r("Ta có "), mr("+")),
        ),
        format!(
            "<w:p><m:oMathPara><m:oMath>{nary}{}{sqrt}</m:oMath></m:oMathPara></w:p>",
            mr("≤")
        ),
    ]
    .concat();
    let f = docx(&d, &body, &[]);
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    assert!(c.tex.contains("Ta có $\\frac{a}{b}+{x}^{2}$"), "{}", c.tex);
    assert!(
        c.tex
            .contains("\\[\n\\sum_{i=1}^{n} \\alpha \\le \\sqrt{y}\n\\]"),
        "{}",
        c.tex
    );
    assert_eq!(c.equations, 2);
}

#[test]
fn footnotes_links_and_page_breaks() {
    let d = tmp("misc");
    let rels = r#"<Relationships><Relationship Id="rId9" Target="https://ptit.edu.vn/a#b" TargetMode="External"/></Relationships>"#;
    let notes = r#"<w:footnotes xmlns:w="w"><w:footnote w:id="2"><w:p><w:r><w:t>Nguồn: báo cáo</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let body = [
        p("", &format!("{}<w:r><w:footnoteReference w:id=\"2\"/></w:r><w:hyperlink r:id=\"rId9\">{}</w:hyperlink>", r("Số liệu"), r("trang"))),
        "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>".to_string(),
    ]
    .concat();
    let f = docx(
        &d,
        &body,
        &[
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/footnotes.xml", notes.as_bytes()),
        ],
    );
    let c = convert(&f, &d, "hinh/word", "chapter").unwrap();
    assert!(
        c.tex
            .contains("Số liệu\\footnote{Nguồn: báo cáo}\\href{https://ptit.edu.vn/a\\#b}{trang}"),
        "{}",
        c.tex
    );
    assert!(c.tex.contains("\\clearpage"));
}

#[test]
fn top_level_follows_smallest_heading() {
    let d = tmp("top");
    let body = [p("Heading2", &r("Mở đầu")), p("Heading3", &r("Bối cảnh"))].concat();
    let styles = r#"<w:styles xmlns:w="w"><w:style w:styleId="Heading2"><w:name w:val="heading 2"/></w:style><w:style w:styleId="Heading3"><w:name w:val="heading 3"/></w:style></w:styles>"#;
    let f = docx(&d, &body, &[("word/styles.xml", styles.as_bytes())]);
    let c = convert(&f, &d, "hinh/word", "section").unwrap();
    assert!(
        c.tex
            .contains("\\section{Mở đầu}\n\n\\subsection{Bối cảnh}"),
        "{}",
        c.tex
    );
}
