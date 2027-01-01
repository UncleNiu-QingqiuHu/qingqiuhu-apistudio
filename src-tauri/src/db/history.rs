//! 请求历史（按上限滚动清理）。

use rusqlite::{params, Connection, Result};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 历史
// ---------------------------------------------------------------------------

pub fn add_history(conn: &Connection, h: &HistoryItem, limit: i64) -> Result<i64> {
    let t = now();
    let keep = limit.clamp(10, 10_000);
    // 历史 URL 落库前屏蔽查询串里的敏感参数值（如 apikey 放在 query 的认证配置）
    let masked_url = crate::redact::mask_url(&h.url);
    write_tx(conn, |tx| {
        tx.execute(
            "INSERT INTO history (project_id, api_id, name, method, url, status, duration_ms, size_bytes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![h.project_id, h.api_id, h.name, h.method, masked_url, h.status, h.duration_ms, h.size_bytes, t],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
            params![keep],
        )?;
        Ok(id)
    })
}

pub fn list_history(conn: &Connection, limit: i64) -> Result<Vec<HistoryItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, api_id, name, method, url, status, duration_ms, size_bytes, created_at
         FROM history ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit.clamp(1, 2000)], |row| {
        Ok(HistoryItem {
            id: row.get(0)?,
            project_id: row.get(1)?,
            api_id: row.get(2)?,
            name: row.get(3)?,
            method: row.get(4)?,
            url: row.get(5)?,
            status: row.get(6)?,
            duration_ms: row.get(7)?,
            size_bytes: row.get(8)?,
            created_at: row.get(9)?,
        })
    })?;
    rows.collect()
}

pub fn clear_history(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM history", [])?;
    Ok(())
}
