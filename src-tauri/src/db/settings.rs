//! 应用设置读写（凭据项经 vault 密封覆盖）。

use rusqlite::{params, Connection, Result, OptionalExtension};
use crate::model::*;
use super::util::*;

// ---------------------------------------------------------------------------
// 设置
// ---------------------------------------------------------------------------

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
