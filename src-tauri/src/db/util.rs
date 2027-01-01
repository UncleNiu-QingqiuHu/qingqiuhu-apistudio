//! db 内部共享助手：meta 表、时间戳、JSON 编解码、错误桥接、实体 uid、工作区环境解析、
//! 兄弟排序归一、写事务重试与内存库判断。仅 db 子树内部使用。

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::apis::get_api;
use super::envs::get_environment;
use super::folders::get_folder;
use super::settings::get_settings;

pub(crate) const SCHEMA_VERSION: i64 = 9;

/// 内置示例接口的目录名与 meta 标记键。
///
/// `examples_seeded` 记录示例是否已经处理过（新建库时随示例写入、旧库升级时补记），
/// 用于保证「已有项目的老库只补种一次示例，用户删除示例后重启不会再生成」；
/// `examples_folder_id` 记录置顶展示的示例目录 id，前端据此把该目录从项目树中抽出置顶。
pub(crate) const EXAMPLES_FOLDER_NAME: &str = "示例接口";
pub(crate) const META_EXAMPLES_FOLDER_ID: &str = "examples_folder_id";
pub(crate) const META_EXAMPLES_SEEDED: &str = "examples_seeded";

pub(crate) fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional()
}

pub(crate) fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub(crate) fn to_json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

pub(crate) fn from_json<T: DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_str(s).unwrap_or_default()
}

/// 把文件侧的字符串错误转成 rusqlite 错误（命令层统一 to_string 后仍是原消息）。
pub(crate) fn plain_err(e: String) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(e)))
}

pub(crate) fn wrap_store<T>(r: Result<T, String>) -> Result<T> {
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
pub(crate) fn normalize_sibling_order(conn: &Connection, table: &str, kind: &str, project_id: i64, parent_col: &str, parent_id: i64) -> Result<()> {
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
                    crate::store::sync_folder(conn, &f);
                }
            } else if kind == "api" {
                if let Some(a) = get_api(conn, id)? {
                    crate::store::sync_api(conn, &a);
                }
            }
        }
    }
    Ok(())
}

/// 是否为跨进程锁竞争错误（SQLITE_BUSY / SQLITE_LOCKED）。
pub(crate) fn is_busy(e: &rusqlite::Error) -> bool {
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

/// 数据库是否为内存库（内存库只存在于进程内，不落盘，也不启用加密覆盖）。
pub(crate) fn is_memory_db(conn: &Connection) -> bool {
    let file: Option<String> = conn
        .query_row("PRAGMA database_list", [], |r| r.get::<_, String>(2))
        .optional()
        .ok()
        .flatten();
    file.map(|f| f.is_empty()).unwrap_or(true)
}
