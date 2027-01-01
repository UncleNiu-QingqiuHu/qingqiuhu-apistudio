//! Mock 规则 CRUD。

use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// Mock 规则
// ---------------------------------------------------------------------------

pub fn list_mock_rules(conn: &Connection, project_id: i64) -> Result<Vec<MockRule>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, method, path, status_code, headers, body, delay_ms, enabled, created_at, updated_at
         FROM mock_rules WHERE (?1 = 0 OR project_id = ?1) ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let headers: String = row.get(6)?;
        Ok(MockRule {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            method: row.get(3)?,
            path: row.get(4)?,
            status_code: row.get::<_, i64>(5)? as u16,
            headers: from_json(&headers),
            body: row.get(7)?,
            delay_ms: row.get::<_, i64>(8)? as u64,
            enabled: row.get::<_, i64>(9)? != 0,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
        })
    })?;
    rows.collect()
}

pub fn save_mock_rule(conn: &Connection, r: &MockRule) -> Result<MockRule> {
    if r.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_MOCK, r.id).map_err(plain_err)?;
    }
    let t = now();
    let mut saved = r.clone();
    if saved.name.trim().is_empty() {
        saved.name = format!("{} {}", saved.method, saved.path);
    }
    if saved.path.trim().is_empty() {
        saved.path = "/".into();
    }
    if !saved.path.starts_with('/') {
        saved.path = format!("/{}", saved.path);
    }
    saved.method = saved.method.trim().to_uppercase();
    if saved.method.is_empty() {
        saved.method = "GET".into();
    }
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if r.id == 0 {
        conn.execute(
            "INSERT INTO mock_rules (project_id, name, method, path, status_code, headers, body, delay_ms, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                saved.project_id,
                saved.name,
                saved.method,
                saved.path,
                saved.status_code as i64,
                to_json(&saved.headers),
                saved.body,
                saved.delay_ms as i64,
                saved.enabled as i64,
                t,
                saved.updated_at
            ],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = conn
            .query_row("SELECT created_at FROM mock_rules WHERE id = ?1", params![r.id], |row| row.get::<_, String>(0))
            .optional()?
        {
            saved.created_at = old;
        }
        conn.execute(
            "UPDATE mock_rules SET name = ?1, method = ?2, path = ?3, status_code = ?4, headers = ?5, body = ?6,
                    delay_ms = ?7, enabled = ?8, updated_at = ?9 WHERE id = ?10",
            params![
                saved.name,
                saved.method,
                saved.path,
                saved.status_code as i64,
                to_json(&saved.headers),
                saved.body,
                saved.delay_ms as i64,
                saved.enabled as i64,
                saved.updated_at,
                r.id
            ],
        )?;
    }
    crate::store::sync_mock_rule(conn, &saved);
    Ok(saved)
}

pub fn delete_mock_rule(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_mock_rule(conn, id))
}
