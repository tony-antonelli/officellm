use base64::Engine;
use serde::Deserialize;
use std::path::{Path, PathBuf};

use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::ports::DocumentCompiler;

const OUT_DIR: &str = "build";
const OUT_FILE: &str = "deck.html";
const SOURCE_EXT: [&str; 10] = [
    "html", "css", "json", "png", "jpg", "jpeg", "gif", "svg", "webp", "avif",
];
const SKIP_FILES: [&str; 2] = ["officellm.json", "skills-lock.json"];
const INLINE_LIMIT: u64 = 8 * 1024 * 1024;
const RUNTIME_CSS: &str = include_str!("../../../resources/slides/runtime.css");
const SHELL_CSS: &str = include_str!("../../../resources/slides/shell.css");
const PLAYER_JS: &str = include_str!("../../../resources/slides/player.js");

#[derive(Deserialize, Default)]
#[serde(default)]
struct Deck {
    title: String,
    theme: String,
    slides: Vec<String>,
}

#[derive(Default)]
pub struct SlidesCompiler;

fn mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "avif" => "image/avif",
        _ => return None,
    })
}

fn is_relative(url: &str) -> bool {
    !(url.is_empty()
        || url.starts_with('#')
        || url.starts_with('/')
        || url.starts_with("data:")
        || url.contains("://"))
}

