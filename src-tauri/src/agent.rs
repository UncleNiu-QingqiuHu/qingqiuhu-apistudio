//! 内置 API Agent：基于 OpenAI 兼容的 /chat/completions 接口，通过工具调用操作接口、发请求、跑测试。

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::db;
use crate::http::truncate_chars;
use crate::model::*;
use crate::runtime::Core;
use crate::tools;

const SYSTEM_PROMPT: &str = r#"你是「青丘湖 ApiStudio」内置的 API Agent，服务于接口调试、自动化测试与接口文档维护。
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

/// 归一化思考强度取值：非法或缺失一律回落为 medium。
fn normalize_effort(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "low" => "low",
        "high" => "high",
        "max" | "xhigh" | "extreme" => "max",
        _ => "medium",
    }
}

/// 映射为 Chat Completions 请求体的 reasoning_effort 值；medium 不附带该参数以兼容不支持它的模型。
fn effort_param(value: &str) -> Option<&'static str> {
    match normalize_effort(value) {
        "low" => Some("low"),
        "high" => Some("high"),
        "max" => Some("xhigh"),
        _ => None,
    }
}

/// 上下文窗口只接受 300K / 600K / 900K，其它值回落为默认 600K。
fn normalize_context_tokens(value: i64) -> usize {
    match value {
        300_000 | 600_000 | 900_000 => value as usize,
        _ => 600_000,
    }
}

/// 粗略估算文本 token 数：CJK 字符按 1 token，其余字符按 4 字符约 1 token。
fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        let code = ch as u32;
        if matches!(code, 0x3000..=0x303F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    cjk + other.div_ceil(4)
}

fn message_tokens(msg: &Value) -> usize {
    let content = msg["content"].as_str().unwrap_or("");
    // 工具调用的参数与元信息一并计入
    estimate_tokens(content) + estimate_tokens(&msg["tool_calls"].to_string()) + 8
}

/// 在保留首条 system 提示的前提下，从最新消息往前累加直到上下文预算用尽，丢弃较早的历史。
fn trim_to_budget(messages: &[Value], budget_tokens: usize) -> Vec<Value> {
    let Some((first, rest)) = messages.split_first() else {
        return Vec::new();
    };
    let sys_tokens = message_tokens(first);
    let mut remain = budget_tokens.saturating_sub(sys_tokens);
    let mut kept_rev: Vec<Value> = Vec::new();
    for msg in rest.iter().rev() {
        let cost = message_tokens(msg);
        if cost > remain {
            // 最后一条消息就超出预算时按字符截断内容后保留，保证当前问题仍被发送
            if kept_rev.is_empty() && remain > 0 {
                let mut trimmed = msg.clone();
                let content = msg["content"].as_str().unwrap_or("");
                let keep_chars = remain.saturating_mul(2).max(200);
                let cut: String = content.chars().take(keep_chars).collect();
                trimmed["content"] = json!(cut);
                kept_rev.push(trimmed);
            }
            break;
        }
        remain -= cost;
        kept_rev.push(msg.clone());
    }
    kept_rev.reverse();
    let mut out = Vec::with_capacity(kept_rev.len() + 1);
    out.push(first.clone());
    out.extend(kept_rev);
    out
}

