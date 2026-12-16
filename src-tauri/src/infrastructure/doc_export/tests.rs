use std::fs;

use super::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("officellm-doc-export-{name}-{}", new_id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn put(d: &Path, rel: &str, text: &str) {
    let p = d.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn flatten_expands_inputs_and_leaves_verbatim_alone() {
    let d = dir("flatten");
    put(&d, "main.tex", "A % \\input{gone}\n\\input{parts/b}\n\\begin{verbatim}\n\\input{x} % raw\n\\end{verbatim}\\verb|%\\input{y}| 50\\%\n");
    put(&d, "parts/b.tex", "Nội dung \\input{parts/c.tex}");
    put(&d, "parts/c.tex", "c");
    let (mut kept, mut missing) = (Verbatim::default(), vec![]);
    let flat = tex::flatten(&d, "main.tex", &mut kept, &mut missing).unwrap();
    assert!(missing.is_empty());
    assert!(flat.contains("Nội dung c"));
    assert!(!flat.contains("gone"));
    let full = kept.restore(&flat);
    assert!(full.contains("\\begin{verbatim}\n\\input{x} % raw\n\\end{verbatim}"));
    assert!(full.contains("\\verb|%\\input{y}| 50\\%"));
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn inputs_cannot_leave_the_project() {
    assert!(tex::inside(Path::new("/p"), "../secret").is_none());
    assert!(tex::inside(Path::new("/p"), "/etc/passwd").is_none());
    assert!(tex::inside(Path::new("/p"), "a/b").is_some());
}

#[test]
fn numbers_come_from_the_aux_file() {
    let n = numbers::parse(
        "\\@writefile{toc}{\\contentsline {chapter}{\\numberline {2}THIẾT KẾ}{17}{chapter.2}\\protected@file@percent }\n\
         \\@writefile{lof}{\\contentsline {figure}{\\numberline {1.1}{\\ignorespaces Các bước \\texttt  {x}\\relax }}{6}{figure.caption.19}\\protected@file@percent }\n\
         \\newlabel{fig:a}{{1.1}{6}{Các bước}{figure.caption.19}{}}\n\\bibcite{mantri}{1}\n\\bibcite{lee}{{2}{2020}{Lee}{}}\n",
    );
    assert_eq!(
        (
            n.toc[0].number.as_str(),
            n.toc[0].title.as_str(),
            n.toc[0].page.as_str()
        ),
        ("2", "THIẾT KẾ", "17")
    );
    assert_eq!(n.lof[0].number, "1.1");
    assert_eq!(
        (
            n.labels["fig:a"].number.as_str(),
            n.labels["fig:a"].kind.as_str()
        ),
        ("1.1", "figure")
    );
    assert_eq!(n.cites["mantri"], ["1"]);
    assert_eq!(n.cites["lee"][1], "2020");
}

#[test]
fn administrative_documents_keep_their_header_and_signature() {
    let mut pre = "\\documentclass{nd30}\n\\coquanchuquan{BỘ A}\\coquan{CỤC B}\\so{12/CV}\\diadanh{Hà Nội}\\ngay{ngày 02 tháng 3 năm 2026}\\trichyeu{họp}\n".to_string();
    assert!(nd30::used(&pre));
    let out = nd30::rewrite(&mut pre, "\\daumuc\n\\kinhgui{Cục C}\n\\dieu{Một}\\dieu{Hai}\n\\ketthuc{\\item Như trên; \\item Lưu: VT.}{CỤC TRƯỞNG}{Nguyễn A}");
    for want in [
        "BỘ A",
        "\\textbf{CỤC B}",
        "Số: 12/CV",
        "Hà Nội, ngày 02 tháng 3 năm 2026",
        "V/v họp",
        "Kính gửi: Cục C",
        "Điều 2. Hai",
        "- Như trên;",
        "\\textbf{Nguyễn A}",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
}

#[test]
fn custom_column_types_are_expanded() {
    let list = tex::columns(
        "\\newcolumntype{L}[1]{>{\\raggedright}p{#1}}\\newcolumntype{C}{>{\\centering}X}",
    );
    let out = tex::expand_columns("\\begin{longtable}{|c|L{5cm}|}a\\end{longtable}\\begin{tabularx}{\\textwidth}{lC}b\\end{tabularx}", &list);
    assert!(out.contains("\\begin{longtable}{|c|p{5cm}|}"), "{out}");
    assert!(out.contains("\\begin{tabularx}{\\textwidth}{lc}"), "{out}");
}

#[test]
fn own_counters_are_counted() {
    let body = "\\newcounter{n}\\newcommand*{\\STT}{\\stepcounter{n}\\then}\\STT & a\\\\ \\STT & b \\setcounter{n}{7}\\arabic{n} \\stepcounter{page}";
    let out = tex::count("", body);
    assert!(
        out.ends_with("1 & a\\\\ 2 & b 7 \\stepcounter{page}"),
        "{out}"
    );
}

#[test]
fn long_tables_keep_one_head() {
    let out = tex::single_table_head("\\begin{longtable}{cc}\\hline A & B\\\\ \\endfirsthead C & D\\\\ \\endhead E\\endfoot 1 & 2\\\\\\end{longtable}");
    assert_eq!(
        out,
        "\\begin{longtable}{cc}\\hline A & B\\\\ \\endhead 1 & 2\\\\\\end{longtable}"
    );
    let plain = "\\begin{longtable}{cc}1 & 2\\end{longtable}";
    assert_eq!(tex::single_table_head(plain), plain);
}

#[test]
fn equation_numbers_end_their_row() {
    let n = numbers::parse(
        "\\newlabel{a}{{1}{2}{}{equation.1}{}}\n\\newlabel{b}{{2}{2}{}{equation.2}{}}",
    );
    let out = equations(
        "\\begin{align}\\label{a} x &= 1 \\\\ y &= 2 \\label{b}\n\\end{align}",
        &n,
    );
    assert_eq!(
        out,
        "\\begin{align} x &= 1 \\qquad (1)\\\\ y &= 2 \\qquad (2)\\end{align}"
    );
}

#[test]
fn page_setup_follows_the_preamble() {
    let p = word::page("\\documentclass[fontsize=13pt]{scrreprt}\\usepackage[a4paper,top=2cm,left=30mm]{geometry}\\setmainfont{Arial}", "", true);
    assert_eq!(
        (p.size, p.top, p.left, p.right, p.font.as_str(), p.chapters),
        (13.0, 2.0, 3.0, 2.5, "Arial", true)
    );
}

#[test]
fn source_zip_holds_sources_only() {
    let d = dir("zip");
    for f in [
        "main.tex",
        "img/a.png",
        "build/main.pdf",
        "officellm.json",
        "AGENTS.md",
        ".claude/x.tex",
        "sources/ref.pdf",
        "sources/used.png",
        "code/a.py",
    ] {
        put(&d, f, "x");
    }
    put(
        &d,
        "main.tex",
        "\\includegraphics{sources/used}\\lstinputlisting[language=Python]{code/a.py}",
    );
    let dest = d.join("out.zip");
    source_zip(&d, "main.tex", "Báo cáo: 1", &dest).unwrap();
    let mut z = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
    let mut names: Vec<String> = (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "Báo cáo- 1/code/a.py",
            "Báo cáo- 1/img/a.png",
            "Báo cáo- 1/main.tex",
            "Báo cáo- 1/sources/used.png"
        ]
    );
    fs::remove_dir_all(&d).unwrap();
}
