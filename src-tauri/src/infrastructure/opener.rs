use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};
use crate::ports::UrlOpener;

pub struct BrowserOpener {
    app: AppHandle,
}

impl BrowserOpener {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl UrlOpener for BrowserOpener {
    fn open(&self, url: &str) -> AppResult<()> {
        self.app.opener().open_url(url, None::<&str>).map_err(|e| {
            AppError::msg(tr!(
                "Không mở được trình duyệt: {}",
                "Could not open the browser: {}",
                e
            ))
        })
    }
}
