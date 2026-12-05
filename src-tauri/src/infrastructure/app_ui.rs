use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::error::{AppError, AppResult};
use crate::ports::AppUi;

pub const APP_ACTION_EVENT: &str = "app-action";

pub struct TauriUi {
    app: AppHandle,
}

impl TauriUi {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

fn trash_dir() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    if cfg!(target_os = "macos") {
        Some(home.join(".Trash"))
    } else if cfg!(target_os = "linux") {
        Some(home.join(".local/share/Trash/files"))
    } else {
        None
    }
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{name} {n}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

pub fn move_to_trash(path: &Path, trash: &Path) -> AppResult<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| AppError::msg("Bad path"))?
        .to_string_lossy()
        .to_string();
    std::fs::create_dir_all(trash)?;
    let dest = free_name(trash, &name);
    std::fs::rename(path, &dest).map_err(|e| {
        AppError::msg(tr!(
            "Không chuyển được vào Thùng rác: {}",
            "Could not move to the Trash: {}",
            e
        ))
    })?;
    Ok(dest)
}

pub(crate) fn trash_path(path: &Path) -> bool {
    trash_dir().is_some_and(|t| move_to_trash(path, &t).is_ok())
}

impl AppUi for TauriUi {
    fn confirm(&self, message: &str) -> bool {
        self.app
            .dialog()
            .message(message)
            .title("OfficeLLM")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancel)
            .blocking_show()
    }

    fn action(&self, action: Value) {
        let _ = self.app.emit(APP_ACTION_EVENT, action);
    }

    fn trash(&self, path: &Path) -> AppResult<()> {
        let trash = trash_dir().ok_or_else(|| {
            AppError::msg(tr!(
                "Trên máy này, trợ lý chưa xoá được dự án. Hãy tự xoá thư mục dự án.",
                "Deleting projects from the assistant is not supported on this system."
            ))
        })?;
        move_to_trash(path, &trash).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_keeps_both_when_names_clash() {
        let root =
            std::env::temp_dir().join(format!("officellm-trash-{}", crate::shared::new_id()));
        let trash = root.join("trash");
        for _ in 0..2 {
            let p = root.join("Đồ án");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("a.tex"), "x").unwrap();
            move_to_trash(&p, &trash).unwrap();
            assert!(!p.exists());
        }
        assert!(trash.join("Đồ án").join("a.tex").is_file());
        assert!(trash.join("Đồ án 2").join("a.tex").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
