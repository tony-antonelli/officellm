macro_rules! tr {
    ($vi:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::shared::english() {
            format!($en $(, $arg)*)
        } else {
            format!($vi $(, $arg)*)
        }
    };
}

mod application;
pub mod cli;
mod commands;
mod domain;
mod error;
mod infrastructure;
mod ports;
mod shared;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

use application::account::AccountService;
use application::agents::{AgentService, SessionService};
use application::builds::BuildService;
use application::chat::{AgentDeps, ChatService};
use application::history::HistoryService;
use application::projects::ProjectService;
use application::registry::{Compilers, Hosts};
use application::skills::SkillService;
use application::tools::AppTools;
use infrastructure::app_ui::TauriUi;
use commands::AppState;
use infrastructure::catalog::{BundledCatalog, JsonRecentStore};
use infrastructure::cloud_api::HttpCloud;
use infrastructure::db::Database;
use infrastructure::fs_skills::FsSkillStore;
use infrastructure::fs_store::FsProjectStore;
use infrastructure::history_store::FsHistoryStore;
use infrastructure::loopback::LoopbackListener;
use infrastructure::opener::BrowserOpener;
use infrastructure::run_host::LocalRunHost;
use infrastructure::slides::SlidesCompiler;
use infrastructure::system::{default_projects_dir, fix_path_env, local_time_label};
use infrastructure::tauri_events::TauriEvents;
use infrastructure::tectonic::TectonicCompiler;
use infrastructure::watcher::NotifyWatcher;

fn bundled_root(app: &tauri::AppHandle) -> PathBuf {
    match app.path().resource_dir() {
        Ok(d) if d.join("templates").is_dir() => d,
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("resources"),
    }
}

fn compose(app: &tauri::AppHandle) -> AppState {
    let store = Arc::new(FsProjectStore::default());
    let sink = Arc::new(TauriEvents::new(app.clone()));
    let compilers = Compilers::default()
        .with(Arc::new(TectonicCompiler))
        .with(Arc::new(SlidesCompiler));
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    let db = Arc::new(
        Database::open(&data_dir.join("officellm.db")).unwrap_or_else(|e| {
            eprintln!("officellm.db: {e}");
            Database::open(&std::env::temp_dir().join(format!("officellm-{}.db", shared::new_id())))
                .expect("không mở được cơ sở dữ liệu tạm")
        }),
    );
    let agents = Arc::new(AgentService::new(db.clone()));
    let sessions = Arc::new(SessionService::new(db.clone()));
    let hosts = Hosts::default().with(Arc::new(LocalRunHost::new(data_dir.join("runs"))));
    let cloud = Arc::new(HttpCloud::from_env());
    let skills = Arc::new(SkillService::new(
        Arc::new(FsSkillStore),
        cloud.clone(),
        data_dir.join("skills-home"),
    ));
    let accounts = Arc::new(AccountService::new(
        db,
        cloud.clone(),
        Arc::new(LoopbackListener),
        Arc::new(BrowserOpener::new(app.clone())),
    ));
    let projects = Arc::new(ProjectService::new(
        store.clone(),
        Arc::new(JsonRecentStore::new(data_dir.join("recent.json"))),
        Arc::new(BundledCatalog::new(bundled_root(app))),
        compilers.clone(),
    ));
    let history = Arc::new(HistoryService::new(
        store.clone(),
        Arc::new(FsHistoryStore),
        compilers.clone(),
    ));
    let builds = BuildService::new(
        store.clone(),
        compilers.clone(),
        sink.clone(),
        Arc::new(NotifyWatcher),
        history.clone(),
    );
    let chats = Arc::new(ChatService::new(
        store.clone(),
        infrastructure::llm::registry(),
        AgentDeps {
            agents: agents.clone(),
            sessions: sessions.clone(),
            skills: skills.clone(),
            hosts,
        },
        compilers,
        sink.clone(),
        history.clone(),
        local_time_label,
    ));
    let token_src = accounts.clone();
    let busy_src = chats.clone();
    let sync = application::sync::SyncService::new(
        store,
        Arc::new(FsHistoryStore),
        history.clone(),
        cloud,
        sink,
        Arc::new(move || token_src.token()),
        Arc::new(move |dir: &std::path::Path| busy_src.running_in(dir)),
        Arc::new(NotifyWatcher),
    );
    let detect_src = chats.clone();
    let tools = Arc::new(AppTools {
        projects: projects.clone(),
        skills: skills.clone(),
        ui: Arc::new(TauriUi::new(app.clone())),
        llms: Arc::new(move || detect_src.detect()),
        projects_dir: default_projects_dir(),
        assistant_dir: data_dir.join("assistant"),
    });
    AppState {
        projects,
        builds,
        chats,
        history,
        accounts,
        agents,
        sessions,
        skills,
        sync,
        tools,
        data_dir,
    }
}

pub(crate) fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    fix_path_env();
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        focus_main(app);
    }));
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .menu(infrastructure::menu::build)
        .on_menu_event(infrastructure::menu::forward)
        .setup(|app| {
            let state = compose(app.handle());
            if let Err(e) = state.ensure_tools() {
                eprintln!("officellm mcp: {e}");
            }
            app.manage(state);
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |_| focus_main(&handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::projects::list_recent,
            commands::projects::remove_recent,
            commands::projects::list_templates,
            commands::projects::default_parent_dir,
            commands::projects::create_project,
            commands::projects::open_project,
            commands::projects::project_op,
            commands::projects::create_conversation,
            commands::projects::read_history,
            commands::projects::read_pdf,
            commands::projects::read_tex_files,
            commands::projects::read_source,
            commands::projects::write_source,
            commands::projects::save_attachment,
            commands::projects::export_pdf,
            commands::projects::file_info,
            commands::projects::inspect_paths,
            commands::build::watch_project,
            commands::build::unwatch_project,
            commands::build::build_now,
            commands::chat::detect_llms,
            commands::agents::agents_list,
            commands::agents::agent_save,
            commands::agents::agent_delete,
            commands::agents::agent_reset,
            commands::agents::agent_sessions,
            commands::agents::conversation_set_agent,
            commands::agents::conversation_session,
            commands::skills::skills_list,
            commands::skills::skills_market,
            commands::skills::skill_install,
            commands::skills::skill_remove,
            commands::chat::chat_send,
            commands::chat::llm_choices,
            commands::chat::chat_permission,
            commands::chat::chat_stop,
            commands::chat::chat_running,
            commands::history::history_list,
            commands::history::history_files,
            commands::history::history_diff,
            commands::history::history_checkpoint,
            commands::history::history_restore,
            commands::history::history_open_pdf,
            commands::settings::set_language,
            commands::settings::setup_prepare,
            commands::settings::assistant_dir,
            commands::account::account_state,
            commands::account::account_finish_onboarding,
            commands::account::account_login,
            commands::account::account_cancel_login,
            commands::account::account_refresh,
            commands::account::account_logout,
            commands::sync::sync_status,
            commands::sync::sync_link,
            commands::sync::sync_preview,
            commands::sync::sync_share,
            commands::sync::sync_unlink,
            commands::sync::sync_now,
            commands::sync::sync_watch,
            commands::sync::sync_poke,
            commands::sync::sync_focus,
            commands::sync::sync_people,
            commands::sync::sync_cloud_list,
            commands::sync::sync_clone,
            commands::sync::sync_accept,
            commands::sync::sync_members,
            commands::sync::sync_invite,
            commands::sync::sync_set_role,
            commands::sync::sync_remove_member,
        ])
        .run(tauri::generate_context!())
        .expect("không khởi động được OfficeLLM");
}
