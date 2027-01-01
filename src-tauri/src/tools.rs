//! 共享工具层：API Agent 与 MCP（stdio）使用同一套工具定义与执行逻辑。

use std::sync::Arc;

use serde_json::{Value, json};

use crate::convert;
use crate::db;
use crate::http::{self, EngineVars, truncate_chars};
use crate::inherit;
use crate::model::*;
use crate::runner;
use crate::runtime::Core;

pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

fn kv_list_schema(desc: &str) -> Value {
    json!({
        "type": "array",
        "description": desc,
        "items": {
            "type": "object",
            "properties": {
                "key": { "type": "string" },
                "value": { "type": "string" },
                "enabled": { "type": "boolean", "default": true }
            },
            "required": ["key", "value"]
        }
    })
}

/// 全部工具定义（给 LLM 的 function schema 与 MCP tools/list 共用）。
pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "list_projects",
            description: "列出所有项目（id、名称、描述、更新时间）。",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "create_project",
            description: "新建一个项目，返回项目对象（含 id）。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "项目名称" },
                    "description": { "type": "string", "description": "项目描述" }
                },
                "required": ["name"]
            }),
        },
        ToolSpec {
            name: "list_tree",
            description: "列出指定项目下的目录与接口摘要（接口含 id、名称、方法、URL、所属目录）。",
            input_schema: json!({
                "type": "object",
                "properties": { "project_id": { "type": "integer", "description": "项目 id，0 表示使用默认/最近项目" } }
            }),
        },
        ToolSpec {
            name: "get_api",
            description: "读取一个接口的完整定义：方法、URL、query、headers、cookies、认证、body、预/后脚本、断言。凭据字段（认证五项与环境 secret 变量）默认以 ****** 脱敏返回，不会暴露明文。",
            input_schema: json!({
                "type": "object",
                "properties": { "api_id": { "type": "integer" } },
                "required": ["api_id"]
            }),
        },
        ToolSpec {
            name: "create_api",
            description: "在指定项目/目录下创建接口。可只填 name/method/url，也可带 headers、query、body、auth、脚本与断言。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "integer", "description": "项目 id，0 表示默认项目" },
                    "folder_id": { "type": "integer", "description": "目录 id，0 表示根目录" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "method": { "type": "string", "description": "GET/POST/PUT/DELETE/PATCH 等" },
                    "url": { "type": "string", "description": "请求 URL，支持 {{变量}}" },
                    "headers": kv_list_schema("请求头"),
                    "query": kv_list_schema("URL 查询参数"),
                    "cookies": kv_list_schema("Cookie"),
                    "body_type": { "type": "string", "enum": ["none", "json", "xml", "html", "text", "form_data", "urlencoded", "binary", "graphql"] },
                    "body": { "type": "string" },
                    "form_data": kv_list_schema("multipart 表单字段"),
                    "urlencoded": kv_list_schema("urlencoded 表单字段"),
                    "auth": { "type": "object", "description": "认证配置：{auth_type:none|bearer|basic|apikey|oauth2, bearer_token, api_key_name, api_key_value, api_key_in, ...}" },
                    "pre_script": { "type": "string", "description": "预执行 JS 脚本（pm.* API）" },
                    "post_script": { "type": "string", "description": "后执行 JS 脚本（pm.response / pm.test / pm.expect）" },
                    "assertions": {
                        "type": "array",
                        "description": "断言列表：{source: status_code|response_time|body|jsonpath|header, target, operator: eq|neq|contains|not_contains|regex|gt|lt|gte|lte|exists|not_exists|is_json, value}",
                        "items": { "type": "object" }
                    }
                },
                "required": ["name", "url"]
            }),
        },
        ToolSpec {
            name: "update_api",
            description: "更新已有接口的字段（只传需要修改的字段），返回更新后的完整接口。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "api_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "folder_id": { "type": "integer" },
                    "method": { "type": "string" },
                    "url": { "type": "string" },
                    "headers": kv_list_schema("请求头"),
                    "query": kv_list_schema("URL 查询参数"),
                    "cookies": kv_list_schema("Cookie"),
                    "body_type": { "type": "string" },
                    "body": { "type": "string" },
                    "form_data": kv_list_schema("multipart 表单字段"),
                    "urlencoded": kv_list_schema("urlencoded 表单字段"),
                    "auth": { "type": "object" },
                    "pre_script": { "type": "string" },
                    "post_script": { "type": "string" },
                    "assertions": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["api_id"]
            }),
        },
        ToolSpec {
            name: "delete_api",
            description: "删除指定接口。",
            input_schema: json!({
                "type": "object",
                "properties": { "api_id": { "type": "integer" } },
                "required": ["api_id"]
            }),
        },
        ToolSpec {
            name: "send_request",
            description: "发送一次 HTTP 请求并返回状态码、耗时、响应头、响应体（超长会截断）、脚本日志与断言/测试结果。可传 api_id 复用接口定义（并可用参数覆盖），也可直接给 method+url 发临时请求。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "api_id": { "type": "integer", "description": "可选：按已保存接口发送" },
                    "method": { "type": "string" },
                    "url": { "type": "string" },
                    "headers": kv_list_schema("请求头（覆盖接口原有 headers）"),
                    "query": kv_list_schema("查询参数（覆盖接口原有 query）"),
                    "body_type": { "type": "string" },
                    "body": { "type": "string" },
                    "auth": { "type": "object" },
                    "env_id": { "type": "integer", "description": "环境 id，0 表示当前激活环境" },
                    "save_history": { "type": "boolean", "default": true }
                }
            }),
        },
        ToolSpec {
            name: "list_environments",
            description: "列出所有环境及变量；标记 secret 的变量值默认以 ****** 脱敏返回。",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "upsert_environment",
            description: "按名称创建或更新环境变量表（同名环境覆盖 vars）。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "vars": kv_list_schema("环境变量列表")
                },
                "required": ["name", "vars"]
            }),
        },
        ToolSpec {
            name: "run_test_suite",
            description: "运行自动化测试集并返回汇总报告（通过/失败/每个用例的断言明细）。",
            input_schema: json!({
                "type": "object",
                "properties": { "suite_id": { "type": "integer" } },
                "required": ["suite_id"]
            }),
        },
        ToolSpec {
            name: "run_flow",
            description: "运行流程测试（多步骤接口串联、变量提取与断言），返回每步结果。",
            input_schema: json!({
                "type": "object",
                "properties": { "flow_id": { "type": "integer" } },
                "required": ["flow_id"]
            }),
        },
        ToolSpec {
            name: "list_history",
            description: "列出最近的请求历史记录。",
            input_schema: json!({
                "type": "object",
                "properties": { "limit": { "type": "integer", "description": "默认 20，最大 200" } }
            }),
        },
        ToolSpec {
            name: "search_apis",
            description: "按关键字模糊搜索接口：名称、URL、描述、HTTP 方法与所属项目名都参与匹配，支持空格分词的多关键字 AND 匹配；keyword 为空时列出接口清单。返回接口摘要与所属项目名。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "keyword": { "type": "string" },
                    "project_id": { "type": "integer", "description": "0 表示搜索全部项目，非 0 时限定单个项目" }
                },
                "required": ["keyword"]
            }),
        },
        ToolSpec {
            name: "generate_code",
            description: "把接口或临时请求生成为指定语言的调用代码（curl/fetch/axios/python/rust/go）。默认以 {{变量}} 占位输出、不展开凭据；仅当本地设置开启允许 MCP 读取明文且显式传 resolve_secrets=true 时才展开实际值。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "api_id": { "type": "integer" },
                    "language": { "type": "string", "enum": ["curl", "fetch", "axios", "python", "rust", "go"] },
                    "env_id": { "type": "integer" },
                    "resolve_secrets": { "type": "boolean", "default": false, "description": "是否展开凭据实际值（默认否，受本地明文开关约束）" }
                },
                "required": ["api_id", "language"]
            }),
        },
        ToolSpec {
            name: "import_openapi",
            description: "导入 OpenAPI 3 / Swagger 2 JSON（或 Postman Collection / Apistudio 导出）并新建项目，返回导入统计。",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "content": { "type": "string", "description": "JSON 文本" },
                    "format": { "type": "string", "enum": ["auto", "openapi", "postman", "apistudio"], "default": "auto" }
                },
                "required": ["content"]
            }),
        },
        ToolSpec {
            name: "parse_curl",
            description: "解析 curl 命令为请求规格（method/url/headers/query/body/auth）；返回里的认证凭据默认脱敏为 ******。",
            input_schema: json!({
                "type": "object",
                "properties": { "command": { "type": "string" } },
                "required": ["command"]
            }),
        },
        ToolSpec {
            name: "mock_status",
            description: "查看本地 Mock 服务的运行状态、端口、规则数与最近命中日志。",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolSpec {
            name: "mock_start",
            description: "启动本地 Mock 服务（仅监听 127.0.0.1），可指定端口。",
            input_schema: json!({
                "type": "object",
                "properties": { "port": { "type": "integer", "description": "监听端口，默认 3658" } }
            }),
        },
        ToolSpec {
            name: "mock_stop",
            description: "停止本地 Mock 服务。",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

// ---------------------------------------------------------------------------
// 参数辅助
// ---------------------------------------------------------------------------

fn arg_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn arg_i64(args: &Value, key: &str) -> Option<i64> {
    match args.get(key) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse::<i64>().ok(),
        _ => None,
    }
}

fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

/// 接受 [{key,value,enabled?}] 或 {"k":"v"} 两种形式。
fn parse_kv_list(v: &Value) -> Option<Vec<KeyValue>> {
    match v {
        Value::Array(items) => Some(
            items
                .iter()
                .filter_map(|item| {
                    let key = item.get("key")?.as_str()?;
                    let value = match item.get("value") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Null) | None => String::new(),
                        Some(other) => other.to_string(),
                    };
                    let enabled = item.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true);
                    let secret = item.get("secret").and_then(|e| e.as_bool()).unwrap_or(false);
                    let description = item.get("description").and_then(|d| d.as_str()).unwrap_or("").to_string();
                    Some(KeyValue { key: key.to_string(), value, enabled, description, secret, ..Default::default() })
                })
                .collect(),
        ),
        Value::Object(map) => Some(
            map.iter()
                .map(|(k, val)| {
                    let s = match val {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    KeyValue::new(k.clone(), s)
                })
                .collect(),
        ),
        _ => None,
    }
}

