use base64::Engine;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::ports::DocumentCompiler;

const OUT_DIR: &str = "build";
const OUT_FILE: &str = "deck.html";
const SOURCE_EXT: [&str; 14] = [
    "html", "css", "json", "png", "jpg", "jpeg", "gif", "svg", "webp", "avif", "mp4", "m4v", "mov",
    "webm",
];
const SKIP_FILES: [&str; 2] = ["officellm.json", "skills-lock.json"];
const INLINE_LIMIT: u64 = 8 * 1024 * 1024;
const RUNTIME_CSS: &str = include_str!("../../../resources/slides/runtime.css");
const SHELL_CSS: &str = include_str!("../../../resources/slides/shell.css");
const PLAYER_JS: &str = include_str!("../../../resources/slides/player.js");
const MOTION_JS: &str = include_str!("../../../resources/slides/motion.js");

#[derive(Deserialize, Default)]
#[serde(default)]
struct Deck {
    title: String,
    theme: String,
    slides: Vec<String>,
    hidden: Vec<String>,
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

pub(crate) fn asset_stamps(dir: &Path, files: &[String]) -> HashMap<String, String> {
    files
        .iter()
        .filter_map(|rel| {
            let path = super::history_store::safe_rel(dir, rel).ok()?;
            let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
            let at = meta
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis();
            Some((rel.clone(), format!("{at:x}-{:x}", meta.len())))
        })
        .collect()
}

pub(crate) fn inline_assets(dir: &Path, html: &str) -> String {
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

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn read_deck(dir: &Path, m: &Manifest) -> Result<Deck, String> {
    let text = std::fs::read_to_string(dir.join(m.main_file()))
        .map_err(|e| format!("{}: {e}", m.main_file()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", m.main_file()))
}

struct Pages {
    title: String,
    theme: String,
    frames: String,
    errors: Vec<String>,
}

fn assemble(dir: &Path, m: &Manifest) -> Result<Pages, String> {
    let deck = read_deck(dir, m)?;
    let mut errors = vec![];
    if deck.slides.is_empty() {
        errors.push(tr!(
            "{}: bộ slide chưa có slide nào.",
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
                if deck.hidden.contains(rel) {
                    continue;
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
        m.name.clone()
    } else {
        deck.title
    };
    Ok(Pages {
        title,
        theme: inline_assets(dir, &theme),
        frames,
        errors,
    })
}

const PRINT_CSS: &str = "html,body{margin:0;background:#fff}.ol-frame{position:relative;width:1920px;height:1080px;overflow:hidden;break-after:page}.ol-frame:last-child{break-after:auto}@page{size:1920px 1080px;margin:0}";

pub fn print_html(dir: &Path, m: &Manifest) -> Result<String, String> {
    let p = assemble(dir, m)?;
    if let Some(e) = p.errors.first() {
        return Err(e.clone());
    }
    if p.frames.is_empty() {
        return Err(tr!(
            "Mọi slide đang ẩn, chưa có gì để xuất.",
            "Every slide is hidden, so there is nothing to export."
        ));
    }
    Ok(format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\n{RUNTIME_CSS}\n</style>\n<style>\n{}\n</style>\n<style>{PRINT_CSS}</style>\n</head>\n<body class=\"ol-static\">\n{}</body>\n</html>\n",
        escape(&p.title),
        p.theme,
        p.frames
    ))
}

pub fn export_pdf(dir: &Path, m: &Manifest, dest: &Path) -> crate::error::AppResult<()> {
    use crate::error::AppError;
    let html = print_html(dir, m).map_err(AppError::msg)?;
    let chrome = super::reels_runtime::locate().chrome.ok_or_else(|| {
        AppError::msg(tr!(
            "Cần Google Chrome để xuất PDF. Hãy cài Chrome rồi thử lại.",
            "Google Chrome is needed to export a PDF. Install Chrome and try again."
        ))
    })?;
    let work = std::env::temp_dir().join(format!("officellm-slides-pdf-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(|e| AppError::msg(e.to_string()))?;
    let result = (|| {
        let url = super::reels::page_url(&work, &html)?;
        let mut browser = super::reels::Browser::launch(&chrome, &work.join("profile"))?;
        browser.print_pdf(&url, 1920, 1080)
    })();
    let _ = std::fs::remove_dir_all(&work);
    std::fs::write(dest, result?).map_err(|e| AppError::msg(e.to_string()))
}

pub fn bundle(dir: &Path, m: &Manifest) -> Result<(String, Vec<String>), String> {
    let Pages {
        title,
        theme,
        frames,
        errors,
    } = assemble(dir, m)?;
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{}</title>\n<style>\n{SHELL_CSS}\n{RUNTIME_CSS}\n</style>\n<style>\n{}\n</style>\n</head>\n<body>\n{frames}<script>\n{MOTION_JS}\n{PLAYER_JS}\n</script>\n</body>\n</html>\n",
        escape(&title),
        theme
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
            r#"Build a slide deck in HTML/CSS. OfficeLLM shows the slides next to the chat, refreshes them every time a file is saved, and presents them full screen.

Structure:
- `{main}`: `{{"title": "...", "theme": "theme.css", "slides": ["slides/01-cover.html", ...]}}`. The order in `slides` is the presentation order; add, remove or reorder slides by editing this list. An optional `"hidden": ["slides/05-backup.html"]` lists slides the user hid: they stay in `slides` but are skipped when presenting and in the PDF, HTML and shared link, and are marked hidden in PowerPoint. Keep this list when you edit `{main}`, change it only when the user asks to hide or show a slide, and update the path if you rename a hidden file. Slide numbers count hidden slides.
- `theme.css`: the shared look (colours, type, layout). Put colour variables in `:root` and reuse them; change the look of the whole deck here rather than slide by slide.
- `slides/NN-name.html`: one slide per file, containing exactly one `<section class="slide">…</section>`, optionally with its own `<style>` and `<aside class="notes">speaker notes</aside>`. Do not write `<html>`, `<head>` or `<body>`.
- Put images in `resources/` and use relative paths such as `resources/name.png`.
- Video: put the file in `resources/` (MP4 with H.264, or WebM) and write `<video src="resources/demo.mp4" style="width: 100%"></video>`. It plays by itself when the slide opens in Presenter, or when its `data-step` is reached; OfficeLLM draws the play, seek and volume bar over it, and K pauses and resumes it. Videos play with sound; add `data-muted` only when the user asks for a silent video, and `loop` when it should repeat. Do not use `muted`, `autoplay`, `controls`, `<iframe>` or online players such as YouTube. Videos play in Presenter only: they are not packed into the exported HTML, PDF or PowerPoint.
- If the project has a `layouts/` folder, each file in it is a ready-made slide for this theme (cover, agenda, section divider, bullets, two columns, image, key numbers, quote, timeline, table, bar chart, closing). To add a slide, copy the closest layout into `slides/`, add it to `slides` in `{main}` and change the text; keep its class names so `theme.css` styles it. To restyle the deck, change the variables at the end of `theme.css`.

Speaker notes: write the presenter's script inside `<aside class="notes">…</aside>` as plain text (one line per paragraph, no HTML tags). Wrap each whole sentence or chunk that the presenter reads at one click/step in `==…==`, for example `==Revenue grew 30% year over year.==`. Use one `==…==` segment per click/step, keep each segment on one line, and do not nest markers or highlight only a single keyword or a person's name. On the QR phone remote, the first segment is highlighted as soon as the slide opens and each Next moves the highlight to the next segment; OfficeLLM also renders the segments highlighted in Presenter.

The slide frame is fixed at 1920×1080 px and anything that overflows is clipped: use large type (titles ≥ 64px, body ≥ 32px), one idea per slide, at most about 6 bullet lines. `<script>` is blocked; use HTML, CSS and inline SVG for pictures, charts and diagrams. Do not load fonts or images from the network.

Animation (OfficeLLM runs it, no keyframes needed). The effects are the PowerPoint entrance effects, so the preview, the exported HTML and the PowerPoint file play the same thing:
- `data-anim="appear|fade|float-in|fly-in|zoom|wipe|none"`: entrance effect when the slide opens. `float-in` rises a short distance while fading in, `fly-in` enters from outside the slide, `zoom` grows from the centre, `wipe` reveals from one side.
- `data-from="bottom|top|left|right"`: direction for `float-in` (bottom or top), `fly-in` and `wipe`.
- `data-delay="300"` (ms) to stagger elements, `data-duration="900"` (ms) to change the speed.
- `data-step` or `data-step="2"`: the element appears only when the presenter advances (by number, then by order in the file); combines with `data-anim`, and animated elements inside it play on the same click.
- `data-transition="fade|slide|zoom|wipe|none"` on the `.slide` sets the transition into that slide.
- Put `data-anim` on the block that should move as one piece (a card, a list item, a heading). Custom `@keyframes` still play in the preview but do not carry over to PowerPoint.

The user can edit a slide directly on the canvas. The first move, resize or deletion on a slide pins every top-level element of that `.slide` to an absolute box (inline `position: absolute; left; top; width; height`) and marks the slide with `data-canvas`; later moves change `left`/`top` and resizes change `width`/`height`. Nested elements moved with Alt or Cmd get an inline `translate`. Text edits change the file itself. On a `data-canvas` slide, keep these inline boxes when you change other things and place new elements the same way; remove them only if the user asks you to re-lay out the slide.

The user can export the deck to an editable PowerPoint file. Each top-level element of the slide, and each animated element, becomes one PowerPoint group made of native text boxes, shapes and pictures at its rendered position, with the animation on that group. Prefer real text, CSS boxes, gradients and inline SVG; `clip-path`, `filter`, `mask` and `backdrop-filter` are not carried over.

The user may select an element or mark a region on a slide and send it with a message; the message then states the slide number, the file and the element's HTML, so change exactly that spot. On every save OfficeLLM packs the whole deck into `{OUT_DIR}/{OUT_FILE}` (a single self-contained HTML file); do not edit that file."#,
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
    fn leaves_hidden_slides_out_of_the_presentation() {
        let d = tmp("hidden");
        let deck = |hidden: &str| {
            let text =
                format!(r#"{{"slides":["slides/01.html","slides/02.html"],"hidden":{hidden}}}"#);
            std::fs::write(d.join("deck.json"), text).unwrap();
        };
        std::fs::write(
            d.join("slides/01.html"),
            r#"<section class="slide">Open</section>"#,
        )
        .unwrap();
        std::fs::write(
            d.join("slides/02.html"),
            r#"<section class="slide">Secret</section>"#,
        )
        .unwrap();
        deck(r#"["slides/02.html"]"#);
        let (html, errors) = bundle(&d, &manifest()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(
            html.contains("Open") && !html.contains("Secret") && !html.contains("slides/02.html")
        );
        assert!(!print_html(&d, &manifest()).unwrap().contains("Secret"));
        deck(r#"["slides/01.html","slides/02.html"]"#);
        assert!(bundle(&d, &manifest()).unwrap().1.is_empty());
        assert!(print_html(&d, &manifest()).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stamps_only_files_inside_the_project() {
        let dir = std::env::temp_dir().join(format!("officellm-stamp-{}", crate::shared::new_id()));
        std::fs::create_dir_all(dir.join("img")).unwrap();
        std::fs::write(dir.join("img/a.png"), "x").unwrap();
        let ask: Vec<String> = ["img/a.png", "img/late.png", "../x.png", "/etc/hosts", "img"]
            .map(String::from)
            .to_vec();
        let first = asset_stamps(&dir, &ask);
        assert_eq!(first.len(), 1);
        std::fs::write(dir.join("img/a.png"), "longer").unwrap();
        std::fs::write(dir.join("img/late.png"), "y").unwrap();
        let second = asset_stamps(&dir, &ask);
        assert_eq!(second.len(), 2);
        assert_ne!(first["img/a.png"], second["img/a.png"]);
        std::fs::remove_dir_all(&dir).unwrap();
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
