//! 凭据保险库：本地加密覆盖是凭据的唯一密文副本。
//!
//! 数据库列与工作区仓库文件只保存剥离后的定义，真实凭据以 AEAD 密文保存在
//! `<数据目录>/local-secrets/<工作区 id>/<实体 uid>.secret`，AAD 绑定工作区 uid、
//! 实体 uid 与字段名；读取路径由本模块解密水合回模型，写入路径由本模块加密落盘。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{AuthConfig, Environment, Folder, Project, SharedParams};
use crate::runtime;
use crate::workspace;

/// `AuthConfig` 中纳入加密范围的五个字段（与既有剥离口径一致）。
pub const AUTH_FIELDS: [&str; 5] = ["bearer_token", "basic_username", "basic_password", "api_key_value", "oauth2_token"];

#[derive(Debug, Serialize, Deserialize)]
struct SecretFile {
    v: u32,
    items: BTreeMap<String, String>,
}

fn keystore() -> qqhu_secret::Keystore {
    qqhu_secret::Keystore::new(runtime::data_info().root.clone())
}

/// 当前主密钥保护载体的中文名（界面展示用）。
pub fn backend() -> &'static str {
    keystore().backend()
}

/// 主密钥当前是否已存在（不创建）。
pub fn key_ready() -> bool {
    keystore().exists()
}

type KeyCache = Mutex<Option<(std::path::PathBuf, Arc<qqhu_secret::MasterKey>)>>;
static KEY_CACHE: KeyCache = Mutex::new(None);

fn cached_key() -> Option<Arc<qqhu_secret::MasterKey>> {
    let root = runtime::data_info().root.clone();
    let guard = KEY_CACHE.lock().ok()?;
    match guard.as_ref() {
        Some((p, k)) if *p == root => Some(k.clone()),
        _ => None,
    }
}

fn store_cached_key(key: qqhu_secret::MasterKey) -> Arc<qqhu_secret::MasterKey> {
    let root = runtime::data_info().root.clone();
    let key = Arc::new(key);
    if let Ok(mut guard) = KEY_CACHE.lock() {
        *guard = Some((root, key.clone()));
    }
    key
}

/// 仅在没有任何已加密凭据时允许重建主密钥（删除旧密钥，下次写入时重新生成）。
pub fn reset_keystore() -> Result<(), String> {
    if any_encrypted_file() {
        return Err("数据目录中存在已加密凭据，不能重建主密钥；请先在设置页清除本工作区凭据".into());
    }
    keystore().delete().map_err(|e| format!("删除主密钥失败：{e}"))?;
    if let Ok(mut guard) = KEY_CACHE.lock() {
        *guard = None;
    }
    Ok(())
}

fn key_for_read() -> Result<Arc<qqhu_secret::MasterKey>, String> {
    if let Some(k) = cached_key() {
        return Ok(k);
    }
    let key = keystore().load().map_err(|e| format!("读取主密钥失败：{e}"))?;
    Ok(store_cached_key(key))
}

fn any_encrypted_file() -> bool {
    let base = runtime::data_info().root.join("local-secrets");
    let Ok(rd) = std::fs::read_dir(&base) else { return false };
    for ws_dir in rd.flatten() {
        if !ws_dir.path().is_dir() {
            continue;
        }
        if let Ok(files) = std::fs::read_dir(ws_dir.path()) {
            if files.flatten().any(|f| f.path().extension().and_then(|s| s.to_str()) == Some("secret")) {
                return true;
            }
        }
    }
    false
}

fn key_for_write() -> Result<Arc<qqhu_secret::MasterKey>, String> {
    if let Some(k) = cached_key() {
        return Ok(k);
    }
    let ks = keystore();
    if ks.exists() {
        let key = ks.load().map_err(|e| format!("读取主密钥失败：{e}"))?;
        return Ok(store_cached_key(key));
    }
    if any_encrypted_file() {
        return Err("主密钥缺失：数据目录中存在已加密凭据，但主密钥不可用，请在设置页清除本工作区凭据后重新录入".into());
    }
    let key = ks.load_or_create().map_err(|e| format!("创建主密钥失败：{e}"))?;
    Ok(store_cached_key(key))
}

fn aad(ws_uid: &str, entity_uid: &str, field: &str) -> String {
    format!("enc:v1|{ws_uid}|{entity_uid}|{field}")
}

