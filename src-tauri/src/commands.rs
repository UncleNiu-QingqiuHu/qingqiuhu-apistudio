//! Tauri 命令：前端通过 invoke 调用。所有参数名统一 snake_case（命令标注 rename_all = "snake_case"）。

use std::sync::Arc;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::agent;
use crate::collab;
use crate::convert;
use crate::db;
use crate::docs;
use crate::http::{self, EngineVars};
use crate::inherit;
use crate::model::*;
use crate::runner;
use crate::runtime::default_db_path;
use crate::AppState;

fn core(state: &State<'_, AppState>) -> Arc<crate::runtime::Core> {
    state.core.clone()
}

// ---------------------------------------------------------------------------
// 应用信息与设置
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> Result<Value, String> {
    let db_path = default_db_path();
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "qingqiuhu-apistudio".into());
    let standalone = std::path::Path::new(&exe)
        .with_file_name(if cfg!(windows) { "apistudio-mcp.exe" } else { "apistudio-mcp" })
        .display()
        .to_string();
    let mcp_example = json!({
        "mcpServers": {
            "qingqiuhu-apistudio": {
                "command": exe,
                "args": ["--mcp"]
            }
        }
    });
    let mcp_example_standalone = json!({
        "mcpServers": {
            "qingqiuhu-apistudio": {
                "command": standalone
            }
        }
    });
    let settings = state.core.settings()?;
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "db_path": db_path.display().to_string(),
        "data_dir": db_path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
        "transport": "stdio",
        "mcp_example": mcp_example,
        "mcp_example_standalone": mcp_example_standalone,
        "mock_port": settings.mock_port,
    }))
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.core.settings()
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
    state.core.update_settings(|s| *s = settings)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn test_agent_connection(cfg: AgentConfig) -> Result<String, String> {
    agent::test_connection(&cfg).await
}

// ---------------------------------------------------------------------------
// 项目 / 目录 / 接口
// ---------------------------------------------------------------------------

/// 置顶示例接口目录：返回 `{ project_id, folder_id }`；目录不存在（未种示例或已被删除）时返回 null。
#[tauri::command]
pub fn examples_info(state: State<'_, AppState>) -> Result<Value, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let info = db::examples_folder_info(&conn).map_err(|e| e.to_string())?;
    Ok(match info {
        Some((project_id, folder_id)) => json!({ "project_id": project_id, "folder_id": folder_id }),
        None => Value::Null,
    })
}

