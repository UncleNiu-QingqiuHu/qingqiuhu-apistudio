//! 索引器：把工作区文本文件重建为 SQLite 索引、检测外部变化、校验引用一致性。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use crate::db;
use crate::model::{Assertion, ExtractRule, FlowStep};
use crate::store::{self, KIND_API, KIND_CASE, KIND_ENV, KIND_FLOW, KIND_FOLDER, KIND_MOCK, KIND_PROJECT, KIND_SUITE, WriteLock};
use crate::workspace::{
    self, FileApi, FileCase, FileEnv, FileFlow, FileFolder, FileMock, FileProject, FileSuite, FORMAT_VERSION,
};

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct IndexSummary {
    pub projects: usize,
    pub folders: usize,
    pub apis: usize,
    pub environments: usize,
    pub mock_rules: usize,
    pub test_cases: usize,
    pub test_suites: usize,
    pub flows: usize,
    pub skipped_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct DanglingRef {
    pub file: String,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub dangling: Vec<DanglingRef>,
    pub invalid_files: Vec<String>,
    pub format_ok: bool,
    /// 元信息格式状态：区分缺失 / 版本过高 / 文件损坏，避免三者压成一个 bool 后报错误导排查方向。
    pub format_state: MetaFormatState,
}

/// 工作区元信息（apistudio.workspace.json）格式校验结果。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MetaFormatState {
    /// 存在且版本受支持。
    #[default]
    Ok,
    /// 元信息文件缺失（不是 ApiStudio 工作区）。
    Missing,
    /// 版本高于当前程序支持的版本。
    TooNew,
    /// 文件存在但无法解析（损坏或含冲突标记）。
    Corrupt,
}

impl MetaFormatState {
    /// 面向 CLI / 界面的可读说明；Ok 返回空串。
    pub fn describe(self) -> &'static str {
        match self {
            MetaFormatState::Ok => "",
            MetaFormatState::Missing => "不是 ApiStudio 工作区（缺少 apistudio.workspace.json）",
            MetaFormatState::TooNew => "工作区格式版本高于当前程序支持的版本",
            MetaFormatState::Corrupt => "工作区元信息文件无法解析（可能已损坏或含冲突标记）",
        }
    }
}