/// 工作区跨机器 uid；工作区不存在或为内存库（0）时返回 None。
pub fn workspace_uid(conn: &Connection, ws_id: i64) -> Option<String> {
    if ws_id == 0 {
        return None;
    }
    conn.query_row("SELECT uid FROM workspaces WHERE id = ?1", params![ws_id], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
}

pub fn secret_path(ws_id: i64, entity_uid: &str) -> std::path::PathBuf {
    workspace::secrets_dir(ws_id).join(format!("{entity_uid}.secret"))
}

pub fn legacy_path(ws_id: i64, entity_uid: &str) -> std::path::PathBuf {
    workspace::secrets_dir(ws_id).join(format!("{entity_uid}.json"))
}

fn parse_legacy(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) {
        for (k, v) in map {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    out.insert(k, s.to_string());
                }
            }
        }
    }
    out
}

/// 设置全局作用域：`local-secrets/_global/<作用域 uid>.secret`，AAD 的 scope 固定为 `global`。
const SETTINGS_SCOPE: &str = "global";
/// 设置类凭据在加密覆盖中的字段名。
pub const SETTINGS_API_KEY_FIELD: &str = "agent.api_key";

fn global_dir() -> std::path::PathBuf {
    runtime::data_info().root.join("local-secrets").join("_global")
}

fn global_secret_path(scope_uid: &str) -> std::path::PathBuf {
    global_dir().join(format!("{scope_uid}.secret"))
}

fn chmod_600(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// 读取并解密一个密文覆盖文件；文件不存在返回 `Ok(None)`，解密失败返回明确错误。
fn read_sealed_file(path: &std::path::Path, scope: &str, entity_uid: &str) -> Result<Option<BTreeMap<String, String>>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("读取凭据覆盖失败：{e}"))?;
    let file: SecretFile = serde_json::from_str(&text).map_err(|e| format!("凭据覆盖文件格式损坏：{e}"))?;
    let key = key_for_read()?;
    let mut out = BTreeMap::new();
    for (field, blob) in &file.items {
        let plain = key
            .open(&aad(scope, entity_uid, field), blob)
            .map_err(|e| format!("凭据解密失败（{entity_uid}/{field}）：{e}"))?;
        if !plain.is_empty() {
            out.insert(field.clone(), plain);
        }
    }
    Ok(Some(out))
}

/// 把凭据表加密后写入指定文件（空表时删除文件）。
fn write_sealed_file(path: &std::path::Path, scope: &str, entity_uid: &str, items: &BTreeMap<String, String>) -> Result<(), String> {
    let non_empty: Vec<(&String, &String)> = items.iter().filter(|(_, v)| !v.is_empty()).collect();
    if non_empty.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    let key = key_for_write()?;
    let mut sealed = BTreeMap::new();
    for (field, plain) in non_empty {
        let blob = key
            .seal(&aad(scope, entity_uid, field), plain)
            .map_err(|e| format!("凭据加密失败（{entity_uid}/{field}）：{e}"))?;
        sealed.insert(field.clone(), blob);
    }
    let text = serde_json::to_string_pretty(&SecretFile { v: 1, items: sealed }).map_err(|e| e.to_string())?;
    workspace::atomic_write(path, text.as_bytes())?;
    chmod_600(path);
    Ok(())
}

/// 读取某实体的已解密凭据表；文件不存在返回空表，解密失败返回明确错误。
pub fn read_items(conn: &Connection, ws_id: i64, entity_uid: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(wuid) = workspace_uid(conn, ws_id) else { return Ok(BTreeMap::new()) };
    let path = secret_path(ws_id, entity_uid);
    if let Some(items) = read_sealed_file(&path, &wuid, entity_uid)? {
        return Ok(items);
    }
    // 迁移前遗留的明文覆盖（迁移失败时兜底读取，下一次启动继续尝试迁移）
    let legacy = legacy_path(ws_id, entity_uid);
    if legacy.is_file() {
        let text = std::fs::read_to_string(&legacy).map_err(|e| format!("读取遗留凭据覆盖失败：{e}"))?;
        return Ok(parse_legacy(&text));
    }
    Ok(BTreeMap::new())
}

fn write_sealed(conn: &Connection, ws_id: i64, entity_uid: &str, items: &BTreeMap<String, String>) -> Result<(), String> {
    let Some(wuid) = workspace_uid(conn, ws_id) else { return Err("工作区不存在，无法保存凭据".into()) };
    let path = secret_path(ws_id, entity_uid);
    write_sealed_file(&path, &wuid, entity_uid, items)?;
    let _ = std::fs::remove_file(legacy_path(ws_id, entity_uid));
    Ok(())
}

/// 读取全局设置作用域的凭据表（目前仅模型 API Key）。
pub fn read_settings_items(scope_uid: &str) -> Result<BTreeMap<String, String>, String> {
    Ok(read_sealed_file(&global_secret_path(scope_uid), SETTINGS_SCOPE, scope_uid)?.unwrap_or_default())
}

