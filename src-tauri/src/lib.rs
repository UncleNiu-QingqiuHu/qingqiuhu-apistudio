//! 青丘湖 ApiStudio（Rust + Tauri 2 后端库入口）。

pub mod about;
pub mod agent;
pub mod assert;
pub mod collab;
pub mod commands;
pub mod cookies;
pub mod convert;
pub mod db;
pub mod docs;
pub mod git;
pub mod headless;
pub mod http;
pub mod index;
pub mod inherit;
pub mod logging;
pub mod mcp;
pub mod mock;
pub mod perf;
pub mod model;
pub mod redact;
pub mod report;
pub mod runner;
pub mod runtime;
pub mod script;
pub mod script_pool;
pub mod search;
pub mod store;
pub mod tools;
pub mod workspace;
pub mod ws_commands;
pub mod tray;
pub mod updater;
pub mod variables;
pub mod vault;

use std::sync::Arc;

use tauri::Manager;

use crate::runtime::Core;

pub struct AppState {
    pub core: Arc<Core>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // 数据目录优先落在软件同目录下的 Data 子目录，不可写时回退用户数据目录，并在首次启动时搬运旧数据
            let data = runtime::init_data_dir();
            std::fs::create_dir_all(&data.root)?;
            logging::init();
            logging::install_panic_hook();
            let db_path = runtime::default_db_path();
            logging::info(
                "app",
                &format!(
                    "启动 青丘湖 ApiStudio v{}（{} · {}），数据目录 {}（{}），数据库 {}",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                    data.root.display(),
                    data.mode.as_str(),
                    db_path.display()
                ),
            );
            if !data.migrated.is_empty() {
                logging::info(
                    "data",
                    &format!(
                        "已从旧数据目录迁移到 Data：{}（来源 {}）",
                        data.migrated.join("、"),
                        data.migrated_from.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
                    ),
                );
            }
            let core = match Core::open(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    logging::error("app", &format!("初始化数据库失败：{e}"));
                    return Err(std::io::Error::other(e).into());
                }
            };
            app.manage(AppState { core });
            app.manage(updater::UpdateState::new());
            updater::spawn(app.handle().clone());
            app.manage(tray::TrayState::new());
            if let Err(e) = tray::setup(app.handle()) {
                logging::error("tray", &format!("初始化系统托盘失败：{e}"));
                return Err(e.into());
            }
            // 窗口标题带上版本号：青丘湖 ApiStudio vX.Y.Z（版本来自 Cargo.toml，由 version:sync 同步）
            if let Some(window) = app.get_webview_window("main") {
                let title = format!("{} v{}", about::APP_NAME, app.package_info().version);
                let _ = window.set_title(&title);
            }
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            about::about_info,
            about::license_text,
            updater::update_status,
            updater::update_config_get,
            updater::update_config_set,
            updater::update_check,
            updater::update_download,
            updater::update_install,
            tray::close_action_get,
            tray::close_action_set,
            tray::close_decision,
            commands::get_settings,
            commands::save_settings,
            commands::test_agent_connection,
            commands::list_projects,
            commands::global_search,
            commands::examples_info,
            commands::save_project,
            commands::delete_project,
            commands::list_folders,
            commands::save_folder,
            commands::delete_folder,
            commands::move_folder,
            commands::list_apis,
            commands::get_api,
            commands::save_api,
            commands::delete_api,
            commands::list_trash,
            commands::restore_api,
            commands::purge_api,
            commands::empty_trash,
            commands::list_environments,
            commands::save_environment,
            commands::delete_environment,
            commands::send_request,
            commands::cookie_list,
            commands::cookie_clear,
            commands::agent_approve_tool,
            commands::perf_run,
            commands::perf_stop,
            commands::download_response,
            commands::set_project_shared,
            commands::set_folder_shared,
            commands::list_history,
            commands::clear_history,
            commands::list_test_cases,
            commands::save_test_case,
            commands::delete_test_case,
            commands::list_test_suites,
            commands::save_test_suite,
            commands::delete_test_suite,
            commands::run_test_case,
            commands::run_test_suite,
            commands::list_flows,
            commands::save_flow,
            commands::delete_flow,
            commands::run_flow,
            commands::list_mock_rules,
            commands::save_mock_rule,
            commands::delete_mock_rule,
            commands::mock_status,
            commands::mock_start,
            commands::mock_stop,
            commands::import_collection,
            commands::export_project,
            commands::generate_docs,
            commands::export_docs_file,
            commands::export_share,
            commands::export_share_file,
            commands::open_app_folder,
            commands::generate_code,
            commands::parse_curl,
            commands::agent_chat,
            commands::list_agent_models,
            commands::import_share_project,
            ws_commands::workspace_list,
            ws_commands::workspace_init,
            ws_commands::workspace_add,
            ws_commands::workspace_clone,
            ws_commands::workspace_remove,
            ws_commands::workspace_enable_collab,
            ws_commands::workspace_status,
            ws_commands::workspace_diff,
            ws_commands::workspace_commit,
            ws_commands::workspace_pull,
            ws_commands::workspace_merge,
            ws_commands::workspace_abort_merge,
            ws_commands::workspace_push,
            ws_commands::workspace_resolve,
            ws_commands::workspace_conflicts,
            ws_commands::workspace_log,
            ws_commands::workspace_restore_file,
            ws_commands::workspace_reindex,
            ws_commands::workspace_poll,
            ws_commands::workspace_verify,
            ws_commands::project_workspace_status,
            ws_commands::project_workspace_map,
            commands::active_env_id,
            commands::set_active_env,
            commands::secret_status,
            commands::clear_workspace_secrets,
            commands::reset_keystore,
            logging::log_event,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
