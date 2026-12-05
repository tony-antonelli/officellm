use serde_json::json;
use tauri::{AppHandle, Emitter};

use crate::domain::build::BuildState;
use crate::domain::chat::ChatEvent;
use crate::domain::sync::{FetchProgress, Presence, SyncStatus, Transfer};
use crate::ports::EventSink;

pub const CHAT_EVENT: &str = "chat";
pub const BUILD_EVENT: &str = "build";
pub const SYNC_EVENT: &str = "sync";
pub const PRESENCE_EVENT: &str = "presence";
pub const FETCH_EVENT: &str = "fetch";
pub const TRANSFER_EVENT: &str = "transfer";

pub struct TauriEvents {
    app: AppHandle,
}

impl TauriEvents {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl EventSink for TauriEvents {
    fn chat(&self, conv: &str, ev: &ChatEvent) {
        let _ = self.app.emit(CHAT_EVENT, json!({ "conv": conv, "ev": ev }));
    }

    fn build(&self, state: &BuildState) {
        let _ = self.app.emit(BUILD_EVENT, state);
    }

    fn sync(&self, status: &SyncStatus) {
        let _ = self.app.emit(SYNC_EVENT, status);
    }

    fn presence(&self, presence: &Presence) {
        let _ = self.app.emit(PRESENCE_EVENT, presence);
    }

    fn fetch(&self, progress: &FetchProgress) {
        let _ = self.app.emit(FETCH_EVENT, progress);
    }

    fn transfer(&self, transfer: &Transfer) {
        let _ = self.app.emit(TRANSFER_EVENT, transfer);
    }
}
