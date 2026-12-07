use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};
use crate::infrastructure::llm::opencode::{self, Protocol, Provider, Setup};
use crate::infrastructure::{llm, runtimes};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub id: String,
    pub path: Option<String>,
    pub managed: bool,
    pub can_install: bool,
    pub logged_in: Option<bool>,
}

fn can_install(id: &str) -> bool {
    matches!(id, "codex" | "claude" | "copilot")
}

fn supported(id: &str) -> AppResult<()> {
    if can_install(id) {
        Ok(())
    } else {
        Err(AppError::msg(tr!(
            "Chưa hỗ trợ kết nối tự động cho {}.",
            "Automatic connection is not supported for {} yet.",
            id
        )))
    }
}

fn changed(app: &AppHandle, id: &str) {
    llm::forget(id);
    let _ = app.emit("llms-changed", id);
}

fn status(id: &str) -> RuntimeStatus {
    llm::forget(id);
    let path = llm::locate(id);
    let managed = path.is_some() && path == runtimes::managed(id);
    let logged_in = path.as_deref().map(|p| runtimes::logged_in(id, p));
    RuntimeStatus {
        id: id.into(),
        path: path.map(|p| p.display().to_string()),
        managed,
        can_install: can_install(id),
        logged_in,
    }
}

#[tauri::command]
pub async fn runtime_status(id: String) -> AppResult<RuntimeStatus> {
    super::off_ui(move || Ok(status(&id))).await
}

#[tauri::command]
pub async fn runtime_install(app: AppHandle, id: String) -> AppResult<RuntimeStatus> {
    supported(&id)?;
    super::off_ui(move || {
        runtimes::install(&id, &|p| {
            let _ = app.emit("runtime-progress", p);
        })?;
        let s = status(&id);
        changed(&app, &id);
        Ok(s)
    })
    .await
}

#[tauri::command]
pub async fn runtime_login(app: AppHandle, id: String) -> AppResult<RuntimeStatus> {
    supported(&id)?;
    super::off_ui(move || {
        llm::forget(&id);
        let bin = llm::locate(&id).ok_or_else(|| {
            AppError::msg(tr!(
                "Chưa có {} trên máy.",
                "{} is not on this computer.",
                id
            ))
        })?;
        runtimes::login(&id, &bin, &|url| {
            let _ = app.opener().open_url(url, None::<&str>);
        })?;
        let s = status(&id);
        changed(&app, &id);
        Ok(s)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiPreset {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub model: String,
    pub key_url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProviderView {
    #[serde(flatten)]
    pub provider: Provider,
    pub label: String,
    pub has_key: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiProviders {
    pub providers: Vec<ApiProviderView>,
    pub presets: Vec<ApiPreset>,
    pub installed: bool,
}

fn ensure_runner(app: &AppHandle, id: &str) -> AppResult<()> {
    if opencode::binary().is_none() {
        runtimes::install(opencode::BIN, &|mut p| {
            p.id = id.to_string();
            let _ = app.emit("runtime-progress", p);
        })?;
    }
    changed(app, id);
    Ok(())
}

#[tauri::command]
pub async fn api_providers() -> AppResult<ApiProviders> {
    super::off_ui(|| {
        Ok(ApiProviders {
            providers: opencode::providers()
                .into_iter()
                .map(|p| ApiProviderView {
                    label: p.label(),
                    has_key: opencode::provider_key(&p.id).is_some(),
                    provider: p,
                })
                .collect(),
            presets: opencode::PRESETS
                .iter()
                .map(|p| ApiPreset {
                    id: p.id.into(),
                    name: p.name.into(),
                    protocol: p.protocol,
                    base_url: p.base_url.into(),
                    model: p.model.into(),
                    key_url: p.key_url.into(),
                })
                .collect(),
            installed: opencode::binary().is_some(),
        })
    })
    .await
}

#[tauri::command]
pub async fn api_provider_models(
    protocol: Protocol,
    base_url: String,
    key: Option<String>,
    id: Option<String>,
) -> AppResult<Vec<String>> {
    super::off_ui(move || {
        let key = key
            .filter(|k| !k.trim().is_empty())
            .or_else(|| id.as_deref().and_then(opencode::provider_key))
            .ok_or_else(|| AppError::msg(tr!("Hãy dán API key.", "Paste an API key.")))?;
        opencode::list_api(protocol, &base_url, &key)
    })
    .await
}

#[tauri::command]
pub async fn api_provider_save(
    app: AppHandle,
    provider: Provider,
    key: Option<String>,
) -> AppResult<Provider> {
    super::off_ui(move || {
        let saved = opencode::upsert(provider, key.as_deref())?;
        ensure_runner(&app, opencode::Mode::ApiKey.id())?;
        Ok(saved)
    })
    .await
}

#[tauri::command]
pub async fn api_provider_remove(app: AppHandle, id: String) -> AppResult<()> {
    super::off_ui(move || {
        opencode::remove(&id)?;
        changed(&app, opencode::Mode::ApiKey.id());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn free_enable(app: AppHandle) -> AppResult<()> {
    super::off_ui(move || ensure_runner(&app, opencode::Mode::Free.id())).await
}

#[tauri::command]
pub async fn ollama_setup() -> AppResult<Setup> {
    super::off_ui(|| Ok(opencode::load_ollama().unwrap_or_default())).await
}

#[tauri::command]
pub async fn ollama_models(base_url: String) -> AppResult<Vec<String>> {
    super::off_ui(move || opencode::list_ollama(&base_url)).await
}

#[tauri::command]
pub async fn ollama_save(app: AppHandle, setup: Setup) -> AppResult<()> {
    super::off_ui(move || {
        if setup.model.trim().is_empty() {
            return Err(AppError::msg(tr!("Hãy chọn một model.", "Pick a model.")));
        }
        opencode::save_ollama(&Setup {
            base_url: setup.base_url.trim().to_string(),
            model: setup.model.trim().to_string(),
        })?;
        ensure_runner(&app, opencode::Mode::Ollama.id())
    })
    .await
}
