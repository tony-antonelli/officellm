const PAGE_MARKS: [&str; 2] = ["## Page ", "## Trang "];

pub fn fold_char(c: char) -> char {
    match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ'
        | 'ẫ' | 'ậ' => 'a',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở'
        | 'ỡ' | 'ợ' => 'o',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'đ' => 'd',
        c => c,
    }
}

pub fn fold(s: &str) -> String {
    s.to_lowercase().chars().map(fold_char).collect()
}

pub fn page_of(line: &str) -> Option<usize> {
    PAGE_MARKS
        .iter()
        .find_map(|m| line.strip_prefix(m))?
        .trim()
        .parse()
        .ok()
}

pub fn page_range(text: &str, from: usize, to: usize) -> String {
    let mut page = None;
    let mut out = String::new();
    for line in text.lines() {
        page = page_of(line).or(page);
        if page.is_some_and(|p| p >= from && p <= to) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese_marks() {
        assert_eq!(fold("Đường Hồ Chí Minh"), "duong ho chi minh");
    }

    #[test]
    fn reads_page_marks() {
        assert_eq!(page_of("## Page 12"), Some(12));
        assert_eq!(page_of("## Trang 3 "), Some(3));
        assert_eq!(page_of("Page 3"), None);
    }

    #[test]
    fn slices_page_ranges() {
        let t = "intro\n## Page 1\na\n## Page 2\nb\n## Page 3\nc\n";
        assert_eq!(page_range(t, 2, 3), "## Page 2\nb\n## Page 3\nc\n");
        assert_eq!(page_range(t, 5, 6), "");
    }
}
