mod commands;
mod db;
mod http;
mod model;

use std::sync::Mutex;
use std::time::Duration;

use tauri::Manager;

pub struct AppState {
    pub db: Mutex<rusqlite::Connection>,
    pub client: reqwest::Client,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::init(dir.join("qingqiuhu-api.db"))?;
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(120))
                .build()?;
            app.manage(AppState { db: Mutex::new(conn), client });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_apis,
            commands::save_api,
            commands::delete_api,
            commands::get_env,
            commands::save_env,
            commands::send_request,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
