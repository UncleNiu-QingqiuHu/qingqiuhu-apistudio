//! 目录 CRUD、子树查询、跨项目移动与目录级共享参数。

use std::collections::BTreeMap;
use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 目录
// ---------------------------------------------------------------------------

fn row_to_folder(row: &rusqlite::Row<'_>) -> Result<Folder> {
    let shared_raw: String = row.get(6)?;
    Ok(Folder {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_id: row.get(2)?,
        name: row.get(3)?,
        sort_order: row.get(4)?,
        color: row.get(5)?,
        shared: from_json(&shared_raw),
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn list_folders(conn: &Connection, project_id: i64) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, parent_id, name, sort_order, color, shared, created_at, updated_at
         FROM folders WHERE project_id = ?1 ORDER BY sort_order ASC, id ASC",
    )?;
    let rows: Vec<Folder> = stmt.query_map(params![project_id], row_to_folder)?.collect::<Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut f in rows {
        crate::vault::hydrate_folder(conn, &mut f).map_err(plain_err)?;
        out.push(f);
    }
    Ok(out)
}

pub fn get_folder(conn: &Connection, id: i64) -> Result<Option<Folder>> {
    let f = conn
        .query_row(
            "SELECT id, project_id, parent_id, name, sort_order, color, shared, created_at, updated_at FROM folders WHERE id = ?1",
            params![id],
            row_to_folder,
        )
        .optional()?;
    match f {
        Some(mut f) => {
            crate::vault::hydrate_folder(conn, &mut f).map_err(plain_err)?;
            Ok(Some(f))
        }
        None => Ok(None),
    }
}

pub fn save_folder(conn: &Connection, f: &Folder) -> Result<Folder> {
    if f.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_FOLDER, f.id).map_err(plain_err)?;
    }
    let name = if f.name.trim().is_empty() { "未命名目录".to_string() } else { f.name.trim().to_string() };
    let t = now();
    let mut saved = f.clone();
    saved.name = name;
    saved.color = normalize_folder_color(&f.color);
    saved.updated_at = t.clone();
    let mut overlay: Option<(i64, BTreeMap<String, String>, SharedParams)> = None;
    if f.id == 0 {
        let ws_id = crate::store::project_ws_id(conn, f.project_id);
        let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
        let (stored_shared, own) = if scoped { crate::vault::strip_shared(&f.shared) } else { (f.shared.clone(), BTreeMap::new()) };
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, color, shared, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![f.project_id, f.parent_id, saved.name, f.sort_order, saved.color, to_json(&stored_shared), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
        saved.shared = stored_shared.clone();
        if scoped {
            overlay = Some((ws_id, own, stored_shared));
        }
    } else {
        // 统一参数只由 set_folder_shared 维护，移动 / 重命名时保留库中原值
        conn.execute(
            "UPDATE folders SET parent_id = ?1, name = ?2, sort_order = ?3, color = ?4, updated_at = ?5 WHERE id = ?6",
            params![f.parent_id, saved.name, f.sort_order, saved.color, saved.updated_at, f.id],
        )?;
        if let Some(old) = get_folder(conn, f.id)? {
            saved.shared = old.shared;
            saved.created_at = old.created_at;
        }
    }
    if let Some((ws_id, own, stored_shared)) = overlay {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_FOLDER, saved.id);
        let merged = crate::vault::merge_items(conn, ws_id, &uid, &own).map_err(plain_err)?;
        crate::vault::write_items(conn, ws_id, &uid, &merged).map_err(plain_err)?;
        let mut stored = saved.clone();
        stored.shared = stored_shared;
        normalize_sibling_order(conn, "folders", "folder", stored.project_id, "parent_id", stored.parent_id)?;
        crate::store::sync_folder(conn, &stored);
        saved.shared = f.shared.clone();
        return Ok(saved);
    }
    normalize_sibling_order(conn, "folders", "folder", saved.project_id, "parent_id", saved.parent_id)?;
    crate::store::sync_folder(conn, &saved);
    Ok(saved)
}

