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

use super::reels_runtime;
use super::slides::{escape, inline_assets};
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
const SKIP_FILES: [&str; 2] = ["officellm.json", "skills-lock.json"];
const RUNTIME_JS: &str = include_str!("../../../resources/reels/runtime.js");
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
    let html = format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\nhtml,body{{margin:0;padding:0;overflow:hidden;background:#000}}\n.reel-stage{{position:absolute;left:0;top:0;width:{w}px;height:{h}px;overflow:hidden;transform-origin:0 0;background:#000}}\n.reel-scene{{position:absolute;inset:0;overflow:hidden}}\n</style>\n<style>\n{}\n</style>\n<script>window.__reelConfig={{width:{w},height:{h},fps:{fps}}};{HEAD_JS}</script>\n</head>\n<body>\n<div class=\"reel-stage\">\n{body}</div>\n<script>\n{RUNTIME_JS}\n</script>\n</body>\n</html>\n",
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
- `{main}`: `{{"title": "...", "width": 1080, "height": 1920, "fps": 30, "theme": "theme.css", "music": "", "scenes": [{{"file": "scenes/01-hook.html", "duration": 3}}, ...]}}`. Scenes play in this order, each for `duration` seconds; add, remove, reorder or retime scenes by editing this list. `music` may name an audio file in `resources/` (mp3 or wav); leave it empty for a silent video.
- `theme.css`: the shared look (colours, fonts, layout). Put colour variables in `:root`.
- `scenes/NN-name.html`: one scene per file: markup, an optional `<style>`, and optionally `<script>Reel.scene(function (t, el, info) {{ ... }});</script>`. Do not write `<html>`, `<head>` or `<body>`. Each scene fills the whole 1080×1920 frame (`position:absolute; inset:0`).
- Put images and audio in `resources/` and use relative paths such as `resources/name.png`.

Animation rules (the export seeks to every frame in any order, so each frame must depend only on time):
- CSS `@keyframes` animations and transitions in a scene are paused and set to the scene's local time automatically; use `animation-delay` to stagger. Also usable: the CSS variables `--t` (seconds since the scene started) and `--p` (0→1 progress).
- `Reel.scene(fn)` is called with `t` (local seconds), the scene element, and `{{duration, progress, time}}`; draw the whole state for that `t` (set styles, text, canvas, SVG). Never use `requestAnimationFrame`, `setTimeout`, `setInterval`, `Date.now()` or `Math.random()` without a fixed seed for motion.
- Do not load fonts, scripts or images from the network. Keep text large (headlines ≥ 96px, body ≥ 48px) and inside a safe area of about 90px left/right, 220px top and 320px bottom, where phone apps place their buttons.
- Aim for 3–5 scenes of 2–5 seconds each: a hook in the first scene, one idea per scene, and a closing scene."#,
            main = m.main_file()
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

fn err(e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!("Xuất video lỗi: {}", "Video export failed: {}", e))
}

struct Browser {
    child: Child,
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next: u64,
    session: String,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Browser {
    fn launch(bin: &Path, profile: &Path) -> AppResult<Browser> {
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
        let (ws, _) = tungstenite::connect(url.as_str()).map_err(err)?;
        Ok(Browser {
            child,
            ws,
            next: 0,
            session: String::new(),
        })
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

    fn eval(&mut self, expr: &str) -> AppResult<Value> {
        let r = self.call(
            "Runtime.evaluate",
            json!({ "expression": expr, "awaitPromise": true, "returnByValue": true }),
        )?;
        if let Some(ex) = r.get("exceptionDetails") {
            return Err(err(ex));
        }
        Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    fn open(&mut self, url: &str, w: u32, h: u32) -> AppResult<()> {
        let target = self.call("Target.createTarget", json!({ "url": "about:blank" }))?;
        let id = target["targetId"].as_str().unwrap_or_default().to_string();
        let att = self.call(
            "Target.attachToTarget",
            json!({ "targetId": id, "flatten": true }),
        )?;
        self.session = att["sessionId"].as_str().unwrap_or_default().to_string();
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
        .args(["-c:v", "mjpeg", "-i", "-"]);
    let music = (!reel.music.is_empty() && safe_rel(&reel.music))
        .then(|| dir.join(&reel.music))
        .filter(|p| p.is_file());
    if let Some(mu) = &music {
        cmd.arg("-i").arg(mu);
    }
    cmd.args([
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
    if music.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "160k", "-shortest"]);
    }
    cmd.arg(&part)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut enc = cmd.spawn().map_err(err)?;
    let total = (reel.duration() * fps as f64).round().max(1.0) as u64;
    {
        let mut stdin = enc.stdin.take().ok_or_else(|| err("no stdin"))?;
        let mut last = Instant::now();
        for i in 0..total {
            let bytes = browser.frame(i as f64 / fps as f64)?;
            stdin.write_all(&bytes).map_err(err)?;
            if last.elapsed() > Duration::from_millis(200) {
                step("render", i, total);
                last = Instant::now();
            }
        }
    }
    drop(browser);
    step("encode", total, total);
    let res = enc.wait_with_output().map_err(err)?;
    if !res.status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(err(String::from_utf8_lossy(&res.stderr).trim().to_string()));
    }
    std::fs::rename(&part, &out).map_err(err)?;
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
    fn exports_templates_to_mp4() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/resources/templates");
        let mut ids: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("reels-"))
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
            let out = export(&d, &manifest(), &|_| {}).unwrap();
            let size = std::fs::metadata(&out).unwrap().len();
            eprintln!("{id} {size}");
            assert!(size > 10_000, "{id}");
            std::fs::copy(&out, std::env::temp_dir().join(format!("{id}.mp4"))).unwrap();
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
