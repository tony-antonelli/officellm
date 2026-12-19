use std::sync::Arc;

use tauri::State;

use crate::application::remote_control::{ControlState, RemoteControl};
use crate::error::AppResult;

type Control<'a> = State<'a, Arc<RemoteControl>>;

#[tauri::command]
pub async fn control_state(c: Control<'_>) -> AppResult<ControlState> {
    let c = c.inner().clone();
    super::off_ui(move || Ok(c.state())).await
}

#[tauri::command]
pub async fn control_set(
    c: Control<'_>,
    on: Option<bool>,
    name: Option<String>,
) -> AppResult<ControlState> {
    let c = c.inner().clone();
    super::off_ui(move || c.set(on, name)).await
}

#[tauri::command]
pub async fn control_renew(c: Control<'_>) -> AppResult<ControlState> {
    let c = c.inner().clone();
    super::off_ui(move || c.renew()).await
}