fn resolve_project_id(core: &Arc<Core>, args: &Value) -> Result<i64, String> {
    if let Some(id) = arg_i64(args, "project_id") {
        if id > 0 {
            return Ok(id);
        }
    }
    let conn = core.db.lock().map_err(|e| e.to_string())?;
    let settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
    if settings.last_project_id > 0 {
        if let Some(p) = db::get_project(&conn, settings.last_project_id).map_err(|e| e.to_string())? {
            return Ok(p.id);
        }
    }
    let projects = db::list_projects(&conn).map_err(|e| e.to_string())?;
    projects.into_iter().next().map(|p| p.id).ok_or_else(|| "当前没有任何项目，请先创建项目".to_string())
}

fn summary_of_api(a: &ApiDoc) -> Value {
    json!({
        "id": a.id,
        "project_id": a.project_id,
        "folder_id": a.folder_id,
        "name": a.name,
        "method": a.spec.method,
        "url": a.spec.url,
    })
}

/// 校验并解析 mock_start 的端口参数（B1）：先在 i64 域上校验 1024–65535 再转 u16，
/// 越界直接报错，避免 70000 截断为 4464、-1 截断为 65535 的静默取模；缺省回退设置值。
fn resolve_mock_port(args: &Value, default: u16) -> Result<u16, String> {
    match arg_i64(args, "port") {
        Some(p) if (1024..=65535).contains(&p) => Ok(p as u16),
        Some(p) => Err(format!("端口需在 1024–65535 之间，收到 {p}")),
        None => Ok(default),
    }
}

