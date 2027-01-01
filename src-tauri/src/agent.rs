//! 内置 API Agent：基于 OpenAI 兼容的 /chat/completions 接口，通过工具调用操作接口、发请求、跑测试。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::oneshot;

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
    let active_id = db::resolve_active_env_for_project(&conn, settings.last_project_id);
    let active_env = envs
        .iter()
        .find(|e| e.id == active_id)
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

/// 写类工具集合：会新增、修改或删除项目 / 接口 / 环境 / Mock 服务，执行前需用户确认。
const WRITE_TOOLS: &[&str] = &[
    "create_project",
    "create_api",
    "update_api",
    "delete_api",
    "upsert_environment",
    "import_openapi",
    "mock_start",
    "mock_stop",
];

/// 判断工具是否属于写类工具（需要用户确认）。
fn is_write_tool(name: &str) -> bool {
    WRITE_TOOLS.contains(&name)
}

/// 等待审批的挂起表：key 是 tool_call id。
static PENDING_APPROVALS: OnceLock<Mutex<HashMap<String, oneshot::Sender<bool>>>> = OnceLock::new();

fn pending_approvals() -> &'static Mutex<HashMap<String, oneshot::Sender<bool>>> {
    PENDING_APPROVALS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 前端命令调用：对指定的待审批工具调用给出允许/拒绝；返回是否找到该挂起项。
pub fn resolve_tool_approval(id: &str, approved: bool) -> bool {
    let removed = {
        let mut map = pending_approvals().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(id)
    };
    match removed {
        Some(tx) => {
            let _ = tx.send(approved);
            true
        }
        None => false,
    }
}

/// 审批等待时长上限：超过该时长未收到前端决定则视为拒绝。
const APPROVAL_TIMEOUT_SECS: u64 = 300;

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

/// 构造调用模型服务商的 HTTP 客户端：连接超时统一 20 秒，整体超时由调用方按场景指定。
fn model_client(total_secs: u64) -> Result<reqwest::Client, String> {
    crate::runtime::ensure_crypto_provider();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(total_secs))
        .build()
        .map_err(|e| format!("初始化模型客户端失败: {e}"))
}

/// Chat Completions 端点：Base URL 已写到 `/chat/completions` 时原样使用，否则追加。
/// 判断 Base URL 是否指向本机服务（S4）：用 Url 解析后比对 host_str，而不是对整个字符串做子串匹配，
/// 避免 `https://evil.com/?host=127.0.0.1` 一类拼接被误判为本地服务而跳过 API Key 校验。
/// 无法解析或无 host 的输入（如 `ollama` 这类裸主机名）按非本地处理，行为从紧。
fn base_url_is_local(base: &str) -> bool {
    let candidate = if base.contains("://") {
        base.to_string()
    } else {
        format!("http://{base}")
    };
    match url::Url::parse(candidate.trim()) {
        Ok(u) => matches!(u.host_str(), Some(h) if h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1" || h == "::1" || h == "[::1]"),
        Err(_) => false,
    }
}

fn chat_endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") { base.to_string() } else { format!("{base}/chat/completions") }
}

/// 模型列表端点：兼容 Base URL 写成 `/chat/completions` 或 `/models` 的情况。
fn models_endpoint(base_url: &str) -> String {
    let base_raw = base_url.trim().trim_end_matches('/');
    let base = base_raw.strip_suffix("/chat/completions").unwrap_or(base_raw).trim_end_matches('/');
    if base.ends_with("/models") { base.to_string() } else { format!("{base}/models") }
}

