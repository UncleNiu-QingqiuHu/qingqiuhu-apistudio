use std::path::PathBuf;

use rusqlite::{params, Connection, Result};

use crate::model::{ApiDoc, KeyValue};

pub fn init(path: PathBuf) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS apis (
             id          INTEGER PRIMARY KEY AUTOINCREMENT,
             name        TEXT NOT NULL,
             method      TEXT NOT NULL,
             url         TEXT NOT NULL,
             headers     TEXT NOT NULL,
             query       TEXT NOT NULL,
             body        TEXT NOT NULL,
             body_type   TEXT NOT NULL,
             updated_at  TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS envs (
             id          INTEGER PRIMARY KEY AUTOINCREMENT,
             name        TEXT NOT NULL UNIQUE,
             vars        TEXT NOT NULL,
             updated_at  TEXT NOT NULL
         );",
    )?;
    Ok(conn)
}

pub fn list_apis(conn: &Connection) -> Result<Vec<ApiDoc>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, method, url, headers, query, body, body_type, updated_at
         FROM apis ORDER BY updated_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        let headers: String = row.get(4)?;
        let query: String = row.get(5)?;
        Ok(ApiDoc {
            id: row.get(0)?,
            name: row.get(1)?,
            method: row.get(2)?,
            url: row.get(3)?,
            headers: serde_json::from_str(&headers).unwrap_or_default(),
            query: serde_json::from_str(&query).unwrap_or_default(),
            body: row.get(6)?,
            body_type: row.get(7)?,
            updated_at: row.get(8)?,
        })
    })?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn save_api(conn: &Connection, api: &ApiDoc) -> Result<ApiDoc> {
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let headers = serde_json::to_string(&api.headers).unwrap_or_else(|_| "[]".into());
    let query = serde_json::to_string(&api.query).unwrap_or_else(|_| "[]".into());
    let name = if api.name.trim().is_empty() {
        "未命名接口".to_string()
    } else {
        api.name.trim().to_string()
    };
    let method = if api.method.trim().is_empty() { "GET".to_string() } else { api.method.trim().to_uppercase() };
    let body_type = if api.body_type.trim().is_empty() { "none".to_string() } else { api.body_type.clone() };

    let mut saved = api.clone();
    saved.name = name.clone();
    saved.method = method.clone();
    saved.body_type = body_type.clone();
    saved.updated_at = now.clone();

    if api.id == 0 {
        conn.execute(
            "INSERT INTO apis (name, method, url, headers, query, body, body_type, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![name, method, api.url, headers, query, api.body, body_type, now],
        )?;
        saved.id = conn.last_insert_rowid();
    } else {
        conn.execute(
            "UPDATE apis SET name = ?1, method = ?2, url = ?3, headers = ?4, query = ?5,
                    body = ?6, body_type = ?7, updated_at = ?8 WHERE id = ?9",
            params![name, method, api.url, headers, query, api.body, body_type, now, api.id],
        )?;
    }
    Ok(saved)
}

pub fn delete_api(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM apis WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn get_env(conn: &Connection, name: &str) -> Result<Vec<KeyValue>> {
    let mut stmt = conn.prepare("SELECT vars FROM envs WHERE name = ?1")?;
    let mut rows = stmt.query(params![name])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(0)?;
            Ok(serde_json::from_str(&raw).unwrap_or_default())
        }
        None => Ok(Vec::new()),
    }
}

pub fn save_env(conn: &Connection, name: &str, vars: &[KeyValue]) -> Result<()> {
    let raw = serde_json::to_string(vars).unwrap_or_else(|_| "[]".into());
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    conn.execute(
        "INSERT INTO envs (name, vars, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(name) DO UPDATE SET vars = excluded.vars, updated_at = excluded.updated_at",
        params![name, raw, now],
    )?;
    Ok(())
}
