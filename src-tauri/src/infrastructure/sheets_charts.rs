use std::collections::HashMap;
use std::io::{Cursor, Read};

use zip::ZipArchive;

use super::sheets::{column_index, column_name, ChartDef};

const MAX_ROWS: usize = 1_048_576;
const MAX_COLS: usize = 16_384;
const MAX_XML_BYTES: u64 = 32 * 1024 * 1024;

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

#[derive(Default)]
struct Element<'a> {
    tag: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    children: Vec<Self>,
    text: String,
}

impl<'a> Element<'a> {
    fn name(&self) -> &str {
        local(self.tag)
    }

    fn attr(&self, name: &str) -> Option<String> {
        decode(self.attrs.iter().find(|(key, _)| *key == name)?.1)
    }

    fn rel_id(&self) -> Option<String> {
        let (_, value) = self.attrs.iter().find(|(key, _)| {
            key.split_once(':')
                .is_some_and(|(prefix, name)| prefix != "xmlns" && name == "id")
        })?;
        decode(value)
    }

    fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|node| node.name() == name)
    }

    fn children<'b>(&'b self, name: &'b str) -> impl Iterator<Item = &'b Self> + 'b {
        self.children.iter().filter(move |node| node.name() == name)
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn decode(mut text: &str) -> Option<String> {
    let mut result = String::new();
    while let Some((head, tail)) = text.split_once('&') {
        result.push_str(head);
        let (entity, rest) = tail.split_once(';')?;
        result.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = if let Some(hex) = number.strip_prefix('x') {
                    u32::from_str_radix(hex, 16).ok()?
                } else {
                    number.parse().ok()?
                };
                char::from_u32(code)?
            }
        });
        text = rest;
    }
    result.push_str(text);
    Some(result)
}

fn start_tag(mut body: &str) -> Option<(Element<'_>, bool, &str)> {
    let end = body.find(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '/' | '>'))?;
    let mut node = Element {
        tag: body.get(..end).filter(|name| !name.is_empty())?,
        ..Element::default()
    };
    body = &body[end..];
    loop {
        body = body.trim_start();
        if let Some(rest) = body.strip_prefix("/>") {
            return Some((node, true, rest));
        }
        if let Some(rest) = body.strip_prefix('>') {
            return Some((node, false, rest));
        }
        let (key, value) = body.split_once('=')?;
        let key = key.trim_end();
        if key.is_empty() || key.contains(|ch: char| ch.is_whitespace() || "<>/'\"".contains(ch)) {
            return None;
        }
        let value = value.trim_start();
        let quote = value.chars().next().filter(|ch| matches!(ch, '\'' | '"'))?;
        let (value, rest) = value[1..].split_once(quote)?;
        node.attrs.push((key, value));
        body = rest;
    }
}

fn parse_xml(mut xml: &str, depth: usize) -> Option<Element<'_>> {
    xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let mut stack = vec![Element::default()];
    while let Some((text, tag)) = xml.split_once('<') {
        if stack.len() <= depth + 1 && !text.is_empty() {
            stack.last_mut()?.text.push_str(&decode(text)?);
        }
        if let Some(comment) = tag.strip_prefix("!--") {
            xml = comment.split_once("-->")?.1;
        } else if let Some(instruction) = tag.strip_prefix('?') {
            xml = instruction.split_once("?>")?.1;
        } else if let Some(cdata) = tag.strip_prefix("![CDATA[") {
            let (text, rest) = cdata.split_once("]]>")?;
            if stack.len() <= depth + 1 {
                stack.last_mut()?.text.push_str(text);
            }
            xml = rest;
        } else if let Some(end) = tag.strip_prefix('/') {
            let (name, rest) = end.split_once('>')?;
            let node = stack.pop()?;
            if node.tag != name.trim_end() {
                return None;
            }
            if stack.len() <= depth {
                stack.last_mut()?.children.push(node);
            }
            xml = rest;
        } else if tag.starts_with('!') || stack.len() > 64 {
            return None;
        } else {
            let (node, empty, rest) = start_tag(tag)?;
            if !empty {
                stack.push(node);
            } else if stack.len() <= depth {
                stack.last_mut()?.children.push(node);
            }
            xml = rest;
        }
    }
    let root = stack.pop()?;
    if !stack.is_empty() || !xml.trim().is_empty() || !root.text.trim().is_empty() {
        return None;
    }
    let [root] = root.children.try_into().ok()?;
    Some(root)
}

fn read_part(zip: &mut Archive<'_>, path: &str) -> Option<String> {
    let file = zip.by_name(path).ok()?;
    if file.size() > MAX_XML_BYTES {
        return None;
    }
    let mut xml = String::new();
    let size = file.take(MAX_XML_BYTES + 1).read_to_string(&mut xml).ok()?;
    (size as u64 <= MAX_XML_BYTES).then_some(xml)
}

