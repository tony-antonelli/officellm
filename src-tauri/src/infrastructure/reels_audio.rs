use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::reels::{err, Browser, Reel, OUT_DIR};
use super::runtimes;
use crate::error::AppResult;

const AUDIO_JS: &str = include_str!("../../../resources/reels/audio.js");
const TTS_KOKORO: &str = include_str!("../../../resources/reels/tts_kokoro.py");
const TTS_VIENEU: &str = include_str!("../../../resources/reels/tts_vieneu.py");
const TARGET_LUFS: i32 = -14;
const FMT: &str = "aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo";
const PACKAGES: [&str; 4] = ["kokoro", "soundfile", "vieneu", "edge-tts"];

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(default)]
pub struct MusicSpec {
    pub style: String,
    pub gain: Option<f64>,
    pub seed: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(default)]
pub struct SfxSpec {
    pub name: String,
    pub t: f64,
    pub gain: Option<f64>,
    pub seed: Option<u64>,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Line {
    pub t: f64,
    pub text: String,
    pub say: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(default)]
pub struct VoiceSpec {
    pub speaker: Option<String>,
    pub engine: Option<String>,
    pub gain: Option<f64>,
    pub lines: Vec<Line>,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct AudioSpec {
    pub music: Option<MusicSpec>,
    pub sfx: Vec<SfxSpec>,
    pub voice: Option<VoiceSpec>,
    pub music_off: bool,
    pub sfx_off: bool,
    pub voice_off: bool,
}

fn effective(a: &AudioSpec) -> AudioSpec {
    let mut e = a.clone();
    if e.music_off {
        e.music = None;
    }
    if e.sfx_off {
        e.sfx.clear();
    }
    if e.voice_off {
        e.voice = None;
    }
    e
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTools {
    pub python: Option<String>,
    pub plugin: bool,
    pub managed: bool,
    pub vieneu: bool,
    pub kokoro: bool,
    pub edge: bool,
}

static TOOLS: Mutex<Option<VoiceTools>> = Mutex::new(None);

fn venv() -> Option<PathBuf> {
    runtimes::root().map(|r| r.join("reels").join("py"))
}

fn venv_python() -> Option<PathBuf> {
    let v = venv()?;
    let p = if cfg!(windows) {
        v.join("Scripts").join("python.exe")
    } else {
        v.join("bin").join("python")
    };
    p.is_file().then_some(p)
}

fn python_version(bin: &Path) -> Option<(u32, u32)> {
    let out = Command::new(bin)
        .args([
            "-c",
            "import sys;print(sys.version_info[0],sys.version_info[1])",
        ])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let mut it = s.split_whitespace().filter_map(|x| x.parse().ok());
    Some((it.next()?, it.next()?))
}

fn system_python() -> Option<PathBuf> {
    let names = [
        "python3.12",
        "python3.11",
        "python3.10",
        "python3",
        "python",
    ];
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    for n in names {
        let file = if cfg!(windows) {
            format!("{n}.exe")
        } else {
            n.to_string()
        };
        for d in &dirs {
            let p = d.join(&file);
            if p.is_file() && matches!(python_version(&p), Some((3, 10..=12))) {
                return Some(p);
            }
        }
    }
    None
}

pub const VOICE_PLUGIN: &str = "reels-voice";

fn plugin_python() -> Option<PathBuf> {
    let dir = runtimes::root()?
        .parent()?
        .join("plugins")
        .join(VOICE_PLUGIN);
    let text = std::fs::read_to_string(dir.join("plugin.json")).ok()?;
    let m: crate::domain::plugin::PluginManifest = serde_json::from_str(&text).ok()?;
    crate::domain::plugin::binary_path(&m, &dir, "python", &crate::domain::plugin::platform())
        .filter(|p| p.is_file())
}

fn python() -> Option<PathBuf> {
    std::env::var_os("OFFICELLM_PYTHON")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(plugin_python)
        .or_else(venv_python)
        .or_else(system_python)
}

fn has_module(py: &Path, m: &str) -> bool {
    Command::new(py)
        .args([
            "-c",
            &format!(
                "import importlib.util,sys;sys.exit(0 if importlib.util.find_spec('{m}') else 1)"
            ),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn engine_stamp() -> String {
    format!("{}{}", plugin_python().is_some(), venv_python().is_some())
}

pub fn voice_tools(refresh: bool) -> VoiceTools {
    let mut g = TOOLS.lock().unwrap();
    if let (false, Some(t)) = (refresh, g.as_ref()) {
        if t.plugin == plugin_python().is_some() && t.managed == venv_python().is_some() {
            return t.clone();
        }
    }
    let py = python();
    let t = VoiceTools {
        plugin: plugin_python().is_some(),
        managed: venv_python().is_some(),
        vieneu: py.as_deref().is_some_and(|p| has_module(p, "vieneu")),
        kokoro: py
            .as_deref()
            .is_some_and(|p| has_module(p, "kokoro") && has_module(p, "soundfile")),
        edge: py.as_deref().is_some_and(|p| has_module(p, "edge_tts")),
        python: py.map(|p| p.to_string_lossy().to_string()),
    };
    *g = Some(t.clone());
    t
}

pub fn install_voice(progress: &dyn Fn(&str)) -> AppResult<VoiceTools> {
    let dir = venv().ok_or_else(|| err("no data dir"))?;
    if venv_python().is_none() {
        let sys = system_python().ok_or_else(|| {
            crate::error::AppError::msg(tr!(
                "Cần Python 3.10–3.12 trên máy để cài giọng đọc. Cài Python từ python.org rồi thử lại.",
                "Voice-over needs Python 3.10–3.12. Install Python from python.org and try again."
            ))
        })?;
        progress("venv");
        let ok = Command::new(&sys)
            .args(["-m", "venv"])
            .arg(&dir)
            .status()
            .map_err(err)?;
        if !ok.success() {
            return Err(err("python -m venv"));
        }
    }
    let py = venv_python().ok_or_else(|| err("venv"))?;
    let mut child = Command::new(&py)
        .args(["-m", "pip", "install", "--upgrade", "--progress-bar", "off"])
        .args(PACKAGES)
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let l = line.trim();
            if l.starts_with("Collecting")
                || l.starts_with("Installing")
                || l.starts_with("Successfully")
            {
                progress(l);
            }
        }
    }
    let res = child.wait_with_output().map_err(err)?;
    if !res.status.success() {
        let tail: String = String::from_utf8_lossy(&res.stderr)
            .lines()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .join(" ");
        return Err(err(format!("pip install: {tail}")));
    }
    Ok(voice_tools(true))
}

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn b64(s: &str) -> AppResult<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(err)
}

fn hash(s: &str) -> String {
    let d = Sha256::digest(s.as_bytes());
    d.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

fn seed_of(s: &str) -> u64 {
    let mut h: u64 = 2166136261;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(16777619) & 0xffff_ffff;
    }
    h % 997 + 1
}

fn ff(ffmpeg: &Path, args: &[String], what: &str) -> AppResult<String> {
    let mut last = String::new();
    for _ in 0..3 {
        let out = Command::new(ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-nostats",
                "-nostdin",
                "-filter_complex_threads",
                "1",
            ])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(err)?;
        let text = String::from_utf8_lossy(&out.stderr).to_string();
        if out.status.success() {
            return Ok(text);
        }
        last = text;
    }
    let tail: String = last
        .chars()
        .rev()
        .take(800)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Err(err(format!("{what}: {tail}")))
}

fn loudnorm(out: &str) -> AppResult<Value> {
    let start = out.rfind("\"input_i\"").and_then(|i| out[..i].rfind('{'));
    let Some(a) = start else {
        return Err(err("loudnorm"));
    };
    let b = out[a..]
        .find('}')
        .map(|i| a + i + 1)
        .ok_or_else(|| err("loudnorm"))?;
    serde_json::from_str(&out[a..b]).map_err(err)
}

fn s(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

struct Voiced {
    t: f64,
    file: PathBuf,
}

fn engine_for(b: &mut Browser, spec: &VoiceSpec, text: &str) -> AppResult<(String, String)> {
    let speaker = match &spec.speaker {
        Some(v) if !v.trim().is_empty() => v.clone(),
        _ => {
            let lang = b.eval(&format!("ReelAudio.detectLang({})", js_str(text)))?;
            if lang.as_str() == Some("en") {
                "af_heart".into()
            } else {
                "Hải Đăng".into()
            }
        }
    };
    if let Some(e) = spec.engine.as_deref().filter(|e| !e.is_empty()) {
        return Ok((e.to_string(), speaker));
    }
    if let Some(v) = speaker.strip_prefix("edge:") {
        return Ok(("edge".into(), v.to_string()));
    }
    if speaker.ends_with("Neural") && speaker.matches('-').count() >= 2 {
        return Ok(("edge".into(), speaker));
    }
    let tools = voice_tools(false);
    let kokoro =
        b.eval(&format!("ReelAudio.isKokoroVoice({})", js_str(&speaker)))? == Value::Bool(true);
    let local = if kokoro { tools.kokoro } else { tools.vieneu };
    if local {
        return Ok((if kokoro { "kokoro" } else { "vieneu" }.into(), speaker));
    }
    let edge = b.eval(&format!("ReelAudio.edgeVoiceFor({})", js_str(&speaker)))?;
    Ok((
        "edge".into(),
        edge.as_str().unwrap_or("vi-VN-NamMinhNeural").to_string(),
    ))
}

fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join(" | ")
}

fn to_wav48(ffmpeg: &Path, src: &Path, dst: &Path) -> AppResult<()> {
    ff(
        ffmpeg,
        &[
            "-v".into(),
            "error".into(),
            "-i".into(),
            s(src),
            "-ac".into(),
            "1".into(),
            "-ar".into(),
            "48000".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            s(dst),
        ],
        "voice wav",
    )
    .map(|_| ())
}

fn synth_voice(
    b: &mut Browser,
    spec: &VoiceSpec,
    ffmpeg: &Path,
    cache: &Path,
    work: &Path,
) -> AppResult<Vec<Voiced>> {
    let mut lines = spec.lines.clone();
    lines.retain(|l| !l.text.trim().is_empty());
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let all: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    let (engine, voice) = engine_for(b, spec, &all.join(" "))?;
    let lang = b.eval(&format!("ReelAudio.voiceLang({})", js_str(&voice)))?;
    let lang = lang.as_str().unwrap_or("vi").to_string();
    let mut items = Vec::new();
    for l in &lines {
        let spoken = b.eval(&format!(
            "ReelAudio.toSpeech({}, {})",
            js_str(l.say.as_deref().unwrap_or(&l.text)),
            js_str(&lang)
        ))?;
        let spoken = spoken.as_str().unwrap_or(&l.text).to_string();
        let file = cache.join(format!(
            "voice-{}.wav",
            hash(&format!("{engine}|{voice}|{spoken}"))
        ));
        items.push((l.t, spoken, file));
    }
    let todo: Vec<&(f64, String, PathBuf)> = items.iter().filter(|it| !it.2.is_file()).collect();
    let py = python();
    let script = match engine.as_str() {
        "vieneu" => Some(("tts_vieneu.py", TTS_VIENEU)),
        "kokoro" => Some(("tts_kokoro.py", TTS_KOKORO)),
        _ => None,
    };
    let mut local_err = None;
    if let (false, Some((name, code)), Some(py)) = (todo.is_empty(), script, py.as_deref()) {
        let path = work.join(name);
        std::fs::write(&path, code).map_err(err)?;
        let jobs: Vec<Value> = todo
            .iter()
            .map(|it| json!({ "text": it.1, "voice": voice, "out": s(&it.2.with_extension("raw.wav")) }))
            .collect();
        let jf = work.join("tts-jobs.json");
        std::fs::write(&jf, serde_json::to_string(&jobs).map_err(err)?).map_err(err)?;
        let run = Command::new(py)
            .arg(&path)
            .arg(&jf)
            .env("PYTHONIOENCODING", "utf-8")
            .env("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
            .output();
        local_err = match run {
            Err(e) => Some(e.to_string()),
            Ok(o) if !o.status.success() => Some(tail(&String::from_utf8_lossy(&o.stderr))),
            Ok(_) => None,
        };
        for it in &todo {
            let raw = it.2.with_extension("raw.wav");
            if raw.is_file() {
                to_wav48(ffmpeg, &raw, &it.2)?;
                let _ = std::fs::remove_file(&raw);
            }
        }
    }
    for it in items.iter().filter(|it| !it.2.is_file()) {
        let ev = if engine == "edge" {
            voice.clone()
        } else {
            b.eval(&format!("ReelAudio.edgeVoiceFor({})", js_str(&voice)))?
                .as_str()
                .unwrap_or("vi-VN-NamMinhNeural")
                .to_string()
        };
        let mut last = None;
        let mut mp3 = None;
        for _ in 0..3 {
            match super::edge_tts::synth(&ev, &it.1, "+0%") {
                Ok(bytes) => {
                    mp3 = Some(bytes);
                    break;
                }
                Err(e) => {
                    last = Some(e);
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            }
        }
        let Some(bytes) = mp3 else {
            let edge = last.map(|e| e.to_string()).unwrap_or_else(|| "edge-tts".into());
            return Err(match &local_err {
                Some(local) => err(tr!(
                    "giọng đọc {} trên máy bị lỗi ({}), giọng online Edge cũng lỗi ({})",
                    "the local {} voice failed ({}), and the online Edge voice failed too ({})",
                    engine,
                    local,
                    edge
                )),
                None => err(tr!(
                    "giọng online Edge ({}) không tạo được âm: {}. Hãy chọn giọng VieNeu hoặc Kokoro chạy trên máy trong menu Âm thanh.",
                    "the online Edge voice ({}) failed: {}. Pick a local VieNeu or Kokoro voice in the Audio menu.",
                    ev,
                    edge
                )),
            });
        };
        let file = it.2.with_extension("mp3");
        std::fs::write(&file, bytes).map_err(err)?;
        to_wav48(ffmpeg, &file, &it.2)?;
        let _ = std::fs::remove_file(&file);
    }
    if b.revive()? {
        b.eval(&format!("{AUDIO_JS};typeof ReelAudio"))?;
    }
    let meta_file = cache.join("voice-meta.json");
    let mut meta: serde_json::Map<String, Value> = std::fs::read_to_string(&meta_file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (t, _, file) in items {
        let key = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !meta.contains_key(&key) {
            let data = base64::engine::general_purpose::STANDARD
                .encode(std::fs::read(&file).map_err(err)?);
            let r = b.eval(&format!("ReelAudio.trimNormalize({})", js_str(&data)))?;
            std::fs::write(&file, b64(r["wav"].as_str().unwrap_or_default())?).map_err(err)?;
            meta.insert(key, json!({ "dur": r["dur"] }));
        }
        out.push(Voiced { t, file });
    }
    std::fs::write(&meta_file, serde_json::to_string(&meta).map_err(err)?).map_err(err)?;
    Ok(out)
}

pub fn sample(
    b: &mut Browser,
    speaker: &str,
    text: &str,
    ffmpeg: &Path,
    work: &Path,
) -> AppResult<PathBuf> {
    b.eval(&format!("{AUDIO_JS};typeof ReelAudio"))?;
    let cache = std::env::temp_dir().join("officellm-voice-samples");
    std::fs::create_dir_all(&cache).map_err(err)?;
    let spec = VoiceSpec {
        speaker: Some(speaker.to_string()),
        lines: vec![Line {
            t: 0.0,
            text: text.to_string(),
            say: None,
        }],
        ..Default::default()
    };
    let v = synth_voice(b, &spec, ffmpeg, &cache, work)?;
    v.into_iter()
        .next()
        .map(|v| v.file)
        .ok_or_else(|| err("voice sample"))
}

fn synth_file(b: &mut Browser, expr: &str, file: &Path) -> AppResult<()> {
    if file.is_file() {
        return Ok(());
    }
    let r = b.eval(expr)?;
    std::fs::write(file, b64(r.as_str().unwrap_or_default())?).map_err(err)
}

fn mix(
    b: &mut Browser,
    spec: &AudioSpec,
    dir: &Path,
    ffmpeg: &Path,
    work: &Path,
    duration: f64,
) -> AppResult<PathBuf> {
    let cache = dir.join(OUT_DIR).join("audio");
    std::fs::create_dir_all(&cache).map_err(err)?;
    b.eval(&format!("{AUDIO_JS};typeof ReelAudio"))?;
    let mut inputs: Vec<String> = Vec::new();
    let mut chains: Vec<String> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let add = |f: &Path, inputs: &mut Vec<String>| {
        inputs.push("-i".into());
        inputs.push(s(f));
        inputs.len() / 2 - 1
    };
    let d = format!("{duration:.4}");
    let voiced = match &spec.voice {
        Some(v) => synth_voice(b, v, ffmpeg, &cache, work)?,
        None => Vec::new(),
    };
    let vgain = spec.voice.as_ref().and_then(|v| v.gain).unwrap_or(0.0);
    let mut vlabels = Vec::new();
    for (i, v) in voiced.iter().enumerate() {
        let k = add(&v.file, &mut inputs);
        chains.push(format!(
            "[{k}:a]{FMT},adelay={}:all=1,volume={vgain}dB[v{i}]",
            (v.t * 1000.0).round() as i64
        ));
        vlabels.push(format!("[v{i}]"));
    }
    if let Some(m) = spec.music.as_ref().filter(|m| !m.style.is_empty()) {
        let seed = m.seed.unwrap_or_else(|| seed_of(&s(dir)));
        let f = cache.join(format!("music-{}-{seed}-{duration:.3}.wav", m.style));
        synth_file(
            b,
            &format!("ReelAudio.music({}, {duration}, {seed})", js_str(&m.style)),
            &f,
        )?;
        let k = add(&f, &mut inputs);
        let g = m
            .gain
            .unwrap_or(if vlabels.is_empty() { -6.0 } else { -12.0 });
        chains.push(format!(
            "[{k}:a]{FMT},volume={g}dB,apad=whole_dur={d},atrim=0:{d}[mus]"
        ));
        if vlabels.is_empty() {
            labels.push("[mus]".into());
        } else {
            chains.push(format!(
                "{}amix=inputs={}:normalize=0:duration=longest,apad=whole_dur={d},atrim=0:{d},asplit=2[vbus][vkey]",
                vlabels.join(""),
                vlabels.len()
            ));
            chains.push("[mus][vkey]sidechaincompress=threshold=0.05:ratio=3:attack=25:release=450:makeup=1[musd]".into());
            labels.push("[musd]".into());
            labels.push("[vbus]".into());
        }
    } else {
        labels.extend(vlabels);
    }
    for (i, x) in spec.sfx.iter().enumerate() {
        if x.t >= duration || x.name.is_empty() {
            continue;
        }
        let seed = x.seed.unwrap_or(i as u64 + 1);
        let f = cache.join(format!("sfx-{}-{seed}.wav", x.name));
        synth_file(
            b,
            &format!("ReelAudio.sfx({}, {seed})", js_str(&x.name)),
            &f,
        )?;
        let k = add(&f, &mut inputs);
        chains.push(format!(
            "[{k}:a]{FMT},adelay={}:all=1,volume={}dB[s{i}]",
            (x.t * 1000.0).round() as i64,
            x.gain.unwrap_or(-6.0)
        ));
        labels.push(format!("[s{i}]"));
    }
    if labels.is_empty() {
        return Err(err("audio: no music, sfx or voice"));
    }
    chains.push(format!(
        "{}amix=inputs={}:normalize=0:duration=longest,apad=whole_dur={d},atrim=0:{d}[out]",
        labels.join(""),
        labels.len()
    ));
    let pre = work.join("premix.wav");
    let mut args = inputs.clone();
    args.extend([
        "-filter_complex".into(),
        chains.join(";"),
        "-map".into(),
        "[out]".into(),
        "-t".into(),
        d.clone(),
        "-ar".into(),
        "48000".into(),
        "-c:a".into(),
        "pcm_f32le".into(),
        s(&pre),
    ]);
    ff(ffmpeg, &args, "audio mix")?;
    let measured = ff(
        ffmpeg,
        &[
            "-i".into(),
            s(&pre),
            "-af".into(),
            format!("loudnorm=I={TARGET_LUFS}:TP=-1.5:LRA=11:print_format=json"),
            "-f".into(),
            "null".into(),
            "-".into(),
        ],
        "loudness",
    )?;
    let m = loudnorm(&measured)?;
    let get = |k: &str| m[k].as_str().unwrap_or("0").to_string();
    let wav = work.join("mix.wav");
    ff(
        ffmpeg,
        &[
            "-i".into(),
            s(&pre),
            "-af".into(),
            format!(
                "loudnorm=I={TARGET_LUFS}:TP=-1.5:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true,atrim=0:{d}",
                get("input_i"),
                get("input_tp"),
                get("input_lra"),
                get("input_thresh"),
                get("target_offset")
            ),
            "-ar".into(),
            "48000".into(),
            "-ac".into(),
            "2".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            s(&wav),
        ],
        "loudness",
    )?;
    Ok(wav)
}

fn has_content(a: &AudioSpec) -> bool {
    a.music.as_ref().is_some_and(|m| !m.style.is_empty())
        || !a.sfx.is_empty()
        || a.voice.as_ref().is_some_and(|v| !v.lines.is_empty())
}

pub fn render(
    b: &mut Browser,
    dir: &Path,
    reel: &Reel,
    ffmpeg: &Path,
    work: &Path,
) -> AppResult<Option<PathBuf>> {
    let file_music = (!reel.music.is_empty()
        && !reel.music.starts_with('/')
        && !reel.music.split(['/', '\\']).any(|p| p == ".."))
    .then(|| dir.join(&reel.music))
    .filter(|p| p.is_file());
    let spec = reel.audio.as_ref().map(effective);
    Ok(match &spec {
        Some(a) if has_content(a) => Some(mix(b, a, dir, ffmpeg, work, reel.duration())?),
        _ => file_music,
    })
}

pub fn write_track(ffmpeg: &Path, wav: Option<&Path>, duration: f64, out: &Path) -> AppResult<()> {
    let Some(w) = wav else {
        let _ = std::fs::remove_file(out);
        return Ok(());
    };
    let tmp = out.with_extension("tmp.m4a");
    ff(
        ffmpeg,
        &[
            "-i".into(),
            s(w),
            "-vn".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "192k".into(),
            "-ar".into(),
            "48000".into(),
            "-ac".into(),
            "2".into(),
            "-t".into(),
            format!("{duration:.4}"),
            s(&tmp),
        ],
        "audio track",
    )?;
    std::fs::rename(&tmp, out).map_err(err)
}

#[allow(clippy::too_many_arguments)]
pub fn apply(
    b: &mut Browser,
    dir: &Path,
    reel: &Reel,
    ffmpeg: &Path,
    work: &Path,
    silent: &Path,
    out: &Path,
    track: &Path,
) -> AppResult<()> {
    let duration = reel.duration();
    let d = format!("{duration:.4}");
    let wav = render(b, dir, reel, ffmpeg, work)?;
    write_track(ffmpeg, wav.as_deref(), duration, track)?;
    let tmp = out.with_extension("mux.mp4");
    match wav {
        Some(w) => {
            ff(
                ffmpeg,
                &[
                    "-i".into(),
                    s(silent),
                    "-i".into(),
                    s(&w),
                    "-map".into(),
                    "0:v:0".into(),
                    "-map".into(),
                    "1:a:0".into(),
                    "-c:v".into(),
                    "copy".into(),
                    "-c:a".into(),
                    "aac".into(),
                    "-b:a".into(),
                    "192k".into(),
                    "-ar".into(),
                    "48000".into(),
                    "-ac".into(),
                    "2".into(),
                    "-t".into(),
                    d,
                    "-movflags".into(),
                    "+faststart".into(),
                    s(&tmp),
                ],
                "mux",
            )?;
        }
        None => {
            std::fs::copy(silent, &tmp).map_err(err)?;
        }
    }
    std::fs::rename(&tmp, out).map_err(err)?;
    Ok(())
}
