//! Tauri 命令：前端通过 invoke 调用。所有参数名统一 snake_case（命令标注 rename_all = "snake_case"）。

use std::sync::Arc;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::agent;
use crate::convert;
use crate::db;
use crate::http::{self, EngineVars};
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
    db::save_folder(&conn, &folder).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_folder(&conn, id).map_err(|e| e.to_string())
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
    db::save_api(&conn, &api).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_api(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_api(&conn, id).map_err(|e| e.to_string())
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
    db::save_environment(&conn, &env).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_environment(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_environment(&conn, id).map_err(|e| e.to_string())?;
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
    let env = {
        let conn = core.db.lock().map_err(|e| e.to_string())?;
        runner::resolve_env(&conn, &settings, payload.env_id)?
    };
    let outcome = http::execute(
        &engine,
        &payload.spec,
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
    db::save_test_case(&conn, &case).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_test_case(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_test_case(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_test_suites(state: State<'_, AppState>, project_id: i64) -> Result<Vec<TestSuite>, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::list_test_suites(&conn, project_id).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_test_suite(state: State<'_, AppState>, suite: TestSuite) -> Result<TestSuite, String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::save_test_suite(&conn, &suite).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_test_suite(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_test_suite(&conn, id).map_err(|e| e.to_string())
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
    db::save_flow(&conn, &flow).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_flow(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_flow(&conn, id).map_err(|e| e.to_string())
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
    db::save_mock_rule(&conn, &rule).map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_mock_rule(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    db::delete_mock_rule(&conn, id).map_err(|e| e.to_string())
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
