use tauri::State;

use crate::db;
use crate::http;
use crate::model::{ApiDoc, HttpResponsePayload, KeyValue, SendRequestPayload};
use crate::AppState;

/// 当前只维护一份「默认环境」的变量表。
const ENV_NAME: &str = "default";

#[tauri::command]
pub fn list_apis(state: State<'_, AppState>) -> Result<Vec<ApiDoc>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::list_apis(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_api(state: State<'_, AppState>, api: ApiDoc) -> Result<ApiDoc, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::save_api(&conn, &api).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::delete_api(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_env(state: State<'_, AppState>) -> Result<Vec<KeyValue>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::get_env(&conn, ENV_NAME).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_env(state: State<'_, AppState>, vars: Vec<KeyValue>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::save_env(&conn, ENV_NAME, &vars).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn send_request(
    state: State<'_, AppState>,
    req: SendRequestPayload,
) -> Result<HttpResponsePayload, String> {
    http::send(&state.client, &req).await
}