/// 写入全局设置作用域的凭据表（全量替换，空表删除文件）。
pub fn write_settings_items(scope_uid: &str, items: &BTreeMap<String, String>) -> Result<(), String> {
    write_sealed_file(&global_secret_path(scope_uid), SETTINGS_SCOPE, scope_uid, items)
}

/// 删除全局设置作用域的全部密文（“清除本工作区凭据”与重置主密钥的修复路径共用）。
pub fn clear_global_settings() -> Result<usize, String> {
    let dir = global_dir();
    let mut n = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            if entry.path().is_file() && entry.path().extension().and_then(|s| s.to_str()) == Some("secret") {
                if std::fs::remove_file(entry.path()).is_ok() {
                    n += 1;
                }
            }
        }
    }
    Ok(n)
}

/// 写入某实体的加密覆盖（全量替换，空表时删除文件）。
pub fn write_items(conn: &Connection, ws_id: i64, entity_uid: &str, items: &BTreeMap<String, String>) -> Result<(), String> {
    if workspace_uid(conn, ws_id).is_none() {
        return Ok(());
    }
    write_sealed(conn, ws_id, entity_uid, items)
}

/// 读取并合并已有凭据表（读取失败时返回错误，绝不静默覆盖旧密文）。
pub fn merge_items(conn: &Connection, ws_id: i64, entity_uid: &str, own: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
    let mut items = read_items(conn, ws_id, entity_uid)?;
    for (k, v) in own {
        if !v.is_empty() {
            items.insert(k.clone(), v.clone());
        }
    }
    Ok(items)
}

/// 删除某实体的覆盖文件（含遗留明文文件）。
pub fn remove_items(ws_id: i64, entity_uid: &str) {
    let _ = std::fs::remove_file(secret_path(ws_id, entity_uid));
    let _ = std::fs::remove_file(legacy_path(ws_id, entity_uid));
}

/// 清除某工作区的全部本机密文（供设置页“清除本工作区凭据”使用），返回删除的文件数。
pub fn clear_workspace(ws_id: i64) -> Result<usize, String> {
    let dir = workspace::secrets_dir(ws_id);
    let mut n = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            if entry.path().is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".secret") || name.ends_with(".json") {
                    if std::fs::remove_file(entry.path()).is_ok() {
                        n += 1;
                    }
                }
            }
        }
    }
    Ok(n)
}

/// 收集工作区内全部覆盖凭据的明文值（仅内存比对用，供提交前扫描）。
pub fn collect_plaintexts(conn: &Connection, ws_id: i64) -> Vec<String> {
    let dir = workspace::secrets_dir(ws_id);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&dir) else { return out };
    let key = key_for_read().ok();
    let wuid = workspace_uid(conn, ws_id);
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if stem.is_empty() {
            continue;
        }
        if ext == "json" {
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.extend(parse_legacy(&text).into_values());
            }
        } else if ext == "secret" {
            let (Some(key), Some(wuid)) = (key.as_ref(), wuid.as_deref()) else { continue };
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(file) = serde_json::from_str::<SecretFile>(&text) else { continue };
            for (field, blob) in &file.items {
                if let Ok(plain) = key.open(&aad(wuid, &stem, field), blob) {
                    if !plain.is_empty() {
                        out.push(plain);
                    }
                }
            }
        }
    }
    out
}

