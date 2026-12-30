//! SQLite 持久化层：schema 版本迁移、项目/目录/接口/环境/历史/测试/流程/Mock/设置的 CRUD。

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::model::*;

const SCHEMA_VERSION: i64 = 2;

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn from_json<T: DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_str(s).unwrap_or_default()
}

fn has_table(conn: &Connection, table: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
        params![table, column],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

struct LegacyApi {
    name: String,
    method: String,
    url: String,
    headers: Vec<KeyValue>,
    query: Vec<KeyValue>,
    body: String,
    body_type: String,
    updated_at: String,
}

struct LegacyData {
    apis: Vec<LegacyApi>,
    env_vars: Vec<KeyValue>,
}

fn read_legacy(conn: &Connection) -> Result<LegacyData> {
    let mut apis = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name, method, url, headers, query, body, body_type, updated_at FROM apis ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let headers: String = row.get(3)?;
            let query: String = row.get(4)?;
            Ok(LegacyApi {
                name: row.get(0)?,
                method: row.get(1)?,
                url: row.get(2)?,
                headers: from_json(&headers),
                query: from_json(&query),
                body: row.get(5)?,
                body_type: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })?;
        for r in rows {
            apis.push(r?);
        }
    }
    let mut env_vars: Vec<KeyValue> = Vec::new();
    if has_table(conn, "envs")? {
        let raw: Option<String> = conn
            .query_row("SELECT vars FROM envs WHERE name = 'default'", [], |r| r.get(0))
            .optional()?;
        if let Some(raw) = raw {
            env_vars = from_json(&raw);
        }
    }
    Ok(LegacyData { apis, env_vars })
}

fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS projects (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            name        TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS folders (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            parent_id   INTEGER NOT NULL DEFAULT 0,
            name        TEXT NOT NULL,
            sort_order  INTEGER NOT NULL DEFAULT 0,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_folders_project ON folders(project_id, parent_id);
        CREATE TABLE IF NOT EXISTS apis (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            folder_id   INTEGER NOT NULL DEFAULT 0,
            name        TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            sort_order  INTEGER NOT NULL DEFAULT 0,
            spec        TEXT NOT NULL,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_apis_project ON apis(project_id, folder_id);
        CREATE TABLE IF NOT EXISTS environments (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            name        TEXT NOT NULL UNIQUE,
            vars        TEXT NOT NULL DEFAULT '[]',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS history (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL DEFAULT 0,
            api_id      INTEGER,
            name        TEXT NOT NULL DEFAULT '',
            method      TEXT NOT NULL,
            url         TEXT NOT NULL,
            status      INTEGER NOT NULL DEFAULT 0,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            size_bytes  INTEGER NOT NULL DEFAULT 0,
            created_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_history_created ON history(id DESC);
        CREATE TABLE IF NOT EXISTS test_cases (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            name        TEXT NOT NULL,
            api_id      INTEGER NOT NULL DEFAULT 0,
            env_id      INTEGER NOT NULL DEFAULT 0,
            assertions  TEXT NOT NULL DEFAULT '[]',
            enabled     INTEGER NOT NULL DEFAULT 1,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS test_suites (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            name        TEXT NOT NULL,
            case_ids    TEXT NOT NULL DEFAULT '[]',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS flows (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            name        TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            steps       TEXT NOT NULL DEFAULT '[]',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS mock_rules (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL DEFAULT 0,
            name        TEXT NOT NULL,
            method      TEXT NOT NULL DEFAULT 'GET',
            path        TEXT NOT NULL,
            status_code INTEGER NOT NULL DEFAULT 200,
            headers     TEXT NOT NULL DEFAULT '[]',
            body        TEXT NOT NULL DEFAULT '',
            delay_ms    INTEGER NOT NULL DEFAULT 0,
            enabled     INTEGER NOT NULL DEFAULT 1,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );",
    )?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

fn seed_defaults(conn: &Connection) -> Result<()> {
    let project_count: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
    if project_count == 0 {
        let t = now();
        conn.execute(
            "INSERT INTO projects (name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![DEFAULT_PROJECT_NAME, "首次启动时自动创建", t, t],
        )?;
    }
    let env_count: i64 = conn.query_row("SELECT COUNT(*) FROM environments", [], |r| r.get(0))?;
    if env_count == 0 {
        let t = now();
        conn.execute(
            "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![DEFAULT_ENV_NAME, "[]", t, t],
        )?;
    }
    Ok(())
}

fn migrate_legacy(conn: &Connection, legacy: LegacyData) -> Result<()> {
    conn.execute_batch("DROP TABLE IF EXISTS apis; DROP TABLE IF EXISTS envs;")?;
    create_schema(conn)?;
    seed_defaults(conn)?;
    let project_id: i64 = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    let t = now();
    for api in legacy.apis {
        let spec = RequestSpec {
            method: api.method,
            url: api.url,
            headers: api.headers,
            query: api.query,
            body: api.body,
            body_type: api.body_type,
            ..Default::default()
        };
        conn.execute(
            "INSERT INTO apis (project_id, folder_id, name, description, sort_order, spec, created_at, updated_at)
             VALUES (?1, 0, ?2, '', 0, ?3, ?4, ?5)",
            params![project_id, api.name, to_json(&spec), api.updated_at, api.updated_at],
        )?;
    }
    if !legacy.env_vars.is_empty() {
        let env_id: i64 = conn.query_row("SELECT id FROM environments ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
        conn.execute(
            "UPDATE environments SET vars = ?1, updated_at = ?2 WHERE id = ?3",
            params![to_json(&legacy.env_vars), t, env_id],
        )?;
    }
    Ok(())
}

/// 内存数据库（测试用）：schema 与默认数据与磁盘库一致。
pub fn init_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    create_schema(&conn)?;
    seed_defaults(&conn)?;
    Ok(conn)
}

/// 打开数据库并完成 schema 初始化与旧版本数据迁移。
pub fn init(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
    )?;
    let legacy = if has_table(&conn, "apis")? && !has_column(&conn, "apis", "spec")? {
        Some(read_legacy(&conn)?)
    } else {
        None
    };
    match legacy {
        Some(data) => migrate_legacy(&conn, data)?,
        None => {
            create_schema(&conn)?;
            seed_defaults(&conn)?;
        }
    }
    Ok(conn)
}

// ---------------------------------------------------------------------------
// 设置
// ---------------------------------------------------------------------------

pub fn get_settings(conn: &Connection) -> Result<AppSettings> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'settings'", [], |r| r.get(0))
        .optional()?;
    let settings = raw.and_then(|s| serde_json::from_str::<AppSettings>(&s).ok()).unwrap_or_default();
    Ok(settings)
}

pub fn save_settings(conn: &Connection, s: &AppSettings) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('settings', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![to_json(s)],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 项目
// ---------------------------------------------------------------------------

pub fn list_projects(conn: &Connection) -> Result<Vec<Project>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description, created_at, updated_at FROM projects ORDER BY updated_at DESC, id ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Project {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
        })
    })?;
    rows.collect()
}

pub fn get_project(conn: &Connection, id: i64) -> Result<Option<Project>> {
    conn.query_row(
        "SELECT id, name, description, created_at, updated_at FROM projects WHERE id = ?1",
        params![id],
        |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()
}

pub fn save_project(conn: &Connection, p: &Project) -> Result<Project> {
    let name = if p.name.trim().is_empty() { "未命名项目".to_string() } else { p.name.trim().to_string() };
    let t = now();
    let mut saved = p.clone();
    saved.name = name;
    saved.updated_at = t.clone();
    if p.id == 0 {
        conn.execute(
            "INSERT INTO projects (name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![saved.name, p.description, t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        conn.execute(
            "UPDATE projects SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, p.description, saved.updated_at, p.id],
        )?;
        saved.created_at = get_project(conn, p.id)?.map(|x| x.created_at).unwrap_or_default();
    }
    Ok(saved)
}

pub fn delete_project(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM apis WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM folders WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM test_cases WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM test_suites WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM flows WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM mock_rules WHERE project_id = ?1", params![id])?;
    conn.execute("UPDATE history SET project_id = 0 WHERE project_id = ?1", params![id])?;
    conn.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 目录
// ---------------------------------------------------------------------------

pub fn list_folders(conn: &Connection, project_id: i64) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, parent_id, name, sort_order, created_at, updated_at
         FROM folders WHERE project_id = ?1 ORDER BY sort_order ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        Ok(Folder {
            id: row.get(0)?,
            project_id: row.get(1)?,
            parent_id: row.get(2)?,
            name: row.get(3)?,
            sort_order: row.get(4)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })?;
    rows.collect()
}

pub fn save_folder(conn: &Connection, f: &Folder) -> Result<Folder> {
    let name = if f.name.trim().is_empty() { "未命名目录".to_string() } else { f.name.trim().to_string() };
    let t = now();
    let mut saved = f.clone();
    saved.name = name;
    saved.updated_at = t.clone();
    if f.id == 0 {
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![f.project_id, f.parent_id, saved.name, f.sort_order, t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        conn.execute(
            "UPDATE folders SET parent_id = ?1, name = ?2, sort_order = ?3, updated_at = ?4 WHERE id = ?5",
            params![f.parent_id, saved.name, f.sort_order, saved.updated_at, f.id],
        )?;
    }
    Ok(saved)
}

/// 删除目录及其全部子目录，目录内的接口一并删除。
pub fn delete_folder(conn: &Connection, id: i64) -> Result<()> {
    let project_id: Option<i64> = conn
        .query_row("SELECT project_id FROM folders WHERE id = ?1", params![id], |r| r.get(0))
        .optional()?;
    let Some(project_id) = project_id else { return Ok(()) };
    let mut ids = vec![id];
    let mut idx = 0;
    while idx < ids.len() {
        let current = ids[idx];
        let mut stmt = conn.prepare("SELECT id FROM folders WHERE project_id = ?1 AND parent_id = ?2")?;
        let children: Vec<i64> = stmt.query_map(params![project_id, current], |r| r.get(0))?.collect::<Result<Vec<_>>>()?;
        ids.extend(children);
        idx += 1;
    }
    for fid in &ids {
        conn.execute("DELETE FROM apis WHERE project_id = ?1 AND folder_id = ?2", params![project_id, fid])?;
        conn.execute("DELETE FROM folders WHERE id = ?1", params![fid])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 接口
// ---------------------------------------------------------------------------

const API_COLS: &str = "id, project_id, folder_id, name, description, sort_order, spec, created_at, updated_at";

fn row_to_api(row: &rusqlite::Row<'_>) -> Result<ApiDoc> {
    let spec_raw: String = row.get(6)?;
    let spec: RequestSpec = from_json(&spec_raw);
    Ok(ApiDoc {
        id: row.get(0)?,
        project_id: row.get(1)?,
        folder_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        sort_order: row.get(5)?,
        spec,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn list_apis(conn: &Connection, project_id: i64) -> Result<Vec<ApiDoc>> {
    let sql = format!("SELECT {API_COLS} FROM apis WHERE project_id = ?1 ORDER BY sort_order ASC, id ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![project_id], row_to_api)?;
    rows.collect()
}

pub fn get_api(conn: &Connection, id: i64) -> Result<Option<ApiDoc>> {
    let sql = format!("SELECT {API_COLS} FROM apis WHERE id = ?1");
    conn.query_row(&sql, params![id], row_to_api).optional()
}

pub fn save_api(conn: &Connection, a: &ApiDoc) -> Result<ApiDoc> {
    let t = now();
    let mut saved = a.clone();
    saved.name = if a.name.trim().is_empty() { "未命名接口".to_string() } else { a.name.trim().to_string() };
    saved.spec.method = if a.spec.method.trim().is_empty() { "GET".into() } else { a.spec.method.trim().to_uppercase() };
    if saved.spec.body_type.trim().is_empty() {
        saved.spec.body_type = "none".into();
    }
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    saved.updated_at = t.clone();
    if a.id == 0 {
        conn.execute(
            "INSERT INTO apis (project_id, folder_id, name, description, sort_order, spec, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                saved.project_id,
                saved.folder_id,
                saved.name,
                saved.description,
                saved.sort_order,
                to_json(&saved.spec),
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
        }
        conn.execute(
            "UPDATE apis SET project_id = ?1, folder_id = ?2, name = ?3, description = ?4,
                    sort_order = ?5, spec = ?6, updated_at = ?7 WHERE id = ?8",
            params![
                saved.project_id,
                saved.folder_id,
                saved.name,
                saved.description,
                saved.sort_order,
                to_json(&saved.spec),
                saved.updated_at,
                a.id
            ],
        )?;
    }
    Ok(saved)
}

pub fn delete_api(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM apis WHERE id = ?1", params![id])?;
    conn.execute("UPDATE test_cases SET api_id = 0 WHERE api_id = ?1", params![id])?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 环境
// ---------------------------------------------------------------------------

pub fn list_environments(conn: &Connection) -> Result<Vec<Environment>> {
    let mut stmt = conn.prepare("SELECT id, name, vars, created_at, updated_at FROM environments ORDER BY id ASC")?;
    let rows = stmt.query_map([], |row| {
        let raw: String = row.get(2)?;
        Ok(Environment {
            id: row.get(0)?,
            name: row.get(1)?,
            vars: from_json(&raw),
            created_at: row.get(3)?,
            updated_at: row.get(4)?,
        })
    })?;
    rows.collect()
}

pub fn get_environment(conn: &Connection, id: i64) -> Result<Option<Environment>> {
    let mut stmt = conn.prepare("SELECT id, name, vars, created_at, updated_at FROM environments WHERE id = ?1")?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(2)?;
            Ok(Some(Environment {
                id: row.get(0)?,
                name: row.get(1)?,
                vars: from_json(&raw),
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn save_environment(conn: &Connection, e: &Environment) -> Result<Environment> {
    let name = if e.name.trim().is_empty() { "未命名环境".to_string() } else { e.name.trim().to_string() };
    let t = now();
    let mut saved = e.clone();
    saved.name = name;
    saved.updated_at = t.clone();
    if e.id == 0 {
        conn.execute(
            "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(name) DO UPDATE SET vars = excluded.vars, updated_at = excluded.updated_at",
            params![saved.name, to_json(&e.vars), t, saved.updated_at],
        )?;
        let id: i64 = conn.query_row("SELECT id FROM environments WHERE name = ?1", params![saved.name], |r| r.get(0))?;
        saved.id = id;
        saved.created_at = t;
    } else {
        conn.execute(
            "UPDATE environments SET name = ?1, vars = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, to_json(&e.vars), saved.updated_at, e.id],
        )?;
    }
    Ok(saved)
}

pub fn delete_environment(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM environments WHERE id = ?1", params![id])?;
    conn.execute("UPDATE test_cases SET env_id = 0 WHERE env_id = ?1", params![id])?;
    Ok(())
}

/// 把脚本写入的变量合并进指定环境的变量表（不存在则追加，存在则覆盖值）。
pub fn merge_env_vars(conn: &Connection, env_id: i64, updates: &[KeyValue]) -> Result<()> {
    if updates.is_empty() {
        return Ok(());
    }
    let Some(mut env) = get_environment(conn, env_id)? else { return Ok(()) };
    for up in updates {
        if let Some(existing) = env.vars.iter_mut().find(|v| v.key == up.key) {
            existing.value = up.value.clone();
            existing.enabled = true;
        } else {
            env.vars.push(up.clone());
        }
    }
    save_environment(conn, &env)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 历史
// ---------------------------------------------------------------------------

pub fn add_history(conn: &Connection, h: &HistoryItem, limit: i64) -> Result<i64> {
    let t = now();
    conn.execute(
        "INSERT INTO history (project_id, api_id, name, method, url, status, duration_ms, size_bytes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![h.project_id, h.api_id, h.name, h.method, h.url, h.status, h.duration_ms, h.size_bytes, t],
    )?;
    let id = conn.last_insert_rowid();
    let keep = limit.clamp(10, 10_000);
    conn.execute(
        "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
        params![keep],
    )?;
    Ok(id)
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

// ---------------------------------------------------------------------------
// 自动化测试
// ---------------------------------------------------------------------------

pub fn list_test_cases(conn: &Connection, project_id: i64) -> Result<Vec<TestCase>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at
         FROM test_cases WHERE project_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let raw: String = row.get(5)?;
        Ok(TestCase {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            api_id: row.get(3)?,
            env_id: row.get(4)?,
            assertions: from_json(&raw),
            enabled: row.get::<_, i64>(6)? != 0,
            created_at: row.get(7)?,
            updated_at: row.get(8)?,
        })
    })?;
    rows.collect()
}

pub fn save_test_case(conn: &Connection, c: &TestCase) -> Result<TestCase> {
    let t = now();
    let mut saved = c.clone();
    saved.name = if c.name.trim().is_empty() { "未命名用例".to_string() } else { c.name.trim().to_string() };
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if c.id == 0 {
        conn.execute(
            "INSERT INTO test_cases (project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![saved.project_id, saved.name, saved.api_id, saved.env_id, to_json(&saved.assertions), saved.enabled as i64, t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_test_case(conn, c.id)? {
            saved.created_at = old.created_at;
        }
        conn.execute(
            "UPDATE test_cases SET name = ?1, api_id = ?2, env_id = ?3, assertions = ?4, enabled = ?5, updated_at = ?6 WHERE id = ?7",
            params![saved.name, saved.api_id, saved.env_id, to_json(&saved.assertions), saved.enabled as i64, saved.updated_at, c.id],
        )?;
    }
    Ok(saved)
}

pub fn get_test_case(conn: &Connection, id: i64) -> Result<Option<TestCase>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at FROM test_cases WHERE id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(5)?;
            Ok(Some(TestCase {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                api_id: row.get(3)?,
                env_id: row.get(4)?,
                assertions: from_json(&raw),
                enabled: row.get::<_, i64>(6)? != 0,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn delete_test_case(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM test_cases WHERE id = ?1", params![id])?;
    // 同步清理用例集中对它的引用
    let suites = list_test_suites(conn, 0)?;
    for mut s in suites {
        let before = s.case_ids.len();
        s.case_ids.retain(|x| *x != id);
        if s.case_ids.len() != before {
            save_test_suite(conn, &s)?;
        }
    }
    Ok(())
}

pub fn list_test_suites(conn: &Connection, project_id: i64) -> Result<Vec<TestSuite>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, case_ids, created_at, updated_at FROM test_suites
         WHERE (?1 = 0 OR project_id = ?1) ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![project_id], |row| {
        let raw: String = row.get(3)?;
        Ok(TestSuite {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            case_ids: from_json(&raw),
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

pub fn save_test_suite(conn: &Connection, s: &TestSuite) -> Result<TestSuite> {
    let t = now();
    let mut saved = s.clone();
    saved.name = if s.name.trim().is_empty() { "未命名测试集".to_string() } else { s.name.trim().to_string() };
    saved.updated_at = t.clone();
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    if s.id == 0 {
        conn.execute(
            "INSERT INTO test_suites (project_id, name, case_ids, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![saved.project_id, saved.name, to_json(&saved.case_ids), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        if let Some(old) = get_test_suite(conn, s.id)? {
            saved.created_at = old.created_at;
        }
        conn.execute(
            "UPDATE test_suites SET name = ?1, case_ids = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, to_json(&saved.case_ids), saved.updated_at, s.id],
        )?;
    }
    Ok(saved)
}

pub fn get_test_suite(conn: &Connection, id: i64) -> Result<Option<TestSuite>> {
    let mut stmt = conn.prepare("SELECT id, project_id, name, case_ids, created_at, updated_at FROM test_suites WHERE id = ?1")?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(3)?;
            Ok(Some(TestSuite {
                id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                case_ids: from_json(&raw),
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            }))
        }
        None => Ok(None),
    }
}

pub fn delete_test_suite(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM test_suites WHERE id = ?1", params![id])?;
    Ok(())
}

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
    Ok(saved)
}

pub fn delete_flow(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM flows WHERE id = ?1", params![id])?;
    Ok(())
}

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
    Ok(saved)
}

pub fn delete_mock_rule(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM mock_rules WHERE id = ?1", params![id])?;
    Ok(())
}