/// 解析 OpenAI 兼容 `/models` 响应中的模型 id 列表（去重并排序）。
///
/// 除标准的 `data[].id` 外，兼容部分服务商返回的 `data[].name`、`models[]`、顶层数组以及字符串数组。
fn parse_model_ids(data: &Value) -> Vec<String> {
    fn collect(arr: &[Value], out: &mut Vec<String>) {
        for item in arr {
            let id = match item {
                Value::String(s) => Some(s.trim().to_string()),
                Value::Object(m) => m
                    .get("id")
                    .and_then(|v| v.as_str())
                    .or_else(|| m.get("name").and_then(|v| v.as_str()))
                    .map(|s| s.trim().to_string()),
                _ => None,
            };
            if let Some(id) = id.filter(|s| !s.is_empty()) {
                out.push(id);
            }
        }
    }
    let mut ids = Vec::new();
    if let Some(arr) = data.as_array() {
        collect(arr, &mut ids);
    } else {
        for key in ["data", "models"] {
            if let Some(arr) = data.get(key).and_then(|v| v.as_array()) {
                collect(arr, &mut ids);
            }
        }
    }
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
    let local = base_url_is_local(&base);
    if cfg.api_key.trim().is_empty() && !local {
        return Err("尚未配置模型 API Key，请在「设置 → API Agent」中填写（本地 Ollama 服务可留空）".into());
    }
    let endpoint = chat_endpoint(&cfg.base_url);

    let client = model_client(240)?;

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
        let resp = req.send().await.map_err(|e| format!("调用模型接口失败: {}", crate::runtime::error_chain(&e)))?;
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

            let mut approved = true;
            if cfg.confirm_writes && is_write_tool(&name) {
                // 优先复用模型给出的 tool_call id，缺失时生成唯一审批 key
                let key = if id.trim().is_empty() {
                    format!("approval-{}", uuid::Uuid::new_v4())
                } else {
                    id.clone()
                };
                emit(
                    emit_fn,
                    json!({ "type": "tool_approval", "id": key, "name": name, "arguments": args }),
                );
                let (tx, rx) = oneshot::channel::<bool>();
                {
                    let mut map = pending_approvals().lock().unwrap_or_else(|e| e.into_inner());
                    map.insert(key.clone(), tx);
                }
                let decision = tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), rx).await;
                // 无论允许、拒绝、超时还是通道关闭，都清理挂起项防止泄漏
                {
                    let mut map = pending_approvals().lock().unwrap_or_else(|e| e.into_inner());
                    map.remove(&key);
                }
                approved = matches!(decision, Ok(Ok(true)));
                emit(
                    emit_fn,
                    json!({ "type": "tool_approval_result", "id": key, "approved": approved }),
                );
            }

            let (ok, result_value) = if approved {
                match tools::dispatch(core, &name, &args).await {
                    Ok(v) => (true, v),
                    Err(e) => (false, json!({ "error": e })),
                }
            } else {
                (false, json!({ "error": "用户拒绝了该写操作（写操作需确认）" }))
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
///
/// 与对话共用端点规则与客户端超时设置；请求体不附带 `max_tokens` / `max_completion_tokens`，因为新模型
/// （gpt-5、o 系列等）已不再接受 `max_tokens`，而部分厂商又不识别 `max_completion_tokens`，省略 token 上限
/// 是兼容面最广的写法，ping 的回复本身也很短。
pub async fn test_connection(cfg: &AgentConfig) -> Result<String, String> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("Base URL 不能为空".into());
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err("请先填写模型名称".into());
    }
    let endpoint = chat_endpoint(&cfg.base_url);
    let client = model_client(120)?;
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "ping" }],
        "stream": false
    });
    let mut req = client.post(&endpoint).header("Content-Type", "application/json").json(&body);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("连接失败（POST {endpoint}）: {}", crate::runtime::error_chain(&e)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if status.is_success() {
        let model = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
            .ok()
            .and_then(|v| v["model"].as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| cfg.model.clone());
        Ok(format!("连接成功，模型: {model}"))
    } else {
        let hint = match status.as_u16() {
            401 | 403 => "，请检查 API Key 是否正确",
            404 => "，请检查 Base URL 是否包含正确的版本路径（例如 /v1）",
            _ => "",
        };
        Err(format!("模型接口返回 {}（POST {endpoint}）{hint}: {}", status.as_u16(), truncate_chars(&text, 300)))
    }
}