#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_projects(&conn).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_project(state: State<'_, AppState>, project: Project) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::save_project(&conn, &project).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_project(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_project(&conn, id).map_err(|e| e.to_string())?;
    drop(conn);
    state.core.update_settings(|s| if s.last_project_id == id { s.last_project_id = 0 }).ok();
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_folders(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Folder>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_folders(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_folder(state: State<'_, AppState>, folder: Folder) -> Result<Folder, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if folder.id == 0 { "create" } else { "update" };
    let saved = db::save_folder(&conn, &folder).map_err(|e| e.to_string())?;
    let _ = db::add_changelog(&conn, saved.project_id, action, "folder", &saved.name, "目录");
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn move_folder(
    state: State<'_, AppState>,
    id: i64,
    project_id: i64,
    parent_id: i64,
) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let folder = db::get_folder(&conn, id).map_err(|e| e.to_string())?.ok_or_else(|| "目录不存在".to_string())?;
    if folder.project_id == project_id && folder.parent_id == parent_id {
        return Ok(());
    }
    // 目标父目录不能是当前目录自身或子孙，且必须属于目标项目
    let subtree = db::folder_subtree_ids(&conn, id).map_err(|e| e.to_string())?;
    if parent_id != 0 {
        if subtree.contains(&parent_id) {
            return Err("不能把目录移动到其自身或子目录下".into());
        }
        let parent = db::get_folder(&conn, parent_id).map_err(|e| e.to_string())?.ok_or_else(|| "目标目录不存在".to_string())?;
        if parent.project_id != project_id {
            return Err("目标目录不属于目标项目".into());
        }
    }
    let target_project = db::get_project(&conn, project_id).map_err(|e| e.to_string())?.ok_or_else(|| "目标项目不存在".to_string())?;
    db::move_folder(&conn, id, project_id, parent_id).map_err(|e| e.to_string())?;
    let detail = if folder.project_id == project_id { "移动到其它目录" } else { "移动到其它项目" };
    let _ = db::add_changelog(&conn, project_id, "update", "folder", &folder.name, &format!("{detail}（{}）", target_project.name));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_folder(&conn, id).ok().flatten();
    db::delete_folder(&conn, id).map_err(|e| e.to_string())?;
    if let Some(f) = before {
        let _ = db::add_changelog(&conn, f.project_id, "delete", "folder", &f.name, "目录及其子目录与接口");
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_apis(state: State<'_, AppState>, project_id: i64) -> Result<Vec<ApiDoc>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_apis(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_api(state: State<'_, AppState>, id: i64) -> Result<Option<ApiDoc>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::get_api(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_api(state: State<'_, AppState>, api: ApiDoc) -> Result<ApiDoc, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if api.id == 0 { "create" } else { "update" };
    let saved = db::save_api(&conn, &api).map_err(|e| e.to_string())?;
    let detail = format!("{} {}", saved.spec.method, saved.spec.url);
    let _ = db::add_changelog(&conn, saved.project_id, action, "api", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_api(&conn, id).ok().flatten();
    db::delete_api(&conn, id).map_err(|e| e.to_string())?;
    if let Some(a) = before {
        let detail = format!("{} {}", a.spec.method, a.spec.url);
        let _ = db::add_changelog(&conn, a.project_id, "delete", "api", &a.name, &detail);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 回收站（删除的接口保留 90 天，超期自动清理）
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn list_trash(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TrashItem>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_trash(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn restore_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    if let Some((project_id, name)) = db::restore_api(&conn, id).map_err(|e| e.to_string())? {
        let _ = db::add_changelog(&conn, project_id, "restore", "api", &name, "从回收站恢复");
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn purge_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::purge_api(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn empty_trash(state: State<'_, AppState>, project_id: i64) -> Result<usize, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::empty_trash(&conn, project_id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 环境
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_environments(state: State<'_, AppState>) -> Result<Vec<Environment>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_environments(&conn).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_environment(state: State<'_, AppState>, env: Environment) -> Result<Environment, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if env.id == 0 { "create" } else { "update" };
    let saved = db::save_environment(&conn, &env).map_err(|e| e.to_string())?;
    let detail = format!("{} 个变量", saved.vars.len());
    let _ = db::add_changelog(&conn, 0, action, "environment", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_environment(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::list_environments(&conn).ok().and_then(|list| list.into_iter().find(|e| e.id == id));
    db::delete_environment(&conn, id).map_err(|e| e.to_string())?;
    if let Some(e) = before {
        let _ = db::add_changelog(&conn, 0, "delete", "environment", &e.name, "环境变量");
    }
    drop(conn);
    state.core.update_settings(|s| if s.active_env_id == id { s.active_env_id = 0 }).ok();
    Ok(())
}

// ---------------------------------------------------------------------------
// 发送请求与历史
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn send_request(state: State<'_, AppState>, payload: SendRequestPayload) -> Result<ExecuteOutcome, String> {
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    // 合并项目 / 目录统一参数：接口自身配置优先，其次就近目录，最后项目；临时请求（无 api_id）只继承项目级
    let (spec, env) = {
        let conn = core.db.lock().map_err(|e| e.to_string())?;
        let (project_id, folder_id) = match payload.api_id {
            Some(id) => match db::get_api(&conn, id).map_err(|e| e.to_string())? {
                Some(api) => (api.project_id, api.folder_id),
                None => (payload.project_id, 0),
            },
            None => (payload.project_id, 0),
        };
        let spec = inherit::effective_spec(&conn, project_id, folder_id, &payload.spec);
        let env = runner::resolve_env(&conn, &settings, payload.env_id)?;
        (spec, env)
    };
    let outcome = http::execute(
        &engine,
        &spec,
        EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
    )
    .await?;
    {
        let conn = core.db.lock().map_err(|e| e.to_string())?;
        runner::persist_outcome(&conn, &settings, env.id, &outcome)?;
        if payload.save_history {
            let name = match payload.api_id {
                Some(id) => db::get_api(&conn, id).ok().flatten().map(|a| a.name).unwrap_or_default(),
                None => String::new(),
            };
            let h = HistoryItem {
                project_id: payload.project_id,
                api_id: payload.api_id,
                name,
                method: outcome.request.method.clone(),
                url: outcome.request.url.clone(),
                status: outcome.response.status as i64,
                duration_ms: outcome.response.duration_ms as i64,
                size_bytes: outcome.response.size_bytes as i64,
                ..Default::default()
            };
            db::add_history(&conn, &h, settings.history_limit).map_err(|e| e.to_string())?;
        }
    }
    Ok(outcome)
}

/// 下载响应文件：按当前请求定义重新执行并把响应体按原始字节流写入系统「下载」目录，返回保存路径。
#[tauri::command(rename_all = "snake_case")]
pub async fn download_response(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    payload: SendRequestPayload,
) -> Result<DownloadSaved, String> {
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    let (spec, env) = {
        let conn = core.db.lock().map_err(|e| e.to_string())?;
        let (project_id, folder_id) = match payload.api_id {
            Some(id) => match db::get_api(&conn, id).map_err(|e| e.to_string())? {
                Some(api) => (api.project_id, api.folder_id),
                None => (payload.project_id, 0),
            },
            None => (payload.project_id, 0),
        };
        let spec = inherit::effective_spec(&conn, project_id, folder_id, &payload.spec);
        let env = runner::resolve_env(&conn, &settings, payload.env_id)?;
        (spec, env)
    };
    let dir = download_dir(&app);
    http::download(
        &engine,
        &spec,
        EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
        &dir,
    )
    .await
}

fn download_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    use tauri::Manager;
    if let Ok(dir) = app.path().download_dir() {
        return dir;
    }
    default_db_path()
        .parent()
        .map(|p| p.join("downloads"))
        .unwrap_or_else(|| std::path::PathBuf::from("downloads"))
}

/// 更新项目级统一参数（Header / Query / Cookie），返回更新后的项目。
#[tauri::command(rename_all = "snake_case")]
pub fn set_project_shared(state: State<'_, AppState>, id: i64, shared: SharedParams) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::set_project_shared(&conn, id, &shared)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())
}

/// 更新目录级统一参数（Header / Query / Cookie），返回更新后的目录。
#[tauri::command(rename_all = "snake_case")]
pub fn set_folder_shared(state: State<'_, AppState>, id: i64, shared: SharedParams) -> Result<Folder, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::set_folder_shared(&conn, id, &shared)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "目录不存在".to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_history(state: State<'_, AppState>, limit: Option<i64>) -> Result<Vec<HistoryItem>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_history(&conn, limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::clear_history(&conn).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 自动化测试
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn list_test_cases(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TestCase>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_test_cases(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_test_case(state: State<'_, AppState>, case: TestCase) -> Result<TestCase, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if case.id == 0 { "create" } else { "update" };
    let saved = db::save_test_case(&conn, &case).map_err(|e| e.to_string())?;
    let detail = format!("{} 条断言", saved.assertions.len());
    let _ = db::add_changelog(&conn, saved.project_id, action, "test_case", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_test_case(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_test_case(&conn, id).ok().flatten();
    db::delete_test_case(&conn, id).map_err(|e| e.to_string())?;
    if let Some(c) = before {
        let _ = db::add_changelog(&conn, c.project_id, "delete", "test_case", &c.name, "测试用例");
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_test_suites(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TestSuite>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_test_suites(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_test_suite(state: State<'_, AppState>, suite: TestSuite) -> Result<TestSuite, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if suite.id == 0 { "create" } else { "update" };
    let saved = db::save_test_suite(&conn, &suite).map_err(|e| e.to_string())?;
    let detail = format!("{} 个用例", saved.case_ids.len());
    let _ = db::add_changelog(&conn, saved.project_id, action, "test_suite", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_test_suite(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_test_suite(&conn, id).ok().flatten();
    db::delete_test_suite(&conn, id).map_err(|e| e.to_string())?;
    if let Some(s) = before {
        let _ = db::add_changelog(&conn, s.project_id, "delete", "test_suite", &s.name, "测试用例集");
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_test_case(state: State<'_, AppState>, case_id: i64) -> Result<TestCaseResult, String> {
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    let case = {
        let conn = core.db.lock().map_err(|e| e.to_string())?;
        db::get_test_case(&conn, case_id).map_err(|e| e.to_string())?.ok_or_else(|| "用例不存在".to_string())?
    };
    Ok(runner::run_test_case(&core.db, &engine, &settings, &case).await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_test_suite(state: State<'_, AppState>, suite_id: i64) -> Result<SuiteReport, String> {
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    runner::run_test_suite(&core.db, &engine, &settings, suite_id).await
}

// ---------------------------------------------------------------------------
// 流程测试
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn list_flows(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Flow>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_flows(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_flow(state: State<'_, AppState>, flow: Flow) -> Result<Flow, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if flow.id == 0 { "create" } else { "update" };
    let saved = db::save_flow(&conn, &flow).map_err(|e| e.to_string())?;
    let detail = format!("{} 个步骤", saved.steps.len());
    let _ = db::add_changelog(&conn, saved.project_id, action, "flow", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_flow(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_flow(&conn, id).ok().flatten();
    db::delete_flow(&conn, id).map_err(|e| e.to_string())?;
    if let Some(f) = before {
        let _ = db::add_changelog(&conn, f.project_id, "delete", "flow", &f.name, "流程测试");
    }
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn run_flow(state: State<'_, AppState>, flow_id: i64) -> Result<FlowReport, String> {
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    runner::run_flow(&core.db, &engine, &settings, flow_id).await
}

// ---------------------------------------------------------------------------
// Mock
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn list_mock_rules(state: State<'_, AppState>, project_id: i64) -> Result<Vec<MockRule>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_mock_rules(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_mock_rule(state: State<'_, AppState>, rule: MockRule) -> Result<MockRule, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let action = if rule.id == 0 { "create" } else { "update" };
    let saved = db::save_mock_rule(&conn, &rule).map_err(|e| e.to_string())?;
    let detail = format!("{} {}", saved.method, saved.path);
    let _ = db::add_changelog(&conn, saved.project_id, action, "mock_rule", &saved.name, &detail);
    Ok(saved)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_mock_rule(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::list_mock_rules(&conn, 0).ok().and_then(|list| list.into_iter().find(|r| r.id == id));
    db::delete_mock_rule(&conn, id).map_err(|e| e.to_string())?;
    if let Some(r) = before {
        let detail = format!("{} {}", r.method, r.path);
        let _ = db::add_changelog(&conn, r.project_id, "delete", "mock_rule", &r.name, &detail);
    }
    Ok(())
}

#[tauri::command]
pub fn mock_status(state: State<'_, AppState>) -> MockStatus {
    state.core.mock.status()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn mock_start(state: State<'_, AppState>, port: Option<u16>) -> Result<MockStatus, String> {
    let settings = state.core.settings()?;
    let p = port.unwrap_or(settings.mock_port);
    let status = state.core.mock.start(p)?;
    state.core.update_settings(|s| s.mock_port = p).ok();
    Ok(status)
}

#[tauri::command]
pub async fn mock_stop(state: State<'_, AppState>) -> Result<MockStatus, String> {
    state.core.mock.stop()
}

// ---------------------------------------------------------------------------
// 导入导出 / 代码生成
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn import_collection(state: State<'_, AppState>, project_id: i64, format: String, content: String) -> Result<ImportSummary, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let summary = convert::import_collection(&conn, project_id, &format, &content)?;
    drop(conn);
    state.core.update_settings(|s| s.last_project_id = summary.project_id).ok();
    Ok(summary)
}

#[tauri::command(rename_all = "snake_case")]
pub fn export_project(state: State<'_, AppState>, project_id: i64, format: String) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    convert::export_project(&conn, project_id, &format)
}

// ---------------------------------------------------------------------------
// 接口文档
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn generate_docs(state: State<'_, AppState>, project_id: i64, format: String) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    docs::generate_docs(&conn, project_id, &format)
}

/// 数据目录根：与 `about_info` 的 `data_root`、导出文件的落点保持同一来源。
fn data_base_dir() -> std::path::PathBuf {
    default_db_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// 解析前端可请求打开的受控目录：`data` 为数据目录根、`exports` 为数据目录下的导出子目录。
///
/// 只接受白名单取值，避免把任意路径交给系统默认程序打开。
fn app_folder_path(kind: &str, base: &std::path::Path) -> Result<std::path::PathBuf, String> {
    match kind {
        "data" => Ok(base.to_path_buf()),
        "exports" => Ok(base.join("exports")),
        other => Err(format!("不支持的目录类型: {other}（可选 data/exports）")),
    }
}

/// 用系统文件管理器打开应用自己的目录。
///
/// 走 Rust 侧 opener API 而非前端 `plugin:opener|open_path`：后者受 ACL 路径作用域限制，而数据目录在便携模式
/// （程序同目录）、用户目录回退与 `APISTUDIO_DB` 自定义路径下位置不固定，静态 scope 无法覆盖全部模式，
/// 在 ACL 里放开宽泛路径又会让前端具备打开任意路径的能力，因此收敛为只允许打开这两个受控目录。
#[tauri::command(rename_all = "snake_case")]
pub fn open_app_folder(kind: String) -> Result<(), String> {
    let dir = app_folder_path(&kind, &data_base_dir())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败 {}: {e}", dir.display()))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>).map_err(|e| format!("打开目录失败 {}: {e}", dir.display()))
}

/// 把导出内容写入数据目录下的 `exports/`，返回完整路径、目录与文件名。
fn write_export_file(project_name: &str, slug: &str, ext: &str, content: &str) -> Result<docs::DocExport, String> {
    let base_dir = data_base_dir();
    let dir = base_dir.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建导出目录失败 {}: {e}", dir.display()))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let file_name = format!("{}-{}-{}.{}", docs::safe_file_stem(project_name), slug, stamp, ext);
    let path = dir.join(&file_name);
    std::fs::write(&path, content).map_err(|e| format!("写入文件失败 {}: {e}", path.display()))?;
    Ok(docs::DocExport {
        path: path.display().to_string(),
        dir: dir.display().to_string(),
        file_name,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn export_docs_file(state: State<'_, AppState>, project_id: i64, format: String) -> Result<docs::DocExport, String> {
    let (content, project_name) = {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        let content = docs::generate_docs(&conn, project_id, &format)?;
        let project = db::get_project(&conn, project_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "项目不存在".to_string())?;
        (content, project.name)
    };
    let slug = match format.as_str() {
        "markdown" | "md" => "markdown",
        "openapi" => "openapi",
        "html" => "html",
        other => return Err(format!("不支持的文档格式: {other}（可选 markdown/openapi/html）")),
    };
    write_export_file(&project_name, slug, docs::doc_extension(&format), &content)
}

// ---------------------------------------------------------------------------
// 协作（本地文件级）：分享包、合并与变更记录
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn export_share(state: State<'_, AppState>, project_id: i64) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::export_share(&conn, project_id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn export_share_file(state: State<'_, AppState>, project_id: i64) -> Result<docs::DocExport, String> {
    let (content, project_name) = {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        let content = collab::export_share(&conn, project_id)?;
        let name = db::get_project(&conn, project_id)
            .map_err(|e| e.to_string())?
            .map(|p| p.name)
            .unwrap_or_else(|| "project".into());
        (content, name)
    };
    write_export_file(&project_name, "share", "json", &content)
}

#[tauri::command(rename_all = "snake_case")]
pub fn preview_merge(state: State<'_, AppState>, project_id: i64, content: String) -> Result<MergePlan, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::preview_merge(&conn, project_id, &content)
}

#[tauri::command(rename_all = "snake_case")]
pub fn apply_merge(
    state: State<'_, AppState>,
    project_id: i64,
    content: String,
    strategy: String,
) -> Result<MergeResult, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::apply_merge(&conn, project_id, &content, &strategy)
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_changelog(state: State<'_, AppState>, project_id: i64, limit: Option<i64>) -> Result<Vec<ChangeLogEntry>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_changelog(&conn, project_id, limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_changelog(state: State<'_, AppState>, project_id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::clear_changelog(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn generate_code(spec: RequestSpec, vars: Vec<KeyValue>, language: String) -> Result<String, String> {
    convert::generate_code(&spec, &vars, &language)
}

#[tauri::command(rename_all = "snake_case")]
pub fn parse_curl(command: String) -> Result<RequestSpec, String> {
    convert::parse_curl(&command)
}

// ---------------------------------------------------------------------------
// API Agent
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn agent_chat(app: AppHandle, state: State<'_, AppState>, messages: Vec<AgentMessage>) -> Result<AgentReply, String> {
    let core = core(&state);
    let emit = move |ev: Value| {
        let _ = app.emit("agent:event", ev);
    };
    agent::chat(&core, &messages, Some(&emit)).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_agent_models(cfg: AgentConfig) -> Result<Vec<String>, String> {
    agent::list_models(&cfg).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn app_folder_path_whitelists_data_and_exports() {
        let base = Path::new("/tmp/apistudio-data");
        assert_eq!(app_folder_path("data", base).unwrap(), base);
        assert_eq!(app_folder_path("exports", base).unwrap(), base.join("exports"));
    }

    #[test]
    fn app_folder_path_rejects_unknown_kind() {
        let base = Path::new("/tmp/apistudio-data");
        for bad in ["", "DATA", "downloads", "..", "../etc", "data/../../windows"] {
            let err = app_folder_path(bad, base).unwrap_err();
            assert!(err.contains("不支持的目录类型"), "kind={bad:?} err={err}");
        }
    }
}
