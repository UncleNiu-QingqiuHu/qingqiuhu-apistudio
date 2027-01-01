//! 建库与种子数据：schema 创建、默认项目/环境写入、内置示例接口与示例 Mock 规则。

use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;
use super::*;

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn create_schema(conn: &Connection) -> Result<()> {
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
            color       TEXT NOT NULL DEFAULT '',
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
    // 兼容 v0.6.7 及更早版本创建的 v9 库：不升 schema 版本，原地补列，避免整库重建导致索引与设置丢失
    if !table_has_column(conn, "folders", "color")? {
        conn.execute_batch("ALTER TABLE folders ADD COLUMN color TEXT NOT NULL DEFAULT '';")?;
    }
    Ok(())
}

/// 首次建库时的默认数据：默认项目、默认环境；`with_examples` 为真且确实是新建项目时，
/// 再写入一组指向内置 Mock 服务的示例接口、对应 Mock 规则与示例环境变量。
pub(crate) fn seed_defaults(conn: &Connection, with_examples: bool) -> Result<()> {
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
pub(crate) fn seed_examples(conn: &Connection, project_id: i64) -> Result<()> {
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
