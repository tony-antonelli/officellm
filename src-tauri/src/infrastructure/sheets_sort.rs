use std::cmp::Ordering;
use std::path::Path;

use crate::domain::project::Manifest;
use crate::error::AppResult;
use crate::infrastructure::sheets::{
    column_index, column_keys, parse_csv, read_book, safe_rel, write_csv, Key,
};

pub fn sort_rows(
    dir: &Path,
    m: &Manifest,
    sheet: usize,
    col: usize,
    descending: bool,
    header_rows: usize,
) -> AppResult<()> {
    let (_, defs) = read_book(dir, m).map_err(|err| {
        tr!(
            "Không đọc được danh sách trang tính: {}",
            "Could not read the sheet list: {}",
            err
        )
    })?;
    let def = defs.get(sheet).ok_or_else(|| {
        tr!(
            "Chỉ số trang tính không hợp lệ: {}",
            "Invalid sheet index: {}",
            sheet
        )
    })?;
    if !safe_rel(&def.file) {
        return Err(tr!(
            "Đường dẫn trang tính không hợp lệ: {}",
            "Invalid sheet path: {}",
            def.file
        )
        .into());
    }
    let path = dir.join(&def.file);
    let text = std::fs::read_to_string(&path).map_err(|err| {
        tr!(
            "Không đọc được {}: {}",
            "Could not read {}: {}",
            def.file,
            err
        )
    })?;
    let mut rows = rows_with_blanks(text);
    let end = rows
        .iter()
        .rposition(|row| !row.is_empty())
        .map_or(0, |row| row + 1);
    if end.saturating_sub(header_rows) < 2 {
        return Ok(());
    }
    let keys = column_keys(dir, m, sheet, col)?;
    let order = sorted_rows(&keys, header_rows, end, descending);
    if order.iter().copied().eq(header_rows..end) {
        return Ok(());
    }
    let moved: Vec<_> = order
        .into_iter()
        .enumerate()
        .map(|(index, from)| {
            let mut row = std::mem::take(&mut rows[from]);
            let delta = (header_rows + index) as i64 - from as i64;
            if delta != 0 {
                for cell in &mut row {
                    if cell.trim_start().starts_with('=') {
                        *cell = shift_formula(cell, delta);
                    }
                }
            }
            row
        })
        .collect();
    for (target, row) in rows[header_rows..end].iter_mut().zip(moved) {
        *target = row;
    }
    std::fs::write(&path, write_csv(&rows)).map_err(|err| {
        tr!(
            "Không ghi được {}: {}",
            "Could not write {}: {}",
            def.file,
            err
        )
    })?;
    Ok(())
}

fn rows_with_blanks(mut text: String) -> Vec<Vec<String>> {
    let len = text.len();
    if !text.ends_with(['\r', '\n']) {
        text.push('\n');
    }
    text.push_str(".\n");
    let mut rows = parse_csv(&text, ',');
    if rows
        .last()
        .is_some_and(|row| row.len() == 1 && row[0] == ".")
    {
        rows.pop();
        rows
    } else {
        parse_csv(&text[..len], ',')
    }
}

fn sorted_rows(keys: &[Key], start: usize, end: usize, descending: bool) -> Vec<usize> {
    let lower: Vec<_> = keys
        .iter()
        .map(|key| match key {
            Key::Text(text) => text.to_lowercase(),
            _ => String::new(),
        })
        .collect();
    let mut order: Vec<_> = (start..end).collect();
    order.sort_by(|&left, &right| {
        let cmp = match (
            keys.get(left).unwrap_or(&Key::Empty),
            keys.get(right).unwrap_or(&Key::Empty),
        ) {
            (Key::Empty, Key::Empty) => return Ordering::Equal,
            (Key::Empty, _) => return Ordering::Greater,
            (_, Key::Empty) => return Ordering::Less,
            (Key::Number(left), Key::Number(right)) => left
                .partial_cmp(right)
                .unwrap_or_else(|| left.total_cmp(right)),
            (Key::Text(original_left), Key::Text(original_right)) => lower[left]
                .cmp(&lower[right])
                .then_with(|| original_left.cmp(original_right)),
            (Key::Bool(left), Key::Bool(right)) => left.cmp(right),
            (Key::Number(_), _) | (Key::Text(_), Key::Bool(_)) => Ordering::Less,
            _ => Ordering::Greater,
        };
        if descending {
            cmp.reverse()
        } else {
            cmp
        }
    });
    order
}

