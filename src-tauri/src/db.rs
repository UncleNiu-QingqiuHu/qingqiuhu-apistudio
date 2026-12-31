//! SQLite 持久化层：schema 版本迁移、项目/目录/接口/环境/历史/测试/流程/Mock/设置的 CRUD。

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::model::*;

const SCHEMA_VERSION: i64 = 6;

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
            shared      TEXT NOT NULL DEFAULT '{}',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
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
            updated_at  TEXT NOT NULL,
            deleted_at  TEXT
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
        CREATE TABLE IF NOT EXISTS changelog (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id  INTEGER NOT NULL DEFAULT 0,
            actor       TEXT NOT NULL DEFAULT '',
            action      TEXT NOT NULL,
            target_type TEXT NOT NULL,
            target_name TEXT NOT NULL DEFAULT '',
            detail      TEXT NOT NULL DEFAULT '',
            created_at  TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_changelog_project ON changelog(project_id, id DESC);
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
    // schema v4：旧库的 apis 表可能缺少 deleted_at 列（软删除 / 回收站）。
    // 必须先补列再建索引：CREATE TABLE IF NOT EXISTS 不会给已存在的旧表加列，
    // 直接 CREATE INDEX 会因 no such column 而让整个事务失败、应用无法启动。
    if !has_column(conn, "apis", "deleted_at")? {
        conn.execute("ALTER TABLE apis ADD COLUMN deleted_at TEXT", [])?;
    }
    conn.execute("CREATE INDEX IF NOT EXISTS idx_apis_deleted ON apis(deleted_at)", [])?;
    // schema v5：接口状态列（开发中 / 已完成 / 已废弃），旧库补列并按开发中回填
    if !has_column(conn, "apis", "status")? {
        conn.execute("ALTER TABLE apis ADD COLUMN status TEXT NOT NULL DEFAULT 'developing'", [])?;
    }
    // schema v6：项目 / 目录级统一参数（Header / Query / Cookie），旧库补列后默认空对象
    if !has_column(conn, "projects", "shared")? {
        conn.execute("ALTER TABLE projects ADD COLUMN shared TEXT NOT NULL DEFAULT '{}'", [])?;
    }
    if !has_column(conn, "folders", "shared")? {
        conn.execute("ALTER TABLE folders ADD COLUMN shared TEXT NOT NULL DEFAULT '{}'", [])?;
    }
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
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

/// 旧库升级：还没有示例标记的数据库补种一次示例——已有「示例接口」根目录时登记它，
/// 否则给第一个项目写入示例接口与配套 Mock 规则，并补齐示例依赖的默认环境变量。
/// 已有标记的库（含用户已删除示例的库）直接跳过，不重复写入。
fn ensure_examples(conn: &Connection) -> Result<()> {
    if meta_get(conn, META_EXAMPLES_SEEDED)?.is_some() {
        return Ok(());
    }
    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT f.project_id, f.id FROM folders f JOIN projects p ON p.id = f.project_id
             WHERE f.parent_id = 0 AND f.name = ?1 ORDER BY f.id ASC LIMIT 1",
            params![EXAMPLES_FOLDER_NAME],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((_, folder_id)) = existing {
        meta_set(conn, META_EXAMPLES_FOLDER_ID, &folder_id.to_string())?;
    } else {
        let project_id: Option<i64> = conn
            .query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))
            .optional()?;
        if let Some(project_id) = project_id {
            seed_examples(conn, project_id)?;
            ensure_example_env_vars(conn)?;
        }
    }
    meta_set(conn, META_EXAMPLES_SEEDED, "1")?;
    Ok(())
}