/// 迁移旧的明文 `.json` 覆盖为 `.secret` 密文覆盖；逐个文件校验解密一致后才删除原文件。
pub fn migrate_legacy(conn: &Connection) -> Result<usize, String> {
    let base = runtime::data_info().root.join("local-secrets");
    let Ok(rd) = std::fs::read_dir(&base) else { return Ok(0) };
    let mut migrated = 0usize;
    for ws_entry in rd.flatten() {
        let ws_path = ws_entry.path();
        if !ws_path.is_dir() {
            continue;
        }
        let Ok(ws_id) = ws_entry.file_name().to_string_lossy().parse::<i64>() else { continue };
        let Some(wuid) = workspace_uid(conn, ws_id) else { continue };
        let Ok(files) = std::fs::read_dir(&ws_path) else { continue };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let uid = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            if uid.is_empty() {
                continue;
            }
            let target = secret_path(ws_id, &uid);
            if target.is_file() {
                // 已有密文覆盖：明文残留直接移除
                let _ = std::fs::remove_file(&path);
                continue;
            }
            let items = match std::fs::read_to_string(&path) {
                Ok(text) => parse_legacy(&text),
                Err(e) => {
                    eprintln!("[apistudio] 读取遗留凭据覆盖失败 {}: {e}", path.display());
                    continue;
                }
            };
            if items.is_empty() {
                let _ = std::fs::remove_file(&path);
                continue;
            }
            let key = match key_for_write() {
                Ok(k) => k,
                Err(e) => return Err(e),
            };
            let mut sealed = BTreeMap::new();
            let mut ok = true;
            for (field, plain) in &items {
                match key.seal(&aad(&wuid, &uid, field), plain) {
                    Ok(blob) => {
                        sealed.insert(field.clone(), blob);
                    }
                    Err(e) => {
                        eprintln!("[apistudio] 加密遗留凭据失败 {}/{}: {e}", uid, field);
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            let text = match serde_json::to_string_pretty(&SecretFile { v: 1, items: sealed }) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("[apistudio] 序列化凭据覆盖失败 {uid}: {e}");
                    continue;
                }
            };
            if let Err(e) = workspace::atomic_write(&target, text.as_bytes()) {
                eprintln!("[apistudio] 写入加密凭据覆盖失败 {}: {e}", target.display());
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600));
            }
            // 回读校验一致后才删除明文原文件
            let verified = std::fs::read_to_string(&target)
                .ok()
                .and_then(|t| serde_json::from_str::<SecretFile>(&t).ok())
                .map(|file| {
                    file.items.iter().all(|(field, blob)| {
                        key.open(&aad(&wuid, &uid, field), blob).ok().as_deref() == items.get(field).map(|s| s.as_str())
                    })
                })
                .unwrap_or(false);
            if verified {
                let _ = std::fs::remove_file(&path);
                migrated += 1;
            } else {
                eprintln!("[apistudio] 凭据覆盖迁移回读校验失败，保留原文件: {}", path.display());
                let _ = std::fs::remove_file(&target);
            }
        }
    }
    Ok(migrated)
}

// ---------------------------------------------------------------------------
// 模型剥离/水合
// ---------------------------------------------------------------------------

/// 剥离 `AuthConfig` 五个字段为凭据表，返回（剥离合集，凭据表）。
pub fn strip_auth(auth: &AuthConfig) -> (AuthConfig, BTreeMap<String, String>) {
    let mut out = auth.clone();
    let mut items = BTreeMap::new();
    for (name, value) in [
        ("bearer_token", &mut out.bearer_token),
        ("basic_username", &mut out.basic_username),
        ("basic_password", &mut out.basic_password),
        ("api_key_value", &mut out.api_key_value),
        ("oauth2_token", &mut out.oauth2_token),
    ] {
        if !value.is_empty() {
            items.insert(name.to_string(), std::mem::take(value));
        }
    }
    (out, items)
}

/// 把凭据表回填进 `AuthConfig`（只填五个字段）。
pub fn apply_auth(auth: &mut AuthConfig, items: &BTreeMap<String, String>) {
    for (name, slot) in [
        ("bearer_token", &mut auth.bearer_token),
        ("basic_username", &mut auth.basic_username),
        ("basic_password", &mut auth.basic_password),
        ("api_key_value", &mut auth.api_key_value),
        ("oauth2_token", &mut auth.oauth2_token),
    ] {
        if let Some(v) = items.get(name) {
            *slot = v.clone();
        }
    }
}

pub fn strip_shared(shared: &SharedParams) -> (SharedParams, BTreeMap<String, String>) {
    let (auth, items) = strip_auth(&shared.auth);
    let mut out = shared.clone();
    out.auth = auth;
    (out, items)
}

pub fn apply_shared(shared: &mut SharedParams, items: &BTreeMap<String, String>) {
    apply_auth(&mut shared.auth, items);
}

/// 把非空的认证字段替换为 `{{字段名}}` 占位（代码生成等出口场景不展开实际凭据）。
pub fn placeholder_auth(auth: &mut AuthConfig) {
    for (name, slot) in [
        ("bearer_token", &mut auth.bearer_token),
        ("basic_username", &mut auth.basic_username),
        ("basic_password", &mut auth.basic_password),
        ("api_key_value", &mut auth.api_key_value),
        ("oauth2_token", &mut auth.oauth2_token),
    ] {
        if !slot.trim().is_empty() {
            *slot = format!("{{{{{name}}}}}");
        }
    }
}

/// 接口请求定义：剥离 `spec.auth` 五个字段为凭据表。
pub fn strip_spec(spec: &crate::model::RequestSpec) -> (crate::model::RequestSpec, BTreeMap<String, String>) {
    let (auth, items) = strip_auth(&spec.auth);
    let mut out = spec.clone();
    out.auth = auth;
    (out, items)
}

