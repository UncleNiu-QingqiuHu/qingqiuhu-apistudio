//! 回收站（本地 trash_items 表，仅服务非协作工作区）。

use rusqlite::{Connection, Result};
use crate::model::*;
use super::util::*;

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