/// 拉取模型服务商的可用模型列表：调用 OpenAI 兼容的 GET {base}/models。
pub async fn list_models(cfg: &AgentConfig) -> Result<Vec<String>, String> {
    let base_raw = cfg.base_url.trim().trim_end_matches('/');
    let base = base_raw.strip_suffix("/chat/completions").unwrap_or(base_raw).trim_end_matches('/');
    if base.is_empty() {
        return Err("请先填写 Base URL".into());
    }
    let local = base_url_is_local(base);
    if cfg.api_key.trim().is_empty() && !local {
        return Err("请先填写 API Key".into());
    }
    let endpoint = models_endpoint(&cfg.base_url);
    let client = model_client(60)?;
    let mut req = client.get(&endpoint).header("Accept", "application/json");
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("获取模型列表失败（GET {endpoint}）: {}", crate::runtime::error_chain(&e)))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("读取模型列表响应失败（GET {endpoint}）: {e}"))?;
    if !status.is_success() {
        let code = status.as_u16();
        if matches!(code, 404 | 405 | 501) {
            return Err(format!(
                "服务商未提供模型列表接口（GET {endpoint} 返回 {code}），请直接在「模型」输入框中手动填写模型名"
            ));
        }
        return Err(format!("模型接口返回 {code}（GET {endpoint}）: {}", truncate_chars(&text, 300)));
    }
    let data: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("模型列表响应不是合法 JSON（GET {endpoint}）: {e}"))?;
    let models = parse_model_ids(&data);
    if models.is_empty() {
        return Err(format!(
            "模型接口未返回任何可用模型（GET {endpoint}），请确认该服务商支持 /models 或直接在「模型」输入框中手动填写模型名"
        ));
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
    fn local_base_url_detection_uses_host_not_substring() {
        // S4：host 解析判断本地服务，URL 任意位置的子串不得造成误判
        assert!(base_url_is_local("http://127.0.0.1:11434/v1"));
        assert!(base_url_is_local("http://localhost:11434"));
        assert!(base_url_is_local("http://LOCALHOST:11434"));
        assert!(base_url_is_local("http://[::1]:11434"));
        assert!(!base_url_is_local("ollama")); // 裸主机名补全 scheme 后 host 为 ollama，按非本地处理（从紧）
        assert!(!base_url_is_local("https://evil.com/?host=127.0.0.1"));
        assert!(!base_url_is_local("https://127.0.0.1.evil.com"));
        assert!(!base_url_is_local("https://api.openai.com/v1"));
        assert!(!base_url_is_local("https://localhost.evil.com"));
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

    #[test]
    fn endpoints_accept_base_variants() {
        assert_eq!(chat_endpoint("https://api.example.com/v1"), "https://api.example.com/v1/chat/completions");
        assert_eq!(chat_endpoint("https://api.example.com/v1/"), "https://api.example.com/v1/chat/completions");
        assert_eq!(
            chat_endpoint("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1/chat/completions"
        );
        assert_eq!(models_endpoint("https://api.example.com/v1"), "https://api.example.com/v1/models");
        assert_eq!(models_endpoint("https://api.example.com/v1/"), "https://api.example.com/v1/models");
        assert_eq!(
            models_endpoint("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1/models"
        );
        assert_eq!(models_endpoint("https://api.example.com/v1/models/"), "https://api.example.com/v1/models");
    }

    #[test]
    fn confirm_writes_defaults_to_true() {
        assert!(AgentConfig::default().confirm_writes);
        // 旧版本保存的设置缺少该字段时应回落为 true
        let parsed: AgentConfig = serde_json::from_str(r#"{"base_url":"http://127.0.0.1:11434/v1","model":"qwen"}"#).unwrap();
        assert!(parsed.confirm_writes);
        let off: AgentConfig = serde_json::from_str(r#"{"confirm_writes":false}"#).unwrap();
        assert!(!off.confirm_writes);
    }

    #[test]
    fn write_tool_classification() {
        for name in [
            "create_project",
            "create_api",
            "update_api",
            "delete_api",
            "upsert_environment",
            "import_openapi",
            "mock_start",
            "mock_stop",
        ] {
            assert!(is_write_tool(name), "{name} 应判定为写类工具");
        }
        for name in [
            "list_projects",
            "list_tree",
            "list_environments",
            "list_history",
            "get_api",
            "search_apis",
            "send_request",
            "run_test_suite",
            "run_flow",
            "generate_code",
            "parse_curl",
            "mock_status",
            "unknown_tool",
        ] {
            assert!(!is_write_tool(name), "{name} 不应判定为写类工具");
        }
    }

    #[test]
    fn resolve_unknown_approval_returns_false() {
        assert!(!resolve_tool_approval("no-such-approval-id", true));
        assert!(!resolve_tool_approval("", false));
    }

    #[test]
    fn approval_channel_delivers_decision_once() {
        let key = format!("test-approval-{}", uuid::Uuid::new_v4());
        let (tx, mut rx) = oneshot::channel::<bool>();
        pending_approvals()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), tx);

        assert!(resolve_tool_approval(&key, true));
        assert_eq!(rx.try_recv(), Ok(true));
        // 已消费的挂起项再次审批应返回 false
        assert!(!resolve_tool_approval(&key, true));
    }

    #[test]
    fn approval_channel_supports_reject() {
        let key = format!("test-approval-{}", uuid::Uuid::new_v4());
        let (tx, mut rx) = oneshot::channel::<bool>();
        pending_approvals()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), tx);

        assert!(resolve_tool_approval(&key, false));
        assert_eq!(rx.try_recv(), Ok(false));
        assert!(!resolve_tool_approval(&key, false));
    }

    #[test]
    fn parse_model_ids_accepts_provider_variants() {
        let by_name = json!({ "data": [{ "name": "m1" }, { "id": "m2" }, " m1 "] });
        assert_eq!(parse_model_ids(&by_name), vec!["m1".to_string(), "m2".to_string()]);
        let models_key = json!({ "models": [{ "name": "a" }, { "id": "b" }] });
        assert_eq!(parse_model_ids(&models_key), vec!["a".to_string(), "b".to_string()]);
        let top = json!(["x", { "id": "y" }]);
        assert_eq!(parse_model_ids(&top), vec!["x".to_string(), "y".to_string()]);
    }
}
