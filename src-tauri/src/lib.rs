mod chat;
mod compile;
mod project;
mod util;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    util::fix_path_env();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(compile::Builds::default())
        .manage(chat::Chats::default())
        .invoke_handler(tauri::generate_handler![
            project::list_recent,
            project::remove_recent,
            project::list_templates,
            project::default_parent_dir,
            project::create_project,
            project::open_project,
            project::project_op,
            project::create_conversation,
            project::read_history,
            project::read_pdf,
            project::read_tex_files,
            project::save_attachment,
            project::export_pdf,
            project::file_info,
            compile::watch_project,
            compile::unwatch_project,
            compile::build_now,
            chat::detect_llms,
            chat::chat_send,
            chat::chat_permission,
            chat::chat_stop,
            chat::chat_running,
        ])
        .run(tauri::generate_context!())
        .expect("không khởi động được OfficeLLM");
}