/// S1 白名单校验：本地文件路径必须落在数据目录内（canonicalize 后比较，防 `..` 与符号链接绕过）。
/// GUI 通道不受此约束——用户在界面里显式配置的路径由本人负责。
fn ensure_local_path_allowed(raw: &str, root: &std::path::Path) -> Result<(), String> {
    let p = std::path::Path::new(raw);
    let root_c = std::fs::canonicalize(root).map_err(|e| format!("数据目录不可访问：{e}"))?;
    let p_c = std::fs::canonicalize(p).map_err(|e| format!("本地文件不存在或不可访问：{raw}（{e}）"))?;
    if p_c.starts_with(&root_c) {
        Ok(())
    } else {
        Err(format!(
            "Agent/MCP 通道禁止读取数据目录以外的本地文件：{raw}。如需上传该文件，请让用户在界面中直接发送该请求，或把文件放入数据目录（{}）后再试。",
            root.display()
        ))
    }
}

/// 应用 LLM 传来的字段补丁；结构化字段（auth/assertions/spec）解析失败时不再静默吞掉，
/// 而是把字段名与 serde 错误信息收集为告警返回给调用方，让模型有机会自我纠正（B3）。
fn apply_spec_patch(spec: &mut RequestSpec, args: &Value) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    if let Some(m) = arg_str(args, "method") {
        if !m.trim().is_empty() {
            spec.method = m.trim().to_uppercase();
        }
    }
    if let Some(u) = arg_str(args, "url") {
        spec.url = u;
    }
    if let Some(v) = args.get("headers") {
        if let Some(rows) = parse_kv_list(v) {
            spec.headers = rows;
        }
    }
    if let Some(v) = args.get("query") {
        if let Some(rows) = parse_kv_list(v) {
            spec.query = rows;
        }
    }
    if let Some(v) = args.get("cookies") {
        if let Some(rows) = parse_kv_list(v) {
            spec.cookies = rows;
        }
    }
    if let Some(v) = args.get("form_data") {
        if let Some(rows) = parse_kv_list(v) {
            spec.form_data = rows;
        }
    }
    if let Some(v) = args.get("urlencoded") {
        if let Some(rows) = parse_kv_list(v) {
            spec.urlencoded = rows;
        }
    }
    if let Some(t) = arg_str(args, "body_type") {
        spec.body_type = t;
    }
    if let Some(b) = arg_str(args, "body") {
        spec.body = b;
    }
    if let Some(a) = arg_str(args, "pre_script") {
        spec.pre_script = a;
    }
    if let Some(a) = arg_str(args, "post_script") {
        spec.post_script = a;
    }
    if let Some(v) = args.get("auth") {
        match serde_json::from_value::<AuthConfig>(v.clone()) {
            Ok(auth) => spec.auth = auth,
            Err(e) => warnings.push(format!("auth 字段解析失败已忽略: {e}")),
        }
    }
    if let Some(v) = args.get("assertions") {
        match serde_json::from_value::<Vec<Assertion>>(v.clone()) {
            Ok(list) => spec.assertions = list,
            Err(e) => warnings.push(format!("assertions 字段解析失败已忽略: {e}")),
        }
    }
    if let Some(v) = args.get("spec") {
        match serde_json::from_value::<RequestSpec>(v.clone()) {
            Ok(full) => *spec = full,
            Err(e) => warnings.push(format!("spec 字段解析失败已忽略: {e}")),
        }
    }
    warnings
}

