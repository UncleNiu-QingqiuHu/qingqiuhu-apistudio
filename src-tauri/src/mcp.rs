//! MCP Server（Model Context Protocol），只使用 stdio 传输（换行分隔的 JSON-RPC 2.0），不监听任何端口。
//! 其它 Agent（如 Claude Code、Cursor、Codex 等）可以通过命令行拉起本程序并接入本工具集。

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::runtime::Core;
use crate::tools;

/// 支持的 MCP 协议版本（新 → 旧）；initialize 时优先回显客户端请求的版本。
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn server_name() -> String {
    "qingqiuhu-apistudio".into()
}

pub fn server_version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

fn ok_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn err_response(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

fn instructions() -> String {
    format!(
        "青丘湖 API Studio 的 MCP 工具集（v{}）。可以管理项目与接口、按环境变量发送 HTTP 请求、运行自动化测试集与流程测试、导入 OpenAPI/Postman、生成调用代码、启停本地 Mock 服务。数据保存在本机 SQLite，与桌面端共用同一个库。",
        server_version()
    )
}

fn initialize_response(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("");
    let version = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
        requested.to_string()
    } else {
        SUPPORTED_PROTOCOL_VERSIONS[0].to_string()
    };
    json!({
        "protocolVersion": version,
        "capabilities": {
            "tools": { "listChanged": false }
        },
        "serverInfo": { "name": server_name(), "version": server_version() },
        "instructions": instructions()
    })
}

/// 处理一条 JSON-RPC 消息。通知（无 id）返回 None；其余返回完整响应对象。
pub async fn handle_message(core: &Arc<Core>, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(|m| m.as_str());
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    // 没有 method 的响应类消息（client 对 server 请求的回复）直接忽略
    let Some(method) = method else {
        return None;
    };
    // 通知（notifications/initialized 等）无需响应
    if method.starts_with("notifications/") {
        return None;
    }
    let Some(id) = id else {
        // 带 method 但没有 id：按 JSON-RPC 是通知，不响应
        return None;
    };

    let response = match method {
        "initialize" => ok_response(id, initialize_response(&params)),
        "ping" => ok_response(id, json!({})),
        "tools/list" => {
            let list: Vec<Value> = tools::specs()
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema
                    })
                })
                .collect();
            ok_response(id, json!({ "tools": list }))
        }
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if name.is_empty() {
                err_response(id, -32602, "缺少参数 name")
            } else {
                match tools::dispatch(core, name, &args).await {
                    Ok(value) => {
                        let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into());
                        ok_response(
                            id,
                            json!({
                                "content": [{ "type": "text", "text": text }],
                                "structuredContent": value,
                                "isError": false
                            }),
                        )
                    }
                    Err(e) => ok_response(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": format!("工具执行失败: {e}") }],
                            "isError": true
                        }),
                    ),
                }
            }
        }
        "resources/list" => ok_response(id, json!({ "resources": [] })),
        "resources/templates/list" => ok_response(id, json!({ "resourceTemplates": [] })),
        "prompts/list" => ok_response(id, json!({ "prompts": [] })),
        "logging/setLevel" => ok_response(id, json!({})),
        other => err_response(id, -32601, format!("未知方法: {other}")),
    };
    Some(response)
}

/// 在给定 runtime 中运行 stdio 服务循环，直到 stdin 关闭。
pub async fn serve_stdio(core: Arc<Core>) -> Result<(), String> {
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = reader.next_line().await.map_err(|e| format!("读取 stdin 失败: {e}"))? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let resp = err_response(Value::Null, -32700, format!("JSON 解析失败: {e}"));
                let mut text = serde_json::to_string(&resp).map_err(|e| e.to_string())?;
                text.push('\n');
                stdout.write_all(text.as_bytes()).await.map_err(|e| format!("写入 stdout 失败: {e}"))?;
                stdout.flush().await.map_err(|e| format!("刷新 stdout 失败: {e}"))?;
                continue;
            }
        };

        // 支持 JSON-RPC 批量请求（数组）
        let responses: Vec<Value> = if let Some(batch) = msg.as_array() {
            let mut out = Vec::new();
            for item in batch {
                if let Some(r) = handle_message(&core, item).await {
                    out.push(r);
                }
            }
            out
        } else {
            handle_message(&core, &msg).await.into_iter().collect()
        };

        for resp in responses {
            let mut text = serde_json::to_string(&resp).map_err(|e| e.to_string())?;
            text.push('\n');
            stdout.write_all(text.as_bytes()).await.map_err(|e| format!("写入 stdout 失败: {e}"))?;
            stdout.flush().await.map_err(|e| format!("刷新 stdout 失败: {e}"))?;
        }
    }
    Ok(())
}

