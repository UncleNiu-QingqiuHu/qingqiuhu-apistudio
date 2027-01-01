//! 环境与变量 CRUD、Mock 端口变更时的本地地址改写。

use std::collections::BTreeMap;
use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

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
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?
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
    crate::store::sync_environment(conn, &stored);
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