/// 更新目录级统一参数。
pub fn set_folder_shared(conn: &Connection, id: i64, shared: &SharedParams) -> Result<Option<Folder>> {
    let ws_id: i64 = conn
        .query_row(
            "SELECT p.workspace_id FROM folders f JOIN projects p ON p.id = f.project_id WHERE f.id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
    let (stored_shared, own) = if scoped { crate::vault::strip_shared(shared) } else { (shared.clone(), BTreeMap::new()) };
    conn.execute(
        "UPDATE folders SET shared = ?1, updated_at = ?2 WHERE id = ?3",
        params![to_json(&stored_shared), now(), id],
    )?;
    if scoped {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_FOLDER, id);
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
    let updated = get_folder(conn, id)?;
    if let Some(f) = updated.as_ref() {
        let mut stored = f.clone();
        stored.shared = stored_shared;
        crate::store::sync_folder(conn, &stored);
    }
    Ok(updated)
}

/// 收集目录及其全部子孙目录的 id（用于移动 / 删除前的范围校验）。
pub fn folder_subtree_ids(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut ids = vec![id];
    let mut i = 0;
    while i < ids.len() {
        let children: Vec<i64> = {
            let mut stmt = conn.prepare("SELECT id FROM folders WHERE parent_id = ?1")?;
            let rows = stmt.query_map(params![ids[i]], |r| r.get(0))?;
            rows.collect::<Result<Vec<_>>>()?
        };
        ids.extend(children);
        i += 1;
    }
    Ok(ids)
}

/// 移动目录到指定项目与父目录（parent_id = 0 表示项目根目录）：子目录与未删除接口的归属项目一并跟随搬迁，
/// 回收站中的接口保持在原项目内；调用方需先校验目标父目录不在当前目录子树内。
pub fn move_folder(conn: &Connection, id: i64, target_project_id: i64, target_parent_id: i64) -> Result<()> {
    let old_project_id: i64 = conn
        .query_row("SELECT project_id FROM folders WHERE id = ?1", params![id], |r| r.get(0))
        .optional()?
        .unwrap_or(0);
    let old_parent_id: i64 = conn
        .query_row("SELECT parent_id FROM folders WHERE id = ?1", params![id], |r| r.get(0))
        .optional()?
        .unwrap_or(0);
    let old_ws = crate::store::project_ws_id(conn, old_project_id);
    let new_ws = crate::store::project_ws_id(conn, target_project_id);
    if old_ws != 0 && new_ws != 0 && old_ws != new_ws {
        return Err(plain_err("不允许跨工作区移动目录，请通过分享包导出导入".into()));
    }
    write_tx(conn, |tx| {
        let Some(folder) = get_folder(tx, id)? else { return Ok(()) };
        let ids = folder_subtree_ids(tx, id)?;
        let t = now();
        tx.execute(
            "UPDATE folders SET parent_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![target_parent_id, t, id],
        )?;
        for fid in &ids {
            tx.execute(
                "UPDATE folders SET project_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![target_project_id, t, fid],
            )?;
            tx.execute(
                "UPDATE apis SET project_id = ?1 WHERE project_id = ?2 AND folder_id = ?3",
                params![target_project_id, folder.project_id, fid],
            )?;
        }
        Ok(())
    })?;
    normalize_sibling_order(conn, "folders", "folder", old_project_id, "parent_id", old_parent_id)?;
    normalize_sibling_order(conn, "folders", "folder", target_project_id, "parent_id", target_parent_id)?;
    let _ = crate::store::flush_project(conn, old_project_id);
    if old_project_id != target_project_id {
        let _ = crate::store::flush_project(conn, target_project_id);
    }
    Ok(())
}

/// 删除目录及其全部子目录：目录内接口按删除规则处理（非协作工作区落入回收站），目录本身删除。
pub fn delete_folder(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_folder(conn, id))
}
