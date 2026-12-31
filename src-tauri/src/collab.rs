//! 本地文件级协作：分享包导出、合并预览与执行。
//!
//! 分享包是一个带元信息与校验和的 JSON 文件，包含项目、目录、接口、环境、Mock 规则、
//! 测试用例 / 用例集、流程与最近变更记录，便于通过文件或 Git 在团队内流转。

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::db;
use crate::docs::folder_path;
use crate::model::*;

pub const SHARE_FORMAT: &str = "qingqiuhu-apistudio-share";
const SHARE_VERSION: u32 = 1;
const CHANGELOG_IN_SHARE: i64 = 50;

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn parse_list<T: DeserializeOwned>(value: &Value, key: &str) -> Vec<T> {
    value[key]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| serde_json::from_value::<T>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

struct ShareData {
    project_name: String,
    exported_at: String,
    exported_by: String,
    checksum_ok: bool,
    folders: Vec<Folder>,
    apis: Vec<ApiDoc>,
    envs: Vec<Environment>,
    mock_rules: Vec<MockRule>,
    test_cases: Vec<TestCase>,
    test_suites: Vec<TestSuite>,
    flows: Vec<Flow>,
}

fn parse_share(content: &str) -> Result<ShareData, String> {
    let value: Value = serde_json::from_str(content).map_err(|e| format!("内容不是合法 JSON: {e}"))?;
    let format = value["format"].as_str().unwrap_or("");
    if format != SHARE_FORMAT {
        return Err(format!(
            "不是青丘湖 ApiStudio 分享包（format 应为 {SHARE_FORMAT}，实际为 \"{format}\"）"
        ));
    }
    let stored = value["checksum"].as_str().unwrap_or("").to_string();
    let mut clone = value.clone();
    if let Some(obj) = clone.as_object_mut() {
        obj.remove("checksum");
    }
    let computed = fnv1a_hex(&serde_json::to_string(&clone).map_err(|e| e.to_string())?);
    let checksum_ok = stored == format!("fnv1a:{computed}");
    Ok(ShareData {
        project_name: value["project"]["name"].as_str().unwrap_or("").to_string(),
        exported_at: value["exported_at"].as_str().unwrap_or("").to_string(),
        exported_by: value["exported_by"].as_str().unwrap_or("").to_string(),
        checksum_ok,
        folders: parse_list(&value, "folders"),
        apis: parse_list(&value, "apis"),
        envs: parse_list(&value, "environments"),
        mock_rules: parse_list(&value, "mock_rules"),
        test_cases: parse_list(&value, "test_cases"),
        test_suites: parse_list(&value, "test_suites"),
        flows: parse_list(&value, "flows"),
    })
}

/// 导出分享包（JSON 文本）。
pub fn export_share(conn: &Connection, project_id: i64) -> Result<String, String> {
    let project = db::get_project(conn, project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;
    let folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    let settings = db::get_settings(conn).map_err(|e| e.to_string())?;
    let mock_rules = db::list_mock_rules(conn, project_id).map_err(|e| e.to_string())?;
    let test_cases = db::list_test_cases(conn, project_id).map_err(|e| e.to_string())?;
    let test_suites = db::list_test_suites(conn, project_id).map_err(|e| e.to_string())?;
    let flows = db::list_flows(conn, project_id).map_err(|e| e.to_string())?;
    // 环境是全局的：分享包只带该项目用例引用的环境与当前激活环境，避免把无关项目的变量带出去
    let referenced_envs: HashSet<i64> = test_cases.iter().map(|c| c.env_id).filter(|id| *id != 0).collect();
    let envs: Vec<Environment> = db::list_environments(conn)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|e| e.id == settings.active_env_id || referenced_envs.contains(&e.id))
        .collect();
    let changelog = db::list_changelog(conn, project_id, CHANGELOG_IN_SHARE).map_err(|e| e.to_string())?;
    let mut body = json!({
        "format": SHARE_FORMAT,
        "version": SHARE_VERSION,
        "exported_at": db::now(),
        "exported_by": db::actor_name(),
        "app_version": env!("CARGO_PKG_VERSION"),
        "project": { "name": project.name, "description": project.description },
        "folders": folders,
        "apis": apis,
        "environments": envs,
        "mock_rules": mock_rules,
        "test_cases": test_cases,
        "test_suites": test_suites,
        "flows": flows,
        "changelog": changelog,
    });
    let checksum = fnv1a_hex(&serde_json::to_string(&body).map_err(|e| e.to_string())?);
    body["checksum"] = json!(format!("fnv1a:{checksum}"));
    serde_json::to_string_pretty(&body).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 匹配与比较
// ---------------------------------------------------------------------------

fn api_key(a: &ApiDoc) -> String {
    format!(
        "{} {}",
        a.spec.method.trim().to_uppercase(),
        a.spec.url.trim().trim_end_matches('/')
    )
}

fn api_detail(a: &ApiDoc) -> String {
    format!("{} {}", a.spec.method.trim().to_uppercase(), a.spec.url.trim())
}

fn api_same(a: &ApiDoc, b: &ApiDoc) -> bool {
    let normalize = |x: &ApiDoc| {
        let mut c = x.clone();
        c.id = 0;
        c.project_id = 0;
        c.folder_id = 0;
        c.sort_order = 0;
        c.created_at.clear();
        c.updated_at.clear();
        // 旧分享包没有 status 字段，与本地默认状态对齐，避免被误判为冲突
        if c.status.trim().is_empty() {
            c.status = crate::db::API_STATUS_DEFAULT.to_string();
        }
        serde_json::to_string(&c).unwrap_or_default()
    };
    normalize(a) == normalize(b)
}

fn env_same(a: &Environment, b: &Environment) -> bool {
    let normalize = |x: &Environment| {
        let mut c = x.clone();
        c.id = 0;
        c.created_at.clear();
        c.updated_at.clear();
        serde_json::to_string(&c).unwrap_or_default()
    };
    normalize(a) == normalize(b)
}

fn mock_key(r: &MockRule) -> String {
    format!("{} {}", r.method.trim().to_uppercase(), r.path.trim())
}

fn mock_detail(r: &MockRule) -> String {
    format!("{} {}", r.method.trim().to_uppercase(), r.path.trim())
}

fn mock_same(a: &MockRule, b: &MockRule) -> bool {
    let normalize = |x: &MockRule| {
        let mut c = x.clone();
        c.id = 0;
        c.project_id = 0;
        c.created_at.clear();
        c.updated_at.clear();
        serde_json::to_string(&c).unwrap_or_default()
    };
    normalize(a) == normalize(b)
}

fn case_same(a: &TestCase, b: &TestCase) -> bool {
    let normalize = |x: &TestCase| {
        let mut c = x.clone();
        c.id = 0;
        c.project_id = 0;
        c.api_id = 0;
        c.env_id = 0;
        c.created_at.clear();
        c.updated_at.clear();
        serde_json::to_string(&c).unwrap_or_default()
    };
    normalize(a) == normalize(b)
}

fn flow_same(local: &Flow, incoming: &Flow, mapped_steps: &[FlowStep]) -> bool {
    if local.description.trim() != incoming.description.trim() {
        return false;
    }
    let norm = |steps: &[FlowStep]| -> Vec<String> {
        steps
            .iter()
            .map(|s| {
                let mut c = s.clone();
                c.api_id = 0;
                serde_json::to_string(&c).unwrap_or_default()
            })
            .collect()
    };
    norm(&local.steps) == norm(mapped_steps)
}

fn unique_name(existing: &[String], base: &str) -> String {
    let first = format!("{base} (导入)");
    if !existing.iter().any(|n| n == &first) {
        return first;
    }
    for i in 2..1000 {
        let cand = format!("{base} (导入 {i})");
        if !existing.iter().any(|n| n == &cand) {
            return cand;
        }
    }
    format!("{base} (导入 {})", chrono::Local::now().timestamp())
}

fn item(kind: &str, name: &str, detail: &str, status: &str) -> MergeItem {
    MergeItem {
        kind: kind.into(),
        name: name.into(),
        detail: detail.into(),
        status: status.into(),
    }
}

// ---------------------------------------------------------------------------
// 合并预览
// ---------------------------------------------------------------------------

/// 预览合并：不修改数据库，列出每项是新增、冲突还是相同。
pub fn preview_merge(conn: &Connection, project_id: i64, content: &str) -> Result<MergePlan, String> {
    let share = parse_share(content)?;
    db::get_project(conn, project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;

    let mut plan = MergePlan {
        format: SHARE_FORMAT.into(),
        project_name: share.project_name.clone(),
        exported_at: share.exported_at.clone(),
        exported_by: share.exported_by.clone(),
        checksum_ok: share.checksum_ok,
        ..Default::default()
    };

    // 目录：按路径判断是否已存在
    let local_folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let local_paths: HashSet<String> = local_folders
        .iter()
        .map(|f| folder_path(&local_folders, f.id))
        .collect();
    for f in &share.folders {
        let path = folder_path(&share.folders, f.id);
        let status = if local_paths.contains(&path) { "same" } else { "new" };
        plan.items.push(item("folder", &path, "目录", status));
    }

    // 接口：按 方法 + URL 匹配，内容不同视为冲突
    let local_apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    for api in &share.apis {
        let status = match local_apis.iter().find(|l| api_key(l) == api_key(api)) {
            None => "new",
            Some(l) if api_same(l, api) => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("api", &api.name, &api_detail(api), status));
    }

    // 环境：按名称匹配，变量不同视为冲突
    let local_envs = db::list_environments(conn).map_err(|e| e.to_string())?;
    for env in &share.envs {
        if env.name.trim().is_empty() {
            continue;
        }
        let status = match local_envs.iter().find(|l| l.name == env.name) {
            None => "new",
            Some(l) if env_same(l, env) => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("environment", &env.name, &format!("{} 个变量", env.vars.len()), status));
    }

    // Mock 规则：按 方法 + 路径 匹配
    let local_rules = db::list_mock_rules(conn, project_id).map_err(|e| e.to_string())?;
    for rule in &share.mock_rules {
        let status = match local_rules.iter().find(|l| mock_key(l) == mock_key(rule)) {
            None => "new",
            Some(l) if mock_same(l, rule) => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("mock_rule", &rule.name, &mock_detail(rule), status));
    }

    // 测试用例：按名称匹配，断言 / 启用状态不同视为冲突
    let local_cases = db::list_test_cases(conn, project_id).map_err(|e| e.to_string())?;
    for case in &share.test_cases {
        let status = match local_cases.iter().find(|l| l.name == case.name) {
            None => "new",
            Some(l) if case_same(l, case) => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("test_case", &case.name, &format!("{} 条断言", case.assertions.len()), status));
    }

    // 用例集与流程：同名时把来源引用按名称 / 方法 + URL 映射到本地再比较，完全一致算 same
    let local_case_by_name: HashMap<&str, i64> = local_cases.iter().map(|c| (c.name.as_str(), c.id)).collect();
    let local_api_by_key: HashMap<String, i64> = local_apis.iter().map(|a| (api_key(a), a.id)).collect();
    let local_suites = db::list_test_suites(conn, project_id).map_err(|e| e.to_string())?;
    for suite in &share.test_suites {
        let mapped: Vec<i64> = suite
            .case_ids
            .iter()
            .filter_map(|id| share.test_cases.iter().find(|c| c.id == *id))
            .filter_map(|c| local_case_by_name.get(c.name.as_str()).copied())
            .collect();
        let status = match local_suites.iter().find(|l| l.name == suite.name) {
            None => "new",
            Some(l) if l.case_ids == mapped && mapped.len() == suite.case_ids.len() => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("test_suite", &suite.name, &format!("{} 个用例", suite.case_ids.len()), status));
    }
    let local_flows = db::list_flows(conn, project_id).map_err(|e| e.to_string())?;
    for flow in &share.flows {
        let mapped_steps: Vec<FlowStep> = flow
            .steps
            .iter()
            .map(|st| {
                let mut c = st.clone();
                c.api_id = share
                    .apis
                    .iter()
                    .find(|a| a.id == st.api_id)
                    .and_then(|a| local_api_by_key.get(&api_key(a)).copied())
                    .unwrap_or(0);
                c
            })
            .collect();
        let status = match local_flows.iter().find(|l| l.name == flow.name) {
            None => "new",
            Some(l) if flow_same(l, flow, &mapped_steps) => "same",
            Some(_) => "conflict",
        };
        plan.items.push(item("flow", &flow.name, &format!("{} 个步骤", flow.steps.len()), status));
    }

    for it in &plan.items {
        match it.status.as_str() {
            "new" => plan.new_count += 1,
            "conflict" => plan.conflict_count += 1,
            _ => plan.same_count += 1,
        }
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------
// 合并执行
// ---------------------------------------------------------------------------

fn strategy_label(strategy: &str) -> &'static str {
    match strategy {
        "overwrite" => "覆盖本地",
        "rename" => "保留两者",
        _ => "跳过冲突",
    }
}

/// 执行合并：strategy 为 skip（冲突跳过）/ overwrite（来源覆盖本地）/ rename（来源以「(导入)」后缀新增）。
pub fn apply_merge(conn: &Connection, project_id: i64, content: &str, strategy: &str) -> Result<MergeResult, String> {
    if !matches!(strategy, "skip" | "overwrite" | "rename") {
        return Err(format!("不支持的合并策略: {strategy}（可选 skip/overwrite/rename）"));
    }
    let share = parse_share(content)?;
    if !share.checksum_ok {
        return Err("分享包校验和不匹配，内容可能被修改或损坏，已拒绝合并".into());
    }
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| format!("开启事务失败: {e}"))?;
    match apply_merge_tx(&tx, project_id, &share, strategy) {
        Ok(result) => {
            tx.commit().map_err(|e| format!("提交合并失败: {e}"))?;
            Ok(result)
        }
        Err(e) => {
            let _ = tx.rollback();
            Err(e)
        }
    }
}

fn apply_merge_tx(conn: &Connection, project_id: i64, share: &ShareData, strategy: &str) -> Result<MergeResult, String> {
    let project = db::get_project(conn, project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;
    let mut result = MergeResult::default();

    // 1. 目录：按完整路径复用或新建（父目录先处理）
    let mut local_folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let mut path_to_id: HashMap<String, i64> = local_folders
        .iter()
        .map(|f| (folder_path(&local_folders, f.id), f.id))
        .collect();
    let mut folder_map: HashMap<i64, i64> = HashMap::new();
    let mut src_folders: Vec<(usize, i64, String)> = share
        .folders
        .iter()
        .map(|f| {
            let path = folder_path(&share.folders, f.id);
            (path.matches(" / ").count(), f.id, path)
        })
        .collect();
    src_folders.sort_by_key(|(depth, id, _)| (*depth, *id));
    for (_, fid, path) in &src_folders {
        if let Some(id) = path_to_id.get(path) {
            folder_map.insert(*fid, *id);
            continue;
        }
        let Some(src) = share.folders.iter().find(|f| f.id == *fid) else { continue };
        let parent_local = if src.parent_id == 0 {
            0
        } else {
            folder_map.get(&src.parent_id).copied().unwrap_or(0)
        };
        let saved = db::save_folder(
            conn,
            &Folder {
                project_id,
                parent_id: parent_local,
                name: src.name.clone(),
                sort_order: src.sort_order,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        path_to_id.insert(path.clone(), saved.id);
        folder_map.insert(*fid, saved.id);
        local_folders.push(saved);
        result.added += 1;
        result.items.push(item("folder", path, "目录", "added"));
    }

    // 2. 接口：按 方法 + URL 匹配
    let mut local_apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    let mut api_id_map: HashMap<i64, i64> = HashMap::new();
    for src in &share.apis {
        let target_folder = folder_map.get(&src.folder_id).copied().unwrap_or(0);
        let detail = api_detail(src);
        let existing = local_apis.iter().position(|l| api_key(l) == api_key(src));
        match existing {
            None => {
                let mut a = src.clone();
                a.id = 0;
                a.project_id = project_id;
                a.folder_id = target_folder;
                a.created_at.clear();
                a.updated_at.clear();
                let saved = db::save_api(conn, &a).map_err(|e| e.to_string())?;
                api_id_map.insert(src.id, saved.id);
                local_apis.push(saved);
                result.added += 1;
                result.items.push(item("api", &src.name, &detail, "added"));
            }
            Some(idx) if api_same(&local_apis[idx], src) => {
                api_id_map.insert(src.id, local_apis[idx].id);
                result.skipped += 1;
                result.items.push(item("api", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    api_id_map.insert(src.id, local_apis[idx].id);
                    result.skipped += 1;
                    result.items.push(item("api", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut merged = src.clone();
                    merged.id = local_apis[idx].id;
                    merged.project_id = project_id;
                    merged.folder_id = target_folder;
                    merged.created_at = local_apis[idx].created_at.clone();
                    merged.updated_at.clear();
                    let saved = db::save_api(conn, &merged).map_err(|e| e.to_string())?;
                    api_id_map.insert(src.id, saved.id);
                    local_apis[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("api", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_apis.iter().map(|a| a.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let mut a = src.clone();
                    a.id = 0;
                    a.name = new_name.clone();
                    a.project_id = project_id;
                    a.folder_id = target_folder;
                    a.created_at.clear();
                    a.updated_at.clear();
                    let saved = db::save_api(conn, &a).map_err(|e| e.to_string())?;
                    api_id_map.insert(src.id, saved.id);
                    local_apis.push(saved);
                    result.renamed += 1;
                    result.items.push(item("api", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    // 3. 环境：按名称匹配，新建直接写表避免嵌套事务
    let mut local_envs = db::list_environments(conn).map_err(|e| e.to_string())?;
    let mut env_name_map: HashMap<String, i64> = local_envs.iter().map(|e| (e.name.clone(), e.id)).collect();
    for src in &share.envs {
        if src.name.trim().is_empty() {
            continue;
        }
        let detail = format!("{} 个变量", src.vars.len());
        let existing = local_envs.iter().position(|l| l.name == src.name);
        match existing {
            None => {
                let t = db::now();
                conn.execute(
                    "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![
                        src.name.trim(),
                        serde_json::to_string(&src.vars).unwrap_or_else(|_| "[]".into()),
                        t,
                        t
                    ],
                )
                .map_err(|e| e.to_string())?;
                let id = conn.last_insert_rowid();
                let mut e = src.clone();
                e.id = id;
                e.name = src.name.trim().to_string();
                local_envs.push(e);
                env_name_map.insert(src.name.trim().to_string(), id);
                result.added += 1;
                result.items.push(item("environment", &src.name, &detail, "added"));
            }
            Some(idx) if env_same(&local_envs[idx], src) => {
                result.skipped += 1;
                result.items.push(item("environment", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    result.skipped += 1;
                    result.items.push(item("environment", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut merged = src.clone();
                    merged.id = local_envs[idx].id;
                    merged.created_at = local_envs[idx].created_at.clone();
                    let saved = db::save_environment(conn, &merged).map_err(|e| e.to_string())?;
                    local_envs[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("environment", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_envs.iter().map(|e| e.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let t = db::now();
                    conn.execute(
                        "INSERT INTO environments (name, vars, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
                        rusqlite::params![
                            new_name,
                            serde_json::to_string(&src.vars).unwrap_or_else(|_| "[]".into()),
                            t,
                            t
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    let id = conn.last_insert_rowid();
                    let mut e = src.clone();
                    e.id = id;
                    e.name = new_name.clone();
                    local_envs.push(e);
                    env_name_map.insert(new_name.clone(), id);
                    result.renamed += 1;
                    result.items.push(item("environment", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    // 4. Mock 规则：按 方法 + 路径 匹配
    let mut local_rules = db::list_mock_rules(conn, project_id).map_err(|e| e.to_string())?;
    for src in &share.mock_rules {
        let detail = mock_detail(src);
        let existing = local_rules.iter().position(|l| mock_key(l) == mock_key(src));
        match existing {
            None => {
                let mut r = src.clone();
                r.id = 0;
                r.project_id = project_id;
                r.created_at.clear();
                r.updated_at.clear();
                let saved = db::save_mock_rule(conn, &r).map_err(|e| e.to_string())?;
                local_rules.push(saved);
                result.added += 1;
                result.items.push(item("mock_rule", &src.name, &detail, "added"));
            }
            Some(idx) if mock_same(&local_rules[idx], src) => {
                result.skipped += 1;
                result.items.push(item("mock_rule", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    result.skipped += 1;
                    result.items.push(item("mock_rule", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut r = src.clone();
                    r.id = local_rules[idx].id;
                    r.project_id = project_id;
                    r.created_at = local_rules[idx].created_at.clone();
                    r.updated_at.clear();
                    let saved = db::save_mock_rule(conn, &r).map_err(|e| e.to_string())?;
                    local_rules[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("mock_rule", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_rules.iter().map(|r| r.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let mut r = src.clone();
                    r.id = 0;
                    r.name = new_name.clone();
                    r.project_id = project_id;
                    r.created_at.clear();
                    r.updated_at.clear();
                    let saved = db::save_mock_rule(conn, &r).map_err(|e| e.to_string())?;
                    local_rules.push(saved);
                    result.renamed += 1;
                    result.items.push(item("mock_rule", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    // 5. 测试用例：按名称匹配，接口 / 环境引用按映射重指向
    let mut local_cases = db::list_test_cases(conn, project_id).map_err(|e| e.to_string())?;
    let mut case_id_map: HashMap<i64, i64> = HashMap::new();
    for src in &share.test_cases {
        let mapped_api = api_id_map.get(&src.api_id).copied().unwrap_or(0);
        let mapped_env = share
            .envs
            .iter()
            .find(|e| e.id == src.env_id)
            .and_then(|e| env_name_map.get(&e.name).copied())
            .unwrap_or(0);
        let detail = format!("{} 条断言", src.assertions.len());
        let existing = local_cases.iter().position(|l| l.name == src.name);
        match existing {
            None => {
                let mut c = src.clone();
                c.id = 0;
                c.project_id = project_id;
                c.api_id = mapped_api;
                c.env_id = mapped_env;
                c.created_at.clear();
                c.updated_at.clear();
                let saved = db::save_test_case(conn, &c).map_err(|e| e.to_string())?;
                case_id_map.insert(src.id, saved.id);
                local_cases.push(saved);
                result.added += 1;
                result.items.push(item("test_case", &src.name, &detail, "added"));
            }
            Some(idx) if case_same(&local_cases[idx], src) => {
                case_id_map.insert(src.id, local_cases[idx].id);
                result.skipped += 1;
                result.items.push(item("test_case", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    case_id_map.insert(src.id, local_cases[idx].id);
                    result.skipped += 1;
                    result.items.push(item("test_case", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut c = src.clone();
                    c.id = local_cases[idx].id;
                    c.project_id = project_id;
                    c.api_id = mapped_api;
                    c.env_id = mapped_env;
                    c.created_at = local_cases[idx].created_at.clone();
                    c.updated_at.clear();
                    let saved = db::save_test_case(conn, &c).map_err(|e| e.to_string())?;
                    case_id_map.insert(src.id, saved.id);
                    local_cases[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("test_case", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_cases.iter().map(|c| c.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let mut c = src.clone();
                    c.id = 0;
                    c.name = new_name.clone();
                    c.project_id = project_id;
                    c.api_id = mapped_api;
                    c.env_id = mapped_env;
                    c.created_at.clear();
                    c.updated_at.clear();
                    let saved = db::save_test_case(conn, &c).map_err(|e| e.to_string())?;
                    case_id_map.insert(src.id, saved.id);
                    local_cases.push(saved);
                    result.renamed += 1;
                    result.items.push(item("test_case", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    // 6. 用例集：按名称匹配，用例引用按映射重指向
    let mut local_suites = db::list_test_suites(conn, project_id).map_err(|e| e.to_string())?;
    for src in &share.test_suites {
        let mapped_ids: Vec<i64> = src.case_ids.iter().filter_map(|id| case_id_map.get(id).copied()).collect();
        let detail = format!("{} 个用例", mapped_ids.len());
        let existing = local_suites.iter().position(|l| l.name == src.name);
        match existing {
            None => {
                let mut s = src.clone();
                s.id = 0;
                s.project_id = project_id;
                s.case_ids = mapped_ids;
                s.created_at.clear();
                s.updated_at.clear();
                let saved = db::save_test_suite(conn, &s).map_err(|e| e.to_string())?;
                local_suites.push(saved);
                result.added += 1;
                result.items.push(item("test_suite", &src.name, &detail, "added"));
            }
            Some(idx) if local_suites[idx].case_ids == mapped_ids => {
                result.skipped += 1;
                result.items.push(item("test_suite", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    result.skipped += 1;
                    result.items.push(item("test_suite", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut s = src.clone();
                    s.id = local_suites[idx].id;
                    s.project_id = project_id;
                    s.case_ids = mapped_ids;
                    s.created_at = local_suites[idx].created_at.clone();
                    s.updated_at.clear();
                    let saved = db::save_test_suite(conn, &s).map_err(|e| e.to_string())?;
                    local_suites[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("test_suite", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_suites.iter().map(|s| s.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let mut s = src.clone();
                    s.id = 0;
                    s.name = new_name.clone();
                    s.project_id = project_id;
                    s.case_ids = mapped_ids;
                    s.created_at.clear();
                    s.updated_at.clear();
                    let saved = db::save_test_suite(conn, &s).map_err(|e| e.to_string())?;
                    local_suites.push(saved);
                    result.renamed += 1;
                    result.items.push(item("test_suite", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    // 7. 流程：按名称匹配，步骤引用的接口按映射重指向
    let mut local_flows = db::list_flows(conn, project_id).map_err(|e| e.to_string())?;
    for src in &share.flows {
        let mut steps = src.steps.clone();
        for st in steps.iter_mut() {
            st.api_id = api_id_map.get(&st.api_id).copied().unwrap_or(0);
        }
        let detail = format!("{} 个步骤", steps.len());
        let existing = local_flows.iter().position(|l| l.name == src.name);
        match existing {
            None => {
                let mut f = src.clone();
                f.id = 0;
                f.project_id = project_id;
                f.steps = steps;
                f.created_at.clear();
                f.updated_at.clear();
                let saved = db::save_flow(conn, &f).map_err(|e| e.to_string())?;
                local_flows.push(saved);
                result.added += 1;
                result.items.push(item("flow", &src.name, &detail, "added"));
            }
            Some(idx) if flow_same(&local_flows[idx], src, &steps) => {
                result.skipped += 1;
                result.items.push(item("flow", &src.name, &detail, "skipped"));
            }
            Some(idx) => match strategy {
                "skip" => {
                    result.skipped += 1;
                    result.items.push(item("flow", &src.name, &detail, "skipped"));
                }
                "overwrite" => {
                    let mut f = src.clone();
                    f.id = local_flows[idx].id;
                    f.project_id = project_id;
                    f.steps = steps;
                    f.created_at = local_flows[idx].created_at.clone();
                    f.updated_at.clear();
                    let saved = db::save_flow(conn, &f).map_err(|e| e.to_string())?;
                    local_flows[idx] = saved;
                    result.updated += 1;
                    result.items.push(item("flow", &src.name, &detail, "updated"));
                }
                _ => {
                    let names: Vec<String> = local_flows.iter().map(|f| f.name.clone()).collect();
                    let new_name = unique_name(&names, &src.name);
                    let mut f = src.clone();
                    f.id = 0;
                    f.name = new_name.clone();
                    f.project_id = project_id;
                    f.steps = steps;
                    f.created_at.clear();
                    f.updated_at.clear();
                    let saved = db::save_flow(conn, &f).map_err(|e| e.to_string())?;
                    local_flows.push(saved);
                    result.renamed += 1;
                    result.items.push(item("flow", &new_name, &detail, "renamed"));
                }
            },
        }
    }

    let summary = format!(
        "合并分享包（策略 {}）：新增 {}，更新 {}，跳过 {}，重命名 {}",
        strategy_label(strategy),
        result.added,
        result.updated,
        result.skipped,
        result.renamed
    );
    db::add_changelog(conn, project_id, "merge", "project", &project.name, &summary).map_err(|e| e.to_string())?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_conn() -> Connection {
        db::init_memory().unwrap()
    }

    fn seed_project(conn: &Connection, name: &str) -> i64 {
        let project = db::save_project(conn, &Project { name: name.into(), description: "协作测试".into(), ..Default::default() }).unwrap();
        let folder = db::save_folder(conn, &Folder { project_id: project.id, name: "用户".into(), ..Default::default() }).unwrap();
        db::save_api(
            conn,
            &ApiDoc {
                project_id: project.id,
                folder_id: folder.id,
                name: "用户列表".into(),
                spec: RequestSpec {
                    method: "GET".into(),
                    url: "{{baseUrl}}/api/users".into(),
                    query: vec![KeyValue::new("page", "1")],
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        db::save_api(
            conn,
            &ApiDoc {
                project_id: project.id,
                name: "创建用户".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "{{baseUrl}}/api/users".into(),
                    body_type: "json".into(),
                    body: r#"{"name":"a"}"#.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let env_name = format!("{name} 环境");
        let env = db::save_environment(conn, &Environment { name: env_name, vars: vec![KeyValue::new("baseUrl", "http://127.0.0.1:3658")], ..Default::default() }).unwrap();
        db::save_mock_rule(
            conn,
            &MockRule { project_id: project.id, name: "用户列表".into(), method: "GET".into(), path: "/api/users".into(), status_code: 200, body: "{\"ok\":true}".into(), ..Default::default() },
        )
        .unwrap();
        db::save_test_case(
            conn,
            &TestCase {
                project_id: project.id,
                name: "用户列表用例".into(),
                api_id: db::list_apis(conn, project.id).unwrap().iter().find(|a| a.name == "用户列表").unwrap().id,
                env_id: env.id,
                assertions: vec![Assertion { source: "status_code".into(), operator: "eq".into(), value: "200".into(), ..Default::default() }],
                ..Default::default()
            },
        )
        .unwrap();
        db::save_flow(
            conn,
            &Flow {
                project_id: project.id,
                name: "下单流程".into(),
                steps: vec![FlowStep { id: "s1".into(), name: "创建用户".into(), api_id: db::list_apis(conn, project.id).unwrap().iter().find(|a| a.name == "创建用户").unwrap().id, ..Default::default() }],
                ..Default::default()
            },
        )
        .unwrap();
        db::save_test_suite(
            conn,
            &TestSuite {
                project_id: project.id,
                name: "冒烟测试".into(),
                case_ids: vec![db::list_test_cases(conn, project.id).unwrap()[0].id],
                ..Default::default()
            },
        )
        .unwrap();
        project.id
    }

    #[test]
    fn export_share_contains_meta_checksum_and_all_sections() {
        let conn = temp_conn();
        let pid = seed_project(&conn, "源项目");
        let text = export_share(&conn, pid).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["format"], SHARE_FORMAT);
        assert_eq!(v["version"], 1);
        assert!(v["exported_by"].as_str().unwrap().len() > 0);
        assert!(v["checksum"].as_str().unwrap().starts_with("fnv1a:"));
        assert_eq!(v["project"]["name"], "源项目");
        assert_eq!(v["folders"].as_array().unwrap().len(), 1);
        assert_eq!(v["apis"].as_array().unwrap().len(), 2);
        assert_eq!(v["mock_rules"].as_array().unwrap().len(), 1);
        assert_eq!(v["test_cases"].as_array().unwrap().len(), 1);
        assert_eq!(v["test_suites"].as_array().unwrap().len(), 1);
        assert_eq!(v["flows"].as_array().unwrap().len(), 1);
        assert!(v["environments"].as_array().unwrap().iter().any(|e| e["name"] == "源项目 环境"));
    }

    #[test]
    fn tampered_share_is_rejected() {
        let conn = temp_conn();
        let pid = seed_project(&conn, "源项目");
        let text = export_share(&conn, pid).unwrap();
        let tampered = text.replace("用户列表", "被篡改的接口");
        assert_ne!(tampered, text);
        let plan = preview_merge(&conn, pid, &tampered).unwrap();
        assert!(!plan.checksum_ok);
        let err = apply_merge(&conn, pid, &tampered, "overwrite").unwrap_err();
        assert!(err.contains("校验和"));
        // 内容未被修改
        let apis = db::list_apis(&conn, pid).unwrap();
        assert!(apis.iter().any(|a| a.name == "用户列表"));
    }

    #[test]
    fn merge_into_empty_project_adds_everything_and_remaps_references() {
        let conn = temp_conn();
        let src_pid = seed_project(&conn, "源项目");
        let share = export_share(&conn, src_pid).unwrap();

        let target = db::save_project(&conn, &Project { name: "目标项目".into(), ..Default::default() }).unwrap();
        let plan = preview_merge(&conn, target.id, &share).unwrap();
        assert!(plan.checksum_ok);
        assert_eq!(plan.conflict_count, 0);
        // 同一库内导出再合并：环境是全局共享的，所以环境项为 same；
        // 目录 1 + 接口 2 + Mock 1 + 用例 1 + 用例集 1 + 流程 1 = 7 项新增
        assert_eq!(plan.new_count, 7, "plan items: {:?}", plan.items);
        assert_eq!(plan.same_count, 1);
        assert!(plan.items.iter().any(|i| i.kind == "environment" && i.status == "same"));

        let result = apply_merge(&conn, target.id, &share, "skip").unwrap();
        assert_eq!(result.added, 7, "result items: {:?}", result.items);
        assert_eq!(result.updated, 0);
        assert_eq!(result.renamed, 0);

        let apis = db::list_apis(&conn, target.id).unwrap();
        assert_eq!(apis.len(), 2);
        let created = apis.iter().find(|a| a.name == "创建用户").unwrap();
        let flows = db::list_flows(&conn, target.id).unwrap();
        assert_eq!(flows.len(), 1);
        assert_eq!(flows[0].steps[0].api_id, created.id, "流程步骤应重指向新项目里的接口");

        let cases = db::list_test_cases(&conn, target.id).unwrap();
        assert_eq!(cases.len(), 1);
        let user_list = apis.iter().find(|a| a.name == "用户列表").unwrap();
        assert_eq!(cases[0].api_id, user_list.id, "用例应重指向新项目里的接口");
        let envs = db::list_environments(&conn).unwrap();
        let dev = envs.iter().find(|e| e.name == "源项目 环境").unwrap();
        assert_eq!(cases[0].env_id, dev.id, "用例环境应重指向同名环境");

        let suites = db::list_test_suites(&conn, target.id).unwrap();
        assert_eq!(suites[0].case_ids, vec![cases[0].id], "用例集应重指向新项目里的用例");

        let log = db::list_changelog(&conn, target.id, 10).unwrap();
        assert!(log.iter().any(|l| l.action == "merge" && l.detail.contains("新增 7")));
    }

    #[test]
    fn merge_into_modified_project_reports_conflicts_and_respects_strategies() {
        let conn = temp_conn();
        let src_pid = seed_project(&conn, "源项目");
        let share = export_share(&conn, src_pid).unwrap();

        // 目标项目与源项目同名同结构，但改掉「用户列表」的描述，制造冲突
        let target_pid = seed_project(&conn, "目标项目");
        let mut target_api = db::list_apis(&conn, target_pid).unwrap().into_iter().find(|a| a.name == "用户列表").unwrap();
        target_api.description = "本地改过的描述".into();
        db::save_api(&conn, &target_api).unwrap();

        let plan = preview_merge(&conn, target_pid, &share).unwrap();
        assert_eq!(plan.conflict_count, 1, "items: {:?}", plan.items);
        assert!(plan.items.iter().any(|i| i.kind == "api" && i.name == "用户列表" && i.status == "conflict"));
        assert!(plan.items.iter().any(|i| i.kind == "api" && i.name == "创建用户" && i.status == "same"));

        // skip：保留本地修改，其余不变
        let result = apply_merge(&conn, target_pid, &share, "skip").unwrap();
        assert_eq!(result.updated, 0);
        let after = db::list_apis(&conn, target_pid).unwrap();
        let list_api = after.iter().find(|a| a.name == "用户列表").unwrap();
        assert_eq!(list_api.description, "本地改过的描述");
        assert_eq!(after.len(), 2);

        // overwrite：用来源覆盖本地
        let result = apply_merge(&conn, target_pid, &share, "overwrite").unwrap();
        assert_eq!(result.updated, 1);
        let after = db::list_apis(&conn, target_pid).unwrap();
        let list_api = after.iter().find(|a| a.name == "用户列表").unwrap();
        assert_eq!(list_api.description, "", "覆盖后应回到来源的描述");
        assert_eq!(after.len(), 2);

        // rename：来源接口以「(导入)」后缀新增，保留两者
        let mut target_api = db::list_apis(&conn, target_pid).unwrap().into_iter().find(|a| a.name == "用户列表").unwrap();
        target_api.description = "本地改过的描述".into();
        db::save_api(&conn, &target_api).unwrap();
        let result = apply_merge(&conn, target_pid, &share, "rename").unwrap();
        assert_eq!(result.renamed, 1);
        let after = db::list_apis(&conn, target_pid).unwrap();
        assert_eq!(after.len(), 3);
        let renamed = after.iter().find(|a| a.name == "用户列表 (导入)").expect("应生成带后缀的新接口");
        assert_eq!(renamed.spec.url, "{{baseUrl}}/api/users");
        let local = after.iter().find(|a| a.name == "用户列表").unwrap();
        assert_eq!(local.description, "本地改过的描述");
    }

    #[test]
    fn repeated_merge_is_idempotent() {
        let conn = temp_conn();
        let src_pid = seed_project(&conn, "源项目");
        let share = export_share(&conn, src_pid).unwrap();
        let target = db::save_project(&conn, &Project { name: "目标项目".into(), ..Default::default() }).unwrap();
        apply_merge(&conn, target.id, &share, "skip").unwrap();
        let second = apply_merge(&conn, target.id, &share, "skip").unwrap();
        assert_eq!(second.added, 0);
        assert_eq!(second.updated, 0);
        assert_eq!(second.renamed, 0);
        assert_eq!(db::list_apis(&conn, target.id).unwrap().len(), 2);
        assert_eq!(db::list_mock_rules(&conn, target.id).unwrap().len(), 1);
    }
}
