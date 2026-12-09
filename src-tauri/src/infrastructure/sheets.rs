use ironcalc::base::cell::CellValue;
use ironcalc::base::expressions::types::Area;
use ironcalc::base::types::{Cell, CellType, Color, HorizontalAlignment, MergedCell, Style};
use ironcalc::base::Model;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::error::{AppError, AppResult};
use crate::ports::DocumentCompiler;

const OUT_DIR: &str = "build";
const OUT_FILE: &str = "book.json";
const SHEETS_DIR: &str = "sheets";
const SOURCE_EXT: [&str; 2] = ["json", "csv"];
const SKIP_FILES: [&str; 2] = ["officellm.json", "skills-lock.json"];
const LOCALE: &str = "en";
const TIMEZONE: &str = "UTC";
const MAX_CELLS: usize = 1_000_000;
const MAX_ROWS: usize = 1_048_576;
const MAX_COLS: usize = 16_384;
const MAX_REPORTED: usize = 20;
const DEFAULT_WIDTH: f64 = 90.0;
const GENERAL: &str = "general";

#[derive(Deserialize, Serialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Freeze {
    pub rows: i32,
    pub cols: i32,
}

impl Freeze {
    fn is_none(&self) -> bool {
        self.rows <= 0 && self.cols <= 0
    }
}

#[derive(Deserialize, Serialize, Default, Clone, Debug)]
#[serde(default)]
pub struct SheetDef {
    pub name: String,
    pub file: String,
    #[serde(skip_serializing_if = "Freeze::is_none")]
    pub freeze: Freeze,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub widths: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub formats: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<StyleDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub merges: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<FilterDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub charts: Vec<ChartDef>,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct FilterDef {
    pub range: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct StyleDef {
    pub range: String,
    #[serde(flatten)]
    pub style: CellStyle,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug, PartialEq, Eq)]
pub struct CellStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ChartDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub range: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SheetEntry {
    File(String),
    Def(SheetDef),
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Book {
    title: String,
    sheets: Vec<SheetEntry>,
}

#[derive(Default)]
struct Sheet {
    def: SheetDef,
    rows: Vec<Vec<String>>,
    styles: Vec<OutStyle>,
}

struct Loaded {
    title: String,
    model: Model<'static>,
    sheets: Vec<Sheet>,
    errors: Vec<String>,
}

#[derive(Serialize)]
struct OutSheet<'a> {
    name: &'a str,
    file: &'a str,
    rows: usize,
    cols: usize,
    freeze: &'a Freeze,
    widths: &'a BTreeMap<String, f64>,
    formats: &'a BTreeMap<String, String>,
    styles: &'a [OutStyle],
    merges: Vec<[usize; 4]>,
    charts: Vec<OutChart<'a>>,
    values: Vec<Vec<String>>,
    inputs: &'a [Vec<String>],
    kinds: Vec<String>,
}

#[derive(Serialize)]
struct OutStyle {
    at: [usize; 4],
    #[serde(flatten)]
    style: CellStyle,
}

#[derive(Serialize)]
struct OutChart<'a> {
    source: usize,
    #[serde(rename = "type")]
    kind: &'a str,
    title: &'a str,
    anchor: [usize; 2],
    width: i64,
    height: i64,
    labels: Vec<String>,
    series: Vec<OutSeries>,
}

#[derive(Serialize)]
struct OutSeries {
    name: String,
    values: Vec<Option<f64>>,
}

#[derive(Serialize)]
struct OutBook<'a> {
    title: &'a str,
    sheets: Vec<OutSheet<'a>>,
}

#[derive(Default)]
pub struct SheetsCompiler;

pub fn parse_csv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = vec![];
    let mut row = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch != '"' {
                cell.push(ch);
            } else if chars.peek() == Some(&'"') {
                chars.next();
                cell.push('"');
            } else {
                quoted = false;
            }
        } else if ch == '"' && cell.is_empty() {
            quoted = true;
        } else if ch == delimiter {
            row.push(std::mem::take(&mut cell));
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else {
            cell.push(ch);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    for r in &mut rows {
        while r.last().is_some_and(|c| c.is_empty()) {
            r.pop();
        }
    }
    while rows.last().is_some_and(|r| r.is_empty()) {
        rows.pop();
    }
    rows
}

pub fn write_csv(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for row in rows {
        let mut end = row.len();
        while end > 0 && row[end - 1].is_empty() {
            end -= 1;
        }
        for (i, cell) in row[..end].iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let plain =
                !cell.contains([',', '"', '\n', '\r']) && cell.trim() == cell && !cell.is_empty();
            if plain || cell.is_empty() {
                out.push_str(cell);
            } else {
                out.push('"');
                out.push_str(&cell.replace('"', "\"\""));
                out.push('"');
            }
        }
        out.push('\n');
    }
    out
}

pub fn column_name(mut index: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, (b'A' + (index % 26) as u8) as char);
        if index < 26 {
            return name;
        }
        index = index / 26 - 1;
    }
}

pub(crate) fn column_index(name: &str) -> Option<usize> {
    if name.is_empty() || name.len() > 3 {
        return None;
    }
    let mut n = 0usize;
    for b in name.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        n = n * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1;
    }
    (n <= MAX_COLS).then(|| n - 1)
}

fn corner(part: &str) -> Option<(usize, Option<usize>)> {
    let part = part.trim().replace('$', "");
    let split = part
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(part.len());
    let col = column_index(&part[..split])?;
    let row = match &part[split..] {
        "" => None,
        digits => Some(digits.parse::<usize>().ok().filter(|r| *r >= 1)? - 1),
    };
    Some((col, row))
}

pub(crate) fn span(key: &str, rows: usize) -> Option<(usize, usize, usize, usize)> {
    let (a, b) = match key.split_once(':') {
        Some((a, b)) => (corner(a)?, corner(b)?),
        None => {
            let a = corner(key)?;
            (a, a)
        }
    };
    let last = rows.checked_sub(1)?;
    let r1 = a.1.unwrap_or(0);
    let r2 = b.1.unwrap_or(last).min(last);
    let (c1, c2) = (a.0.min(b.0), a.0.max(b.0));
    (r1 <= r2).then_some((r1, r2, c1, c2))
}

fn layout_cell(key: &str) -> Option<(usize, usize)> {
    let key = key.trim();
    let key = key.strip_prefix('$').unwrap_or(key);
    let split = key.find(|ch: char| ch == '$' || ch.is_ascii_digit())?;
    let digits = &key[split..];
    let digits = digits.strip_prefix('$').unwrap_or(digits);
    let col = column_index(&key[..split])?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    (row < MAX_ROWS).then_some((row, col))
}

fn layout_bounds(key: &str) -> Option<[usize; 4]> {
    let (a, b) = key.split_once(':').unwrap_or((key, key));
    layout_cell(a)?;
    layout_cell(b)?;
    let (r1, r2, c1, c2) = span(key, MAX_ROWS)?;
    Some([r1, c1, r2, c2])
}

fn layout_span(key: &str) -> Option<[usize; 4]> {
    let at @ [r1, c1, r2, c2] = layout_bounds(key)?;
    ((r2 - r1 + 1).checked_mul(c2 - c1 + 1)? <= MAX_CELLS).then_some(at)
}