/// 旧库补种示例时，保证默认环境里存在示例接口引用的 `baseUrl` 与 `token` 变量（缺哪个补哪个）。
fn ensure_example_env_vars(conn: &Connection) -> Result<()> {
    let Some((env_id, raw)) = conn
        .query_row("SELECT id, vars FROM environments ORDER BY id ASC LIMIT 1", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .optional()?
    else {
        return Ok(());
    };
    let mut vars: Vec<KeyValue> = from_json(&raw);
    let mut changed = false;
    for (key, value, description) in [
        ("baseUrl", format!("http://127.0.0.1:{}", AppSettings::default().mock_port), "内置 Mock 服务地址，启动 Mock 服务后示例接口可直接发送"),
        ("token", "demo-token".to_string(), "示例登录态令牌，供「当前登录用户」示例接口引用"),
    ] {
        if !vars.iter().any(|v| v.key == key) {
            vars.push(KeyValue { key: key.into(), value, enabled: true, description: description.into(), ..Default::default() });
            changed = true;
        }
    }
    if changed {
        let t = now();
        conn.execute("UPDATE environments SET vars = ?1, updated_at = ?2 WHERE id = ?3", params![to_json(&vars), t, env_id])?;
    }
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

fn migrate_legacy(conn: &Connection, legacy: LegacyData) -> Result<()> {
    write_tx(conn, |tx| {
        tx.execute_batch("DROP TABLE IF EXISTS apis; DROP TABLE IF EXISTS envs;")?;
        create_schema(tx)?;
        seed_defaults(tx, false)?;
        let project_id: i64 = tx.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
        let t = now();
        for api in &legacy.apis {
            let spec = RequestSpec {
                method: api.method.clone(),
                url: api.url.clone(),
                headers: api.headers.clone(),
                query: api.query.clone(),
                body: api.body.clone(),
                body_type: api.body_type.clone(),
                ..Default::default()
            };
            tx.execute(
                "INSERT INTO apis (project_id, folder_id, name, description, sort_order, spec, created_at, updated_at)
                 VALUES (?1, 0, ?2, '', 0, ?3, ?4, ?5)",
                params![project_id, api.name, to_json(&spec), api.updated_at, api.updated_at],
            )?;
        }
        if !legacy.env_vars.is_empty() {
            let env_id: i64 = tx.query_row("SELECT id FROM environments ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
            tx.execute(
                "UPDATE environments SET vars = ?1, updated_at = ?2 WHERE id = ?3",
                params![to_json(&legacy.env_vars), t, env_id],
            )?;
        }
        Ok(())
    })
}

/// 内存数据库（测试用）：schema 与默认数据与磁盘库一致。
pub fn init_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    write_tx(&conn, |tx| {
        create_schema(tx)?;
        seed_defaults(tx, false)
    })?;
    Ok(conn)
}

/// 打开数据库并完成 schema 初始化与旧版本数据迁移。
pub fn init(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 15000;",
    )?;
    let legacy = if has_table(&conn, "apis")? && !has_column(&conn, "apis", "spec")? {
        Some(read_legacy(&conn)?)
    } else {
        None
    };
    match legacy {
        Some(data) => migrate_legacy(&conn, data)?,
        None => write_tx(&conn, |tx| {
            // create_schema 内部已对旧库补齐 apis.deleted_at 列并建立回收站索引
            create_schema(tx)?;
            seed_defaults(tx, true)
        })?,
    }
    // 旧库升级：尚未有示例标记的数据库补种一次示例并登记置顶示例目录
    write_tx(&conn, |tx| ensure_examples(tx))?;
    // 启动时顺带清理回收站中超过保留期的接口
    let _ = purge_expired_trash(&conn, TRASH_RETENTION_DAYS);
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
    let rows = stmt.query_map([], row_to_project)?;
    rows.collect()
}

pub fn get_project(conn: &Connection, id: i64) -> Result<Option<Project>> {
    conn.query_row(
        "SELECT id, name, description, shared, created_at, updated_at FROM projects WHERE id = ?1",
        params![id],
        row_to_project,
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
            "INSERT INTO projects (name, description, shared, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![saved.name, p.description, to_json(&saved.shared), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
    } else {
        // 统一参数只由 set_project_shared 维护，改名 / 改描述时保留库中原值，避免被默认空值覆盖
        conn.execute(
            "UPDATE projects SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
            params![saved.name, p.description, saved.updated_at, p.id],
        )?;
        if let Some(old) = get_project(conn, p.id)? {
            saved.created_at = old.created_at;
            saved.shared = old.shared;
        }
    }
    Ok(saved)
}

/// 更新项目级统一参数。
pub fn set_project_shared(conn: &Connection, id: i64, shared: &SharedParams) -> Result<Option<Project>> {
    conn.execute(
        "UPDATE projects SET shared = ?1, updated_at = ?2 WHERE id = ?3",
        params![to_json(shared), now(), id],
    )?;
    get_project(conn, id)
}

pub fn delete_project(conn: &Connection, id: i64) -> Result<()> {
    write_tx(conn, |tx| {
        tx.execute("DELETE FROM apis WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM folders WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM test_cases WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM test_suites WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM flows WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM mock_rules WHERE project_id = ?1", params![id])?;
        tx.execute("UPDATE history SET project_id = 0 WHERE project_id = ?1", params![id])?;
        tx.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        Ok(())
    })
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
    let rows = stmt.query_map(params![project_id], row_to_folder)?;
    rows.collect()
}

pub fn get_folder(conn: &Connection, id: i64) -> Result<Option<Folder>> {
    conn.query_row(
        "SELECT id, project_id, parent_id, name, sort_order, shared, created_at, updated_at FROM folders WHERE id = ?1",
        params![id],
        row_to_folder,
    )
    .optional()
}

pub fn save_folder(conn: &Connection, f: &Folder) -> Result<Folder> {
    let name = if f.name.trim().is_empty() { "未命名目录".to_string() } else { f.name.trim().to_string() };
    let t = now();
    let mut saved = f.clone();
    saved.name = name;
    saved.updated_at = t.clone();
    if f.id == 0 {
        conn.execute(
            "INSERT INTO folders (project_id, parent_id, name, sort_order, shared, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![f.project_id, f.parent_id, saved.name, f.sort_order, to_json(&saved.shared), t, saved.updated_at],
        )?;
        saved.id = conn.last_insert_rowid();
        saved.created_at = t;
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
    Ok(saved)
}

/// 更新目录级统一参数。
pub fn set_folder_shared(conn: &Connection, id: i64, shared: &SharedParams) -> Result<Option<Folder>> {
    conn.execute(
        "UPDATE folders SET shared = ?1, updated_at = ?2 WHERE id = ?3",
        params![to_json(shared), now(), id],
    )?;
    get_folder(conn, id)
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
                "UPDATE apis SET project_id = ?1 WHERE project_id = ?2 AND folder_id = ?3 AND deleted_at IS NULL",
                params![target_project_id, folder.project_id, fid],
            )?;
        }
        Ok(())
    })
}

