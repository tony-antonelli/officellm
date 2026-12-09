use serde_json::{json, Value};
use std::fs;
use std::path::Path;

use crate::domain::project::Manifest;
use crate::error::AppResult;

use super::sheets::{column_index, parse_csv, read_book, safe_rel, write_csv};

pub fn rename_sheet(dir: &Path, m: &Manifest, index: usize, name: &str) -> AppResult<()> {
    let (_, defs) = read_book(dir, m)?;
    let missing = || tr!("Không tìm thấy trang tính.", "Sheet not found.");
    let old = &defs.get(index).ok_or_else(missing)?.name;
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 31
        || name.contains(['\\', '/', '?', '*', '[', ']', ':'])
    {
        return Err(tr!(
            "Tên trang phải có từ 1 đến 31 ký tự và không chứa \\ / ? * [ ] :",
            "A sheet name must have 1 to 31 characters and cannot contain \\ / ? * [ ] :"
        )
        .into());
    }
    let folded = name.to_lowercase();
    if defs
        .iter()
        .enumerate()
        .any(|(i, def)| i != index && def.name.to_lowercase() == folded)
    {
        return Err(tr!(
            "Đã có trang trùng tên.",
            "Another sheet already has this name."
        )
        .into());
    }
    if old == name {
        return Ok(());
    }

    let path = dir.join(m.main_file());
    let mut book: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
    let entry = book
        .get_mut("sheets")
        .and_then(|sheets| sheets.get_mut(index))
        .ok_or_else(missing)?;
    if let Some(file) = entry.as_str() {
        *entry = json!({ "name": name, "file": file });
    } else if let Some(def) = entry.as_object_mut() {
        def.insert("name".into(), json!(name));
    } else {
        return Err(missing().into());
    }
    let mut text = serde_json::to_string_pretty(&book)?;
    text.push('\n');

    for def in &defs {
        if !safe_rel(&def.file) {
            continue;
        }
        let csv = dir.join(&def.file);
        let Ok(source) = fs::read_to_string(&csv) else {
            continue;
        };
        let mut rows = parse_csv(&source, ',');
        let mut changed = false;
        for cell in rows.iter_mut().flatten() {
            if let Some(next) = rewrite(cell, old, name) {
                *cell = next;
                changed = true;
            }
        }
        if changed {
            fs::write(csv, write_csv(&rows))?;
        }
    }
    fs::write(path, text)?;
    Ok(())
}

fn identifier(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.')
}

fn endpoint(text: &str) -> Option<((bool, bool), &str)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let cols = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let has_col = cols > 0;
    if has_col && column_index(&text[..cols]).is_none() {
        return None;
    }
    let rest = &text[cols..];
    let digits = if has_col {
        rest.strip_prefix('$').unwrap_or(rest)
    } else {
        rest
    };
    let rows = digits.bytes().take_while(u8::is_ascii_digit).count();
    let has_row = rows > 0;
    if has_row {
        if !(1..=1_048_576).contains(&digits[..rows].parse::<usize>().ok()?) {
            return None;
        }
    } else if !has_col || rest.starts_with('$') {
        return None;
    }
    let tail = &digits[rows..];
    if tail.starts_with(|ch| identifier(ch) || matches!(ch, '\'' | '$' | '(' | '[' | '!')) {
        return None;
    }
    Some(((has_col, has_row), tail))
}

fn is_reference(text: &str) -> bool {
    let Some((kind, tail)) = endpoint(text) else {
        return false;
    };
    kind == (true, true)
        || tail
            .strip_prefix(':')
            .and_then(endpoint)
            .is_some_and(|(right, _)| right == kind)
}

