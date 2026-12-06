use tauri::menu::{
    AboutMetadata, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Emitter, Runtime};

pub const MENU_EVENT: &str = "menu";
const FORWARDED: [&str; 26] = [
    "new_tab",
    "close_tab",
    "settings",
    "new_project",
    "open_file",
    "save_as",
    "export",
    "build",
    "reveal",
    "fork",
    "view_chat",
    "view_source",
    "view_truth",
    "view_resources",
    "view_history",
    "view_skills",
    "view_plugins",
    "toggle_panel",
    "search",
    "present",
    "prev_tab",
    "next_tab",
    "toggle_theme",
    "help_guide",
    "help_github",
    "help_feedback",
];

type Items<R> = Vec<Box<dyn IsMenuItem<R>>>;

fn item<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    label: String,
    accel: Option<&str>,
) -> tauri::Result<Box<dyn IsMenuItem<R>>> {
    Ok(Box::new(MenuItem::with_id(app, id, label, true, accel)?))
}

fn sep<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Box<dyn IsMenuItem<R>>> {
    Ok(Box::new(PredefinedMenuItem::separator(app)?))
}

fn submenu<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    items: Items<R>,
) -> tauri::Result<Submenu<R>> {
    let refs: Vec<&dyn IsMenuItem<R>> = items.iter().map(|b| b.as_ref()).collect();
    Submenu::with_items(app, label, true, &refs)
}

