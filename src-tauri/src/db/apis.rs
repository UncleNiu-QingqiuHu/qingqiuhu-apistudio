//! 接口 CRUD（spec 以 JSON 存储）。

use std::collections::BTreeMap;
use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 接口
// ---------------------------------------------------------------------------

const API_COLS: &str = "id, project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at";

/// 接口状态默认值：开发中。
pub const API_STATUS_DEFAULT: &str = "developing";

fn normalize_api_status(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() { API_STATUS_DEFAULT.to_string() } else { s.to_string() }
}

fn row_to_api(row: &rusqlite::Row<'_>) -> Result<ApiDoc> {
    let spec_raw: String = row.get(7)?;
    let spec: RequestSpec = from_json(&spec_raw);
    let status: String = row.get(5)?;
    Ok(ApiDoc {
        id: row.get(0)?,
        project_id: row.get(1)?,
        folder_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        status: normalize_api_status(&status),
        sort_order: row.get(6)?,
        spec,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn list_apis(conn: &Connection, project_id: i64) -> Result<Vec<ApiDoc>> {
    let sql = format!(
        "SELECT {API_COLS} FROM apis WHERE project_id = ?1 ORDER BY sort_order ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows: Vec<ApiDoc> = stmt.query_map(params![project_id], row_to_api)?.collect::<Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut api in rows {
        crate::vault::hydrate_api(conn, &mut api).map_err(plain_err)?;
        out.push(api);
    }
    Ok(out)
}

pub fn get_api(conn: &Connection, id: i64) -> Result<Option<ApiDoc>> {
    let sql = format!("SELECT {API_COLS} FROM apis WHERE id = ?1");
    let api = conn.query_row(&sql, params![id], row_to_api).optional()?;
    match api {
        Some(mut api) => {
            crate::vault::hydrate_api(conn, &mut api).map_err(plain_err)?;
            Ok(Some(api))
        }
        None => Ok(None),
    }
}

pub fn save_api(conn: &Connection, a: &ApiDoc) -> Result<ApiDoc> {
    if a.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_API, a.id).map_err(plain_err)?;
    }
    let t = now();
    let mut saved = a.clone();
    saved.name = if a.name.trim().is_empty() { "未命名接口".to_string() } else { a.name.trim().to_string() };
    saved.spec.method = if a.spec.method.trim().is_empty() { "GET".into() } else { a.spec.method.trim().to_uppercase() };
    if saved.spec.body_type.trim().is_empty() {
        saved.spec.body_type = "none".into();
    }
    saved.status = normalize_api_status(&a.status);
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    saved.updated_at = t.clone();
    // 归属工作区时把认证凭据剥离到本地加密覆盖，数据库列只写剥离后的定义
    let ws_id = crate::store::project_ws_id(conn, saved.project_id);
    let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
    let (spec_for_db, own_items) = if scoped {
        crate::vault::strip_spec(&saved.spec)
    } else {
        (saved.spec.clone(), BTreeMap::new())
    };
    if a.id == 0 {
        conn.execute(
            "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                saved.project_id,
                saved.folder_id,
                saved.name,
                saved.description,
                saved.status,
                saved.sort_order,
                to_json(&spec_for_db),
                t,
                saved.updated_at
            ],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_api(conn, a.id)? {
            if saved.project_id == 0 {
                saved.project_id = old.project_id;
            }
            if saved.created_at.is_empty() {
                saved.created_at = old.created_at;
            }
            if old.project_id != saved.project_id {
                let old_ws = crate::store::project_ws_id(conn, old.project_id);
                let new_ws = crate::store::project_ws_id(conn, saved.project_id);
                if old_ws != 0 && new_ws != 0 && old_ws != new_ws {
                    return Err(plain_err("不允许跨工作区移动接口，请通过分享包导出导入".into()));
                }
            }
        }
        conn.execute(
            "UPDATE apis SET project_id = ?1, folder_id = ?2, name = ?3, description = ?4,
                    status = ?5, sort_order = ?6, spec = ?7, updated_at = ?8 WHERE id = ?9",
            params![
                saved.project_id,
                saved.folder_id,
                saved.name,
                saved.description,
                saved.status,
                saved.sort_order,
                to_json(&spec_for_db),
                saved.updated_at,
                a.id
            ],
        )?;
    }
    let mut stored = saved.clone();
    stored.spec = spec_for_db;
    if scoped {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_API, saved.id);
        let merged = crate::vault::merge_items(conn, ws_id, &uid, &own_items).map_err(plain_err)?;
        crate::vault::write_items(conn, ws_id, &uid, &merged).map_err(plain_err)?;
        crate::vault::apply_auth(&mut saved.spec.auth, &merged);
    }
    normalize_sibling_order(conn, "apis", "api", saved.project_id, "folder_id", saved.folder_id)?;
    crate::store::sync_api(conn, &stored);
    Ok(saved)
}

/// 删除接口：协作工作区直接删文件，非协作工作区先把完整快照提交进本地回收站再删文件与索引行。
pub fn delete_api(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_api(conn, id))
}