/// 删除目录及其全部子目录，目录内的接口一并删除。
pub fn delete_folder(conn: &Connection, id: i64) -> Result<()> {
    write_tx(conn, |tx| {
        let project_id: Option<i64> = tx
            .query_row("SELECT project_id FROM folders WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        let Some(project_id) = project_id else { return Ok(()) };
        let mut ids = vec![id];
        let mut idx = 0;
        while idx < ids.len() {
            let current = ids[idx];
            let mut stmt = tx.prepare("SELECT id FROM folders WHERE project_id = ?1 AND parent_id = ?2")?;
            let children: Vec<i64> = stmt.query_map(params![project_id, current], |r| r.get(0))?.collect::<Result<Vec<_>>>()?;
            ids.extend(children);
            idx += 1;
        }
        let t = now();
        for fid in &ids {
            // 目录内的接口软删除进回收站，目录本身硬删；恢复时目录不存在会挂回根目录
            tx.execute(
                "UPDATE apis SET deleted_at = ?1 WHERE project_id = ?2 AND folder_id = ?3 AND deleted_at IS NULL",
                params![t, project_id, fid],
            )?;
            tx.execute("DELETE FROM folders WHERE id = ?1", params![fid])?;
        }
        Ok(())
    })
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
        "SELECT {API_COLS} FROM apis WHERE project_id = ?1 AND deleted_at IS NULL ORDER BY sort_order ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![project_id], row_to_api)?;
    rows.collect()
}

pub fn get_api(conn: &Connection, id: i64) -> Result<Option<ApiDoc>> {
    let sql = format!("SELECT {API_COLS} FROM apis WHERE id = ?1 AND deleted_at IS NULL");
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
    saved.status = normalize_api_status(&a.status);
    if saved.project_id == 0 {
        saved.project_id = conn.query_row("SELECT id FROM projects ORDER BY id ASC LIMIT 1", [], |r| r.get(0))?;
    }
    saved.updated_at = t.clone();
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
                    status = ?5, sort_order = ?6, spec = ?7, updated_at = ?8 WHERE id = ?9",
            params![
                saved.project_id,
                saved.folder_id,
                saved.name,
                saved.description,
                saved.status,
                saved.sort_order,
                to_json(&saved.spec),
                saved.updated_at,
                a.id
            ],
        )?;
    }
    Ok(saved)
}