fn wrap(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn now() -> String {
    db::now()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if workspace::has_conflict_marker(&text) {
        return Err("文件含有冲突标记".into());
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn ws_root(conn: &Connection, ws_id: i64) -> Result<PathBuf, String> {
    let info = store::workspace_info(conn, ws_id)?.ok_or_else(|| "工作区不存在".to_string())?;
    Ok(PathBuf::from(info.path))
}

/// 元信息格式三态判定：缺失 / 过高 / 损坏 / 正常，供调用方按状态给出准确的报错方向。
pub fn meta_format_state(root: &Path) -> MetaFormatState {
    match std::fs::read_to_string(root.join(workspace::WORKSPACE_FILE)) {
        Err(_) => MetaFormatState::Missing,
        Ok(text) => match serde_json::from_str::<workspace::WorkspaceMeta>(text.trim()) {
            Ok(m) if m.format_version <= FORMAT_VERSION => MetaFormatState::Ok,
            Ok(_) => MetaFormatState::TooNew,
            Err(_) => MetaFormatState::Corrupt,
        },
    }
}

pub fn meta_format_ok(root: &Path) -> bool {
    meta_format_state(root) == MetaFormatState::Ok
}

/// 按三态给出准确报错：缺失报「不是工作区」，过高/损坏报对应原因，正常返回 Ok(())。
fn ensure_meta_supported(root: &Path) -> Result<(), String> {
    match meta_format_state(root) {
        MetaFormatState::Ok => Ok(()),
        MetaFormatState::Missing => Err(format!("{}: {}", MetaFormatState::Missing.describe(), root.display())),
        MetaFormatState::TooNew => Err("工作区格式版本高于当前程序支持的版本，请升级程序后再操作".into()),
        MetaFormatState::Corrupt => Err(format!("{}，本次未改动索引", MetaFormatState::Corrupt.describe())),
    }
}

fn find_local(conn: &Connection, kind: &str, uid: &str) -> Option<i64> {
    store::lookup_by_uid(conn, kind, uid)
}

/// 按 uid 查已有本地 id：不存在则返回 None 由调用方插入新行。
struct Upserter<'a> {
    conn: &'a Connection,
    ws_id: i64,
}

impl<'a> Upserter<'a> {
    fn touch(&self, kind: &str, id: i64, uid: &str, rel: &str, root: &Path) {
        let mtime = workspace::mtime_millis(&root.join(rel));
        store::register_file(self.conn, kind, id, uid, self.ws_id, rel, mtime);
    }
}

fn upsert_env(conn: &Connection, ups: &Upserter, root: &Path, rel: &str, file: &FileEnv) -> Result<i64, String> {
    let existing = find_local(conn, KIND_ENV, &file.uid);
    // 索引只保存剥离后的定义；凭据值保留在本地加密覆盖，由读取路径水合
    let vars_json = serde_json::to_string(&file.vars).map_err(wrap)?;
    let name = file.name.trim().to_string();
    let name = if name.is_empty() { "未命名环境".to_string() } else { name };
    let mut final_name = name.clone();
    let mut bump = 2;
    while let Some(other) = conn
        .query_row(
            "SELECT id FROM environments WHERE workspace_id = ?1 AND name = ?2",
            params![ups.ws_id, final_name],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(wrap)?
    {
        if Some(other) == existing {
            break;
        }
        final_name = format!("{name} ~{bump}");
        bump += 1;
    }
    let t = now();
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE environments SET workspace_id = ?1, name = ?2, vars = ?3, updated_at = ?4 WHERE id = ?5",
                params![ups.ws_id, final_name, vars_json, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO environments (workspace_id, name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![ups.ws_id, final_name, vars_json, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_ENV, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_project(conn: &Connection, ups: &Upserter, root: &Path, dir_name: &str, file: &FileProject, rel: &str) -> Result<i64, String> {
    let existing = find_local(conn, KIND_PROJECT, &file.uid);
    let t = now();
    // 统一参数中的认证字段只进加密覆盖：旧版本文件若含明文字段，在此迁移并把文件改写为剥离形态
    let (stored_shared, own_secrets) = crate::vault::strip_shared(&file.shared);
    if !own_secrets.is_empty() && crate::vault::workspace_uid(conn, ups.ws_id).is_some() {
        if let Ok(merged) = crate::vault::read_items(conn, ups.ws_id, &file.uid) {
            let mut merged = merged;
            for (k, v) in &own_secrets {
                merged.insert(k.clone(), v.clone());
            }
            let _ = crate::vault::write_items(conn, ups.ws_id, &file.uid, &merged);
            let mut clean = file.clone();
            clean.shared = stored_shared.clone();
            if let Ok(content) = crate::workspace::to_canonical_json(&clean) {
                let _ = crate::workspace::atomic_write(&root.join(rel), content.as_bytes());
            }
        }
    }
    let shared = serde_json::to_string(&stored_shared).map_err(wrap)?;
    let name = if file.name.trim().is_empty() { "未命名项目".to_string() } else { file.name.trim().to_string() };
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE projects SET name = ?1, description = ?2, shared = ?3, workspace_id = ?4, dir_name = ?5, updated_at = ?6 WHERE id = ?7",
                params![name, file.description, shared, ups.ws_id, dir_name, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO projects (name, description, shared, workspace_id, dir_name, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![name, file.description, shared, ups.ws_id, dir_name, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_PROJECT, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_folder(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, parent_id: i64, rel_dir: &str, file: &FileFolder) -> Result<i64, String> {
    let existing = find_local(conn, KIND_FOLDER, &file.uid);
    let t = now();
    // 同项目：旧版本文件里统一参数的认证明文迁移到加密覆盖并回写剥离后的文件
    let rel_path = format!("{rel_dir}/folder.json");
    let (stored_shared, own_secrets) = crate::vault::strip_shared(&file.shared);
    if !own_secrets.is_empty() && crate::vault::workspace_uid(conn, ups.ws_id).is_some() {
        if let Ok(items) = crate::vault::read_items(conn, ups.ws_id, &file.uid) {
            let mut merged = items;
            for (k, v) in &own_secrets {
                merged.insert(k.clone(), v.clone());
            }
            let _ = crate::vault::write_items(conn, ups.ws_id, &file.uid, &merged);
            let mut clean = file.clone();
            clean.shared = stored_shared.clone();
            if let Ok(content) = crate::workspace::to_canonical_json(&clean) {
                let _ = crate::workspace::atomic_write(&root.join(&rel_path), content.as_bytes());
            }
        }
    }
    let shared = serde_json::to_string(&stored_shared).map_err(wrap)?;
    let name = if file.name.trim().is_empty() { "未命名目录".to_string() } else { file.name.trim().to_string() };
    let color = crate::model::normalize_folder_color(&file.color);
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE folders SET project_id = ?1, parent_id = ?2, name = ?3, sort_order = ?4, color = ?5, shared = ?6, updated_at = ?7 WHERE id = ?8",
                params![project_id, parent_id, name, file.sort_order, color, shared, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO folders (project_id, parent_id, name, sort_order, color, shared, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![project_id, parent_id, name, file.sort_order, color, shared, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_FOLDER, id, &file.uid, &rel_path, root);
    Ok(id)
}

fn upsert_api(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, folder_id: i64, rel: &str, file: &FileApi) -> Result<i64, String> {
    let existing = find_local(conn, KIND_API, &file.uid);
    // 索引只保存剥离后的定义；凭据值保留在本地加密覆盖，由读取路径水合
    let spec_json = serde_json::to_string(&file.spec).map_err(wrap)?;
    let status = if file.status.trim().is_empty() { "developing".to_string() } else { file.status.clone() };
    let name = if file.name.trim().is_empty() { "未命名接口".to_string() } else { file.name.trim().to_string() };
    let t = now();
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE apis SET project_id = ?1, folder_id = ?2, name = ?3, description = ?4, status = ?5, sort_order = ?6, spec = ?7, updated_at = ?8 WHERE id = ?9",
                params![project_id, folder_id, name, file.description, status, file.sort_order, spec_json, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO apis (project_id, folder_id, name, description, status, sort_order, spec, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![project_id, folder_id, name, file.description, status, file.sort_order, spec_json, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_API, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_mock(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, rel: &str, file: &FileMock) -> Result<i64, String> {
    let existing = find_local(conn, KIND_MOCK, &file.uid);
    let t = now();
    let headers = serde_json::to_string(&file.headers).map_err(wrap)?;
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE mock_rules SET project_id = ?1, name = ?2, method = ?3, path = ?4, status_code = ?5, headers = ?6, body = ?7, delay_ms = ?8, enabled = ?9, updated_at = ?10 WHERE id = ?11",
                params![project_id, file.name, file.method, file.path, file.status_code, headers, file.body, file.delay_ms as i64, file.enabled as i64, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO mock_rules (project_id, name, method, path, status_code, headers, body, delay_ms, enabled, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![project_id, file.name, file.method, file.path, file.status_code, headers, file.body, file.delay_ms as i64, file.enabled as i64, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_MOCK, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_case(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, rel: &str, file: &FileCase) -> Result<i64, String> {
    let existing = find_local(conn, KIND_CASE, &file.uid);
    let api_id = find_local(conn, KIND_API, &file.api_uid).unwrap_or(0);
    let env_id = find_local(conn, KIND_ENV, &file.env_uid).unwrap_or(0);
    let assertions = serde_json::to_string(&file.assertions).map_err(wrap)?;
    let t = now();
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE test_cases SET project_id = ?1, name = ?2, api_id = ?3, env_id = ?4, assertions = ?5, enabled = ?6, updated_at = ?7 WHERE id = ?8",
                params![project_id, file.name, api_id, env_id, assertions, file.enabled as i64, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO test_cases (project_id, name, api_id, env_id, assertions, enabled, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![project_id, file.name, api_id, env_id, assertions, file.enabled as i64, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_CASE, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_suite(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, rel: &str, file: &FileSuite) -> Result<i64, String> {
    let existing = find_local(conn, KIND_SUITE, &file.uid);
    let case_ids: Vec<i64> = file.case_uids.iter().filter_map(|u| find_local(conn, KIND_CASE, u)).collect();
    let case_json = serde_json::to_string(&case_ids).map_err(wrap)?;
    let t = now();
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE test_suites SET project_id = ?1, name = ?2, case_ids = ?3, updated_at = ?4 WHERE id = ?5",
                params![project_id, file.name, case_json, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO test_suites (project_id, name, case_ids, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![project_id, file.name, case_json, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_SUITE, id, &file.uid, rel, root);
    Ok(id)
}

fn upsert_flow(conn: &Connection, ups: &Upserter, root: &Path, project_id: i64, rel: &str, file: &FileFlow) -> Result<i64, String> {
    let existing = find_local(conn, KIND_FLOW, &file.uid);
    let steps: Vec<FlowStep> = file
        .steps
        .iter()
        .map(|s| FlowStep {
            id: s.id.clone(),
            name: s.name.clone(),
            api_id: find_local(conn, KIND_API, &s.api_uid).unwrap_or(0),
            enabled: s.enabled,
            extract: s.extract.iter().map(|e| ExtractRule { var_name: e.var_name.clone(), source: e.source.clone(), expression: e.expression.clone() }).collect(),
            assertions: s.assertions.iter().map(|a| Assertion { name: a.name.clone(), source: a.source.clone(), target: a.target.clone(), operator: a.operator.clone(), value: a.value.clone(), enabled: a.enabled }).collect(),
        })
        .collect();
    let steps_json = serde_json::to_string(&steps).map_err(wrap)?;
    let t = now();
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE flows SET project_id = ?1, name = ?2, description = ?3, steps = ?4, updated_at = ?5 WHERE id = ?6",
                params![project_id, file.name, file.description, steps_json, t, id],
            )
            .map_err(wrap)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO flows (project_id, name, description, steps, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![project_id, file.name, file.description, steps_json, t, t],
            )
            .map_err(wrap)?;
            conn.last_insert_rowid()
        }
    };
    ups.touch(KIND_FLOW, id, &file.uid, rel, root);
    Ok(id)
}

fn list_json_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("json") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default()
}

/// 全量重建某工作区的索引。
pub fn reindex_workspace(conn: &Connection, ws_id: i64) -> Result<IndexSummary, String> {
    let root = ws_root(conn, ws_id)?;
    reindex_at(conn, ws_id, &root, true)
}

/// 无界面执行器专用：把工作区文件解析进内存数据库，不落盘、不获取 write.lock、不做凭据迁移回写。
/// 工作区行 uid 置空使 vault 的读写路径全部短路，保证运行期间不创建或写入
/// local-secrets、SQLite 数据库文件与 write.lock 三者中的任何一个。
/// 返回（内存连接、工作区行 id、索引摘要），调用方随后用 `verify_workspace` 做引用一致性校验。
pub fn build_in_memory(root: &Path) -> Result<(Connection, i64, IndexSummary), String> {
    if !root.is_dir() {
        return Err(format!("工作区目录不存在: {}", root.display()));
    }
    ensure_meta_supported(root)?;
    let conn = db::init_memory().map_err(wrap)?;
    conn.execute(
        "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at) VALUES ('', 'headless', ?1, '', '', '', '', ?2)",
        params![root.to_string_lossy(), now()],
    )
    .map_err(wrap)?;
    let ws_id = conn.last_insert_rowid();
    let summary = reindex_at(&conn, ws_id, root, false)?;
    Ok((conn, ws_id, summary))
}

fn reindex_at(conn: &Connection, ws_id: i64, root: &Path, with_lock: bool) -> Result<IndexSummary, String> {
    if !root.is_dir() {
        return Err(format!("工作区目录不存在: {}", root.display()));
    }
    ensure_meta_supported(root)?;
    let _lock = if with_lock { Some(WriteLock::acquire(conn, ws_id)?) } else { None };
    let root = root.to_path_buf();
    let merging = root.join(".git").join("MERGE_HEAD").exists();
    let ups = Upserter { conn, ws_id };
    let mut summary = IndexSummary::default();
    let mut seen: HashMap<&'static str, HashSet<String>> = HashMap::new();
    let mut seen_ids: HashMap<&'static str, Vec<i64>> = HashMap::new();

    let mut seen_uid = |kind: &'static str, uid: &str| {
        seen.entry(kind).or_default().insert(uid.to_string());
    };

    // 环境
    for path in list_json_files(&root.join("environments")) {
        let rel = rel_of(&root, &path);
        match read_json::<FileEnv>(&path) {
            Ok(file) => {
                if file.uid.is_empty() {
                    summary.skipped_files.push(rel);
                    continue;
                }
                if let Ok(id) = upsert_env(conn, &ups, &root, &rel, &file) {
                    seen_uid(KIND_ENV, &file.uid);
                    seen_ids.entry(KIND_ENV).or_default().push(id);
                    summary.environments += 1;
                }
            }
            Err(_) => summary.skipped_files.push(rel),
        }
    }

    // 项目树
    let projects_dir = root.join("projects");
    let mut project_dirs: Vec<PathBuf> = std::fs::read_dir(&projects_dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    project_dirs.sort();
    for pdir in project_dirs {
        let meta_path = pdir.join("project.json");
        let dir_name = pdir.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let Ok(file) = read_json::<FileProject>(&meta_path) else {
            summary.skipped_files.push(rel_of(&root, &meta_path));
            continue;
        };
        if file.uid.is_empty() {
            summary.skipped_files.push(rel_of(&root, &meta_path));
            continue;
        }
        let project_id = match upsert_project(conn, &ups, &root, &dir_name, &file, &rel_of(&root, &meta_path)) {
            Ok(id) => id,
            Err(_) => continue,
        };
        seen_uid(KIND_PROJECT, &file.uid);
        seen_ids.entry(KIND_PROJECT).or_default().push(project_id);
        summary.projects += 1;

        // APIs 与目录树
        walk_apis(conn, &ups, &root, project_id, &pdir.join("apis"), 0, &mut summary, &mut seen_uid, &mut seen_ids);

        // Mock
        let mocks = pdir.join("mock");
        for path in list_json_files(&mocks) {
            let rel = rel_of(&root, &path);
            match read_json::<FileMock>(&path) {
                Ok(file) if !file.uid.is_empty() => {
                    if let Ok(id) = upsert_mock(conn, &ups, &root, project_id, &rel, &file) {
                        seen_uid(KIND_MOCK, &file.uid);
                        seen_ids.entry(KIND_MOCK).or_default().push(id);
                        summary.mock_rules += 1;
                    }
                }
                _ => summary.skipped_files.push(rel),
            }
        }
        // 用例
        for path in list_json_files(&pdir.join("tests").join("cases")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileCase>(&path) {
                Ok(file) if !file.uid.is_empty() => {
                    if let Ok(id) = upsert_case(conn, &ups, &root, project_id, &rel, &file) {
                        seen_uid(KIND_CASE, &file.uid);
                        seen_ids.entry(KIND_CASE).or_default().push(id);
                        summary.test_cases += 1;
                    }
                }
                _ => summary.skipped_files.push(rel),
            }
        }
        // 用例集（依赖用例已入索引）
        for path in list_json_files(&pdir.join("tests").join("suites")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileSuite>(&path) {
                Ok(file) if !file.uid.is_empty() => {
                    if let Ok(id) = upsert_suite(conn, &ups, &root, project_id, &rel, &file) {
                        seen_uid(KIND_SUITE, &file.uid);
                        seen_ids.entry(KIND_SUITE).or_default().push(id);
                        summary.test_suites += 1;
                    }
                }
                _ => summary.skipped_files.push(rel),
            }
        }
        // 流程
        for path in list_json_files(&pdir.join("flows")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileFlow>(&path) {
                Ok(file) if !file.uid.is_empty() => {
                    if let Ok(id) = upsert_flow(conn, &ups, &root, project_id, &rel, &file) {
                        seen_uid(KIND_FLOW, &file.uid);
                        seen_ids.entry(KIND_FLOW).or_default().push(id);
                        summary.flows += 1;
                    }
                }
                _ => summary.skipped_files.push(rel),
            }
        }
    }

    // 删除判定：合并中或存在无法解析的文件时跳过，避免把用户数据当成已删除清掉
    if !merging && summary.skipped_files.is_empty() {
        prune_missing(conn, ws_id, &seen_ids)?;
    }

    conn.execute("UPDATE workspaces SET last_index_at = ?1 WHERE id = ?2", params![now(), ws_id]).map_err(wrap)?;
    summary.skipped_files.sort();
    let sig = file_signature(&root);
    let _ = conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![format!("ws_sig_{ws_id}"), sig],
    );
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn walk_apis(
    conn: &Connection,
    ups: &Upserter,
    root: &Path,
    project_id: i64,
    dir: &Path,
    parent_folder_id: i64,
    summary: &mut IndexSummary,
    seen_uid: &mut impl FnMut(&'static str, &str),
    seen_ids: &mut HashMap<&'static str, Vec<i64>>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            let rel_dir = rel_of(root, &path);
            let folder_file = path.join("folder.json");
            let mut folder_id = parent_folder_id;
            if folder_file.is_file() {
                match read_json::<FileFolder>(&folder_file) {
                    Ok(file) if !file.uid.is_empty() => {
                        if let Ok(id) = upsert_folder(conn, ups, root, project_id, parent_folder_id, &rel_dir, &file) {
                            seen_uid(KIND_FOLDER, &file.uid);
                            seen_ids.entry(KIND_FOLDER).or_default().push(id);
                            summary.folders += 1;
                            folder_id = id;
                        }
                    }
                    _ => summary.skipped_files.push(rel_of(root, &folder_file)),
                }
            }
            walk_apis(conn, ups, root, project_id, &path, folder_id, summary, seen_uid, seen_ids);
        } else if path.extension().and_then(|s| s.to_str()) == Some("json")
            && path.file_name().and_then(|s| s.to_str()) != Some("folder.json")
        {
            let rel = rel_of(root, &path);
            match read_json::<FileApi>(&path) {
                Ok(file) if !file.uid.is_empty() => {
                    if let Ok(id) = upsert_api(conn, ups, root, project_id, parent_folder_id, &rel, &file) {
                        seen_uid(KIND_API, &file.uid);
                        seen_ids.entry(KIND_API).or_default().push(id);
                        summary.apis += 1;
                    }
                }
                _ => summary.skipped_files.push(rel),
            }
        }
    }
}

fn prune_missing(conn: &Connection, ws_id: i64, seen_ids: &HashMap<&'static str, Vec<i64>>) -> Result<(), String> {
    let tables = [
        (KIND_ENV, "environments"),
        (KIND_PROJECT, "projects"),
        (KIND_FOLDER, "folders"),
    ];
    for (kind, table) in tables {
        let keep = seen_ids.get(kind).cloned().unwrap_or_default();
        let rows: Vec<(i64, String)> = conn
            .prepare("SELECT local_id, uid FROM entity_uids WHERE workspace_id = ?1 AND kind = ?2")
            .and_then(|mut st| st.query_map(params![ws_id, kind], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(wrap)?;
        for (id, _uid) in rows {
            if !keep.contains(&id) {
                if kind == KIND_PROJECT {
                    // 项目被移除：清掉其下索引行
                    conn.execute("DELETE FROM apis WHERE project_id = ?1", params![id]).map_err(wrap)?;
                    conn.execute("DELETE FROM folders WHERE project_id = ?1", params![id]).map_err(wrap)?;
                    conn.execute("DELETE FROM mock_rules WHERE project_id = ?1", params![id]).map_err(wrap)?;
                    conn.execute("DELETE FROM test_cases WHERE project_id = ?1", params![id]).map_err(wrap)?;
                    conn.execute("DELETE FROM test_suites WHERE project_id = ?1", params![id]).map_err(wrap)?;
                    conn.execute("DELETE FROM flows WHERE project_id = ?1", params![id]).map_err(wrap)?;
                }
                conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), params![id]).map_err(wrap)?;
                conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![kind, id]).map_err(wrap)?;
            }
        }
    }
    // 项目内实体
    for (kind, table) in [
        (KIND_FOLDER, "folders"),
        (KIND_API, "apis"),
        (KIND_MOCK, "mock_rules"),
        (KIND_CASE, "test_cases"),
        (KIND_SUITE, "test_suites"),
        (KIND_FLOW, "flows"),
    ] {
        let keep = seen_ids.get(kind).cloned().unwrap_or_default();
        let rows: Vec<i64> = conn
            .prepare("SELECT local_id FROM entity_uids WHERE workspace_id = ?1 AND kind = ?2")
            .and_then(|mut st| st.query_map(params![ws_id, kind], |r| r.get(0))?.collect())
            .map_err(wrap)?;
        for id in rows {
            if !keep.contains(&id) {
                conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), params![id]).map_err(wrap)?;
                conn.execute("DELETE FROM entity_uids WHERE kind = ?1 AND local_id = ?2", params![kind, id]).map_err(wrap)?;
            }
        }
    }
    // 清掉没有映射记录的孤儿行（仅限本工作区环境）
    let _ = conn.execute(
        "DELETE FROM environments WHERE workspace_id = ?1 AND id NOT IN (SELECT local_id FROM entity_uids WHERE kind = 'env')",
        params![ws_id],
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 外部变化探测：文件签名
// ---------------------------------------------------------------------------

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn collect_managed_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.join(".git").exists() {
                continue;
            }
            collect_managed_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("json") || p.file_name().and_then(|s| s.to_str()) == Some("README.md") {
            out.push(p);
        }
    }
}

fn file_signature(root: &Path) -> String {
    let mut files = Vec::new();
    for name in ["projects", "environments"] {
        collect_managed_files(&root.join(name), &mut files);
    }
    let meta = root.join("apistudio.workspace.json");
    if meta.is_file() {
        files.push(meta);
    }
    files.sort();
    let mut buf = String::new();
    for p in files {
        let rel = rel_of(root, &p);
        let meta = std::fs::metadata(&p).ok();
        let mtime = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
        let size = meta.map(|m| m.len()).unwrap_or(0);
        buf.push_str(&format!("{rel}|{mtime}|{size}\n"));
    }
    format!("{:016x}", fnv1a(&buf))
}

/// 自上次索引以来工作区文件是否发生变化（mtime/文件集合签名对比）。
pub fn poll_changed(conn: &Connection, ws_id: i64) -> Result<bool, String> {
    let root = ws_root(conn, ws_id)?;
    let current = file_signature(&root);
    let saved: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", params![format!("ws_sig_{ws_id}")], |r| r.get(0))
        .optional()
        .map_err(wrap)?;
    Ok(saved.as_deref() != Some(current.as_str()))
}

// ---------------------------------------------------------------------------
// 引用一致性校验（提交前阻断与「校验工作区」共用）
// ---------------------------------------------------------------------------

pub fn verify_workspace(conn: &Connection, ws_id: i64) -> Result<VerifyReport, String> {
    let root = ws_root(conn, ws_id)?;
    let state = if root.is_dir() { meta_format_state(&root) } else { MetaFormatState::Missing };
    let mut report = VerifyReport { format_ok: state == MetaFormatState::Ok, format_state: state, ..Default::default() };
    if !root.is_dir() {
        return Ok(report);
    }
    let _ = conn;
    let mut api_uids: HashSet<String> = HashSet::new();
    let mut env_uids: HashSet<String> = HashSet::new();
    let mut case_uids: HashSet<String> = HashSet::new();

    for path in list_json_files(&root.join("environments")) {
        match read_json::<FileEnv>(&path) {
            Ok(f) => {
                env_uids.insert(f.uid);
            }
            Err(_) => report.invalid_files.push(rel_of(&root, &path)),
        }
    }
    let projects_dir = root.join("projects");
    let mut pd: Vec<PathBuf> = std::fs::read_dir(&projects_dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    pd.sort();
    for pdir in pd {
        // 项目、目录、接口
        let meta_path = pdir.join("project.json");
        if read_json::<FileProject>(&meta_path).is_err() {
            report.invalid_files.push(rel_of(&root, &meta_path));
        }
        collect_apis(&root, &pdir.join("apis"), &mut api_uids, &mut report.invalid_files);
        for path in list_json_files(&pdir.join("tests").join("cases")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileCase>(&path) {
                Ok(f) => {
                    case_uids.insert(f.uid.clone());
                    if !f.api_uid.is_empty() && !api_uids.contains(&f.api_uid) {
                        report.dangling.push(DanglingRef { file: rel.clone(), kind: "api_uid".into(), detail: format!("引用的接口 {}({}) 不存在", f.api_uid, f.name) });
                    }
                    if !f.env_uid.is_empty() && !env_uids.contains(&f.env_uid) {
                        report.dangling.push(DanglingRef { file: rel.clone(), kind: "env_uid".into(), detail: format!("引用的环境 {}({}) 不存在", f.env_uid, f.name) });
                    }
                }
                Err(_) => report.invalid_files.push(rel),
            }
        }
        for path in list_json_files(&pdir.join("mock")) {
            if read_json::<FileMock>(&path).is_err() {
                report.invalid_files.push(rel_of(&root, &path));
            }
        }
        for path in list_json_files(&pdir.join("flows")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileFlow>(&path) {
                Ok(f) => {
                    for (i, st) in f.steps.iter().enumerate() {
                        if !st.api_uid.is_empty() && !api_uids.contains(&st.api_uid) {
                            report.dangling.push(DanglingRef { file: rel.clone(), kind: "api_uid".into(), detail: format!("流程「{}」第 {} 步引用的接口 {}（{}）不存在", f.name, i + 1, st.api_uid, st.name) });
                        }
                    }
                }
                Err(_) => report.invalid_files.push(rel),
            }
        }
    }
    // 用例集在用例扫描完之后校验
    let mut pd2: Vec<PathBuf> = std::fs::read_dir(&projects_dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    pd2.sort();
    for pdir in pd2 {
        for path in list_json_files(&pdir.join("tests").join("suites")) {
            let rel = rel_of(&root, &path);
            match read_json::<FileSuite>(&path) {
                Ok(f) => {
                    for uid in &f.case_uids {
                        if !case_uids.contains(uid) {
                            report.dangling.push(DanglingRef { file: rel.clone(), kind: "case_uids".into(), detail: format!("用例集「{}」引用的用例 {} 不存在", f.name, uid) });
                        }
                    }
                }
                Err(_) => report.invalid_files.push(rel),
            }
        }
    }
    report.invalid_files.sort();
    report.invalid_files.dedup();
    Ok(report)
}

fn collect_apis(root: &Path, dir: &Path, api_uids: &mut HashSet<String>, invalid: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            let ff = path.join("folder.json");
            if ff.is_file() && read_json::<FileFolder>(&ff).is_err() {
                invalid.push(rel_of(root, &ff));
            }
            collect_apis(root, &path, api_uids, invalid);
        } else if path.extension().and_then(|s| s.to_str()) == Some("json") && path.file_name().and_then(|s| s.to_str()) != Some("folder.json") {
            match read_json::<FileApi>(&path) {
                Ok(f) => {
                    api_uids.insert(f.uid);
                }
                Err(_) => invalid.push(rel_of(root, &path)),
            }
        }
    }
}

/// 供单元测试用：把字符串解析成 Typed 值，忽略未知字段。
#[allow(dead_code)]
pub fn parse_value(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod meta_format_tests {
    use super::*;
    use serde_json::json;

    fn write_meta(dir: &std::path::Path, text: &str) {
        std::fs::write(dir.join(workspace::WORKSPACE_FILE), text).unwrap();
    }

    #[test]
    fn meta_format_state_distinguishes_missing_too_new_corrupt_and_ok() {
        let dir = tempfile::tempdir().unwrap();
        // 缺失：目录里没有元信息文件
        assert_eq!(meta_format_state(dir.path()), MetaFormatState::Missing);
        // 正常：版本等于当前支持版本
        write_meta(dir.path(), &serde_json::to_string(&json!({ "format_version": FORMAT_VERSION, "name": "ws" })).unwrap());
        assert_eq!(meta_format_state(dir.path()), MetaFormatState::Ok);
        // 过高：版本号超出支持范围
        write_meta(dir.path(), r#"{"format_version":999,"name":"ws"}"#);
        assert_eq!(meta_format_state(dir.path()), MetaFormatState::TooNew);
        // 损坏：无法解析
        write_meta(dir.path(), "{ broken");
        assert_eq!(meta_format_state(dir.path()), MetaFormatState::Corrupt);
        assert!(!meta_format_ok(dir.path()));
    }
}
