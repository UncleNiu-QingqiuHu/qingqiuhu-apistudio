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

pub(crate) fn enable_collab_inner(conn: &Connection, id: i64) -> Result<store::WorkspaceInfo, String> {
    let (info, path) = workspace_path(conn, id)?;
    if info.collab {
        return Err("该工作区已启用协作".into());
    }
    git::probe()?;
    let branch = git::init(&path, &hooks_dir()).map_err(|e| format!("初始化 Git 仓库失败：{e}"))?;
    git::set_repo_config(&path, &hooks_dir())?;
    conn.execute("UPDATE workspaces SET branch = ?1 WHERE id = ?2", params![branch, id]).map_err(|e| e.to_string())?;
    store::workspace_info(conn, id)?.ok_or_else(|| "工作区不存在".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_enable_collab(state: State<'_, AppState>, id: i64) -> Result<store::WorkspaceInfo, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    enable_collab_inner(&conn, id)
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
        // Header 在接口文件里以 {"key": "Authorization", "value": "..."} 分行保存，键名单独出现也要拦截
        if lower.contains("\"authorization\"") || lower.contains("'authorization'") {
            hits.push("敏感请求头 `Authorization` 出现明文值".into());
            continue;
        }
        for key in keys {
            let mut from = 0usize;
            let mut matched = false;
            while let Some(rel) = lower[from..].find(key) {
                let pos = from + rel;
                let end = pos + key.len();
                from = end;
                // 键名边界：后面不能紧跟字母数字或下划线（避免 api_key 命中 api_key_in 之类的字段名）
                let next = lower[end..].chars().next();
                if let Some(c) = next {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        continue;
                    }
                }
                let rest = body[end..].trim_start_matches(['"', '\'', ' ', '\t']);
                let Some(after_sep) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('=')) else { continue };
                let val = after_sep.trim_start_matches(['"', '\'', ' ', '\t']);
                let val = val.split(|c| c == ',' || c == '"' || c == '\'' || c == '}').next().unwrap_or("").trim();
                if val.len() >= 4 && !val.contains("******") && !val.contains("{{") {
                    hits.push(format!("敏感键 `{key}` 出现明文值"));
                    matched = true;
                    break;
                }
            }
            if matched {
                break;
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

pub(crate) fn commit_inner(conn: &Connection, id: i64, message: &str) -> Result<String, String> {
    let (info, root) = workspace_path(conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作，请先点击「启用协作」".into());
    }
    if message.trim().is_empty() {
        return Err("请填写提交信息".into());
    }
    // 引用一致性与文件格式校验：悬空引用阻断提交
    let report = index::verify_workspace(conn, id)?;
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
    git::commit(&root, message.trim()).map_err(|e| format!("提交失败：{e}"))
}

pub(crate) fn pull_inner(conn: &Connection, id: i64) -> Result<SyncOutcome, String> {
    let (info, root) = workspace_path(conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    match git::pull_ff_only(&root).map_err(|e| format!("拉取失败：{e}"))? {
        git::PullOutcome::UpToDate => Ok(SyncOutcome { outcome: "up_to_date".into(), message: "已是最新".into(), conflicts: vec![] }),
        git::PullOutcome::FastForward => {
            let summary = index::reindex_workspace(conn, id)?;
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

pub(crate) fn merge_inner(conn: &Connection, id: i64) -> Result<SyncOutcome, String> {
    let (info, root) = workspace_path(conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    let out = git::pull_merge(&root).map_err(|e| format!("拉取并合并失败：{e}"))?;
    if out.merged {
        let _ = index::reindex_workspace(conn, id);
        Ok(SyncOutcome { outcome: "merged".into(), message: "已合并远端提交，索引已重建".into(), conflicts: vec![] })
    } else {
        Ok(SyncOutcome { outcome: "conflict".into(), message: out.message, conflicts: out.conflicts })
    }
}

pub(crate) fn push_inner(conn: &Connection, id: i64) -> Result<String, String> {
    let (info, root) = workspace_path(conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    git::push(&root).map_err(|e| format!("推送失败：{e}"))
}

pub(crate) fn resolve_inner(conn: &Connection, id: i64, path: &str, side: &str) -> Result<(), String> {
    safe_rel(path)?;
    let (info, root) = workspace_path(conn, id)?;
    if !info.collab {
        return Err("该工作区尚未启用协作".into());
    }
    // 直接取选定一侧提交里的原始版本落盘：我方取 HEAD、对方取 MERGE_HEAD。
    // 改名/改名冲突时索引 stage 2/3 里是 git 生成的带冲突标记的合并结果，不能直接拿来当某一侧版本；
    // 从提交树取文件既干净又同时覆盖同文件冲突、改删冲突与新增/新增冲突，某一侧树中不存在该路径即视为该侧删除了它。
    let accept_side = |root: &Path, path: &str, rev: &str| -> Result<(), String> {
        match git::run(root, &["show", &format!("{rev}:{path}")]) {
            Ok(content) => {
                let mut body = content;
                if !body.ends_with('\n') {
                    body.push('\n');
                }
                workspace::atomic_write(&root.join(path), body.as_bytes())?;
                git::add_path(root, path)
            }
            Err(_) => {
                let full = root.join(path);
                if full.exists() {
                    let _ = std::fs::remove_file(&full);
                }
                let _ = git::run(root, &["rm", "--ignore-unmatch", "-f", "--", path]);
                let _ = git::run(root, &["add", "-A", "--", path]);
                if git::conflicts(root).unwrap_or_default().iter().any(|p| p == path) {
                    return Err(format!("无法自动采用该版本，请手工处理后点击「标记已解决」：{path}"));
                }
                Ok(())
            }
        }
    };
    match side {
        "ours" => accept_side(&root, path, "HEAD")?,
        "theirs" => accept_side(&root, path, "MERGE_HEAD")?,
        "staged" => git::add_path(&root, path)?,
        other => return Err(format!("不支持的冲突解决方式: {other}")),
    }
    if git::conflicts(&root).map(|c| c.is_empty()).unwrap_or(false) {
        let _ = index::reindex_workspace(conn, id);
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_commit(state: State<'_, AppState>, id: i64, message: String) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    commit_inner(&conn, id, &message)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_pull(state: State<'_, AppState>, id: i64) -> Result<SyncOutcome, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    pull_inner(&conn, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_merge(state: State<'_, AppState>, id: i64) -> Result<SyncOutcome, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    merge_inner(&conn, id)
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
    push_inner(&conn, id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn workspace_resolve(state: State<'_, AppState>, id: i64, path: String, side: String) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    resolve_inner(&conn, id, &path, &side)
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ApiDoc, KeyValue, Project, RequestSpec, TestCase};
    use rusqlite::Connection;

    struct Peer {
        conn: Connection,
        ws_id: i64,
        ws_path: PathBuf,
        project_id: i64,
    }

    fn setup_peer(root: &Path, ws_dir: &Path, db_name: &str) -> Peer {
        let conn = crate::db::init(&root.join(db_name)).unwrap();
        let ws_id = store::create_workspace(&conn, "测试工作区", ws_dir).unwrap();
        let p = crate::db::save_project(&conn, &Project { name: "订单中心".into(), ..Default::default() }).unwrap();
        store::place_project(&conn, p.id, ws_id, "订单中心").unwrap();
        Peer { conn, ws_id, ws_path: ws_dir.to_path_buf(), project_id: p.id }
    }

    fn init_bare(root: &Path) -> PathBuf {
        let bare = root.join("remote.git");
        std::fs::create_dir_all(&bare).unwrap();
        let ok = std::process::Command::new("git").arg("init").arg("--bare").arg(&bare).output().unwrap().status.success();
        assert!(ok, "初始化裸仓库失败");
        bare
    }

    fn set_identity(ws: &Path) {
        git::run(ws, &["config", "user.name", "tester"]).unwrap();
        git::run(ws, &["config", "user.email", "tester@example.com"]).unwrap();
    }

    #[test]
    fn commit_blocks_dangling_refs_and_credential_leaks_then_succeeds() {
        let root = tempfile::tempdir().unwrap();
        let a = setup_peer(root.path(), &root.path().join("wsA"), "a.db");
        let info = enable_collab_inner(&a.conn, a.ws_id).unwrap();
        assert!(info.collab);
        set_identity(&a.ws_path);

        // 明文 Authorization 头写入接口文件 → 凭据扫描必须拦截
        let leaked = crate::db::save_api(
            &a.conn,
            &ApiDoc {
                project_id: a.project_id,
                name: "登录接口".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "https://example.test/login".into(),
                    headers: vec![KeyValue::new("Authorization", "Bearer leak-token-1234")],
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let err = commit_inner(&a.conn, a.ws_id, "首次提交").unwrap_err();
        assert!(err.contains("凭据明文"), "应拦截明文凭据: {err}");

        // 换成不含凭据的接口内容
        let clean = crate::db::save_api(
            &a.conn,
            &ApiDoc { id: leaked.id, project_id: a.project_id, name: "登录接口".into(), spec: RequestSpec { method: "POST".into(), url: "https://example.test/login".into(), ..Default::default() }, ..Default::default() },
        )
        .unwrap();

        // 悬空引用：用例引用了一个随后被删除的接口 → 提交前校验阻断
        let temp_api = crate::db::save_api(&a.conn, &ApiDoc { project_id: a.project_id, name: "临时接口".into(), ..Default::default() }).unwrap();
        let case = crate::db::save_test_case(&a.conn, &TestCase { project_id: a.project_id, name: "用例一".into(), api_id: temp_api.id, ..Default::default() }).unwrap();
        crate::db::delete_api(&a.conn, temp_api.id).unwrap();
        let err = commit_inner(&a.conn, a.ws_id, "带悬空引用").unwrap_err();
        assert!(err.contains("悬空引用"), "应阻断悬空引用: {err}");

        // 清掉悬空用例后可正常提交，日志出现一条记录
        crate::db::delete_test_case(&a.conn, case.id).unwrap();
        let summary = commit_inner(&a.conn, a.ws_id, "初始化提交").unwrap();
        assert!(!summary.trim().is_empty());
        let log = git::log(&a.ws_path, 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].message, "初始化提交");
        let _ = clean;
    }

    #[test]
    fn two_peers_fast_forward_merge_conflict_resolve_and_push() {
        let root = tempfile::tempdir().unwrap();
        let bare = init_bare(root.path());
        let a = setup_peer(root.path(), &root.path().join("wsA"), "a.db");
        enable_collab_inner(&a.conn, a.ws_id).unwrap();
        set_identity(&a.ws_path);
        git::run(&a.ws_path, &["remote", "add", "origin", &bare.display().to_string()]).unwrap();
        crate::db::save_api(&a.conn, &ApiDoc { project_id: a.project_id, name: "登录接口".into(), spec: RequestSpec { method: "POST".into(), url: "https://example.test/login".into(), ..Default::default() }, ..Default::default() }).unwrap();
        commit_inner(&a.conn, a.ws_id, "初始化").unwrap();
        // 新仓库首次推送自动补 -u origin HEAD
        push_inner(&a.conn, a.ws_id).unwrap();
        let heads = git::run(&a.ws_path, &["ls-remote", "--heads", "origin"]).unwrap();
        assert!(heads.contains("refs/heads/"), "裸仓库应有分支: {heads}");

        // B 克隆并登记为工作区，重建索引后能看到 A 的接口
        let ws_b_path = root.path().join("wsB");
        git::clone(&bare.display().to_string(), &ws_b_path, &hooks_dir()).unwrap();
        let conn_b = crate::db::init(&root.path().join("b.db")).unwrap();
        let ws_b = store::create_workspace(&conn_b, "克隆工作区", &ws_b_path).unwrap();
        index::reindex_workspace(&conn_b, ws_b).unwrap();
        let mut b = Peer { conn: conn_b, ws_id: ws_b, ws_path: ws_b_path, project_id: 0 };
        b.project_id = crate::db::list_projects(&b.conn)
            .unwrap()
            .into_iter()
            .find(|p| p.name == "订单中心")
            .expect("克隆后的索引应包含订单中心项目")
            .id;
        set_identity(&b.ws_path);
        let b_apis = crate::db::list_apis(&b.conn, b.project_id).unwrap();
        assert_eq!(b_apis.len(), 1);
        assert_eq!(b_apis[0].name, "登录接口");
        let b_api = b_apis[0].clone();

        // A 改名提交推送 → B 快进拉取并自动重建索引
        let a_api = crate::db::list_apis(&a.conn, a.project_id).unwrap().remove(0);
        crate::db::save_api(&a.conn, &ApiDoc { id: a_api.id, project_id: a.project_id, name: "登录接口A改".into(), spec: a_api.spec.clone(), ..Default::default() }).unwrap();
        commit_inner(&a.conn, a.ws_id, "A 改名").unwrap();
        push_inner(&a.conn, a.ws_id).unwrap();
        let pull = pull_inner(&b.conn, b.ws_id).unwrap();
        assert_eq!(pull.outcome, "fast_forward", "{}", pull.message);
        let b_now = crate::db::get_api(&b.conn, b_api.id).unwrap().unwrap();
        assert_eq!(b_now.name, "登录接口A改");

        // 双方各自提交同一接口的不同名字 → B 本地提交后拉取得到 merge_required，显式合并产生冲突
        crate::db::save_api(&b.conn, &ApiDoc { id: b_api.id, project_id: b.project_id, name: "登录接口B改".into(), spec: b_now.spec.clone(), ..Default::default() }).unwrap();
        commit_inner(&b.conn, b.ws_id, "B 改名").unwrap();
        crate::db::save_api(&a.conn, &ApiDoc { id: a_api.id, project_id: a.project_id, name: "登录接口A再改".into(), spec: a_api.spec.clone(), ..Default::default() }).unwrap();
        commit_inner(&a.conn, a.ws_id, "A 再改名").unwrap();
        push_inner(&a.conn, a.ws_id).unwrap();

        let pull = pull_inner(&b.conn, b.ws_id).unwrap();
        assert_eq!(pull.outcome, "merge_required", "分叉时应要求显式合并: {}", pull.message);
        let merged = merge_inner(&b.conn, b.ws_id).unwrap();
        assert_eq!(merged.outcome, "conflict", "应产生冲突: {}", merged.message);
        assert!(!merged.conflicts.is_empty());
        // 改名/改名冲突会在冲突清单里列出涉及改名的两个路径，逐个按「采用我的版本」解决
        for conflict_path in &merged.conflicts {
            resolve_inner(&b.conn, b.ws_id, conflict_path, "ours").unwrap();
        }
        assert!(git::conflicts(&b.ws_path).unwrap().is_empty());
        // 冲突解决后 B 的索引应回到 B 的版本
        let b_after = crate::db::get_api(&b.conn, b_api.id).unwrap().unwrap();
        assert_eq!(b_after.name, "登录接口B改");
        commit_inner(&b.conn, b.ws_id, "合并冲突解决").unwrap();
        push_inner(&b.conn, b.ws_id).unwrap();

        // A 拉取后索引重建为 B 的最终版本
        let pull = pull_inner(&a.conn, a.ws_id).unwrap();
        assert_eq!(pull.outcome, "fast_forward", "{}", pull.message);
        let a_final = crate::db::get_api(&a.conn, a_api.id).unwrap().unwrap();
        assert_eq!(a_final.name, "登录接口B改");
        // 历史记录完整
        let log = git::log(&a.ws_path, 20).unwrap();
        assert!(log.len() >= 4, "应包含全部提交: {}", log.len());
    }
}