fn target_path(part: &str, target: &str) -> Option<String> {
    if target.is_empty() || target.contains([':', '\\', '#', '?']) {
        return None;
    }
    let (mut segments, target) = if let Some(path) = target.strip_prefix('/') {
        (Vec::new(), path)
    } else {
        let base = part.rsplit_once('/').map(|(base, _)| base);
        (
            base.into_iter().flat_map(|base| base.split('/')).collect(),
            target,
        )
    };
    for segment in target.split('/') {
        match segment {
            "" => return None,
            "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    (!segments.is_empty()).then(|| segments.join("/"))
}

struct Relationship {
    kind: Option<String>,
    path: String,
}

fn relationships(zip: &mut Archive<'_>, part: &str) -> Option<HashMap<String, Relationship>> {
    let path = match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    };
    let xml = read_part(zip, &path)?;
    let root = parse_xml(&xml, 2)?;
    if root.name() != "Relationships" {
        return None;
    }
    Some(
        root.children("Relationship")
            .filter_map(|node| {
                if node
                    .attr("TargetMode")
                    .is_some_and(|mode| mode != "Internal")
                {
                    return None;
                }
                Some((
                    node.attr("Id")?,
                    Relationship {
                        kind: node.attr("Type"),
                        path: target_path(part, &node.attr("Target")?)?,
                    },
                ))
            })
            .collect(),
    )
}

fn related<'a>(
    rels: &'a HashMap<String, Relationship>,
    node: &Element<'_>,
    kind: &str,
) -> Option<&'a str> {
    let rel = rels.get(&node.rel_id()?)?;
    rel.kind
        .as_deref()
        .is_none_or(|value| value.rsplit('/').next() == Some(kind))
        .then_some(&rel.path)
}

type Cell = (usize, usize);

fn cell(text: &str) -> Option<Cell> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let split = text.find(|ch: char| !ch.is_ascii_alphabetic())?;
    let (col, row) = text.split_at(split);
    let row = row.strip_prefix('$').unwrap_or(row);
    if !row.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let row = row.parse::<usize>().ok()?.checked_sub(1)?;
    (row < MAX_ROWS).then_some((row, column_index(col)?))
}

fn reference(node: &Element<'_>, sheet: &str) -> Option<(Cell, Cell)> {
    let [source] = node.children.as_slice() else {
        return None;
    };
    if !matches!(source.name(), "strRef" | "numRef") {
        return None;
    }
    let formula = source.child("f")?.text.trim();
    let formula = formula.strip_prefix('=').unwrap_or(formula);
    let (name, range) = formula.rsplit_once('!')?;
    let name = if let Some(quoted) = name.strip_prefix('\'') {
        let quoted = quoted.strip_suffix('\'')?;
        let name = quoted.replace("''", "'");
        if name.replace('\'', "''") != quoted {
            return None;
        }
        name
    } else {
        name.to_owned()
    };
    if name.contains(['[', ']', ':']) || !name.eq_ignore_ascii_case(sheet) {
        return None;
    }
    let (start, end) = range.split_once(':').unwrap_or((range, range));
    Some((cell(start)?, cell(end)?))
}

fn chart_range(plot: &Element<'_>, sheet: &str) -> Option<String> {
    let mut categories = None;
    let mut columns = Vec::new();
    for series in plot.children("ser") {
        let (cat_start, cat_end) = reference(series.child("cat")?, sheet)?;
        let ((first, col), (last, end_col)) = (cat_start, cat_end);
        let header = first.checked_sub(1)?;
        if col != end_col
            || last < first
            || categories.is_some_and(|range| range != (cat_start, cat_end))
        {
            return None;
        }
        categories = Some((cat_start, cat_end));
        let ((val_first, val_col), (val_last, val_end_col)) =
            reference(series.child("val")?, sheet)?;
        let (tx_start, tx_end) = reference(series.child("tx")?, sheet)?;
        if (val_first, val_last) != (first, last)
            || val_col != val_end_col
            || tx_start != (header, val_col)
            || tx_end != tx_start
        {
            return None;
        }
        columns.push(val_col);
    }
    let ((first, col), (last, _)) = categories?;
    columns.sort_unstable();
    if columns.iter().copied().ne(col + 1..col + 1 + columns.len()) {
        return None;
    }
    Some(format!(
        "{}{}:{}{}",
        column_name(col),
        first,
        column_name(*columns.last()?),
        last + 1
    ))
}