const REPO: &str = "https://github.com/tony-antonelli/officellm";

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = app.package_info().name.clone();
    let about = AboutMetadata {
        name: Some(name.clone()),
        version: Some(app.package_info().version.to_string()),
        copyright: Some("© 2026 Tony".into()),
        credits: Some(format!("From Tony with Love ❤️\n{REPO}")),
        comments: Some("From Tony with Love ❤️".into()),
        website: Some(REPO.into()),
        website_label: Some("GitHub".into()),
        icon: app.default_window_icon().cloned(),
        ..Default::default()
    };
    let app_menu = submenu(
        app,
        &name,
        vec![
            Box::new(PredefinedMenuItem::about(app, None, Some(about))?),
            sep(app)?,
            item(
                app,
                "settings",
                tr!("Cài đặt…", "Settings…"),
                Some("CmdOrCtrl+,"),
            )?,
            sep(app)?,
            Box::new(PredefinedMenuItem::services(app, None)?),
            sep(app)?,
            Box::new(PredefinedMenuItem::hide(app, None)?),
            Box::new(PredefinedMenuItem::hide_others(app, None)?),
            Box::new(PredefinedMenuItem::show_all(app, None)?),
            sep(app)?,
            Box::new(PredefinedMenuItem::quit(app, None)?),
        ],
    )?;
    let file = submenu(
        app,
        &tr!("Tệp", "File"),
        vec![
            item(
                app,
                "new_tab",
                tr!("Tab mới", "New Tab"),
                Some("CmdOrCtrl+T"),
            )?,
            item(
                app,
                "new_project",
                tr!("Dự án mới…", "New Project…"),
                Some("CmdOrCtrl+N"),
            )?,
            item(
                app,
                "open_file",
                tr!("Mở tệp .oflm…", "Open .oflm File…"),
                Some("CmdOrCtrl+O"),
            )?,
            sep(app)?,
            item(
                app,
                "save_as",
                tr!("Lưu thành tệp .oflm…", "Save as .oflm File…"),
                Some("CmdOrCtrl+Shift+S"),
            )?,
            item(
                app,
                "export",
                tr!("Xuất PDF / HTML…", "Export PDF / HTML…"),
                Some("CmdOrCtrl+E"),
            )?,
            item(
                app,
                "build",
                tr!("Dựng lại bản xem trước", "Rebuild Preview"),
                Some("CmdOrCtrl+B"),
            )?,
            sep(app)?,
            item(
                app,
                "fork",
                tr!("Tạo bản sao của dự án", "Fork a Copy"),
                None,
            )?,
            item(
                app,
                "reveal",
                tr!("Hiện trong Finder", "Reveal in Finder"),
                Some("CmdOrCtrl+Alt+R"),
            )?,
            sep(app)?,
            item(
                app,
                "close_tab",
                tr!("Đóng tab", "Close Tab"),
                Some("CmdOrCtrl+W"),
            )?,
        ],
    )?;
    let edit = submenu(
        app,
        &tr!("Sửa", "Edit"),
        vec![
            Box::new(PredefinedMenuItem::undo(app, None)?),
            Box::new(PredefinedMenuItem::redo(app, None)?),
            sep(app)?,
            Box::new(PredefinedMenuItem::cut(app, None)?),
            Box::new(PredefinedMenuItem::copy(app, None)?),
            Box::new(PredefinedMenuItem::paste(app, None)?),
            Box::new(PredefinedMenuItem::select_all(app, None)?),
            sep(app)?,
            item(
                app,
                "search",
                tr!("Tìm cuộc trò chuyện…", "Find Conversation…"),
                Some("CmdOrCtrl+K"),
            )?,
        ],
    )?;
    let view = submenu(
        app,
        &tr!("Xem", "View"),
        vec![
            item(app, "view_chat", tr!("Trò chuyện", "Chat"), None)?,
            item(app, "view_source", tr!("Mã nguồn", "Source"), None)?,
            item(app, "view_truth", tr!("Tri thức", "Knowledge"), None)?,
            item(
                app,
                "view_resources",
                tr!("Ảnh & tệp", "Images & Files"),
                None,
            )?,
            item(
                app,
                "view_history",
                tr!("Lịch sử phiên bản", "Version History"),
                None,
            )?,
            item(app, "view_skills", tr!("Skills", "Skills"), None)?,
            item(app, "view_plugins", tr!("Plugin", "Plugins"), None)?,
            sep(app)?,
            item(
                app,
                "toggle_panel",
                tr!("Ẩn/hiện thanh bên", "Toggle Sidebar"),
                Some("CmdOrCtrl+\\"),
            )?,
            item(app, "present", tr!("Trình chiếu", "Present"), None)?,
            item(
                app,
                "toggle_theme",
                tr!("Đổi giao diện sáng/tối", "Toggle Light/Dark"),
                None,
            )?,
            sep(app)?,
            item(
                app,
                "prev_tab",
                tr!("Tab trước", "Previous Tab"),
                Some("CmdOrCtrl+Shift+["),
            )?,
            item(
                app,
                "next_tab",
                tr!("Tab sau", "Next Tab"),
                Some("CmdOrCtrl+Shift+]"),
            )?,
            sep(app)?,
            Box::new(PredefinedMenuItem::fullscreen(app, None)?),
        ],
    )?;
    let close = tr!("Đóng cửa sổ", "Close Window");
    let window = submenu(
        app,
        &tr!("Cửa sổ", "Window"),
        vec![
            Box::new(PredefinedMenuItem::minimize(app, None)?),
            Box::new(PredefinedMenuItem::maximize(app, None)?),
            sep(app)?,
            Box::new(PredefinedMenuItem::close_window(app, Some(&close))?),
        ],
    )?;
    let help = submenu(
        app,
        &tr!("Trợ giúp", "Help"),
        vec![
            item(
                app,
                "help_guide",
                tr!("Hướng dẫn sử dụng", "User Guide"),
                None,
            )?,
            item(
                app,
                "help_github",
                tr!("OfficeLLM trên GitHub", "OfficeLLM on GitHub"),
                None,
            )?,
            sep(app)?,
            item(
                app,
                "help_feedback",
                tr!("Gửi góp ý…", "Send Feedback…"),
                None,
            )?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window, &help])
}

pub fn forward<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    if FORWARDED.contains(&id) {
        let _ = app.emit(MENU_EVENT, id);
    }
}

#[cfg(target_os = "windows")]
pub fn frameless<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_decorations(false);
        let _ = w.set_shadow(true);
        let _ = w.hide_menu();
    }
}

#[cfg(not(target_os = "windows"))]
pub fn frameless<R: Runtime>(_app: &AppHandle<R>) {}
