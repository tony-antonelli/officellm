use tauri::{Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::error::{AppError, AppResult};

const MAIN: &str = "main";
const AUDIENCE: &str = "audience";
const CLOSED: &str = "audience-closed";

fn fail(e: tauri::Error) -> AppError {
    AppError::msg(e.to_string())
}

fn close(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(AUDIENCE) {
        let _ = w.destroy();
    }
}

/// Opens the slide show on another monitor. Returns false when there is only one.
#[tauri::command]
pub async fn present_open(app: tauri::AppHandle) -> AppResult<bool> {
    let main = app
        .get_webview_window(MAIN)
        .ok_or_else(|| AppError::msg("main window"))?;
    if app.get_webview_window(AUDIENCE).is_some() {
        return Ok(true);
    }
    let here = main.current_monitor().map_err(fail)?;
    let Some(here) = here.map(|m| *m.position()) else {
        return Ok(false);
    };
    let monitors = main.available_monitors().map_err(fail)?;
    let Some(other) = monitors.iter().find(|m| *m.position() != here) else {
        return Ok(false);
    };
    let at = other.position().to_logical::<f64>(other.scale_factor());
    let size = other.size().to_logical::<f64>(other.scale_factor());
    let w = WebviewWindowBuilder::new(&app, AUDIENCE, WebviewUrl::default())
        .title("OfficeLLM")
        .position(at.x, at.y)
        .inner_size(size.width, size.height)
        .decorations(false)
        .skip_taskbar(true)
        .visible(false)
        .build()
        .map_err(fail)?;
    let handle = app.clone();
    w.on_window_event(move |e| {
        if matches!(e, WindowEvent::Destroyed) {
            let _ = handle.emit_to(MAIN, CLOSED, ());
        }
    });
    let shown = (|| {
        w.set_position(PhysicalPosition::new(other.position().x, other.position().y))?;
        w.show()?;
        // Showing the window brings its menu bar back on Linux, so hide it afterwards.
        #[cfg(not(target_os = "macos"))]
        w.hide_menu()?;
        // Simple fullscreen on macOS keeps the main window usable when displays share one Space.
        w.set_simple_fullscreen(true)?;
        main.set_focus()
    })();
    if let Err(e) = shown {
        close(&app);
        return Err(fail(e));
    }
    Ok(true)
}

#[tauri::command]
pub async fn present_close(app: tauri::AppHandle) {
    close(&app);
}

pub fn follow_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let app = app.clone();
        w.on_window_event(move |e| {
            if matches!(e, WindowEvent::Destroyed) {
                close(&app);
            }
        });
    }
}