fn title(chart: &Element<'_>) -> String {
    let Some(rich) = chart
        .child("title")
        .and_then(|node| node.child("tx"))
        .and_then(|node| node.child("rich"))
    else {
        return String::new();
    };
    rich.children("p")
        .map(|paragraph| {
            paragraph
                .children("r")
                .filter_map(|run| run.child("t"))
                .map(|text| text.text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_chart(xml: &str, sheet: &str, anchor: &Element<'_>) -> Option<ChartDef> {
    let root = parse_xml(xml, 8)?;
    if root.name() != "chartSpace" {
        return None;
    }
    let chart = root.child("chart")?;
    let mut plots = chart
        .child("plotArea")?
        .children
        .iter()
        .filter(|node| node.name().ends_with("Chart"));
    let plot = plots.next()?;
    if plots.next().is_some() {
        return None;
    }
    let kind = match plot.name() {
        "barChart" => "bar",
        "lineChart" => "line",
        "pieChart" => "pie",
        _ => return None,
    };
    let position = anchor.child("from").and_then(|node| {
        let col = node.child("col")?.text.trim().parse::<usize>().ok()?;
        let row = node.child("row")?.text.trim().parse::<usize>().ok()?;
        (col < MAX_COLS && row < MAX_ROWS).then(|| format!("{}{}", column_name(col), row + 1))
    });
    let pixels = |axis| {
        let emu = anchor.child("ext")?.attr(axis)?.parse::<i64>().ok()?;
        (emu >= 9525).then_some(emu / 9525)
    };
    Some(ChartDef {
        kind: kind.to_owned(),
        title: title(chart),
        range: chart_range(plot, sheet)?,
        anchor: position,
        width: pixels("cx"),
        height: pixels("cy"),
    })
}

fn drawing_charts(zip: &mut Archive<'_>, path: &str, sheet: &str) -> Option<Vec<ChartDef>> {
    let xml = read_part(zip, path)?;
    let drawing = parse_xml(&xml, 6)?;
    if drawing.name() != "wsDr" {
        return None;
    }
    let rels = relationships(zip, path)?;
    Some(
        drawing
            .children
            .iter()
            .filter_map(|anchor| {
                if !matches!(anchor.name(), "oneCellAnchor" | "twoCellAnchor") {
                    return None;
                }
                let chart = anchor
                    .child("graphicFrame")?
                    .child("graphic")?
                    .child("graphicData")?
                    .child("chart")?;
                let path = related(&rels, chart, "chart")?;
                parse_chart(&read_part(zip, path)?, sheet, anchor)
            })
            .collect(),
    )
}

fn sheet_charts(zip: &mut Archive<'_>, path: &str, sheet: &str) -> Option<Vec<ChartDef>> {
    let xml = read_part(zip, path)?;
    let worksheet = parse_xml(&xml, 2)?;
    if worksheet.name() != "worksheet" {
        return None;
    }
    let rels = relationships(zip, path)?;
    Some(
        worksheet
            .children("drawing")
            .filter_map(|drawing| drawing_charts(zip, related(&rels, drawing, "drawing")?, sheet))
            .flatten()
            .collect(),
    )
}

pub fn charts(bytes: &[u8]) -> Vec<Vec<ChartDef>> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    let path = "xl/workbook.xml";
    let Some(xml) = read_part(&mut zip, path) else {
        return Vec::new();
    };
    let Some(workbook) = parse_xml(&xml, 3).filter(|node| node.name() == "workbook") else {
        return Vec::new();
    };
    let Some(sheets) = workbook.child("sheets") else {
        return Vec::new();
    };
    let rels = relationships(&mut zip, path).unwrap_or_default();
    sheets
        .children("sheet")
        .map(|sheet| {
            sheet
                .attr("name")
                .and_then(|name| sheet_charts(&mut zip, related(&rels, sheet, "worksheet")?, &name))
                .unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn xlsx(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in parts {
            zip.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn series(reference_sheet: &str, category: &str, header: &str, values: &str) -> String {
        format!(
            "<c:ser><c:tx><c:strRef><c:f>{reference_sheet}!{header}</c:f></c:strRef></c:tx>\
             <c:cat><c:strRef><c:f>{reference_sheet}!{category}</c:f></c:strRef></c:cat>\
             <c:val><c:numRef><c:f>{reference_sheet}!{values}</c:f></c:numRef></c:val></c:ser>"
        )
    }

    fn chart_xml(kind: &str, title: &str, series: &str) -> String {
        format!(
            "<c:chartSpace xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'\
             xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'><c:chart>{title}\
             <c:plotArea><c:{kind}>{series}</c:{kind}></c:plotArea></c:chart></c:chartSpace>"
        )
    }

    fn workbook(first: &str, second: &str, anchor: &str) -> Vec<u8> {
        let drawing = format!(
            r#"<d:wsDr xmlns:d="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
                 xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
                 xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
                 xmlns:rel="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
                 <d:{anchor}><d:from><d:col>4</d:col><d:row>1</d:row></d:from>
                   <d:ext cx="4572000" cy="2857500"/>
                   <d:graphicFrame><a:graphic><a:graphicData><c:chart rel:id="first"/></a:graphicData></a:graphic></d:graphicFrame>
                 </d:{anchor}>
                 <d:twoCellAnchor><d:graphicFrame><a:graphic><a:graphicData><c:chart rel:id="second"/></a:graphicData></a:graphic></d:graphicFrame></d:twoCellAnchor>
               </d:wsDr>"#
        );
        xlsx(&[
            (
                "xl/workbook.xml",
                r#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet r:id="missing" name="Missing"/><sheet r:id="main" name="Pat &amp; O&apos;Brien!"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="main" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="/xl/worksheets/data.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/data.xml",
                r#"<worksheet xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetData><row><c><drawing r:id="ignored"/></c></row></sheetData><drawing r:id="drawing"/></worksheet>"#,
            ),
            (
                "xl/worksheets/_rels/data.xml.rels",
                r#"<Relationships><Relationship Id="drawing" Target="../drawings/./plot.xml"/></Relationships>"#,
            ),
            ("xl/drawings/plot.xml", &drawing),
            (
                "xl/drawings/_rels/plot.xml.rels",
                r#"<Relationships><Relationship Id="first" Target="../charts/chart1.xml"/><Relationship Id="second" Target="../charts/chart2.xml"/></Relationships>"#,
            ),
            ("xl/charts/chart1.xml", first),
            ("xl/charts/chart2.xml", second),
        ])
    }

    const SHEET: &str = "'Pat &amp; O''Brien!'";

    #[test]
    fn extracts_bar_and_skips_unsupported_chart() {
        let east = series(SHEET, "$A$3:$A$8", "$B$2", "$B$3:$B$8");
        let west = series(SHEET, "$A$3:$A$8", "$C$2", "$C$3:$C$8");
        let bar = chart_xml(
            "barChart",
            "<c:title><c:tx><c:rich><a:p><a:r><a:t>East &amp; </a:t></a:r><a:r><a:t><![CDATA[West <Q>]]></a:t></a:r></a:p></c:rich></c:tx></c:title>",
            &format!("<c:barDir val='bar'/>{east}{west}"),
        );
        let unsupported = chart_xml("scatterChart", "", &east);
        let sheets = charts(&workbook(&bar, &unsupported, "oneCellAnchor"));
        assert_eq!(sheets.len(), 2);
        assert!(sheets[0].is_empty());
        assert_eq!(sheets[1].len(), 1);
        let chart = &sheets[1][0];
        assert_eq!(chart.kind, "bar");
        assert_eq!(chart.title, "East & West <Q>");
        assert_eq!(chart.range, "A2:C8");
        assert_eq!(chart.anchor.as_deref(), Some("E2"));
        assert_eq!((chart.width, chart.height), (Some(480), Some(300)));
    }

    #[test]
    fn extracts_pie_and_tolerates_unreadable_chart_xml() {
        let pie = chart_xml("pieChart", "", &series(SHEET, "B2:B4", "C1", "C2:C4"));
        let sheets = charts(&workbook(&pie, "<broken", "twoCellAnchor"));
        assert_eq!(sheets[1].len(), 1);
        let chart = &sheets[1][0];
        assert_eq!(chart.kind, "pie");
        assert_eq!(chart.range, "B1:C4");
        assert!(chart.title.is_empty());
    }

    #[test]
    fn line_requires_contiguous_columns_on_its_own_sheet() {
        let good = series(SHEET, "A2:A4", "B1", "B2:B4");
        let line = chart_xml("lineChart", "", &good);
        for invalid in [
            series("Other", "A2:A4", "B1", "B2:B4"),
            series(SHEET, "A2:C2", "A1", "A3:C3"),
            format!("{good}{}", series(SHEET, "A2:A4", "D1", "D2:D4")),
        ] {
            let invalid = chart_xml("lineChart", "", &invalid);
            let sheets = charts(&workbook(&invalid, &line, "twoCellAnchor"));
            assert_eq!(sheets[1].len(), 1);
            let chart = &sheets[1][0];
            assert_eq!(chart.kind, "line");
            assert_eq!(chart.range, "A1:B4");
            assert_eq!(
                (chart.anchor.as_ref(), chart.width, chart.height),
                (None, None, None)
            );
        }
    }

    #[test]
    fn ignores_garbage_bytes() {
        assert!(charts(b"not an xlsx").is_empty());
    }
}
