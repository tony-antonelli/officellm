use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, Write};
use std::ops::Range;

use quick_xml::{events::Event, Reader, XmlVersion};
use serde::Deserialize;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::error::{AppError, AppResult};

#[derive(Deserialize)]
struct Workbook {
    sheets: Sheets,
}

#[derive(Deserialize)]
struct Sheets {
    #[serde(rename = "sheet", default)]
    entries: Vec<Sheet>,
}

#[derive(Deserialize)]
struct Sheet {
    #[serde(rename = "@id")]
    id: String,
}

#[derive(Deserialize)]
struct Relationships {
    #[serde(rename = "Relationship", default)]
    entries: Vec<Relationship>,
}

#[derive(Deserialize)]
struct Relationship {
    #[serde(rename = "@Id")]
    id: String,
    #[serde(rename = "@Type")]
    kind: String,
    #[serde(rename = "@Target")]
    target: String,
    #[serde(rename = "@TargetMode")]
    mode: Option<String>,
}

fn target_path(target: &str) -> Option<String> {
    let mut parts = Vec::new();
    let target = match target.strip_prefix('/') {
        Some(target) => target,
        None => {
            parts.push("xl");
            target
        }
    };
    for part in target.split('/') {
        match part {
            "" => return None,
            "." => (),
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn sheet_paths(zip: &mut ZipArchive<Cursor<&[u8]>>) -> Option<Vec<Option<String>>> {
    let workbook: Workbook = quick_xml::de::from_reader(std::io::BufReader::new(
        zip.by_name("xl/workbook.xml").ok()?,
    ))
    .ok()?;
    let rels: Relationships = quick_xml::de::from_reader(std::io::BufReader::new(
        zip.by_name("xl/_rels/workbook.xml.rels").ok()?,
    ))
    .ok()?;
    let mut targets: HashMap<_, _> = rels
        .entries
        .into_iter()
        .filter(|rel| {
            rel.kind.ends_with("/worksheet") && rel.mode.as_deref().is_none_or(|m| m == "Internal")
        })
        .filter_map(|rel| Some((rel.id, target_path(&rel.target)?)))
        .collect();
    Some(
        workbook
            .sheets
            .entries
            .into_iter()
            .map(|sheet| targets.remove(&sheet.id))
            .collect(),
    )
}

#[derive(Default)]
struct WorksheetFilter {
    offset: Option<usize>,
    element: Option<Range<usize>>,
    range: Option<String>,
}

fn worksheet_filter(xml: &[u8]) -> Option<WorksheetFilter> {
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) if tag.local_name().as_ref() == "worksheet" => break,
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) | Event::Text(_) => (),
            _ => return None,
        }
    }
    let mut filter = WorksheetFilter::default();
    loop {
        let start = reader.buffer_position() as usize;
        let (tag, empty) = match reader.read_event().ok()? {
            Event::Start(tag) => (tag, false),
            Event::Empty(tag) => (tag, true),
            Event::End(_) => return Some(filter),
            Event::Eof => return None,
            _ => continue,
        };
        if !empty {
            reader.read_to_end(tag.name()).ok()?;
        }
        let end = reader.buffer_position() as usize;
        match tag.local_name().as_ref() {
            "sheetData" | "sheetCalcPr" | "sheetProtection" | "protectedRanges" | "scenarios" => {
                filter.offset = Some(end);
            }
            "autoFilter" => {
                filter.element = Some(start..end);
                filter.range = tag
                    .try_get_attribute("ref")
                    .ok()?
                    .and_then(|attr| attr.normalized_value(XmlVersion::Implicit1_0).ok())
                    .map(|value| value.into_owned());
                return Some(filter);
            }
            _ => (),
        }
    }
}

pub(super) fn read_ranges(bytes: &[u8]) -> Vec<Option<String>> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    sheet_paths(&mut zip)
        .unwrap_or_default()
        .into_iter()
        .map(|path| {
            let mut xml = Vec::new();
            zip.by_name(&path?).ok()?.read_to_end(&mut xml).ok()?;
            worksheet_filter(&xml)?.range
        })
        .collect()
}

fn invalid_worksheet() -> AppError {
    AppError::msg(tr!(
        "Không thể ghi vùng lọc vào trang tính XLSX.",
        "Could not write the filter range to the XLSX worksheet."
    ))
}

fn zip_error(error: zip::result::ZipError) -> AppError {
    AppError::msg(error.to_string())
}

pub(super) fn write_ranges<W: Write + Seek>(
    bytes: &[u8],
    ranges: &[Option<String>],
    dest: W,
) -> AppResult<()> {
    let mut source = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
    let paths = sheet_paths(&mut source).ok_or_else(invalid_worksheet)?;
    let mut filters = HashMap::new();
    for (index, range) in ranges.iter().enumerate() {
        if let Some(range) = range {
            let path = paths
                .get(index)
                .and_then(Option::as_ref)
                .ok_or_else(invalid_worksheet)?;
            filters.insert(path.as_str(), range);
        }
    }
    let mut zip = ZipWriter::new(dest);
    for index in 0..source.len() {
        let mut file = source.by_index(index).map_err(zip_error)?;
        let name = file.name().map_err(zip_error)?;
        let Some(range) = filters.remove(name.as_ref()) else {
            zip.raw_copy_file(file).map_err(zip_error)?;
            continue;
        };
        let name = name.into_owned();
        let mut xml = Vec::new();
        file.read_to_end(&mut xml)?;
        let filter = worksheet_filter(&xml).ok_or_else(invalid_worksheet)?;
        let offset = filter.offset.ok_or_else(invalid_worksheet)?;
        let element = filter.element.unwrap_or(offset..offset);
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(file.compression()),
        )
        .map_err(zip_error)?;
        zip.write_all(&xml[..offset])?;
        write!(zip, "<autoFilter ref=\"{range}\"/>")?;
        zip.write_all(&xml[offset..element.start])?;
        zip.write_all(&xml[element.end..])?;
    }
    if !filters.is_empty() {
        return Err(invalid_worksheet());
    }
    zip.finish().map_err(zip_error)?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_filter_after_all_preceding_worksheet_elements() {
        let xml = b"<worksheet><sheetData><row/></sheetData><sheetCalcPr/><sheetProtection/>\
                    <protectedRanges/><scenarios><scenario/></scenarios><sortState/><mergeCells/>\
                    </worksheet>";
        let filter = worksheet_filter(xml).unwrap();
        assert!(xml[filter.offset.unwrap()..].starts_with(b"<sortState/>"));
        assert!(filter.element.is_none());
    }

    #[test]
    fn reads_namespaced_filter_with_criteria() {
        let xml =
            br#"<s:worksheet xmlns:s="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <s:sheetData><s:row hidden="1"/></s:sheetData>
            <s:autoFilter ref='A1:D50'><s:filterColumn colId="1"/></s:autoFilter>
            </s:worksheet>"#;
        let filter = worksheet_filter(xml).unwrap();
        assert_eq!(filter.range.as_deref(), Some("A1:D50"));
        assert!(xml[filter.element.unwrap()].ends_with(b"</s:autoFilter>"));
    }
}
