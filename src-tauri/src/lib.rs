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
mod diagnostics;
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
use application::plugins::PluginService;
use application::projects::ProjectService;
use application::registry::{Compilers, Hosts};
use application::remote_control::{RemoteControl, RemoteTap};
use application::skills::SkillService;
use application::tools::AppTools;
use commands::AppState;
use infrastructure::app_ui::TauriUi;
use infrastructure::catalog::{BundledCatalog, JsonRecentStore};
use infrastructure::cloud_api::HttpCloud;
use infrastructure::db::Database;
use infrastructure::fs_plugins::{FsPluginStore, ProcessRunner};
use infrastructure::fs_skills::FsSkillStore;
use infrastructure::fs_store::FsProjectStore;
use infrastructure::history_store::FsHistoryStore;
use infrastructure::loopback::LoopbackListener;
use infrastructure::market_catalog::MarketCatalog;
use infrastructure::opener::BrowserOpener;
use infrastructure::reels::ReelsCompiler;
use infrastructure::run_host::LocalRunHost;
use infrastructure::sheets::SheetsCompiler;
use infrastructure::slides::SlidesCompiler;
use infrastructure::system::{default_projects_dir, fix_path_env, local_time_label};
use infrastructure::tauri_events::TauriEvents;
use infrastructure::tectonic::TectonicCompiler;
use infrastructure::watcher::NotifyWatcher;

fn bundled_root(app: &tauri::AppHandle) -> PathBuf {
    match app.path().resource_dir() {
        Ok(d) if d.join("doc-types.json").is_file() => d,
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("resources"),
    }
}

fn compose(app: &tauri::AppHandle) -> (AppState, Arc<RemoteControl>) {
    infrastructure::reels::init_assets(bundled_root(app).join("reels"));
    commands::allow_dir(app, &bundled_root(app));
    let samples = std::env::temp_dir().join("officellm-voice-samples");
    let _ = std::fs::create_dir_all(&samples);
    commands::allow_dir(app, &samples);
    let store = Arc::new(FsProjectStore::default());
    let sink = Arc::new(RemoteTap::new(Arc::new(TauriEvents::new(app.clone()))));
    let compilers = Compilers::default()
        .with(Arc::new(TectonicCompiler))
        .with(Arc::new(SlidesCompiler))
        .with(Arc::new(ReelsCompiler))
        .with(Arc::new(SheetsCompiler));
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    infrastructure::runtimes::init(data_dir.join("runtimes"));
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
    let plugins = Arc::new(PluginService::new(
        Arc::new(FsPluginStore),
        cloud.clone(),
        Arc::new(ProcessRunner),
        db.clone(),
        data_dir.join("plugins"),
    ));
    let accounts = Arc::new(AccountService::new(
        db.clone(),
        cloud.clone(),
        Arc::new(LoopbackListener),
        Arc::new(BrowserOpener::new(app.clone())),
    ));
    let projects = Arc::new(ProjectService::new(
        store.clone(),
        Arc::new(JsonRecentStore::new(data_dir.join("recent.json"))),
        Arc::new(MarketCatalog::new(
            BundledCatalog::new(bundled_root(app)),
            cloud.clone(),
            data_dir.join("catalog"),
        )),
        compilers.clone(),
    ));
    projects.use_skills(skills.clone());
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
            plugins: Some(plugins.clone()),
            hosts,
        },
        compilers,
        sink.clone(),
        history.clone(),
        local_time_label,
    ));
    let me_src = accounts.clone();
    let linked_src = store.clone();
    history.set_author(Arc::new(move |dir: &std::path::Path| {
        ports::ProjectStore::read_sync_state(linked_src.as_ref(), dir)?;
        me_src.me().map(|a| domain::sync::Author {
            id: a.id,
            name: a.name,
        })
    }));
    let free_src = accounts.clone();
    infrastructure::llm::opencode::set_token_source(Arc::new(move || free_src.token()));
    let token_src = accounts.clone();
    let busy_src = chats.clone();
    let sync = application::sync::SyncService::new(
        store,
        Arc::new(FsHistoryStore),
        history.clone(),
        cloud,
        sink.clone(),
        Arc::new(move || token_src.token()),
        Arc::new(move |dir: &std::path::Path| busy_src.running_in(dir)),
        Arc::new(NotifyWatcher),
    );
    let detect_src = chats.clone();
    let tools = Arc::new(AppTools {
        projects: projects.clone(),
        skills: skills.clone(),
        plugins: Some(plugins.clone()),
        chats: Some(chats.clone()),
        ui: Arc::new(TauriUi::new(app.clone())),
        llms: Arc::new(move || detect_src.detect()),
        projects_dir: default_projects_dir(),
        assistant_dir: data_dir.join("assistant"),
    });
    let control_src = accounts.clone();
    let control_ui = app.clone();
    let ready_src = sync.clone();
    let control = RemoteControl::new(application::remote_control::Deps {
        db,
        projects: projects.clone(),
        chats: chats.clone(),
        builds: builds.clone(),
        ready: Arc::new(move |dir| ready_src.ensure_ready(dir).map(|_| dir.to_path_buf())),
        tap: sink,
        token: Arc::new(move || control_src.token()),
        dial: Arc::new(infrastructure::device_hub::dial),
        pack: Arc::new(infrastructure::device_hub::pack),
        tell: Arc::new(move |v| {
            let _ = tauri::Emitter::emit(&control_ui, "app-action", v);
        }),
        default_name: infrastructure::system::computer_name(),
    });
    let state = AppState {
        projects,
        builds,
        chats,
        history,
        accounts,
        agents,
        sessions,
        skills,
        plugins,
        sync,
        tools,
        data_dir,
    };
    (state, control)
}