/// 删除接口：软删除进回收站（写入 deleted_at），不清理测试用例引用，恢复后引用仍在。
pub fn delete_api(conn: &Connection, id: i64) -> Result<()> {
    let t = now();
    write_tx(conn, |tx| {
        tx.execute(
            "UPDATE apis SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![t, id],
        )?;
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// 回收站
// ---------------------------------------------------------------------------

/// 回收站保留天数：超过该天数的已删除接口在启动与查看回收站时自动清理。
pub const TRASH_RETENTION_DAYS: i64 = 90;

fn remaining_days(deleted_at: &str, retention_days: i64) -> i64 {
    let Ok(dt) = chrono::NaiveDateTime::parse_from_str(deleted_at, "%Y-%m-%d %H:%M:%S") else {
        return retention_days;
    };
    let expire = dt + chrono::Duration::days(retention_days);
    let left = (expire - chrono::Local::now().naive_local()).num_seconds();
    if left <= 0 {
        0
    } else {
        (left + 86_399) / 86_400
    }
}

/// 清理回收站中超过保留期的接口：硬删除并清空测试用例对它们的引用，返回清理数量。
pub fn purge_expired_trash(conn: &Connection, days: i64) -> Result<usize> {
    let cutoff = (chrono::Local::now() - chrono::Duration::days(days))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    write_tx(conn, |tx| {
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM apis WHERE deleted_at IS NOT NULL AND deleted_at < ?1")?;
            let rows = stmt.query_map(params![cutoff], |r| r.get(0))?;
            rows.collect::<Result<Vec<_>>>()?
        };
        for id in &ids {
            tx.execute("UPDATE test_cases SET api_id = 0 WHERE api_id = ?1", params![id])?;
            tx.execute("DELETE FROM apis WHERE id = ?1", params![id])?;
        }
        Ok(ids.len())
    })
}

/// 列出回收站中的接口（`project_id` 为 0 时返回全部项目），按删除时间倒序；查询前先清理超期项。
pub fn list_trash(conn: &Connection, project_id: i64) -> Result<Vec<TrashItem>> {
    let _ = purge_expired_trash(conn, TRASH_RETENTION_DAYS);
    let raw: Vec<(i64, i64, i64, String, String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, project_id, folder_id, name, spec, deleted_at FROM apis
             WHERE deleted_at IS NOT NULL AND (?1 = 0 OR project_id = ?1)
             ORDER BY deleted_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>>>()?
    };
    let mut items = Vec::with_capacity(raw.len());
    for (id, pid, folder_id, name, spec_raw, deleted_at) in raw {
        let spec: RequestSpec = from_json(&spec_raw);
        let folder_name: String = conn
            .query_row("SELECT name FROM folders WHERE id = ?1", params![folder_id], |r| r.get(0))
            .optional()?
            .unwrap_or_default();
        let remaining = remaining_days(&deleted_at, TRASH_RETENTION_DAYS);
        items.push(TrashItem {
            id,
            project_id: pid,
            folder_id,
            folder_name,
            name,
            method: spec.method,
            url: spec.url,
            deleted_at,
            remaining_days: remaining,
        });
    }
    Ok(items)
}

/// 从回收站恢复接口：清除 deleted_at；原目录已被删除时挂回项目根目录。返回 (项目 id, 接口名)。
pub fn restore_api(conn: &Connection, id: i64) -> Result<Option<(i64, String)>> {
    write_tx(conn, |tx| {
        let row: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT project_id, folder_id, name FROM apis WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((project_id, folder_id, name)) = row else {
            return Ok(None);
        };
        let folder_exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM folders WHERE id = ?1",
            params![folder_id],
            |r| r.get(0),
        )?;
        let target_folder = if folder_exists > 0 { folder_id } else { 0 };
        tx.execute(
            "UPDATE apis SET deleted_at = NULL, folder_id = ?1 WHERE id = ?2",
            params![target_folder, id],
        )?;
        Ok(Some((project_id, name)))
    })
}

/// 彻底删除回收站中的某个接口（仅限已删除的），并清空测试用例引用。
pub fn purge_api(conn: &Connection, id: i64) -> Result<()> {
    write_tx(conn, |tx| {
        tx.execute("UPDATE test_cases SET api_id = 0 WHERE api_id = ?1", params![id])?;
        tx.execute("DELETE FROM apis WHERE id = ?1 AND deleted_at IS NOT NULL", params![id])?;
        Ok(())
    })
}

/// 清空回收站：`project_id` 为 0 时清空全部项目，否则只清该项目，返回删除数量。
pub fn empty_trash(conn: &Connection, project_id: i64) -> Result<usize> {
    write_tx(conn, |tx| {
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM apis WHERE deleted_at IS NOT NULL AND (?1 = 0 OR project_id = ?1)",
            )?;
            let rows = stmt.query_map(params![project_id], |r| r.get(0))?;
            rows.collect::<Result<Vec<_>>>()?
        };
        for id in &ids {
            tx.execute("UPDATE test_cases SET api_id = 0 WHERE api_id = ?1", params![id])?;
            tx.execute("DELETE FROM apis WHERE id = ?1", params![id])?;
        }
        Ok(ids.len())
    })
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
    write_tx(conn, |tx| {
        let envs = list_environments(tx)?;
        let mut changed = 0usize;
        for mut env in envs {
            let mut dirty = false;
            for kv in env.vars.iter_mut() {
                if let Some(next) = replace_local_port(&kv.value, old_port, new_port) {
                    kv.value = next;
                    dirty = true;
                    changed += 1;
                }
            }
            if dirty {
                tx.execute(
                    "UPDATE environments SET vars = ?1, updated_at = ?2 WHERE id = ?3",
                    params![to_json(&env.vars), now(), env.id],
                )?;
            }
        }
        Ok(changed)
    })
}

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
        let id: i64 = write_tx(conn, |tx| {
            tx.execute(
                "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(name) DO UPDATE SET vars = excluded.vars, updated_at = excluded.updated_at",
                params![saved.name, to_json(&e.vars), t, saved.updated_at],
            )?;
            tx.query_row("SELECT id FROM environments WHERE name = ?1", params![saved.name], |r| r.get(0))
        })?;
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
    write_tx(conn, |tx| {
        tx.execute("DELETE FROM environments WHERE id = ?1", params![id])?;
        tx.execute("UPDATE test_cases SET env_id = 0 WHERE env_id = ?1", params![id])?;
        Ok(())
    })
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
    write_tx(conn, |tx| {
        tx.execute(
            "INSERT INTO history (project_id, api_id, name, method, url, status, duration_ms, size_bytes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![h.project_id, h.api_id, h.name, h.method, h.url, h.status, h.duration_ms, h.size_bytes, t],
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
    write_tx(conn, |tx| {
        tx.execute("DELETE FROM test_cases WHERE id = ?1", params![id])?;
        // 同步清理用例集中对它的引用
        let suites = list_test_suites(tx, 0)?;
        for mut s in suites {
            let before = s.case_ids.len();
            s.case_ids.retain(|x| *x != id);
            if s.case_ids.len() != before {
                save_test_suite(tx, &s)?;
            }
        }
        Ok(())
    })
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

/// 写入一条变更记录。
pub fn add_changelog(
    conn: &Connection,
    project_id: i64,
    action: &str,
    target_type: &str,
    target_name: &str,
    detail: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO changelog (project_id, actor, action, target_type, target_name, detail, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![project_id, actor_name(), action, target_type, target_name, detail, now()],
    )?;
    Ok(conn.last_insert_rowid())
}

/// 列出变更记录：`project_id` 为 0 时返回全部；大于 0 时返回该项目记录与全局记录（project_id = 0）。
pub fn list_changelog(conn: &Connection, project_id: i64, limit: i64) -> Result<Vec<ChangeLogEntry>> {
    let keep = limit.clamp(1, 2000);
    let mut stmt = conn.prepare(
        "SELECT id, project_id, actor, action, target_type, target_name, detail, created_at
         FROM changelog WHERE (?1 = 0 OR project_id = ?1 OR project_id = 0)
         ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![project_id, keep], |row| {
        Ok(ChangeLogEntry {
            id: row.get(0)?,
            project_id: row.get(1)?,
            actor: row.get(2)?,
            action: row.get(3)?,
            target_type: row.get(4)?,
            target_name: row.get(5)?,
            detail: row.get(6)?,
            created_at: row.get(7)?,
        })
    })?;
    rows.collect()
}

/// 清空变更记录：`project_id` 为 0 时清空全部，否则只清该项目记录。
pub fn clear_changelog(conn: &Connection, project_id: i64) -> Result<()> {
    if project_id == 0 {
        conn.execute("DELETE FROM changelog", [])?;
    } else {
        conn.execute("DELETE FROM changelog WHERE project_id = ?1", params![project_id])?;
    }
    Ok(())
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
    fn old_database_gets_examples_once_and_deleted_examples_stay_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        {
            // 模拟升级前的老库：已有项目与环境，但没有示例目录与示例标记
            let conn = Connection::open(&path).unwrap();
            create_schema(&conn).unwrap();
            let t = now();
            conn.execute(
                "INSERT INTO projects (name, description, created_at, updated_at) VALUES (?1, '', ?2, ?2)",
                params!["老项目", t],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO environments (name, vars, created_at, updated_at) VALUES ('默认环境', '[]', ?1, ?1)",
                params![t],
            )
            .unwrap();
        }
        let conn = init(&path).unwrap();
        let project_id = list_projects(&conn).unwrap()[0].id;
        let apis = list_apis(&conn, project_id).unwrap();
        assert_eq!(apis.len(), 6, "老库升级后应补种 6 个示例接口");
        assert_eq!(list_mock_rules(&conn, project_id).unwrap().len(), 6);
        let (ex_pid, ex_folder) = examples_folder_info(&conn).unwrap().expect("应登记置顶示例目录");
        assert_eq!(ex_pid, project_id);
        assert_eq!(get_folder(&conn, ex_folder).unwrap().unwrap().name, "示例接口");
        assert!(apis.iter().all(|a| a.folder_id == ex_folder));
        let env = list_environments(&conn).unwrap().remove(0);
        assert!(env.vars.iter().any(|v| v.key == "baseUrl"), "补种示例时应补齐 baseUrl 环境变量");
        assert!(env.vars.iter().any(|v| v.key == "token"), "补种示例时应补齐 token 环境变量");

        // 用户删除全部示例接口后重启，不再补种，示例目录仍可供置顶区展示（为空）
        for api in apis {
            delete_api(&conn, api.id).unwrap();
        }
        drop(conn);
        let conn = init(&path).unwrap();
        assert!(list_apis(&conn, project_id).unwrap().is_empty());
        assert_eq!(examples_folder_info(&conn).unwrap(), Some((project_id, ex_folder)));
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

        delete_api(&conn, target.id).unwrap();
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 5);
        assert!(get_api(&conn, target.id).unwrap().is_none());

        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, target.id);
        assert_eq!(trash[0].name, target.name);
        assert_eq!(trash[0].folder_name, "示例接口");
        assert!(trash[0].remaining_days >= 89 && trash[0].remaining_days <= 90, "remaining={}", trash[0].remaining_days);

        let (pid, name) = restore_api(&conn, target.id).unwrap().unwrap();
        assert_eq!(pid, project_id);
        assert_eq!(name, target.name);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        let back = get_api(&conn, target.id).unwrap().unwrap();
        assert_eq!(back.folder_id, folder_id);
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 6);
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
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), before);
        assert!(trash.iter().all(|t| t.folder_name.is_empty()));

        let id = trash[0].id;
        restore_api(&conn, id).unwrap();
        let back = get_api(&conn, id).unwrap().unwrap();
        assert_eq!(back.folder_id, 0, "原目录已删除时应挂回项目根目录");
        assert_eq!(list_apis(&conn, project_id).unwrap().len(), 1);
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
        // 把 a 的删除时间改成 91 天前，查看回收站时自动清理
        let old = (chrono::Local::now() - chrono::Duration::days(91)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE apis SET deleted_at = ?1 WHERE id = ?2", params![old, a]).unwrap();
        let trash = list_trash(&conn, project_id).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, b);
        assert!(get_api(&conn, a).unwrap().is_none());

        purge_api(&conn, b).unwrap();
        assert!(list_trash(&conn, project_id).unwrap().is_empty());

        delete_api(&conn, c).unwrap();
        assert_eq!(empty_trash(&conn, project_id).unwrap(), 1);
        assert!(list_trash(&conn, project_id).unwrap().is_empty());
        // 未删除的接口不受清空回收站影响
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
        // 软删除期间引用保留，恢复后仍可用
        let after_del = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_del.iter().find(|c| c.id == case.id).unwrap().api_id, api.id);
        let old = (chrono::Local::now() - chrono::Duration::days(120)).format("%Y-%m-%d %H:%M:%S").to_string();
        conn.execute("UPDATE apis SET deleted_at = ?1 WHERE id = ?2", params![old, api.id]).unwrap();
        assert_eq!(purge_expired_trash(&conn, TRASH_RETENTION_DAYS).unwrap(), 1);
        let after_purge = list_test_cases(&conn, project_id).unwrap();
        assert_eq!(after_purge.iter().find(|c| c.id == case.id).unwrap().api_id, 0);
    }

    #[test]
    fn upgrade_v3_database_without_deleted_at_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            // 模拟 schema v3 旧库：apis 表已存在但没有 deleted_at 列
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE projects (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE folders (id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL, parent_id INTEGER NOT NULL DEFAULT 0, name TEXT NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE apis (id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL, folder_id INTEGER NOT NULL DEFAULT 0, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', sort_order INTEGER NOT NULL DEFAULT 0, spec TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 INSERT INTO projects (name, description, created_at, updated_at) VALUES ('老项目', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 INSERT INTO apis (project_id, name, spec, created_at, updated_at) VALUES (1, '旧接口', '{\"method\":\"GET\",\"url\":\"https://example.com\"}', '2026-01-01 00:00:00', '2026-01-01 00:00:00');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        let conn = init(&path).unwrap();
        assert!(has_column(&conn, "apis", "deleted_at").unwrap());
        // schema v5：旧库补 status 列并按开发中回填
        assert!(has_column(&conn, "apis", "status").unwrap());
        let idx: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_apis_deleted'",
            [],
            |r| r.get(0),
        )
        .unwrap();
        assert_eq!(idx, 1);
        let apis = list_apis(&conn, 1).unwrap();
        // 升级时旧接口原样保留，同时按新规则为老库补种 6 个示例接口
        assert_eq!(apis.len(), 7);
        let legacy = apis.iter().find(|a| a.name == "旧接口").unwrap();
        assert_eq!(legacy.status, API_STATUS_DEFAULT);
        drop(conn);
        // 再次打开不应报错（补列与建索引均幂等，且示例不重复写入）
        let conn = init(&path).unwrap();
        assert!(has_column(&conn, "apis", "deleted_at").unwrap());
        assert_eq!(list_apis(&conn, 1).unwrap().len(), 7);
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
