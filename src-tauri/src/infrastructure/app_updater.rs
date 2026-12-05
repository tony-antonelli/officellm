use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use super::cloud_api::api_base;
use super::ui_updater::channel;
use crate::error::{AppError, AppResult};

pub const EVENT: &str = "app-update";
pub const PROGRESS: &str = "app-update-progress";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppRelease {
    pub version: String,
    pub current: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub enabled: bool,
    pub current: String,
    pub available: Option<AppRelease>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

pub fn store_build() -> bool {
    matches!(option_env!("OFFICELLM_DISTRIBUTION"), Some("store"))
}

pub fn enabled() -> bool {
    !tauri::is_dev()
        && !store_build()
        && std::env::var("OFFICELLM_APP_UPDATES")
            .map(|v| v != "0")
            .unwrap_or(true)
}

pub fn endpoint(base: &str, channel: &str) -> String {
    format!("{base}/v1/app/release/{{{{target}}}}-{{{{arch}}}}/{{{{current_version}}}}?channel={channel}")
}

fn release(u: &Update) -> AppRelease {
    AppRelease {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone().unwrap_or_default(),
    }
}

pub struct AppUpdater {
    enabled: bool,
    pending: Mutex<Option<Update>>,
    busy: AtomicBool,
}

impl AppUpdater {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            pending: Mutex::new(None),
            busy: AtomicBool::new(false),
        }
    }

    pub fn info<R: Runtime>(&self, app: &AppHandle<R>) -> AppUpdateInfo {
        AppUpdateInfo {
            enabled: self.enabled,
            current: app.package_info().version.to_string(),
            available: self
                .pending
                .lock()
                .ok()
                .and_then(|p| p.as_ref().map(release)),
        }
    }

    pub fn start<R: Runtime>(self: &std::sync::Arc<Self>, app: &AppHandle<R>) {
        if !self.enabled {
            return;
        }
        let me = self.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            loop {
                if let Err(e) = tauri::async_runtime::block_on(me.check(&app)) {
                    eprintln!("officellm app update: {e}");
                }
                std::thread::sleep(EVERY);
            }
        });
    }

    pub async fn check<R: Runtime>(&self, app: &AppHandle<R>) -> AppResult<Option<AppRelease>> {
        if !self.enabled {
            return Ok(None);
        }
        let url = Url::parse(&endpoint(&api_base(), &channel()))
            .map_err(|e| AppError::msg(e.to_string()))?;
        let updater = app
            .updater_builder()
            .endpoints(vec![url])
            .map_err(|e| AppError::msg(e.to_string()))?
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| AppError::msg(e.to_string()))?;
        let found = updater
            .check()
            .await
            .map_err(|e| AppError::msg(e.to_string()))?;
        let info = found.as_ref().map(release);
        let changed = {
            let mut pending = self
                .pending
                .lock()
                .map_err(|e| AppError::msg(e.to_string()))?;
            let before = pending.as_ref().map(release);
            *pending = found;
            before != info
        };
        if let (true, Some(r)) = (changed, info.as_ref()) {
            let _ = app.emit(EVENT, r);
        }
        Ok(info)
    }

    pub async fn install<R: Runtime>(&self, app: &AppHandle<R>) -> AppResult<()> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(AppError::msg("Đang cài bản cập nhật."));
        }
        let result = self.download(app).await;
        self.busy.store(false, Ordering::SeqCst);
        result?;
        app.restart();
    }

    async fn download<R: Runtime>(&self, app: &AppHandle<R>) -> AppResult<()> {
        let update = self
            .pending
            .lock()
            .map_err(|e| AppError::msg(e.to_string()))?
            .clone()
            .ok_or_else(|| AppError::msg("Không có bản cập nhật nào."))?;
        let mut done = 0u64;
        let emitter = app.clone();
        update
            .download_and_install(
                move |chunk, total| {
                    done += chunk as u64;
                    let _ = emitter.emit(PROGRESS, Progress { done, total });
                },
                || {},
            )
            .await
            .map_err(|e| AppError::msg(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endpoint_leaves_the_updater_placeholders_in_place() {
        assert_eq!(
            endpoint("https://api.test", "stable"),
            "https://api.test/v1/app/release/{{target}}-{{arch}}/{{current_version}}?channel=stable"
        );
    }
}