pub(crate) fn safe_rel(rel: &str) -> bool {
    let p = Path::new(rel);
    !rel.is_empty()
        && !p.is_absolute()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn stem(file: &str) -> String {
    Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn read_book(dir: &Path, m: &Manifest) -> Result<(String, Vec<SheetDef>), String> {
    let main = m.main_file();
    let text = std::fs::read_to_string(dir.join(main)).map_err(|e| format!("{main}: {e}"))?;
    let book: Book = serde_json::from_str(&text).map_err(|e| format!("{main}: {e}"))?;
    let defs = book
        .sheets
        .into_iter()
        .map(|e| match e {
            SheetEntry::File(file) => SheetDef {
                file,
                ..Default::default()
            },
            SheetEntry::Def(d) => d,
        })
        .map(|mut d| {
            if d.name.trim().is_empty() {
                d.name = stem(&d.file);
            }
            d
        })
        .collect();
    Ok((book.title, defs))
}

fn load(dir: &Path, m: &Manifest) -> Result<Loaded, String> {
    let main = m.main_file();
    let (title, defs) = read_book(dir, m)?;
    if defs.is_empty() {
        return Err(tr!(
            "{}: bảng tính chưa có trang nào.",
            "{}: the sheets list is empty.",
            main
        ));
    }
    let mut errors = vec![];
    let mut model = Model::new_empty("book", LOCALE, TIMEZONE, LOCALE)?;
    let mut sheets: Vec<Sheet> = vec![];
    let mut cells = 0usize;
    for (i, def) in defs.into_iter().enumerate() {
        let named = if i == 0 {
            model.rename_sheet_by_index(0, &def.name)
        } else {
            model.add_sheet(&def.name)
        };
        named.map_err(|e| format!("{main}: \"{}\": {e}", def.name))?;
        let rows = if !safe_rel(&def.file) {
            errors.push(tr!(
                "{}: đường dẫn trang \"{}\" không hợp lệ.",
                "{}: the path of sheet \"{}\" is not valid.",
                main,
                def.name
            ));
            vec![]
        } else {
            match std::fs::read_to_string(dir.join(&def.file)) {
                Ok(text) => parse_csv(&text, ','),
                Err(e) => {
                    errors.push(format!("{}: {e}", def.file));
                    vec![]
                }
            }
        };
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        cells += rows.iter().map(Vec::len).sum::<usize>();
        if rows.len() > MAX_ROWS || wide > MAX_COLS || cells > MAX_CELLS {
            return Err(tr!(
                "{}: bảng quá lớn (tối đa {} ô có dữ liệu).",
                "{}: the sheet is too large (at most {} cells with data).",
                def.file,
                MAX_CELLS
            ));
        }
        sheets.push(Sheet {
            def,
            rows,
            ..Default::default()
        });
    }
    for (i, sheet) in sheets.iter_mut().enumerate() {
        let index = i as u32;
        for (r, row) in sheet.rows.iter().enumerate() {
            for (c, raw) in row.iter().enumerate() {
                if raw.is_empty() {
                    continue;
                }
                let lead = raw.trim_start();
                let input = if lead.starts_with('=') {
                    lead.trim_end()
                } else {
                    raw
                };
                if let Err(e) =
                    model.set_user_input(index, r as i32 + 1, c as i32 + 1, input.to_string())
                {
                    errors.push(format!("{}: {e}", address(&sheet.def.name, r, c)));
                }
            }
        }
        apply_layout(&mut model, index, sheet, &mut errors);
    }
    model.evaluate();
    Ok(Loaded {
        title: if title.is_empty() {
            m.name.clone()
        } else {
            title
        },
        model,
        sheets,
        errors,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
}

pub(crate) fn column_keys(
    dir: &Path,
    m: &Manifest,
    sheet: usize,
    col: usize,
) -> Result<Vec<Key>, String> {
    let loaded = load(dir, m)?;
    let rows = loaded.sheets.get(sheet).map_or(0, |s| s.rows.len());
    Ok((0..rows)
        .map(|r| {
            match loaded
                .model
                .get_cell_value_by_index(sheet as u32, r as i32 + 1, col as i32 + 1)
            {
                Ok(CellValue::Number(n)) => Key::Number(n),
                Ok(CellValue::String(s)) if !s.is_empty() => Key::Text(s),
                Ok(CellValue::Boolean(b)) => Key::Bool(b),
                _ => Key::Empty,
            }
        })
        .collect())
}

fn valid_color(color: &str) -> bool {
    color
        .strip_prefix('#')
        .is_some_and(|rgb| rgb.len() == 6 && rgb.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn crosses(a: &[usize; 4], b: &[usize; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn apply_layout(
    model: &mut Model<'static>,
    index: u32,
    sheet: &mut Sheet,
    errors: &mut Vec<String>,
) {
    let def = &sheet.def;
    if let Some(filter) = def
        .filter
        .as_ref()
        .filter(|filter| layout_bounds(&filter.range).is_none())
    {
        errors.push(tr!(
            "{}: vùng lọc \"{}\" không hợp lệ.",
            "{}: the filter range \"{}\" is not valid.",
            def.name,
            filter.range
        ));
    }
    for (key, format) in &def.formats {
        let Some((r1, r2, c1, c2)) = span(key, sheet.rows.len()) else {
            if corner(key.split(':').next().unwrap_or_default()).is_none() {
                errors.push(tr!(
                    "{}: vùng định dạng \"{}\" không hợp lệ.",
                    "{}: the format range \"{}\" is not valid.",
                    def.name,
                    key
                ));
            }
            continue;
        };
        for r in r1..=r2 {
            for c in c1..=c2 {
                let (row, col) = (r as i32 + 1, c as i32 + 1);
                if let Ok(mut style) = model.get_style_for_cell(index, row, col) {
                    style.num_fmt = format.clone();
                    let _ = model.set_cell_style(index, row, col, &style);
                }
            }
        }
    }
    let mut taken: Vec<[usize; 4]> = vec![];
    for key in &def.merges {
        let Some(at) = layout_span(key).filter(|at| !taken.iter().any(|t| crosses(t, at))) else {
            errors.push(tr!(
                "{}: vùng gộp ô \"{}\" không hợp lệ.",
                "{}: the merge range \"{}\" is not valid.",
                def.name,
                key
            ));
            continue;
        };
        taken.push(at);
        let [r1, c1, r2, c2] = at;
        let merged = model.merge_cells(&Area {
            sheet: index,
            row: r1 as i32 + 1,
            column: c1 as i32 + 1,
            width: (c2 - c1 + 1) as i32,
            height: (r2 - r1 + 1) as i32,
        });
        if merged.is_err() {
            errors.push(tr!(
                "{}: vùng gộp ô \"{}\" có hơn một ô chứa dữ liệu; chỉ giữ dữ liệu ở ô trên cùng bên trái rồi xoá các ô còn lại.",
                "{}: the merge range \"{}\" has more than one cell with content; keep only the top-left cell and clear the others.",
                def.name,
                key
            ));
        }
    }
    for entry in &def.styles {
        let Some(at @ [r1, c1, r2, c2]) = layout_span(&entry.range) else {
            errors.push(tr!(
                "{}: vùng kiểu ô \"{}\" không hợp lệ.",
                "{}: the style range \"{}\" is not valid.",
                def.name,
                entry.range
            ));
            continue;
        };
        let props = &entry.style;
        let mut valid = true;
        for color in [props.color.as_deref(), props.fill.as_deref()]
            .into_iter()
            .flatten()
            .filter(|color| !color.is_empty() && !valid_color(color))
        {
            errors.push(tr!(
                "{}: màu \"{}\" không hợp lệ.",
                "{}: the color \"{}\" is not valid.",
                def.name,
                color
            ));
            valid = false;
        }
        let align = match props.align.as_deref() {
            Some("left") => Some(HorizontalAlignment::Left),
            Some("center") => Some(HorizontalAlignment::Center),
            Some("right") => Some(HorizontalAlignment::Right),
            None => None,
            Some(align) => {
                errors.push(tr!(
                    "{}: căn lề \"{}\" không hợp lệ.",
                    "{}: the alignment \"{}\" is not valid.",
                    def.name,
                    align
                ));
                continue;
            }
        };
        if !valid {
            continue;
        }
        for r in r1..=r2 {
            for c in c1..=c2 {
                let (row, col) = (r as i32 + 1, c as i32 + 1);
                if let Ok(mut style) = model.get_style_for_cell(index, row, col) {
                    let old = style.clone();
                    if let Some(bold) = props.bold {
                        style.font.b = bold;
                    }
                    if let Some(italic) = props.italic {
                        style.font.i = italic;
                    }
                    if let Some(color) = &props.color {
                        style.font.color = if color.is_empty() {
                            Color::None
                        } else {
                            Color::Rgb(color.clone())
                        };
                    }
                    if let Some(fill) = &props.fill {
                        style.fill.color = if fill.is_empty() {
                            Color::None
                        } else {
                            Color::Rgb(fill.clone())
                        };
                    }
                    if let Some(align) = &align {
                        style
                            .alignment
                            .get_or_insert_with(Default::default)
                            .horizontal = align.clone();
                    }
                    if style != old {
                        let _ = model.set_cell_style(index, row, col, &style);
                    }
                }
            }
        }
        sheet.styles.push(OutStyle {
            at,
            style: props.clone(),
        });
    }
    for (key, width) in &def.widths {
        if let Some(c) = column_index(key.trim()) {
            let _ = model.set_column_width(index, c as i32 + 1, width.clamp(20.0, 1200.0));
        }
    }
    if def.freeze.rows > 0 {
        let _ = model.set_frozen_rows(index, def.freeze.rows);
    }
    if def.freeze.cols > 0 {
        let _ = model.set_frozen_columns(index, def.freeze.cols);
    }
}

fn address(sheet: &str, row: usize, col: usize) -> String {
    format!("{sheet}!{}{}", column_name(col), row + 1)
}

fn merge_corners(merge: &MergedCell) -> [usize; 4] {
    [
        (merge.row - 1) as usize,
        (merge.column - 1) as usize,
        (merge.last_row() - 1) as usize,
        (merge.last_column() - 1) as usize,
    ]
}

fn render_chart<'a>(
    model: &Model<'_>,
    index: u32,
    name: &str,
    chart: &'a ChartDef,
    errors: &mut Vec<String>,
) -> Option<OutChart<'a>> {
    if !matches!(chart.kind.as_str(), "bar" | "line" | "pie") {
        errors.push(tr!(
            "{}: loại biểu đồ \"{}\" không hợp lệ.",
            "{}: the chart type \"{}\" is not valid.",
            name,
            chart.kind
        ));
        return None;
    }
    let Some([r1, c1, r2, c2]) = layout_span(&chart.range).filter(|at| at[1] < at[3]) else {
        errors.push(tr!(
            "{}: vùng biểu đồ \"{}\" không hợp lệ.",
            "{}: the chart range \"{}\" is not valid.",
            name,
            chart.range
        ));
        return None;
    };
    let anchor = if let Some(key) = &chart.anchor {
        let Some((row, col)) = layout_cell(key) else {
            errors.push(tr!(
                "{}: vị trí biểu đồ \"{}\" không hợp lệ.",
                "{}: the chart anchor \"{}\" is not valid.",
                name,
                key
            ));
            return None;
        };
        [row, col]
    } else {
        [r1, (c2 + 2).min(MAX_COLS - 1)]
    };
    let display = |row: usize, col: usize| {
        model
            .get_formatted_cell_value(index, row as i32 + 1, col as i32 + 1)
            .unwrap_or_default()
    };
    Some(OutChart {
        source: 0,
        kind: &chart.kind,
        title: &chart.title,
        anchor,
        width: chart.width.unwrap_or(480).clamp(240, 1200),
        height: chart.height.unwrap_or(300).clamp(160, 900),
        labels: (r1 + 1..=r2).map(|r| display(r, c1)).collect(),
        series: (c1 + 1..=c2)
            .map(|c| OutSeries {
                name: display(r1, c),
                values: (r1 + 1..=r2)
                    .map(|r| {
                        match model.get_cell_value_by_index(index, r as i32 + 1, c as i32 + 1) {
                            Ok(CellValue::Number(n)) if n.is_finite() => Some(n),
                            _ => None,
                        }
                    })
                    .collect(),
            })
            .collect(),
    })
}

fn render(loaded: &Loaded) -> (String, Vec<String>) {
    let mut errors = loaded.errors.clone();
    let mut broken = 0usize;
    let mut out = vec![];
    for (i, sheet) in loaded.sheets.iter().enumerate() {
        let index = i as u32;
        let worksheet = loaded.model.workbook.worksheet(index).ok();
        let dim = worksheet
            .filter(|_| !sheet.rows.is_empty() || !sheet.styles.is_empty())
            .map(|w| w.dimension());
        let mut merges: Vec<[usize; 4]> = vec![];
        for at in sheet.def.merges.iter().filter_map(|key| layout_span(key)) {
            if !merges.iter().any(|t| crosses(t, &at)) {
                merges.push(at);
            }
        }
        let rows = dim.as_ref().map_or(0, |d| d.max_row.max(0) as usize);
        let rows = rows
            .max(sheet.rows.len())
            .max(merges.iter().map(|at| at[2] + 1).max().unwrap_or(0))
            .min(MAX_ROWS);
        let cols = dim.as_ref().map_or(0, |d| d.max_column.max(0) as usize);
        let cols = cols
            .max(sheet.rows.iter().map(Vec::len).max().unwrap_or(0))
            .max(merges.iter().map(|at| at[3] + 1).max().unwrap_or(0))
            .min(MAX_COLS);
        let mut values = Vec::with_capacity(rows);
        let mut kinds = Vec::with_capacity(rows);
        let mut widths = vec![0usize; rows];
        if let Some(worksheet) = worksheet {
            for (row, col, cell) in worksheet.sheet_data.cells() {
                if !matches!(cell.as_ref(), Cell::EmptyCell { .. }) {
                    if let Some(width) = widths.get_mut(row as usize - 1) {
                        *width = (*width).max(col as usize);
                    }
                }
            }
        }
        for (r, width) in widths.into_iter().enumerate() {
            let mut line = Vec::with_capacity(width);
            let mut kind = String::with_capacity(width);
            for c in 0..width {
                let (row, col) = (r as i32 + 1, c as i32 + 1);
                let value = loaded
                    .model
                    .get_formatted_cell_value(index, row, col)
                    .unwrap_or_default();
                let mark = if value.is_empty() {
                    ' '
                } else {
                    match loaded.model.get_cell_type(index, row, col) {
                        Ok(CellType::Number) => 'n',
                        Ok(CellType::LogicalValue) => 'b',
                        Ok(CellType::ErrorValue) => 'e',
                        _ => 's',
                    }
                };
                if mark == 'e' {
                    broken += 1;
                    if broken <= MAX_REPORTED {
                        let input = sheet
                            .rows
                            .get(r)
                            .and_then(|x| x.get(c))
                            .map(String::as_str)
                            .unwrap_or_default();
                        errors.push(format!(
                            "{}: {value} ({input})",
                            address(&sheet.def.name, r, c)
                        ));
                    }
                }
                line.push(value);
                kind.push(mark);
            }
            while line.last().is_some_and(|v| v.is_empty()) {
                line.pop();
                kind.pop();
            }
            values.push(line);
            kinds.push(kind);
        }
        out.push(OutSheet {
            name: &sheet.def.name,
            file: &sheet.def.file,
            rows,
            cols,
            freeze: &sheet.def.freeze,
            widths: &sheet.def.widths,
            formats: &sheet.def.formats,
            styles: &sheet.styles,
            merges,
            charts: sheet
                .def
                .charts
                .iter()
                .enumerate()
                .filter_map(|(source, chart)| {
                    let mut chart =
                        render_chart(&loaded.model, index, &sheet.def.name, chart, &mut errors)?;
                    chart.source = source;
                    Some(chart)
                })
                .collect(),
            values,
            inputs: &sheet.rows,
            kinds,
        });
    }
    if broken > MAX_REPORTED {
        errors.push(tr!(
            "…và {} ô lỗi khác.",
            "…and {} more cells with errors.",
            broken - MAX_REPORTED
        ));
    }
    let json = serde_json::to_string(&OutBook {
        title: &loaded.title,
        sheets: out,
    })
    .unwrap_or_else(|_| "{}".into());
    (json, errors)
}

pub fn export_xlsx(dir: &Path, m: &Manifest, dest: &Path) -> AppResult<()> {
    let loaded = load(dir, m).map_err(AppError::msg)?;
    let ranges: Vec<_> = loaded
        .sheets
        .iter()
        .map(|sheet| layout_bounds(&sheet.def.filter.as_ref()?.range).map(cell_range))
        .collect();
    if ranges.iter().any(Option::is_some) {
        let mut bytes = std::io::Cursor::new(Vec::new());
        ironcalc::export::save_xlsx_to_writer(&loaded.model, &mut bytes)
            .map_err(|e| AppError::msg(e.to_string()))?;
        let file = std::fs::File::create(dest)?;
        super::sheets_filter::write_ranges(
            bytes.get_ref(),
            &ranges,
            std::io::BufWriter::new(file),
        )?;
    } else {
        let file = std::fs::File::create(dest)?;
        ironcalc::export::save_xlsx_to_writer(&loaded.model, std::io::BufWriter::new(file))
            .map_err(|e| AppError::msg(e.to_string()))?;
    }
    Ok(())
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        let ch = match ch {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            c => c.to_ascii_lowercase(),
        };
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "sheet".into()
    } else {
        out.chars().take(40).collect()
    }
}

fn unique(base: &str, taken: impl Fn(&str) -> bool, join: &str) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}{join}{n}"))
        .find(|c| !taken(c))
        .unwrap_or_else(|| base.to_string())
}

fn cell_range([top, left, bottom, right]: [usize; 4]) -> String {
    let start = format!("{}{}", column_name(left), top + 1);
    if top == bottom && left == right {
        start
    } else {
        format!("{start}:{}{}", column_name(right), bottom + 1)
    }
}

fn imported_style(style: Style) -> CellStyle {
    fn rgb(color: Color) -> Option<String> {
        match color {
            Color::Rgb(color) if valid_color(&color) => Some(color.to_ascii_uppercase()),
            _ => None,
        }
    }

    CellStyle {
        bold: style.font.b.then_some(true),
        italic: style.font.i.then_some(true),
        color: rgb(style.font.color).filter(|color| color != "#000000"),
        fill: rgb(style.fill.color),
        align: style.alignment.and_then(|align| {
            match align.horizontal {
                HorizontalAlignment::Left => Some("left"),
                HorizontalAlignment::Center => Some("center"),
                HorizontalAlignment::Right => Some("right"),
                _ => None,
            }
            .map(str::to_owned)
        }),
    }
}

fn import_formats(
    model: &Model<'_>,
    index: u32,
    col: usize,
    rows: usize,
    formats: &mut BTreeMap<String, String>,
) {
    let mut runs: Vec<(usize, usize, String)> = vec![];
    for offset in 0..rows {
        let (row, column) = (offset as i32 + 1, col as i32 + 1);
        if model.is_empty_cell(index, row, column).unwrap_or(true)
            || !matches!(
                model.get_cell_type(index, row, column),
                Ok(CellType::Number)
            )
        {
            continue;
        }
        let Ok(style) = model.get_style_for_cell(index, row, column) else {
            continue;
        };
        if let Some((_, end, _)) = runs
            .last_mut()
            .filter(|(_, end, format)| *end + 1 == offset && *format == style.num_fmt)
        {
            *end = offset;
        } else {
            runs.push((offset, offset, style.num_fmt));
        }
    }
    let Some((_, _, first)) = runs.first() else {
        return;
    };
    if runs.iter().all(|(_, _, format)| format == first) {
        if !first.eq_ignore_ascii_case(GENERAL) {
            formats.insert(column_name(col), first.clone());
        }
        return;
    }
    for (start, end, format) in runs {
        if !format.eq_ignore_ascii_case(GENERAL) {
            formats.insert(cell_range([start, col, end, col]), format);
        }
    }
}

fn workbook_sheets(bytes: &[u8]) -> AppResult<Vec<Sheet>> {
    let mut charts = super::sheets_charts::charts(bytes);
    let mut filters = super::sheets_filter::read_ranges(bytes).into_iter();
    let workbook = ironcalc::import::load_from_xlsx_bytes(bytes, "book", LOCALE, TIMEZONE)
        .map_err(|e| AppError::msg(e.to_string()))?;
    let model = Model::from_workbook(workbook, LOCALE)?;
    let mut sheets = vec![];
    let mut cells = 0usize;
    for (i, props) in model.get_worksheets_properties().into_iter().enumerate() {
        let index = i as u32;
        let sheet = model.workbook.worksheet(index)?;
        let dim = sheet.dimension();
        let empty = sheet.sheet_data.is_empty();
        let (rows, cols) = if empty {
            (0, 0)
        } else {
            (dim.max_row.max(0) as usize, dim.max_column.max(0) as usize)
        };
        cells += rows * cols;
        if cells > MAX_CELLS * 4 {
            return Err(tr!(
                "Tệp quá lớn để nhập (tối đa {} ô).",
                "The file is too large to import (at most {} cells).",
                MAX_CELLS
            )
            .into());
        }
        let mut data = Vec::with_capacity(rows);
        let mut rectangles: Vec<([usize; 4], CellStyle)> = vec![];
        let mut previous: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let plain = CellStyle::default();
        for r in 0..rows {
            let mut line = Vec::with_capacity(cols);
            let mut styles = Vec::with_capacity(cols);
            for c in 0..cols {
                let (row, column) = (r as i32 + 1, c as i32 + 1);
                line.push(
                    model
                        .get_localized_cell_content(index, row, column)
                        .unwrap_or_default(),
                );
                styles.push(
                    model
                        .get_style_for_cell(index, row, column)
                        .map(imported_style)
                        .unwrap_or_default(),
                );
            }
            data.push(line);
            let mut current = BTreeMap::new();
            let mut left = 0;
            for run in styles.chunk_by(|first, second| first == second) {
                let right = left + run.len() - 1;
                let style = &run[0];
                if *style != plain {
                    let range = (left, right);
                    let slot = if let Some(&slot) = previous
                        .get(&range)
                        .filter(|&&slot| rectangles[slot].1 == *style)
                    {
                        rectangles[slot].0[2] = r;
                        slot
                    } else {
                        rectangles.push(([r, left, r, right], style.clone()));
                        rectangles.len() - 1
                    };
                    current.insert(range, slot);
                }
                left = right + 1;
            }
            previous = current;
        }
        let mut def = SheetDef {
            name: props.name,
            filter: filters.next().flatten().map(|range| FilterDef {
                range,
                ..Default::default()
            }),
            freeze: Freeze {
                rows: model.get_frozen_rows_count(index).unwrap_or(0),
                cols: model.get_frozen_columns_count(index).unwrap_or(0),
            },
            merges: sheet
                .merged_cells
                .iter()
                .map(|merge| {
                    let [r1, c1, r2, c2] = merge_corners(merge);
                    format!(
                        "{}{}:{}{}",
                        column_name(c1),
                        r1 + 1,
                        column_name(c2),
                        r2 + 1
                    )
                })
                .collect(),
            styles: rectangles
                .into_iter()
                .map(|(at, style)| StyleDef {
                    range: cell_range(at),
                    style,
                })
                .collect(),
            ..Default::default()
        };
        for c in 0..cols {
            let width = model
                .get_column_width(index, c as i32 + 1)
                .unwrap_or(DEFAULT_WIDTH);
            if (width - DEFAULT_WIDTH).abs() >= 1.0 {
                def.widths.insert(column_name(c), width.round());
            }
            import_formats(&model, index, c, rows, &mut def.formats);
        }
        def.charts = charts.get_mut(i).map(std::mem::take).unwrap_or_default();
        sheets.push(Sheet {
            def,
            rows: data,
            ..Default::default()
        });
    }
    Ok(sheets)
}

fn blank(rows: &[Vec<String>]) -> bool {
    rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty()))
}

pub fn import(dir: &Path, m: &Manifest, src: &Path) -> AppResult<Vec<String>> {
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let incoming = match ext.as_str() {
        "xlsx" => workbook_sheets(&std::fs::read(src)?)?,
        "csv" | "tsv" | "txt" => {
            let text = String::from_utf8_lossy(&std::fs::read(src)?).into_owned();
            let tabbed = ext == "tsv" || (ext == "txt" && text.contains('\t'));
            vec![Sheet {
                def: SheetDef {
                    name: stem(&src.to_string_lossy()),
                    ..Default::default()
                },
                rows: parse_csv(&text, if tabbed { '\t' } else { ',' }),
                ..Default::default()
            }]
        }
        _ => {
            return Err(tr!(
                "Chỉ nhập được tệp .xlsx, .csv hoặc .tsv.",
                "Only .xlsx, .csv and .tsv files can be imported."
            )
            .into())
        }
    };
    if incoming.is_empty() {
        return Err(tr!("Tệp không có trang nào.", "The file has no sheets.").into());
    }
    let main = dir.join(m.main_file());
    let mut book: serde_json::Value = std::fs::read_to_string(&main)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({ "title": m.name }));
    let (_, existing) = read_book(dir, m).unwrap_or_default();
    let only_blank = existing.len() == 1
        && safe_rel(&existing[0].file)
        && std::fs::read_to_string(dir.join(&existing[0].file))
            .map(|t| blank(&parse_csv(&t, ',')))
            .unwrap_or(true);
    let mut kept: Vec<serde_json::Value> = if only_blank {
        let _ = std::fs::remove_file(dir.join(&existing[0].file));
        vec![]
    } else {
        book.get("sheets")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let mut names: Vec<String> = if only_blank {
        vec![]
    } else {
        existing.iter().map(|d| d.name.to_lowercase()).collect()
    };
    let mut files: Vec<String> = if only_blank {
        vec![]
    } else {
        existing.iter().map(|d| d.file.to_lowercase()).collect()
    };
    std::fs::create_dir_all(dir.join(SHEETS_DIR))?;
    let mut added = vec![];
    for mut sheet in incoming {
        let base = if sheet.def.name.trim().is_empty() {
            "Sheet".to_string()
        } else {
            sheet.def.name.trim().to_string()
        };
        sheet.def.name = unique(&base, |n| names.contains(&n.to_lowercase()), " ");
        let file = unique(
            &slug(&sheet.def.name),
            |f| {
                let rel = format!("{SHEETS_DIR}/{f}.csv");
                files.contains(&rel) || dir.join(&rel).exists()
            },
            "-",
        );
        sheet.def.file = format!("{SHEETS_DIR}/{file}.csv");
        std::fs::write(dir.join(&sheet.def.file), write_csv(&sheet.rows))?;
        names.push(sheet.def.name.to_lowercase());
        files.push(sheet.def.file.clone());
        added.push(sheet.def.name.clone());
        kept.push(serde_json::to_value(&sheet.def)?);
    }
    book["sheets"] = serde_json::Value::Array(kept);
    std::fs::write(&main, serde_json::to_string_pretty(&book)? + "\n")?;
    Ok(added)
}

impl DocumentCompiler for SheetsCompiler {
    fn kind(&self) -> &str {
        "sheets"
    }

    fn label(&self) -> &str {
        "Sheets, CSV"
    }

    fn source_extensions(&self) -> &[&str] {
        &SOURCE_EXT
    }

    fn is_source(&self, rel: &Path) -> bool {
        let first = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();
        if first.starts_with('.') || first == OUT_DIR || first == "node_modules" {
            return false;
        }
        let name = rel
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if SKIP_FILES.contains(&name.as_str()) {
            return false;
        }
        let ext = rel
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        SOURCE_EXT.contains(&ext.as_str())
    }

    fn output(&self, dir: &Path, _m: &Manifest) -> PathBuf {
        dir.join(OUT_DIR).join(OUT_FILE)
    }

    fn compile(&self, dir: &Path, m: &Manifest) -> CompileOutput {
        match load(dir, m) {
            Err(e) => CompileOutput {
                ok: false,
                log: String::new(),
                errors: vec![e],
            },
            Ok(loaded) => {
                let (json, mut errors) = render(&loaded);
                let out = self.output(dir, m);
                let written = std::fs::create_dir_all(dir.join(OUT_DIR))
                    .and_then(|_| std::fs::write(&out, json));
                if let Err(e) = written {
                    errors.push(format!("{}: {e}", out.display()));
                }
                CompileOutput {
                    ok: errors.is_empty(),
                    log: String::new(),
                    errors,
                }
            }
        }
    }

    fn agent_notes(&self, m: &Manifest) -> String {
        format!(
            r##"Build a spreadsheet workbook from plain CSV files. OfficeLLM shows the workbook as a grid next to the chat, recalculates every formula each time a file is saved, and exports it to Excel (.xlsx).

Structure:
- `{main}`: `{{"title": "...", "sheets": [{{"name": "Budget", "file": "{SHEETS_DIR}/budget.csv"}}, ...]}}`. The order in `sheets` is the tab order; add, remove, rename or reorder sheets by editing this list. Sheet names must be unique and may not contain `\ / ? * [ ] :`.
- `{SHEETS_DIR}/name.csv`: one sheet per file, comma-separated, UTF-8, no blank line at the top. Row 1 of the file is row 1 of the sheet and the first field is column A, so the cell in line 4, third field is `C4`. Quote a field with `"` when it contains a comma, a quote (doubled as `""`) or a line break.
- Optional keys on a sheet entry: `"formats": {{"B": "#,##0", "C2:C50": "0.0%", "D": "dd/mm/yyyy"}}` (Excel number formats for a column, a cell or a range), `"widths": {{"A": 220}}` (column width in pixels, default {DEFAULT_WIDTH}), `"freeze": {{"rows": 1, "cols": 0}}` (header rows and columns that stay in place). Use `"styles": [{{"range": "A1:D1", "bold": true, "fill": "#fef3c7"}}]` for emphasis on header rows and totals; optional properties include `italic`, `color` and `align` (`left`, `center` or `right`). Use `"merges": ["A1:D1"]` for titles only, never inside a data table. Use `"charts": [{{"type": "bar", "title": "Monthly totals", "range": "A2:C8"}}]` to show comparisons (`bar`), trends (`line`) or shares (`pie`); the first column holds labels and the first row holds series names. Set `anchor`, `width` or `height` to override the chart placement or size.

- Use the optional `"filter": {{"range": "A1:D50", "hidden": {{"B": ["Đi lại", "Nhà cửa"]}}}}` to filter an A1 range whose first row is the header, with optional hidden display values grouped by column letter.

Cells:
- A field starting with `=` is a formula, written the Excel way in English: function names in English, `,` between arguments, `.` as the decimal point, e.g. `=SUM(B2:B10)`, `=IF(C2>=5,"Đạt","Chưa đạt")`, `=VLOOKUP(A2,Prices!A:B,2,FALSE)`. Refer to another sheet as `Name!A1`, or `'Name with spaces'!A1`.
- Write numbers plain (`1250000`, `0.15`, `12.5`) and control how they look with `formats`, not by typing separators or currency signs into the cell. Write dates as `YYYY-MM-DD`. Start a field with `'` to force text (e.g. `'0912345678` keeps the leading zero).
- Keep one table per sheet with a header row, one record per row and no merged or decorative cells; put totals and summaries below the data or on a separate sheet.
- Prefer formulas over typed-in results for anything derived (totals, averages, percentages, lookups) so the sheet stays correct when the user changes a number. Wrap lookups and divisions that may legitimately fail in `IFERROR(..., "")`.

The user can edit cells directly in the grid; those edits rewrite the same CSV files, so read a file again before changing it. Change only the cells you need to and keep the rest of each file exactly as it is. When you insert or delete a row or column, update every formula and every `formats`/`widths` key that refers to the cells that moved.

The user may select a range in the grid and send it with a message; the message then states the sheet, the range in A1 notation, the file and the cell contents, so change exactly that range. After every save OfficeLLM reports cells that evaluate to an error (`#DIV/0!`, `#NAME?`, `#REF!`, `#VALUE!`, `#N/A`, `#CIRC!`) with their address: fix them before you finish. Calculated values are written to `{OUT_DIR}/{OUT_FILE}`; read it to check a result, and do not edit it."##,
            main = m.main_file()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("officellm-sheets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(SHEETS_DIR)).unwrap();
        d
    }

    fn manifest() -> Manifest {
        Manifest {
            name: "Bảng tính".into(),
            kind: "sheets".into(),
            main: "book.json".into(),
            ..Default::default()
        }
    }

    fn built(d: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(d.join(OUT_DIR).join(OUT_FILE)).unwrap())
            .unwrap()
    }

    #[test]
    fn csv_round_trip() {
        let text = "\u{feff}a,\"b,1\",\"say \"\"hi\"\"\"\r\n,,\n\"two\nlines\",x,,\n";
        let rows = parse_csv(text, ',');
        assert_eq!(
            rows,
            vec![
                vec!["a".to_string(), "b,1".into(), "say \"hi\"".into()],
                vec![],
                vec!["two\nlines".into(), "x".into()],
            ]
        );
        assert_eq!(parse_csv(&write_csv(&rows), ','), rows);
        assert_eq!(parse_csv("a\tb\n", '\t'), vec![vec!["a", "b"]]);
    }

    #[test]
    fn column_names() {
        for (i, want) in [(0, "A"), (25, "Z"), (26, "AA"), (51, "AZ"), (702, "AAA")] {
            assert_eq!(column_name(i), want);
            assert_eq!(column_index(want), Some(i));
        }
        assert_eq!(column_index("A1"), None);
        assert_eq!(span("B", 10), Some((0, 9, 1, 1)));
        assert_eq!(span("B2:C4", 10), Some((1, 3, 1, 2)));
        assert_eq!(span("$C$3", 10), Some((2, 2, 2, 2)));
        assert_eq!(span("B20", 10), None);
        assert_eq!(span("B", 0), None);
    }

    #[test]
    fn source_filter() {
        let c = SheetsCompiler;
        for (p, want) in [
            ("book.json", true),
            ("sheets/chi.CSV", true),
            ("build/book.json", false),
            ("officellm.json", false),
            (".officellm/x.json", false),
            ("notes.md", false),
        ] {
            assert_eq!(c.is_source(Path::new(p)), want, "{p}");
        }
    }

    #[test]
    fn compiles_formulas_across_sheets() {
        let d = tmp("compile");
        std::fs::write(
            d.join("book.json"),
            r##"{"title":"Ngân sách","sheets":[
                {"name":"Chi","file":"sheets/chi.csv","formats":{"B":"#,##0"},"freeze":{"rows":1}},
                "sheets/thu.csv"]}"##,
        )
        .unwrap();
        std::fs::write(
            d.join("sheets/chi.csv"),
            "Khoản,Số tiền\nThuê nhà,5000000\nĂn uống,3000000\nTổng, =SUM(B2:B3)\nCòn lại,=thu!A1-B4\n",
        )
        .unwrap();
        std::fs::write(d.join("sheets/thu.csv"), "20000000\n").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let book = built(&d);
        assert_eq!(book["title"], "Ngân sách");
        let chi = &book["sheets"][0];
        assert_eq!(
            (chi["rows"].as_u64(), chi["cols"].as_u64()),
            (Some(5), Some(2))
        );
        assert_eq!(chi["values"][3][1], "8,000,000");
        assert_eq!(chi["values"][4][1], "12,000,000");
        assert_eq!(chi["inputs"][3][1], " =SUM(B2:B3)");
        assert_eq!(chi["kinds"][3], "sn");
        assert_eq!(chi["freeze"]["rows"], 1);
        assert_eq!(book["sheets"][1]["name"], "thu");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn builds_styles_merges_and_charts() {
        let d = tmp("layout");
        std::fs::write(
            d.join("book.json"),
            r##"{"sheets":[{"name":"Sales","file":"sheets/sales.csv",
                "formats":{"A2:A3":"0.0","B":"#,##0"},
                "styles":[{"range":"A1:C1","bold":true,"color":"#1f2937","fill":"#fef3c7"},
                          {"range":"B1","bold":false,"italic":true,"align":"right"},
                          {"range":"D5","align":"center"}],
                "merges":["D5:E6"],
                "charts":[{"type":"bar","title":"Sales totals","range":"A1:C3"},
                          {"type":"line","title":"Trend","range":"A1:B3","anchor":"$F$2","width":1400,"height":100}]}]}"##,
        )
        .unwrap();
        std::fs::write(
            d.join("sheets/sales.csv"),
            "Month,Sales,Returns\n1,1200,2\n2,=B2*2,n/a\n",
        )
        .unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let book = built(&d);
        let sheet = &book["sheets"][0];
        assert_eq!(sheet["rows"], 6);
        assert_eq!(sheet["cols"], 5);
        assert_eq!(sheet["formats"]["B"], "#,##0");
        assert_eq!(sheet["values"][2][1], "2,400");
        assert_eq!(
            sheet["styles"],
            serde_json::json!([
                {"at": [0, 0, 0, 2], "bold": true, "color": "#1f2937", "fill": "#fef3c7"},
                {"at": [0, 1, 0, 1], "bold": false, "italic": true, "align": "right"},
                {"at": [4, 3, 4, 3], "align": "center"}
            ])
        );
        assert_eq!(sheet["merges"], serde_json::json!([[4, 3, 5, 4]]));
        assert_eq!(
            sheet["charts"][0],
            serde_json::json!({
                "source": 0, "type": "bar", "title": "Sales totals", "anchor": [0, 4], "width": 480, "height": 300,
                "labels": ["1.0", "2.0"],
                "series": [{"name": "Sales", "values": [1200.0, 2400.0]}, {"name": "Returns", "values": [2.0, null]}]
            })
        );
        let line = &sheet["charts"][1];
        assert_eq!(line["anchor"], serde_json::json!([1, 5]));
        assert_eq!(line["width"], 1200);
        assert_eq!(line["height"], 160);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn layout_extends_below_data_and_charts_keep_gaps() {
        let d = tmp("layout-gaps");
        std::fs::write(
            d.join("book.json"),
            r#"{"sheets":[{"file":"sheets/data.csv",
                "styles":[{"range":"C8:D10","bold":true}],
                "merges":["A6:B7"],
                "charts":[{"type":"line","range":"A1:B5"}]}]}"#,
        )
        .unwrap();
        std::fs::write(
            d.join("sheets/data.csv"),
            "Label,Value\nOne,=2*3\nTwo,text\n\nThree,=B2+1\n",
        )
        .unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let book = built(&d);
        let sheet = &book["sheets"][0];
        assert_eq!(sheet["rows"], 10);
        assert_eq!(sheet["cols"], 4);
        assert_eq!(
            sheet["styles"],
            serde_json::json!([{"at":[7,2,9,3],"bold":true}])
        );
        assert_eq!(sheet["merges"], serde_json::json!([[5, 0, 6, 1]]));
        assert_eq!(sheet["values"][9], serde_json::json!([]));
        assert_eq!(
            sheet["charts"][0]["labels"],
            serde_json::json!(["One", "Two", "", "Three"])
        );
        assert_eq!(
            sheet["charts"][0]["series"][0]["values"],
            serde_json::json!([6.0, null, null, 7.0])
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn styles_extend_an_empty_sheet() {
        let d = tmp("empty-styles");
        std::fs::write(
            d.join("book.json"),
            r#"{"sheets":[{"file":"sheets/data.csv",
            "styles":[{"range":"C8:D10","bold":true}],"merges":["A6:B7"]}]}"#,
        )
        .unwrap();
        std::fs::write(d.join("sheets/data.csv"), "").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let book = built(&d);
        assert_eq!(book["sheets"][0]["rows"], 10);
        assert_eq!(book["sheets"][0]["cols"], 4);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn clears_colors_from_overlapping_styles() {
        let d = tmp("clear-colors");
        std::fs::write(
            d.join("book.json"),
            r##"{"sheets":[{"file":"sheets/data.csv",
            "styles":[{"range":"A1:B2","color":"#112233","fill":"#abcdef"},
                      {"range":"B2","color":"","fill":""}]}]}"##,
        )
        .unwrap();
        std::fs::write(d.join("sheets/data.csv"), "1,2\n3,4\n").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let loaded = load(&d, &manifest()).unwrap();
        let style = loaded.model.get_style_for_cell(0, 2, 2).unwrap();
        assert_eq!(style.font.color, Color::None);
        assert_eq!(style.fill.color, Color::None);
        assert_eq!(built(&d)["sheets"][0]["styles"][1]["color"], "");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skips_invalid_layout_entries() {
        let d = tmp("layout-errors");
        std::fs::write(
            d.join("book.json"),
            r##"{"sheets":[{"name":"Sales","file":"sheets/sales.csv",
                "styles":[{"range":"A1:A1048577","bold":true},{"range":"A1","color":"blue"},
                          {"range":"A1","fill":"#abcdefg"},{"range":"A1","italic":true}],
                "merges":["A0:B1","D1:E1","E1:F1"],
                "charts":[{"type":"scatter","range":"A1:B2"},{"type":"line","range":"A1:XFE2"},
                          {"type":"line","range":"A1:B2","anchor":"F"},
                          {"type":"pie","range":"A1:B2"}]}]}"##,
        )
        .unwrap();
        std::fs::write(d.join("sheets/sales.csv"), "Label,Value\nOne,1\n").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(!out.ok);
        assert_eq!(out.errors.len(), 8, "{:?}", out.errors);
        for key in [
            "A1048577", "blue", "#abcdefg", "A0:B1", "E1:F1", "scatter", "XFE2", "\"F\"",
        ] {
            assert!(out.errors.iter().any(|e| e.contains(key)), "{key}");
        }
        let book = built(&d);
        let sheet = &book["sheets"][0];
        assert_eq!(
            sheet["styles"],
            serde_json::json!([{"at": [0, 0, 0, 0], "italic": true}])
        );
        assert_eq!(sheet["merges"], serde_json::json!([[0, 3, 0, 4]]));
        assert_eq!(sheet["charts"].as_array().unwrap().len(), 1);
        assert_eq!(sheet["charts"][0]["type"], "pie");
        assert_eq!(sheet["charts"][0]["source"], 3);
        assert_eq!(sheet["values"][1][1], "1");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reports_broken_cells_and_missing_files() {
        let d = tmp("errors");
        std::fs::write(
            d.join("book.json"),
            r#"{"sheets":[{"name":"A","file":"sheets/a.csv"},{"name":"B","file":"sheets/none.csv"},{"name":"C","file":"../x.csv"}]}"#,
        )
        .unwrap();
        std::fs::write(d.join("sheets/a.csv"), "1,=A1/0,=NOPE(1)\n").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert!(!out.ok);
        let all = out.errors.join("\n");
        assert!(all.contains("A!B1: #DIV/0!"), "{all}");
        assert!(all.contains("A!C1: #NAME?"), "{all}");
        assert!(all.contains("sheets/none.csv"), "{all}");
        assert_eq!(out.errors.len(), 4, "{all}");
        assert_eq!(built(&d)["sheets"][0]["kinds"][0], "nee");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn empty_or_duplicate_books_fail() {
        let d = tmp("empty");
        std::fs::write(d.join("book.json"), r#"{"sheets":[]}"#).unwrap();
        assert!(!SheetsCompiler.compile(&d, &manifest()).ok);
        std::fs::write(d.join("sheets/a.csv"), "1\n").unwrap();
        std::fs::write(
            d.join("book.json"),
            r#"{"sheets":[{"name":"A","file":"sheets/a.csv"},{"name":"a","file":"sheets/a.csv"}]}"#,
        )
        .unwrap();
        assert!(!SheetsCompiler.compile(&d, &manifest()).ok);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bundled_templates_compile() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/templates");
        let mut seen = 0;
        for entry in std::fs::read_dir(&root).unwrap().flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            if !id.starts_with("sheets-") {
                continue;
            }
            let meta: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(entry.path().join("template.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(meta["kind"], "sheets", "{id}");
            assert_eq!(meta["main"], "book.json", "{id}");
            for locale in ["", "en"] {
                let d = tmp(&format!("{id}-{locale}"));
                crate::infrastructure::system::copy_dir(&entry.path().join("files"), &d).unwrap();
                let overlay = entry.path().join("locales").join(locale);
                if !locale.is_empty() && overlay.is_dir() {
                    crate::infrastructure::system::copy_dir(&overlay, &d).unwrap();
                }
                let out = SheetsCompiler.compile(&d, &manifest());
                assert!(out.ok, "{id} [{locale}]: {:?}", out.errors);
                let book = built(&d);
                assert!(!book["sheets"].as_array().unwrap().is_empty(), "{id}");
                let first = book["sheets"][0]["file"].as_str().unwrap().to_string();
                let head = std::fs::read_to_string(d.join(&first)).unwrap();
                let head = head.lines().next().unwrap_or_default().to_string();
                std::fs::write(d.join(&first), format!("{head}\n")).unwrap();
                let out = SheetsCompiler.compile(&d, &manifest());
                assert!(out.ok, "{id} [{locale}] emptied: {:?}", out.errors);
                let _ = std::fs::remove_dir_all(&d);
            }
            seen += 1;
        }
        assert!(seen >= 1);
    }

    #[test]
    fn merging_filled_cells_is_shown_and_reported() {
        let d = tmp("merge-filled");
        std::fs::write(
            d.join("book.json"),
            r#"{"sheets":[{"name":"A","file":"sheets/a.csv","merges":["A1:B1","A2:B2"]}]}"#,
        )
        .unwrap();
        std::fs::write(d.join("sheets/a.csv"), "x,y\nz\n").unwrap();
        let out = SheetsCompiler.compile(&d, &manifest());
        assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
        assert!(out.errors[0].contains("A1:B1"), "{:?}", out.errors);
        assert_eq!(
            built(&d)["sheets"][0]["merges"],
            serde_json::json!([[0, 0, 0, 1], [1, 0, 1, 1]])
        );
        std::fs::write(d.join("sheets/a.csv"), "x\nz\n").unwrap();
        assert!(SheetsCompiler.compile(&d, &manifest()).ok);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn xlsx_filter_round_trip() {
        use std::io::{Cursor, Read};

        fn worksheet(bytes: &[u8], path: &str) -> String {
            let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut xml = String::new();
            archive
                .by_name(path)
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            xml
        }

        let dir = tmp("xlsx-filter");
        std::fs::write(
            dir.join("book.json"),
            r#"{"sheets":[{"name":"Unfiltered","file":"sheets/plain.csv"},{"name":"Filtered","file":"sheets/filtered.csv",
                "merges":["A5:B5"],"filter":{"range":"A1:D4","hidden":{"B":["Đi lại","Nhà cửa"]}}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("sheets/plain.csv"), "Other\n1\n").unwrap();
        std::fs::write(
            dir.join("sheets/filtered.csv"),
            "Name,Category\nBus,Đi lại\n",
        )
        .unwrap();
        let manifest = manifest();
        let (_, defs) = read_book(&dir, &manifest).unwrap();
        let filter = serde_json::to_value(&defs[1]).unwrap();
        assert_eq!(filter["filter"]["hidden"]["B"][1], "Nhà cửa");

        let mut plain = Cursor::new(Vec::new());
        ironcalc::export::save_xlsx_to_writer(&load(&dir, &manifest).unwrap().model, &mut plain)
            .unwrap();
        let file = dir.join("out.xlsx");
        export_xlsx(&dir, &manifest, &file).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let unfiltered = "xl/worksheets/sheet1.xml";
        assert_eq!(
            worksheet(&bytes, unfiltered),
            worksheet(plain.get_ref(), unfiltered)
        );
        let xml = worksheet(&bytes, "xl/worksheets/sheet2.xml");
        let auto_filter = xml.find(r#"<autoFilter ref="A1:D4"/>"#).unwrap();
        assert!(xml.find("</sheetData>").unwrap() < auto_filter);
        assert!(auto_filter < xml.find("<mergeCells").unwrap());
        assert!(!xml.contains("filterColumn"));
        assert!(!xml.contains("hidden="));
        ironcalc::import::load_from_xlsx_bytes(&bytes, "book", LOCALE, TIMEZONE).unwrap();

        let imported = tmp("xlsx-filter-into");
        import(&imported, &manifest, &file).unwrap();
        let (_, defs) = read_book(&imported, &manifest).unwrap();
        assert!(defs[0].filter.is_none());
        let filter = defs[1].filter.as_ref().unwrap();
        assert_eq!(filter.range, "A1:D4");
        assert!(filter.hidden.is_empty());
        let json = serde_json::to_value(&defs).unwrap();
        assert!(json[0].get("filter").is_none());
        assert!(json[1]["filter"].get("hidden").is_none());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&imported);
    }

    #[test]
    fn reports_invalid_filter_range() {
        let dir = tmp("invalid-filter");
        std::fs::write(
            dir.join("book.json"),
            r#"{"sheets":[{"name":"Filtered","file":"sheets/filtered.csv","filter":{"range":"A1:XFE2"}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("sheets/filtered.csv"), "Name\nBus\n").unwrap();
        let result = SheetsCompiler.compile(&dir, &manifest());
        assert!(!result.ok);
        assert!(result.errors.contains(&tr!(
            "{}: vùng lọc \"{}\" không hợp lệ.",
            "{}: the filter range \"{}\" is not valid.",
            "Filtered",
            "A1:XFE2"
        )));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_and_imports_xlsx() {
        let d = tmp("xlsx");
        std::fs::write(
            d.join("book.json"),
            r##"{"title":"T","sheets":[{"name":"Điểm số","file":"sheets/diem.csv","formats":{"B":"0.0"},"widths":{"A":200},"freeze":{"rows":1},
                "merges":["A6:B6"],
                "styles":[{"range":"A6:B6","bold":true,"italic":true,"color":"#112233","fill":"#FFEEDD","align":"center"},
                          {"range":"A6","italic":false},
                          {"range":"C1:D2","fill":"#AABBCC"}]}]}"##,
        )
        .unwrap();
        std::fs::write(
            d.join("sheets/diem.csv"),
            "Tên,Điểm\n\"An, Nguyễn\",8.25\nBình,6\nTB,=AVERAGE(B2:B3)\n\nTổng kết\n",
        )
        .unwrap();
        let file = d.join("out.xlsx");
        export_xlsx(&d, &manifest(), &file).unwrap();
        assert!(std::fs::metadata(&file).unwrap().len() > 1000);
        let bytes = std::fs::read(&file).unwrap();
        let workbook =
            ironcalc::import::load_from_xlsx_bytes(&bytes, "book", LOCALE, TIMEZONE).unwrap();
        let model = Model::from_workbook(workbook, LOCALE).unwrap();
        let style = model.get_style_for_cell(0, 6, 1).unwrap();
        assert!(style.font.b);
        assert!(!style.font.i);
        assert_eq!(style.font.color, Color::Rgb("#112233".into()));
        assert_eq!(style.fill.color, Color::Rgb("#FFEEDD".into()));
        assert_eq!(
            style.alignment.unwrap().horizontal,
            HorizontalAlignment::Center
        );

        let e = tmp("xlsx-into");
        std::fs::write(
            e.join("book.json"),
            r#"{"title":"Mới","sheets":[{"name":"Sheet1","file":"sheets/sheet1.csv"}]}"#,
        )
        .unwrap();
        std::fs::write(e.join("sheets/sheet1.csv"), "").unwrap();
        let added = import(&e, &manifest(), &file).unwrap();
        assert_eq!(added, vec!["Điểm số"]);
        assert!(!e.join("sheets/sheet1.csv").exists());
        let rows = parse_csv(
            &std::fs::read_to_string(e.join("sheets/diem-so.csv")).unwrap(),
            ',',
        );
        assert_eq!(rows[1], vec!["An, Nguyễn", "8.25"]);
        assert_eq!(rows[3][1], "=AVERAGE(B2:B3)");
        let (title, defs) = read_book(&e, &manifest()).unwrap();
        assert_eq!(title, "Mới");
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].formats.get("B").map(String::as_str), Some("0.0"));
        assert_eq!(defs[0].widths.get("A"), Some(&200.0));
        assert_eq!(defs[0].freeze.rows, 1);
        assert_eq!(defs[0].merges, vec!["A6:B6"]);
        let heading = CellStyle {
            bold: Some(true),
            color: Some("#112233".into()),
            fill: Some("#FFEEDD".into()),
            align: Some("center".into()),
            ..Default::default()
        };
        assert_eq!(
            defs[0].styles,
            vec![
                StyleDef {
                    range: "C1:D2".into(),
                    style: CellStyle {
                        fill: Some("#AABBCC".into()),
                        ..Default::default()
                    },
                },
                StyleDef {
                    range: "A6".into(),
                    style: heading.clone(),
                },
                StyleDef {
                    range: "B6".into(),
                    style: CellStyle {
                        italic: Some(true),
                        ..heading
                    },
                },
            ]
        );
        assert!(SheetsCompiler.compile(&e, &manifest()).ok);
        assert_eq!(built(&e)["sheets"][0]["values"][3][1], "7.1");

        let csv = d.join("Thêm vào.csv");
        std::fs::write(&csv, "x,y\n1,2\n").unwrap();
        assert_eq!(import(&e, &manifest(), &csv).unwrap(), vec!["Thêm vào"]);
        assert_eq!(import(&e, &manifest(), &csv).unwrap(), vec!["Thêm vào 2"]);
        assert!(e.join("sheets/them-vao-2.csv").is_file());
        assert_eq!(read_book(&e, &manifest()).unwrap().1.len(), 3);
        assert!(import(&e, &manifest(), &d.join("book.json")).is_err());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&e);
    }

    #[test]
    fn imports_mixed_xlsx_number_formats() {
        let dir = tmp("xlsx-mixed-formats");
        std::fs::write(
            dir.join("book.json"),
            r#"{"sheets":[{"name":"Mixed","file":"sheets/mixed.csv","formats":{"A2:A3":"0.00","A4":"0%","A6":"0.00","A8":"0.00"}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("sheets/mixed.csv"), "Value\n1.2\n3.4\n0.5\n6\n7\n\n8\n")
            .unwrap();
        let file = dir.join("out.xlsx");
        export_xlsx(&dir, &manifest(), &file).unwrap();
        let sheets = workbook_sheets(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(
            sheets[0].def.formats,
            BTreeMap::from([
                ("A2:A3".into(), "0.00".into()),
                ("A4".into(), "0%".into()),
                ("A6".into(), "0.00".into()),
                ("A8".into(), "0.00".into()),
            ])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
