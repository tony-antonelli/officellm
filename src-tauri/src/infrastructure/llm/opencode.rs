use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::process::spawn;
use super::{file_ref_line, Step};
use crate::domain::catalog::{Access, LlmInfo, ModelChoice, RuntimeChoices, TurnOptions};
use crate::domain::chat::{ChatEvent, RISKY_COMMANDS, RISKY_GIT};
use crate::error::{AppError, AppResult};
use crate::infrastructure::runtimes;
use crate::ports::{
    AgentRuntime, TurnHandle, TurnRequest, TurnSink, TOOL_SERVER_NAME, TOOL_TOKEN_ENV,
};
use crate::shared::head;

pub const BIN: &str = "opencode";
const PREFIX: &str = "ofl-";
const KEY_ENV: &str = "OFFICELLM_PROVIDER_KEY";
const MAX_RESULT_TEXT: usize = 6000;
const OUTPUT_LIMIT: u32 = 8192;

fn context_limit(mode: Mode) -> u32 {
    match mode {
        Mode::ApiKey => 64000,
        Mode::Ollama => 32768,
        Mode::Free => 64000,
    }
}
pub const OLLAMA_URL: &str = "http://localhost:11434";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    ApiKey,
    Ollama,
    Free,
}

const MASK: &[u8] = b"\x5a\xc3\x17\x9e\x2b\x71\xe4\x08\xb6\x3d";

const fn mask<const N: usize>(plain: &[u8; N]) -> [u8; N] {
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N {
        out[i] = plain[i] ^ MASK[i % MASK.len()] ^ (i as u8).wrapping_mul(31);
        i += 1;
    }
    out
}

fn reveal(masked: &[u8]) -> String {
    masked
        .iter()
        .enumerate()
        .map(|(i, b)| (b ^ MASK[i % MASK.len()] ^ (i as u8).wrapping_mul(31)) as char)
        .collect()
}

const FREE_PATH: [u8; 8] = mask(b"/v1/free");
const FREE_MODEL: [u8; 9] = mask(b"officellm");

type TokenSource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

static TOKEN: std::sync::OnceLock<TokenSource> = std::sync::OnceLock::new();

pub fn set_token_source(source: TokenSource) {
    let _ = TOKEN.set(source);
}

fn session_token() -> Option<String> {
    TOKEN.get().and_then(|f| f()).filter(|t| !t.is_empty())
}

fn free_base() -> String {
    format!(
        "{}{}",
        crate::infrastructure::cloud_api::api_base(),
        reveal(&FREE_PATH)
    )
}

impl Mode {
    pub fn id(self) -> &'static str {
        match self {
            Mode::ApiKey => "apikey",
            Mode::Ollama => "ollama",
            Mode::Free => "free",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    #[default]
    Openai,
    Anthropic,
}

impl Protocol {
    fn npm(self) -> &'static str {
        match self {
            Protocol::Openai => "@ai-sdk/openai-compatible",
            Protocol::Anthropic => "@ai-sdk/anthropic",
        }
    }
}

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: Protocol,
    pub base_url: &'static str,
    pub model: &'static str,
    pub key_url: &'static str,
}

const fn openai(
    id: &'static str,
    name: &'static str,
    base_url: &'static str,
    model: &'static str,
    key_url: &'static str,
) -> Preset {
    Preset {
        id,
        name,
        protocol: Protocol::Openai,
        base_url,
        model,
        key_url,
    }
}

pub const PRESETS: [Preset; 12] = [
    openai(
        "openai",
        "OpenAI",
        "https://api.openai.com/v1",
        "",
        "https://platform.openai.com/api-keys",
    ),
    Preset {
        id: "anthropic",
        name: "Anthropic",
        protocol: Protocol::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        model: "",
        key_url: "https://console.anthropic.com/settings/keys",
    },
    openai(
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "",
        "https://aistudio.google.com/apikey",
    ),
    openai(
        "deepseek",
        "DeepSeek",
        "https://api.deepseek.com/v1",
        "deepseek-v4-pro",
        "https://platform.deepseek.com/api_keys",
    ),
    openai(
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "",
        "https://openrouter.ai/keys",
    ),
    openai(
        "groq",
        "Groq",
        "https://api.groq.com/openai/v1",
        "",
        "https://console.groq.com/keys",
    ),
    openai(
        "mistral",
        "Mistral AI",
        "https://api.mistral.ai/v1",
        "",
        "https://console.mistral.ai/api-keys",
    ),
    openai(
        "xai",
        "xAI Grok",
        "https://api.x.ai/v1",
        "",
        "https://console.x.ai",
    ),
    openai(
        "qwen",
        "Qwen (Alibaba Cloud)",
        "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        "",
        "",
    ),
    openai(
        "kimi",
        "Kimi (Moonshot)",
        "https://api.moonshot.ai/v1",
        "",
        "",
    ),
    openai("zai", "Z.ai GLM", "https://api.z.ai/api/paas/v4", "", ""),
    openai(
        "together",
        "Together AI",
        "https://api.together.xyz/v1",
        "",
        "",
    ),
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub protocol: Protocol,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub models: Vec<String>,
}

impl Provider {
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        preset(&self.preset)
            .map(|p| p.name.to_string())
            .unwrap_or_else(|| "API".into())
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
}

fn data_file(name: &str) -> Option<PathBuf> {
    Some(runtimes::root()?.join(BIN).join(name))
}

