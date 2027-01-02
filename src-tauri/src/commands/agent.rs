//! 小青助理（Agent）相关命令：连接测试、对话、模型列表与写操作审批。

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use super::core;
use crate::agent;
use crate::model::*;
use crate::AppState;

#[tauri::command(rename_all = "snake_case")]
pub async fn test_agent_connection(cfg: AgentConfig) -> Result<String, String> {
    agent::test_connection(&cfg).await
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
// Agent 写操作审批
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub fn agent_approve_tool(id: String, approved: bool) -> bool {
    agent::resolve_tool_approval(&id, approved)
}

