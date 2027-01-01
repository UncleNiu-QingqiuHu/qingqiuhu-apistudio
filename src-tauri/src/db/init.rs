//! 数据库初始化：内存库与磁盘库入口，含旧版明文凭据迁移。

use std::path::Path;
use rusqlite::{Connection, Result, OptionalExtension};
use super::util::*;
use super::*;

/// 把默认工作区在索引中的旧路径（旧数据根/workspace）改到新数据根下的 workspace；其它路径（附加或克隆的外部 Git 工作区）保持不变。
fn migrate_legacy_workspace_path(conn: &Connection, old_root: &Path, new_root: &Path) -> Result<usize> {
    let old_default = old_root.join("workspace").display().to_string();
    let new_default = new_root.join("workspace").display().to_string();
    if old_default == new_default || !new_root.join("workspace").is_dir() {
        return Ok(0);
    }
    conn.execute(
        "UPDATE workspaces SET path = ?1 WHERE path = ?2",
        rusqlite::params![new_default, old_default],
    )
}

/// 内存数据库（测试用）：schema 与默认数据与磁盘库一致（无工作区）。
pub fn init_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    write_tx(&conn, create_schema)?;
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
    write_tx(&conn, create_schema)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    let project_count: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
    if project_count == 0 {
        write_tx(&conn, |tx| seed_defaults(tx, true))?;
    }
    let data_root = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| crate::runtime::data_info().root.clone());
    // 旧版默认工作区与数据库同处一个目录；升级到 Data 子目录后工作区文件已一并复制，这里把索引里的旧路径改指新位置
    if let Some(old_root) = crate::runtime::data_info().migrated_from.clone() {
        migrate_legacy_workspace_path(&conn, &old_root, &data_root).map_err(|e| plain_err(e.to_string()))?;
    }
    crate::store::bootstrap_workspace(&conn, &data_root).map_err(plain_err)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_schema_adds_color_column_without_rebuilding_v9_database() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL,
                parent_id INTEGER NOT NULL DEFAULT 0,
                name TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0,
                shared TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT INTO folders (project_id, name, created_at, updated_at) VALUES (1, '旧目录', '2027-01-01', '2027-01-01');",
        )
        .unwrap();
        create_schema(&conn).unwrap();
        let color: String = conn.query_row("SELECT color FROM folders WHERE name = '旧目录'", [], |r| r.get(0)).unwrap();
        assert_eq!(color, "", "旧库原地补列后既有目录颜色应为空串");
        // 幂等：再次调用不报 duplicate column
        create_schema(&conn).unwrap();
    }

    #[test]
    fn legacy_workspace_path_is_retargeted_after_data_dir_migration() {
        let dir = tempfile::tempdir().unwrap();
        let old_root = dir.path().join("exe");
        let new_root = dir.path().join("exe").join("Data");
        std::fs::create_dir_all(old_root.join("workspace")).unwrap();
        std::fs::create_dir_all(new_root.join("workspace")).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, path TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, path) VALUES (1, ?1), (2, ?2)",
            rusqlite::params![
                old_root.join("workspace").display().to_string(),
                dir.path().join("external-repo").display().to_string()
            ],
        )
        .unwrap();

        let changed = migrate_legacy_workspace_path(&conn, &old_root, &new_root).unwrap();
        assert_eq!(changed, 1);
        let p1: String = conn.query_row("SELECT path FROM workspaces WHERE id = 1", [], |r| r.get(0)).unwrap();
        let p2: String = conn.query_row("SELECT path FROM workspaces WHERE id = 2", [], |r| r.get(0)).unwrap();
        assert_eq!(p1, new_root.join("workspace").display().to_string());
        assert_eq!(p2, dir.path().join("external-repo").display().to_string(), "外部 Git 工作区路径不应被改写");
    }
}
