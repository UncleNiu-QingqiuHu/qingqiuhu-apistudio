//! 分享线：把项目打包成一次性交接用的分享包 JSON，导入时总是生成一个全新项目。
//!
//! 合并能力已随「两套合并必然行为不一致」的结论整体移除；团队内多人同步走 Git 工作区。
//! 凭据口径：分享包里认证字段与标记为 secret 的环境变量值恒为空。

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db;
use crate::model::*;
use crate::store;
use crate::workspace::{self, FileApi, FileCase, FileEnv, FileFlow, FileMock, FileFolder, FileSuite};

pub const SHARE_FORMAT: &str = "qingqiuhu-apistudio-share";
const SHARE_VERSION: u32 = 1;

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShareProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub shared: SharedParams,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShareFolder {
    #[serde(flatten)]
    pub folder: FileFolder,
    #[serde(default)]
    pub parent_uid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShareApi {
    #[serde(flatten)]
    pub api: FileApi,
    #[serde(default)]
    pub folder_uid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharePackage {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub exported_by: String,
    pub project: ShareProject,
    #[serde(default)]
    pub folders: Vec<ShareFolder>,
    #[serde(default)]
    pub apis: Vec<ShareApi>,
    #[serde(default)]
    pub envs: Vec<FileEnv>,
    #[serde(default)]
    pub mock_rules: Vec<FileMock>,
    #[serde(default)]
    pub test_cases: Vec<FileCase>,
    #[serde(default)]
    pub test_suites: Vec<FileSuite>,
    #[serde(default)]
    pub flows: Vec<FileFlow>,
    #[serde(default)]
    pub checksum: String,
}

/// 导出项目为分享包：全部凭据字段恒为空，校验和覆盖除 checksum 本身之外的完整内容。
pub fn export_share(conn: &Connection, project_id: i64) -> Result<String, String> {
    let project = db::get_project(conn, project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;
    let ws_id = store::project_ctx(conn, project_id).map(|c| c.ws_id).unwrap_or(0);
    let null = serde_json::Value::Null;

    let folders: Vec<ShareFolder> = db::list_folders(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|f| {
            let uid = store::ensure_uid(conn, store::KIND_FOLDER, f.id);
            let parent_uid = if f.parent_id == 0 { String::new() } else { store::ensure_uid(conn, store::KIND_FOLDER, f.parent_id) };
            let mut file = workspace::folder_to_file(&f, &uid);
            file.shared = workspace::sanitize_shared(&f.shared);
            ShareFolder { folder: file, parent_uid }
        })
        .collect();

    let apis: Vec<ShareApi> = db::list_apis(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|a| {
            let uid = store::ensure_uid(conn, store::KIND_API, a.id);
            let folder_uid = if a.folder_id == 0 { String::new() } else { store::ensure_uid(conn, store::KIND_FOLDER, a.folder_id) };
            let mut sink = null.clone();
            let mut file = workspace::api_to_file(&a, &uid, &mut sink);
            file.spec.headers.retain(|kv| !workspace::is_sensitive_key(&kv.key));
            file.spec.cookies.retain(|kv| !workspace::is_sensitive_key(&kv.key));
            ShareApi { api: file, folder_uid }
        })
        .collect();

    let envs: Vec<FileEnv> = db::list_environments(conn)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|e| {
            if ws_id == 0 {
                true
            } else {
                conn.query_row("SELECT workspace_id FROM environments WHERE id = ?1", params![e.id], |r| r.get::<_, i64>(0))
                    .optional()
                    .ok()
                    .flatten()
                    .unwrap_or(0)
                    == ws_id
            }
        })
        .map(|e| {
            let uid = store::ensure_uid(conn, store::KIND_ENV, e.id);
            let mut sink = null.clone();
            workspace::env_to_file(&e, &uid, &mut sink)
        })
        .collect();

    let mock_rules: Vec<FileMock> = db::list_mock_rules(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|m| {
            let uid = store::ensure_uid(conn, store::KIND_MOCK, m.id);
            workspace::mock_to_file(&m, &uid)
        })
        .collect();

    let test_cases: Vec<FileCase> = db::list_test_cases(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|c| {
            let uid = store::ensure_uid(conn, store::KIND_CASE, c.id);
            let api_uid = if c.api_id == 0 { String::new() } else { store::entity_uid(conn, store::KIND_API, c.api_id).unwrap_or_default() };
            let env_uid = if c.env_id == 0 { String::new() } else { store::entity_uid(conn, store::KIND_ENV, c.env_id).unwrap_or_default() };
            workspace::case_to_file(&c, &uid, &api_uid, &env_uid)
        })
        .collect();

    let test_suites: Vec<FileSuite> = db::list_test_suites(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| {
            let uid = store::ensure_uid(conn, store::KIND_SUITE, s.id);
            let case_uids = s.case_ids.iter().map(|id| store::entity_uid(conn, store::KIND_CASE, *id).unwrap_or_default()).collect();
            workspace::suite_to_file(&s, &uid, case_uids)
        })
        .collect();

    let flows: Vec<FileFlow> = db::list_flows(conn, project_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|f| {
            let uid = store::ensure_uid(conn, store::KIND_FLOW, f.id);
            let step_uids: Vec<String> = f
                .steps
                .iter()
                .map(|st| if st.api_id == 0 { String::new() } else { store::entity_uid(conn, store::KIND_API, st.api_id).unwrap_or_default() })
                .collect();
            workspace::flow_to_file(&f, &uid, &step_uids)
        })
        .collect();

    let mut pkg = SharePackage {
        format: SHARE_FORMAT.to_string(),
        version: SHARE_VERSION,
        exported_at: db::now(),
        exported_by: db::actor_name(),
        project: ShareProject {
            name: project.name.clone(),
            description: project.description.clone(),
            shared: workspace::sanitize_shared(&project.shared),
        },
        folders,
        apis,
        envs,
        mock_rules,
        test_cases,
        test_suites,
        flows,
        checksum: String::new(),
    };
    let payload = serde_json::to_string(&pkg).map_err(|e| e.to_string())?;
    pkg.checksum = fnv1a_hex(&payload);
    serde_json::to_string_pretty(&pkg).map_err(|e| e.to_string())
}

/// 导入分享包为新项目：总是新建项目并生成新的 uid，同步重映射用例、流程对接口与环境的引用，
/// 不修改任何已有项目，不产生 Git 提交。
pub fn import_share_project(conn: &Connection, content: &str, workspace_id: i64) -> Result<Project, String> {
    let mut pkg: SharePackage = serde_json::from_str(content).map_err(|e| format!("分享包不是合法 JSON: {e}"))?;
    if pkg.format != SHARE_FORMAT {
        return Err("不是青丘湖 ApiStudio 分享包".into());
    }
    if pkg.version > SHARE_VERSION {
        return Err("分享包版本高于当前程序支持的版本，请升级后再导入".into());
    }
    let given = std::mem::take(&mut pkg.checksum);
    if !given.is_empty() {
        let payload = serde_json::to_string(&pkg).map_err(|e| e.to_string())?;
        if fnv1a_hex(&payload) != given {
            return Err("分享包校验和不一致，文件可能损坏或被修改".into());
        }
    }
    let ws_id = if workspace_id != 0 { workspace_id } else { store::default_workspace_id(conn) };
    if workspace_id != 0 && ws_id == 0 {
        return Err("目标工作区不存在".into());
    }
    let null = serde_json::Value::Null;
    let saved = db::save_project(
        conn,
        &Project {
            name: pkg.project.name.clone(),
            description: pkg.project.description.clone(),
            shared: pkg.project.shared.clone(),
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    if ws_id != 0 {
        store::place_project(conn, saved.id, ws_id, &saved.name)?;
    }

    // 目录：按父目录依赖分轮创建
    let mut folder_map: HashMap<String, i64> = HashMap::new();
    let mut pending = pkg.folders.clone();
    for _ in 0..64 {
        if pending.is_empty() {
            break;
        }
        let mut rest = Vec::new();
        let mut progressed = false;
        for sf in pending {
            let parent_id = if sf.parent_uid.is_empty() {
                0
            } else if let Some(id) = folder_map.get(&sf.parent_uid) {
                *id
            } else {
                rest.push(sf);
                continue;
            };
            let folder = db::save_folder(
                conn,
                &Folder {
                    project_id: saved.id,
                    parent_id,
                    name: sf.folder.name.clone(),
                    sort_order: sf.folder.sort_order,
                    color: crate::model::normalize_folder_color(&sf.folder.color),
                    shared: sf.folder.shared.clone(),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            folder_map.insert(sf.folder.uid.clone(), folder.id);
            progressed = true;
        }
        pending = rest;
        if !progressed {
            break;
        }
    }

    // 接口
    let mut api_map: HashMap<String, i64> = HashMap::new();
    for sa in &pkg.apis {
        let folder_id = if sa.folder_uid.is_empty() { 0 } else { folder_map.get(&sa.folder_uid).copied().unwrap_or(0) };
        let spec = workspace::file_to_api(&sa.api, &null);
        let doc = ApiDoc {
            project_id: saved.id,
            folder_id,
            name: sa.api.name.clone(),
            description: sa.api.description.clone(),
            status: sa.api.status.clone(),
            sort_order: sa.api.sort_order,
            spec,
            ..Default::default()
        };
        let new = db::save_api(conn, &doc).map_err(|e| e.to_string())?;
        api_map.insert(sa.api.uid.clone(), new.id);
    }

    // 环境：目标工作区已有同名环境则复用，否则新建
    let mut env_map: HashMap<String, i64> = HashMap::new();
    for fe in &pkg.envs {
        let vars = workspace::file_to_env(fe, &null);
        let existing: Option<i64> = conn
            .query_row("SELECT id FROM environments WHERE workspace_id = ?1 AND name = ?2", params![ws_id, fe.name], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let env_id = match existing {
            Some(id) => id,
            None => {
                let e = db::save_environment(conn, &Environment { name: fe.name.clone(), vars, ..Default::default() }).map_err(|e| e.to_string())?;
                if ws_id != 0 {
                    store::move_env_to_workspace(conn, e.id, ws_id)?;
                }
                e.id
            }
        };
        env_map.insert(fe.uid.clone(), env_id);
    }

    // Mock 规则
    for fm in &pkg.mock_rules {
        let mock = workspace::file_to_mock(fm, saved.id);
        db::save_mock_rule(conn, &mock).map_err(|e| e.to_string())?;
    }

    // 测试用例
    let mut case_map: HashMap<String, i64> = HashMap::new();
    for fc in &pkg.test_cases {
        let api_id = api_map.get(&fc.api_uid).copied().unwrap_or(0);
        let env_id = env_map.get(&fc.env_uid).copied().unwrap_or(0);
        let c = TestCase {
            project_id: saved.id,
            name: fc.name.clone(),
            api_id,
            env_id,
            assertions: fc.assertions.clone(),
            enabled: fc.enabled,
            ..Default::default()
        };
        let new = db::save_test_case(conn, &c).map_err(|e| e.to_string())?;
        case_map.insert(fc.uid.clone(), new.id);
    }

    // 用例集
    for fs in &pkg.test_suites {
        let case_ids: Vec<i64> = fs.case_uids.iter().filter_map(|u| case_map.get(u).copied()).collect();
        db::save_test_suite(conn, &TestSuite { project_id: saved.id, name: fs.name.clone(), case_ids, ..Default::default() })
            .map_err(|e| e.to_string())?;
    }

    // 流程
    for ff in &pkg.flows {
        let steps: Vec<FlowStep> = ff
            .steps
            .iter()
            .map(|s| FlowStep {
                id: s.id.clone(),
                name: s.name.clone(),
                api_id: api_map.get(&s.api_uid).copied().unwrap_or(0),
                enabled: s.enabled,
                extract: s.extract.clone(),
                assertions: s.assertions.clone(),
            })
            .collect();
        db::save_flow(
            conn,
            &Flow { project_id: saved.id, name: ff.name.clone(), description: ff.description.clone(), steps, ..Default::default() },
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_project(conn: &Connection, name: &str) -> i64 {
        let p = db::save_project(conn, &Project { name: name.into(), description: "demo".into(), ..Default::default() }).unwrap();
        p.id
    }

    #[test]
    fn export_blanks_credentials_and_round_trips_import() {
        let conn = db::init_memory().unwrap();
        let pid = setup_project(&conn, "分享源项目");
        let folder = db::save_folder(&conn, &Folder { project_id: pid, name: "用户中心".into(), ..Default::default() }).unwrap();
        let api = db::save_api(
            &conn,
            &ApiDoc {
                project_id: pid,
                folder_id: folder.id,
                name: "登录".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "https://example.test/login".into(),
                    headers: vec![KeyValue::new("Authorization", "Bearer real-secret-token")],
                    auth: AuthConfig { auth_type: "bearer".into(), bearer_token: "real-secret-token".into(), ..Default::default() },
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let case = db::save_test_case(
            &conn,
            &TestCase { project_id: pid, name: "登录成功".into(), api_id: api.id, ..Default::default() },
        )
        .unwrap();
        db::save_test_suite(
            &conn,
            &TestSuite { project_id: pid, name: "主流程".into(), case_ids: vec![case.id], ..Default::default() },
        )
        .unwrap();

        let share = export_share(&conn, pid).unwrap();
        assert!(!share.contains("real-secret-token"), "分享包中不得出现凭据明文");
        assert!(share.contains("分享源项目"));

        let imported = import_share_project(&conn, &share, 0).unwrap();
        assert_ne!(imported.id, pid);
        assert_eq!(imported.name, "分享源项目");
        let apis = db::list_apis(&conn, imported.id).unwrap();
        assert_eq!(apis.len(), 1);
        assert_eq!(apis[0].name, "登录");
        let cases = db::list_test_cases(&conn, imported.id).unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].api_id, apis[0].id, "导入后用例应重映射到新接口");
        let suites = db::list_test_suites(&conn, imported.id).unwrap();
        assert_eq!(suites[0].case_ids, vec![cases[0].id], "用例集应重映射到新用例");
        // 源项目不被修改
        assert_eq!(db::list_apis(&conn, pid).unwrap().len(), 1);
        assert_eq!(db::list_apis(&conn, pid).unwrap()[0].id, api.id);
    }

    #[test]
    fn tampered_share_is_rejected() {
        let conn = db::init_memory().unwrap();
        let pid = setup_project(&conn, "项目A");
        let share = export_share(&conn, pid).unwrap();
        let tampered = share.replace("项目A", "项目B");
        let err = import_share_project(&conn, &tampered, 0).unwrap_err();
        assert!(err.contains("校验和"), "应提示校验和不一致: {err}");
    }
}
