//! 项目 CRUD 与项目级共享参数。

use std::collections::BTreeMap;
use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 项目
// ---------------------------------------------------------------------------

fn row_to_project(row: &rusqlite::Row<'_>) -> Result<Project> {
    let shared_raw: String = row.get(3)?;
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        shared: from_json(&shared_raw),
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

pub fn list_projects(conn: &Connection) -> Result<Vec<Project>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description, shared, created_at, updated_at FROM projects ORDER BY updated_at DESC, id ASC",
    )?;
    let rows: Vec<Project> = stmt.query_map([], row_to_project)?.collect::<Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut p in rows {
        let ws_id = project_workspace_id(conn, p.id);
        crate::vault::hydrate_project(conn, ws_id, &mut p).map_err(plain_err)?;
        out.push(p);
    }
    Ok(out)
}

pub fn get_project(conn: &Connection, id: i64) -> Result<Option<Project>> {
    let p = conn
        .query_row(
            "SELECT id, name, description, shared, created_at, updated_at FROM projects WHERE id = ?1",
            params![id],
            row_to_project,
        )
        .optional()?;
    match p {
        Some(mut p) => {
            let ws_id = project_workspace_id(conn, id);
            crate::vault::hydrate_project(conn, ws_id, &mut p).map_err(plain_err)?;
            Ok(Some(p))
        }
        None => Ok(None),
    }
}

pub fn save_project(conn: &Connection, p: &Project) -> Result<Project> {
    if p.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_PROJECT, p.id).map_err(plain_err)?;
    }
    let name = if p.name.trim().is_empty() { "未命名项目".to_string() } else { p.name.trim().to_string() };
    let t = now();
    let mut saved = p.clone();
    saved.name = name.clone();
    saved.updated_at = t.clone();
    let mut overlay: Option<(i64, BTreeMap<String, String>, SharedParams)> = None;
    if p.id == 0 {
        let ws_id = crate::store::default_workspace_id(conn);
        let dir = if ws_id != 0 { crate::store::project_dir_name(conn, ws_id, &name, 0) } else { String::new() };
        // 统一参数中的认证凭据剥离到加密覆盖；无工作区（内存库）保持原样
        let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
        let (stored_shared, own) = if scoped { crate::vault::strip_shared(&p.shared) } else { (p.shared.clone(), BTreeMap::new()) };
        conn.execute(
            "INSERT INTO projects (name, description, shared, workspace_id, dir_name, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![saved.name, p.description, to_json(&stored_shared), ws_id, dir, t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
        saved.shared = stored_shared.clone();
        if scoped {
            overlay = Some((ws_id, own, stored_shared));
        }
    } else {
        // 统一参数只由 set_project_shared 维护，改名 / 改描述时保留库中原值，避免被默认空值覆盖
        let (ws_id, old_dir): (i64, String) = conn
            .query_row("SELECT workspace_id, dir_name FROM projects WHERE id = ?1", params![p.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((0, String::new()));
        let mut dir = old_dir.clone();
        if let Some(old) = get_project(conn, p.id)? {
            saved.created_at = old.created_at;
            saved.shared = old.shared;
            if ws_id != 0 && old.name != saved.name {
                dir = crate::store::project_dir_name(conn, ws_id, &saved.name, p.id);
            }
        }
        conn.execute(
            "UPDATE projects SET name = ?1, description = ?2, dir_name = ?3, updated_at = ?4 WHERE id = ?5",
            params![saved.name, p.description, dir, saved.updated_at, p.id],
        )?;
    }
    if let Some((ws_id, own, stored_shared)) = overlay {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_PROJECT, saved.id);
        let merged = crate::vault::merge_items(conn, ws_id, &uid, &own).map_err(plain_err)?;
        crate::vault::write_items(conn, ws_id, &uid, &merged).map_err(plain_err)?;
        let mut stored = saved.clone();
        stored.shared = stored_shared;
        crate::store::sync_project(conn, &stored);
        saved.shared = p.shared.clone();
        return Ok(saved);
    }
    crate::store::sync_project(conn, &saved);
    Ok(saved)
}

/// 更新项目级统一参数。
pub fn set_project_shared(conn: &Connection, id: i64, shared: &SharedParams) -> Result<Option<Project>> {
    let ws_id = project_workspace_id(conn, id);
    let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
    let (stored_shared, own) = if scoped { crate::vault::strip_shared(shared) } else { (shared.clone(), BTreeMap::new()) };
    conn.execute(
        "UPDATE projects SET shared = ?1, updated_at = ?2 WHERE id = ?3",
        params![to_json(&stored_shared), now(), id],
    )?;
    if scoped {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_PROJECT, id);
        let mut items = crate::vault::read_items(conn, ws_id, &uid).map_err(plain_err)?;
        for f in crate::vault::AUTH_FIELDS {
            items.remove(f);
        }
        for (k, v) in own {
            if !v.is_empty() {
                items.insert(k, v);
            }
        }
        crate::vault::write_items(conn, ws_id, &uid, &items).map_err(plain_err)?;
    }
    let updated = get_project(conn, id)?;
    if let Some(p) = updated.as_ref() {
        let mut stored = p.clone();
        stored.shared = stored_shared;
        crate::store::sync_project(conn, &stored);
    }
    Ok(updated)
}

pub fn delete_project(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_project(conn, id))
}