/// 环境变量：把 `secret=true` 的值剥离为凭据表。
pub fn strip_env_vars(vars: &[crate::model::KeyValue]) -> (Vec<crate::model::KeyValue>, BTreeMap<String, String>) {
    let mut out = vars.to_vec();
    let mut items = BTreeMap::new();
    for kv in out.iter_mut() {
        if kv.secret && !kv.value.is_empty() {
            items.insert(kv.key.clone(), std::mem::take(&mut kv.value));
        }
    }
    (out, items)
}

/// 环境变量：把凭据回填进 `secret=true` 的行。
pub fn apply_env_vars(vars: &mut [crate::model::KeyValue], items: &BTreeMap<String, String>) {
    for kv in vars.iter_mut() {
        if kv.secret {
            if let Some(v) = items.get(&kv.key) {
                kv.value = v.clone();
            }
        }
    }
}

pub fn hydrate_api(conn: &Connection, api: &mut crate::model::ApiDoc) -> Result<(), String> {
    let ws_id = crate::store::project_ws_id(conn, api.project_id);
    let Some(uid) = crate::store::entity_uid(conn, crate::store::KIND_API, api.id) else { return Ok(()) };
    let items = read_items(conn, ws_id, &uid)?;
    apply_auth(&mut api.spec.auth, &items);
    Ok(())
}

pub fn hydrate_project(conn: &Connection, ws_id: i64, p: &mut Project) -> Result<(), String> {
    let Some(uid) = crate::store::entity_uid(conn, crate::store::KIND_PROJECT, p.id) else { return Ok(()) };
    let items = read_items(conn, ws_id, &uid)?;
    apply_shared(&mut p.shared, &items);
    Ok(())
}

pub fn hydrate_folder(conn: &Connection, f: &mut Folder) -> Result<(), String> {
    let ws_id = crate::store::project_ws_id(conn, f.project_id);
    let Some(uid) = crate::store::entity_uid(conn, crate::store::KIND_FOLDER, f.id) else { return Ok(()) };
    let items = read_items(conn, ws_id, &uid)?;
    apply_shared(&mut f.shared, &items);
    Ok(())
}

