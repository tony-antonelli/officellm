use chrono::Datelike;

use super::tex::{self, group, has, option, replace, replace_env};

const BLANK_ROWS: usize = 5;

fn take(s: &mut String, name: &str) -> String {
    let mut value = String::new();
    *s = replace(s, name, |t, at| {
        let (v, end) = group(t, at)?;
        value = v.trim().to_string();
        Some((String::new(), end))
    });
    value
}

fn today() -> String {
    let d = chrono::Local::now();
    let month = if d.month() < 3 {
        format!("0{}", d.month())
    } else {
        d.month().to_string()
    };
    format!("ngày {:02} tháng {month} năm {}", d.day(), d.year())
}

fn bold(s: &str) -> String {
    if s.trim().is_empty() {
        String::new()
    } else {
        format!("\\textbf{{{}}}", s.trim())
    }
}

fn table(class: &str, rows: &[(String, String)]) -> String {
    let body: Vec<String> = rows.iter().map(|(a, b)| format!("{a} & {b}")).collect();
    format!(
        "\n\n\\begin{{{class}}}\n\\begin{{tabular}}{{ll}}\n{}\n\\end{{tabular}}\n\\end{{{class}}}\n\n",
        body.join(" \\\\\n")
    )
}

fn centred(s: &str) -> String {
    format!("\n\n\\begin{{center}}\n{s}\n\\end{{center}}\n\n")
}

fn args<const N: usize>(s: &str, mut at: usize) -> Option<([String; N], usize)> {
    let mut out = std::array::from_fn(|_| String::new());
    for o in &mut out {
        let (g, next) = group(s, at)?;
        *o = g.trim().to_string();
        at = next;
    }
    Some((out, at))
}

pub fn used(preamble: &str) -> bool {
    tex::find(preamble, "documentclass", 0).is_some_and(|(_, at)| {
        let at = option(preamble, at).map_or(at, |(_, e)| e);
        group(preamble, at).is_some_and(|(c, _)| c.trim() == "nd30")
    })
}

pub fn rewrite(preamble: &mut String, body: &str) -> String {
    let mut body = body.to_string();
    let mut field = |name: &str| {
        let a = take(preamble, name);
        let b = take(&mut body, name);
        if b.is_empty() {
            a
        } else {
            b
        }
    };
    let parent = field("coquanchuquan");
    let office = field("coquan");
    let number = field("so");
    let number = replace(&number, "qquad", |_, at| Some(("~~~~~~".into(), at)));
    let place = field("diadanh");
    let date = field("ngay");
    let kind = field("tenloai");
    let subject = field("trichyeu");
    let date = if date.is_empty() || has(&date, "homnay") {
        today()
    } else {
        date
    };

    let mut rows = vec![];
    if parent.is_empty() {
        rows.push((bold(&office), bold("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM")));
        rows.push((String::new(), bold("Độc lập - Tự do - Hạnh phúc")));
    } else {
        rows.push((parent, bold("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM")));
        rows.push((bold(&office), bold("Độc lập - Tự do - Hạnh phúc")));
    }
    rows.push((
        format!("Số: {number}"),
        format!("\\textit{{{place}, {date}}}"),
    ));
    if kind.is_empty() && !subject.is_empty() {
        rows.push((format!("V/v {subject}"), String::new()));
    }
    let mut head = table("ollmhead", &rows);
    if !kind.is_empty() {
        head.push_str(&centred(&format!("{}\n\n{}", bold(&kind), bold(&subject))));
    }

    body = replace(&body, "daumuc", |_, end| Some((head.clone(), end)));
    body = replace(&body, "homnay", |_, end| Some((today(), end)));
    body = replace(&body, "kinhgui", |s, at| {
        let (to, end) = group(s, at)?;
        Some((centred(&format!("Kính gửi: {}", to.trim())), end))
    });
    body = replace(&body, "quyetdinh", |s, at| {
        let (t, end) = option(s, at).unwrap_or(("QUYẾT ĐỊNH:", at));
        let t = t.trim();
        let t = group(t, 0)
            .filter(|(_, e)| *e == t.len())
            .map_or(t, |(g, _)| g);
        Some((centred(&bold(t)), end))
    });
    let mut article = 0;
    body = replace(&body, "dieu", |s, at| {
        let (t, end) = group(s, at)?;
        article += 1;
        Some((
            format!("\n\n{}\n\n", bold(&format!("Điều {article}. {}", t.trim()))),
            end,
        ))
    });
    for name in ["muc", "tieumuc"] {
        body = replace(&body, name, |s, at| {
            let (t, end) = group(s, at)?;
            Some((format!("\n\n{}\n\n", bold(t)), end))
        });
    }
    body = replace_env(&body, "cancu", |t| {
        Some(
            t.split("\n\n")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| format!("\n\n\\textit{{{p}}}\n\n"))
                .collect(),
        )
    });
    body = replace(&body, "ketthuc", |s, at| {
        let ([to, title, name], end) = args::<3>(s, at)?;
        let mut rows = vec![("\\textbf{\\textit{Nơi nhận:}}".to_string(), bold(&title))];
        let mut from = 0;
        while let Some((_, after)) = tex::find(&to, "item", from) {
            let next = tex::find(&to, "item", after).map_or(to.len(), |(i, _)| i);
            rows.push((format!("- {}", to[after..next].trim()), String::new()));
            from = next;
        }
        while rows.len() <= BLANK_ROWS {
            rows.push(("~".into(), String::new()));
        }
        rows.push((String::new(), bold(&name)));
        Some((table("ollmsign", &rows), end))
    });
    body = replace(&body, "haichuky", |s, at| {
        let ([a, an, b, bn], end) = args::<4>(s, at)?;
        let mut rows = vec![(bold(&a), bold(&b))];
        rows.extend((0..BLANK_ROWS).map(|_| ("~".to_string(), String::new())));
        rows.push((bold(&an), bold(&bn)));
        Some((table("ollmhead", &rows), end))
    });
    body = replace(&body, "dongcham", |s, at| {
        Some((".".repeat(60), option(s, at).map_or(at, |(_, e)| e)))
    });
    body
}
