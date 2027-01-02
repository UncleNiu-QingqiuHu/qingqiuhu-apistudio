//! 分享包命令：导出分享包内容与文件、导入分享包为新项目。

use tauri::State;

use super::docs::write_export_file;
use crate::collab;
use crate::db;
use crate::docs;
use crate::model::*;
use crate::AppState;

// ---------------------------------------------------------------------------
// 分享包：导出分享包与导入为新项目（合并已移除，团队协作走 Git 工作区）
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn export_share(state: State<'_, AppState>, project_id: i64) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::export_share(&conn, project_id)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn export_share_file(state: State<'_, AppState>, project_id: i64) -> Result<docs::DocExport, String> {
    let (content, project_name) = {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        let content = collab::export_share(&conn, project_id)?;
        let name = db::get_project(&conn, project_id)
            .map_err(|e| e.to_string())?
            .map(|p| p.name)
            .unwrap_or_else(|| "project".into());
        (content, name)
    };
    write_export_file(&project_name, "share", "json", &content)
}


#[tauri::command(async, rename_all = "snake_case")]
pub fn import_share_project(state: State<'_, AppState>, content: String, workspace_id: i64) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::import_share_project(&conn, &content, workspace_id)
}


