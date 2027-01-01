//! SQLite 持久化层：schema 版本迁移、项目/目录/接口/环境/历史/测试/流程/Mock/设置的 CRUD。

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use std::collections::BTreeMap;

use crate::model::*;

const SCHEMA_VERSION: i64 = 9;

/// 内置示例接口的目录名与 meta 标记键。
///
/// `examples_seeded` 记录示例是否已经处理过（新建库时随示例写入、旧库升级时补记），
/// 用于保证「已有项目的老库只补种一次示例，用户删除示例后重启不会再生成」；
/// `examples_folder_id` 记录置顶展示的示例目录 id，前端据此把该目录从项目树中抽出置顶。
const EXAMPLES_FOLDER_NAME: &str = "示例接口";
const META_EXAMPLES_FOLDER_ID: &str = "examples_folder_id";
const META_EXAMPLES_SEEDED: &str = "examples_seeded";

fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional()
}

fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

fn from_json<T: DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_str(s).unwrap_or_default()
}

/// 把文件侧的字符串错误转成 rusqlite 错误（命令层统一 to_string 后仍是原消息）。
fn plain_err(e: String) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::new(std::io::ErrorKind::Other, e)))
}

fn wrap_store<T>(r: Result<T, String>) -> Result<T> {
    r.map_err(plain_err)
}

/// 实体跨机器身份 uid（存于本地映射表 entity_uids；文件内只用 uid 引用）。
pub fn entity_uid(conn: &Connection, kind: &str, id: i64) -> Result<Option<String>> {
    conn.query_row(
        "SELECT uid FROM entity_uids WHERE kind = ?1 AND local_id = ?2",
        params![kind, id],
        |r| r.get(0),
    )
    .optional()
}

