//! 流程测试 CRUD。

use rusqlite::{params, Connection, Result};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 流程测试
// ---------------------------------------------------------------------------

pub fn list_flows(conn: &Connection, project_id: i64) -> Result<Vec<Flow>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, description, steps, created_at, updated_at FROM flows
         WHERE project_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let raw: String = row.get(4)?;
        Ok(Flow {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            description: row.get(3)?,
            steps: from_json(&raw),
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })?;
    rows.collect()
}

pub fn get_flow(conn: &Connection, id: i64) -> Result<Option<Flow>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, description, steps, created_at, updated_at FROM flows WHERE id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(4)?;
            Ok(Some(Flow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                description: row.get(3)?,
                steps: from_json(&raw),
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn save_flow(conn: &Connection, f: &Flow) -> Result<Flow> {
    if f.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_FLOW, f.id).map_err(plain_err)?;
    }
    let t = now();
    let mut saved = f.clone();
    saved.name = if f.name.trim().is_empty() { "未命名流程".to_string() } else { f.name.trim().to_string() };
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if f.id == 0 {
        conn.execute(
            "INSERT INTO flows (project_id, name, description, steps, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![saved.project_id, saved.name, saved.description, to_json(&saved.steps), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_flow(conn, f.id)? {
            saved.created_at = old.created_at;
        }
        conn.execute(
            "UPDATE flows SET name = ?1, description = ?2, steps = ?3, updated_at = ?4 WHERE id = ?5",
            params![saved.name, saved.description, to_json(&saved.steps), saved.updated_at, f.id],
        )?;
    }
    crate::store::sync_flow(conn, &saved);
    Ok(saved)
}

pub fn delete_flow(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_flow(conn, id))
}