pub fn hydrate_environment(conn: &Connection, env: &mut Environment) -> Result<(), String> {
    let ws_id: i64 = conn
        .query_row("SELECT workspace_id FROM environments WHERE id = ?1", params![env.id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0);
    let Some(uid) = crate::store::entity_uid(conn, crate::store::KIND_ENV, env.id) else { return Ok(()) };
    let items = read_items(conn, ws_id, &uid)?;
    apply_env_vars(&mut env.vars, &items);
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ApiDoc, AuthConfig, Folder, KeyValue, Project, RequestSpec, SharedParams};
    use rusqlite::params;

    fn temp_conn_with_ws(id: i64) -> (tempfile::TempDir, Connection, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::init(&dir.path().join("t.db")).unwrap();
        let ws_path = dir.path().join("ws");
        crate::workspace::scaffold_workspace(&ws_path, "测试工作区").unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at)
             VALUES (?1, ?2, '测试工作区', ?3, '', '', '', '', ?4)",
            params![id, format!("ws-uid-{id}"), ws_path.display().to_string(), crate::db::now()],
        )
        .unwrap();
        clear_workspace(id).unwrap();
        (dir, conn, ws_path)
    }

    #[test]
    fn encrypted_overlay_roundtrip_rejects_tamper_and_cross_entity_copy() {
        let ws_id = 920_001;
        let (_dir, conn, _ws) = temp_conn_with_ws(ws_id);
        let sentinel = "tok-sentinel-920001";
        let mut items = BTreeMap::new();
        items.insert("bearer_token".to_string(), sentinel.to_string());
        write_items(&conn, ws_id, "entity-a", &items).unwrap();

        let raw = std::fs::read_to_string(secret_path(ws_id, "entity-a")).unwrap();
        assert!(!raw.contains(sentinel), "覆盖文件不得含明文: {raw}");
        assert!(raw.contains("enc:v1:"), "覆盖文件应为 enc:v1 密文");
        assert_eq!(read_items(&conn, ws_id, "entity-a").unwrap(), items);

        // 跨实体复制密文：AAD 绑定实体 uid，解密必须失败
        std::fs::copy(secret_path(ws_id, "entity-a"), secret_path(ws_id, "entity-b")).unwrap();
        let err = read_items(&conn, ws_id, "entity-b").unwrap_err();
        assert!(err.contains("凭据解密失败"), "跨实体调包应解密失败: {err}");
        remove_items(ws_id, "entity-b");

        // 篡改密文一个字符：AEAD 校验失败
        let mut v: Value = serde_json::from_str(&raw).unwrap();
        let blob = v["items"]["bearer_token"].as_str().unwrap().to_string();
        let mid = blob.len() / 2;
        let old = blob.as_bytes()[mid] as char;
        let repl = if old == 'A' { 'B' } else { 'A' };
        let mut tampered: Vec<u8> = blob.as_bytes().to_vec();
        tampered[mid] = repl as u8;
        v["items"]["bearer_token"] = Value::String(String::from_utf8(tampered).unwrap());
        std::fs::write(secret_path(ws_id, "entity-a"), serde_json::to_string(&v).unwrap()).unwrap();
        let err = read_items(&conn, ws_id, "entity-a").unwrap_err();
        assert!(err.contains("凭据解密失败"), "篡改密文应解密失败: {err}");

        remove_items(ws_id, "entity-a");
        clear_workspace(ws_id).unwrap();
    }

    #[test]
    fn legacy_plaintext_json_is_migrated_then_removed() {
        let ws_id = 920_002;
        let (_dir, conn, _ws) = temp_conn_with_ws(ws_id);
        let sentinel = "legacy-sentinel-920002";
        let legacy = legacy_path(ws_id, "legacy-uid");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, format!("{{\"bearer_token\":\"{sentinel}\"}}")).unwrap();

        // 迁移前：读取兼容明文遗留文件
        let before = read_items(&conn, ws_id, "legacy-uid").unwrap();
        assert_eq!(before.get("bearer_token").map(String::as_str), Some(sentinel));

        let migrated = migrate_legacy(&conn).unwrap();
        assert!(migrated >= 1, "应至少迁移一个遗留明文文件");
        assert!(!legacy.exists(), "迁移后明文 json 必须删除");
        let enc = secret_path(ws_id, "legacy-uid");
        assert!(enc.is_file());
        let raw = std::fs::read_to_string(&enc).unwrap();
        assert!(!raw.contains(sentinel), "迁移后的覆盖文件不得含明文");
        let after = read_items(&conn, ws_id, "legacy-uid").unwrap();
        assert_eq!(after.get("bearer_token").map(String::as_str), Some(sentinel));

        // 再次迁移为幂等空操作
        assert_eq!(migrate_legacy(&conn).unwrap(), 0);
        clear_workspace(ws_id).unwrap();
    }

    #[test]
    fn project_and_folder_shared_auth_are_stripped_from_files_and_index() {
        let ws_id = 920_004;
        let (_dir, conn, ws_path) = temp_conn_with_ws(ws_id);
        let p = crate::db::save_project(&conn, &Project { name: "P".into(), ..Default::default() }).unwrap();
        crate::store::place_project(&conn, p.id, ws_id, "P").unwrap();

        let mut shared = SharedParams::default();
        shared.headers = vec![KeyValue::new("X-Trace", "1")];
        shared.auth = AuthConfig { auth_type: "bearer".into(), bearer_token: "proj-sentinel-920004".into(), ..Default::default() };
        let saved = crate::db::set_project_shared(&conn, p.id, &shared).unwrap().unwrap();
        assert_eq!(saved.shared.auth.bearer_token, "proj-sentinel-920004", "返回给调用方应含明文");

        let raw_shared: String = conn
            .query_row("SELECT shared FROM projects WHERE id = ?1", params![p.id], |r| r.get(0))
            .unwrap();
        assert!(!raw_shared.contains("proj-sentinel"), "项目 shared 索引不得含明文: {raw_shared}");
        let proj_file = ws_path.join("projects/P/project.json");
        let proj_text = std::fs::read_to_string(&proj_file).unwrap();
        assert!(!proj_text.contains("proj-sentinel"), "project.json 不得含认证明文");
        assert!(proj_text.contains("X-Trace"), "非认证的统一参数请求头仍应保留在文件里");
        let reloaded = crate::db::get_project(&conn, p.id).unwrap().unwrap();
        assert_eq!(reloaded.shared.auth.bearer_token, "proj-sentinel-920004", "读取路径应水合回明文");
        assert_eq!(reloaded.shared.headers, vec![KeyValue::new("X-Trace", "1")]);

        let mut folder = Folder { project_id: p.id, name: "F".into(), ..Default::default() };
        folder.shared.auth = AuthConfig {
            auth_type: "basic".into(),
            basic_username: "user-sentinel".into(),
            basic_password: "pass-sentinel".into(),
            ..Default::default()
        };
        let saved_folder = crate::db::save_folder(&conn, &folder).unwrap();
        assert_eq!(saved_folder.shared.auth.basic_password, "pass-sentinel");
        let raw_fshared: String = conn
            .query_row("SELECT shared FROM folders WHERE id = ?1", params![saved_folder.id], |r| r.get(0))
            .unwrap();
        assert!(!raw_fshared.contains("pass-sentinel") && !raw_fshared.contains("user-sentinel"));
        let folder_file = ws_path.join("projects/P/apis/F/folder.json");
        let folder_text = std::fs::read_to_string(&folder_file).unwrap();
        assert!(!folder_text.contains("pass-sentinel") && !folder_text.contains("user-sentinel"));
        let got_folder = crate::db::get_folder(&conn, saved_folder.id).unwrap().unwrap();
        assert_eq!(got_folder.shared.auth.basic_username, "user-sentinel");
        assert_eq!(got_folder.shared.auth.basic_password, "pass-sentinel");

        // 清空认证字段后：覆盖与索引中都不再残留旧密文/旧值
        crate::db::set_project_shared(&conn, p.id, &SharedParams::default()).unwrap();
        let after = crate::db::get_project(&conn, p.id).unwrap().unwrap();
        assert!(after.shared.auth.bearer_token.is_empty());
        clear_workspace(ws_id).unwrap();
    }

    #[test]
    fn clear_workspace_removes_files_and_reset_keystore_refuses_when_ciphertext_exists() {
        let ws_id = 920_005;
        let (_dir, conn, _ws) = temp_conn_with_ws(ws_id);
        let mut items = BTreeMap::new();
        items.insert("bearer_token".to_string(), "x-920005".to_string());
        write_items(&conn, ws_id, "e1", &items).unwrap();
        write_items(&conn, ws_id, "e2", &items).unwrap();

        let err = reset_keystore().unwrap_err();
        assert!(err.contains("不能重建主密钥"), "存在密文时重置主密钥应被拒绝: {err}");

        let n = clear_workspace(ws_id).unwrap();
        assert_eq!(n, 2);
        assert!(read_items(&conn, ws_id, "e1").unwrap().is_empty());
        assert!(!secret_path(ws_id, "e1").exists());
    }

    #[test]
    fn reindex_migrates_legacy_plaintext_shared_auth_into_encrypted_overlay() {
        let ws_id = 920_007;
        let (_dir, conn, ws_path) = temp_conn_with_ws(ws_id);
        let p = crate::db::save_project(&conn, &Project { name: "Legacy".into(), ..Default::default() }).unwrap();
        crate::store::place_project(&conn, p.id, ws_id, "Legacy").unwrap();
        let proj_file = ws_path.join("projects/Legacy/project.json");
        // 模拟旧版本留下的明文统一参数认证
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&proj_file).unwrap()).unwrap();
        v["shared"] = serde_json::json!({
            "headers": [],
            "query": [],
            "cookies": [],
            "auth": { "auth_type": "bearer", "bearer_token": "legacy-shared-920007" }
        });
        std::fs::write(&proj_file, serde_json::to_string_pretty(&v).unwrap()).unwrap();

        crate::index::reindex_workspace(&conn, ws_id).unwrap();

        let text = std::fs::read_to_string(&proj_file).unwrap();
        assert!(!text.contains("legacy-shared-920007"), "重建索引后旧明文应被迁移并回写为剥离文件: {text}");
        let raw_db: String = conn.query_row("SELECT shared FROM projects WHERE id = ?1", params![p.id], |r| r.get(0)).unwrap();
        assert!(!raw_db.contains("legacy-shared-920007"));
        let hydrated = crate::db::get_project(&conn, p.id).unwrap().unwrap();
        assert_eq!(hydrated.shared.auth.bearer_token, "legacy-shared-920007", "迁移后读取应经加密覆盖水合");
        clear_workspace(ws_id).unwrap();
    }

    #[test]
    fn model_api_key_is_encrypted_in_global_overlay_and_tamper_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("settings.db");
        let conn = crate::db::init(&db_path).unwrap();
        let mut s = crate::db::get_settings(&conn).unwrap();
        s.agent.api_key = "sk-sentinel-950001".into();
        crate::db::save_settings(&conn, &s).unwrap();

        let raw: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'settings'", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("sk-sentinel-950001"), "meta.settings 不得含模型 API Key 明文: {raw}");
        let scope: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'vault_scope_uid'", [], |r| r.get(0))
            .unwrap();
        let path = crate::runtime::data_info()
            .root
            .join("local-secrets")
            .join("_global")
            .join(format!("{scope}.secret"));
        let enc_text = std::fs::read_to_string(&path).unwrap();
        assert!(!enc_text.contains("sk-sentinel-950001"), "全局覆盖不得含明文");
        assert!(enc_text.contains("enc:v1:"), "全局覆盖应为 enc:v1 密文");
        assert_eq!(crate::db::get_settings(&conn).unwrap().agent.api_key, "sk-sentinel-950001");
        let bytes = std::fs::read(&db_path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("sk-sentinel-950001"), "数据库文件不得含明文 key");

        // 篡改全局密文：读取不崩溃、不回退明文，返回空 Key 并带明确告警；其它设置仍可保存
        let tampered = enc_text.replace("enc:v1:", "enc:v1:AAAA");
        std::fs::write(&path, &tampered).unwrap();
        let got = crate::db::get_settings(&conn).unwrap();
        assert!(got.agent.api_key.is_empty(), "解密失败必须先清空 Key 而不是回落明文");
        assert!(got.settings_warning.contains("无法解密"), "应返回可读告警: {}", got.settings_warning);
        let mut other = got.clone();
        other.timeout_ms = 12345;
        crate::db::save_settings(&conn, &other).unwrap();
        assert_eq!(crate::db::get_settings(&conn).unwrap().timeout_ms, 12345);
        assert!(std::fs::read_to_string(&path).unwrap().contains("enc:v1:AAAA"), "告警状态下保存其它设置不得覆盖或删除原有密文");

        // 清除全局密文后可重新录入并恢复
        clear_global_settings().unwrap();
        let mut fresh = crate::db::get_settings(&conn).unwrap();
        assert!(fresh.settings_warning.is_empty());
        fresh.agent.api_key = "sk-new-950001".into();
        crate::db::save_settings(&conn, &fresh).unwrap();
        assert_eq!(crate::db::get_settings(&conn).unwrap().agent.api_key, "sk-new-950001");
        clear_global_settings().unwrap();
    }

    #[test]
    fn legacy_settings_api_key_is_migrated_into_encrypted_overlay_on_schema_rebuild() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("legacy.db");
        {
            let old = Connection::open(&db_path).unwrap();
            old.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);").unwrap();
            let mut v = serde_json::to_value(crate::model::AppSettings::default()).unwrap();
            v["agent"]["api_key"] = Value::String("sk-legacy-950002".into());
            old.execute(
                "INSERT INTO meta (key, value) VALUES ('settings', ?1)",
                params![serde_json::to_string(&v).unwrap()],
            )
            .unwrap();
            old.pragma_update(None, "user_version", 7).unwrap();
        }
        let conn = crate::db::init(&db_path).unwrap();
        let got = crate::db::get_settings(&conn).unwrap();
        assert_eq!(got.agent.api_key, "sk-legacy-950002", "旧库明文 key 应在重建时迁入加密覆盖");
        let raw: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'settings'", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("sk-legacy-950002"), "重建后 settings 不得残留明文 key");
        let bytes = std::fs::read(&db_path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("sk-legacy-950002"), "重建后的库文件不得残留旧明文");
        let scope: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'vault_scope_uid'", [], |r| r.get(0))
            .unwrap();
        let path = crate::runtime::data_info()
            .root
            .join("local-secrets")
            .join("_global")
            .join(format!("{scope}.secret"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("enc:v1:") && !text.contains("sk-legacy-950002"));
        clear_global_settings().unwrap();
    }

    #[test]
    fn env_secret_vars_and_api_auth_roundtrip_through_sqlite() {
        // 通过 db 层完整走一遍：写入后库列/文件为剥离值，读取自动水合
        let ws_id = 920_006;
        let (_dir, conn, ws_path) = temp_conn_with_ws(ws_id);
        let p = crate::db::save_project(&conn, &Project { name: "EP".into(), ..Default::default() }).unwrap();
        crate::store::place_project(&conn, p.id, ws_id, "EP").unwrap();
        let api = crate::db::save_api(
            &conn,
            &ApiDoc {
                project_id: p.id,
                name: "A".into(),
                spec: RequestSpec {
                    method: "GET".into(),
                    url: "https://example.test".into(),
                    auth: AuthConfig { auth_type: "bearer".into(), bearer_token: "api-sentinel-920006".into(), ..Default::default() },
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(api.spec.auth.bearer_token, "api-sentinel-920006");
        let spec_db: String = conn.query_row("SELECT spec FROM apis WHERE id = ?1", params![api.id], |r| r.get(0)).unwrap();
        assert!(!spec_db.contains("api-sentinel"));
        let api_file = ws_path.join("projects/EP/apis/A.json");
        assert!(!std::fs::read_to_string(&api_file).unwrap().contains("api-sentinel"));
        let got = crate::db::get_api(&conn, api.id).unwrap().unwrap();
        assert_eq!(got.spec.auth.bearer_token, "api-sentinel-920006");
        clear_workspace(ws_id).unwrap();
    }
}