/// 项目所属工作区 id（未归属任何工作区的内存库返回 0）。
pub fn project_workspace_id(conn: &Connection, project_id: i64) -> i64 {
    conn.query_row("SELECT workspace_id FROM projects WHERE id = ?1", params![project_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// 工作区当前激活环境：优先登记在 workspaces.active_env_uid 且仍存在，其次该工作区的第一个环境。
pub fn workspace_active_env_id(conn: &Connection, ws_id: i64) -> i64 {
    if ws_id == 0 {
        return 0;
    }
    let uid: String = conn
        .query_row("SELECT active_env_uid FROM workspaces WHERE id = ?1", params![ws_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_default();
    if !uid.is_empty() {
        let id: Option<i64> = conn
            .query_row(
                "SELECT e.id FROM environments e JOIN entity_uids u ON u.kind = 'env' AND u.local_id = e.id WHERE e.workspace_id = ?1 AND u.uid = ?2",
                params![ws_id, uid],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if let Some(id) = id {
            return id;
        }
    }
    conn.query_row("SELECT id FROM environments WHERE workspace_id = ?1 ORDER BY id ASC LIMIT 1", params![ws_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// 解析项目当前生效的环境 id：按项目所属工作区取激活环境，找不到再回退全局缓存与首个环境。
pub fn resolve_active_env_for_project(conn: &Connection, project_id: i64) -> i64 {
    let ws = project_workspace_id(conn, project_id);
    let id = workspace_active_env_id(conn, ws);
    if id != 0 {
        return id;
    }
    let cached = get_settings(conn).map(|s| s.active_env_id).unwrap_or(0);
    if cached != 0 && get_environment(conn, cached).ok().flatten().is_some() {
        return cached;
    }
    conn.query_row("SELECT id FROM environments ORDER BY id ASC LIMIT 1", [], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// 同级排序归一化：按 sort_order、id 排序后重排为 0..n-1，并把被调整的实体写回文件。
fn normalize_sibling_order(conn: &Connection, table: &str, kind: &str, project_id: i64, parent_col: &str, parent_id: i64) -> Result<()> {
    let sql = format!("SELECT id, sort_order FROM {table} WHERE project_id = ?1 AND {parent_col} = ?2 ORDER BY sort_order ASC, id ASC");
    let rows: Vec<(i64, i64)> = {
        let mut stmt = conn.prepare(&sql)?;
        let it = stmt.query_map(params![project_id, parent_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        it.collect::<Result<Vec<_>, _>>()?
    };
    for (idx, (id, ord)) in rows.into_iter().enumerate() {
        if ord != idx as i64 {
            conn.execute(&format!("UPDATE {table} SET sort_order = ?1 WHERE id = ?2"), params![idx as i64, id])?;
            if kind == "folder" {
                if let Some(f) = get_folder(conn, id)? {
                    let _ = crate::store::sync_folder(conn, &f);
                }
            } else if kind == "api" {
                if let Some(a) = get_api(conn, id)? {
                    let _ = crate::store::sync_api(conn, &a);
                }
            }
        }
    }
    Ok(())
}

/// 是否为跨进程锁竞争错误（SQLITE_BUSY / SQLITE_LOCKED）。
fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e,
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::DatabaseBusy || err.code == rusqlite::ErrorCode::DatabaseLocked
    )
}

/// 在 IMMEDIATE 事务中执行多语句写操作。
///
/// 开始即取写锁，避免 GUI 与 MCP 两个进程各自持读锁后升级写锁的死锁（此类死锁不受 busy_timeout 保护）；
/// 遇到锁竞争时指数退避重试最多 6 次，任一步失败整个事务自动回滚，不会留下半删状态。
pub(crate) fn write_tx<T>(conn: &Connection, mut f: impl FnMut(&Connection) -> Result<T>) -> Result<T> {
    let mut delay_ms = 25u64;
    for attempt in 0..6 {
        let attempt_result = (|| -> Result<T> {
            let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
            let out = f(&tx)?;
            tx.commit()?;
            Ok(out)
        })();
        match attempt_result {
            Err(e) if is_busy(&e) && attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                delay_ms = (delay_ms * 2).min(400);
            }
            other => return other,
        }
    }
    unreachable!("重试循环最后一次必然直接返回")
}

fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS workspaces (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            uid            TEXT NOT NULL UNIQUE,
            name           TEXT NOT NULL,
            path           TEXT NOT NULL UNIQUE,
            remote_url     TEXT NOT NULL DEFAULT '',
            branch         TEXT NOT NULL DEFAULT '',
            active_env_uid TEXT NOT NULL DEFAULT '',
            last_index_at  TEXT NOT NULL DEFAULT '',
            created_at     TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS entity_uids (
            kind         TEXT NOT NULL,
            local_id     INTEGER NOT NULL,
            uid          TEXT NOT NULL UNIQUE,
            workspace_id INTEGER NOT NULL DEFAULT 0,
            file_path    TEXT NOT NULL DEFAULT '',
            file_mtime   INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (kind, local_id)
        );
        CREATE INDEX IF NOT EXISTS idx_entity_uid_ws ON entity_uids(workspace_id, kind);
        CREATE TABLE IF NOT EXISTS projects (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            name         TEXT NOT NULL,
            description  TEXT NOT NULL DEFAULT '',
            shared       TEXT NOT NULL DEFAULT '{}',
            workspace_id INTEGER NOT NULL DEFAULT 0,
            dir_name     TEXT NOT NULL DEFAULT '',
            created_at   TEXT NOT NULL,
            updated_at   TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS folders (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL,
            parent_id   INTEGER NOT NULL DEFAULT 0,
            name        TEXT NOT NULL,
            sort_order  INTEGER NOT NULL DEFAULT 0,
            shared      TEXT NOT NULL DEFAULT '{}',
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
            status      TEXT NOT NULL DEFAULT 'developing',
            sort_order  INTEGER NOT NULL DEFAULT 0,
            spec        TEXT NOT NULL,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_apis_project ON apis(project_id, folder_id);
        CREATE TABLE IF NOT EXISTS environments (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL DEFAULT 0,
            name         TEXT NOT NULL,
            vars         TEXT NOT NULL DEFAULT '[]',
            created_at   TEXT NOT NULL,
            updated_at   TEXT NOT NULL,
            UNIQUE(workspace_id, name)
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
        );
        CREATE TABLE IF NOT EXISTS trash_items (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            workspace_id INTEGER NOT NULL,
            project_uid TEXT NOT NULL,
            project_id  INTEGER NOT NULL DEFAULT 0,
            folder_id   INTEGER NOT NULL DEFAULT 0,
            folder_path TEXT NOT NULL DEFAULT '',
            folder_name TEXT NOT NULL DEFAULT '',
            api_uid     TEXT NOT NULL,
            api_local_id INTEGER NOT NULL DEFAULT 0,
            name        TEXT NOT NULL,
            method      TEXT NOT NULL DEFAULT '',
            url         TEXT NOT NULL DEFAULT '',
            snapshot    TEXT NOT NULL,
            deleted_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_trash_project ON trash_items(project_id, deleted_at DESC);",
    )?;
    Ok(())
}

/// 首次建库时的默认数据：默认项目、默认环境；`with_examples` 为真且确实是新建项目时，
/// 再写入一组指向内置 Mock 服务的示例接口、对应 Mock 规则与示例环境变量。
fn seed_defaults(conn: &Connection, with_examples: bool) -> Result<()> {
    let project_count: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
    let mut created_project_id = 0i64;
    if project_count == 0 {
        let t = now();
        conn.execute(
            "INSERT INTO projects (name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![DEFAULT_PROJECT_NAME, "首次启动时自动创建，内置一组可直接运行的示例接口", t, t],
        )?;
        created_project_id = conn.last_insert_rowid();
    }
    let env_count: i64 = conn.query_row("SELECT COUNT(*) FROM environments", [], |r| r.get(0))?;
    if env_count == 0 {
        let t = now();
        let vars = if with_examples && created_project_id > 0 {
            vec![
                KeyValue {
                    key: "baseUrl".into(),
                    value: format!("http://127.0.0.1:{}", AppSettings::default().mock_port),
                    enabled: true,
                    description: "内置 Mock 服务地址，启动 Mock 服务后示例接口可直接发送".into(),
                    ..Default::default()
                },
                KeyValue {
                    key: "token".into(),
                    value: "demo-token".into(),
                    enabled: true,
                    description: "示例登录态令牌，供「当前登录用户」示例接口引用".into(),
                    ..Default::default()
                },
            ]
        } else {
            Vec::new()
        };
        conn.execute(
            "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![DEFAULT_ENV_NAME, to_json(&vars), t, t],
        )?;
    }
    if with_examples && created_project_id > 0 {
        seed_examples(conn, created_project_id)?;
    }
    Ok(())
}

/// 示例接口与配套 Mock 规则：全部指向 `{{baseUrl}}`（内置 Mock 服务，默认端口 3658），
/// 不依赖外网即可跑通，覆盖 GET / POST / PUT / DELETE、环境变量、JSON 断言与脚本后置。
fn seed_examples(conn: &Connection, project_id: i64) -> Result<()> {
    let folder = save_folder(
        conn,
        &Folder { project_id, parent_id: 0, name: EXAMPLES_FOLDER_NAME.into(), sort_order: 0, ..Default::default() },
    )?;
    meta_set(conn, META_EXAMPLES_FOLDER_ID, &folder.id.to_string())?;

    let status_ok = |code: &str| Assertion {
        name: format!("状态码 {code}"),
        source: "status_code".into(),
        operator: "eq".into(),
        value: code.into(),
        ..Default::default()
    };
    let json_eq = |name: &str, target: &str, value: &str| Assertion {
        name: name.into(),
        source: "jsonpath".into(),
        target: target.into(),
        operator: "eq".into(),
        value: value.into(),
        ..Default::default()
    };
    let json_gt = |name: &str, target: &str, value: &str| Assertion {
        name: name.into(),
        source: "jsonpath".into(),
        target: target.into(),
        operator: "gt".into(),
        value: value.into(),
        ..Default::default()
    };
    let json_exists = |name: &str, target: &str| Assertion {
        name: name.into(),
        source: "jsonpath".into(),
        target: target.into(),
        operator: "exists".into(),
        value: String::new(),
        ..Default::default()
    };

    let example_desc = "内置示例：启动 Mock 服务（默认端口 3658）后可直接发送，演示环境变量、断言与增删改查。";
    let examples: Vec<ApiDoc> = vec![
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "用户列表".into(),
            description: example_desc.into(),
            sort_order: 0,
            spec: RequestSpec {
                method: "GET".into(),
                url: "{{baseUrl}}/api/users".into(),
                query: vec![KeyValue::new("page", "1"), KeyValue::new("pageSize", "10")],
                assertions: vec![
                    status_ok("200"),
                    json_eq("业务码为 0", "$.code", "0"),
                    json_gt("返回条数大于 0", "$.data.total", "0"),
                ],
                ..Default::default()
            },
            ..Default::default()
        },
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "用户详情".into(),
            description: example_desc.into(),
            sort_order: 1,
            spec: RequestSpec {
                method: "GET".into(),
                url: "{{baseUrl}}/api/users/1".into(),
                assertions: vec![status_ok("200"), json_eq("用户 ID 为 1", "$.data.id", "1")],
                ..Default::default()
            },
            ..Default::default()
        },
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "创建用户".into(),
            description: example_desc.into(),
            sort_order: 2,
            spec: RequestSpec {
                method: "POST".into(),
                url: "{{baseUrl}}/api/users".into(),
                body_type: "json".into(),
                body: r#"{"name":"牛叔","role":"admin"}"#.into(),
                assertions: vec![
                    status_ok("201"),
                    json_eq("业务码为 0", "$.code", "0"),
                    json_exists("返回新用户 ID", "$.data.id"),
                ],
                ..Default::default()
            },
            ..Default::default()
        },
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "更新用户".into(),
            description: example_desc.into(),
            sort_order: 3,
            spec: RequestSpec {
                method: "PUT".into(),
                url: "{{baseUrl}}/api/users/1".into(),
                body_type: "json".into(),
                body: r#"{"name":"牛叔","role":"reviewer"}"#.into(),
                assertions: vec![status_ok("200"), json_eq("角色已更新", "$.data.role", "reviewer")],
                ..Default::default()
            },
            ..Default::default()
        },
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "删除用户".into(),
            description: example_desc.into(),
            sort_order: 4,
            spec: RequestSpec {
                method: "DELETE".into(),
                url: "{{baseUrl}}/api/users/1".into(),
                assertions: vec![status_ok("200"), json_eq("返回删除成功", "$.message", "deleted")],
                ..Default::default()
            },
            ..Default::default()
        },
        ApiDoc {
            project_id,
            folder_id: folder.id,
            name: "当前登录用户".into(),
            description: "内置示例：演示 Bearer 认证引用环境变量 {{token}}，以及后置脚本保存响应字段。".into(),
            sort_order: 5,
            spec: RequestSpec {
                method: "GET".into(),
                url: "{{baseUrl}}/api/me".into(),
                headers: vec![KeyValue::new("Authorization", "Bearer {{token}}")],
                post_script: "pm.test('状态码 200', function () { pm.response.to.have.status(200); });\npm.environment.set('lastUser', pm.response.json().data.name);".into(),
                assertions: vec![status_ok("200"), json_eq("用户名称为牛叔", "$.data.name", "牛叔")],
                ..Default::default()
            },
            ..Default::default()
        },
    ];
    for api in &examples {
        save_api(conn, api)?;
    }

    let rules: [(&str, &str, &str, u16, &str); 6] = [
        (
            "示例：用户列表",
            "GET",
            "/api/users",
            200,
            r#"{"code":0,"message":"ok","data":{"items":[{"id":1,"name":"牛叔","role":"admin"},{"id":2,"name":"阿丘","role":"member"}],"total":2}}"#,
        ),
        (
            "示例：用户详情",
            "GET",
            "/api/users/*",
            200,
            r#"{"code":0,"message":"ok","data":{"id":1,"name":"牛叔","role":"admin"}}"#,
        ),
        (
            "示例：创建用户",
            "POST",
            "/api/users",
            201,
            r#"{"code":0,"message":"created","data":{"id":3,"name":"牛叔","role":"admin"}}"#,
        ),
        (
            "示例：更新用户",
            "PUT",
            "/api/users/*",
            200,
            r#"{"code":0,"message":"updated","data":{"id":1,"name":"牛叔","role":"reviewer"}}"#,
        ),
        (
            "示例：删除用户",
            "DELETE",
            "/api/users/*",
            200,
            r#"{"code":0,"message":"deleted","data":null}"#,
        ),
        (
            "示例：当前登录用户",
            "GET",
            "/api/me",
            200,
            r#"{"code":0,"message":"ok","data":{"id":1,"name":"牛叔","role":"admin","token":"demo-token"}}"#,
        ),
    ];
    for (name, method, path, status_code, body) in rules {
        save_mock_rule(
            conn,
            &MockRule {
                project_id,
                name: name.into(),
                method: method.into(),
                path: path.into(),
                status_code,
                body: body.into(),
                enabled: true,
                ..Default::default()
            },
        )?;
    }
    meta_set(conn, META_EXAMPLES_SEEDED, "1")?;
    Ok(())
}

/// 置顶示例目录所属的项目与目录 id：`(project_id, folder_id)`。
/// 目录被删除（或库内没有示例）时返回 `None`，前端据此隐藏置顶示例区。
pub fn examples_folder_info(conn: &Connection) -> Result<Option<(i64, i64)>> {
    let Some(raw) = meta_get(conn, META_EXAMPLES_FOLDER_ID)? else {
        return Ok(None);
    };
    let Ok(folder_id) = raw.parse::<i64>() else {
        return Ok(None);
    };
    conn.query_row(
        "SELECT f.project_id, f.id FROM folders f JOIN projects p ON p.id = f.project_id WHERE f.id = ?1",
        params![folder_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// 内存数据库（测试用）：schema 与默认数据与磁盘库一致（无工作区）。
pub fn init_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    write_tx(&conn, |tx| create_schema(tx))?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    write_tx(&conn, |tx| seed_defaults(tx, false))?;
    Ok(conn)
}

/// 打开数据库并完成 schema 初始化。没有历史用户：结构版本不同的旧库直接弃用重建索引，
/// 同步数据以工作区文件为准；首次启动时创建默认工作区并把种子项目与环境落成文件。
pub fn init(path: &Path) -> Result<Connection> {
    let mut legacy_ai_key = String::new();
    if path.exists() {
        let ver: i64 = Connection::open(path)
            .ok()
            .and_then(|c| c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0)).ok())
            .unwrap_or(0);
        if ver != SCHEMA_VERSION && ver != 0 {
            // 结构版本不同的旧库整体弃用重建：删除前先把旧设置里的模型 API Key 取出来，
            // 重建完成后写入加密覆盖，用户无需重新填写（旧版本为明文存储）。
            if let Ok(old) = Connection::open(path) {
                if let Ok(Some(raw)) = old
                    .query_row("SELECT value FROM meta WHERE key = 'settings'", [], |r| r.get::<_, String>(0))
                    .optional()
                {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                        legacy_ai_key = v
                            .get("agent")
                            .and_then(|a| a.get("api_key"))
                            .and_then(|k| k.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                }
            }
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(format!("{}-wal", path.display()));
            let _ = std::fs::remove_file(format!("{}-shm", path.display()));
        }
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 15000; PRAGMA secure_delete = ON;",
    )?;
    write_tx(&conn, |tx| create_schema(tx))?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    let project_count: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
    if project_count == 0 {
        write_tx(&conn, |tx| seed_defaults(tx, true))?;
    }
    crate::store::bootstrap_workspace(&conn).map_err(plain_err)?;
    if !legacy_ai_key.trim().is_empty() {
        let mut migrated = get_settings(&conn)?;
        migrated.agent.api_key = legacy_ai_key;
        if let Err(e) = save_settings(&conn, &migrated) {
            eprintln!("[apistudio] 旧库模型 API Key 迁移加密失败: {e}");
        }
    }
    // 把旧版本遗留的明文 local-secrets/*.json 迁移为加密覆盖；失败时保留原文件，下次启动重试
    if let Err(e) = crate::vault::migrate_legacy(&conn) {
        eprintln!("[apistudio] 遗留明文凭据覆盖迁移未完成: {e}");
    }
    Ok(conn)
}

// ---------------------------------------------------------------------------
// 设置
// ---------------------------------------------------------------------------

/// 数据库是否为内存库（内存库只存在于进程内，不落盘，也不启用加密覆盖）。
fn is_memory_db(conn: &Connection) -> bool {
    let file: Option<String> = conn
        .query_row("PRAGMA database_list", [], |r| r.get::<_, String>(2))
        .optional()
        .ok()
        .flatten();
    file.map(|f| f.is_empty()).unwrap_or(true)
}

/// 读取本库的设置凭据作用域 uid（不存在返回 None，不创建）。
fn settings_scope_uid(conn: &Connection) -> Result<Option<String>> {
    let raw = meta_get(conn, "vault_scope_uid")?;
    Ok(raw.filter(|s| !s.is_empty()))
}

/// 生成并持久化本库的设置凭据作用域 uid（AAD 与覆盖文件名的一部分）。
fn ensure_settings_scope_uid(conn: &Connection) -> Result<String> {
    if let Some(uid) = settings_scope_uid(conn)? {
        return Ok(uid);
    }
    let uid = crate::workspace::new_uid();
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('vault_scope_uid', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![uid],
    )?;
    Ok(uid)
}

pub fn get_settings(conn: &Connection) -> Result<AppSettings> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'settings'", [], |r| r.get(0))
        .optional()?;
    let mut settings = raw.and_then(|s| serde_json::from_str::<AppSettings>(&s).ok()).unwrap_or_default();
    settings.settings_warning.clear();
    if !is_memory_db(conn) {
        if let Some(scope) = settings_scope_uid(conn)? {
            match crate::vault::read_settings_items(&scope) {
                Ok(items) => {
                    if let Some(key) = items.get(crate::vault::SETTINGS_API_KEY_FIELD) {
                        if !key.is_empty() {
                            settings.agent.api_key = key.clone();
                        }
                    }
                }
                Err(e) => {
                    // 不阻断启动：留空 API Key 并把明确告警带给界面，绝不回退明文或生成新密钥覆盖
                    eprintln!("[apistudio] 模型 API Key 解密失败: {e}");
                    settings.agent.api_key.clear();
                    settings.settings_warning =
                        format!("模型 API Key 无法解密（{e}），请在设置页「凭据保护」清除本工作区凭据后重新录入。");
                }
            }
        }
    }
    Ok(settings)
}

pub fn save_settings(conn: &Connection, s: &AppSettings) -> Result<()> {
    let mut stored = s.clone();
    stored.settings_warning.clear();
    let api_key = std::mem::take(&mut stored.agent.api_key);
    if !is_memory_db(conn) {
        let scope = ensure_settings_scope_uid(conn)?;
        match crate::vault::read_settings_items(&scope) {
            Ok(mut items) => {
                if api_key.trim().is_empty() {
                    items.remove(crate::vault::SETTINGS_API_KEY_FIELD);
                } else {
                    items.insert(crate::vault::SETTINGS_API_KEY_FIELD.to_string(), api_key);
                }
                crate::vault::write_settings_items(&scope, &items).map_err(plain_err)?;
            }
            Err(e) if !api_key.trim().is_empty() => {
                // 已有密文无法读取时拒绝写入新 Key，避免生成新主密钥覆盖或静默丢失
                return Err(plain_err(e));
            }
            Err(e) => {
                // 仅保存其它设置项：保留原有密文不动，下次读取仍会给出告警
                eprintln!("[apistudio] 保存设置时跳过模型 API Key（原有密文不可解密）: {e}");
            }
        }
    }
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('settings', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![to_json(&stored)],
    )?;
    Ok(())
}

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
        let _ = crate::store::sync_project(conn, &stored);
        saved.shared = p.shared.clone();
        return Ok(saved);
    }
    let _ = crate::store::sync_project(conn, &saved);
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
        let _ = crate::store::sync_project(conn, &stored);
    }
    Ok(updated)
}

pub fn delete_project(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_project(conn, id))
}

// ---------------------------------------------------------------------------
// 目录
// ---------------------------------------------------------------------------

fn row_to_folder(row: &rusqlite::Row<'_>) -> Result<Folder> {
    let shared_raw: String = row.get(5)?;
    Ok(Folder {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_id: row.get(2)?,
        name: row.get(3)?,
        sort_order: row.get(4)?,
        shared: from_json(&shared_raw),
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

pub fn list_folders(conn: &Connection, project_id: i64) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, parent_id, name, sort_order, shared, created_at, updated_at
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
            "SELECT id, project_id, parent_id, name, sort_order, shared, created_at, updated_at FROM folders WHERE id = ?1",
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
    saved.updated_at = t.clone();
    let mut overlay: Option<(i64, BTreeMap<String, String>, SharedParams)> = None;
    if f.id == 0 {
        let ws_id = crate::store::project_ws_id(conn, f.project_id);
        let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
        let (stored_shared, own) = if scoped { crate::vault::strip_shared(&f.shared) } else { (f.shared.clone(), BTreeMap::new()) };
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, shared, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![f.project_id, f.parent_id, saved.name, f.sort_order, to_json(&stored_shared), t, saved.updated_at],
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
            "UPDATE folders SET parent_id = ?1, name = ?2, sort_order = ?3, updated_at = ?4 WHERE id = ?5",
            params![f.parent_id, saved.name, f.sort_order, saved.updated_at, f.id],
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
        let _ = normalize_sibling_order(conn, "folders", "folder", stored.project_id, "parent_id", stored.parent_id);
        let _ = crate::store::sync_folder(conn, &stored);
        saved.shared = f.shared.clone();
        return Ok(saved);
    }
    let _ = normalize_sibling_order(conn, "folders", "folder", saved.project_id, "parent_id", saved.parent_id);
    let _ = crate::store::sync_folder(conn, &saved);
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
        let _ = crate::store::sync_folder(conn, &stored);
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
    let _ = normalize_sibling_order(conn, "folders", "folder", old_project_id, "parent_id", old_parent_id);
    let _ = normalize_sibling_order(conn, "folders", "folder", target_project_id, "parent_id", target_parent_id);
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
    let _ = normalize_sibling_order(conn, "apis", "api", saved.project_id, "folder_id", saved.folder_id);
    let _ = crate::store::sync_api(conn, &stored);
    Ok(saved)
}

/// 删除接口：协作工作区直接删文件，非协作工作区先把完整快照提交进本地回收站再删文件与索引行。
pub fn delete_api(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_api(conn, id))
}

// ---------------------------------------------------------------------------
// 回收站（本地 trash_items 表，仅服务非协作工作区）
// ---------------------------------------------------------------------------

pub const TRASH_RETENTION_DAYS: i64 = crate::store::TRASH_RETENTION_DAYS;

pub fn purge_expired_trash(conn: &Connection, days: i64) -> Result<usize> {
    wrap_store(crate::store::purge_expired_trash(conn, days))
}

pub fn list_trash(conn: &Connection, project_id: i64) -> Result<Vec<TrashItem>> {
    wrap_store(crate::store::list_trash(conn, project_id))
}

/// 从回收站恢复接口：写回原目录（目录已不存在挂回项目根目录），沿用原 uid，返回 (项目 id, 接口名)。
pub fn restore_api(conn: &Connection, id: i64) -> Result<Option<(i64, String)>> {
    wrap_store(crate::store::restore_trash(conn, id))
}

pub fn purge_api(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::purge_api(conn, id))
}

pub fn empty_trash(conn: &Connection, project_id: i64) -> Result<usize> {
    wrap_store(crate::store::empty_trash(conn, project_id))
}

// ---------------------------------------------------------------------------
// 环境
// ---------------------------------------------------------------------------

/// 把值中指向本机指定端口的地址改到新端口：识别 `http://127.0.0.1:<old>` 与
/// `http://localhost:<old>`（保留协议、主机写法与后续路径 / 查询串），端口后必须是结尾或
/// `/`、`?`、`#`，避免旧端口 3658 误改 36580；不匹配返回 `None`。
pub fn replace_local_port(value: &str, old_port: u16, new_port: u16) -> Option<String> {
    if old_port == 0 || old_port == new_port {
        return None;
    }
    let trimmed = value.trim();
    for scheme in ["http://", "https://"] {
        for host in ["127.0.0.1", "localhost"] {
            let prefix = format!("{scheme}{host}:{old_port}");
            if let Some(rest) = trimmed.strip_prefix(&prefix) {
                if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                    return Some(format!("{scheme}{host}:{new_port}{rest}"));
                }
            }
        }
    }
    None
}

/// 内置 Mock 端口变化后，把全部环境变量中指向旧端口的本机地址改到新端口，返回被修改的变量个数。
pub fn retarget_mock_port(conn: &Connection, old_port: u16, new_port: u16) -> Result<usize> {
    if old_port == 0 || old_port == new_port {
        return Ok(0);
    }
    // 直接改数据库中的剥离值：secret 变量的真实值保存在加密覆盖里，不在此处读写
    write_tx(conn, |tx| {
        let rows: Vec<(i64, String)> = {
            let mut stmt = tx.prepare("SELECT id, vars FROM environments")?;
            let list = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            list
        };
        let mut changed = 0usize;
        for (id, raw) in rows {
            let mut vars: Vec<KeyValue> = from_json(&raw);
            let mut dirty = false;
            for kv in vars.iter_mut() {
                if kv.secret {
                    continue;
                }
                if let Some(next) = replace_local_port(&kv.value, old_port, new_port) {
                    kv.value = next;
                    dirty = true;
                    changed += 1;
                }
            }
            if dirty {
                tx.execute(
                    "UPDATE environments SET vars = ?1, updated_at = ?2 WHERE id = ?3",
                    params![to_json(&vars), now(), id],
                )?;
            }
        }
        Ok(changed)
    })
}

pub fn list_environments(conn: &Connection) -> Result<Vec<Environment>> {
    let mut stmt = conn.prepare("SELECT id, name, vars, created_at, updated_at FROM environments ORDER BY id ASC")?;
    let rows: Vec<Environment> = stmt
        .query_map([], |row| {
            let raw: String = row.get(2)?;
            Ok(Environment {
                id: row.get(0)?,
                name: row.get(1)?,
                vars: from_json(&raw),
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut env in rows {
        crate::vault::hydrate_environment(conn, &mut env).map_err(plain_err)?;
        out.push(env);
    }
    Ok(out)
}

pub fn get_environment(conn: &Connection, id: i64) -> Result<Option<Environment>> {
    let mut stmt = conn.prepare("SELECT id, name, vars, created_at, updated_at FROM environments WHERE id = ?1")?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => {
            let raw: String = row.get(2)?;
            let mut env = Environment {
                id: row.get(0)?,
                name: row.get(1)?,
                vars: from_json(&raw),
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            };
            crate::vault::hydrate_environment(conn, &mut env).map_err(plain_err)?;
            Ok(Some(env))
        }
        None => Ok(None),
    }
}

pub fn save_environment(conn: &Connection, e: &Environment) -> Result<Environment> {
    if e.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_ENV, e.id).map_err(plain_err)?;
    }
    let name = if e.name.trim().is_empty() { "未命名环境".to_string() } else { e.name.trim().to_string() };
    let t = now();
    let mut saved = e.clone();
    saved.name = name;
    saved.updated_at = t.clone();
    // 环境归属工作区：secret=true 的变量值剥离到本地加密覆盖
    let ws_id: i64 = if e.id == 0 {
        crate::store::default_workspace_id(conn)
    } else {
        conn.query_row("SELECT workspace_id FROM environments WHERE id = ?1", params![e.id], |r| r.get(0))
            .optional()?
            .unwrap_or(0)
    };
    let scoped = crate::vault::workspace_uid(conn, ws_id).is_some();
    let (stored_vars, own) = if scoped {
        crate::vault::strip_env_vars(&e.vars)
    } else {
        (e.vars.clone(), BTreeMap::new())
    };
    if e.id == 0 {
        let mut final_name = saved.name.clone();
        let mut bump = 2;
        while conn
            .query_row(
                "SELECT id FROM environments WHERE workspace_id = ?1 AND name = ?2",
                params![ws_id, final_name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some()
        {
            final_name = format!("{} ~{bump}", saved.name);
            bump += 1;
        }
        saved.name = final_name;
        let id: i64 = write_tx(conn, |tx| {
            tx.execute(
                "INSERT INTO environments (workspace_id, name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(workspace_id, name) DO UPDATE SET vars = excluded.vars, updated_at = excluded.updated_at",
                params![ws_id, saved.name, to_json(&stored_vars), t, saved.updated_at],
            )?;
            tx.query_row("SELECT id FROM environments WHERE workspace_id = ?1 AND name = ?2", params![ws_id, saved.name], |r| r.get(0))
        })?;
        saved.id = id;
        saved.created_at = t;
    } else {
        conn.execute(
            "UPDATE environments SET name = ?1, vars = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, to_json(&stored_vars), saved.updated_at, e.id],
        )?;
    }
    if scoped {
        let uid = crate::store::ensure_uid(conn, crate::store::KIND_ENV, saved.id);
        let mut items = crate::vault::read_items(conn, ws_id, &uid).map_err(plain_err)?;
        // 仅保留仍标记为 secret 的键；显式清空的值从覆盖中删除，避免旧密文复活
        let secret_keys: std::collections::BTreeSet<&str> =
            e.vars.iter().filter(|kv| kv.secret).map(|kv| kv.key.as_str()).collect();
        items.retain(|k, _| secret_keys.contains(k.as_str()));
        for kv in e.vars.iter().filter(|kv| kv.secret) {
            match own.get(&kv.key) {
                Some(v) if !v.is_empty() => {
                    items.insert(kv.key.clone(), v.clone());
                }
                _ => {
                    items.remove(&kv.key);
                }
            }
        }
        crate::vault::write_items(conn, ws_id, &uid, &items).map_err(plain_err)?;
        crate::vault::apply_env_vars(&mut saved.vars, &items);
    }
    let mut stored = saved.clone();
    stored.vars = stored_vars;
    let _ = crate::store::sync_environment(conn, &stored);
    Ok(saved)
}

pub fn delete_environment(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE test_cases SET env_id = 0 WHERE env_id = ?1", params![id])?;
    wrap_store(crate::store::delete_environment(conn, id))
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
    if c.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_CASE, c.id).map_err(plain_err)?;
    }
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
    let _ = crate::store::sync_test_case(conn, &saved);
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
    // 同步清理用例集中对它的引用（用例集文件随之重写）
    let suites = list_test_suites(conn, 0)?;
    for mut s in suites {
        let before = s.case_ids.len();
        s.case_ids.retain(|x| *x != id);
        if s.case_ids.len() != before {
            let _ = save_test_suite(conn, &s);
        }
    }
    wrap_store(crate::store::delete_test_case(conn, id))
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
    if s.id != 0 {
        crate::store::ensure_fresh(conn, crate::store::KIND_SUITE, s.id).map_err(plain_err)?;
    }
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
    let _ = crate::store::sync_test_suite(conn, &saved);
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
    wrap_store(crate::store::delete_test_suite(conn, id))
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
    let _ = crate::store::sync_flow(conn, &saved);
    Ok(saved)
}

pub fn delete_flow(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_flow(conn, id))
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
    let _ = crate::store::sync_mock_rule(conn, &saved);
    Ok(saved)
}

pub fn delete_mock_rule(conn: &Connection, id: i64) -> Result<()> {
    wrap_store(crate::store::delete_mock_rule(conn, id))
}

// ---------------------------------------------------------------------------
// 变更记录（协作）
// ---------------------------------------------------------------------------

/// 当前操作者名称：优先 `APISTUDIO_ACTOR`，其次系统用户名 / 计算机名，最后回退「本机」。
pub fn actor_name() -> String {
    for key in ["APISTUDIO_ACTOR", "USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    "本机".into()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_seeds_example_apis_rules_and_env_vars() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seed.db");
        let conn = init(&path).unwrap();

        let projects = list_projects(&conn).unwrap();
        assert_eq!(projects.len(), 1);
        let project_id = projects[0].id;

        let folders = list_folders(&conn, project_id).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "示例接口");

        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        assert!(apis.iter().all(|a| a.folder_id == folders[0].id));
        let (ex_pid, ex_folder) = examples_folder_info(&conn).unwrap().expect("新建库应登记置顶示例目录");
        assert_eq!((ex_pid, ex_folder), (project_id, folders[0].id));
        assert!(apis.iter().all(|a| a.spec.url.starts_with("{{baseUrl}}/api/")));
        assert!(apis.iter().any(|a| a.name == "用户列表" && a.spec.method == "GET" && !a.spec.assertions.is_empty()));
        assert!(apis.iter().any(|a| a.name == "创建用户" && a.spec.method == "POST" && a.spec.body_type == "json"));
        assert!(apis.iter().any(|a| a.name == "当前登录用户" && a.spec.headers.iter().any(|h| h.key == "Authorization")));

        let rules = list_mock_rules(&conn, project_id).unwrap();
        assert_eq!(rules.len(), 6);
        assert!(rules.iter().all(|r| r.enabled && r.project_id == project_id));

        let envs = list_environments(&conn).unwrap();
        assert_eq!(envs.len(), 1);
        let vars = &envs[0].vars;
        assert!(vars.iter().any(|v| v.key == "baseUrl" && v.value == "http://127.0.0.1:3658"));
        assert!(vars.iter().any(|v| v.key == "token" && !v.value.is_empty()));
    }

    #[test]
    fn reopen_does_not_seed_examples_again_after_user_deletes_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("seed.db");
        let conn = init(&path).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        for api in list_apis(&conn, project_id).unwrap() {
            delete_api(&conn, api.id).unwrap();
        }
        for rule in list_mock_rules(&conn, project_id).unwrap() {
            delete_mock_rule(&conn, rule.id).unwrap();
        }
        for folder in list_folders(&conn, project_id).unwrap() {
            delete_folder(&conn, folder.id).unwrap();
        }
        drop(conn);

        let conn = init(&path).unwrap();
        assert_eq!(list_projects(&conn).unwrap().len(), 1);
        assert!(list_apis(&conn, project_id).unwrap().is_empty());
        assert!(list_mock_rules(&conn, project_id).unwrap().is_empty());
        assert!(list_folders(&conn, project_id).unwrap().is_empty());
    }

    #[tokio::test]
    async fn seeded_examples_pass_against_builtin_mock_after_port_change() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::runtime::Core::open(&dir.path().join("e2e.db")).unwrap();

        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        // 只改设置里的 Mock 端口，环境变量 baseUrl 由 update_settings 自动联动到新端口
        let settings = core.update_settings(|s| s.mock_port = port).unwrap();
        core.mock.start(port).unwrap();

        let env = list_environments(&core.db.lock().unwrap()).unwrap().remove(0);
        let base_url = env.vars.iter().find(|v| v.key == "baseUrl").unwrap().value.clone();
        assert_eq!(base_url, format!("http://127.0.0.1:{port}"));

        let engine = core.engine().unwrap();
        let project_id = list_projects(&core.db.lock().unwrap()).unwrap()[0].id;
        let apis = list_apis(&core.db.lock().unwrap(), project_id).unwrap();
        assert_eq!(apis.len(), 6);
        for api in &apis {
            let case = TestCase {
                id: 1,
                project_id,
                name: api.name.clone(),
                api_id: api.id,
                env_id: env.id,
                ..Default::default()
            };
            let result = crate::runner::run_test_case(&core.db, &engine, &settings, &case).await;
            assert!(
                result.passed,
                "示例接口「{}」未通过：status={} error={:?} results={:?}",
                api.name, result.status, result.error, result.results
            );
            assert!(!result.results.is_empty(), "示例接口「{}」应带有断言", api.name);
        }
        core.mock.stop().unwrap();
    }

    #[test]
    fn replace_local_port_matches_only_exact_local_port() {
        assert_eq!(replace_local_port("http://127.0.0.1:3658", 3658, 4100).as_deref(), Some("http://127.0.0.1:4100"));
        assert_eq!(
            replace_local_port("http://localhost:3658/api/users?page=1", 3658, 4100).as_deref(),
            Some("http://localhost:4100/api/users?page=1")
        );
        assert_eq!(replace_local_port("https://127.0.0.1:3658#frag", 3658, 4100).as_deref(), Some("https://127.0.0.1:4100#frag"));
        // 端口前缀误伤与外部地址都不应被改写
        assert_eq!(replace_local_port("http://127.0.0.1:36580", 3658, 4100), None);
        assert_eq!(replace_local_port("http://127.0.0.1:3658x", 3658, 4100), None);
        assert_eq!(replace_local_port("https://api.example.com:3658", 3658, 4100), None);
        assert_eq!(replace_local_port("{{baseUrl}}/api/users", 3658, 4100), None);
    }

    #[test]
    fn retarget_mock_port_updates_env_vars_only_when_port_matches() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("retarget.db")).unwrap();
        let mut env = list_environments(&conn).unwrap().remove(0);
        env.vars.push(KeyValue::new("other", "http://127.0.0.1:36580"));
        env.vars.push(KeyValue::new("remote", "https://api.example.com:3658"));
        save_environment(&conn, &env).unwrap();

        let changed = retarget_mock_port(&conn, 3658, 4100).unwrap();
        assert_eq!(changed, 1);
        let after = list_environments(&conn).unwrap().remove(0);
        let get = |key: &str| after.vars.iter().find(|v| v.key == key).unwrap().value.clone();
        assert_eq!(get("baseUrl"), "http://127.0.0.1:4100");
        assert_eq!(get("token"), "demo-token");
        assert_eq!(get("other"), "http://127.0.0.1:36580");
        assert_eq!(get("remote"), "https://api.example.com:3658");

        // 再次改成同端口不做任何事
        assert_eq!(retarget_mock_port(&conn, 4100, 4100).unwrap(), 0);
    }

    #[test]
    fn deleted_api_goes_to_trash_and_can_be_restored() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        let target = apis[0].clone();
        let folder_id = target.folder_id;
        let uid_before = entity_uid(&conn, "api", target.id).unwrap().unwrap();

        delete_api(&conn, target.id).unwrap();
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 5);
        assert!(get_api(&conn, target.id).unwrap().is_none());
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].name, target.name);
        assert_eq!(trash[0].folder_name, "示例接口");
        assert!(trash[0].remaining_days >= 89 && trash[0].remaining_days <= 90, "remaining={}", trash[0].remaining_days);

        let (pid, name) = restore_api(&conn, trash[0].id).unwrap().unwrap();
        assert_eq!(pid, project_id);
        assert_eq!(name, target.name);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6);
        let back = apis.iter().find(|a| a.name == target.name).unwrap();
        assert_eq!(back.folder_id, folder_id);
        assert_eq!(entity_uid(&conn, "api", back.id).unwrap().unwrap(), uid_before, "恢复沿用原 uid");
    }

    #[test]
    fn folder_deletion_moves_apis_to_trash_and_restore_falls_back_to_root() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash2.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let folder = list_folders(&conn, project_id).unwrap().remove(0);
        let before = list_apis(&conn, project_id).unwrap().len();
        delete_folder(&conn, folder.id).unwrap();
        assert!(list_apis(&conn, project_id).unwrap().is_empty());
        assert!(list_folders(&conn, project_id).unwrap().is_empty());
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), before);
        assert!(trash.iter().all(|t| t.folder_name == "示例接口"));

        let (_, restored_name) = restore_api(&conn, trash[0].id).unwrap().unwrap();
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 1);
        assert_eq!(apis[0].name, restored_name);
        assert_eq!(apis[0].folder_id, 0, "原目录已删除时应挂回项目根目录");
    }

    #[test]
    fn purge_empty_and_expired_trash() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash3.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let apis = list_apis(&conn, project_id).unwrap();
        let (a, b, c) = (apis[0].id, apis[1].id, apis[2].id);
        delete_api(&conn, a).unwrap();
        delete_api(&conn, b).unwrap();
        let trash = list_trash(&conn, project_id).unwrap();
        let a_trash = trash.iter().find(|t| t.name == apis[0].name).unwrap().id;
        let old = (chrono::Local::now() - chrono::Duration::days(91)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE trash_items SET deleted_at = ?1 WHERE id = ?2", params![old, a_trash]).unwrap();
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].name, apis[1].name);
        assert!(get_api(&conn, a).unwrap().is_none());

        purge_api(&conn, trash[0].id).unwrap();
        assert!(list_trash(&conn, project_id).unwrap().is_empty());

        delete_api(&conn, c).unwrap();
        assert_eq!(empty_trash(&conn, project_id).unwrap(), 1);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 3);
    }

    #[test]
    fn purge_expired_trash_clears_test_case_references() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("trash4.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let api = list_apis(&conn, project_id).unwrap().remove(0);
        let case = save_test_case(
            &conn,
            &TestCase { project_id, name: "引用用例".into(), api_id: api.id, ..Default::default() },
        )
        .unwrap();
        delete_api(&conn, api.id).unwrap();
        // 进入回收站期间用例引用保留，恢复后仍可用
        let after_del = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_del.iter().find(|c| c.id == case.id).unwrap().api_id, api.id);
        let old = (chrono::Local::now() - chrono::Duration::days(120)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE trash_items SET deleted_at = ?1 WHERE api_local_id = ?2", params![old, api.id]).unwrap();
        assert_eq!(purge_expired_trash(&conn, TRASH_RETENTION_DAYS).unwrap(), 1);
        let after_purge = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_purge.iter().find(|c| c.id == case.id).unwrap().api_id, 0);
    }

    #[test]
    fn old_schema_database_is_discarded_and_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE projects (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE apis (id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL, name TEXT NOT NULL, spec TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 INSERT INTO projects (name, description, created_at, updated_at) VALUES ('老项目', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 INSERT INTO apis (project_id, name, spec, created_at, updated_at) VALUES (1, '旧接口', '{\"method\":\"GET\",\"url\":\"https://example.com\"}', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        // 无历史用户：结构版本不一致的旧库直接弃用，按新 schema 重建并种入默认数据
        let conn = init(&path).unwrap();
        let ver: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        let projects = list_projects(&conn).unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, DEFAULT_PROJECT_NAME);
        assert!(list_apis(&conn, projects[0].id).unwrap().iter().all(|a| a.name != "旧接口"));
        let ws = crate::store::list_workspace_infos(&conn).unwrap();
        assert_eq!(ws.len(), 1);
        assert!(std::path::Path::new(&ws[0].path).join("projects").is_dir());
    }

    #[test]
    fn api_status_persists_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("status.db")).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let base = ApiDoc { project_id, name: "状态接口".into(), ..Default::default() };
        // 未指定状态时落库为开发中
        let created = save_api(&conn, &base).unwrap();
        assert_eq!(created.status, API_STATUS_DEFAULT);
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, API_STATUS_DEFAULT);
        // 修改状态后重新读取保持一致
        let mut updated = created.clone();
        updated.status = "done".into();
        save_api(&conn, &updated).unwrap();
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, "done");
        // 清空状态回退为开发中
        updated.status = "  ".into();
        save_api(&conn, &updated).unwrap();
        assert_eq!(get_api(&conn, created.id).unwrap().unwrap().status, API_STATUS_DEFAULT);
    }

    #[test]
    fn move_folder_moves_subtree_and_apis_across_projects() {
        let dir = tempfile::tempdir().unwrap();
        let conn = init(&dir.path().join("move.db")).unwrap();
        let p1 = {
            let saved = save_project(&conn, &Project { name: "源项目".into(), ..Default::default() }).unwrap();
            saved.id
        };
        let p2 = save_project(&conn, &Project { name: "目标项目".into(), ..Default::default() }).unwrap().id;
        let root = save_folder(&conn, &Folder { project_id: p1, parent_id: 0, name: "待移动".into(), ..Default::default() }).unwrap();
        let child = save_folder(&conn, &Folder { project_id: p1, parent_id: root.id, name: "子目录".into(), ..Default::default() }).unwrap();
        let target = save_folder(&conn, &Folder { project_id: p2, parent_id: 0, name: "目标目录".into(), ..Default::default() }).unwrap();
        let api_a = save_api(&conn, &ApiDoc { project_id: p1, folder_id: root.id, name: "根接口".into(), ..Default::default() }).unwrap();
        let api_b = save_api(&conn, &ApiDoc { project_id: p1, folder_id: child.id, name: "子接口".into(), ..Default::default() }).unwrap();
        // 子树收集应包含目录自身与子目录
        let mut ids = folder_subtree_ids(&conn, root.id).unwrap();
        ids.sort();
        let mut expect = vec![root.id, child.id];
        expect.sort();
        assert_eq!(ids, expect);
        // 跨项目移动到目标目录下
        move_folder(&conn, root.id, p2, target.id).unwrap();
        let moved_root = get_folder(&conn, root.id).unwrap().unwrap();
        let moved_child = get_folder(&conn, child.id).unwrap().unwrap();
        assert_eq!((moved_root.project_id, moved_root.parent_id), (p2, target.id));
        assert_eq!((moved_child.project_id, moved_child.parent_id), (p2, root.id));
        assert_eq!(get_api(&conn, api_a.id).unwrap().unwrap().project_id, p2);
        assert_eq!(get_api(&conn, api_b.id).unwrap().unwrap().project_id, p2);
        assert!(list_folders(&conn, p1).unwrap().is_empty());
        assert!(list_apis(&conn, p1).unwrap().is_empty());
        // 同项目内换父目录：挂到项目根目录
        move_folder(&conn, root.id, p2, 0).unwrap();
        assert_eq!(get_folder(&conn, root.id).unwrap().unwrap().parent_id, 0);
        assert_eq!(get_folder(&conn, child.id).unwrap().unwrap().parent_id, root.id);
    }

}
