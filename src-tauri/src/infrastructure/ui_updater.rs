use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::cloud_api::api_base;
use super::hot_ui::{valid_id, BundleRef, BundleStore};
use crate::error::{AppError, AppResult};

const MAX_BUNDLE: u64 = 100 * 1024 * 1024;
const FIRST_CHECK: Duration = Duration::from_secs(8);
const EVERY: Duration = Duration::from_secs(30 * 60);
const WATCHDOG: Duration = Duration::from_secs(30);
pub const EVENT: &str = "ui-update";

#[derive(Debug, Deserialize)]
struct Remote {
    id: String,
    version: String,
    #[serde(default)]
    message: String,
    sha256: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct Answer {
    bundle: Option<Remote>,
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Disabled,
    UpToDate,
    Skipped,
    Staged,
    Applied,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub version: Option<String>,
    pub message: String,
    pub force: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiInfo {
    pub enabled: bool,
    pub channel: String,
    pub app_version: String,
    pub bundle: Option<BundleRef>,
    pub staged: Option<BundleRef>,
    pub pending: bool,
}

pub struct UiUpdater {
    store: Arc<BundleStore>,
    enabled: bool,
    base: String,
    channel: String,
    agent: ureq::Agent,
    busy: AtomicBool,
}

pub fn channel() -> String {
    std::env::var("OFFICELLM_UI_CHANNEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| option_env!("OFFICELLM_UI_CHANNEL").map(str::to_string))
        .unwrap_or_else(|| "stable".to_string())
}

pub fn enabled() -> bool {
    !tauri::is_dev()
        && !super::app_updater::store_build()
        && std::env::var("OFFICELLM_UI_UPDATES")
            .map(|v| v != "0")
            .unwrap_or(true)
}

impl UiUpdater {
    pub fn new(store: Arc<BundleStore>, enabled: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        Self {
            store,
            enabled,
            base: api_base(),
            channel: channel(),
            agent,
            busy: AtomicBool::new(false),
        }
    }

    pub fn info<R: Runtime>(&self, app: &AppHandle<R>) -> UiInfo {
        UiInfo {
            enabled: self.enabled,
            channel: self.channel.clone(),
            app_version: app.package_info().version.to_string(),
            bundle: self.store.active(),
            staged: self.store.staged().map(|s| {
                s.unwrap_or(BundleRef {
                    id: "builtin".to_string(),
                    version: String::new(),
                })
            }),
            pending: self.store.pending(),
        }
    }

    pub fn ready(&self) -> bool {
        self.store.confirm()
    }

    pub fn start<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) {
        if !self.enabled {
            return;
        }
        if let Some(b) = self.store.active().filter(|_| self.store.pending()) {
            self.watch(app, b.id);
        }
        let me = self.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FIRST_CHECK);
            loop {
                if let Err(e) = me.check(&app) {
                    eprintln!("officellm ui update: {e}");
                }
                std::thread::sleep(EVERY);
            }
        });
    }

    fn watch<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>, id: String) {
        let me = self.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(WATCHDOG);
            if me.store.revert_if_pending(&id) {
                eprintln!("officellm ui update: bundle {id} did not start, going back");
                reload(&app);
            }
        });
    }

    fn fetch(&self, app_version: &str) -> AppResult<Answer> {
        let current = self.store.active().map(|b| b.id).unwrap_or_default();
        let url = format!(
            "{}/v1/app/update?channel={}&appVersion={}&bundleId={}",
            self.base, self.channel, app_version, current
        );
        let mut r = self
            .agent
            .get(&url)
            .call()
            .map_err(|e| AppError::msg(e.to_string()))?;
        r.body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_json()
            .map_err(|e| AppError::msg(e.to_string()))
    }

    fn download(&self, b: &Remote) -> AppResult<Vec<u8>> {
        if b.size > MAX_BUNDLE {
            return Err(AppError::msg(tr!(
                "Bản cập nhật quá lớn.",
                "The update is too large."
            )));
        }
        let url = format!("{}/v1/app/bundles/{}/archive", self.base, b.id);
        let mut r = self
            .agent
            .get(&url)
            .call()
            .map_err(|e| AppError::msg(e.to_string()))?;
        let bytes = r
            .body_mut()
            .with_config()
            .limit(MAX_BUNDLE)
            .read_to_vec()
            .map_err(|e| AppError::msg(e.to_string()))?;
        if bytes.len() as u64 != b.size {
            return Err(AppError::msg(tr!(
                "Bản cập nhật tải về chưa đủ.",
                "The update download is incomplete."
            )));
        }
        Ok(bytes)
    }

    pub fn check<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) -> AppResult<Outcome> {
        if !self.enabled {
            return Ok(Outcome::Disabled);
        }
        if self.busy.swap(true, Ordering::SeqCst) {
            return Ok(Outcome::Skipped);
        }
        let out = self.run(app);
        self.busy.store(false, Ordering::SeqCst);
        out
    }

    fn run<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) -> AppResult<Outcome> {
        let app_version = app.package_info().version.to_string();
        let mut answer = self.fetch(&app_version)?;
        if answer
            .bundle
            .as_ref()
            .is_some_and(|b| super::hot_ui::older_than_app(&b.version, &app_version))
        {
            answer.bundle = None;
            answer.force = false;
        }
        let target = answer.bundle.as_ref().map(|b| b.id.clone());
        let current = self.store.active().map(|b| b.id);
        if target == current {
            if self.store.staged().is_some() {
                self.store.unstage();
            }
            return Ok(Outcome::UpToDate);
        }
        if let Some(b) = &answer.bundle {
            if !valid_id(&b.id) || self.store.failed(&b.id) {
                return Ok(Outcome::Skipped);
            }
            if !self.store.has(&b.id) {
                let bytes = self.download(b)?;
                self.store.add(&b.id, &b.version, &bytes, &b.sha256)?;
            }
        }
        let staged = self.store.staged().map(|s| s.map(|b| b.id));
        let notice = Notice {
            version: answer.bundle.as_ref().map(|b| b.version.clone()),
            message: answer
                .bundle
                .as_ref()
                .map(|b| b.message.clone())
                .unwrap_or_default(),
            force: answer.force,
        };
        if answer.force {
            self.apply_to(app, target.as_deref());
            let _ = app.emit(EVENT, notice);
            return Ok(Outcome::Applied);
        }
        self.store.stage(target.as_deref());
        if staged != Some(target) {
            let _ = app.emit(EVENT, notice);
        }
        Ok(Outcome::Staged)
    }

    fn apply_to<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>, target: Option<&str>) -> bool {
        if !self.store.switch(target) {
            return false;
        }
        if let Some(id) = target {
            self.watch(app, id.to_string());
        }
        reload(app);
        true
    }

    pub fn apply<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) -> bool {
        match self.store.staged() {
            Some(target) => {
                let id = target.map(|b| b.id);
                self.apply_to(app, id.as_deref())
            }
            None => false,
        }
    }
}

fn reload<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.reload();
    }
}