fn ident(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '$')
}

fn reference(text: &str) -> Option<(usize, usize, Option<i64>)> {
    let bytes = text.as_bytes();
    let start = usize::from(bytes.first() == Some(&b'$'));
    let col = start
        + bytes[start..]
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
    column_index(&text[start..col])?;
    let absolute = bytes.get(col) == Some(&b'$');
    let digits = col + usize::from(absolute);
    let end = digits
        + bytes[digits..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
    if text[end..].starts_with(ident) || text[end..].trim_start().starts_with(['(', '!']) {
        return None;
    }
    let row = text[digits..end]
        .parse::<i64>()
        .ok()
        .filter(|row| *row > 0)?;
    Some((end, digits, (!absolute).then_some(row)))
}

fn qualified_end(text: &str) -> usize {
    let first = text.trim_start();
    let Some((end, _, _)) = reference(first) else {
        return 0;
    };
    let after = &first[end..];
    if let Some(second) = after.trim_start().strip_prefix(':') {
        let second = second.trim_start();
        if let Some((end, _, _)) = reference(second) {
            return text.len() - second.len() + end;
        }
    }
    text.len() - after.len()
}

fn shift_formula(formula: &str, delta: i64) -> String {
    let mut out = String::with_capacity(formula.len());
    let mut pos = 0;
    while pos < formula.len() {
        let rest = &formula[pos..];
        let ch = rest.chars().next().unwrap();
        let mut end = ch.len_utf8();
        if matches!(ch, '"' | '\'') {
            let bytes = rest.as_bytes();
            while end < bytes.len() {
                end += 1;
                if bytes[end - 1] == ch as u8 {
                    if bytes.get(end) != Some(&(ch as u8)) {
                        break;
                    }
                    end += 1;
                }
            }
        } else if ch == '!' {
            end += qualified_end(&rest[end..]);
        } else if (ch == '$' || ch.is_ascii_alphabetic())
            && !formula[..pos].chars().next_back().is_some_and(ident)
        {
            if let Some((len, digits, row)) = reference(rest) {
                if let Some(row) = row {
                    if let Some(shifted) = row.checked_add(delta).filter(|shifted| *shifted > 0) {
                        out.push_str(&rest[..digits]);
                        out.push_str(&shifted.to_string());
                    } else {
                        out.push_str("#REF!");
                    }
                    pos += len;
                    continue;
                }
                end = len;
            }
        }
        out.push_str(&rest[..end]);
        pos += end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::sheets::SheetsCompiler;
    use crate::ports::DocumentCompiler;

    #[test]
    fn shifts_relative_rows() {
        assert_eq!(
            shift_formula("=A2+$B2+C$2+$D$2+a2:C2+A:A", 3),
            "=A5+$B5+C$2+$D$2+a5:C5+A:A"
        );
        assert_eq!(shift_formula("=$A1:B2+A$1", -1), "=#REF!:B1+A$1");
        assert_eq!(
            shift_formula(
                r#"=Name!A1:B2+'Q''1'!$A2 : B3+A1!C2+"A1""B2"+LOG10 (A2)+rate_A2+x.A2+1E10+A1_name"#,
                1,
            ),
            r#"=Name!A1:B2+'Q''1'!$A2 : B3+A1!C2+"A1""B2"+LOG10 (A3)+rate_A2+x.A2+1E10+A1_name"#,
        );
    }

    #[test]
    fn orders_keys_stably_with_empty_last() {
        let keys = [
            Key::Empty,
            Key::Text("a".into()),
            Key::Bool(true),
            Key::Number(10.0),
            Key::Text("B".into()),
            Key::Number(2.0),
            Key::Text("A".into()),
            Key::Bool(false),
            Key::Number(2.0),
            Key::Empty,
        ];
        assert_eq!(
            sorted_rows(&keys, 0, keys.len(), false),
            [5, 8, 3, 6, 1, 4, 7, 2, 0, 9]
        );
        assert_eq!(
            sorted_rows(&keys, 0, keys.len(), true),
            [2, 7, 4, 1, 6, 3, 5, 8, 0, 9]
        );
    }

    #[test]
    fn sorts_below_two_headers_with_mixed_keys() {
        let dir = std::env::temp_dir().join(format!(
            "officellm-sheets-sort-mixed-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sheets")).unwrap();
        let m = Manifest {
            name: "Sort".into(),
            kind: "sheets".into(),
            main: "book.json".into(),
            ..Default::default()
        };
        std::fs::write(dir.join("book.json"), r#"{"sheets":["sheets/data.csv"]}"#).unwrap();
        let path = dir.join("sheets/data.csv");
        let original = "Title\nKey,Amount,Double\n2,10,=B3*2\nz,20,=B4*2\n,30,=B5*2\n10,40,=B6*2\na,50,=B7*2\n";
        for (descending, keys, values) in [
            (
                false,
                ["2", "10", "a", "z", ""],
                ["20", "80", "100", "40", "60"],
            ),
            (
                true,
                ["z", "a", "10", "2", ""],
                ["40", "100", "80", "20", "60"],
            ),
        ] {
            std::fs::write(&path, original).unwrap();
            sort_rows(&dir, &m, 0, 0, descending, 2).unwrap();
            let out = SheetsCompiler.compile(&dir, &m);
            assert!(out.ok, "{:?}", out.errors);
            let book: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join("build/book.json")).unwrap(),
            )
            .unwrap();
            let rows = &book["sheets"][0]["values"];
            assert_eq!(rows[0][0], "Title");
            assert_eq!(rows[1], serde_json::json!(["Key", "Amount", "Double"]));
            for (i, (key, value)) in keys.into_iter().zip(values).enumerate() {
                assert_eq!(rows[i + 2][0], key);
                assert_eq!(rows[i + 2][2], value);
                assert_eq!(
                    book["sheets"][0]["inputs"][i + 2][2],
                    format!("=B{}*2", i + 3)
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sorts_csv_and_compiles_formulas() {
        let dir =
            std::env::temp_dir().join(format!("officellm-sheets-sort-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sheets")).unwrap();
        let m = Manifest {
            name: "Sort".into(),
            kind: "sheets".into(),
            main: "book.json".into(),
            ..Default::default()
        };
        std::fs::write(dir.join("book.json"), r#"{"sheets":["sheets/data.csv"]}"#).unwrap();
        let path = dir.join("sheets/data.csv");
        let original = "Item,Amount,Double\r\nFirst,=1+2,=B2*2\r\nSecond,2,=B3*2\r\nTotal,,=SUM(C2:C3)\r\n,\r\n\r\n";
        std::fs::write(&path, original).unwrap();
        sort_rows(&dir, &m, 0, 1, true, 1).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        sort_rows(&dir, &m, 0, 1, false, 1).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "Item,Amount,Double\nSecond,2,=B2*2\nFirst,=1+2,=B3*2\nTotal,,=SUM(C2:C3)\n\n\n"
        );
        let out = SheetsCompiler.compile(&dir, &m);
        assert!(out.ok, "{:?}", out.errors);
        let book: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("build/book.json")).unwrap())
                .unwrap();
        assert_eq!(book["sheets"][0]["values"][3][2], "10");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
