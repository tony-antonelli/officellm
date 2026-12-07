use std::sync::Arc;
use tauri::{AppHandle, State};

use super::AppState;
use crate::application::account::AccountService;
use crate::domain::account::{Account, AccountState};
use crate::error::{AppError, AppResult};

async fn blocking<T: Send + 'static>(
    s: &State<'_, AppState>,
    f: impl FnOnce(Arc<AccountService>) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    let svc = s.accounts.clone();
    tauri::async_runtime::spawn_blocking(move || f(svc))
        .await
        .map_err(|e| AppError::msg(e.to_string()))?
}

#[tauri::command]
pub fn account_state(s: State<'_, AppState>) -> AppResult<AccountState> {
    s.accounts.state()
}

#[tauri::command]
pub fn account_finish_onboarding(s: State<'_, AppState>) -> AppResult<AccountState> {
    s.accounts.finish_onboarding()
}

#[tauri::command]
pub async fn reset_settings(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
) -> AppResult<AccountState> {
    use tauri::Emitter;
    let s = s.inner().clone();
    super::off_ui(move || {
        crate::infrastructure::llm::opencode::reset_all()?;
        for id in ["apikey", "ollama", "free"] {
            crate::infrastructure::llm::forget(id);
        }
        let _ = app.emit("llms-changed", "apikey");
        s.accounts.reset_onboarding()
    })
    .await
}

#[tauri::command]
pub async fn account_login(
    app: AppHandle,
    s: State<'_, AppState>,
    provider: String,
) -> AppResult<Account> {
    let result = blocking(&s, move |svc| svc.login(&provider)).await;
    crate::focus_main(&app);
    result
}

#[tauri::command]
pub fn account_cancel_login(s: State<'_, AppState>) {
    s.accounts.cancel_login();
}

#[tauri::command]
pub async fn account_refresh(s: State<'_, AppState>) -> AppResult<Option<Account>> {
    blocking(&s, |svc| svc.refresh()).await
}

#[tauri::command]
pub async fn account_logout(s: State<'_, AppState>) -> AppResult<()> {
    blocking(&s, |svc| svc.logout()).await
}
