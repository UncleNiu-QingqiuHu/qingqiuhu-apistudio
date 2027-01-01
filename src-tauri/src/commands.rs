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

#[tauri::command(async)]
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
        "log_dir": crate::logging::log_dir().display().to_string(),
        "transport": "stdio",
        "mcp_example": mcp_example,
        "mcp_example_standalone": mcp_example_standalone,
        "mock_port": settings.mock_port,
    }))
}

#[tauri::command(async)]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.core.settings()
}

#[tauri::command(async, rename_all = "snake_case")]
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
#[tauri::command(async)]
pub fn examples_info(state: State<'_, AppState>) -> Result<Value, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let info = db::examples_folder_info(&conn).map_err(|e| e.to_string())?;
    Ok(match info {
        Some((project_id, folder_id)) => json!({ "project_id": project_id, "folder_id": folder_id }),
        None => Value::Null,
    })
}

#[tauri::command(async)]
pub fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_projects(&conn).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_project(state: State<'_, AppState>, project: Project) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::save_project(&conn, &project).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_project(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_project(&conn, id).map_err(|e| e.to_string())?;
    drop(conn);
    state.core.update_settings(|s| if s.last_project_id == id { s.last_project_id = 0 }).ok();
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_folders(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Folder>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_folders(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_folder(state: State<'_, AppState>, folder: Folder) -> Result<Folder, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if folder.id == 0 { "create" } else { "update" };
    let saved = db::save_folder(&conn, &folder).map_err(|e| e.to_string())?;
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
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
    let _target_project = db::get_project(&conn, project_id).map_err(|e| e.to_string())?.ok_or_else(|| "目标项目不存在".to_string())?;
    db::move_folder(&conn, id, project_id, parent_id).map_err(|e| e.to_string())?;
    let _detail = if folder.project_id == project_id { "移动到其它目录" } else { "移动到其它项目" };
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_folder(&conn, id).ok().flatten();
    db::delete_folder(&conn, id).map_err(|e| e.to_string())?;
    if let Some(_f) = before {
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_apis(state: State<'_, AppState>, project_id: i64) -> Result<Vec<ApiDoc>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_apis(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn get_api(state: State<'_, AppState>, id: i64) -> Result<Option<ApiDoc>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::get_api(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_api(state: State<'_, AppState>, api: ApiDoc) -> Result<ApiDoc, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if api.id == 0 { "create" } else { "update" };
    let saved = db::save_api(&conn, &api).map_err(|e| e.to_string())?;
    let _detail = format!("{} {}", saved.spec.method, saved.spec.url);
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_api(&conn, id).ok().flatten();
    db::delete_api(&conn, id).map_err(|e| e.to_string())?;
    if let Some(a) = before {
        let _detail = format!("{} {}", a.spec.method, a.spec.url);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 回收站（删除的接口保留 90 天，超期自动清理）
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_trash(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TrashItem>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_trash(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn restore_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    if let Some((_project_id, _name)) = db::restore_api(&conn, id).map_err(|e| e.to_string())? {
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn purge_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::purge_api(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn empty_trash(state: State<'_, AppState>, project_id: i64) -> Result<usize, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::empty_trash(&conn, project_id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 环境
// ---------------------------------------------------------------------------

#[tauri::command(async)]
pub fn list_environments(state: State<'_, AppState>) -> Result<Vec<Environment>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_environments(&conn).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_environment(state: State<'_, AppState>, env: Environment) -> Result<Environment, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if env.id == 0 { "create" } else { "update" };
    let saved = db::save_environment(&conn, &env).map_err(|e| e.to_string())?;
    let _detail = format!("{} 个变量", saved.vars.len());
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_environment(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::list_environments(&conn).ok().and_then(|list| list.into_iter().find(|e| e.id == id));
    db::delete_environment(&conn, id).map_err(|e| e.to_string())?;
    if let Some(_e) = before {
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
    let (spec, env, project_id) = {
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
        (spec, env, project_id)
    };
    let outcome = http::execute_scoped(
        &engine,
        &spec,
        EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
        Some(project_id),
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
    let (spec, env, project_id) = {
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
        (spec, env, project_id)
    };
    let dir = download_dir(&app);
    http::download(
        &engine,
        &spec,
        EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
        &dir,
        Some(project_id),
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
#[tauri::command(async, rename_all = "snake_case")]
pub fn set_project_shared(state: State<'_, AppState>, id: i64, shared: SharedParams) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::set_project_shared(&conn, id, &shared)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())
}

/// 更新目录级统一参数（Header / Query / Cookie），返回更新后的目录。
#[tauri::command(async, rename_all = "snake_case")]
pub fn set_folder_shared(state: State<'_, AppState>, id: i64, shared: SharedParams) -> Result<Folder, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::set_folder_shared(&conn, id, &shared)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "目录不存在".to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_history(state: State<'_, AppState>, limit: Option<i64>) -> Result<Vec<HistoryItem>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_history(&conn, limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::clear_history(&conn).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 自动化测试
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_test_cases(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TestCase>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_test_cases(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_test_case(state: State<'_, AppState>, case: TestCase) -> Result<TestCase, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if case.id == 0 { "create" } else { "update" };
    let saved = db::save_test_case(&conn, &case).map_err(|e| e.to_string())?;
    let _detail = format!("{} 条断言", saved.assertions.len());
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_test_case(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_test_case(&conn, id).ok().flatten();
    db::delete_test_case(&conn, id).map_err(|e| e.to_string())?;
    if let Some(_c) = before {
    }
    Ok(())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_test_suites(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TestSuite>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_test_suites(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_test_suite(state: State<'_, AppState>, suite: TestSuite) -> Result<TestSuite, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if suite.id == 0 { "create" } else { "update" };
    let saved = db::save_test_suite(&conn, &suite).map_err(|e| e.to_string())?;
    let _detail = format!("{} 个用例", saved.case_ids.len());
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_test_suite(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_test_suite(&conn, id).ok().flatten();
    db::delete_test_suite(&conn, id).map_err(|e| e.to_string())?;
    if let Some(_s) = before {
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

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_flows(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Flow>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_flows(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_flow(state: State<'_, AppState>, flow: Flow) -> Result<Flow, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let _action = if flow.id == 0 { "create" } else { "update" };
    let saved = db::save_flow(&conn, &flow).map_err(|e| e.to_string())?;
    let _detail = format!("{} 个步骤", saved.steps.len());
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_flow(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let before = db::get_flow(&conn, id).ok().flatten();
    db::delete_flow(&conn, id).map_err(|e| e.to_string())?;
    if let Some(_f) = before {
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

#[tauri::command(async, rename_all = "snake_case")]
pub fn list_mock_rules(state: State<'_, AppState>, project_id: i64) -> Result<Vec<MockRule>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_mock_rules(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn save_mock_rule(state: State<'_, AppState>, rule: MockRule) -> Result<MockRule, String> {
    let saved = {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        db::save_mock_rule(&conn, &rule).map_err(|e| e.to_string())?
    };
    // 先释放 db 锁再刷新 Mock 规则缓存，保证运行中的服务立即生效
    state.core.mock.reload_rules();
    Ok(saved)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn delete_mock_rule(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        db::delete_mock_rule(&conn, id).map_err(|e| e.to_string())?;
    }
    state.core.mock.reload_rules();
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

#[tauri::command(async, rename_all = "snake_case")]
pub fn import_collection(state: State<'_, AppState>, project_id: i64, format: String, content: String) -> Result<ImportSummary, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let summary = convert::import_collection(&conn, project_id, &format, &content)?;
    drop(conn);
    state.core.update_settings(|s| s.last_project_id = summary.project_id).ok();
    Ok(summary)
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn export_project(state: State<'_, AppState>, project_id: i64, format: String) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    convert::export_project(&conn, project_id, &format)
}

// ---------------------------------------------------------------------------
// 接口文档
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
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
        "logs" => Ok(base.join("logs")),
        other => Err(format!("不支持的目录类型: {other}（可选 data/exports/logs）")),
    }
}

/// 用系统文件管理器打开应用自己的目录。
///
/// 走 Rust 侧 opener API 而非前端 `plugin:opener|open_path`：后者受 ACL 路径作用域限制，而数据目录在便携模式
/// （程序同目录）、用户目录回退与 `APISTUDIO_DB` 自定义路径下位置不固定，静态 scope 无法覆盖全部模式，
/// 在 ACL 里放开宽泛路径又会让前端具备打开任意路径的能力，因此收敛为只允许打开这两个受控目录。
#[tauri::command(async, rename_all = "snake_case")]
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

#[tauri::command(async, rename_all = "snake_case")]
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
// 分享包：导出分享包与导入为新项目（合并已移除，团队协作走 Git 工作区）
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn export_share(state: State<'_, AppState>, project_id: i64) -> Result<String, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::export_share(&conn, project_id)
}

#[tauri::command(async, rename_all = "snake_case")]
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

#[tauri::command(async, rename_all = "snake_case")]
pub fn generate_code(spec: RequestSpec, vars: Vec<KeyValue>, language: String) -> Result<String, String> {
    convert::generate_code(&spec, &vars, &language)
}

#[tauri::command(async, rename_all = "snake_case")]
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

// ---------------------------------------------------------------------------
// Cookie 罐（按项目隔离）
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn cookie_list(state: State<'_, AppState>, project_id: i64) -> Result<Vec<crate::cookies::StoredCookie>, String> {
    let core = core(&state);
    let engine = core.engine()?;
    Ok(engine.cookies.list(project_id))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn cookie_clear(state: State<'_, AppState>, project_id: i64) -> Result<(), String> {
    let core = core(&state);
    let engine = core.engine()?;
    engine.cookies.clear(project_id);
    Ok(())
}

// ---------------------------------------------------------------------------
// Agent 写操作审批
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn agent_approve_tool(id: String, approved: bool) -> bool {
    agent::resolve_tool_approval(&id, approved)
}

// ---------------------------------------------------------------------------
// Rust 侧压测（不经前端 IPC，每请求直接走 HTTP 执行链路）
// ---------------------------------------------------------------------------

#[derive(Debug, serde::Deserialize)]
pub struct PerfRunPayload {
    pub run_id: u64,
    #[serde(default)]
    pub api_id: Option<i64>,
    pub project_id: i64,
    pub env_id: i64,
    pub spec: RequestSpec,
    pub concurrency: usize,
    pub total: usize,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn perf_run(
    app: AppHandle,
    state: State<'_, AppState>,
    payload: PerfRunPayload,
) -> Result<crate::perf::PerfReport, String> {
    // 上限仅是防呆护栏：并发任务与请求在 Rust 侧预生成，1000 并发 / 10 万总量内的内存开销可控
    if !(1..=1000).contains(&payload.concurrency) {
        return Err("并发数需在 1–1000 之间".into());
    }
    if !(1..=100000).contains(&payload.total) {
        return Err("总请求数需在 1–100000 之间".into());
    }
    let core = core(&state);
    let engine = core.engine()?;
    let settings = core.settings()?;
    let (spec, env, project_id) = {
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
        (spec, env, project_id)
    };
    let cancel = crate::perf::register_run(payload.run_id);
    let run_id = payload.run_id;
    let app_for_progress = app.clone();
    let step = std::cmp::max(1, payload.total / 100);
    let progress: Arc<dyn Fn(usize, usize) + Send + Sync> = Arc::new(move |done: usize, total: usize| {
        if done == total || done % step == 0 {
            let _ = app_for_progress.emit("perf:progress", json!({ "run_id": run_id, "done": done, "total": total }));
        }
    });
    let report = crate::perf::run(
        engine,
        spec,
        settings.global_vars.clone(),
        env.vars.clone(),
        Some(project_id),
        payload.concurrency,
        payload.total,
        cancel,
        Some(progress),
    )
    .await;
    crate::perf::unregister_run(payload.run_id);
    Ok(report)
}

#[tauri::command(rename_all = "snake_case")]
pub fn perf_stop(run_id: u64) -> bool {
    crate::perf::cancel_run(run_id)
}


/// 全局搜索：项目 / 目录 / 接口的名称、描述与 URL 多关键字匹配，只读轻字段、不回填凭据。
#[tauri::command(async, rename_all = "snake_case")]
pub fn global_search(
    state: State<'_, AppState>,
    keyword: String,
    status: Option<String>,
    project_id: Option<i64>,
) -> Result<crate::search::SearchResult, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    crate::search::global_search(&conn, &keyword, status.as_deref(), project_id)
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
        assert_eq!(app_folder_path("logs", base).unwrap(), base.join("logs"));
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


#[tauri::command(async, rename_all = "snake_case")]
pub fn import_share_project(state: State<'_, AppState>, content: String, workspace_id: i64) -> Result<Project, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    collab::import_share_project(&conn, &content, workspace_id)
}


// ---------------------------------------------------------------------------
// 环境激活（按工作区记录）
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn active_env_id(state: State<'_, AppState>, project_id: Option<i64>) -> Result<i64, String> {
    use rusqlite::params;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let pid = match project_id {
        Some(p) if p != 0 => p,
        _ => state.core.settings().map(|s| s.last_project_id).unwrap_or(0),
    };
    let ws = crate::store::project_ws_id(&conn, pid);
    if ws != 0 {
        let cur: String = conn
            .query_row("SELECT active_env_uid FROM workspaces WHERE id = ?1", params![ws], |r| r.get(0))
            .unwrap_or_default();
        if cur.is_empty() {
            // 克隆或首次打开：默认选中该工作区的第一个环境并持久化
            let first = crate::db::workspace_active_env_id(&conn, ws);
            return crate::store::set_workspace_active_env(&conn, pid, first);
        }
    }
    Ok(crate::db::resolve_active_env_for_project(&conn, pid))
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn set_active_env(state: State<'_, AppState>, project_id: i64, env_id: i64) -> Result<i64, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    let saved = crate::store::set_workspace_active_env(&conn, project_id, env_id)?;
    drop(conn);
    state.core.update_settings(|s| s.active_env_id = saved).ok();
    Ok(saved)
}

// ---------------------------------------------------------------------------
// 凭据保护（加密覆盖与主密钥）
// ---------------------------------------------------------------------------

/// 当前主密钥保护载体与是否已生成主密钥（设置页“凭据保护”卡片展示用）。
#[tauri::command(async)]
pub fn secret_status(_state: State<'_, AppState>) -> Result<Value, String> {
    Ok(json!({
        "backend": crate::vault::backend(),
        "key_ready": crate::vault::key_ready(),
    }))
}

/// 清除某工作区在本机的全部加密覆盖文件，返回删除的文件数；凭据需重新录入。
#[tauri::command(async, rename_all = "snake_case")]
pub fn clear_workspace_secrets(state: State<'_, AppState>, workspace_id: Option<i64>) -> Result<usize, String> {
    let mut ws = workspace_id.unwrap_or(0);
    if ws == 0 {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        let pid = state.core.settings().map(|s| s.last_project_id).unwrap_or(0);
        let from_project = if pid > 0 { crate::store::project_ws_id(&conn, pid) } else { 0 };
        ws = if from_project != 0 { from_project } else { crate::store::default_workspace_id(&conn) };
    }
    let mut removed = 0usize;
    if ws != 0 {
        removed += crate::vault::clear_workspace(ws)?;
    }
    // 同时清除全局设置作用域的密文（模型 API Key），作为主密钥丢失后的统一修复入口
    removed += crate::vault::clear_global_settings()?;
    Ok(removed)
}

/// 重建主密钥：仅在数据目录没有任何已加密凭据时允许。
#[tauri::command(async)]
pub fn reset_keystore(_state: State<'_, AppState>) -> Result<(), String> {
    crate::vault::reset_keystore()
}
