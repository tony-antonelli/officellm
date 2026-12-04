use tauri::AppHandle;

use crate::error::{AppError, AppResult};
use crate::infrastructure::menu;

#[tauri::command]
pub fn set_language(app: AppHandle, lang: String) -> AppResult<()> {
    crate::shared::set_language(&lang);
    let m = menu::build(&app).map_err(|e| AppError::msg(e.to_string()))?;
    app.set_menu(m).map_err(|e| AppError::msg(e.to_string()))?;
    Ok(())
}