/// 解析 OpenAI 兼容 /models 响应中的模型 id 列表（去重并排序）。
fn parse_model_ids(data: &Value) -> Vec<String> {
    let mut ids: Vec<String> = data["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m["id"].as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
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
    let context_tokens = normalize_context_tokens(cfg.context_tokens);
    let mut traces: Vec<AgentToolTrace> = Vec::new();

    for _ in 0..max_steps {
        let budget_messages = trim_to_budget(&messages, context_tokens);
        let mut body = json!({
            "model": cfg.model,
            "messages": budget_messages,
            "tools": tool_defs,
            "tool_choice": "auto",
            "stream": false
        });
        if let Some(effort) = effort_param(&cfg.reasoning_effort) {
            body["reasoning_effort"] = json!(effort);
        }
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

/// 拉取模型服务商的可用模型列表：调用 OpenAI 兼容的 GET {base}/models。
pub async fn list_models(cfg: &AgentConfig) -> Result<Vec<String>, String> {
    let base_raw = cfg.base_url.trim().trim_end_matches('/');
    let base = base_raw.strip_suffix("/chat/completions").unwrap_or(base_raw).trim_end_matches('/');
    if base.is_empty() {
        return Err("请先填写 Base URL".into());
    }
    let local = base.contains("localhost") || base.contains("127.0.0.1");
    if cfg.api_key.trim().is_empty() && !local {
        return Err("请先填写 API Key".into());
    }
    let endpoint = if base.ends_with("/models") { base.to_string() } else { format!("{base}/models") };
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("初始化模型客户端失败: {e}"))?;
    let mut req = client.get(&endpoint).header("Accept", "application/json");
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("获取模型列表失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("读取模型列表响应失败: {e}"))?;
    if !status.is_success() {
        return Err(format!("模型接口返回 {}: {}", status.as_u16(), truncate_chars(&text, 300)));
    }
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("模型列表响应不是合法 JSON: {e}"))?;
    let models = parse_model_ids(&data);
    if models.is_empty() {
        return Err("模型接口未返回任何可用模型".into());
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_normalization_falls_back_to_medium() {
        assert_eq!(normalize_effort(""), "medium");
        assert_eq!(normalize_effort("unknown"), "medium");
        assert_eq!(normalize_effort(" LOW "), "low");
        assert_eq!(normalize_effort("high"), "high");
        assert_eq!(normalize_effort("max"), "max");
        assert_eq!(normalize_effort("xhigh"), "max");
        assert_eq!(normalize_effort("extreme"), "max");
    }

    #[test]
    fn effort_maps_to_chat_completions_param() {
        assert_eq!(effort_param("low"), Some("low"));
        assert_eq!(effort_param("medium"), None);
        assert_eq!(effort_param("high"), Some("high"));
        assert_eq!(effort_param("max"), Some("xhigh"));
        assert_eq!(effort_param(""), None);
    }

    #[test]
    fn agent_config_defaults_to_medium_effort() {
        assert_eq!(AgentConfig::default().reasoning_effort, "medium");
        // 旧版本保存的设置缺少该字段时应回落为 default 的 medium
        let parsed: AgentConfig = serde_json::from_str(r#"{"base_url":"http://127.0.0.1:11434/v1","model":"qwen"}"#).unwrap();
        assert_eq!(parsed.reasoning_effort, "medium");
        assert_eq!(parsed.context_tokens, 600_000);
        assert_eq!(parsed.model, "qwen");
    }

    #[test]
    fn context_window_only_accepts_three_tiers() {
        assert_eq!(normalize_context_tokens(300_000), 300_000);
        assert_eq!(normalize_context_tokens(600_000), 600_000);
        assert_eq!(normalize_context_tokens(900_000), 900_000);
        assert_eq!(normalize_context_tokens(0), 600_000);
        assert_eq!(normalize_context_tokens(123_456), 600_000);
    }

    #[test]
    fn estimate_tokens_counts_cjk_and_ascii() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcdefgh"), 2);
        assert_eq!(estimate_tokens("中文测试"), 4);
    }

    #[test]
    fn trim_keeps_system_and_newest_within_budget() {
        let messages = vec![
            json!({ "role": "system", "content": "sys" }),
            json!({ "role": "user", "content": "a".repeat(400) }),
            json!({ "role": "assistant", "content": "b".repeat(400) }),
            json!({ "role": "user", "content": "最新的问题" }),
        ];
        // 预算仅够 system + 最新一条
        let trimmed = trim_to_budget(&messages, 20);
        assert_eq!(trimmed[0]["role"], "system");
        assert_eq!(trimmed.len(), 2);
        assert_eq!(trimmed[1]["content"], "最新的问题");
    }

    #[test]
    fn trim_truncates_oversized_last_message() {
        let messages = vec![
            json!({ "role": "system", "content": "sys" }),
            json!({ "role": "user", "content": "x".repeat(4000) }),
        ];
        let trimmed = trim_to_budget(&messages, 40);
        assert_eq!(trimmed.len(), 2);
        let kept = trimmed[1]["content"].as_str().unwrap();
        assert!(kept.len() < 4000, "超长消息应被截断: {}", kept.len());
        assert!(kept.len() >= 200);
    }

    #[test]
    fn parse_model_ids_sorts_and_dedups() {
        let data = json!({ "data": [
            { "id": "qwen-plus" },
            { "id": "gpt-4o" },
            { "id": "gpt-4o" },
            { "id": " " },
            { "object": "model" }
        ]});
        assert_eq!(parse_model_ids(&data), vec!["gpt-4o".to_string(), "qwen-plus".to_string()]);
        assert!(parse_model_ids(&json!({})).is_empty());
    }
}