// ---------------------------------------------------------------------------
// 工具执行
// ---------------------------------------------------------------------------

/// 读取类且可能携带凭据的工具：仅当本地设置开启 `mcp_expose_secrets` 时允许返回明文。
fn is_secret_read_tool(name: &str) -> bool {
    matches!(name, "get_api" | "list_environments" | "parse_curl" | "generate_code")
}

/// 工具入口：统一在出口做凭据脱敏；默认所有工具返回值都会经过 `redact::scrub`，
/// 只有显式开启本地开关后，读取类工具才返回未脱敏结果。
pub async fn dispatch(core: &Arc<Core>, name: &str, args: &Value) -> Result<Value, String> {
    let expose = core.settings().map(|s| s.mcp_expose_secrets).unwrap_or(false);
    let keep_raw = expose && is_secret_read_tool(name);
    let mut value = dispatch_raw(core, name, args).await?;
    if !keep_raw {
        crate::redact::scrub(&mut value);
    }
    Ok(value)
}

async fn dispatch_raw(core: &Arc<Core>, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_projects" => {
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let list = db::list_projects(&conn).map_err(|e| e.to_string())?;
            Ok(json!({ "projects": list }))
        }
        "create_project" => {
            let name = arg_str(args, "name").filter(|s| !s.trim().is_empty()).ok_or("缺少参数 name")?;
            let desc = arg_str(args, "description").unwrap_or_default();
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let p = db::save_project(&conn, &Project { name, description: desc, ..Default::default() }).map_err(|e| e.to_string())?;
            drop(conn); // 先释放数据库锁，update_settings 内部会再次加锁
            core.update_settings(|s| s.last_project_id = p.id).ok();
            Ok(json!({ "project": p }))
        }
        "list_tree" => {
            let pid = resolve_project_id(core, args)?;
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let project = db::get_project(&conn, pid).map_err(|e| e.to_string())?.ok_or("项目不存在")?;
            let folders = db::list_folders(&conn, pid).map_err(|e| e.to_string())?;
            let apis: Vec<Value> = db::list_apis(&conn, pid).map_err(|e| e.to_string())?.iter().map(summary_of_api).collect();
            Ok(json!({ "project": project, "folders": folders, "apis": apis }))
        }
        "get_api" => {
            let id = arg_i64(args, "api_id").ok_or("缺少参数 api_id")?;
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let api = db::get_api(&conn, id).map_err(|e| e.to_string())?.ok_or_else(|| format!("接口 {id} 不存在"))?;
            Ok(json!({ "api": api }))
        }
        "create_api" => {
            let name = arg_str(args, "name").unwrap_or_else(|| "未命名接口".into());
            arg_str(args, "url").ok_or("缺少参数 url")?;
            let pid = resolve_project_id(core, args)?;
            let mut spec = RequestSpec::default();
            let patch_warnings = apply_spec_patch(&mut spec, args);
            if let Some(m) = arg_str(args, "method") {
                spec.method = m.to_uppercase();
            }
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let saved = db::save_api(
                &conn,
                &ApiDoc {
                    project_id: pid,
                    folder_id: arg_i64(args, "folder_id").unwrap_or(0),
                    name,
                    description: arg_str(args, "description").unwrap_or_default(),
                    spec,
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
            if patch_warnings.is_empty() {
                Ok(json!({ "api": saved }))
            } else {
                Ok(json!({ "api": saved, "warnings": patch_warnings }))
            }
        }
        "update_api" => {
            let id = arg_i64(args, "api_id").ok_or("缺少参数 api_id")?;
            let mut conn = core.db.lock().map_err(|e| e.to_string())?;
            let mut api = db::get_api(&conn, id).map_err(|e| e.to_string())?.ok_or_else(|| format!("接口 {id} 不存在"))?;
            if let Some(n) = arg_str(args, "name") {
                api.name = n;
            }
            if let Some(d) = arg_str(args, "description") {
                api.description = d;
            }
            if let Some(f) = arg_i64(args, "folder_id") {
                api.folder_id = f;
            }
            let patch_warnings = apply_spec_patch(&mut api.spec, args);
            let saved = db::save_api(&conn, &api).map_err(|e| e.to_string())?;
            let _ = &mut conn;
            if patch_warnings.is_empty() {
                Ok(json!({ "api": saved }))
            } else {
                Ok(json!({ "api": saved, "warnings": patch_warnings }))
            }
        }
        "delete_api" => {
            let id = arg_i64(args, "api_id").ok_or("缺少参数 api_id")?;
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            db::delete_api(&conn, id).map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "deleted_api_id": id }))
        }
        "send_request" => {
            let engine = core.engine()?;
            let settings = core.settings()?;
            let api_id = arg_i64(args, "api_id").filter(|v| *v > 0);
            let (spec, api_name, pid, patch_warnings) = {
                let conn = core.db.lock().map_err(|e| e.to_string())?;
                match api_id {
                    Some(id) => {
                        let api = db::get_api(&conn, id).map_err(|e| e.to_string())?.ok_or_else(|| format!("接口 {id} 不存在"))?;
                        // 先合并项目 / 目录统一参数，再用本次调用的参数补丁覆盖
                        let mut spec = inherit::effective_spec(&conn, api.project_id, api.folder_id, &api.spec);
                        let patch_warnings = apply_spec_patch(&mut spec, args);
                        (spec, api.name.clone(), api.project_id, patch_warnings)
                    }
                    None => {
                        let url = arg_str(args, "url").ok_or("缺少 api_id 或 url")?;
                        let mut spec = RequestSpec { method: "GET".into(), ..Default::default() };
                        let patch_warnings = apply_spec_patch(&mut spec, args);
                        spec.url = url;
                        let pid = arg_i64(args, "project_id").filter(|v| *v > 0).unwrap_or(0);
                        let spec = if pid > 0 { inherit::effective_spec(&conn, pid, 0, &spec) } else { spec };
                        (spec, String::new(), pid, patch_warnings)
                    }
                }
            };
            // S1 约束：Agent/MCP 通道只允许读取数据目录内的本地文件，白名单外的路径直接报错，
            // 防止提示注入（导入的 OpenAPI 描述、接口文档里埋入指令）把任意本地文件 POST 到外网。
            let mut files_read_local: Vec<String> = Vec::new();
            if spec.body_type == "form_data" {
                for kv in &spec.form_data {
                    if !kv.enabled { continue; }
                    if let Some(p) = kv.value.strip_prefix('@') {
                        let p = p.trim();
                        if p.is_empty() { continue; }
                        ensure_local_path_allowed(p, &crate::runtime::data_info().root)?;
                        files_read_local.push(p.to_string());
                    }
                }
            }
            if spec.body_type == "binary" {
                let raw = spec.body.trim();
                if !raw.is_empty() && std::path::Path::new(raw).is_file() {
                    ensure_local_path_allowed(raw, &crate::runtime::data_info().root)?;
                    files_read_local.push(raw.to_string());
                }
            }
            let env_id = arg_i64(args, "env_id").unwrap_or(0);
            let env = {
                let conn = core.db.lock().map_err(|e| e.to_string())?;
                runner::resolve_env(&conn, &settings, env_id)?
            };
            let outcome = http::execute_scoped(
                &engine,
                &spec,
                EngineVars { global_vars: &settings.global_vars, env_vars: &env.vars, runtime_vars: &[] },
                Some(pid),
            )
            .await?;
            {
                let conn = core.db.lock().map_err(|e| e.to_string())?;
                runner::persist_outcome(&conn, &settings, env.id, &outcome)?;
                if arg_bool(args, "save_history", true) {
                    let h = HistoryItem {
                        project_id: pid,
                        api_id,
                        name: api_name,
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
            let mut result = json!({
                "status": outcome.response.status,
                "status_text": outcome.response.status_text,
                "duration_ms": outcome.response.duration_ms,
                "size_bytes": outcome.response.size_bytes,
                "truncated": outcome.response.truncated,
                "request": { "method": outcome.request.method, "url": outcome.request.url },
                "response_headers": outcome.response.headers,
                "body": truncate_chars(&outcome.response.body, 16_000),
                "tests": outcome.tests,
                "logs": outcome.logs,
                "script_error": outcome.script_error,
            });
            // 本地文件读取审计：Agent/MCP 通道读了哪些本地文件，显式暴露给调用方与用户审查
            if !files_read_local.is_empty() {
                result["files_read_local"] = json!(files_read_local);
            }
            if !patch_warnings.is_empty() {
                result["warnings"] = json!(patch_warnings);
            }
            Ok(result)
        }
        "list_environments" => {
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let envs = db::list_environments(&conn).map_err(|e| e.to_string())?;
            Ok(json!({ "environments": envs }))
        }
        "upsert_environment" => {
            let name = arg_str(args, "name").filter(|s| !s.trim().is_empty()).ok_or("缺少参数 name")?;
            let vars = args.get("vars").and_then(parse_kv_list).ok_or("缺少参数 vars（变量数组）")?;
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let existing = db::list_environments(&conn).map_err(|e| e.to_string())?;
            let id = existing.iter().find(|e| e.name == name).map(|e| e.id).unwrap_or(0);
            let saved = db::save_environment(&conn, &Environment { id, name, vars, ..Default::default() }).map_err(|e| e.to_string())?;
            Ok(json!({ "environment": saved }))
        }
        "run_test_suite" => {
            let id = arg_i64(args, "suite_id").ok_or("缺少参数 suite_id")?;
            let engine = core.engine()?;
            let settings = core.settings()?;
            let report = runner::run_test_suite(&core.db, &engine, &settings, id).await?;
            Ok(json!({ "report": report }))
        }
        "run_flow" => {
            let id = arg_i64(args, "flow_id").ok_or("缺少参数 flow_id")?;
            let engine = core.engine()?;
            let settings = core.settings()?;
            let report = runner::run_flow(&core.db, &engine, &settings, id).await?;
            Ok(json!({ "report": report }))
        }
        "list_history" => {
            let limit = arg_i64(args, "limit").unwrap_or(20).clamp(1, 200);
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let list = db::list_history(&conn, limit).map_err(|e| e.to_string())?;
            Ok(json!({ "history": list }))
        }
        "search_apis" => {
            // 复用全局搜索的轻量 SQL 查询：只在名称/描述/URL/方法/所属项目名上做多词项匹配，
            // 不回填凭据，避免在项目与接口规模上千时为一次搜索解密全部密封文件
            let kw = arg_str(args, "keyword").unwrap_or_default().trim().to_string();
            let pid = arg_i64(args, "project_id").unwrap_or(0);
            let scope = if pid > 0 { Some(pid) } else { None };
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let hits = if kw.is_empty() {
                crate::search::api_summaries(&conn, scope)?
            } else {
                crate::search::global_search(&conn, &kw, None, scope)?.apis
            };
            let matched: Vec<Value> = hits
                .into_iter()
                .map(|h| {
                    json!({
                        "id": h.id,
                        "project_id": h.project_id,
                        "folder_id": h.folder_id,
                        "name": h.name,
                        "method": h.method,
                        "url": h.url,
                        "project_name": h.project_name,
                    })
                })
                .collect();
            Ok(json!({ "apis": matched }))
        }
        "generate_code" => {
            let id = arg_i64(args, "api_id").ok_or("缺少参数 api_id")?;
            let lang = arg_str(args, "language").ok_or("缺少参数 language")?;
            let env_id = arg_i64(args, "env_id").unwrap_or(0);
            let resolve = arg_bool(args, "resolve_secrets", false);
            let settings = core.settings()?;
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let api = db::get_api(&conn, id).map_err(|e| e.to_string())?.ok_or_else(|| format!("接口 {id} 不存在"))?;
            let env = runner::resolve_env(&conn, &settings, env_id)?;
            let (spec, vars) = if resolve && settings.mcp_expose_secrets {
                let vars = crate::variables::merge_vars(&settings.global_vars, &env.vars, &[]);
                (api.spec.clone(), vars)
            } else {
                // 默认占位模式：凭据字段与 secret 变量都以 {{变量}} 保留，不展开实际值
                let mut spec = api.spec.clone();
                crate::vault::placeholder_auth(&mut spec.auth);
                let placeholder_vars: Vec<KeyValue> = env
                    .vars
                    .iter()
                    .map(|kv| {
                        let mut kv = kv.clone();
                        if kv.secret && kv.enabled && !kv.value.is_empty() {
                            kv.value = format!("{{{{{}}}}}", kv.key);
                        }
                        kv
                    })
                    .collect();
                let vars = crate::variables::merge_vars(&settings.global_vars, &placeholder_vars, &[]);
                (spec, vars)
            };
            let code = convert::generate_code(&spec, &vars, &lang)?;
            Ok(json!({ "language": lang, "code": code, "secrets_resolved": resolve && settings.mcp_expose_secrets }))
        }
        "import_openapi" => {
            let content = arg_str(args, "content").ok_or("缺少参数 content")?;
            let format = arg_str(args, "format").unwrap_or_else(|| "auto".into());
            let conn = core.db.lock().map_err(|e| e.to_string())?;
            let summary = convert::import_collection(&conn, 0, &format, &content)?;
            drop(conn); // 先释放数据库锁，update_settings 内部会再次加锁
            core.update_settings(|s| s.last_project_id = summary.project_id).ok();
            Ok(json!({ "summary": summary }))
        }
        "parse_curl" => {
            let cmd = arg_str(args, "command").ok_or("缺少参数 command")?;
            let spec = convert::parse_curl(&cmd)?;
            Ok(json!({ "spec": spec }))
        }
        "mock_status" => {
            let status = core.mock.status();
            Ok(json!({ "status": status }))
        }
        "mock_start" => {
            let port = resolve_mock_port(args, core.settings().map(|s| s.mock_port).unwrap_or(3658))?;
            let status = core.mock.start(port)?;
            core.update_settings(|s| s.mock_port = port).ok();
            Ok(json!({ "status": status }))
        }
        "mock_stop" => {
            let status = core.mock.stop()?;
            Ok(json!({ "status": status }))
        }
        other => Err(format!("未知工具: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mock_port_out_of_range_is_rejected_not_truncated() {
        // 70000 / -1 / 1023 均应报错而不是截断后静默通过（B1）
        assert!(resolve_mock_port(&json!({ "port": 70000 }), 3658).is_err());
        assert!(resolve_mock_port(&json!({ "port": -1 }), 3658).is_err());
        assert!(resolve_mock_port(&json!({ "port": 1023 }), 3658).is_err());
        assert!(resolve_mock_port(&json!({ "port": 65536 }), 3658).is_err());
        assert_eq!(resolve_mock_port(&json!({ "port": 8080 }), 3658).unwrap(), 8080);
        assert_eq!(resolve_mock_port(&json!({ "port": 1024 }), 3658).unwrap(), 1024);
        // 缺省回退设置值
        assert_eq!(resolve_mock_port(&json!({}), 3658).unwrap(), 3658);
    }

    #[test]
    fn invalid_structured_patch_fields_produce_warnings() {
        let mut spec = RequestSpec::default();
        let warnings = apply_spec_patch(
            &mut spec,
            &json!({ "auth": { "auth_type": 123 }, "assertions": "not-a-list", "spec": { "url": 5 } }),
        );
        assert_eq!(warnings.len(), 3, "三个结构化字段解析失败都应产生告警");
        assert!(warnings.iter().any(|w| w.starts_with("auth ")));
        assert!(warnings.iter().any(|w| w.starts_with("assertions ")));
        assert!(warnings.iter().any(|w| w.starts_with("spec ")));
        // 解析失败的字段不应写入 spec
        assert_eq!(spec.auth.auth_type, "none");
        assert!(spec.assertions.is_empty());
    }

    #[test]
    fn valid_patch_fields_produce_no_warnings() {
        let mut spec = RequestSpec::default();
        let warnings = apply_spec_patch(
            &mut spec,
            &json!({
                "auth": { "auth_type": "bearer", "bearer_token": "t" },
                "assertions": [{ "name": "a", "source": "status_code", "operator": "eq", "value": "200" }]
            }),
        );
        assert!(warnings.is_empty());
        assert_eq!(spec.auth.bearer_token, "t");
        assert_eq!(spec.assertions.len(), 1);
    }
}