pub(crate) fn focus_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

static EARLY_OPENS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub(crate) const SCHEME: &str = if cfg!(debug_assertions) {
    "officellm-dev"
} else {
    "officellm"
};

pub(crate) static APP_LINKS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn queue_links(app: &tauri::AppHandle, urls: Vec<String>) {
    let links: Vec<String> = urls
        .into_iter()
        .filter(|u| {
            u.starts_with(&format!("{SCHEME}://comment"))
                || u.starts_with(&format!("{SCHEME}://invite"))
                || u.starts_with(&format!("{SCHEME}://share"))
        })
        .collect();
    if links.is_empty() {
        return;
    }
    if let Ok(mut q) = APP_LINKS.lock() {
        q.extend(links);
    }
    let _ = tauri::Emitter::emit(app, "app-link", ());
}

pub(crate) fn open_packages(app: &tauri::AppHandle, paths: Vec<PathBuf>) {
    let files: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("oflm"))
                && p.is_file()
        })
        .collect();
    if files.is_empty() {
        return;
    }
    match app.try_state::<Arc<infrastructure::packages::PackageHub>>() {
        Some(hub) => {
            for f in files {
                hub.queue(f);
            }
            let _ = tauri::Emitter::emit(app, "package-open", ());
        }
        None => {
            if let Ok(mut early) = EARLY_OPENS.lock() {
                early.extend(files);
            }
        }
    }
    focus_main(app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    fix_path_env();
    let mut context = tauri::generate_context!();
    diagnostics::init(
        dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(&context.config().identifier)
            .join("logs")
            .join("errors.jsonl"),
    );
    diagnostics::install_panic_hook();
    let hot_enabled = infrastructure::ui_updater::enabled();
    let bundles = Arc::new(infrastructure::hot_ui::BundleStore::boot(
        dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(&context.config().identifier)
            .join("ui-bundles"),
    ));
    bundles.retire_older(&context.package_info().version.to_string());
    if hot_enabled {
        infrastructure::hot_ui::install(&mut context, bundles.root());
    }
    let updates = Arc::new(infrastructure::ui_updater::UiUpdater::new(
        bundles,
        hot_enabled,
    ));
    let app_updates = Arc::new(infrastructure::app_updater::AppUpdater::new(
        infrastructure::app_updater::enabled(),
    ));
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        open_packages(app, args.iter().map(PathBuf::from).collect());
        focus_main(app);
    }));
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .menu(infrastructure::menu::build)
        .on_menu_event(infrastructure::menu::forward)
        .setup(move |app| {
            infrastructure::menu::frameless(app.handle());
            commands::present::follow_main(app.handle());
            let (state, control) = compose(app.handle());
            if let Err(e) = state.ensure_tools() {
                eprintln!("officellm mcp: {e}");
            }
            app.manage(state);
            infrastructure::dock::install(app.handle());
            let emitter = app.handle().clone();
            let hub = infrastructure::packages::PackageHub::new(
                app.path()
                    .app_data_dir()
                    .unwrap_or_else(|_| std::env::temp_dir())
                    .join("packages"),
                Arc::new(move |e| {
                    let _ = tauri::Emitter::emit(&emitter, "package", e);
                }),
            );
            if let Some(state) = app.try_state::<commands::AppState>() {
                state
                    .projects
                    .use_packer(Arc::new(infrastructure::packages::HubPacker(hub.clone())));
            }
            let packages = hub.clone();
            control.use_packages(Arc::new(move |file| {
                match packages.open(file, false)? {
                    infrastructure::packages::Opened::Ready { path, .. } => Ok(path.into()),
                    infrastructure::packages::Opened::Locked { holder, .. } => {
                        Err(error::AppError::msg(tr!(
                            "Dự án đang mở trên {}.",
                            "The project is open on {}.",
                            holder
                        )))
                    }
                }
            }));
            control.start();
            app.manage(control);
            app.manage(hub);
            let early = EARLY_OPENS
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            open_packages(
                app.handle(),
                early
                    .into_iter()
                    .chain(std::env::args_os().skip(1).map(PathBuf::from))
                    .collect(),
            );
            updates.start(app.handle());
            app.manage(updates.clone());
            app_updates.start(app.handle());
            app.manage(app_updates.clone());
            let handle = app.handle().clone();
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                queue_links(app.handle(), urls.iter().map(|u| u.to_string()).collect());
            }
            app.deep_link().on_open_url(move |e| {
                queue_links(&handle, e.urls().iter().map(|u| u.to_string()).collect());
                focus_main(&handle);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::dev_errors,
            commands::settings::dev_clear_errors,
            commands::settings::dev_report_error,
            commands::settings::dev_error_file,
            commands::memory::memory_usage,
            commands::memory::memory_collect,
            commands::projects::list_recent,
            commands::projects::import_word,
            commands::projects::remove_recent,
            commands::projects::list_templates,
            commands::projects::template_preview,
            commands::projects::list_doc_types,
            commands::projects::default_parent_dir,
            commands::projects::create_project,
            commands::projects::suggest_extensions,
            commands::projects::open_project,
            commands::projects::project_op,
            commands::projects::create_conversation,
            commands::projects::verify_citations,
            commands::projects::open_citation,
            commands::projects::learn_questions,
            commands::projects::learn_sources,
            commands::projects::study_list,
            commands::projects::study_create,
            commands::projects::study_delete,
            commands::projects::read_history,
            commands::projects::read_pdf,
            commands::projects::read_tex_files,
            commands::projects::read_source,
            commands::projects::write_source,
            commands::projects::merge_source,
            commands::projects::save_attachment,
            commands::projects::export_pdf,
            commands::projects::save_export,
            commands::projects::export_doc_source,
            commands::projects::export_doc_prepare,
            commands::projects::export_doc_finish,
            commands::projects::slide_assets,
            commands::present::present_open,
            commands::present::present_close,
            commands::projects::export_slides_pdf,
            commands::projects::export_sheets_xlsx,
            commands::projects::import_sheets,
            commands::projects::rename_sheet,
            commands::projects::sort_sheet_rows,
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
            commands::agents::agent_commands,
            commands::agents::agent_command_expand,
            commands::skills::skills_list,
            commands::skills::skills_market,
            commands::skills::skill_install,
            commands::skills::skill_import,
            commands::skills::skill_remove,
            commands::plugins::plugins_list,
            commands::plugins::plugins_market,
            commands::plugins::plugins_contributions,
            commands::plugins::plugin_install,
            commands::plugins::plugin_install_local,
            commands::plugins::plugin_repair,
            commands::plugins::plugin_remove,
            commands::plugins::plugin_set_enabled,
            commands::plugins::plugin_trust,
            commands::plugins::plugin_run,
            commands::chat::chat_send,
            commands::chat::llm_choices,
            commands::chat::chat_permission,
            commands::chat::chat_stop,
            commands::chat::chat_running,
            commands::remote_control::control_state,
            commands::remote_control::control_set,
            commands::remote_control::control_renew,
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
            commands::sync::sync_update_shared,
            commands::sync::sync_unlink,
            commands::sync::sync_pause,
            commands::sync::sync_now,
            commands::sync::sync_watch,
            commands::sync::sync_poke,
            commands::sync::sync_focus,
            commands::sync::sync_people,
            commands::sync::sync_cloud_list,
            commands::sync::sync_clone,
            commands::sync::sync_fork,
            commands::sync::sync_accept,
            commands::sync::sync_events,
            commands::sync::sync_members,
            commands::sync::sync_versions,
            commands::sync::sync_version_files,
            commands::sync::sync_version_diff,
            commands::sync::sync_version_restore,
            commands::sync::sync_blame,
            commands::sync::sync_timeline,
            commands::sync::sync_invite,
            commands::sync::sync_set_role,
            commands::sync::sync_remove_member,
            commands::sync::sync_invites,
            commands::sync::sync_invitee,
            commands::sync::sync_invite_email,
            commands::sync::sync_invite_preview,
            commands::sync::sync_revoke_invite,
            commands::sync::sync_link_share,
            commands::sync::sync_set_link_share,
            commands::sync::share_access,
            commands::sync::share_file,
            commands::sync::sync_seen,
            commands::sync::sync_comments,
            commands::sync::sync_comment_add,
            commands::sync::sync_comment_edit,
            commands::sync::sync_comment_delete,
            commands::sync::sync_comment_reply,
            commands::sync::sync_comment_react,
            commands::sync::sync_notifications,
            commands::sync::sync_notifications_read,
            commands::sync::sync_notify_prefs,
            commands::sync::remote_open,
            commands::sync::pending_links,
            commands::reels::reels_tools,
            commands::reels::reels_install,
            commands::reels::reels_bundle,
            commands::reels::reels_video,
            commands::reels::reels_export,
            commands::reels::reels_voice_tools,
            commands::reels::reels_voice_install,
            commands::reels::reels_remix,
            commands::reels::reels_preview_audio,
            commands::reels::reels_save_video,
            commands::reels::reels_thumbs,
            commands::reels::reels_cover,
            commands::reels::reels_voice_sample,
            commands::reels::reels_styles,
            commands::reels::reels_apply_style,
            commands::runtimes::runtime_status,
            commands::account::reset_settings,
            commands::chat::detect_llm,
            commands::runtimes::runtime_install,
            commands::runtimes::runtime_login,
            commands::runtimes::api_providers,
            commands::runtimes::api_provider_models,
            commands::runtimes::api_provider_save,
            commands::runtimes::api_provider_remove,
            commands::runtimes::free_enable,
            commands::runtimes::ollama_setup,
            commands::runtimes::ollama_models,
            commands::runtimes::ollama_save,
            commands::updates::ui_ready,
            commands::updates::ui_info,
            commands::updates::ui_check,
            commands::updates::ui_apply,
            commands::updates::app_update_info,
            commands::updates::app_download_latest,
            commands::updates::app_update_check,
            commands::updates::app_update_install,
            commands::packages::package_open,
            commands::packages::package_export,
            commands::packages::package_adopt,
            commands::packages::package_preview,
            commands::packages::package_source,
            commands::packages::package_pending,
        ])
        .build(context)
        .expect("không khởi động được OfficeLLM")
        .run(|app, event| match event {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            tauri::RunEvent::Opened { urls } => {
                open_packages(
                    app,
                    urls.iter().filter_map(|u| u.to_file_path().ok()).collect(),
                );
            }
            tauri::RunEvent::Exit => {
                if let Some(hub) = app.try_state::<Arc<infrastructure::packages::PackageHub>>() {
                    hub.close_all();
                }
            }
            _ => {}
        });
}