fn rewrite(formula: &str, old: &str, new: &str) -> Option<String> {
    if !formula.trim_start().starts_with('=') || !formula.contains('!') {
        return None;
    }
    let old = old.to_lowercase();
    let mut chars = formula.char_indices().peekable();
    let mut replacement = None;
    let mut out = String::new();
    let mut copied = 0;
    while let Some((start, ch)) = chars.next() {
        let end = if ch == '"' || ch == '\'' {
            let mut close = None;
            while let Some((at, next)) = chars.next() {
                if next == ch && chars.next_if(|&(_, peek)| peek == ch).is_none() {
                    close = Some(at);
                    break;
                }
            }
            let Some(close) = close else { break };
            if ch == '"' {
                continue;
            }
            close + 1
        } else if identifier(ch) {
            while chars.next_if(|&(_, next)| identifier(next)).is_some() {}
            if formula[..start].ends_with('\'') {
                continue;
            }
            chars.peek().map_or(formula.len(), |&(at, _)| at)
        } else {
            continue;
        };
        let Some(reference) = formula[end..].strip_prefix('!') else {
            continue;
        };
        let matches = if ch == '\'' {
            formula[start + 1..end - 1]
                .replace("''", "'")
                .to_lowercase()
                == old
        } else {
            formula[start..end].to_lowercase() == old
        };
        if !matches || !is_reference(reference) {
            continue;
        }
        let new = replacement.get_or_insert_with(|| {
            if new.starts_with(|ch: char| ch.is_ascii_digit())
                || !new
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
            {
                format!("'{}'", new.replace('\'', "''"))
            } else {
                new.to_owned()
            }
        });
        if &formula[start..end] != new.as_str() {
            out.push_str(&formula[copied..start]);
            out.push_str(new);
            copied = end;
        }
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&formula[copied..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::sheets::SheetsCompiler;
    use crate::ports::DocumentCompiler;

    #[test]
    fn rewrites_sheet_references() {
        for (formula, old, new, want) in [
            ("=Old!A1", "Old", "New_2", "=New_2!A1"),
            ("='Old tab'!A1", "Old tab", "New", "=New!A1"),
            ("='CHI TIÊU'!A1", "Chi tiêu", "Thu nhập", "='Thu nhập'!A1"),
            ("='Owner''s'!A1", "Owner's", "O'Brien", "='O''Brien'!A1"),
            (r#"='Say "Hi"'!A1"#, r#"Say "Hi""#, "New", "=New!A1"),
            ("=Old!A1", "Old", "2New", "='2New'!A1"),
            (
                "  =SUM(oLD!A:B,Old!$A$1:$B$2,'Old'!$3:5)",
                "Old",
                "New",
                "  =SUM(New!A:B,New!$A$1:$B$2,New!$3:5)",
            ),
            (
                r#"="Old!A1 ""Old!B2"" 'Old'!C3" & Old!D4"#,
                "Old",
                "New",
                r#"="Old!A1 ""Old!B2"" 'Old'!C3" & New!D4"#,
            ),
            (
                "=BeforeOld!A1+OldAfter!A1+Before.Old!A1+Before_Old!A1+'Before Old'!A1+Old!A1",
                "Old",
                "New",
                "=BeforeOld!A1+OldAfter!A1+Before.Old!A1+Before_Old!A1+'Before Old'!A1+New!A1",
            ),
        ] {
            assert_eq!(
                rewrite(formula, old, new).as_deref(),
                Some(want),
                "{formula}"
            );
        }
    }

    #[test]
    fn leaves_nonreferences_alone() {
        for formula in [
            "Old!A1",
            r#"="Old!A1""#,
            "=LongOld!A1+OldMore!A1+5Old!A1+.Old!A1+_Old!A1",
            "='Old!A1'!B1",
            "=Old!Name+Old!A1_name+Old!A+Old! A1",
            "=Old!LOG10(2)",
            "=Old!#REF!",
        ] {
            assert_eq!(rewrite(formula, "Old", "New"), None, "{formula}");
        }
    }

    #[test]
    fn renames_across_csvs_and_compiles() {
        let dir =
            std::env::temp_dir().join(format!("officellm-sheets-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sheets")).unwrap();
        let m = Manifest {
            name: "Book".into(),
            kind: "sheets".into(),
            main: "book.json".into(),
            ..Default::default()
        };
        let book = dir.join("book.json");
        let mut want = json!({
            "title": "Book",
            "extra": { "keep": true },
            "sheets": [
                "sheets/Old.csv",
                { "name": "First", "file": "sheets/first.csv", "extra": [1, 2] },
                { "name": "Second", "file": "sheets/second.csv", "freeze": { "rows": 1 } }
            ]
        });
        let original = serde_json::to_string(&want).unwrap();
        fs::write(&book, &original).unwrap();
        fs::write(dir.join("sheets/Old.csv"), "7\r\n").unwrap();
        fs::write(dir.join("sheets/first.csv"), "=Old!A1+1\n").unwrap();
        fs::write(dir.join("sheets/second.csv"), "=SUM('old'!$A$1:$A$1)\n").unwrap();

        for (index, name) in [(3, "New"), (0, " "), (0, "bad/name"), (0, "FIRST")] {
            assert!(rename_sheet(&dir, &m, index, name).is_err());
        }
        rename_sheet(&dir, &m, 0, " Old ").unwrap();
        assert_eq!(fs::read_to_string(&book).unwrap(), original);
        rename_sheet(&dir, &m, 0, "  New tab  ").unwrap();

        want["sheets"][0] = json!({ "name": "New tab", "file": "sheets/Old.csv" });
        assert_eq!(
            fs::read_to_string(&book).unwrap(),
            format!("{}\n", serde_json::to_string_pretty(&want).unwrap())
        );
        for (file, expected) in [
            ("Old.csv", "7\r\n"),
            ("first.csv", "='New tab'!A1+1\n"),
            ("second.csv", "=SUM('New tab'!$A$1:$A$1)\n"),
        ] {
            assert_eq!(
                fs::read_to_string(dir.join("sheets").join(file)).unwrap(),
                expected
            );
        }
        let out = SheetsCompiler.compile(&dir, &m);
        assert!(out.ok, "{:?}", out.errors);
        let built: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("build/book.json")).unwrap())
                .unwrap();
        assert_eq!(built["sheets"][1]["values"][0][0], "8");
        assert_eq!(built["sheets"][2]["values"][0][0], "7");
        let _ = fs::remove_dir_all(&dir);
    }
}