fn data_url(dir: &Path, rel: &str) -> Option<String> {
    let clean = rel.split(['?', '#']).next().unwrap_or(rel);
    let path = dir.join(clean);
    if !path.starts_with(dir) || path.components().any(|c| c.as_os_str() == "..") {
        return None;
    }
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let mime = mime(&ext)?;
    if std::fs::metadata(&path).ok()?.len() > INLINE_LIMIT {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn inline_assets(dir: &Path, html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    let markers = ["src=\"", "href=\"", "url(\"", "url('", "url("];
    loop {
        let found = markers
            .iter()
            .filter_map(|m| rest.find(m).map(|i| (i, *m)))
            .min_by_key(|(i, _)| *i);
        let Some((i, m)) = found else {
            out.push_str(rest);
            return out;
        };
        let start = i + m.len();
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let close = match m {
            "src=\"" | "href=\"" | "url(\"" => '"',
            "url('" => '\'',
            _ => ')',
        };
        let Some(end) = rest.find(close) else {
            continue;
        };
        let url = rest[..end].trim();
        match is_relative(url).then(|| data_url(dir, url)).flatten() {
            Some(d) => out.push_str(&d),
            None => out.push_str(&rest[..end]),
        }
        rest = &rest[end..];
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn read_deck(dir: &Path, m: &Manifest) -> Result<Deck, String> {
    let text = std::fs::read_to_string(dir.join(m.main_file()))
        .map_err(|e| format!("{}: {e}", m.main_file()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", m.main_file()))
}

pub fn bundle(dir: &Path, m: &Manifest) -> Result<(String, Vec<String>), String> {
    let deck = read_deck(dir, m)?;
    let mut errors = vec![];
    if deck.slides.is_empty() {
        errors.push(tr!(
            "{}: danh sách slides đang trống.",
            "{}: the slides list is empty.",
            m.main_file()
        ));
    }
    let theme = if deck.theme.is_empty() {
        String::new()
    } else {
        std::fs::read_to_string(dir.join(&deck.theme)).unwrap_or_else(|e| {
            errors.push(format!("{}: {e}", deck.theme));
            String::new()
        })
    };
    let mut frames = String::new();
    for rel in &deck.slides {
        match std::fs::read_to_string(dir.join(rel)) {
            Ok(html) => {
                if !html.contains("class=\"slide") {
                    errors.push(tr!(
                        "{}: thiếu thẻ <section class=\"slide\">.",
                        "{}: missing <section class=\"slide\">.",
                        rel
                    ));
                }
                frames.push_str(&format!(
                    "<div class=\"ol-frame\" data-file=\"{}\">\n{}\n</div>\n",
                    escape(rel),
                    inline_assets(dir, &html)
                ));
            }
            Err(e) => errors.push(format!("{rel}: {e}")),
        }
    }
    let title = if deck.title.is_empty() {
        &m.name
    } else {
        &deck.title
    };
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{}</title>\n<style>\n{SHELL_CSS}\n{RUNTIME_CSS}\n</style>\n<style>\n{}\n</style>\n</head>\n<body>\n{frames}<script>\n{PLAYER_JS}\n</script>\n</body>\n</html>\n",
        escape(title),
        inline_assets(dir, &theme)
    );
    Ok((html, errors))
}

impl DocumentCompiler for SlidesCompiler {
    fn kind(&self) -> &str {
        "slides"
    }

    fn label(&self) -> &str {
        "Slides, HTML"
    }

    fn source_extensions(&self) -> &[&str] {
        &["json", "html", "css"]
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
        match bundle(dir, m) {
            Err(e) => CompileOutput {
                ok: false,
                errors: vec![e],
                log: String::new(),
            },
            Ok((html, errors)) => {
                let out = self.output(dir, m);
                let written = std::fs::create_dir_all(dir.join(OUT_DIR))
                    .and_then(|_| std::fs::write(&out, html));
                let mut errors = errors;
                if let Err(e) = written {
                    errors.push(format!("{}: {e}", out.display()));
                }
                CompileOutput {
                    ok: errors.is_empty(),
                    log: errors.join("\n"),
                    errors,
                }
            }
        }
    }

    fn agent_notes(&self, m: &Manifest) -> String {
        format!(
            r#"Làm một bộ slide trình chiếu bằng HTML/CSS. OfficeLLM hiện slide bên cạnh khung chat, tự cập nhật mỗi khi một tệp được lưu, và trình chiếu toàn màn hình.

Cấu trúc:
- `{main}`: `{{"title": "...", "theme": "theme.css", "slides": ["slides/01-bia.html", ...]}}`. Thứ tự trong `slides` là thứ tự trình chiếu; thêm, bớt, đổi chỗ slide bằng cách sửa danh sách này.
- `theme.css`: giao diện chung (màu, chữ, bố cục). Đặt biến màu trong `:root` và dùng lại; sửa giao diện cả bộ ở đây thay vì sửa từng slide.
- `slides/NN-ten.html`: mỗi tệp một slide, gồm đúng một `<section class="slide">…</section>`, có thể kèm `<style>` riêng và `<aside class="notes">ghi chú người nói</aside>`. Không viết `<html>`, `<head>`, `<body>`.
- Ảnh đặt trong `resources/`, dùng đường dẫn tương đối `resources/ten.png`.

Khung slide cố định 1920×1080 px, nội dung tràn ra ngoài sẽ bị cắt: chữ to (tiêu đề ≥ 64px, nội dung ≥ 32px), mỗi slide một ý, tối đa khoảng 6 dòng gạch đầu dòng. Không dùng `<script>` (bị chặn); dùng HTML, CSS, SVG nội tuyến cho hình, biểu đồ và sơ đồ. Không tải phông hay ảnh từ mạng.

Hiệu ứng (OfficeLLM tự chạy, không cần viết keyframes):
- `data-anim="fade|rise|zoom|pop|slide-left|slide-right|draw|none"`: hiệu ứng xuất hiện khi vào slide; `data-delay="300"` (ms) để xuất hiện lần lượt, `data-duration="900"` (ms) để đổi tốc độ.
- `data-step` hoặc `data-step="2"`: phần tử chỉ hiện khi người trình bày bấm tiếp (theo số rồi theo thứ tự trong tệp); kết hợp được với `data-anim`.
- Có thể tự viết `@keyframes` và `animation` trong CSS cho hiệu ứng riêng.

Người dùng có thể chọn một phần tử hay khoanh một vùng trên slide rồi gửi kèm tin nhắn; khi đó tin nhắn ghi rõ slide số mấy, tệp nào và đoạn HTML của phần tử, hãy sửa đúng chỗ đó. OfficeLLM tự gói cả bộ thành `{OUT_DIR}/{OUT_FILE}` (một tệp HTML chạy độc lập) mỗi khi lưu; đừng sửa tệp này."#,
            main = m.main_file()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("officellm-slides-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("slides")).unwrap();
        std::fs::create_dir_all(d.join("resources")).unwrap();
        d
    }

    fn manifest() -> Manifest {
        Manifest {
            name: "Bộ slide".into(),
            kind: "slides".into(),
            main: "deck.json".into(),
            ..Default::default()
        }
    }

    #[test]
    fn source_filter() {
        let c = SlidesCompiler;
        for (p, want) in [
            ("deck.json", true),
            ("theme.css", true),
            ("slides/01.html", true),
            ("resources/a.PNG", true),
            ("build/deck.html", false),
            ("officellm.json", false),
            (".officellm/x.json", false),
            ("AGENTS.md", false),
        ] {
            assert_eq!(c.is_source(Path::new(p)), want, "{p}");
        }
    }

    #[test]
    fn bundles_slides_in_order_and_inlines_images() {
        let d = tmp("bundle");
        std::fs::write(
            d.join("deck.json"),
            r#"{"title":"T","theme":"theme.css","slides":["slides/02.html","slides/01.html"]}"#,
        )
        .unwrap();
        std::fs::write(
            d.join("theme.css"),
            ".slide{background:url(resources/a.png)}",
        )
        .unwrap();
        std::fs::write(
            d.join("slides/01.html"),
            r#"<section class="slide"><img src="resources/a.png"><a href="https://x.y">x</a></section>"#,
        )
        .unwrap();
        std::fs::write(
            d.join("slides/02.html"),
            r#"<section class="slide">B</section>"#,
        )
        .unwrap();
        std::fs::write(d.join("resources/a.png"), [137, 80, 78, 71]).unwrap();
        let out = SlidesCompiler.compile(&d, &manifest());
        assert!(out.ok, "{:?}", out.errors);
        let html = std::fs::read_to_string(d.join("build/deck.html")).unwrap();
        let b = html.find("data-file=\"slides/02.html\"").unwrap();
        let a = html.find("data-file=\"slides/01.html\"").unwrap();
        assert!(b < a);
        assert!(html.contains("<img src=\"data:image/png;base64,iVBORw==\">"));
        assert!(html.contains("url(data:image/png;base64,iVBORw==)"));
        assert!(html.contains("href=\"https://x.y\""));
        assert!(html.contains("<title>T</title>"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reports_missing_slides_and_bad_markup() {
        let d = tmp("errors");
        std::fs::write(
            d.join("deck.json"),
            r#"{"slides":["slides/x.html","slides/bad.html"]}"#,
        )
        .unwrap();
        std::fs::write(d.join("slides/bad.html"), "<div>no</div>").unwrap();
        let out = SlidesCompiler.compile(&d, &manifest());
        assert!(!out.ok);
        assert_eq!(out.errors.len(), 2, "{:?}", out.errors);
        assert!(out.errors[0].starts_with("slides/x.html"));
        let bad = SlidesCompiler.compile(
            &{
                std::fs::write(d.join("deck.json"), "{").unwrap();
                d.clone()
            },
            &manifest(),
        );
        assert!(!bad.ok && bad.errors[0].starts_with("deck.json"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