fn write_json<T: Serialize>(name: &str, value: &T) -> AppResult<()> {
    let path = data_file(name).ok_or_else(|| AppError::msg("no data dir"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(data_file(name)?).ok()?).ok()
}

pub fn load_ollama() -> Option<Setup> {
    read_json("ollama.json")
}

pub fn save_ollama(setup: &Setup) -> AppResult<()> {
    write_json("ollama.json", setup)
}

pub fn providers() -> Vec<Provider> {
    read_json("providers.json").unwrap_or_default()
}

fn save_providers(list: &[Provider]) -> AppResult<()> {
    write_json("providers.json", &list)
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "custom".into()
    } else {
        out
    }
}

fn assign_id(list: &[Provider], p: &mut Provider) {
    if !p.id.is_empty() && list.iter().any(|q| q.id == p.id) {
        return;
    }
    let base = if p.preset.is_empty() {
        slug(&p.name)
    } else {
        p.preset.clone()
    };
    let mut id = base.clone();
    let mut n = 2;
    while list.iter().any(|q| q.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    p.id = id;
}

fn normalize(mut p: Provider) -> AppResult<Provider> {
    if let Some(pre) = preset(&p.preset) {
        p.protocol = pre.protocol;
        if p.base_url.trim().is_empty() {
            p.base_url = pre.base_url.into();
        }
    } else {
        p.preset.clear();
        if p.name.trim().is_empty() {
            return Err(AppError::msg(tr!(
                "Hãy đặt tên cho nhà cung cấp.",
                "Give the provider a name."
            )));
        }
    }
    p.name = p.name.trim().to_string();
    p.base_url = trimmed(&p.base_url);
    if p.base_url.is_empty() {
        return Err(AppError::msg(tr!(
            "Hãy nhập địa chỉ API.",
            "Enter the API address."
        )));
    }
    let mut models: Vec<String> = vec![];
    for m in p.models.iter().map(|m| m.trim()).filter(|m| !m.is_empty()) {
        if !models.iter().any(|x| x == m) {
            models.push(m.to_string());
        }
    }
    if models.is_empty() {
        return Err(AppError::msg(tr!(
            "Hãy chọn ít nhất một model.",
            "Pick at least one model."
        )));
    }
    p.models = models;
    Ok(p)
}

pub fn upsert(p: Provider, key: Option<&str>) -> AppResult<Provider> {
    let mut list = providers();
    let mut p = normalize(p)?;
    assign_id(&list, &mut p);
    if let Some(k) = key.map(str::trim).filter(|k| !k.is_empty()) {
        set_key(&p.id, k)?;
    }
    if provider_key(&p.id).is_none() {
        return Err(AppError::msg(tr!("Hãy dán API key.", "Paste an API key.")));
    }
    match list.iter_mut().find(|q| q.id == p.id) {
        Some(q) => *q = p.clone(),
        None => list.push(p.clone()),
    }
    save_providers(&list)?;
    Ok(p)
}

pub fn reset_all() -> AppResult<()> {
    let Some(dir) = runtimes::root().map(|r| r.join(BIN)) else {
        return Ok(());
    };
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| {
            AppError::msg(tr!(
                "Không xoá được {}: {}. Hãy dừng các cuộc trò chuyện đang chạy rồi thử lại.",
                "Could not remove {}: {}. Stop running chats, then try again.",
                dir.display(),
                e
            ))
        })?;
    }
    Ok(())
}

pub fn remove(id: &str) -> AppResult<()> {
    let mut list = providers();
    list.retain(|p| p.id != id);
    save_providers(&list)?;
    set_key(id, "")
}

type Keys = std::collections::BTreeMap<String, String>;

fn keys() -> Keys {
    read_json("keys.json").unwrap_or_default()
}

pub fn provider_key(id: &str) -> Option<String> {
    keys().remove(id).filter(|k| !k.is_empty())
}

