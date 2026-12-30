//! 内置 API Agent：基于 OpenAI 兼容的 /chat/completions 接口，通过工具调用操作接口、发请求、跑测试。

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::db;
use crate::http::truncate_chars;
use crate::model::*;
use crate::runtime::Core;
use crate::tools;

const SYSTEM_PROMPT: &str = r#"你是「青丘湖 API Studio」内置的 API Agent，服务于接口调试、自动化测试与接口文档维护。
工作方式：
1. 先用 list_projects / list_tree / get_api 了解现有项目与接口，不要凭空猜测 id。
2. 需要验证接口时调用 send_request 实际发送请求，依据真实的状态码、响应体和断言结果下结论，不要编造结果。
3. 创建或修改接口时，URL 与参数可使用 {{变量}} 引用环境变量；需要登录态等串联场景时，在后执行脚本里用 pm.environment.set 保存变量。
4. 断言可用接口自带的 assertions 字段（source: status_code / response_time / body / jsonpath / header；operator: eq / neq / contains / not_contains / regex / gt / lt / gte / lte / exists / not_exists / is_json）。
5. 回答用简体中文，先给结论再给依据；涉及具体接口时带上接口 id、方法与 URL。"#;

fn build_context(core: &Arc<Core>) -> String {
    let Ok(settings) = core.settings() else {
        return String::new();
    };
    let Ok(conn) = core.db.lock() else {
        return String::new();
    };
    let projects = db::list_projects(&conn).unwrap_or_default();
    let envs = db::list_environments(&conn).unwrap_or_default();
    let active_env = envs
        .iter()
        .find(|e| e.id == settings.active_env_id)
        .or_else(|| envs.first())
        .map(|e| format!("{}（id={}）", e.name, e.id))
        .unwrap_or_else(|| "无".into());
    let proj_text = if projects.is_empty() {
        "无".to_string()
    } else {
        projects
            .iter()
            .map(|p| {
                let n = db::list_apis(&conn, p.id).map(|a| a.len()).unwrap_or(0);
                format!("{}(id={}, 接口 {} 个)", p.name, p.id, n)
            })
            .collect::<Vec<_>>()
            .join("；")
    };
    format!("当前上下文：项目 [{proj_text}]；激活环境：{active_env}。")
}

fn emit(emit: Option<&(dyn Fn(Value) + Send + Sync)>, event: Value) {
    if let Some(f) = emit {
        f(event);
    }
}