/// 供 `--mcp` 或独立 `apistudio-mcp` 二进制调用：创建运行时、打开默认数据库并阻塞运行 stdio 服务。
/// 所有诊断日志写 stderr，绝不污染 stdout（stdout 只承载 JSON-RPC 帧）。
pub fn run_stdio_from_env() {
    crate::runtime::init_data_dir();
    let db_path = crate::runtime::default_db_path();
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("[apistudio-mcp] 创建 tokio 运行时失败: {e}");
            std::process::exit(1);
        }
    };
    let core = match Core::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[apistudio-mcp] 初始化失败（{}）: {e}", db_path.display());
            std::process::exit(1);
        }
    };
    eprintln!(
        "[apistudio-mcp] 青丘湖 API Studio MCP stdio 服务已启动，数据库: {}",
        db_path.display()
    );
    if let Err(e) = rt.block_on(serve_stdio(core)) {
        eprintln!("[apistudio-mcp] 服务异常退出: {e}");
        std::process::exit(1);
    }
    // tokio 的 stdin 读取在 Windows 上会占用阻塞线程池，直接丢弃运行时会等待该线程而挂住；
    // stdin 关闭即代表客户端结束会话，所有响应已逐条 flush，这里显式退出。
    eprintln!("[apistudio-mcp] stdin 已关闭，服务退出");
    std::process::exit(0);
}

/// 给桌面端设置页展示的 MCP 客户端配置示例（stdio，不涉及任何网络端口）。
pub fn client_config_example(command: &str) -> Value {
    json!({
        "mcpServers": {
            "qingqiuhu-apistudio": {
                "command": command
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_core() -> (tempfile::TempDir, Arc<Core>) {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(&dir.path().join("test.db")).unwrap();
        (dir, core)
    }

    #[tokio::test]
    async fn initialize_and_tools_list() {
        let (_dir, core) = temp_core();
        let init = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }
        });
        let resp = handle_message(&core, &init).await.unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(resp["result"]["serverInfo"]["name"], "qingqiuhu-apistudio");
        assert!(resp["result"]["capabilities"]["tools"].is_object());

        // 未知协议版本回退到服务端最新支持版本
        let init_old = json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } });
        let resp_old = handle_message(&core, &init_old).await.unwrap();
        assert_eq!(resp_old["result"]["protocolVersion"], SUPPORTED_PROTOCOL_VERSIONS[0]);

        // 通知不产生响应
        let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle_message(&core, &notif).await.is_none());

        let list = handle_message(&core, &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" })).await.unwrap();
        let tools_arr = list["result"]["tools"].as_array().unwrap();
        assert!(tools_arr.len() >= 15, "工具数量不足: {}", tools_arr.len());
        assert!(tools_arr.iter().any(|t| t["name"] == "send_request"));
        assert!(tools_arr.iter().any(|t| t["name"] == "create_api"));
    }

    #[tokio::test]
    async fn tools_call_create_and_list_tree() {
        let (_dir, core) = temp_core();
        let create = json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "create_api", "arguments": { "name": "健康检查", "method": "GET", "url": "http://127.0.0.1:9/health" } }
        });
        let resp = handle_message(&core, &create).await.unwrap();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        let api_id = resp["result"]["structuredContent"]["api"]["id"].as_i64().unwrap();
        assert!(api_id > 0);
        assert!(resp["result"]["content"][0]["text"].as_str().unwrap().contains("健康检查"));

        let tree = handle_message(
            &core,
            &json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "list_tree", "arguments": {} } }),
        )
        .await
        .unwrap();
        let apis = tree["result"]["structuredContent"]["apis"].as_array().unwrap();
        // 首次建库会带一组示例接口，这里只校验新建的接口出现在接口树中
        let created_api = apis.iter().find(|a| a["id"].as_i64() == Some(api_id)).expect("新建接口应出现在接口树中");
        assert_eq!(created_api["url"], "http://127.0.0.1:9/health");
        assert!(apis.iter().any(|a| a["name"] == "用户列表"), "默认项目应包含示例接口");

        // 工具错误以 isError 返回，而不是协议错误
        let bad = handle_message(
            &core,
            &json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "get_api", "arguments": { "api_id": 9999 } } }),
        )
        .await
        .unwrap();
        assert_eq!(bad["result"]["isError"], true);
    }

    #[tokio::test]
    async fn unknown_method_returns_error() {
        let (_dir, core) = temp_core();
        let resp = handle_message(&core, &json!({ "jsonrpc": "2.0", "id": 7, "method": "foo/bar" })).await.unwrap();
        assert_eq!(resp["error"]["code"], -32601);
    }
}