fn set_key(id: &str, key: &str) -> AppResult<()> {
    let mut all = keys();
    if key.is_empty() {
        if all.remove(id).is_none() {
            return Ok(());
        }
    } else {
        all.insert(id.to_string(), key.to_string());
    }
    write_json("keys.json", &all)?;
    #[cfg(unix)]
    if let Some(path) = data_file("keys.json") {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn binary() -> Option<PathBuf> {
    let bin = runtimes::managed(BIN)?;
    (runtimes::installed_version(BIN).as_deref() == Some(runtimes::OPENCODE_VERSION)).then_some(bin)
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn trimmed(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

fn ollama_root(base_url: &str) -> String {
    if base_url.trim().is_empty() {
        OLLAMA_URL.to_string()
    } else {
        trimmed(base_url).trim_end_matches("/v1").to_string()
    }
}

pub fn ollama_base(setup: &Setup) -> String {
    format!("{}/v1", ollama_root(&setup.base_url))
}

fn unreachable(url: &str, e: impl std::fmt::Display) -> AppError {
    AppError::msg(tr!(
        "Không kết nối được {}: {}",
        "Could not reach {}: {}",
        url,
        e
    ))
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

pub fn list_ollama(base_url: &str) -> AppResult<Vec<String>> {
    let root = ollama_root(base_url);
    let url = format!("{root}/api/tags");
    let mut res = http().get(&url).call().map_err(|_| {
        AppError::msg(tr!(
            "Chưa thấy Ollama chạy ở {}. Hãy cài Ollama từ ollama.com, mở nó lên rồi thử lại.",
            "Ollama is not running at {}. Install it from ollama.com, open it, then try again.",
            root
        ))
    })?;
    let v: Value = res
        .body_mut()
        .read_json()
        .map_err(|e| unreachable(&url, e))?;
    Ok(sorted(
        v["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["name"].as_str().map(str::to_string))
            .collect(),
    ))
}

pub fn list_api(protocol: Protocol, base_url: &str, key: &str) -> AppResult<Vec<String>> {
    let base = trimmed(base_url);
    let agent = http();
    let (url, req) = match protocol {
        Protocol::Openai => {
            let url = format!("{base}/models");
            let req = agent
                .get(&url)
                .header("authorization", &format!("Bearer {}", key.trim()));
            (url, req)
        }
        Protocol::Anthropic => {
            let url = format!("{base}/models?limit=1000");
            let req = agent
                .get(&url)
                .header("x-api-key", key.trim())
                .header("anthropic-version", "2023-06-01");
            (url, req)
        }
    };
    let mut res = req.call().map_err(|e| unreachable(&url, e))?;
    let status = res.status().as_u16();
    if status == 401 || status == 403 {
        return Err(AppError::msg(tr!(
            "API key không đúng hoặc đã hết hạn.",
            "The API key is wrong or has expired."
        )));
    }
    if status >= 400 {
        return Err(unreachable(&url, format!("HTTP {status}")));
    }
    let v: Value = res
        .body_mut()
        .read_json()
        .map_err(|e| unreachable(&url, e))?;
    Ok(sorted(
        v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                m["id"]
                    .as_str()
                    .map(|s| s.trim_start_matches("models/").to_string())
            })
            .collect(),
    ))
}

pub struct OpenCode(pub Mode);

fn ready(list: Vec<Provider>) -> Vec<Provider> {
    list.into_iter()
        .filter(|p| !p.models.is_empty() && provider_key(&p.id).is_some())
        .collect()
}

impl OpenCode {
    fn configured(&self) -> bool {
        match self.0 {
            Mode::ApiKey => !ready(providers()).is_empty(),
            Mode::Ollama => load_ollama().is_some_and(|s| !s.model.trim().is_empty()),
            Mode::Free => true,
        }
    }
}

fn permissions(access: Option<Access>) -> Value {
    match access {
        Some(Access::Plan) => json!({ "edit": "deny", "bash": "deny", "webfetch": "allow" }),
        Some(Access::Full) => json!({ "edit": "allow", "bash": "allow", "webfetch": "allow" }),
        _ => {
            let mut bash = serde_json::Map::new();
            bash.insert("*".into(), json!("allow"));
            for c in RISKY_COMMANDS {
                bash.insert(format!("{c} *"), json!("deny"));
            }
            for g in RISKY_GIT {
                bash.insert(format!("git {g} *"), json!("deny"));
            }
            json!({ "edit": "allow", "bash": bash, "webfetch": "allow" })
        }
    }
}

struct Entry {
    id: String,
    name: String,
    protocol: Protocol,
    base_url: String,
    models: Vec<String>,
    context: u32,
    key_env: String,
    secret: String,
}

fn entries(mode: Mode) -> Vec<Entry> {
    match mode {
        Mode::Free => vec![Entry {
            id: format!("{PREFIX}free"),
            name: "OfficeLLM Free".into(),
            protocol: Protocol::Openai,
            base_url: free_base(),
            models: vec![reveal(&FREE_MODEL)],
            context: context_limit(mode),
            key_env: KEY_ENV.into(),
            secret: session_token().unwrap_or_default(),
        }],
        Mode::Ollama => {
            let setup = load_ollama().unwrap_or_default();
            vec![Entry {
                id: format!("{PREFIX}ollama"),
                name: "Ollama".into(),
                protocol: Protocol::Openai,
                base_url: ollama_base(&setup),
                models: vec![setup.model],
                context: context_limit(mode),
                key_env: KEY_ENV.into(),
                secret: "ollama".into(),
            }]
        }
        Mode::ApiKey => ready(providers())
            .into_iter()
            .enumerate()
            .map(|(i, p)| Entry {
                id: format!("{PREFIX}{}", p.id),
                name: p.label(),
                protocol: p.protocol,
                base_url: p.base_url.clone(),
                secret: provider_key(&p.id).unwrap_or_default(),
                models: p.models,
                context: context_limit(mode),
                key_env: format!("{KEY_ENV}_{i}"),
            })
            .collect(),
    }
}

fn resolve(mode: Mode, list: &[Entry], choice: Option<&str>) -> Option<String> {
    let choice = choice.map(str::trim).filter(|c| !c.is_empty());
    let find = |pid: &str, m: &str| {
        list.iter()
            .find(|e| e.id == pid)
            .filter(|e| e.models.iter().any(|x| x == m))
            .map(|e| format!("{}/{m}", e.id))
    };
    let picked = match (mode, choice) {
        (Mode::Ollama, Some(m)) => list.first().map(|e| format!("{}/{m}", e.id)),
        (Mode::ApiKey, Some(c)) => c
            .split_once('/')
            .and_then(|(pid, m)| find(&format!("{PREFIX}{pid}"), m)),
        _ => None,
    };
    picked.or_else(|| {
        list.iter()
            .find_map(|e| e.models.first().map(|m| format!("{}/{m}", e.id)))
    })
}

fn config(list: &[Entry], model: &str, options: &TurnOptions, tools: Option<&str>) -> Value {
    let mut providers = serde_json::Map::new();
    for e in list {
        let mut models = serde_json::Map::new();
        for m in &e.models {
            models.insert(
                m.clone(),
                json!({
                    "name": m,
                    "tool_call": true,
                    "limit": { "context": e.context, "output": OUTPUT_LIMIT },
                }),
            );
        }
        providers.insert(
            e.id.clone(),
            json!({
                "npm": e.protocol.npm(),
                "name": e.name,
                "options": {
                    "baseURL": e.base_url,
                    "apiKey": format!("{{env:{}}}", e.key_env),
                },
                "models": models,
            }),
        );
    }
    let mut c = json!({
        "$schema": "https://opencode.ai/config.json",
        "autoupdate": false,
        "share": "disabled",
        "model": model,
        "provider": providers,
        "permission": permissions(options.access),
    });
    if let Some(url) = tools {
        c["mcp"] = json!({
            TOOL_SERVER_NAME: {
                "type": "remote",
                "url": url,
                "enabled": true,
                "oauth": false,
                "headers": { "Authorization": format!("Bearer {{env:{TOOL_TOKEN_ENV}}}") },
            }
        });
    }
    c
}

fn isolated(root: &std::path::Path) -> Vec<(String, String)> {
    ["config", "data", "cache", "state"]
        .iter()
        .map(|k| {
            (
                format!("XDG_{}_HOME", k.to_uppercase()),
                root.join(k).to_string_lossy().to_string(),
            )
        })
        .collect()
}

fn note_file(note: &str) -> Option<PathBuf> {
    if note.trim().is_empty() {
        return None;
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    note.hash(&mut h);
    let dir = runtimes::root()?.join(BIN).join("notes");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{:016x}.md", h.finish()));
    if !path.is_file() {
        std::fs::write(&path, note).ok()?;
    }
    Some(path)
}

fn args(model: &str, session: &str, access: Option<Access>) -> Vec<String> {
    let mut a: Vec<String> = ["run", "--format", "json", "--thinking"]
        .map(String::from)
        .to_vec();
    a.extend(["--model".into(), model.to_string()]);
    if !session.is_empty() {
        a.extend(["--session".into(), session.to_string()]);
    }
    if access != Some(Access::Plan) {
        a.push("--auto".into());
    }
    a
}

impl AgentRuntime for OpenCode {
    fn id(&self) -> &str {
        self.0.id()
    }

    fn info(&self) -> LlmInfo {
        let bin = binary();
        let (name, hint) = match self.0 {
            Mode::ApiKey => {
                let list = ready(providers());
                let hint = if list.is_empty() {
                    tr!(
                        "Dùng API key của OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter… hoặc dịch vụ tự thêm.",
                        "Use an API key from OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter… or a service you add."
                    )
                } else {
                    list.iter()
                        .map(Provider::label)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                (tr!("Dùng API key", "Use an API key"), hint)
            }
            Mode::Free => (
                tr!("Dùng model miễn phí", "Use free models"),
                tr!(
                    "Dùng các model miễn phí trên mạng, kết quả có thể không tốt.",
                    "Uses free models online. Results may not be good."
                ),
            ),
            Mode::Ollama => (
                tr!("Miễn phí với Ollama", "Free with Ollama"),
                tr!(
                    "Chạy model ngay trên máy bằng Ollama, không cần tài khoản.",
                    "Run a model on this computer with Ollama, no account needed."
                ),
            ),
        };
        LlmInfo {
            id: self.0.id().into(),
            name,
            available: bin.is_some() && self.configured(),
            supported: true,
            path: bin
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            version: runtimes::OPENCODE_VERSION.trim_start_matches('v').into(),
            hint,
            notice: String::new(),
        }
    }

    fn choices(&self) -> RuntimeChoices {
        let models = match self.0 {
            Mode::Free => vec![ModelChoice {
                id: reveal(&FREE_MODEL),
                name: tr!("Model miễn phí", "Free model"),
                efforts: vec![],
            }],
            Mode::Ollama => {
                let setup = load_ollama().unwrap_or_default();
                let mut names = list_ollama(&setup.base_url).unwrap_or_default();
                if !setup.model.is_empty() && !names.contains(&setup.model) {
                    names.insert(0, setup.model.clone());
                }
                names
                    .into_iter()
                    .map(|n| ModelChoice {
                        id: n.clone(),
                        name: n,
                        efforts: vec![],
                    })
                    .collect()
            }
            Mode::ApiKey => ready(providers())
                .iter()
                .flat_map(|p| {
                    p.models.iter().map(move |m| ModelChoice {
                        id: format!("{}/{m}", p.id),
                        name: format!("{} · {m}", p.label()),
                        efforts: vec![],
                    })
                })
                .collect(),
        };
        RuntimeChoices {
            models,
            efforts: vec![],
            access: vec![Access::Plan, Access::Edit, Access::Full],
            default_access: Some(Access::Edit),
        }
    }

    fn start(&self, turn: TurnRequest, sink: Arc<dyn TurnSink>) -> AppResult<Box<dyn TurnHandle>> {
        let bin = binary().ok_or(tr!(
            "Chưa cài xong thành phần chạy AI. Vào Cài đặt > AI trên máy và bấm Kết nối.",
            "The AI runner is not installed yet. Open Settings > AI providers and click Connect."
        ))?;
        if self.0 == Mode::Free && session_token().is_none() {
            return Err(AppError::msg(tr!(
                "Hãy đăng nhập tài khoản OfficeLLM (Cài đặt > Tài khoản) để dùng model miễn phí.",
                "Sign in to your OfficeLLM account (Settings > Account) to use free models."
            )));
        }
        let list = entries(self.0);
        let model = resolve(self.0, &list, turn.options.model.as_deref())
            .filter(|_| self.configured())
            .ok_or(tr!(
                "Chưa thiết lập xong. Vào Cài đặt > AI trên máy để chọn model.",
                "Setup is not finished. Open Settings > AI providers to pick a model."
            ))?;
        let tools = turn.tools.as_ref().map(|t| t.url.clone());
        let mut env = turn.env.clone();
        if let Some(t) = &turn.tools {
            env.push((TOOL_TOKEN_ENV.into(), t.token.clone()));
        }
        let mut cfg = config(&list, &model, &turn.options, tools.as_deref());
        if let Some(note) = note_file(&turn.system_note) {
            cfg["instructions"] = json!([note.to_string_lossy()]);
        }
        env.push(("OPENCODE_CONFIG_CONTENT".into(), cfg.to_string()));
        for e in &list {
            env.push((e.key_env.clone(), e.secret.clone()));
        }
        env.push(("OPENCODE_DISABLE_AUTOUPDATE".into(), "1".into()));
        env.push(("OPENCODE_DISABLE_LSP_DOWNLOAD".into(), "1".into()));
        if let Some(root) = runtimes::root() {
            env.extend(isolated(&root.join(BIN).join("home")));
        }
        let refs: Vec<String> = turn
            .files
            .iter()
            .map(|f| file_ref_line(&f.name, &f.path))
            .collect();
        let body = if refs.is_empty() {
            turn.text.clone()
        } else {
            format!("{}\n\n{}", refs.join("\n"), turn.text)
        };
        let proc = spawn(
            &bin,
            &args(&model, &turn.session, turn.options.access),
            &turn.dir,
            &env,
        )?;
        proc.send(&body, true)?;
        let mut parser = Parser::default();
        Ok(proc.run(sink, None, move |v, _| parser.line(v)))
    }
}

fn tool(name: &str, p: &Value) -> (String, Value) {
    let s = |k: &str| p[k].clone();
    let (n, input) = match name {
        "bash" => (
            "Bash",
            json!({ "command": s("command"), "description": s("description") }),
        ),
        "read" => ("Read", json!({ "file_path": s("filePath") })),
        "write" => (
            "Write",
            json!({ "file_path": s("filePath"), "content": s("content") }),
        ),
        "edit" => (
            "Edit",
            json!({ "file_path": s("filePath"), "old_string": s("oldString"), "new_string": s("newString") }),
        ),
        "glob" => (
            "Glob",
            json!({ "pattern": s("pattern"), "path": s("path") }),
        ),
        "grep" => (
            "Grep",
            json!({ "pattern": s("pattern"), "path": s("path") }),
        ),
        "list" => ("LS", json!({ "path": s("path") })),
        "webfetch" => ("WebFetch", json!({ "url": s("url") })),
        "todowrite" => ("TodoWrite", json!({ "todos": s("todos") })),
        "apply_patch" => ("ApplyPatch", json!({ "patch": s("patchText") })),
        _ => return (name.to_string(), p.clone()),
    };
    (n.to_string(), input)
}

fn error_text(e: &Value) -> String {
    e["data"]["message"]
        .as_str()
        .or(e["message"].as_str())
        .or(e["name"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| tr!("AI báo lỗi", "The AI reported an error"))
}

#[derive(Default)]
pub(super) struct Parser {
    session: bool,
    tokens: u64,
    cost: f64,
}

impl Parser {
    pub fn line(&mut self, o: &Value) -> Vec<Step> {
        let ev = |e: ChatEvent| Step::Event(e);
        let mut out = vec![];
        if !self.session {
            if let Some(id) = o["sessionID"].as_str().filter(|s| !s.is_empty()) {
                self.session = true;
                out.push(ev(ChatEvent::Session { id: id.into() }));
            }
        }
        let part = &o["part"];
        match o["type"].as_str().unwrap_or("") {
            "text" => {
                let text = part["text"].as_str().unwrap_or("").trim();
                if !text.is_empty() {
                    out.push(ev(ChatEvent::Assistant { text: text.into() }));
                }
            }
            "reasoning" => {
                let text = part["text"].as_str().unwrap_or("").trim();
                if !text.is_empty() {
                    out.push(ev(ChatEvent::Thinking { text: text.into() }));
                }
            }
            "tool_use" => {
                let id = part["callID"]
                    .as_str()
                    .or(part["id"].as_str())
                    .unwrap_or("")
                    .to_string();
                let state = &part["state"];
                let raw = part["tool"].as_str().unwrap_or("tool");
                let invalid = raw == "invalid";
                let (name, input) = if invalid {
                    let wanted = state["input"]["tool"].as_str().unwrap_or("tool");
                    (wanted.to_string(), json!({}))
                } else {
                    tool(raw, &state["input"])
                };
                out.push(ev(ChatEvent::Tool {
                    id: id.clone(),
                    name,
                    input,
                }));
                let failed = invalid || state["status"].as_str() == Some("error");
                let body = state["error"]
                    .as_str()
                    .filter(|e| failed && !e.is_empty())
                    .or(state["output"].as_str())
                    .unwrap_or("");
                out.push(ev(ChatEvent::ToolResult {
                    id,
                    text: head(body, MAX_RESULT_TEXT),
                    is_error: failed,
                    images: vec![],
                }));
            }
            "step_finish" => {
                let t = &part["tokens"];
                self.tokens += ["input", "output", "reasoning"]
                    .iter()
                    .filter_map(|k| t[k].as_u64())
                    .sum::<u64>();
                self.cost += part["cost"].as_f64().unwrap_or(0.0);
                if part["reason"].as_str() == Some("stop") {
                    let mut meta = vec![tr!("{} token", "{} tokens", self.tokens)];
                    if self.cost > 0.0 {
                        meta.push(format!("${:.4}", self.cost));
                    }
                    out.push(ev(ChatEvent::Meta {
                        text: meta.join(" · "),
                    }));
                }
            }
            "error" => out.push(ev(ChatEvent::Error {
                text: error_text(&o["error"]),
            })),
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_session_text_tools_and_usage() {
        let mut p = Parser::default();
        let first = p.line(&json!({ "type": "step_start", "sessionID": "ses_1", "part": {} }));
        assert_eq!(
            first,
            vec![Step::Event(ChatEvent::Session { id: "ses_1".into() })]
        );
        assert!(p
            .line(&json!({ "type": "step_start", "sessionID": "ses_1", "part": {} }))
            .is_empty());
        assert_eq!(
            p.line(&json!({ "type": "text", "sessionID": "ses_1", "part": { "text": " Xong. " } })),
            vec![Step::Event(ChatEvent::Assistant {
                text: "Xong.".into()
            })]
        );
        let tool = p.line(&json!({ "type": "tool_use", "sessionID": "ses_1", "part": {
            "callID": "c1", "tool": "edit",
            "state": { "status": "completed", "input": { "filePath": "/p/a.tex", "oldString": "a", "newString": "b" }, "output": "ok" }
        }}));
        assert_eq!(
            tool,
            vec![
                Step::Event(ChatEvent::Tool {
                    id: "c1".into(),
                    name: "Edit".into(),
                    input: json!({ "file_path": "/p/a.tex", "old_string": "a", "new_string": "b" }),
                }),
                Step::Event(ChatEvent::ToolResult {
                    id: "c1".into(),
                    text: "ok".into(),
                    is_error: false,
                    images: vec![],
                }),
            ]
        );
        let failed = p.line(&json!({ "type": "tool_use", "part": {
            "callID": "c2", "tool": "bash",
            "state": { "status": "error", "input": { "command": "rm -rf x" }, "error": "denied" }
        }}));
        assert!(
            matches!(&failed[1], Step::Event(ChatEvent::ToolResult { is_error: true, text, .. }) if text == "denied")
        );
        assert!(p
            .line(&json!({ "type": "step_finish", "part": { "reason": "tool-calls", "tokens": { "input": 10, "output": 5 }, "cost": 0 } }))
            .is_empty());
        let end = p.line(&json!({ "type": "step_finish", "part": { "reason": "stop", "tokens": { "input": 20, "output": 5, "reasoning": 1 }, "cost": 0.001 } }));
        assert!(
            matches!(&end[0], Step::Event(ChatEvent::Meta { text }) if text.contains("41") && text.contains("$0.0010"))
        );
        assert_eq!(
            p.line(&json!({ "type": "error", "error": { "name": "APIError", "data": { "message": "Insufficient balance" } } })),
            vec![Step::Event(ChatEvent::Error { text: "Insufficient balance".into() })]
        );
    }

    const RECORDED: &str = r#"{"type":"step_start","timestamp":1796632113782,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"id":"prt_24f9e7270001JRYj7jG5AmDfjK","messageID":"msg_24f9e6f94001womypM2RSfG4kd","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","type":"step-start"}}
{"type":"tool_use","timestamp":1796632113794,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"type":"tool","tool":"write","callID":"call_1","state":{"status":"completed","input":{"filePath":"/p/hello.txt","content":"xin chao\n"},"output":"Wrote file successfully.","metadata":{"diagnostics":{},"filepath":"/p/hello.txt","exists":false,"truncated":false},"title":"p/hello.txt","time":{"start":1796632113780,"end":1796632113785}},"id":"prt_24f9e7271001sXGtOFypgjLDPN","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","messageID":"msg_24f9e6f94001womypM2RSfG4kd"}}
{"type":"step_finish","timestamp":1796632113794,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"id":"prt_24f9e727b0015WdFoJYsrttJtc","reason":"tool-calls","messageID":"msg_24f9e6f94001womypM2RSfG4kd","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","type":"step-finish","tokens":{"total":120,"input":100,"output":20,"reasoning":0,"cache":{"write":0,"read":0}},"cost":0}}
{"type":"step_start","timestamp":1796632113819,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"id":"prt_24f9e7292001zk6P0VECRBphvL","messageID":"msg_24f9e727f0017WzLnG2ljHsmBD","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","type":"step-start"}}
{"type":"text","timestamp":1796632113819,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"id":"prt_24f9e7294001S6q83A3R0MGat4","messageID":"msg_24f9e727f0017WzLnG2ljHsmBD","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","type":"text","text":"Đã tạo file hello.txt.","time":{"start":1796632113812,"end":1796632113813}}}
{"type":"step_finish","timestamp":1796632113819,"sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","part":{"id":"prt_24f9e72960015yP9bkKEozjWTc","reason":"stop","messageID":"msg_24f9e727f0017WzLnG2ljHsmBD","sessionID":"ses_db06191d8ffewZqUvpzPHDpVGK","type":"step-finish","tokens":{"total":160,"input":150,"output":10,"reasoning":0,"cache":{"write":0,"read":0}},"cost":0}}
{"type":"step_start","timestamp":1796632132225,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"id":"prt_24f9eba750016DVkYjO5wBJyl5","messageID":"msg_24f9eb964001o7QKgguQprJ0Ox","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","type":"step-start"}}
{"type":"tool_use","timestamp":1796632132226,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"type":"tool","tool":"invalid","callID":"call_1","state":{"status":"completed","input":{"tool":"write","error":"Model tried to call unavailable tool 'write'. Available tools: glob, grep, invalid, read, skill, task, todowrite, webfetch."},"output":"The arguments provided to the tool are invalid: Model tried to call unavailable tool 'write'. Available tools: glob, grep, invalid, read, skill, task, todowrite, webfetch.","metadata":{"truncated":false},"title":"Invalid Tool","time":{"start":1796632132218,"end":1796632132219}},"id":"prt_24f9eba770012KIPmKRWmqxDBe","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","messageID":"msg_24f9eb964001o7QKgguQprJ0Ox"}}
{"type":"step_finish","timestamp":1796632132226,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"id":"prt_24f9eba7c001FtsCNQH7f1N78J","reason":"tool-calls","messageID":"msg_24f9eb964001o7QKgguQprJ0Ox","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","type":"step-finish","tokens":{"total":120,"input":100,"output":20,"reasoning":0,"cache":{"write":0,"read":0}},"cost":0}}
{"type":"step_start","timestamp":1796632132239,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"id":"prt_24f9eba89001LCJxhpw1rjaTH2","messageID":"msg_24f9eba7f001HR6WGdeqmpvT0M","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","type":"step-start"}}
{"type":"text","timestamp":1796632132239,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"id":"prt_24f9eba89002Pda3fm42YkMSTs","messageID":"msg_24f9eba7f001HR6WGdeqmpvT0M","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","type":"text","text":"Đã tạo file hello.txt.","time":{"start":1796632132233,"end":1796632132234}}}
{"type":"step_finish","timestamp":1796632132239,"sessionID":"ses_db061478cffeIFCF3E5TLt4edn","part":{"id":"prt_24f9eba8b001QVFk9ZaCeiqBKZ","reason":"stop","messageID":"msg_24f9eba7f001HR6WGdeqmpvT0M","sessionID":"ses_db061478cffeIFCF3E5TLt4edn","type":"step-finish","tokens":{"total":160,"input":150,"output":10,"reasoning":0,"cache":{"write":0,"read":0}},"cost":0}}"#;

    #[test]
    fn reads_a_recorded_opencode_run() {
        let mut p = Parser::default();
        let steps: Vec<Step> = RECORDED
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .flat_map(|v| p.line(&v))
            .collect();
        let events: Vec<&ChatEvent> = steps
            .iter()
            .map(|s| match s {
                Step::Event(e) => e,
                _ => panic!("unexpected step"),
            })
            .collect();
        assert!(matches!(events[0], ChatEvent::Session { id } if id.starts_with("ses_")));
        assert!(
            matches!(events[1], ChatEvent::Tool { name, input, .. } if name == "Write" && input["file_path"] == "/p/hello.txt")
        );
        assert!(
            matches!(events[2], ChatEvent::ToolResult { is_error: false, text, .. } if text == "Wrote file successfully.")
        );
        assert!(
            matches!(events[3], ChatEvent::Assistant { text } if text == "Đã tạo file hello.txt.")
        );
        assert!(matches!(events[4], ChatEvent::Meta { text } if text.contains("280")));
        assert!(events
            .iter()
            .any(|e| matches!(e, ChatEvent::Tool { name, .. } if name == "write")));
        assert!(events.iter().any(|e| matches!(e, ChatEvent::ToolResult { is_error: true, text, .. } if text.contains("unavailable tool"))));
    }

    fn entry(id: &str, protocol: Protocol, models: &[&str], i: usize) -> Entry {
        Entry {
            id: format!("{PREFIX}{id}"),
            name: id.to_uppercase(),
            protocol,
            base_url: format!("https://{id}.example/v1"),
            models: models.iter().map(|m| m.to_string()).collect(),
            context: 64000,
            key_env: format!("{KEY_ENV}_{i}"),
            secret: "sk".into(),
        }
    }

    #[test]
    fn config_lists_every_provider_and_keeps_keys_out() {
        let list = vec![
            entry("deepseek", Protocol::Openai, &["deepseek-chat"], 0),
            entry(
                "claude-work",
                Protocol::Anthropic,
                &["claude-x", "claude-y"],
                1,
            ),
        ];
        let model = resolve(Mode::ApiKey, &list, Some("claude-work/claude-y")).unwrap();
        assert_eq!(model, "ofl-claude-work/claude-y");
        let c = config(
            &list,
            &model,
            &TurnOptions::default(),
            Some("http://127.0.0.1:9/mcp"),
        );
        let ds = &c["provider"]["ofl-deepseek"];
        assert_eq!(ds["npm"], "@ai-sdk/openai-compatible");
        assert_eq!(ds["options"]["apiKey"], format!("{{env:{KEY_ENV}_0}}"));
        let an = &c["provider"]["ofl-claude-work"];
        assert_eq!(an["npm"], "@ai-sdk/anthropic");
        assert_eq!(an["options"]["apiKey"], format!("{{env:{KEY_ENV}_1}}"));
        assert_eq!(an["models"]["claude-y"]["limit"]["output"], OUTPUT_LIMIT);
        assert!(!c.to_string().contains("\"sk\""));
        assert_eq!(c["model"], "ofl-claude-work/claude-y");
        assert_eq!(c["mcp"][TOOL_SERVER_NAME]["url"], "http://127.0.0.1:9/mcp");
        assert_eq!(c["permission"]["bash"]["sudo *"], "deny");
        assert_eq!(c["permission"]["bash"]["git push *"], "deny");
    }

    #[test]
    fn resolve_falls_back_to_the_first_model() {
        let list = vec![entry("a", Protocol::Openai, &["m1", "m2"], 0)];
        assert_eq!(resolve(Mode::ApiKey, &list, None).unwrap(), "ofl-a/m1");
        assert_eq!(
            resolve(Mode::ApiKey, &list, Some("gone/m9")).unwrap(),
            "ofl-a/m1"
        );
        assert_eq!(
            resolve(Mode::ApiKey, &list, Some("a/m2")).unwrap(),
            "ofl-a/m2"
        );
        assert!(resolve(Mode::ApiKey, &[], None).is_none());
        let ollama = vec![entry("ollama", Protocol::Openai, &["qwen3"], 0)];
        assert_eq!(
            resolve(Mode::Ollama, &ollama, Some("llama3.2")).unwrap(),
            "ofl-ollama/llama3.2"
        );
        assert_eq!(ollama_base(&Setup::default()), "http://localhost:11434/v1");
        let custom = Setup {
            base_url: "http://box:11434/v1/".into(),
            ..Setup::default()
        };
        assert_eq!(ollama_base(&custom), "http://box:11434/v1");
    }

    #[test]
    fn new_providers_get_unique_ids() {
        let mut list = vec![];
        let mut a = Provider {
            preset: "deepseek".into(),
            ..Provider::default()
        };
        assign_id(&list, &mut a);
        assert_eq!(a.id, "deepseek");
        list.push(a.clone());
        let mut b = Provider {
            preset: "deepseek".into(),
            ..Provider::default()
        };
        assign_id(&list, &mut b);
        assert_eq!(b.id, "deepseek-2");
        let mut c = Provider {
            name: "Máy chủ công ty / LLM".into(),
            ..Provider::default()
        };
        assign_id(&list, &mut c);
        assert_eq!(c.id, "m-y-ch-c-ng-ty-llm");
        let mut same = a.clone();
        assign_id(&list, &mut same);
        assert_eq!(same.id, "deepseek");
    }

    #[test]
    fn custom_providers_need_a_name_url_and_model() {
        let ok = normalize(Provider {
            preset: "anthropic".into(),
            protocol: Protocol::Openai,
            models: vec![" claude-x ".into(), "claude-x".into()],
            ..Provider::default()
        })
        .unwrap();
        assert_eq!(ok.protocol, Protocol::Anthropic);
        assert_eq!(ok.base_url, "https://api.anthropic.com/v1");
        assert_eq!(ok.models, vec!["claude-x".to_string()]);
        assert!(normalize(Provider {
            base_url: "http://x".into(),
            models: vec!["m".into()],
            ..Provider::default()
        })
        .is_err());
        assert!(normalize(Provider {
            name: "Box".into(),
            base_url: "http://x/".into(),
            ..Provider::default()
        })
        .is_err());
    }

    #[test]
    fn free_mode_needs_no_setup() {
        let list = entries(Mode::Free);
        assert_eq!(list.len(), 1);
        assert!(list[0].base_url.ends_with("/v1/free"));
        assert_eq!(reveal(&FREE_MODEL), "officellm");
        assert_ne!(&FREE_PATH, b"/v1/free");
        let model = resolve(Mode::Free, &list, None).unwrap();
        assert_eq!(model, "ofl-free/officellm");
        let c = config(&list, &model, &TurnOptions::default(), None);
        assert_eq!(
            c["provider"]["ofl-free"]["options"]["apiKey"],
            format!("{{env:{KEY_ENV}}}")
        );
        assert!(OpenCode(Mode::Free).configured());
    }

    #[test]
    fn args_resume_and_gate_permissions() {
        let a = args("ofl-ollama/qwen3:32b", "ses_9", Some(Access::Edit));
        assert!(a
            .windows(2)
            .any(|w| w == ["--model", "ofl-ollama/qwen3:32b"]));
        assert!(a.windows(2).any(|w| w == ["--session", "ses_9"]));
        assert!(a.contains(&"--auto".to_string()));
        let plan = args("m", "", Some(Access::Plan));
        assert!(!plan.contains(&"--auto".to_string()));
        assert!(!plan.contains(&"--session".to_string()));
    }
}