/// 运行一轮 Agent 对话：把历史消息交给模型，循环执行工具调用，直到模型给出最终回复。
pub async fn chat(
    core: &Arc<Core>,
    history: &[AgentMessage],
    emit_fn: Option<&(dyn Fn(Value) + Send + Sync)>,
) -> Result<AgentReply, String> {
    let settings = core.settings()?;
    let cfg = settings.agent.clone();
    let base = cfg.base_url.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("尚未配置模型 Base URL，请在「设置 → API Agent」中填写".into());
    }
    let local = base.contains("localhost") || base.contains("127.0.0.1");
    if cfg.api_key.trim().is_empty() && !local {
        return Err("尚未配置模型 API Key，请在「设置 → API Agent」中填写（本地 Ollama 服务可留空）".into());
    }
    let endpoint = if base.ends_with("/chat/completions") { base.clone() } else { format!("{base}/chat/completions") };

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|e| format!("初始化模型客户端失败: {e}"))?;

    let tool_defs: Vec<Value> = tools::specs()
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": { "name": t.name, "description": t.description, "parameters": t.input_schema }
            })
        })
        .collect();

    let context = build_context(core);
    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": format!("{SYSTEM_PROMPT}\n\n{context}") })];
    for m in history {
        if (m.role == "user" || m.role == "assistant") && !m.content.trim().is_empty() {
            messages.push(json!({ "role": m.role, "content": m.content }));
        }
    }
    if messages.len() == 1 {
        return Err("对话内容为空".into());
    }

    let max_steps = cfg.max_steps.clamp(1, 24) as usize;
    let mut traces: Vec<AgentToolTrace> = Vec::new();

    for _ in 0..max_steps {
        let body = json!({
            "model": cfg.model,
            "messages": messages,
            "tools": tool_defs,
            "tool_choice": "auto",
            "temperature": cfg.temperature,
            "stream": false
        });
        let mut req = client.post(&endpoint).header("Content-Type", "application/json").json(&body);
        if !cfg.api_key.trim().is_empty() {
            req = req.bearer_auth(cfg.api_key.trim());
        }
        let resp = req.send().await.map_err(|e| format!("调用模型接口失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| format!("读取模型响应失败: {e}"))?;
        if !status.is_success() {
            return Err(format!("模型接口返回 {}: {}", status.as_u16(), truncate_chars(&text, 600)));
        }
        let data: Value = serde_json::from_str(&text).map_err(|e| format!("模型响应不是合法 JSON: {e}"))?;
        let msg = data["choices"][0]["message"].clone();
        if msg.is_null() {
            return Err(format!("模型响应缺少 choices[0].message: {}", truncate_chars(&text, 400)));
        }
        let tool_calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        if tool_calls.is_empty() {
            let content = msg["content"].as_str().unwrap_or("").to_string();
            emit(emit_fn, json!({ "type": "assistant", "content": content }));
            return Ok(AgentReply { content, steps: traces, model: cfg.model });
        }

        if let Some(c) = msg["content"].as_str() {
            if !c.trim().is_empty() {
                emit(emit_fn, json!({ "type": "assistant_text", "content": c }));
            }
        }
        let mut assistant_msg = json!({ "role": "assistant", "content": msg["content"].as_str().unwrap_or(""), "tool_calls": tool_calls });
        if assistant_msg["content"].is_null() {
            assistant_msg["content"] = json!("");
        }
        messages.push(assistant_msg);

        for tc in &tool_calls {
            let id = tc["id"].as_str().unwrap_or("").to_string();
            let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
            let raw_args = tc["function"]["arguments"].as_str().unwrap_or("{}");
            let args: Value = serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));
            emit(emit_fn, json!({ "type": "tool_call", "id": id, "name": name, "arguments": args }));

            let (ok, result_value) = match tools::dispatch(core, &name, &args).await {
                Ok(v) => (true, v),
                Err(e) => (false, json!({ "error": e })),
            };
            let result_text = serde_json::to_string(&result_value).unwrap_or_else(|_| "{}".into());
            let preview = truncate_chars(&result_text, 6000);
            emit(emit_fn, json!({ "type": "tool_result", "id": id, "name": name, "ok": ok, "result": preview }));
            traces.push(AgentToolTrace { name: name.clone(), arguments: args, result: preview, ok });
            messages.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": truncate_chars(&result_text, 24_000)
            }));
        }
    }

    Err(format!("已达到最大工具调用轮数（{max_steps}），请缩小任务范围或调大设置中的最大轮数后重试"))
}

/// 测试模型连通性：发送一条极短的对话请求。
pub async fn test_connection(cfg: &AgentConfig) -> Result<String, String> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Base URL 不能为空".into());
    }
    let endpoint = if base.ends_with("/chat/completions") { base.to_string() } else { format!("{base}/chat/completions") };
    let client = reqwest::Client::builder().timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
    let body = json!({
        "model": cfg.model,
        "messages": [{ "role": "user", "content": "ping" }],
        "max_tokens": 8,
        "stream": false
    });
    let mut req = client.post(&endpoint).header("Content-Type", "application/json").json(&body);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("连接失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if status.is_success() {
        let model = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["model"].as_str().map(|s| s.to_string())).unwrap_or_else(|| cfg.model.clone());
        Ok(format!("连接成功，模型: {model}"))
    } else {
        Err(format!("模型接口返回 {}: {}", status.as_u16(), truncate_chars(&text, 300)))
    }
}
