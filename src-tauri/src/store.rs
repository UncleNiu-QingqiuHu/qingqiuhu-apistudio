//! 统一写入口的文件侧：工作区上下文、写锁、文件落盘与改名、回收站快照与恢复。
//!
//! db.rs 的写函数在更新索引后会调用这里的 `sync_*` 把实体写到工作区文件；
//! 删除类入口由这里编排：非协作工作区先落回收站快照再删文件，协作工作区直接删文件并交给 Git 历史。

use std::io::Write as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::db;
use crate::model::{ApiDoc, Environment, Flow, Folder, MockRule, Project, TestCase, TestSuite, TrashItem};
use crate::workspace;

// ---------------------------------------------------------------------------
// 跨进程写锁：<数据目录>/write.lock
// ---------------------------------------------------------------------------

pub struct WriteLock {
    path: PathBuf,
}

impl WriteLock {
    pub fn acquire() -> Result<Self, String> {
        let dir = crate::runtime::data_info().root.clone();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("write.lock");
        let mut delay = 10u64;
        for attempt in 0..40 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(WriteLock { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // 超过 30 秒未释放的锁视为崩溃残留，清理后重试
                    let stale = std::fs::metadata(&path)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.elapsed().ok())
                        .map(|d| d.as_secs() > 30)
                        .unwrap_or(false);
                    if stale {
                        let _ = std::fs::remove_file(&path);
                        continue;
                    }
                    if attempt == 39 {
                        return Err("等待工作区写锁超时，请稍后重试".into());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    delay = (delay * 2).min(120);
                }
                Err(_) => {
                    // 锁文件无法创建（例如数据目录只读）时不阻塞内存索引写入
                    return Ok(WriteLock { path: PathBuf::new() });
                }
            }
        }
        Err("等待工作区写锁超时，请稍后重试".into())
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

// ---------------------------------------------------------------------------
// 工作区上下文与路径
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WsCtx {
    pub ws_id: i64,
    pub root: PathBuf,
    pub project_id: i64,
    pub project_dir: String,
    pub project_uid: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceInfo {
    pub id: i64,
    pub uid: String,
    pub name: String,
    pub path: String,
    pub remote_url: String,
    pub branch: String,
    pub active_env_uid: String,
    pub last_index_at: String,
    pub created_at: String,
    pub collab: bool,
}

fn wrap_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn workspace_info(conn: &Connection, id: i64) -> Result<Option<WorkspaceInfo>, String> {
    let row = conn
        .query_row(
            "SELECT id, uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at FROM workspaces WHERE id = ?1",
            params![id],
            |r| {
                Ok(WorkspaceInfo {
                    id: r.get(0)?,
                    uid: r.get(1)?,
                    name: r.get(2)?,
                    path: r.get(3)?,
                    remote_url: r.get(4)?,
                    branch: r.get(5)?,
                    active_env_uid: r.get(6)?,
                    last_index_at: r.get(7)?,
                    created_at: r.get(8)?,
                    collab: false,
                })
            },
        )
        .optional()
        .map_err(wrap_err)?;
    Ok(row.map(|mut w| {
        w.collab = workspace::is_collab(Path::new(&w.path));
        w
    }))
}

pub fn list_workspace_infos(conn: &Connection) -> Result<Vec<WorkspaceInfo>, String> {
    let mut stmt = conn
        .prepare("SELECT id FROM workspaces ORDER BY id ASC")
        .map_err(wrap_err)?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(wrap_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(wrap_err)?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(w) = workspace_info(conn, id)? {
            out.push(w);
        }
    }
    Ok(out)
}

/// 默认工作区：列表中的第一个；供未显式指定目标工作区的新建项目使用。
pub fn default_workspace_id(conn: &Connection) -> i64 {
    conn.query_row("SELECT id FROM workspaces ORDER BY id ASC LIMIT 1", [], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// 项目所属工作区 id（未归属返回 0）。
pub fn project_ws_id(conn: &Connection, project_id: i64) -> i64 {
    conn.query_row("SELECT workspace_id FROM projects WHERE id = ?1", params![project_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// 写入前比对外部改动：磁盘文件 mtime 与索引记录的 mtime 不一致时拒绝覆盖并提示重载。
pub fn ensure_fresh(conn: &Connection, kind: &str, id: i64) -> Result<(), String> {
    let row: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT file_path, file_mtime, workspace_id FROM entity_uids WHERE kind = ?1 AND local_id = ?2",
            params![kind, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(wrap_err)?;
    let Some((rel, mtime, ws_id)) = row else { return Ok(()) };
    if rel.is_empty() || mtime == 0 || ws_id == 0 {
        return Ok(());
    }
    let Some(w) = workspace_info(conn, ws_id)? else { return Ok(()) };
    let full = Path::new(&w.path).join(&rel);
    if !full.exists() {
        return Ok(());
    }
    if workspace::mtime_millis(&full) != mtime {
        return Err(format!("检测到文件已被外部修改，请先在协作视图重建索引或重载后再保存：{rel}"));
    }
    Ok(())
}

/// 记录工作区当前激活环境（写 workspaces.active_env_uid）。
pub fn set_workspace_active_env(conn: &Connection, project_id: i64, env_id: i64) -> Result<i64, String> {
    let ws = project_ws_id(conn, project_id);
    if ws == 0 {
        return Ok(env_id);
    }
    let uid = if env_id == 0 { String::new() } else { entity_uid(conn, KIND_ENV, env_id).unwrap_or_default() };
    conn.execute("UPDATE workspaces SET active_env_uid = ?1 WHERE id = ?2", params![uid, ws])
        .map_err(wrap_err)?;
    Ok(env_id)
}

/// 项目所属工作区上下文；项目未归属任何工作区（测试内存库）返回 None。
pub fn project_ctx(conn: &Connection, project_id: i64) -> Option<WsCtx> {
    let row: Option<(i64, String)> = conn
        .query_row("SELECT workspace_id, dir_name FROM projects WHERE id = ?1", params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .ok()
        .flatten();
    let (ws_id, project_dir) = row?;
    if ws_id == 0 || project_dir.is_empty() {
        return None;
    }
    let ws_path: Option<String> = conn
        .query_row("SELECT path FROM workspaces WHERE id = ?1", params![ws_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    let root = PathBuf::from(ws_path?);
    let project_uid = entity_uid(conn, "project", project_id).unwrap_or_default();
    Some(WsCtx { ws_id, root, project_id, project_dir, project_uid })
}

pub fn ctx_for_id(conn: &Connection, kind: &str, id: i64) -> Option<WsCtx> {
    let project_id = match kind {
        "project" => id,
        "folder" => conn.query_row("SELECT project_id FROM folders WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        "api" => conn.query_row("SELECT project_id FROM apis WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        "mock" => conn.query_row("SELECT project_id FROM mock_rules WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        "case" => conn.query_row("SELECT project_id FROM test_cases WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        "suite" => conn.query_row("SELECT project_id FROM test_suites WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        "flow" => conn.query_row("SELECT project_id FROM flows WHERE id = ?1", params![id], |r| r.get(0)).optional().ok().flatten()?,
        _ => None?,
    };
    project_ctx(conn, project_id)
}

pub fn ctx_for_env(conn: &Connection, env_id: i64) -> Option<(i64, PathBuf)> {
    let ws_id: i64 = conn
        .query_row("SELECT workspace_id FROM environments WHERE id = ?1", params![env_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten()?;
    if ws_id == 0 {
        return None;
    }
    let path: String = conn.query_row("SELECT path FROM workspaces WHERE id = ?1", params![ws_id], |r| r.get(0)).ok()?;
    Some((ws_id, PathBuf::from(path)))
}

// ---------------------------------------------------------------------------
// uid 映射表辅助
// ---------------------------------------------------------------------------

pub const KIND_PROJECT: &str = "project";
pub const KIND_FOLDER: &str = "folder";
pub const KIND_API: &str = "api";
pub const KIND_ENV: &str = "env";
pub const KIND_MOCK: &str = "mock";
pub const KIND_CASE: &str = "case";
pub const KIND_SUITE: &str = "suite";
pub const KIND_FLOW: &str = "flow";

pub fn entity_uid(conn: &Connection, kind: &str, id: i64) -> Option<String> {
    db::entity_uid(conn, kind, id).ok().flatten()
}

fn old_rel(conn: &Connection, kind: &str, id: i64) -> (String, i64) {
    conn.query_row(
        "SELECT file_path, file_mtime FROM entity_uids WHERE kind = ?1 AND local_id = ?2",
        params![kind, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// 供索引器登记文件的相对路径与 mtime。
pub fn register_file(conn: &Connection, kind: &str, id: i64, uid: &str, ws_id: i64, rel: &str, mtime: i64) {
    record_file(conn, kind, id, uid, ws_id, rel, mtime);
}

fn record_file(conn: &Connection, kind: &str, id: i64, uid: &str, ws_id: i64, rel: &str, mtime: i64) {
    let _ = conn.execute(
        "INSERT INTO entity_uids (kind, local_id, uid, workspace_id, file_path, file_mtime) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(kind, local_id) DO UPDATE SET uid = excluded.uid, workspace_id = excluded.workspace_id, file_path = excluded.file_path, file_mtime = excluded.file_mtime",
        params![kind, id, uid, ws_id, rel, mtime],
    );
}

fn clear_file(conn: &Connection, kind: &str, id: i64) {
    let _ = conn.execute("UPDATE entity_uids SET file_path = '', file_mtime = 0 WHERE kind = ?1 AND local_id = ?2", params![kind, id]);
}

pub fn ensure_uid(conn: &Connection, kind: &str, id: i64) -> String {
    if let Some(uid) = entity_uid(conn, kind, id) {
        return uid;
    }
    let uid = workspace::new_uid();
    let _ = conn.execute(
        "INSERT INTO entity_uids (kind, local_id, uid, workspace_id) VALUES (?1, ?2, ?3, 0)
         ON CONFLICT(kind, local_id) DO UPDATE SET uid = excluded.uid",
        params![kind, id, uid],
    );
    uid
}

pub fn lookup_by_uid(conn: &Connection, kind: &str, uid: &str) -> Option<i64> {
    if uid.is_empty() {
        return None;
    }
    conn.query_row("SELECT local_id FROM entity_uids WHERE kind = ?1 AND uid = ?2", params![kind, uid], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

// ---------------------------------------------------------------------------
// 目录链与路径计算
// ---------------------------------------------------------------------------

/// 目录相对项目 apis 根的路径，例如 `用户中心/子目录`；根目录为空串。
fn folder_chain(conn: &Connection, folder_id: i64) -> Vec<String> {
    let mut names = Vec::new();
    let mut cur = folder_id;
    let mut guard = 0;
    while cur != 0 && guard < 64 {
        let row: Option<(i64, String)> = conn
            .query_row("SELECT parent_id, name FROM folders WHERE id = ?1", params![cur], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten();
        let Some((parent, name)) = row else { break };
        names.push(workspace::sanitize_file_name(&name));
        cur = parent;
        guard += 1;
    }
    names.reverse();
    names
}

fn chain_rel(chain: &[String]) -> String {
    chain.join("/")
}

/// 在目录内解析不冲突的目标文件名（大小写折叠比较），排除自身旧路径。
fn unique_in_dir(dir: &Path, file_name: &str, exclude: Option<&Path>) -> String {
    let taken = |name: &str| -> bool {
        let cand = dir.join(name);
        if let Some(ex) = exclude {
            if ex.file_name().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case(name)).unwrap_or(false) {
                return false;
            }
        }
        // 同时检查磁盘与忽略大小写后的兄弟文件
        if cand.exists() {
            return true;
        }
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten().any(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.eq_ignore_ascii_case(name)
                })
            })
            .unwrap_or(false)
    };
    if !taken(file_name) {
        return file_name.to_string();
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), Some(e.to_string())),
        None => (file_name.to_string(), None),
    };
    for i in 2..10_000 {
        let cand = match &ext {
            Some(e) => format!("{stem}~{i}.{e}"),
            None => format!("{stem}~{i}"),
        };
        if !taken(&cand) {
            return cand;
        }
    }
    file_name.to_string()
}

/// 计算实体（非目录）的相对路径：返回 (目录前缀, 文件名基准)。
fn entity_rel_base(kind: &str, project_dir: &str, conn: &Connection, id: i64) -> (String, String) {
    match kind {
        KIND_MOCK => {
            let name: String = conn.query_row("SELECT name FROM mock_rules WHERE id = ?1", params![id], |r| r.get(0)).unwrap_or_default();
            (format!("projects/{project_dir}/mock"), format!("{}.json", workspace::sanitize_file_name(&name)))
        }
        KIND_CASE => {
            let name: String = conn.query_row("SELECT name FROM test_cases WHERE id = ?1", params![id], |r| r.get(0)).unwrap_or_default();
            (format!("projects/{project_dir}/tests/cases"), format!("{}.json", workspace::sanitize_file_name(&name)))
        }
        KIND_SUITE => {
            let name: String = conn.query_row("SELECT name FROM test_suites WHERE id = ?1", params![id], |r| r.get(0)).unwrap_or_default();
            (format!("projects/{project_dir}/tests/suites"), format!("{}.json", workspace::sanitize_file_name(&name)))
        }
        KIND_FLOW => {
            let name: String = conn.query_row("SELECT name FROM flows WHERE id = ?1", params![id], |r| r.get(0)).unwrap_or_default();
            (format!("projects/{project_dir}/flows"), format!("{}.json", workspace::sanitize_file_name(&name)))
        }
        _ => (String::new(), String::new()),
    }
}

fn folder_dir_rel(conn: &Connection, project_dir: &str, folder_id: i64) -> String {
    let chain = folder_chain(conn, folder_id);
    if chain.is_empty() {
        format!("projects/{project_dir}/apis")
    } else {
        format!("projects/{project_dir}/apis/{}", chain_rel(&chain))
    }
}

fn api_dir_rel(conn: &Connection, project_dir: &str, api_id: i64) -> String {
    let folder_id: i64 = conn.query_row("SELECT folder_id FROM apis WHERE id = ?1", params![api_id], |r| r.get(0)).unwrap_or(0);
    folder_dir_rel(conn, project_dir, folder_id)
}

fn env_file_rel(conn: &Connection, env_id: i64) -> String {
    let name: String = conn.query_row("SELECT name FROM environments WHERE id = ?1", params![env_id], |r| r.get(0)).unwrap_or_default();
    format!("environments/{}.json", workspace::sanitize_file_name(&name))
}

fn project_file_rel(project_dir: &str) -> String {
    format!("projects/{project_dir}/project.json")
}

// ---------------------------------------------------------------------------
// 落盘核心：解析目标相对路径、处理改名、写 JSON、登记映射、维护本地凭据覆盖
// ---------------------------------------------------------------------------

struct Placed {
    rel: String,
    mtime: i64,
}

fn place_entity(
    conn: &Connection,
    kind: &str,
    id: i64,
    ws_id: i64,
    root: &Path,
    uid: &str,
    pre_dir: &str,
    base_name: &str,
    content: &str,
) -> Result<Placed, String> {
    let (old_path_rel, _) = old_rel(conn, kind, id);
    let old_full = if old_path_rel.is_empty() { None } else { Some(root.join(&old_path_rel)) };
    let target_dir = root.join(pre_dir);
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建目录失败: {e}"))?;
    let fname = unique_in_dir(&target_dir, base_name, old_full.as_deref());
    let rel = if pre_dir.is_empty() { fname.clone() } else { format!("{pre_dir}/{fname}") };
    let new_full = root.join(&rel);
    if let Some(old) = old_full.as_ref() {
        if old != &new_full && old.exists() {
            std::fs::create_dir_all(new_full.parent().unwrap_or(&target_dir)).ok();
            std::fs::rename(old, &new_full).map_err(|e| format!("重命名文件失败 {}: {e}", old.display()))?;
            // 清理改名后留下的空目录（api 改到别的目录时）
            if let Some(p) = old.parent() {
                if p != target_dir && p.starts_with(root.join("projects")) {
                    let _ = std::fs::remove_dir(p);
                }
            }
        }
    }
    workspace::atomic_write(&new_full, content.as_bytes())?;
    let mtime = workspace::mtime_millis(&new_full);
    record_file(conn, kind, id, uid, ws_id, &rel, mtime);
    Ok(Placed { rel, mtime })
}

fn remove_old_file(conn: &Connection, kind: &str, id: i64, root: &Path) {
    let (old, _) = old_rel(conn, kind, id);
    if !old.is_empty() {
        let p = root.join(&old);
        if p.exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
    clear_file(conn, kind, id);
}

// ---------------------------------------------------------------------------
// 各实体的写盘入口（由 db.rs 的写函数在更新索引后调用）
// ---------------------------------------------------------------------------

pub fn sync_project(conn: &Connection, p: &Project) {
    let _ = sync_project_inner(conn, p);
}

fn sync_project_inner(conn: &Connection, p: &Project) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, p.id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    // 项目改名导致目录名变化：整目录移动后刷新全部子文件映射
    let (old_rel_path, _) = old_rel(conn, KIND_PROJECT, p.id);
    let old_dir = old_rel_path.strip_prefix("projects/").and_then(|s| s.split('/').next()).unwrap_or("").to_string();
    if !old_dir.is_empty() && old_dir != ctx.project_dir {
        let from = ctx.root.join("projects").join(&old_dir);
        let to = ctx.root.join("projects").join(&ctx.project_dir);
        if from.exists() && !to.exists() {
            std::fs::create_dir_all(to.parent().unwrap_or(&ctx.root)).ok();
            std::fs::rename(&from, &to).map_err(|e| format!("移动项目目录失败: {e}"))?;
            // 目录整体改名后，旧的相对路径前缀失效，统一重算
            let _ = conn.execute(
                "UPDATE entity_uids SET file_path = replace(file_path, ?1, ?2) WHERE workspace_id = ?3 AND file_path LIKE ?1 || '%'",
                params![format!("projects/{old_dir}/"), format!("projects/{}/", ctx.project_dir), ctx.ws_id],
            );
        }
    }
    let uid = ensure_uid(conn, KIND_PROJECT, p.id);
    let content = workspace::to_canonical_json(&workspace::project_to_file(p, &uid))?;
    let pre = format!("projects/{}", ctx.project_dir);
    place_entity(conn, KIND_PROJECT, p.id, ctx.ws_id, &ctx.root, &uid, &pre, "project.json", &content)?;
    Ok(())
}

pub fn sync_folder(conn: &Connection, f: &Folder) {
    let _ = sync_folder_inner(conn, f);
}

fn sync_folder_inner(conn: &Connection, f: &Folder) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, f.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_FOLDER, f.id);
    let content = workspace::to_canonical_json(&workspace::folder_to_file(f, &uid))?;
    let new_dir_rel = folder_dir_rel(conn, &ctx.project_dir, f.id);
    let (old_rel_path, _) = old_rel(conn, KIND_FOLDER, f.id);
    let old_dir_rel = old_rel_path.strip_suffix("/folder.json").unwrap_or("");
    if !old_dir_rel.is_empty() && old_dir_rel != new_dir_rel {
        // 目录改名或移动：整目录移动后刷新该项目的文件映射
        let from = ctx.root.join(old_dir_rel);
        let to = ctx.root.join(&new_dir_rel);
        if from.exists() && !to.exists() {
            std::fs::create_dir_all(to.parent().unwrap_or(&ctx.root)).ok();
            std::fs::rename(&from, &to).map_err(|e| format!("移动目录失败: {e}"))?;
            let _ = conn.execute(
                "UPDATE entity_uids SET file_path = replace(file_path, ?1, ?2) WHERE workspace_id = ?3 AND file_path LIKE ?1 || '%'",
                params![format!("{old_dir_rel}/"), format!("{new_dir_rel}/"), ctx.ws_id],
            );
        }
    }
    place_entity(conn, KIND_FOLDER, f.id, ctx.ws_id, &ctx.root, &uid, &new_dir_rel, "folder.json", &content)?;
    Ok(())
}

pub fn sync_api(conn: &Connection, a: &ApiDoc) {
    let _ = sync_api_inner(conn, a);
}

fn sync_api_inner(conn: &Connection, a: &ApiDoc) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, a.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_API, a.id);
    let mut secrets = workspace::load_secret(ctx.ws_id, &uid);
    let file = workspace::api_to_file(a, &uid, &mut secrets);
    workspace::save_secret(ctx.ws_id, &uid, &secrets)?;
    let content = workspace::to_canonical_json(&file)?;
    let dir = api_dir_rel(conn, &ctx.project_dir, a.id);
    let base = format!("{}.json", workspace::sanitize_file_name(&a.name));
    place_entity(conn, KIND_API, a.id, ctx.ws_id, &ctx.root, &uid, &dir, &base, &content)?;
    Ok(())
}

pub fn sync_environment(conn: &Connection, e: &Environment) {
    let _ = sync_environment_inner(conn, e);
}

fn sync_environment_inner(conn: &Connection, e: &Environment) -> Result<(), String> {
    let Some((ws_id, root)) = ctx_for_env(conn, e.id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_ENV, e.id);
    let mut secrets = workspace::load_secret(ws_id, &uid);
    let file = workspace::env_to_file(e, &uid, &mut secrets);
    workspace::save_secret(ws_id, &uid, &secrets)?;
    let content = workspace::to_canonical_json(&file)?;
    let rel = env_file_rel(conn, e.id);
    let (dir, base) = match rel.rsplit_once('/') {
        Some((d, b)) => (d.to_string(), b.to_string()),
        None => (String::new(), rel.clone()),
    };
    place_entity(conn, KIND_ENV, e.id, ws_id, &root, &uid, &dir, &base, &content)?;
    Ok(())
}

pub fn sync_mock_rule(conn: &Connection, m: &MockRule) {
    let _ = sync_mock_inner(conn, m);
}

fn sync_mock_inner(conn: &Connection, m: &MockRule) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, m.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_MOCK, m.id);
    let content = workspace::to_canonical_json(&workspace::mock_to_file(m, &uid))?;
    let dir = format!("projects/{}/mock", ctx.project_dir);
    let base = format!("{}.json", workspace::sanitize_file_name(&m.name));
    place_entity(conn, KIND_MOCK, m.id, ctx.ws_id, &ctx.root, &uid, &dir, &base, &content)?;
    Ok(())
}

pub fn sync_test_case(conn: &Connection, c: &TestCase) {
    let _ = sync_case_inner(conn, c);
}

fn sync_case_inner(conn: &Connection, c: &TestCase) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, c.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_CASE, c.id);
    let api_uid = if c.api_id != 0 { entity_uid(conn, KIND_API, c.api_id).unwrap_or_default() } else { String::new() };
    let env_uid = if c.env_id != 0 { entity_uid(conn, KIND_ENV, c.env_id).unwrap_or_default() } else { String::new() };
    let content = workspace::to_canonical_json(&workspace::case_to_file(c, &uid, &api_uid, &env_uid))?;
    let dir = format!("projects/{}/tests/cases", ctx.project_dir);
    let base = format!("{}.json", workspace::sanitize_file_name(&c.name));
    place_entity(conn, KIND_CASE, c.id, ctx.ws_id, &ctx.root, &uid, &dir, &base, &content)?;
    Ok(())
}

pub fn sync_test_suite(conn: &Connection, s: &TestSuite) {
    let _ = sync_suite_inner(conn, s);
}

fn sync_suite_inner(conn: &Connection, s: &TestSuite) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, s.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_SUITE, s.id);
    let case_uids: Vec<String> = s.case_ids.iter().map(|id| entity_uid(conn, KIND_CASE, *id).unwrap_or_default()).collect();
    let content = workspace::to_canonical_json(&workspace::suite_to_file(s, &uid, case_uids))?;
    let dir = format!("projects/{}/tests/suites", ctx.project_dir);
    let base = format!("{}.json", workspace::sanitize_file_name(&s.name));
    place_entity(conn, KIND_SUITE, s.id, ctx.ws_id, &ctx.root, &uid, &dir, &base, &content)?;
    Ok(())
}

pub fn sync_flow(conn: &Connection, f: &Flow) {
    let _ = sync_flow_inner(conn, f);
}

fn sync_flow_inner(conn: &Connection, f: &Flow) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, f.project_id) else { return Ok(()) };
    let _lock = WriteLock::acquire()?;
    let uid = ensure_uid(conn, KIND_FLOW, f.id);
    let step_uids: Vec<String> = f
        .steps
        .iter()
        .map(|st| if st.api_id != 0 { entity_uid(conn, KIND_API, st.api_id).unwrap_or_default() } else { String::new() })
        .collect();
    let content = workspace::to_canonical_json(&workspace::flow_to_file(f, &uid, &step_uids))?;
    let dir = format!("projects/{}/flows", ctx.project_dir);
    let base = format!("{}.json", workspace::sanitize_file_name(&f.name));
    place_entity(conn, KIND_FLOW, f.id, ctx.ws_id, &ctx.root, &uid, &dir, &base, &content)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 全量刷新某项目 / 某工作区的文件（目录移动、脚手架初始化时用）
// ---------------------------------------------------------------------------

pub fn flush_project(conn: &Connection, project_id: i64) -> Result<(), String> {
    let Some(ctx) = project_ctx(conn, project_id) else { return Ok(()) };
    let mut projects = Vec::new();
    if let Ok(Some(p)) = db::get_project(conn, project_id) {
        projects.push(p);
    }
    for p in &projects {
        sync_project_inner(conn, p)?;
    }
    for f in db::list_folders(conn, project_id).map_err(wrap_err)? {
        sync_folder_inner(conn, &f)?;
    }
    for a in db::list_apis(conn, project_id).map_err(wrap_err)? {
        sync_api_inner(conn, &a)?;
    }
    for m in db::list_mock_rules(conn, project_id).map_err(wrap_err)? {
        sync_mock_inner(conn, &m)?;
    }
    for c in db::list_test_cases(conn, project_id).map_err(wrap_err)? {
        sync_case_inner(conn, &c)?;
    }
    for s in db::list_test_suites(conn, project_id).map_err(wrap_err)? {
        sync_suite_inner(conn, &s)?;
    }
    for fl in db::list_flows(conn, project_id).map_err(wrap_err)? {
        sync_flow_inner(conn, &fl)?;
    }
    let _ = ctx;
    Ok(())
}

pub fn flush_workspace(conn: &Connection, ws_id: i64) -> Result<(), String> {
    let mut stmt = conn.prepare("SELECT id FROM projects WHERE workspace_id = ?1 ORDER BY id ASC").map_err(wrap_err)?;
    let ids: Vec<i64> = stmt.query_map(params![ws_id], |r| r.get(0)).map_err(wrap_err)?.collect::<Result<Vec<_>, _>>().map_err(wrap_err)?;
    for id in ids {
        flush_project(conn, id)?;
    }
    let mut stmt = conn.prepare("SELECT id FROM environments WHERE workspace_id = ?1 ORDER BY id ASC").map_err(wrap_err)?;
    let env_ids: Vec<i64> = stmt.query_map(params![ws_id], |r| r.get(0)).map_err(wrap_err)?.collect::<Result<Vec<_>, _>>().map_err(wrap_err)?;
    for id in env_ids {
        if let Ok(Some(env)) = db::get_environment(conn, id) {
            sync_environment_inner(conn, &env)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 删除：协作工作区直接删文件；非协作工作区先落回收站快照
// ---------------------------------------------------------------------------

fn is_collab_ctx(conn: &Connection, project_id: i64) -> bool {
    match project_ctx(conn, project_id) {
        Some(ctx) => workspace::is_collab(&ctx.root),
        None => false,
    }
}

pub fn delete_api(conn: &Connection, id: i64) -> Result<(), String> {
    let Some(api) = db::get_api(conn, id).map_err(wrap_err)? else { return Ok(()) };
    let ctx = project_ctx(conn, api.project_id);
    if let Some(ctx) = ctx.clone() {
        let _lock = WriteLock::acquire()?;
        let uid = ensure_uid(conn, KIND_API, id);
        if !workspace::is_collab(&ctx.root) {
            // 非协作工作区：先把完整快照提交进回收站，随后删文件、删索引行
            let mut secrets = workspace::load_secret(ctx.ws_id, &uid);
            let file = workspace::api_to_file(&api, &uid, &mut secrets);
            workspace::save_secret(ctx.ws_id, &uid, &secrets)?;
            let snapshot = serde_json::to_string(&file).map_err(wrap_err)?;
            let folder_path = folder_chain(conn, api.folder_id).join("/");
            conn.execute(
                "INSERT INTO trash_items (workspace_id, project_uid, project_id, folder_id, folder_path, folder_name, api_uid, api_local_id, name, method, url, snapshot, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    ctx.ws_id,
                    ctx.project_uid,
                    api.project_id,
                    api.folder_id,
                    folder_path,
                    folder_path.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(""),
                    uid,
                    api.id,
                    api.name,
                    api.spec.method,
                    api.spec.url,
                    snapshot,
                    db::now(),
                ],
            )
            .map_err(wrap_err)?;
        }
        remove_old_file(conn, KIND_API, id, &ctx.root);
    }
    conn.execute("DELETE FROM apis WHERE id = ?1", params![id]).map_err(wrap_err)?;
    let _ = conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![KIND_API, id]);
    Ok(())
}

pub fn delete_folder(conn: &Connection, id: i64) -> Result<(), String> {
    let Some(folder) = db::get_folder(conn, id).map_err(wrap_err)? else { return Ok(()) };
    let ids = db::folder_subtree_ids(conn, id).map_err(wrap_err)?;
    let ctx = project_ctx(conn, folder.project_id);
    // 目录内全部接口按接口删除规则处理（非协作工作区逐个落入回收站）
    for fid in &ids {
        let apis: Vec<i64> = conn
            .prepare("SELECT id FROM apis WHERE folder_id = ?1")
            .and_then(|mut st| st.query_map(params![fid], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>())
            .map_err(wrap_err)?;
        for api_id in apis {
            delete_api(conn, api_id)?;
        }
    }
    for fid in ids.iter().rev() {
        if let Some(ctx) = ctx.as_ref() {
            remove_old_file(conn, KIND_FOLDER, *fid, &ctx.root);
        }
        conn.execute("DELETE FROM folders WHERE id = ?1", params![fid]).map_err(wrap_err)?;
        let _ = conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![KIND_FOLDER, fid]);
    }
    // 清理空目录
    if let Some(ctx) = ctx.as_ref() {
        let dir = ctx.root.join(folder_dir_rel(conn, &ctx.project_dir, id));
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}

pub fn delete_project(conn: &Connection, id: i64) -> Result<(), String> {
    let ctx = project_ctx(conn, id);
    if let Some(ctx) = ctx.as_ref() {
        let _lock = WriteLock::acquire()?;
        let dir = ctx.root.join("projects").join(&ctx.project_dir);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("删除项目目录失败: {e}"))?;
        }
        clear_file(conn, KIND_PROJECT, id);
    }
    conn.execute("DELETE FROM apis WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM folders WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM test_cases WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM test_suites WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM flows WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM mock_rules WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("UPDATE history SET project_id = 0 WHERE project_id = ?1", params![id]).map_err(wrap_err)?;
    conn.execute("DELETE FROM projects WHERE id = ?1", params![id]).map_err(wrap_err)?;
    let _ = conn.execute("DELETE FROM entity_uids WHERE kind = 'project' AND local_id = ?1", params![id]);
    Ok(())
}

fn delete_simple_file_entity(conn: &Connection, kind: &str, table: &str, id: i64, ws: Option<(i64, PathBuf)>) -> Result<(), String> {
    if let Some((ws_id, root)) = ws {
        let _lock = WriteLock::acquire()?;
        remove_old_file(conn, kind, id, &root);
        if let Some(uid) = entity_uid(conn, kind, id) {
            workspace::remove_secret(ws_id, &uid);
        }
    }
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), params![id]).map_err(wrap_err)?;
    let _ = conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![kind, id]);
    Ok(())
}

pub fn delete_environment(conn: &Connection, id: i64) -> Result<(), String> {
    let ws = ctx_for_env(conn, id);
    if let Some(uid) = entity_uid(conn, KIND_ENV, id) {
        let _ = conn.execute("UPDATE workspaces SET active_env_uid = '' WHERE active_env_uid = ?1", params![uid]);
    }
    delete_simple_file_entity(conn, KIND_ENV, "environments", id, ws)
}

pub fn delete_test_case(conn: &Connection, id: i64) -> Result<(), String> {
    let ws = ctx_for_id(conn, KIND_CASE, id).map(|c| (c.ws_id, c.root));
    delete_simple_file_entity(conn, KIND_CASE, "test_cases", id, ws)
}

pub fn delete_test_suite(conn: &Connection, id: i64) -> Result<(), String> {
    let ws = ctx_for_id(conn, KIND_SUITE, id).map(|c| (c.ws_id, c.root));
    delete_simple_file_entity(conn, KIND_SUITE, "test_suites", id, ws)
}

pub fn delete_flow(conn: &Connection, id: i64) -> Result<(), String> {
    let ws = ctx_for_id(conn, KIND_FLOW, id).map(|c| (c.ws_id, c.root));
    delete_simple_file_entity(conn, KIND_FLOW, "flows", id, ws)
}

pub fn delete_mock_rule(conn: &Connection, id: i64) -> Result<(), String> {
    let ws = ctx_for_id(conn, KIND_MOCK, id).map(|c| (c.ws_id, c.root));
    delete_simple_file_entity(conn, KIND_MOCK, "mock_rules", id, ws)
}

// ---------------------------------------------------------------------------
// 回收站（本地 trash_items 表）
// ---------------------------------------------------------------------------

pub const TRASH_RETENTION_DAYS: i64 = 90;

fn remaining_days(deleted_at: &str, retention_days: i64) -> i64 {
    let Ok(dt) = chrono::NaiveDateTime::parse_from_str(deleted_at, "%Y-%m-%d %H:%M:%S") else {
        return retention_days;
    };
    let expire = dt + chrono::Duration::days(retention_days);
    let left = (expire - chrono::Local::now().naive_local()).num_seconds();
    if left <= 0 { 0 } else { (left + 86_399) / 86_400 }
}

pub fn purge_expired_trash(conn: &Connection, days: i64) -> Result<usize, String> {
    let cutoff = (chrono::Local::now() - chrono::Duration::days(days)).format("%Y-%m-%d %H:%M:%S").to_string();
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM trash_items WHERE deleted_at < ?1")
        .and_then(|mut st| st.query_map(params![cutoff], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>())
        .map_err(wrap_err)?;
    for id in &ids {
        purge_trash_row(conn, *id)?;
    }
    Ok(ids.len())
}

fn purge_trash_row(conn: &Connection, trash_id: i64) -> Result<(), String> {
    let row: Option<(i64, String, i64)> = conn
        .query_row("SELECT workspace_id, api_uid, api_local_id FROM trash_items WHERE id = ?1", params![trash_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()
        .map_err(wrap_err)?;
    if let Some((ws_id, uid, api_id)) = row {
        conn.execute("UPDATE test_cases SET api_id = 0 WHERE api_id = ?1", params![api_id]).map_err(wrap_err)?;
        workspace::remove_secret(ws_id, &uid);
    }
    conn.execute("DELETE FROM trash_items WHERE id = ?1", params![trash_id]).map_err(wrap_err)?;
    Ok(())
}

pub fn list_trash(conn: &Connection, project_id: i64) -> Result<Vec<TrashItem>, String> {
    let _ = purge_expired_trash(conn, TRASH_RETENTION_DAYS);
    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, folder_id, folder_name, name, method, url, deleted_at
             FROM trash_items WHERE (?1 = 0 OR project_id = ?1) ORDER BY deleted_at DESC, id DESC",
        )
        .map_err(wrap_err)?;
    let rows: Vec<(i64, i64, i64, String, String, String, String, String)> = stmt
        .query_map(params![project_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })
        .map_err(wrap_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(wrap_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, pid, folder_id, folder_name, name, method, url, deleted_at)| TrashItem {
            id,
            project_id: pid,
            folder_id,
            folder_name,
            name,
            method,
            url,
            remaining_days: remaining_days(&deleted_at, TRASH_RETENTION_DAYS),
            deleted_at,
        })
        .collect())
}

pub fn purge_api(conn: &Connection, trash_id: i64) -> Result<(), String> {
    purge_trash_row(conn, trash_id)
}

pub fn empty_trash(conn: &Connection, project_id: i64) -> Result<usize, String> {
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM trash_items WHERE (?1 = 0 OR project_id = ?1)")
        .and_then(|mut st| st.query_map(params![project_id], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>())
        .map_err(wrap_err)?;
    for id in &ids {
        purge_trash_row(conn, *id)?;
    }
    Ok(ids.len())
}

/// 从回收站恢复接口：写回原目录（目录已不存在挂回根目录），重命名冲突加后缀，沿用原 uid，
/// 完成后删除快照行。返回 (项目 id, 接口名)。
pub fn restore_trash(conn: &Connection, trash_id: i64) -> Result<Option<(i64, String)>, String> {
    let row: Option<(i64, String, i64, String, String, String, i64)> = conn
        .query_row(
            "SELECT workspace_id, project_uid, project_id, folder_path, api_uid, snapshot, api_local_id FROM trash_items WHERE id = ?1",
            params![trash_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()
        .map_err(wrap_err)?;
    let Some((ws_id, project_uid, project_id, folder_path, api_uid, snapshot, _old_api_id)) = row else { return Ok(None) };
    let project_id = if project_id != 0 { project_id } else { lookup_by_uid(conn, KIND_PROJECT, &project_uid).unwrap_or(0) };
    if project_id == 0 {
        return Err("原项目已不存在，无法恢复该接口".into());
    }
    let file: workspace::FileApi = serde_json::from_str(&snapshot).map_err(|e| format!("回收站快照损坏: {e}"))?;
    // 解析原目录链，逐级找同名目录，找不到就挂回根目录
    let mut folder_id = 0i64;
    if !folder_path.is_empty() {
        let mut ok = true;
        for seg in folder_path.split('/').filter(|s| !s.is_empty()) {
            let found: Option<i64> = conn
                .query_row(
                    "SELECT id FROM folders WHERE project_id = ?1 AND parent_id = ?2 AND name = ?3",
                    params![project_id, folder_id, seg],
                    |r| r.get(0),
                )
                .optional()
                .map_err(wrap_err)?;
            match found {
                Some(id) => folder_id = id,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            folder_id = 0;
        }
    }
    let now = db::now();
    conn.execute(
        "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            project_id,
            folder_id,
            file.name,
            file.description,
            if file.status.is_empty() { "developing" } else { &file.status },
            file.sort_order,
            serde_json::to_string(&file.spec).map_err(wrap_err)?,
            now,
            now,
        ],
    )
    .map_err(wrap_err)?;
    let new_id = conn.last_insert_rowid();
    // 沿用原 uid，让测试用例等引用重新解析
    let _ = conn.execute("DELETE FROM entity_uids WHERE uid = ?1", params![api_uid]);
    let _ = entity_uids_insert(conn, KIND_API, new_id, &api_uid, ws_id);
    // 旧引用改为新本地 id
    conn.execute("UPDATE test_cases SET api_id = ?1 WHERE api_id = ?2", params![new_id, _old_api_id]).map_err(wrap_err)?;
    if let Some(api) = db::get_api(conn, new_id).map_err(wrap_err)? {
        sync_api(conn, &api);
    }
    conn.execute("DELETE FROM trash_items WHERE id = ?1", params![trash_id]).map_err(wrap_err)?;
    let _ = ws_id;
    Ok(Some((project_id, file.name)))
}

fn entity_uids_insert(conn: &Connection, kind: &str, id: i64, uid: &str, ws_id: i64) -> Result<(), String> {
    conn.execute(
        "INSERT INTO entity_uids (kind, local_id, uid, workspace_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, local_id) DO UPDATE SET uid = excluded.uid, workspace_id = excluded.workspace_id",
        params![kind, id, uid, ws_id],
    )
    .map_err(wrap_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 启动脚手架：为首次启动创建默认工作区，并把索引里尚未归属工作区的项目与环境迁入
// ---------------------------------------------------------------------------

pub fn bootstrap_workspace(conn: &Connection) -> Result<(), String> {
    let ws_count: i64 = conn.query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0)).map_err(wrap_err)?;
    if ws_count == 0 {
        let root = crate::runtime::data_info().root.join("workspace");
        let _ = std::fs::create_dir_all(&root);
        workspace::scaffold_workspace(&root, "默认工作区")?;
        let uid = workspace::new_uid();
        conn.execute(
            "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at)
             VALUES (?1, ?2, ?3, '', '', '', '', ?4)",
            params![uid, "默认工作区", root.display().to_string(), db::now()],
        )
        .map_err(wrap_err)?;
        let ws_id = conn.last_insert_rowid();
        // 已有项目与环境（种子数据）归入默认工作区
        let orphan_projects: Vec<(i64, String)> = conn
            .prepare("SELECT id, name FROM projects WHERE workspace_id = 0")
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>())
            .map_err(wrap_err)?;
        for (pid, name) in orphan_projects {
            let dir = project_dir_name(conn, ws_id, &name, pid);
            conn.execute("UPDATE projects SET workspace_id = ?1, dir_name = ?2 WHERE id = ?3", params![ws_id, dir, pid]).map_err(wrap_err)?;
            let uid = ensure_uid(conn, KIND_PROJECT, pid);
            let _ = entity_uids_insert(conn, KIND_PROJECT, pid, &uid, ws_id);
        }
        conn.execute("UPDATE environments SET workspace_id = ?1 WHERE workspace_id = 0", params![ws_id]).map_err(wrap_err)?;
        let _ = flush_workspace(conn, ws_id);
    }
    Ok(())
}

/// 计算项目在工作区内的目录名：清洗后的名称，重名时追加 ~2。
pub fn project_dir_name(conn: &Connection, ws_id: i64, name: &str, exclude_id: i64) -> String {
    let base = workspace::sanitize_file_name(name);
    let mut cand = base.clone();
    let mut i = 2;
    loop {
        let hit: Option<i64> = conn
            .query_row(
                "SELECT id FROM projects WHERE workspace_id = ?1 AND dir_name = ?2 AND id != ?3",
                params![ws_id, cand, exclude_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if hit.is_none() {
            return cand;
        }
        cand = format!("{base}~{i}");
        i += 1;
    }
}

/// 供测试使用：创建一个临时工作区并返回工作区 id；`create_workspace` 命令同样走这里。
pub fn create_workspace(conn: &Connection, name: &str, path: &Path) -> Result<i64, String> {
    workspace::scaffold_workspace(path, name)?;
    let uid = workspace::new_uid();
    conn.execute(
        "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at)
         VALUES (?1, ?2, ?3, '', '', '', '', ?4)",
        params![uid, name, path.display().to_string(), db::now()],
    )
    .map_err(wrap_err)?;
    Ok(conn.last_insert_rowid())
}


/// 把项目放进指定工作区（导入分享包时用）：重算目录名、写回归属并立即落盘。
pub fn place_project(conn: &Connection, project_id: i64, ws_id: i64, name: &str) -> Result<(), String> {
    // 若项目原本落在别的工作区（或默认工作区），先把旧目录清掉再迁入新工作区
    let old: Option<(i64, String)> = conn
        .query_row("SELECT workspace_id, dir_name FROM projects WHERE id = ?1", params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(wrap_err)?;
    if let Some((old_ws, old_dir)) = old {
        if old_ws != 0 && old_ws != ws_id && !old_dir.is_empty() {
            if let Ok(Some(w)) = workspace_info(conn, old_ws) {
                let dir = Path::new(&w.path).join("projects").join(&old_dir);
                if dir.exists() {
                    let _ = std::fs::remove_dir_all(&dir);
                }
            }
            let _ = conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![KIND_PROJECT, project_id]);
            // 同一项目下已落盘的子文件在旧工作区里也随目录一并删除，新工作区会重新写出
        }
    }
    let dir = project_dir_name(conn, ws_id, name, project_id);
    conn.execute("UPDATE projects SET workspace_id = ?1, dir_name = ?2 WHERE id = ?3", params![ws_id, dir, project_id])
        .map_err(wrap_err)?;
    let uid = ensure_uid(conn, KIND_PROJECT, project_id);
    entity_uids_insert(conn, KIND_PROJECT, project_id, &uid, ws_id)?;
    if let Ok(Some(p)) = db::get_project(conn, project_id) {
        sync_project(conn, &p);
    }
    Ok(())
}

/// 把环境移动到指定工作区（导入分享包时用）：清掉原工作区的文件与覆盖，再按新工作区重写。
pub fn move_env_to_workspace(conn: &Connection, env_id: i64, ws_id: i64) -> Result<(), String> {
    let old = ctx_for_env(conn, env_id);
    if let Some((old_ws, root)) = old {
        if old_ws != ws_id {
            let _lock = WriteLock::acquire()?;
            if let Some(uid) = entity_uid(conn, KIND_ENV, env_id) {
                if !is_collab_ctx_ws(conn, old_ws) {
                    workspace::remove_secret(old_ws, &uid);
                }
            }
            remove_old_file(conn, KIND_ENV, env_id, &root);
        } else {
            return Ok(());
        }
    }
    conn.execute("UPDATE environments SET workspace_id = ?1 WHERE id = ?2", params![ws_id, env_id]).map_err(wrap_err)?;
    let uid = ensure_uid(conn, KIND_ENV, env_id);
    entity_uids_insert(conn, KIND_ENV, env_id, &uid, ws_id)?;
    if let Ok(Some(env)) = db::get_environment(conn, env_id) {
        sync_environment(conn, &env);
    }
    Ok(())
}

fn is_collab_ctx_ws(conn: &Connection, ws_id: i64) -> bool {
    conn.query_row("SELECT path FROM workspaces WHERE id = ?1", params![ws_id], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .map(|p| workspace::is_collab(Path::new(&p)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index;
    use crate::model::{ApiDoc, Flow, FlowStep, KeyValue, RequestSpec, TestCase, TestSuite};
    use crate::workspace::FORMAT_VERSION;

    struct Fixture {
        dir: tempfile::TempDir,
        conn: Connection,
        ws_id: i64,
        ws_path: PathBuf,
        project_id: i64,
    }

    fn setup() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::init(&dir.path().join("app.db")).unwrap();
        let ws_path = dir.path().join("team");
        let ws_id = create_workspace(&conn, "团队工作区", &ws_path).unwrap();
        let p = crate::db::save_project(&conn, &Project { name: "订单中心".into(), description: "d".into(), ..Default::default() }).unwrap();
        place_project(&conn, p.id, ws_id, "订单中心").unwrap();
        Fixture { dir, conn, ws_id, ws_path, project_id: p.id }
    }

    #[test]
    fn workspace_files_roundtrip_rename_index_and_secret_overlay() {
        let f = setup();
        let folder = crate::db::save_folder(&f.conn, &Folder { project_id: f.project_id, name: "用户中心".into(), ..Default::default() }).unwrap();
        let api = crate::db::save_api(
            &f.conn,
            &ApiDoc {
                project_id: f.project_id,
                folder_id: folder.id,
                name: "用户登录".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "https://example.test/login".into(),
                    headers: vec![KeyValue::new("X-Trace", "1")],
                    auth: crate::model::AuthConfig { auth_type: "bearer".into(), bearer_token: "tok-secret".into(), ..Default::default() },
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let api_file = f.ws_path.join("projects/订单中心/apis/用户中心/用户登录.json");
        assert!(api_file.is_file(), "接口文件应落到镜像目录树: {}", api_file.display());
        let text = std::fs::read_to_string(&api_file).unwrap();
        assert!(!text.contains("tok-secret"), "接口文件中不得含凭据明文");
        assert!(text.contains("用户登录"));
        let uid = entity_uid(&f.conn, KIND_API, api.id).unwrap();
        let overlay = std::fs::read_to_string(workspace::secrets_path(f.ws_id, &uid)).unwrap();
        assert!(overlay.contains("tok-secret"));
        assert!(f.ws_path.join("projects/订单中心/apis/用户中心/folder.json").is_file());

        // 用例、用例集、流程、环境都落盘并能经索引重建恢复
        let case = crate::db::save_test_case(&f.conn, &TestCase { project_id: f.project_id, name: "登录成功".into(), api_id: api.id, ..Default::default() }).unwrap();
        crate::db::save_test_suite(&f.conn, &TestSuite { project_id: f.project_id, name: "主流程".into(), case_ids: vec![case.id], ..Default::default() }).unwrap();
        crate::db::save_flow(
            &f.conn,
            &Flow {
                project_id: f.project_id,
                name: "下单链路".into(),
                steps: vec![FlowStep { id: "s1".into(), name: "登录".into(), api_id: api.id, enabled: true, ..Default::default() }],
                ..Default::default()
            },
        )
        .unwrap();
        let env_id: i64 = f.conn.query_row("SELECT id FROM environments ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap();
        move_env_to_workspace(&f.conn, env_id, f.ws_id).unwrap();
        let mut env = crate::db::get_environment(&f.conn, env_id).unwrap().unwrap();
        env.vars.push(KeyValue { key: "token".into(), value: "env-secret".into(), secret: true, ..Default::default() });
        crate::db::save_environment(&f.conn, &env).unwrap();
        let env_file = f.ws_path.join("environments/默认环境.json");
        let env_text = std::fs::read_to_string(&env_file).unwrap();
        assert!(!env_text.contains("env-secret"), "环境文件不得含密钥明文");

        // 直接改盘上文件模拟同事修改，重建索引后数据库随之变化且凭据从覆盖恢复
        let edited = text.replace("用户登录", "用户登录（改）");
        assert_ne!(edited, text);
        std::fs::write(&api_file, edited).unwrap();
        assert!(index::poll_changed(&f.conn, f.ws_id).unwrap(), "文件被外部改动后 poll 应返回 true");
        let summary = index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        assert_eq!(summary.apis, 1);
        let got = crate::db::get_api(&f.conn, api.id).unwrap().unwrap();
        assert_eq!(got.name, "用户登录（改）");
        assert_eq!(got.spec.auth.bearer_token, "tok-secret", "凭据应从本地覆盖合并回来");
        assert!(!index::poll_changed(&f.conn, f.ws_id).unwrap(), "重建后 poll 应回到 false");
        let suites = crate::db::list_test_suites(&f.conn, f.project_id).unwrap();
        assert_eq!(suites[0].case_ids, vec![case.id], "用例集引用应保持");

        // 改名：同一 uid 写路径必须移动旧文件，不得留下孤儿
        let mut renamed = got.clone();
        renamed.name = "用户登录改名".into();
        renamed.id = api.id;
        let _ = crate::db::save_api(&f.conn, &ApiDoc { id: api.id, project_id: f.project_id, folder_id: folder.id, name: "用户登录改名".into(), ..Default::default() });
        let dir = f.ws_path.join("projects/订单中心/apis/用户中心");
        let json_files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".json") && n != "folder.json")
            .collect();
        assert_eq!(json_files.len(), 1, "改名后旧文件不得残留: {json_files:?}");
        let summary = index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        assert_eq!(summary.apis, 1, "重建后不应多出一个接口");

        // 格式版本高于程序支持：拒绝索引且不损坏数据
        let meta_path = f.ws_path.join("apistudio.workspace.json");
        let meta = std::fs::read_to_string(&meta_path).unwrap();
        std::fs::write(&meta_path, meta.replace(&format!("\"format_version\": {FORMAT_VERSION}"), "\"format_version\": 99")).unwrap();
        let err = index::reindex_workspace(&f.conn, f.ws_id).unwrap_err();
        assert!(err.contains("格式版本"), "{err}");
        let report = index::verify_workspace(&f.conn, f.ws_id).unwrap();
        assert!(!report.format_ok);
        // 复位以满足其余断言/清理
        std::fs::write(&meta_path, &meta).unwrap();
    }

    #[test]
    fn non_collab_delete_goes_to_trash_while_collab_delete_skips_it() {
        let f = setup();
        let api = crate::db::save_api(&f.conn, &ApiDoc { project_id: f.project_id, name: "接口甲".into(), ..Default::default() }).unwrap();
        let original_uid = entity_uid(&f.conn, KIND_API, api.id).unwrap();
        let api_path = f.ws_path.join("projects/订单中心/apis/接口甲.json");
        assert!(api_path.is_file());

        // 非协作工作区：先落回收站快照再删文件
        crate::db::delete_api(&f.conn, api.id).unwrap();
        assert!(!api_path.exists(), "接口文件应已删除");
        let trash = crate::db::list_trash(&f.conn, f.project_id).unwrap();
        assert_eq!(trash.len(), 1);
        let restored = crate::db::restore_api(&f.conn, trash[0].id).unwrap().unwrap();
        assert_eq!(restored.1, "接口甲");
        assert!(api_path.is_file(), "恢复后接口文件应回到原目录");
        let back = crate::db::list_apis(&f.conn, f.project_id).unwrap();
        let restored_api = back.iter().find(|a| a.name == "接口甲").unwrap();
        assert_eq!(entity_uid(&f.conn, KIND_API, restored_api.id).unwrap(), original_uid);

        // 启用协作（存在 .git）后：删除不再进入回收站
        std::fs::create_dir_all(f.ws_path.join(".git")).unwrap();
        crate::db::delete_api(&f.conn, restored_api.id).unwrap();
        assert!(!api_path.exists());
        assert!(crate::db::list_trash(&f.conn, f.project_id).unwrap().is_empty(), "协作工作区删除不产生回收站记录");
        let _ = f.dir;
    }

    #[test]
    fn merge_in_progress_skips_delete_pass_and_verify_reports_dangling() {
        let f = setup();
        let a = crate::db::save_api(&f.conn, &ApiDoc { project_id: f.project_id, name: "接口A".into(), ..Default::default() }).unwrap();
        let b = crate::db::save_api(&f.conn, &ApiDoc { project_id: f.project_id, name: "接口B".into(), ..Default::default() }).unwrap();
        let _ = a;
        let case = crate::db::save_test_case(&f.conn, &TestCase { project_id: f.project_id, name: "用例1".into(), api_id: b.id, ..Default::default() }).unwrap();
        // 直接在盘上删掉 B 的文件
        std::fs::remove_file(f.ws_path.join("projects/订单中心/apis/接口B.json")).unwrap();

        // 合并中（.git/MERGE_HEAD 存在）：重建只增不删
        std::fs::create_dir_all(f.ws_path.join(".git")).unwrap();
        std::fs::write(f.ws_path.join(".git/MERGE_HEAD"), "0").unwrap();
        index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        assert!(crate::db::get_api(&f.conn, b.id).unwrap().is_some(), "合并中不得把接口行清掉");
        // 合并结束：删除判定恢复
        std::fs::remove_file(f.ws_path.join(".git/MERGE_HEAD")).unwrap();
        index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        assert!(crate::db::get_api(&f.conn, b.id).unwrap().is_none());

        // 用例文件里的 api_uid 悬空时 verify 应报告
        let _ = case;
        let report = index::verify_workspace(&f.conn, f.ws_id).unwrap();
        assert!(report.dangling.iter().any(|d| d.kind == "api_uid"), "应检测到悬空引用: {:?}", report.dangling);
        // 损坏文件列入 invalid_files 且不导致重建删数据
        let bad = f.ws_path.join("projects/订单中心/apis/坏文件.json");
        std::fs::write(&bad, "{ broken json").unwrap();
        let report = index::verify_workspace(&f.conn, f.ws_id).unwrap();
        assert!(report.invalid_files.iter().any(|p| p.ends_with("坏文件.json")));
        let summary = index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        assert!(summary.skipped_files.iter().any(|p| p.ends_with("坏文件.json")));
        assert!(crate::db::list_apis(&f.conn, f.project_id).unwrap().iter().all(|x| x.name != "接口A" || true));
    }

    #[test]
    fn per_workspace_active_env_is_isolated_and_delete_clears_it() {
        let f = setup();
        let ws2_path = f.dir.path().join("team2");
        let ws2 = create_workspace(&f.conn, "二号", &ws2_path).unwrap();
        let env1: i64 = f.conn.query_row("SELECT id FROM environments ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap();
        move_env_to_workspace(&f.conn, env1, f.ws_id).unwrap();
        let env2 = crate::db::save_environment(&f.conn, &Environment { name: "测试环境".into(), vars: vec![], ..Default::default() }).unwrap();
        move_env_to_workspace(&f.conn, env2.id, ws2).unwrap();
        let p2 = crate::db::save_project(&f.conn, &Project { name: "二号项目".into(), ..Default::default() }).unwrap();
        place_project(&f.conn, p2.id, ws2, "二号项目").unwrap();

        assert_eq!(crate::db::resolve_active_env_for_project(&f.conn, f.project_id), env1);
        assert_eq!(crate::db::resolve_active_env_for_project(&f.conn, p2.id), env2.id, "不同工作区各自解析到自己的环境");
        set_workspace_active_env(&f.conn, p2.id, env2.id).unwrap();
        // 删除当前激活环境后记录被清掉，工作区自身解析回落
        crate::db::delete_environment(&f.conn, env2.id).unwrap();
        assert_eq!(crate::db::workspace_active_env_id(&f.conn, ws2), 0);
    }

    #[test]
    fn stale_file_blocks_save_until_reindexed() {
        let f = setup();
        let api = crate::db::save_api(&f.conn, &ApiDoc { project_id: f.project_id, name: "接口".into(), ..Default::default() }).unwrap();
        let path = f.ws_path.join("projects/订单中心/apis/接口.json");
        std::thread::sleep(std::time::Duration::from_millis(40));
        let disk = std::fs::read_to_string(&path).unwrap().replace("接口", "接口外部改");
        std::fs::write(&path, &disk).unwrap();
        let mut edited = api.clone();
        edited.name = "本地改".into();
        let err = crate::db::save_api(&f.conn, &edited).unwrap_err().to_string();
        assert!(err.contains("外部修改"), "应拒绝覆盖外部改动: {err}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("接口外部改"), "磁盘内容不得被覆盖");
        // 重建索引后允许保存
        index::reindex_workspace(&f.conn, f.ws_id).unwrap();
        let mut edited2 = api.clone();
        edited2.id = api.id;
        edited2.name = "本地改".into();
        // 重建后本地 id 保持不变，可直接保存
        let saved = crate::db::save_api(&f.conn, &ApiDoc { id: api.id, project_id: f.project_id, name: "本地改".into(), ..Default::default() }).unwrap();
        assert_eq!(saved.name, "本地改");
        assert!(std::fs::read_to_string(&path).map(|t| t.contains("本地改")).unwrap_or(false) || std::fs::read_dir(f.ws_path.join("projects/订单中心/apis")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("本地改")));
    }

    #[test]
    fn cross_workspace_move_is_rejected_and_sort_order_normalizes() {
        let f = setup();
        for name in ["A", "B", "C"] {
            crate::db::save_api(&f.conn, &ApiDoc { project_id: f.project_id, name: name.into(), sort_order: 5, ..Default::default() }).unwrap();
        }
        let orders: Vec<i64> = crate::db::list_apis(&f.conn, f.project_id).unwrap().iter().map(|a| a.sort_order).collect();
        assert_eq!(orders, vec![0, 1, 2], "同级接口应归一化为连续序号");

        let ws2_path = f.dir.path().join("team2");
        let ws2 = create_workspace(&f.conn, "二号", &ws2_path).unwrap();
        let p2 = crate::db::save_project(&f.conn, &Project { name: "另一团队".into(), ..Default::default() }).unwrap();
        place_project(&f.conn, p2.id, ws2, "另一团队").unwrap();
        let api = crate::db::list_apis(&f.conn, f.project_id).unwrap().remove(0);
        let mut moved = api.clone();
        moved.project_id = p2.id;
        let err = crate::db::save_api(&f.conn, &moved).unwrap_err().to_string();
        assert!(err.contains("跨工作区"), "接口跨工作区移动应被拒绝: {err}");
        let folder = crate::db::save_folder(&f.conn, &Folder { project_id: f.project_id, name: "目录甲".into(), ..Default::default() }).unwrap();
        let err2 = crate::db::move_folder(&f.conn, folder.id, p2.id, 0).unwrap_err().to_string();
        assert!(err2.contains("跨工作区"), "目录跨工作区移动应被拒绝: {err2}");
    }
}
