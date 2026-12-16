use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::slides::{escape, inline_assets};
use super::{reels_audio, reels_runtime};
use crate::domain::build::CompileOutput;
use crate::domain::project::Manifest;
use crate::error::{AppError, AppResult};
use crate::ports::DocumentCompiler;

pub const OUT_DIR: &str = "build";
const OUT_HTML: &str = "reel.html";
const OUT_MP4: &str = "reel.mp4";
const SOURCE_EXT: [&str; 13] = [
    "html", "css", "json", "js", "png", "jpg", "jpeg", "gif", "svg", "webp", "avif", "mp3", "wav",
];
const SFX_NAMES: [&str; 31] = [
    "whoosh",
    "swoosh",
    "swipe",
    "pop",
    "bubble",
    "water-drop",
    "click",
    "tick",
    "typing",
    "ding",
    "chime",
    "coin",
    "notification",
    "success",
    "error",
    "riser",
    "impact",
    "boom",
    "thud",
    "punch",
    "stamp",
    "glitch",
    "sparkle",
    "paper",
    "page-flip",
    "heartbeat",
    "camera-shutter",
    "zap",
    "braam",
    "hiss",
    "beep",
];
const SKIP_FILES: [&str; 2] = ["officellm.json", "skills-lock.json"];
const RUNTIME_JS: &str = include_str!("../../../resources/reels/runtime.js");
const THREE_JS: &str = include_str!("../../../resources/reels/lib/three.js");
const CHECK_JS: &str = r#"(() => {
  const stage = document.querySelector('.reel-stage').getBoundingClientRect();
  const out = [];
  const scene = [...document.querySelectorAll('.reel-scene')].find((s) => getComputedStyle(s).visibility !== 'hidden' && getComputedStyle(s).display !== 'none');
  if (!scene) return out;
  const walker = document.createTreeWalker(scene, NodeFilter.SHOW_TEXT);
  const seen = new Set();
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const text = n.textContent.trim();
    const el = n.parentElement;
    if (!text || !el || seen.has(el)) continue;
    seen.add(el);
    const cs = getComputedStyle(el);
    if (cs.visibility === 'hidden' || cs.display === 'none' || parseFloat(cs.opacity) === 0) continue;
    const b = el.getBoundingClientRect();
    if (!b.width || !b.height) continue;
    const short = text.slice(0, 60);
    const size = parseFloat(cs.fontSize);
    if (size < 28) out.push({ issue: 'small-text', text: short, size });
    if (b.left < stage.left - 2 || b.right > stage.right + 2 || b.top < stage.top - 2 || b.bottom > stage.bottom + 2) out.push({ issue: 'outside-frame', text: short });
    if (el.scrollWidth > el.clientWidth + 2 && cs.overflow !== 'visible') out.push({ issue: 'clipped', text: short });
    const fam = cs.fontFamily.split(',')[0].trim().replace(/["']/g, '');
    if (document.fonts && !['serif', 'sans-serif', 'monospace', 'system-ui', 'cursive'].includes(fam) && ![...document.fonts].some((f) => f.family.replace(/["']/g, '') === fam && f.status === 'loaded')) out.push({ issue: 'font-missing', text: short, font: fam });
  }
  return out;
})()"#;
const FONT_DIR: &str = "fonts";
const CDP_MAX_MESSAGE: usize = 512 << 20;
const GSAP_JS: &str = include_str!("../../../resources/reels/lib/gsap.min.js");
const HEAD_JS: &str = "window.Reel={scene:function(f){var s=document.currentScript;(window.__reelQueue=window.__reelQueue||[]).push([s&&s.closest('.reel-scene'),f]);}};";

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Scene {
    pub file: String,
    pub duration: f64,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Reel {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub theme: String,
    pub music: String,
    pub audio: Option<reels_audio::AudioSpec>,
    pub scenes: Vec<Scene>,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            file: String::new(),
            duration: 3.0,
        }
    }
}

impl Default for Reel {
    fn default() -> Self {
        Reel {
            title: String::new(),
            width: 1080,
            height: 1920,
            fps: 30,
            theme: "theme.css".into(),
            music: String::new(),
            audio: None,
            scenes: Vec::new(),
        }
    }
}

impl Reel {
    pub fn duration(&self) -> f64 {
        self.scenes.iter().map(|s| s.duration.max(0.1)).sum()
    }
}

#[derive(Default)]
pub struct ReelsCompiler;

fn safe_rel(rel: &str) -> bool {
    !rel.is_empty() && !rel.starts_with('/') && !rel.split(['/', '\\']).any(|p| p == "..")
}

pub fn read_reel(dir: &Path, m: &Manifest) -> Result<Reel, String> {
    let main = m.main_file();
    let text = std::fs::read_to_string(dir.join(main)).map_err(|e| format!("{main}: {e}"))?;
    let mut r: Reel = serde_json::from_str(&text).map_err(|e| format!("{main}: {e}"))?;
    r.width = r.width.clamp(64, 4096);
    r.height = r.height.clamp(64, 4096);
    r.fps = r.fps.clamp(1, 60);
    Ok(r)
}

pub fn bundle(dir: &Path, m: &Manifest) -> Result<(String, Reel, Vec<String>), String> {
    let reel = read_reel(dir, m)?;
    let mut errors = Vec::new();
    let theme = if safe_rel(&reel.theme) {
        std::fs::read_to_string(dir.join(&reel.theme)).unwrap_or_default()
    } else {
        String::new()
    };
    let mut body = String::new();
    for s in &reel.scenes {
        if !safe_rel(&s.file) {
            errors.push(format!("{}: invalid path", s.file));
            continue;
        }
        match std::fs::read_to_string(dir.join(&s.file)) {
            Ok(html) => body.push_str(&format!(
                "<div class=\"reel-scene\" data-file=\"{}\" data-duration=\"{}\">\n{}\n</div>\n",
                escape(&s.file),
                s.duration.max(0.1),
                inline_assets(dir, &html)
            )),
            Err(e) => errors.push(format!("{}: {e}", s.file)),
        }
    }
    if reel.scenes.is_empty() {
        errors.push("reel.json: no scenes".into());
    }
    let title = if reel.title.is_empty() {
        m.name.as_str()
    } else {
        reel.title.as_str()
    };
    let (w, h, fps) = (reel.width, reel.height, reel.fps);
    let all = format!("{theme}\n{body}");
    let fonts = font_faces(dir, &all);
    let libs = libraries(&all);
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\nhtml,body{{margin:0;padding:0;overflow:hidden;background:#000}}\n.reel-stage{{position:absolute;left:0;top:0;width:{w}px;height:{h}px;overflow:hidden;transform-origin:0 0;background:#000}}\n.reel-scene{{position:absolute;inset:0;overflow:hidden}}\n</style>\n<style>\n{fonts}{}\n</style>\n{libs}<script>window.__reelConfig={{width:{w},height:{h},fps:{fps}}};{HEAD_JS}</script>\n</head>\n<body>\n<div class=\"reel-stage\">\n{body}</div>\n<script>\n{RUNTIME_JS}\n</script>\n</body>\n</html>\n",
        escape(title),
        inline_assets(dir, &theme)
    );
    Ok((html, reel, errors))
}

impl DocumentCompiler for ReelsCompiler {
    fn kind(&self) -> &str {
        "reels"
    }

    fn label(&self) -> &str {
        "Reels, HTML video"
    }

    fn source_extensions(&self) -> &[&str] {
        &["json", "html", "css", "js"]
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
        dir.join(OUT_DIR).join(OUT_HTML)
    }

    fn compile(&self, dir: &Path, m: &Manifest) -> CompileOutput {
        match bundle(dir, m) {
            Err(e) => CompileOutput {
                ok: false,
                errors: vec![e],
                log: String::new(),
            },
            Ok((html, _, mut errors)) => {
                let out = self.output(dir, m);
                if let Err(e) = std::fs::create_dir_all(dir.join(OUT_DIR))
                    .and_then(|_| std::fs::write(&out, html))
                {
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
            r#"Build a short vertical video (a reel) in HTML/CSS/JS. OfficeLLM plays it next to the chat, refreshes it every time a file is saved, and exports it to MP4 (1080×1920, H.264) by capturing every frame.

Structure:
- `{main}`: `{{"title": "...", "width": 1080, "height": 1920, "fps": 30, "theme": "theme.css", "audio": {{...}}, "scenes": [{{"file": "scenes/01-hook.html", "duration": 3}}, ...]}}`. Scenes play in this order, each for `duration` seconds; add, remove, reorder or retime scenes by editing this list. Sound is described by `audio` (below).
- `theme.css`: the shared look (colours, fonts, layout). Put colour variables in `:root`.
- `scenes/NN-name.html`: one scene per file: markup, an optional `<style>`, and optionally `<script>Reel.scene(function (t, el, info) {{ ... }});</script>`. Do not write `<html>`, `<head>` or `<body>`. Each scene fills the whole 1080×1920 frame (`position:absolute; inset:0`).
- Put images and audio in `resources/` and use relative paths such as `resources/name.png`.

Animation rules (the export seeks to every frame in any order, so each frame must depend only on time):
- CSS `@keyframes` animations and transitions in a scene are paused and set to the scene's local time automatically; use `animation-delay` to stagger. Also usable: the CSS variables `--t` (seconds since the scene started) and `--p` (0→1 progress).
- `Reel.scene(fn)` is called with `t` (local seconds), the scene element, and `{{duration, progress, time}}`; draw the whole state for that `t` (set styles, text, canvas, SVG). Never use `requestAnimationFrame`, `setTimeout`, `setInterval`, `Date.now()` or `Math.random()` without a fixed seed for motion.
- Do not load fonts, scripts or images from the network. Keep text large (headlines ≥ 96px, body ≥ 48px) and inside a safe area of about 90px left/right, 220px top and 320px bottom, where phone apps place their buttons.
- Aim for 3–5 scenes of 2–5 seconds each: a hook in the first scene, one idea per scene, and a closing scene.

Style: if the project has `style.md`, it is the style guide the user picked (palette, fonts, layout, content slots, motion beats, audio). Follow it closely for every scene and for `theme.css` and `audio`; fit the user's content into its slots and never copy its example text. Its technique names map to this runtime: a "render(t)" or VideoScene scene is `Reel.scene(function (t, el, info) {{ ... }})`.

Fonts: the project's `fonts/` folder holds the web fonts it ships with (Vietnamese diacritics included); `fonts/fonts.css` lists their families. Write a listed family in CSS and OfficeLLM embeds it, nothing to import. Any other font may be missing on the export machine, so stick to the listed families plus a sans-serif fallback; never delete `fonts/`.

Libraries (write the name and OfficeLLM includes it, nothing to import): `THREE` (three.js, for 3D and WebGL shaders; create the renderer once in the scene script with `preserveDrawingBuffer: true` and render a frame inside `Reel.scene` for each `t`) and `gsap` (build a paused timeline once, then call `tl.seek(t)` inside `Reel.scene`). Canvas 2D, SVG and WebGL also work directly.

Self-check: while the reel is open, OfficeLLM captures 16 frames spread over the video into `build/frames/` (named `NN-<time>s.jpg`) and writes `build/check.json` listing text that is too small, clipped, outside the frame, or drawn with a missing font, per frame and scene. After writing or changing scenes, wait a few seconds, look at the frames and read `build/check.json`, then fix what is wrong (overlaps, empty frames, unreadable text, wrong colours) before saying you are done.

Audio (the `audio` object in `{main}`; times are seconds from the start of the whole video, all optional):
```json
"audio": {{
  "music": {{ "style": "upbeat" }},
  "sfx": [ {{ "name": "whoosh", "t": 3.0 }}, {{ "name": "pop", "t": 3.4 }} ],
  "voice": {{ "speaker": "Hải Đăng", "lines": [ {{ "t": 0.4, "text": "Giữa tháng, tiền bay mất." }}, {{ "t": 3.2, "text": "Đây là cách giữ lại." }} ] }}
}}
```
- `music.style`: `chill` (warm lofi/piano: everyday stories, feelings), `upbeat` (bright pop: numbers, tips, products), `tense` (drone + heartbeat: mystery, warnings, countdowns), `playful` (marimba: cartoons, kids, humour), `epic` (strings + war drums: trailers, launches), `retro-8bit` (pixel, CRT, old games), `piano`, `news`. Omit `music` for no music. Optional `gain` in dB (default −6, or −12 under a voice; the music ducks under the voice automatically).
- `sfx`: synthesized sound effects placed at `t`, synced to the motion they accompany (a scene change, a number landing, a pop-in). Names: {sfx}. Optional `gain` in dB (default −6). Use them sparingly: a few per scene at most.
- `voice`: always narrate the reel unless the user asks for no voice; the voice carries the message, the scenes show it. Narration should say what is on screen in natural spoken words, not read every label. One short sentence per line, starting exactly at `t`. Vietnamese is read at about 4.5 syllables per second and English at about 2.7 words per second; each line must finish before the next line's `t` and before the video ends, so retime scenes to fit the voice. Write text normally (`5 triệu`, `$4.99`, `12%`); add `"say": "..."` only when it must be read differently from how it is written.
- Vietnamese speakers (VieNeu): male `Hải Đăng` (default), `Thiện Minh` (storytelling, deep), `Xuân Vĩnh`, `Quốc Tuấn`; female `Trúc Ly`, `Ngọc Huyền`, `Đoan Trang`, `Mai Anh` (news). English speakers (Kokoro): female `af_heart` (US, default), `af_bella` (US), `bf_emma` (UK); male `am_michael` (US, deep), `am_fenrir` (US), `bm_george` (UK, storytelling). Omit `speaker` to pick by the language of the text. Without the local voices installed, OfficeLLM falls back to edge-tts (online).
- `musicOff`, `voiceOff`, `sfxOff` (booleans) are set by the user from the Audio menu to mute a part without deleting it; leave them as they are.
- The audio rebuilds by itself after every change; the picture is not re-rendered."#,
            main = m.main_file(),
            sfx = SFX_NAMES.join(", ")
        )
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub path: String,
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

pub fn mp4_path(dir: &Path) -> PathBuf {
    dir.join(OUT_DIR).join(OUT_MP4)
}

pub fn silent_path(dir: &Path) -> PathBuf {
    dir.join(OUT_DIR).join("reel.silent.mp4")
}

pub fn voice_sample(speaker: &str, text: &str) -> AppResult<PathBuf> {
    let tools = reels_runtime::locate();
    let (Some(ffmpeg), Some(chrome)) = (tools.ffmpeg, tools.chrome) else {
        return Err(err("ffmpeg, Chrome"));
    };
    let work = std::env::temp_dir().join(format!("officellm-sample-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(err)?;
    let result = (|| {
        let mut browser = Browser::launch(&chrome, &work.join("profile"))?;
        browser.attach()?;
        reels_audio::sample(&mut browser, speaker, text, &ffmpeg, &work)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

static ASSETS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn init_assets(root: PathBuf) {
    let _ = ASSETS.set(root);
}

fn styles_root() -> AppResult<PathBuf> {
    ASSETS
        .get()
        .map(|r| r.join("styles"))
        .ok_or_else(|| err("styles"))
}

fn font_faces(project: &Path, text: &str) -> String {
    let dir = project.join(FONT_DIR);
    let Ok(css) = std::fs::read_to_string(dir.join("fonts.css")) else {
        return String::new();
    };
    let lower = text.to_lowercase();
    let mut out = String::new();
    for block in css.split("@font-face").skip(1) {
        let Some(end) = block.find('}') else { continue };
        let block = &block[..=end];
        let family = block
            .split("font-family:")
            .nth(1)
            .and_then(|s| s.split(';').next())
            .map(|s| s.trim().trim_matches(['\'', '"']).to_string())
            .unwrap_or_default();
        if family.is_empty() || !lower.contains(&family.to_lowercase()) {
            continue;
        }
        let Some(file) = block
            .split("url(./")
            .nth(1)
            .and_then(|s| s.split(')').next())
        else {
            continue;
        };
        let Ok(bytes) = std::fs::read(dir.join(file)) else {
            continue;
        };
        let data = format!(
            "url(data:font/woff2;base64,{})",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        out.push_str("@font-face");
        out.push_str(&block.replace(&format!("url(./{file})"), &data));
        out.push('\n');
    }
    out
}

fn libraries(text: &str) -> String {
    let mut out = String::new();
    if text.contains("THREE") {
        out.push_str("<script>\n");
        out.push_str(THREE_JS);
        out.push_str("\n</script>\n");
    }
    if text.contains("gsap") {
        out.push_str("<script>\n");
        out.push_str(GSAP_JS);
        out.push_str("\n</script>\n");
    }
    out
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Style {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub blurb: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub technique: Vec<String>,
    #[serde(default)]
    pub thumb: String,
}

fn style_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn styles() -> AppResult<Vec<Style>> {
    let root = styles_root()?;
    let Ok(text) = std::fs::read_to_string(root.join("catalog.json")) else {
        return Ok(Vec::new());
    };
    let mut list: Vec<Style> = serde_json::from_str(&text).map_err(err)?;
    list.retain(|s| style_id_ok(&s.id));
    for s in &mut list {
        let thumb = root.join("thumbs").join(format!("{}.webp", s.id));
        s.thumb = if thumb.is_file() {
            thumb.to_string_lossy().to_string()
        } else {
            String::new()
        };
    }
    Ok(list)
}

pub const STYLE_FILE: &str = "style.md";

pub fn apply_style(dir: &Path, m: &Manifest, id: &str) -> AppResult<()> {
    if !style_id_ok(id) {
        return Err(err("style"));
    }
    let src = styles_root()?.join("guidance").join(format!("{id}.md"));
    std::fs::copy(&src, dir.join(STYLE_FILE)).map_err(err)?;
    let main = dir.join(m.main_file());
    let mut doc: Value =
        serde_json::from_str(&std::fs::read_to_string(&main).map_err(err)?).map_err(err)?;
    doc["style"] = json!(id);
    std::fs::write(
        &main,
        serde_json::to_string_pretty(&doc).map_err(err)? + "\n",
    )
    .map_err(err)?;
    Ok(())
}

pub fn track_path(dir: &Path) -> PathBuf {
    dir.join(OUT_DIR).join("reel.audio.m4a")
}

fn key_path(dir: &Path) -> PathBuf {
    dir.join(OUT_DIR).join("reel.audio.key")
}

fn audio_key(dir: &Path, m: &Manifest) -> String {
    use std::hash::{Hash, Hasher};
    let raw = std::fs::read_to_string(dir.join(m.main_file())).unwrap_or_default();
    let v: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let durations: Vec<Value> = v["scenes"]
        .as_array()
        .map(|a| a.iter().map(|s| s["duration"].clone()).collect())
        .unwrap_or_default();
    let mut music_stamp = String::new();
    if let Some(f) = v["music"].as_str().filter(|f| !f.is_empty()) {
        if let Ok(md) = std::fs::metadata(dir.join(f)) {
            music_stamp = format!("{:?}{}", md.modified().ok(), md.len());
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!(
        "{}|{}|{:?}|{music_stamp}|{}",
        v["audio"],
        v["music"],
        durations,
        reels_audio::engine_stamp()
    )
    .hash(&mut h);
    format!("{:016x}", h.finish())
}

static PREVIEW: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn preview_audio(dir: &Path, m: &Manifest) -> AppResult<Option<PathBuf>> {
    let _one_at_a_time = PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
    let key = audio_key(dir, m);
    let track = track_path(dir);
    if std::fs::read_to_string(key_path(dir)).ok().as_deref() == Some(key.as_str()) {
        return Ok(track.is_file().then_some(track));
    }
    let tools = reels_runtime::locate();
    let (Some(ffmpeg), Some(chrome)) = (tools.ffmpeg, tools.chrome) else {
        return Err(err("ffmpeg, Chrome"));
    };
    let reel = read_reel(dir, m).map_err(err)?;
    let work = std::env::temp_dir().join(format!("officellm-reel-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(err)?;
    let result = (|| {
        let mut browser = Browser::launch(&chrome, &work.join("profile"))?;
        browser.attach()?;
        let wav = reels_audio::render(&mut browser, dir, &reel, &ffmpeg, &work)?;
        if let Some(parent) = track.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        reels_audio::write_track(&ffmpeg, wav.as_deref(), reel.duration(), &track)?;
        std::fs::write(key_path(dir), &key).map_err(err)?;
        Ok(wav.map(|_| track.clone()))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

pub fn remix(dir: &Path, m: &Manifest, progress: &dyn Fn(ExportProgress)) -> AppResult<PathBuf> {
    let silent = silent_path(dir);
    if !silent.is_file() {
        return export(dir, m, progress);
    }
    let tools = reels_runtime::locate();
    let (Some(ffmpeg), Some(chrome)) = (tools.ffmpeg, tools.chrome) else {
        return Err(err("ffmpeg, Chrome"));
    };
    let reel = read_reel(dir, m).map_err(err)?;
    progress(ExportProgress {
        path: dir.to_string_lossy().to_string(),
        stage: "audio".into(),
        done: 0,
        total: 0,
    });
    let work = std::env::temp_dir().join(format!("officellm-reel-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(err)?;
    let result = (|| {
        let mut browser = Browser::launch(&chrome, &work.join("profile"))?;
        browser.attach()?;
        let out = mp4_path(dir);
        reels_audio::apply(
            &mut browser,
            dir,
            &reel,
            &ffmpeg,
            &work,
            &silent,
            &out,
            &track_path(dir),
        )?;
        let _ = std::fs::write(key_path(dir), audio_key(dir, m));
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

pub(crate) fn err(e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!("Xuất video lỗi: {}", "Video export failed: {}", e))
}

const FRAME_TRIES: u32 = 3;
const CHUNK_SECS: f64 = 20.0;

pub(crate) struct Browser {
    child: Child,
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next: u64,
    session: String,
    target: String,
    page: Option<(String, u32, u32)>,
    bin: PathBuf,
    profile: PathBuf,
    lives: u32,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Browser {
    pub(crate) fn launch(bin: &Path, profile: &Path) -> AppResult<Browser> {
        let mut child = Command::new(bin)
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--hide-scrollbars",
                "--mute-audio",
                "--force-device-scale-factor=1",
                "--allow-file-access-from-files",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(err)?;
        let stderr = child.stderr.take().ok_or_else(|| err("no stderr"))?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(at) = line.find("ws://") {
                    let _ = tx.send(line[at..].trim().to_string());
                }
            }
        });
        let url = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(u) => u,
            Err(_) => {
                let _ = child.kill();
                return Err(err("Chrome did not start"));
            }
        };
        let config = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(CDP_MAX_MESSAGE))
            .max_frame_size(Some(CDP_MAX_MESSAGE));
        let (ws, _) =
            tungstenite::client::connect_with_config(url.as_str(), Some(config), 3).map_err(err)?;
        Ok(Browser {
            child,
            ws,
            next: 0,
            session: String::new(),
            target: String::new(),
            page: None,
            bin: bin.to_path_buf(),
            profile: profile.to_path_buf(),
            lives: 0,
        })
    }

    pub(crate) fn revive(&mut self) -> AppResult<bool> {
        if self.eval("1").is_ok() {
            return Ok(false);
        }
        self.lives += 1;
        let profile = self.profile.with_extension(self.lives.to_string());
        let mut fresh = Browser::launch(&self.bin, &profile)?;
        fresh.attach()?;
        fresh.lives = self.lives;
        fresh.profile = self.profile.clone();
        std::mem::swap(self, &mut fresh);
        Ok(true)
    }

    fn call(&mut self, method: &str, params: Value) -> AppResult<Value> {
        self.next += 1;
        let id = self.next;
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if !self.session.is_empty() {
            msg["sessionId"] = json!(self.session);
        }
        self.ws
            .send(Message::Text(msg.to_string().into()))
            .map_err(err)?;
        loop {
            let m = self.ws.read().map_err(err)?;
            let Message::Text(text) = m else { continue };
            let v: Value = serde_json::from_str(&text).map_err(err)?;
            if v.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(e) = v.get("error") {
                return Err(err(format!("{method}: {e}")));
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    pub(crate) fn eval(&mut self, expr: &str) -> AppResult<Value> {
        let r = self.call(
            "Runtime.evaluate",
            json!({ "expression": expr, "awaitPromise": true, "returnByValue": true }),
        )?;
        if let Some(ex) = r.get("exceptionDetails") {
            return Err(err(ex));
        }
        Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    pub(crate) fn attach(&mut self) -> AppResult<()> {
        self.session.clear();
        let target = self.call("Target.createTarget", json!({ "url": "about:blank" }))?;
        let id = target["targetId"].as_str().unwrap_or_default().to_string();
        let att = self.call(
            "Target.attachToTarget",
            json!({ "targetId": id, "flatten": true }),
        )?;
        self.session = att["sessionId"].as_str().unwrap_or_default().to_string();
        self.target = id;
        Ok(())
    }

    fn close_target(&mut self) {
        if self.target.is_empty() {
            return;
        }
        let id = std::mem::take(&mut self.target);
        self.session.clear();
        let _ = self.call("Target.closeTarget", json!({ "targetId": id }));
    }

    fn reopen(&mut self) -> AppResult<()> {
        let Some((url, w, h)) = self.page.clone() else {
            return Err(err("no page to reopen"));
        };
        self.close_target();
        let alive = self.call("Browser.getVersion", json!({})).is_ok();
        if !alive {
            self.lives += 1;
            let profile = self.profile.with_extension(self.lives.to_string());
            let mut fresh = Browser::launch(&self.bin, &profile)?;
            fresh.lives = self.lives;
            fresh.profile = self.profile.clone();
            std::mem::swap(self, &mut fresh);
        }
        self.open(&url, w, h)
    }

    fn open(&mut self, url: &str, w: u32, h: u32) -> AppResult<()> {
        self.page = Some((url.to_string(), w, h));
        self.attach()?;
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": w, "height": h, "deviceScaleFactor": 1, "mobile": false }),
        )?;
        self.call("Page.enable", json!({}))?;
        self.call("Page.navigate", json!({ "url": url }))?;
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let ok = self
                .eval("document.readyState === 'complete' && !!window.__reel")
                .unwrap_or(Value::Bool(false));
            if ok == Value::Bool(true) {
                break;
            }
            if Instant::now() > until {
                return Err(err("the reel page did not load"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.eval("window.__reel.ready.then(() => true)")?;
        Ok(())
    }

    pub(crate) fn print_pdf(&mut self, url: &str, w: u32, h: u32) -> AppResult<Vec<u8>> {
        self.attach()?;
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": w, "height": h, "deviceScaleFactor": 1, "mobile": false }),
        )?;
        self.call("Page.enable", json!({}))?;
        self.call("Page.navigate", json!({ "url": url }))?;
        let until = Instant::now() + Duration::from_secs(30);
        while self
            .eval("document.readyState === 'complete'")
            .unwrap_or(Value::Bool(false))
            != Value::Bool(true)
        {
            if Instant::now() > until {
                return Err(err("the page did not load"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.eval("document.fonts.ready.then(() => Promise.all([...document.images].map((i) => i.decode().catch(() => {})))).then(() => true)")?;
        let r = self.call(
            "Page.printToPDF",
            json!({ "printBackground": true, "preferCSSPageSize": true, "marginTop": 0, "marginBottom": 0, "marginLeft": 0, "marginRight": 0 }),
        )?;
        base64::engine::general_purpose::STANDARD
            .decode(r["data"].as_str().unwrap_or_default())
            .map_err(err)
    }

    fn thumb(&mut self, t: f64, w: u32, h: u32, scale: f64) -> AppResult<Vec<u8>> {
        self.eval(&format!("window.__reel.seek({t}).then(() => true)"))?;
        let r = self.call(
            "Page.captureScreenshot",
            json!({ "format": "jpeg", "quality": 70, "clip": { "x": 0, "y": 0, "width": w, "height": h, "scale": scale } }),
        )?;
        base64::engine::general_purpose::STANDARD
            .decode(r["data"].as_str().unwrap_or_default())
            .map_err(err)
    }

    fn frame_retry(&mut self, t: f64) -> AppResult<Vec<u8>> {
        let mut last = None;
        for attempt in 0..FRAME_TRIES {
            if attempt > 0 {
                if let Err(e) = self.reopen() {
                    last = Some(e);
                    continue;
                }
            }
            match self.frame(t) {
                Ok(b) if !b.is_empty() => return Ok(b),
                Ok(_) => last = Some(err("empty frame")),
                Err(e) => last = Some(e),
            }
        }
        Err(err(tr!(
            "trình duyệt dựng hình bị ngắt ở giây {:.2} sau {} lần thử ({})",
            "the render browser stopped at {:.2}s after {} tries ({})",
            t,
            FRAME_TRIES,
            last.map(|e| e.to_string()).unwrap_or_default()
        )))
    }

    fn frame(&mut self, t: f64) -> AppResult<Vec<u8>> {
        self.eval(&format!("window.__reel.seek({t}).then(() => true)"))?;
        let r = self.call(
            "Page.captureScreenshot",
            json!({ "format": "jpeg", "quality": 92, "optimizeForSpeed": true }),
        )?;
        let data = r["data"].as_str().unwrap_or_default();
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(err)
    }
}

#[derive(Serialize, Clone)]
pub struct Thumb {
    pub t: f64,
    pub file: String,
}

pub(crate) fn page_url(work: &Path, html: &str) -> AppResult<String> {
    let page = work.join("reel.html");
    std::fs::write(&page, html).map_err(err)?;
    let raw = page
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    Ok(if raw.starts_with('/') {
        format!("file://{raw}")
    } else {
        format!("file:///{raw}")
    })
}

pub fn cover(dir: &Path) -> Option<String> {
    let root = dir.join(OUT_DIR).join("thumbs");
    let latest = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("done").is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())?;
    let mut frames: Vec<_> = std::fs::read_dir(&latest)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jpg"))
        .collect();
    frames.sort();
    frames
        .get(frames.len() / 3)
        .map(|p| p.to_string_lossy().to_string())
}

pub fn thumbs(dir: &Path, m: &Manifest) -> AppResult<Vec<Thumb>> {
    use std::hash::{Hash, Hasher};
    let (html, reel, _) = bundle(dir, m).map_err(err)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    html.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let root = dir.join(OUT_DIR).join("thumbs");
    let out = root.join(&key);
    let duration = reel.duration();
    let step = (duration / 40.0).max(0.5);
    let times: Vec<f64> = (0..)
        .map(|i| i as f64 * step + step / 2.0)
        .take_while(|t| *t < duration)
        .collect();
    let list = |out: &Path| {
        times
            .iter()
            .enumerate()
            .map(|(i, t)| Thumb {
                t: *t,
                file: out
                    .join(format!("{i:03}.jpg"))
                    .to_string_lossy()
                    .to_string(),
            })
            .collect::<Vec<_>>()
    };
    if out.join("done").is_file() {
        return Ok(list(&out));
    }
    let tools = reels_runtime::locate();
    let Some(chrome) = tools.chrome else {
        return Err(err("Chrome"));
    };
    let work = std::env::temp_dir().join(format!("officellm-thumbs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(err)?;
    let result = (|| {
        let url = page_url(&work, &html)?;
        let mut browser = Browser::launch(&chrome, &work.join("profile"))?;
        browser.open(&url, reel.width, reel.height)?;
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                if e.file_name() != key.as_str() {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        std::fs::create_dir_all(&out).map_err(err)?;
        let scale = 160.0 / reel.height as f64;
        for (i, t) in times.iter().enumerate() {
            let bytes = browser.thumb(*t, reel.width, reel.height, scale)?;
            std::fs::write(out.join(format!("{i:03}.jpg")), bytes).map_err(err)?;
        }
        let frames = dir.join(OUT_DIR).join("frames");
        let _ = std::fs::remove_dir_all(&frames);
        std::fs::create_dir_all(&frames).map_err(err)?;
        let mut report = Vec::new();
        let starts: Vec<(f64, f64)> = reel
            .scenes
            .iter()
            .scan(0.0, |acc, s| {
                let start = *acc;
                *acc += s.duration.max(0.1);
                Some((start, s.duration.max(0.1)))
            })
            .collect();
        for k in 0..16 {
            let t = duration * (k as f64 + 0.5) / 16.0;
            let bytes = browser.thumb(t, reel.width, reel.height, 0.5)?;
            let name = format!("{:02}-{t:.1}s.jpg", k + 1);
            std::fs::write(frames.join(&name), bytes).map_err(err)?;
            let scene = starts
                .iter()
                .position(|(s, d)| t >= *s && t < s + d)
                .unwrap_or(0);
            let issues = browser.eval(CHECK_JS).unwrap_or(Value::Null);
            if issues.as_array().is_some_and(|a| !a.is_empty()) {
                report.push(json!({
                    "frame": name,
                    "t": (t * 10.0).round() / 10.0,
                    "scene": reel.scenes.get(scene).map(|s| s.file.clone()),
                    "issues": issues,
                }));
            }
        }
        std::fs::write(
            dir.join(OUT_DIR).join("check.json"),
            serde_json::to_string_pretty(&json!({ "frames": "build/frames", "problems": report }))
                .map_err(err)?,
        )
        .map_err(err)?;
        std::fs::write(out.join("done"), "").map_err(err)?;
        Ok(list(&out))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

pub fn export(dir: &Path, m: &Manifest, progress: &dyn Fn(ExportProgress)) -> AppResult<PathBuf> {
    let path = dir.to_string_lossy().to_string();
    let step = |stage: &str, done: u64, total: u64| {
        progress(ExportProgress {
            path: path.clone(),
            stage: stage.into(),
            done,
            total,
        })
    };
    let tools = reels_runtime::locate();
    let (Some(ffmpeg), Some(chrome)) = (tools.ffmpeg, tools.chrome) else {
        return Err(AppError::msg(tr!(
            "Cần cài thêm công cụ dựng video (ffmpeg, Chrome) trước khi xuất.",
            "Install the video tools (ffmpeg, Chrome) before exporting."
        )));
    };
    step("bundle", 0, 0);
    let (html, reel, errors) = bundle(dir, m).map_err(err)?;
    if !errors.is_empty() {
        return Err(err(errors.join("; ")));
    }
    let work = std::env::temp_dir().join(format!("officellm-reel-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).map_err(err)?;
    let result = render(&work, &html, &reel, dir, &ffmpeg, &chrome, &step);
    let _ = std::fs::remove_dir_all(&work);
    if result.is_ok() {
        let _ = std::fs::write(key_path(dir), audio_key(dir, m));
    }
    result
}

fn render(
    work: &Path,
    html: &str,
    reel: &Reel,
    dir: &Path,
    ffmpeg: &Path,
    chrome: &Path,
    step: &dyn Fn(&str, u64, u64),
) -> AppResult<PathBuf> {
    let page = work.join("reel.html");
    std::fs::write(&page, html).map_err(err)?;
    let raw = page
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    let url = if raw.starts_with('/') {
        format!("file://{raw}")
    } else {
        format!("file:///{raw}")
    };
    let mut browser = Browser::launch(chrome, &work.join("profile"))?;
    browser.open(&url, reel.width, reel.height)?;
    std::fs::create_dir_all(dir.join(OUT_DIR)).map_err(err)?;
    let out = mp4_path(dir);
    let part = dir.join(OUT_DIR).join("reel.part.mp4");
    let fps = reel.fps;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-y", "-loglevel", "error", "-f", "image2pipe", "-framerate"])
        .arg(fps.to_string())
        .args(["-c:v", "mjpeg", "-i", "-"])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]);
    cmd.arg(&part)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut enc = cmd.spawn().map_err(err)?;
    let total = (reel.duration() * fps as f64).round().max(1.0) as u64;
    {
        let mut stdin = enc.stdin.take().ok_or_else(|| err("no stdin"))?;
        let mut last = Instant::now();
        let chunk = (CHUNK_SECS * fps as f64).round().max(1.0) as u64;
        for i in 0..total {
            if i > 0 && i % chunk == 0 {
                browser.reopen()?;
            }
            let bytes = browser.frame_retry(i as f64 / fps as f64)?;
            stdin.write_all(&bytes).map_err(err)?;
            if last.elapsed() > Duration::from_millis(200) {
                step("render", i, total);
                last = Instant::now();
            }
        }
    }
    step("encode", total, total);
    let res = enc.wait_with_output().map_err(err)?;
    if !res.status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(err(String::from_utf8_lossy(&res.stderr).trim().to_string()));
    }
    let silent = silent_path(dir);
    std::fs::rename(&part, &silent).map_err(err)?;
    step("audio", total, total);
    reels_audio::apply(
        &mut browser,
        dir,
        reel,
        ffmpeg,
        work,
        &silent,
        &out,
        &track_path(dir),
    )?;
    drop(browser);
    step("done", total, total);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            kind: "reels".into(),
            main: "reel.json".into(),
            name: "R".into(),
            ..Default::default()
        }
    }

    #[test]
    fn bundles_scenes_with_durations() {
        let d = std::env::temp_dir().join(format!("reels-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("scenes")).unwrap();
        std::fs::write(
            d.join("reel.json"),
            r#"{"scenes":[{"file":"scenes/a.html","duration":2},{"file":"scenes/b.html","duration":1.5}]}"#,
        )
        .unwrap();
        std::fs::write(d.join("scenes/a.html"), "<h1>A</h1>").unwrap();
        std::fs::write(d.join("scenes/b.html"), "<h1>B</h1>").unwrap();
        let (html, reel, errors) = bundle(&d, &manifest()).unwrap();
        assert!(errors.is_empty());
        assert_eq!(reel.duration(), 3.5);
        assert!(html.find("<h1>A</h1>").unwrap() < html.find("<h1>B</h1>").unwrap());
        assert!(html.contains("data-duration=\"1.5\""));
        assert!(html.contains("__reel"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rejects_paths_outside_project() {
        let d = std::env::temp_dir().join(format!("reels-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("reel.json"), r#"{"scenes":[{"file":"../x.html"}]}"#).unwrap();
        let (_, _, errors) = bundle(&d, &manifest()).unwrap();
        assert!(!errors.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore]
    fn checks_template_frames() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/resources/templates");
        let only = std::env::var("REELS_ONLY").unwrap_or_else(|_| "reels-".into());
        let out = std::env::temp_dir().join("reels-check");
        let mut ids: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(&only))
            .collect();
        ids.sort();
        for id in ids {
            let d = std::env::temp_dir().join(format!("reels-check-{}", uuid::Uuid::new_v4()));
            super::super::system::copy_dir(&root.join(&id).join("files"), &d).unwrap();
            thumbs(&d, &manifest()).unwrap();
            let dest = out.join(&id);
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::copy(d.join("build/check.json"), dest.join("check.json")).unwrap();
            for e in std::fs::read_dir(d.join("build/frames")).unwrap().flatten() {
                std::fs::copy(e.path(), dest.join(e.file_name())).unwrap();
            }
            eprintln!("{id}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    #[ignore]
    fn renders_thumbs() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../content/resources/templates/reels-top-danh-sach/files");
        let d = std::env::temp_dir().join(format!("reels-thumbs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("scenes")).unwrap();
        std::fs::copy(src.join("reel.json"), d.join("reel.json")).unwrap();
        std::fs::copy(src.join("theme.css"), d.join("theme.css")).unwrap();
        for e in std::fs::read_dir(src.join("scenes")).unwrap().flatten() {
            std::fs::copy(e.path(), d.join("scenes").join(e.file_name())).unwrap();
        }
        let start = Instant::now();
        let list = thumbs(&d, &manifest()).unwrap();
        eprintln!("{} thumbs in {:?}", list.len(), start.elapsed());
        assert!(list.len() > 5);
        assert!(std::fs::metadata(&list[3].file).unwrap().len() > 500);
        std::fs::copy(&list[3].file, std::env::temp_dir().join("reels-thumb.jpg")).unwrap();
        let again = Instant::now();
        thumbs(&d, &manifest()).unwrap();
        assert!(again.elapsed() < Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore]
    fn exports_templates_to_mp4() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/resources/templates");
        let mut ids: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| {
                n.starts_with(&std::env::var("REELS_ONLY").unwrap_or_else(|_| "reels-".into()))
            })
            .collect();
        ids.sort();
        assert!(!ids.is_empty());
        for id in ids {
            let src = root.join(&id).join("files");
            let d = std::env::temp_dir().join(format!("reels-export-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(d.join("scenes")).unwrap();
            std::fs::copy(src.join("reel.json"), d.join("reel.json")).unwrap();
            std::fs::copy(src.join("theme.css"), d.join("theme.css")).unwrap();
            for e in std::fs::read_dir(src.join("scenes")).unwrap().flatten() {
                std::fs::copy(e.path(), d.join("scenes").join(e.file_name())).unwrap();
            }
            if let Ok(fonts) = std::fs::read_dir(src.join(FONT_DIR)) {
                std::fs::create_dir_all(d.join(FONT_DIR)).unwrap();
                for e in fonts.flatten() {
                    std::fs::copy(e.path(), d.join(FONT_DIR).join(e.file_name())).unwrap();
                }
            }
            let out = export(&d, &manifest(), &|_| {}).unwrap();
            let size = std::fs::metadata(&out).unwrap().len();
            eprintln!("{id} {size}");
            assert!(size > 10_000, "{id}");
            std::fs::copy(&out, std::env::temp_dir().join(format!("{id}.mp4"))).unwrap();
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    #[ignore]
    fn exports_long_reel() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../content/resources/templates/reels-co-ban/files");
        let d = std::env::temp_dir().join(format!("reels-long-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("scenes")).unwrap();
        std::fs::copy(src.join("theme.css"), d.join("theme.css")).unwrap();
        for e in std::fs::read_dir(src.join("scenes")).unwrap().flatten() {
            std::fs::copy(e.path(), d.join("scenes").join(e.file_name())).unwrap();
        }
        let secs: f64 = std::env::var("REELS_LONG_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(180.0);
        let mut reel: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(src.join("reel.json")).unwrap()).unwrap();
        let scenes = reel["scenes"].as_array().unwrap().clone();
        let mut list = Vec::new();
        let mut total = 0.0;
        while total < secs {
            for s in &scenes {
                list.push(s.clone());
                total += s["duration"].as_f64().unwrap();
            }
        }
        reel["scenes"] = serde_json::Value::Array(list);
        std::fs::write(d.join("reel.json"), reel.to_string()).unwrap();
        let out = export(&d, &manifest(), &|_| {}).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 100_000);
        std::fs::copy(&out, std::env::temp_dir().join("reels-long.mp4")).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore]
    fn exports_voice_over() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../content/resources/templates/reels-co-ban/files");
        let d = std::env::temp_dir().join(format!("reels-voice-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("scenes")).unwrap();
        std::fs::copy(src.join("theme.css"), d.join("theme.css")).unwrap();
        for e in std::fs::read_dir(src.join("scenes")).unwrap().flatten() {
            std::fs::copy(e.path(), d.join("scenes").join(e.file_name())).unwrap();
        }
        let mut reel: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(src.join("reel.json")).unwrap()).unwrap();
        reel["audio"]["voice"] = serde_json::json!({
            "speaker": "edge:vi-VN-HoaiMyNeural",
            "lines": [
                { "t": 0.4, "text": "Bạn có biết điều này không?" },
                { "t": 3.2, "text": "Tám mươi bảy phần trăm người dùng đã thử." },
                { "t": 6.7, "text": "Theo dõi để xem thêm nhé!" }
            ]
        });
        std::fs::write(d.join("reel.json"), reel.to_string()).unwrap();
        let out = export(&d, &manifest(), &|_| {}).unwrap();
        std::fs::copy(&out, std::env::temp_dir().join("reels-voice.mp4")).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }
}
