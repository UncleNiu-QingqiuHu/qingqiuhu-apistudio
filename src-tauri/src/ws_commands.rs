//! 协作线（Git 工作区）的 Tauri 命令：工作区登记、状态、提交/拉取/推送、冲突解决、索引与校验。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::Serialize;
use tauri::State;

use crate::index;
use crate::runtime::Core;
use crate::store;
use crate::workspace;
use crate::{git, AppState};

fn core(state: &State<'_, AppState>) -> Arc<Core> {
    state.core.clone()
}

fn hooks_dir() -> PathBuf {
    let dir = crate::runtime::data_info().root.join("empty-hooks");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn workspace_path(conn: &Connection, id: i64) -> Result<(store::WorkspaceInfo, PathBuf), String> {
    let info = store::workspace_info(conn, id)?.ok_or_else(|| "工作区不存在".to_string())?;
    let path = PathBuf::from(&info.path);
    Ok((info, path))
}

/// 只接受工作区内的相对路径，拒绝绝对路径与 `..`。
fn safe_rel(path: &str) -> Result<(), String> {
    if path.is_empty() || path.contains("..") || path.starts_with('/') || path.starts_with('\\') || path.contains(':') {
        return Err("非法的工作区相对路径".into());
    }
    Ok(())
}

pub fn managed_paths() -> Vec<String> {
    [".gitattributes", ".gitignore", "README.md", "apistudio.workspace.json", "environments", "projects"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[tauri::command]
pub fn workspace_list(state: State<'_, AppState>) -> Result<Vec<store::WorkspaceInfo>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    store::list_workspace_infos(&conn)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_init(state: State<'_, AppState>, path: String, name: String) -> Result<store::WorkspaceInfo, String> {
    let dir = PathBuf::from(path.trim());
    if path.trim().is_empty() {
        return Err("请填写工作区目录".into());
    }
    if dir.exists() {
        let non_empty = std::fs::read_dir(&dir).map(|mut rd| rd.next().is_some()).unwrap_or(false);
        if non_empty {
            return Err("目标目录已有内容，请选择空目录，或改用「附加目录」".into());
        }
    }
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM workspaces WHERE path = ?1", params![dir.display().to_string()], |r| r.get(0))
        .ok();
    if existing.is_some() {
        return Err("该目录已登记为工作区".into());
    }
    let name = if name.trim().is_empty() { "未命名工作区".to_string() } else { name.trim().to_string() };
    let id = store::create_workspace(&conn, &name, &dir)?;
    store::workspace_info(&conn, id)?.ok_or_else(|| "工作区创建失败".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_add(state: State<'_, AppState>, path: String) -> Result<store::WorkspaceInfo, String> {
    let dir = PathBuf::from(path.trim());
    if path.trim().is_empty() {
        return Err("请填写要附加的目录".into());
    }
    if !dir.is_dir() {
        return Err("目录不存在".into());
    }
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let canonical = dir.display().to_string();
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM workspaces WHERE path = ?1", params![canonical], |r| r.get(0))
        .ok();
    if existing.is_some() {
        return Err("该目录已登记为工作区".into());
    }
    let is_ws = workspace::is_workspace_dir(&dir);
    let empty = std::fs::read_dir(&dir).map(|mut rd| rd.next().is_none()).unwrap_or(false);
    let id = if is_ws {
        let name = workspace::read_workspace_meta(&dir)
            .map(|m| if m.name.trim().is_empty() { "未命名工作区".to_string() } else { m.name })
            .unwrap_or_else(|| "未命名工作区".to_string());
        let uid = workspace::new_uid();
        let branch = if workspace::is_collab(&dir) {
            let _ = git::set_repo_config(&dir, &hooks_dir());
            git::current_branch(&dir).unwrap_or_default()
        } else {
            String::new()
        };
        let remote = if workspace::is_collab(&dir) { git::remote_url(&dir).unwrap_or_default() } else { String::new() };
        conn.execute(
            "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, '', '', ?6)",
            params![uid, name, canonical, remote, branch, crate::db::now()],
        )
        .map_err(|e| e.to_string())?;
        conn.last_insert_rowid()
    } else if empty {
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("未命名工作区").to_string();
        store::create_workspace(&conn, &name, &dir)?
    } else {
        return Err("该目录非空且不是青丘湖 ApiStudio 工作区，请选择空目录或已有工作区目录".into());
    };
    let _ = index::reindex_workspace(&conn, id)?;
    store::workspace_info(&conn, id)?.ok_or_else(|| "工作区登记失败".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_clone(state: State<'_, AppState>, url: String, path: String) -> Result<store::WorkspaceInfo, String> {
    if url.trim().is_empty() || path.trim().is_empty() {
        return Err("请填写仓库地址与本地目录".into());
    }
    let dir = PathBuf::from(path.trim());
    if dir.exists() && std::fs::read_dir(&dir).map(|mut rd| rd.next().is_some()).unwrap_or(false) {
        return Err("目标目录非空，请选择不存在的目录或空目录".into());
    }
    git::probe()?;
    git::clone(url.trim(), &dir, &hooks_dir()).map_err(|e| format!("克隆失败：{e}"))?;
    let name = workspace::read_workspace_meta(&dir)
        .map(|m| m.name)
        .filter(|n| !n.trim().is_empty())
        .or_else(|| dir.file_name().and_then(|s| s.to_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "未命名工作区".to_string());
    workspace::scaffold_workspace(&dir, &name)?;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM workspaces WHERE path = ?1", params![dir.display().to_string()], |r| r.get(0))
        .ok();
    if existing.is_some() {
        return Err("该目录已登记为工作区".into());
    }
    let uid = workspace::new_uid();
    let branch = git::current_branch(&dir).unwrap_or_default();
    let remote = git::remote_url(&dir).unwrap_or_else(|| url.trim().to_string());
    conn.execute(
        "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, '', '', ?6)",
        params![uid, name, dir.display().to_string(), remote, branch, crate::db::now()],
    )
    .map_err(|e| e.to_string())?;
    let id = conn.last_insert_rowid();
    let _ = index::reindex_workspace(&conn, id)?;
    store::workspace_info(&conn, id)?.ok_or_else(|| "工作区登记失败".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_remove(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, _) = workspace_path(&conn, id)?;
    let _ = info;
    let project_ids: Vec<i64> = conn
        .prepare("SELECT id FROM projects WHERE workspace_id = ?1")
        .and_then(|mut st| st.query_map(params![id], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>())
        .map_err(|e| e.to_string())?;
    for pid in project_ids {
        for table in ["apis", "folders", "test_cases", "test_suites", "flows", "mock_rules"] {
            conn.execute(&format!("DELETE FROM {table} WHERE project_id = ?1"), params![pid]).map_err(|e| e.to_string())?;
        }
        conn.execute("UPDATE history SET project_id = 0 WHERE project_id = ?1", params![pid]).map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM projects WHERE id = ?1", params![pid]).map_err(|e| e.to_string())?;
    }
    conn.execute("DELETE FROM environments WHERE workspace_id = ?1", params![id]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM entity_uids WHERE workspace_id = ?1", params![id]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM trash_items WHERE workspace_id = ?1", params![id]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM workspaces WHERE id = ?1", params![id]).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(workspace::secrets_dir(id));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_enable_collab(state: State<'_, AppState>, id: i64) -> Result<store::WorkspaceInfo, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, path) = workspace_path(&conn, id)?;
    if info.collab {
        return Err("该工作区已启用协作".into());
    }
    git::probe()?;
    let branch = git::init(&path, &hooks_dir()).map_err(|e| format!("初始化 Git 仓库失败：{e}"))?;
    git::set_repo_config(&path, &hooks_dir())?;
    conn.execute("UPDATE workspaces SET branch = ?1 WHERE id = ?2", params![branch, id]).map_err(|e| e.to_string())?;
    store::workspace_info(&conn, id)?.ok_or_else(|| "工作区不存在".to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceStatus {
    pub workspace_id: i64,
    pub collab: bool,
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub merging: bool,
    pub files: Vec<git::GitFile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncOutcome {
    pub outcome: String,
    pub message: String,
    pub conflicts: Vec<String>,
}

fn build_status(conn: &Connection, id: i64) -> Result<WorkspaceStatus, String> {
    let (info, path) = workspace_path(conn, id)?;
    if !info.collab {
        return Ok(WorkspaceStatus {
            workspace_id: id,
            collab: false,
            branch: info.branch.clone(),
            ahead: 0,
            behind: 0,
            merging: false,
            files: Vec::new(),
        });
    }
    git::probe()?;
    let st = git::status(&path)?;
    let branch = if st.branch.is_empty() { info.branch.clone() } else { st.branch.clone() };
    if branch != info.branch && !branch.is_empty() {
        let _ = conn.execute("UPDATE workspaces SET branch = ?1 WHERE id = ?2", params![branch, id]);
    }
    Ok(WorkspaceStatus {
        workspace_id: id,
        collab: true,
        branch,
        ahead: st.ahead,
        behind: st.behind,
        merging: st.merging,
        files: st.files,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_status(state: State<'_, AppState>, id: i64) -> Result<WorkspaceStatus, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    build_status(&conn, id)
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectWorkspace {
    pub project_id: i64,
    pub workspace_id: i64,
}

/// 项目与工作区的归属映射，供前端在「复制到其他项目 / 移动至」时过滤跨工作区目标。
#[tauri::command]
pub fn project_workspace_map(state: State<'_, AppState>) -> Result<Vec<ProjectWorkspace>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT id, workspace_id FROM projects ORDER BY id ASC").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok(ProjectWorkspace { project_id: r.get(0)?, workspace_id: r.get(1)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 状态栏同步指示：按项目所属工作区返回状态，项目未归属或工作区不存在时返回 null。
#[tauri::command(rename_all = "snake_case")]
pub fn project_workspace_status(state: State<'_, AppState>, project_id: i64) -> Result<Option<WorkspaceStatus>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let ws = store::project_ws_id(&conn, project_id);
    if ws == 0 {
        return Ok(None);
    }
    match build_status(&conn, ws) {
        Ok(st) => Ok(Some(st)),
        Err(_) => Ok(None),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_diff(state: State<'_, AppState>, id: i64, path: String) -> Result<String, String> {
    safe_rel(&path)?;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    git::diff_file(&root, &path)
}

/// 提交前凭据扫描：检查暂存差异里的敏感键字面量与本机已登记的凭据明文。
pub fn scan_staged_secrets(ws_id: i64, diff: &str) -> Vec<String> {
    let mut hits: Vec<String> = Vec::new();
    let keys = ["authorization", "token", "password", "secret", "api_key", "apikey"];
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") || line.starts_with("diff ") || line.starts_with("index ") {
            continue;
        }
        let body = line.trim_start_matches('+').trim();
        if body.is_empty() || body.starts_with("//") {
            continue;
        }
        let lower = body.to_lowercase();
        for key in keys {
            if let Some(pos) = lower.find(key) {
                let rest = &body[pos + key.len()..];
                // 冒号或等号之后的字面量值
                let value = rest
                    .split_once(':')
                    .map(|(_, v)| v)
                    .or_else(|| rest.split_once('=').map(|(_, v)| v))
                    .unwrap_or("");
                let value = value.trim().trim_matches(|c| c == '"' || c == ',' || c == '}' || c == '\'');
                if value.len() >= 4 && !value.contains("******") && !value.contains("{{") && !value.starts_with('"') {
                    hits.push(format!("敏感键 `{key}` 出现明文值"));
                    break;
                }
            }
        }
    }
    // 本机已登记的覆盖凭据明文
    let dir = workspace::secrets_dir(ws_id);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if let Ok(text) = std::fs::read_to_string(e.path()) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    let mut vals = Vec::new();
                    collect_strings(&v, &mut vals);
                    for s in vals {
                        if s.len() >= 6 && diff.contains(&s) {
                            hits.push("暂存差异包含本机已登记的凭据明文".into());
                        }
                    }
                }
            }
        }
    }
    hits.sort();
    hits.dedup();
    hits
}

fn collect_strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Object(m) => m.values().for_each(|x| collect_strings(x, out)),
        serde_json::Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        _ => {}
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_commit(state: State<'_, AppState>, id: i64, message: String) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作，请先点击「启用协作」".into());
    }
    if message.trim().is_empty() {
        return Err("请填写提交信息".into());
    }
    // 引用一致性与文件格式校验：悬空引用阻断提交
    let report = index::verify_workspace(&conn, id)?;
    if !report.format_ok {
        return Err("工作区格式版本高于当前程序支持的版本，请升级程序后再提交".into());
    }
    if !report.invalid_files.is_empty() {
        return Err(format!("提交前校验未通过，以下文件无法解析：\n{}", report.invalid_files.join("\n")));
    }
    if !report.dangling.is_empty() {
        let lines: Vec<String> = report.dangling.iter().map(|d| format!("{}：{}", d.file, d.detail)).collect();
        return Err(format!("提交前校验未通过，存在悬空引用：\n{}", lines.join("\n")));
    }
    let paths = managed_paths();
    git::add_managed(&root, &paths).map_err(|e| format!("暂存受管文件失败：{e}"))?;
    // 凭据扫描
    let diff = git::diff_cached(&root, &paths).unwrap_or_default();
    let hits = scan_staged_secrets(id, &diff);
    if !hits.is_empty() {
        return Err(format!("提交被拦截：暂存内容疑似包含凭据明文\n{}\n请改为变量引用或把环境变量标记为 secret 后重试", hits.join("\n")));
    }
    let summary = git::commit(&root, message.trim()).map_err(|e| format!("提交失败：{e}"))?;
    let _ = conn.execute("SELECT 1", []);
    Ok(summary)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_pull(state: State<'_, AppState>, id: i64) -> Result<SyncOutcome, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    match git::pull_ff_only(&root).map_err(|e| format!("拉取失败：{e}"))? {
        git::PullOutcome::UpToDate => Ok(SyncOutcome { outcome: "up_to_date".into(), message: "已是最新".into(), conflicts: vec![] }),
        git::PullOutcome::FastForward => {
            let summary = index::reindex_workspace(&conn, id)?;
            Ok(SyncOutcome {
                outcome: "fast_forward".into(),
                message: format!("已快进到远端最新，索引重建 {} 个接口", summary.apis),
                conflicts: vec![],
            })
        }
        git::PullOutcome::NotFastForward(detail) => Ok(SyncOutcome {
            outcome: "merge_required".into(),
            message: format!("本地与远端已分叉，无法快进；如需合并请点击「拉取并合并」。\n{detail}"),
            conflicts: vec![],
        }),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_merge(state: State<'_, AppState>, id: i64) -> Result<SyncOutcome, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    let out = git::pull_merge(&root).map_err(|e| format!("拉取并合并失败：{e}"))?;
    if out.merged {
        let _ = index::reindex_workspace(&conn, id);
        Ok(SyncOutcome { outcome: "merged".into(), message: "已合并远端提交，索引已重建".into(), conflicts: vec![] })
    } else {
        Ok(SyncOutcome { outcome: "conflict".into(), message: out.message, conflicts: out.conflicts })
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_abort_merge(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    git::merge_abort(&root)?;
    let _ = index::reindex_workspace(&conn, id);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_push(state: State<'_, AppState>, id: i64) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    git::push(&root).map_err(|e| format!("推送失败：{e}"))
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_resolve(state: State<'_, AppState>, id: i64, path: String, side: String) -> Result<(), String> {
    safe_rel(&path)?;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    match side.as_str() {
        "ours" => git::checkout_ours(&root, &path)?,
        "theirs" => git::checkout_theirs(&root, &path)?,
        "staged" => git::add_path(&root, &path)?,
        other => return Err(format!("不支持的冲突解决方式: {other}")),
    }
    if git::conflicts(&root).map(|c| c.is_empty()).unwrap_or(false) {
        let _ = index::reindex_workspace(&conn, id);
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_conflicts(state: State<'_, AppState>, id: i64) -> Result<Vec<String>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Ok(Vec::new());
    }
    git::conflicts(&root)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_log(state: State<'_, AppState>, id: i64, limit: Option<i64>) -> Result<Vec<git::GitCommit>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Ok(Vec::new());
    }
    git::log(&root, limit.unwrap_or(50).clamp(1, 500) as usize)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_restore_file(state: State<'_, AppState>, id: i64, path: String) -> Result<(), String> {
    safe_rel(&path)?;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let (info, root) = workspace_path(&conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    git::restore_file(&root, &path)?;
    let _ = index::reindex_workspace(&conn, id);
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_reindex(state: State<'_, AppState>, id: i64) -> Result<index::IndexSummary, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _ = workspace_path(&conn, id)?;
    index::reindex_workspace(&conn, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_poll(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _ = workspace_path(&conn, id)?;
    index::poll_changed(&conn, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_verify(state: State<'_, AppState>, id: i64) -> Result<index::VerifyReport, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _ = workspace_path(&conn, id)?;
    index::verify_workspace(&conn, id)
}

#[allow(dead_code)]
fn _assert_paths(_: &Path) {}
