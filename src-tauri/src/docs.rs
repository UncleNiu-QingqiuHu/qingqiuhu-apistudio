//! 接口文档生成：按项目输出 Markdown、OpenAPI 3.0 JSON 与自包含静态 HTML。
//!
//! 文档完全由本地数据推导，不依赖网络与额外模板；HTML 为单文件内联样式，可直接发给同事打开。

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::db;
use crate::model::*;

/// 文档导出结果：写入路径、所在目录与文件名。
#[derive(Debug, Clone, Serialize)]
pub struct DocExport {
    pub path: String,
    pub dir: String,
    pub file_name: String,
}

pub struct DocData {
    pub project: Project,
    pub folders: Vec<Folder>,
    pub apis: Vec<ApiDoc>,
    pub base_url: String,
    pub base_env: String,
    pub generated_at: String,
    pub version: String,
}

fn load(conn: &Connection, project_id: i64) -> Result<DocData, String> {
    let project = db::get_project(conn, project_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;
    let folders = db::list_folders(conn, project_id).map_err(|e| e.to_string())?;
    let apis = db::list_apis(conn, project_id).map_err(|e| e.to_string())?;
    let settings = db::get_settings(conn).map_err(|e| e.to_string())?;
    let envs = db::list_environments(conn).map_err(|e| e.to_string())?;
    let mut base_url = String::new();
    let mut base_env = String::new();
    let active_id = db::resolve_active_env_for_project(conn, project_id);
    let _ = settings;
    let active = envs
        .iter()
        .find(|e| e.id == active_id)
        .or_else(|| envs.first());
    if let Some(env) = active {
        if let Some(kv) = env
            .vars
            .iter()
            .find(|v| v.enabled && v.key == "baseUrl" && !v.value.trim().is_empty())
        {
            base_url = kv.value.trim().to_string();
            base_env = env.name.clone();
        }
    }
    if base_url.is_empty() {
        if let Some(api) = apis
            .iter()
            .find(|a| a.spec.url.starts_with("http://") || a.spec.url.starts_with("https://"))
        {
            base_url = origin_of(&api.spec.url);
        }
    }
    Ok(DocData {
        project,
        folders,
        apis,
        base_url,
        base_env,
        generated_at: db::now(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

// ---------------------------------------------------------------------------
// 公共解析
// ---------------------------------------------------------------------------

/// 从 URL 中提取 origin（`scheme://host[:port]`），无法识别返回空串。
fn origin_of(url: &str) -> String {
    if let Some(idx) = url.find("://") {
        let after = &url[idx + 3..];
        let end = after.find('/').unwrap_or(after.len());
        format!("{}://{}", &url[..idx], &after[..end])
    } else {
        String::new()
    }
}

/// 把接口 URL 拆成路径与 URL 上直接携带的查询串：去掉 `{{baseUrl}}` 或 `scheme://host` 前缀，
/// 保留从第一个 `/` 开始的路径，去掉 `#fragment`，解析 `?a=1&b=2` 成键值对。
fn split_url(url: &str) -> (String, Vec<(String, String)>) {
    let raw = url.trim();
    let (path_part, query_part) = match raw.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw, None),
    };
    let mut path = if let Some(rest) = path_part.strip_prefix("{{") {
        match rest.split_once("}}") {
            Some((_, after)) => after.to_string(),
            None => path_part.to_string(),
        }
    } else if let Some(idx) = path_part.find("://") {
        let after = &path_part[idx + 3..];
        match after.find('/') {
            Some(i) => after[i..].to_string(),
            None => "/".to_string(),
        }
    } else {
        path_part.to_string()
    };
    if let Some(i) = path.find('#') {
        path.truncate(i);
    }
    if !path.starts_with('/') {
        path = format!("/{path}");
    }
    let mut query = Vec::new();
    if let Some(q) = query_part {
        let q = q.split('#').next().unwrap_or("");
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            query.push((k.to_string(), v.to_string()));
        }
    }
    (path, query)
}

/// 把路径中的 `{{var}}` 模板段转成 OpenAPI 的 `{var}` 路径参数。
fn openapi_path(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            out.push('{');
            out.push_str(after[..end].trim());
            out.push('}');
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn folder_path(folders: &[Folder], folder_id: i64) -> String {
    let mut parts = Vec::new();
    let mut cur = folder_id;
    let mut guard = 0;
    while cur != 0 && guard < 64 {
        match folders.iter().find(|f| f.id == cur) {
            Some(f) => {
                parts.push(f.name.clone());
                cur = f.parent_id;
            }
            None => break,
        }
        guard += 1;
    }
    parts.reverse();
    parts.join(" / ")
}

struct ParamRow {
    location: &'static str,
    name: String,
    example: String,
    description: String,
}

fn api_params(api: &ApiDoc, path: &str, url_query: &[(String, String)]) -> Vec<ParamRow> {
    let mut rows = Vec::new();
    // 路径参数：从转换后的路径里提取 {name}，跳过动态变量（$ 开头）
    let op_path = openapi_path(path);
    let mut rest = op_path.as_str();
    while let Some(s) = rest.find('{') {
        let after = &rest[s + 1..];
        if let Some(e) = after.find('}') {
            let name = after[..e].trim();
            if !name.is_empty() && !name.starts_with('$') {
                rows.push(ParamRow {
                    location: "Path",
                    name: name.to_string(),
                    example: String::new(),
                    description: String::new(),
                });
            }
            rest = &after[e + 1..];
        } else {
            break;
        }
    }
    for q in api.spec.query.iter().filter(|q| q.enabled && !q.key.trim().is_empty()) {
        rows.push(ParamRow {
            location: "Query",
            name: q.key.trim().to_string(),
            example: q.value.clone(),
            description: q.description.clone(),
        });
    }
    for (k, v) in url_query {
        if !api.spec.query.iter().any(|q| q.key.trim() == k.as_str()) {
            rows.push(ParamRow {
                location: "Query",
                name: k.clone(),
                example: v.clone(),
                description: String::new(),
            });
        }
    }
    for h in api.spec.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()) {
        rows.push(ParamRow {
            location: "Header",
            name: h.key.trim().to_string(),
            example: mask_header_value(h.key.trim(), &h.value),
            description: h.description.clone(),
        });
    }
    rows
}

/// 敏感请求头（认证、令牌、Cookie 等）的示例值脱敏：含模板变量（`{{token}}`）时原样保留，
/// 字面值仅保留 `Bearer ` / `Basic ` / `Token ` 前缀。
fn mask_header_value(name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let sensitive = matches!(
        lower.as_str(),
        "authorization" | "proxy-authorization" | "x-api-key" | "api-key" | "token" | "x-auth-token" | "cookie"
    );
    if !sensitive || value.contains("{{") {
        return value.to_string();
    }
    for prefix in ["Bearer ", "Basic ", "Token "] {
        if value.len() > prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix) {
            return format!("{}{}", &value[..prefix.len()], "******");
        }
    }
    "******".to_string()
}

/// 文档中展示的密钥值脱敏：模板变量（`{{token}}`）原样保留，字面值只露前 3 位。
fn mask_secret(value: &str) -> String {
    let v = value.trim();
    if v.is_empty() {
        return String::new();
    }
    if v.starts_with("{{") && v.ends_with("}}") {
        return v.to_string();
    }
    let chars: Vec<char> = v.chars().collect();
    if chars.len() <= 6 {
        "******".to_string()
    } else {
        let head: String = chars[..3].iter().collect();
        format!("{head}******")
    }
}

fn auth_desc(auth: &AuthConfig) -> Option<String> {
    match auth.auth_type.as_str() {
        "bearer" => Some(format!("Bearer Token：`{}`", mask_secret(&auth.bearer_token))),
        "basic" => Some(format!("Basic 认证：用户 `{}`，密码 `{}`", mask_secret(&auth.basic_username), mask_secret(&auth.basic_password))),
        "apikey" => Some(format!(
            "API Key：`{}` 放在 {}，值 `{}`",
            if auth.api_key_name.trim().is_empty() { "X-API-Key" } else { auth.api_key_name.trim() },
            if auth.api_key_in == "query" { "查询参数" } else { "请求头" },
            mask_secret(&auth.api_key_value)
        )),
        "oauth2" => Some(format!(
            "OAuth2：{} `{}`",
            if auth.oauth2_add_to == "query" { "查询参数" } else { "请求头" },
            mask_secret(&auth.oauth2_token)
        )),
        _ => None,
    }
}

fn assertion_text(a: &Assertion) -> String {
    let name = if a.name.trim().is_empty() { String::new() } else { format!("{}：", a.name.trim()) };
    let target = if a.target.trim().is_empty() { String::new() } else { format!(" {}", a.target.trim()) };
    match a.source.as_str() {
        "status_code" => format!("{name}状态码 {} {}", a.operator, a.value),
        "response_time" => format!("{name}响应耗时 {} {}", a.operator, a.value),
        "body" => format!("{name}响应体 {} {}", a.operator, a.value),
        "jsonpath" => format!("{name}JSONPath{target} {} {}", a.operator, a.value),
        "header" => format!("{name}响应头{target} {} {}", a.operator, a.value),
        other => format!("{name}{other} {} {}", a.operator, a.value),
    }
}

fn active_assertions(spec: &RequestSpec) -> Vec<String> {
    spec.assertions
        .iter()
        .filter(|a| a.enabled)
        .map(assertion_text)
        .collect()
}

fn body_mime(body_type: &str) -> &'static str {
    match body_type {
        "json" | "graphql" => "application/json",
        "xml" => "application/xml",
        "html" => "text/html",
        "text" => "text/plain",
        "urlencoded" => "application/x-www-form-urlencoded",
        "form_data" => "multipart/form-data",
        "binary" => "application/octet-stream",
        _ => "",
    }
}

/// 按「文件夹顺序 + 根级接口」整理文档章节；空文件夹不输出。
fn sections(data: &DocData) -> Vec<(String, i64, Vec<&ApiDoc>)> {
    let mut out: Vec<(String, i64, Vec<&ApiDoc>)> = Vec::new();
    for f in &data.folders {
        let apis: Vec<&ApiDoc> = data.apis.iter().filter(|a| a.folder_id == f.id).collect();
        if !apis.is_empty() {
            out.push((folder_path(&data.folders, f.id), f.id, apis));
        }
    }
    let root: Vec<&ApiDoc> = data.apis.iter().filter(|a| a.folder_id == 0).collect();
    if !root.is_empty() {
        out.push(("未分组".into(), 0, root));
    }
    out
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ").replace('\r', "")
}

fn md_code_block(lang: &str, content: &str) -> String {
    let trimmed = content.trim_end();
    if trimmed.contains("```") {
        format!("````{lang}\n{trimmed}\n````")
    } else {
        format!("```{lang}\n{trimmed}\n```")
    }
}

fn render_markdown(data: &DocData) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", data.project.name));
    if !data.project.description.trim().is_empty() {
        out.push_str(&format!("> {}\n\n", data.project.description.trim()));
    }
    out.push_str(&format!(
        "- 生成时间：{}\n- 生成工具：青丘湖 ApiStudio v{}\n- 接口数量：{} 个（目录 {} 个）\n",
        data.generated_at,
        data.version,
        data.apis.len(),
        data.folders.len()
    ));
    if !data.base_url.is_empty() {
        let from = if data.base_env.is_empty() {
            "来自接口地址".to_string()
        } else {
            format!("来自环境「{}」的 baseUrl", data.base_env)
        };
        out.push_str(&format!("- 基础地址：`{}`（{from}）\n", data.base_url));
    }
    out.push('\n');

    let secs = sections(data);
    if secs.is_empty() {
        out.push_str("_该项目暂无接口。_\n");
        return out;
    }

    // 目录
    out.push_str("## 目录\n\n");
    for (path, _, apis) in &secs {
        out.push_str(&format!("- **{}**\n", path));
        for api in apis {
            out.push_str(&format!(
                "  - [{} {}](#api-{}) {}\n",
                api.spec.method.to_uppercase(),
                api.name,
                api.id,
                api.name
            ));
        }
    }
    out.push('\n');

    for (path, folder_id, apis) in &secs {
        out.push_str(&format!("## {}\n\n", path));
        let _ = folder_id;
        for api in apis {
            let spec = &api.spec;
            let (raw_path, url_query) = split_url(&spec.url);
            out.push_str(&format!("<a id=\"api-{}\"></a>\n\n", api.id));
            out.push_str(&format!("### {} {}\n\n", spec.method.to_uppercase(), api.name));
            out.push_str(&format!("`{} {}`\n\n", spec.method.to_uppercase(), spec.url));
            if !api.description.trim().is_empty() {
                out.push_str(&format!("{}\n\n", api.description.trim()));
            }

            let params = api_params(api, &raw_path, &url_query);
            if !params.is_empty() {
                out.push_str("**请求参数**\n\n");
                out.push_str("| 位置 | 名称 | 示例值 | 说明 |\n|---|---|---|---|\n");
                for p in &params {
                    out.push_str(&format!(
                        "| {} | `{}` | {} | {} |\n",
                        p.location,
                        md_cell(&p.name),
                        if p.example.is_empty() { "—".to_string() } else { format!("`{}`", md_cell(&p.example)) },
                        if p.description.is_empty() { "—".to_string() } else { md_cell(&p.description) }
                    ));
                }
                out.push('\n');
            }

            // 请求体
            let bt = spec.body_type.as_str();
            let has_form = |rows: &[KeyValue]| rows.iter().any(|k| k.enabled && !k.key.trim().is_empty());
            if bt == "urlencoded" || bt == "form_data" {
                let rows = if bt == "urlencoded" { &spec.urlencoded } else { &spec.form_data };
                out.push_str(&format!("**请求体**（{}）\n\n", body_mime(bt)));
                out.push_str("| 字段 | 示例值 | 说明 |\n|---|---|---|\n");
                for kv in rows.iter().filter(|k| k.enabled && !k.key.trim().is_empty()) {
                    out.push_str(&format!(
                        "| `{}` | {} | {} |\n",
                        md_cell(&kv.key),
                        if kv.value.is_empty() { "—".to_string() } else { format!("`{}`", md_cell(&kv.value)) },
                        if kv.description.is_empty() { "—".to_string() } else { md_cell(&kv.description) }
                    ));
                }
                out.push('\n');
            } else if bt != "none" || !spec.body.trim().is_empty() || has_form(&spec.form_data) {
                let mime = body_mime(bt);
                out.push_str(&format!(
                    "**请求体**{}\n\n",
                    if mime.is_empty() { String::new() } else { format!("（{mime}）") }
                ));
                if !spec.body.trim().is_empty() {
                    let lang = match bt {
                        "json" | "graphql" => "json",
                        "xml" => "xml",
                        "html" => "html",
                        _ => "text",
                    };
                    out.push_str(&md_code_block(lang, &spec.body));
                    out.push_str("\n\n");
                } else if bt == "binary" {
                    out.push_str("二进制文件流。\n\n");
                }
            }

            if let Some(auth) = auth_desc(&spec.auth) {
                out.push_str(&format!("**认证**：{}\n\n", auth));
            }

            let assertions = active_assertions(spec);
            if !assertions.is_empty() {
                out.push_str("**断言**\n\n");
                for a in &assertions {
                    out.push_str(&format!("- {a}\n"));
                }
                out.push('\n');
            }
            if !spec.pre_script.trim().is_empty() {
                out.push_str("**前置脚本**\n\n");
                out.push_str(&md_code_block("js", &spec.pre_script));
                out.push_str("\n\n");
            }
            if !spec.post_script.trim().is_empty() {
                out.push_str("**后置脚本**\n\n");
                out.push_str(&md_code_block("js", &spec.post_script));
                out.push_str("\n\n");
            }
            out.push_str("---\n\n");
        }
    }
    out.trim_end().to_string() + "\n"
}

// ---------------------------------------------------------------------------
// OpenAPI 3.0
// ---------------------------------------------------------------------------

fn json_schema_from_value(v: &Value, depth: usize) -> Value {
    if depth > 6 {
        return json!({ "type": "object" });
    }
    match v {
        Value::Object(map) => {
            let mut props = Map::new();
            for (k, val) in map {
                props.insert(k.clone(), json_schema_from_value(val, depth + 1));
            }
            json!({ "type": "object", "properties": props })
        }
        Value::Array(arr) => {
            let items = arr
                .first()
                .map(|x| json_schema_from_value(x, depth + 1))
                .unwrap_or_else(|| json!({ "type": "string" }));
            json!({ "type": "array", "items": items })
        }
        Value::String(_) => json!({ "type": "string" }),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                json!({ "type": "integer" })
            } else {
                json!({ "type": "number" })
            }
        }
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Null => json!({ "type": "string", "nullable": true }),
    }
}

fn openapi_body(spec: &RequestSpec) -> Option<Value> {
    let bt = spec.body_type.as_str();
    let has_form = |rows: &[KeyValue]| rows.iter().any(|k| k.enabled && !k.key.trim().is_empty());
    if bt == "none" && spec.body.trim().is_empty() && !has_form(&spec.form_data) && !has_form(&spec.urlencoded) {
        return None;
    }
    let (mime, schema, example): (&str, Value, Option<Value>) = match bt {
        "json" | "graphql" => match serde_json::from_str::<Value>(&spec.body) {
            Ok(v) => ("application/json", json_schema_from_value(&v, 0), Some(v)),
            Err(_) => ("application/json", json!({ "type": "object" }), None),
        },
        "xml" => ("application/xml", json!({ "type": "string" }), None),
        "html" => ("text/html", json!({ "type": "string" }), None),
        "text" => ("text/plain", json!({ "type": "string" }), None),
        "urlencoded" | "form_data" => {
            let rows = if bt == "urlencoded" { &spec.urlencoded } else { &spec.form_data };
            let mut props = Map::new();
            for kv in rows.iter().filter(|k| k.enabled && !k.key.trim().is_empty()) {
                props.insert(kv.key.trim().to_string(), json!({ "type": "string", "example": kv.value }));
            }
            let mime = if bt == "urlencoded" { "application/x-www-form-urlencoded" } else { "multipart/form-data" };
            (mime, json!({ "type": "object", "properties": props }), None)
        }
        "binary" => ("application/octet-stream", json!({ "type": "string", "format": "binary" }), None),
        _ => ("application/json", json!({ "type": "string" }), None),
    };
    let mut media = Map::new();
    media.insert("schema".into(), schema);
    if let Some(ex) = example {
        media.insert("example".into(), ex);
    } else if !spec.body.trim().is_empty() && !matches!(bt, "urlencoded" | "form_data") {
        media.insert("example".into(), Value::String(spec.body.clone()));
    }
    let mut content = Map::new();
    content.insert(mime.to_string(), Value::Object(media));
    Some(json!({ "required": true, "content": Value::Object(content) }))
}

fn openapi_responses(spec: &RequestSpec) -> Value {
    let mut code = "200".to_string();
    for a in spec
        .assertions
        .iter()
        .filter(|a| a.enabled && a.source == "status_code" && a.operator == "eq")
    {
        if !a.value.is_empty() && a.value.chars().all(|c| c.is_ascii_digit()) {
            code = a.value.clone();
            break;
        }
    }
    let mut map = Map::new();
    map.insert(code, json!({ "description": "预期响应" }));
    map.insert("default".into(), json!({ "description": "其他响应" }));
    Value::Object(map)
}

fn security_scheme(auth: &AuthConfig) -> Option<(&'static str, Value)> {
    match auth.auth_type.as_str() {
        "bearer" => Some(("bearerAuth", json!({ "type": "http", "scheme": "bearer" }))),
        "basic" => Some(("basicAuth", json!({ "type": "http", "scheme": "basic" }))),
        "apikey" => Some((
            "apiKeyAuth",
            json!({
                "type": "apiKey",
                "in": if auth.api_key_in == "query" { "query" } else { "header" },
                "name": if auth.api_key_name.trim().is_empty() { "X-API-Key" } else { auth.api_key_name.trim() },
            }),
        )),
        "oauth2" => Some((
            "oauth2Auth",
            json!({ "type": "http", "scheme": "bearer", "description": "OAuth2 Access Token" }),
        )),
        _ => None,
    }
}

fn slug_operation_id(method: &str, path: &str) -> String {
    let mut id = String::new();
    id.push_str(&method.to_lowercase());
    for ch in path.chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch);
        } else {
            id.push('_');
        }
    }
    let trimmed = id.trim_matches('_').to_string();
    if trimmed.is_empty() { "operation".into() } else { trimmed }
}

fn render_openapi(data: &DocData) -> Result<String, String> {
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut tags: Vec<String> = Vec::new();
    let mut schemes: Map<String, Value> = Map::new();
    let mut op_ids: BTreeMap<String, usize> = BTreeMap::new();

    for (folder_name, _, apis) in sections(data) {
        let tag = if folder_name.is_empty() { "未分组".to_string() } else { folder_name };
        if !tags.contains(&tag) {
            tags.push(tag.clone());
        }
        for api in apis {
            let spec = &api.spec;
            let method = spec.method.to_lowercase();
            let (raw_path, url_query) = split_url(&spec.url);
            let path = openapi_path(&raw_path);
            let entry = paths.entry(path.clone()).or_default();
            if entry.contains_key(&method) {
                // 同一路径 + 同一方法在 OpenAPI 中不允许重复定义，保留先出现的接口
                continue;
            }

            let mut params: Vec<Value> = Vec::new();
            for row in api_params(api, &raw_path, &url_query) {
                if row.location == "Header"
                    && matches!(
                        row.name.to_ascii_lowercase().as_str(),
                        "content-type" | "authorization" | "host" | "content-length"
                    )
                {
                    continue;
                }
                let mut p = Map::new();
                p.insert("name".into(), json!(row.name));
                p.insert("in".into(), json!(row.location.to_ascii_lowercase()));
                if row.location == "Path" {
                    p.insert("required".into(), json!(true));
                }
                p.insert("schema".into(), json!({ "type": "string" }));
                if !row.example.is_empty() {
                    p.insert("example".into(), json!(row.example));
                }
                if !row.description.is_empty() {
                    p.insert("description".into(), json!(row.description));
                }
                params.push(Value::Object(p));
            }

            let base_id = slug_operation_id(&method, &path);
            let count = op_ids.entry(base_id.clone()).or_insert(0);
            *count += 1;
            let op_id = if *count == 1 { base_id } else { format!("{base_id}_{count}") };

            let mut op = Map::new();
            op.insert("tags".into(), json!([tag]));
            op.insert("summary".into(), json!(api.name));
            if !api.description.trim().is_empty() {
                op.insert("description".into(), json!(api.description.trim()));
            }
            op.insert("operationId".into(), json!(op_id));
            if !params.is_empty() {
                op.insert("parameters".into(), Value::Array(params));
            }
            if let Some(body) = openapi_body(spec) {
                op.insert("requestBody".into(), body);
            }
            op.insert("responses".into(), openapi_responses(spec));
            if let Some((name, scheme)) = security_scheme(&spec.auth) {
                if !schemes.contains_key(name) {
                    schemes.insert(name.to_string(), scheme);
                }
                let mut req = Map::new();
                req.insert(name.to_string(), json!([]));
                op.insert("security".into(), json!([Value::Object(req)]));
            }
            if let Some(auth) = auth_desc(&spec.auth) {
                op.insert("x-auth".into(), json!(auth));
            }
            let assertions = active_assertions(spec);
            if !assertions.is_empty() {
                op.insert("x-assertions".into(), json!(assertions));
            }
            if !spec.pre_script.trim().is_empty() {
                op.insert("x-pre-request-script".into(), json!(spec.pre_script));
            }
            if !spec.post_script.trim().is_empty() {
                op.insert("x-post-response-script".into(), json!(spec.post_script));
            }
            entry.insert(method, Value::Object(op));
        }
    }

    let mut doc = Map::new();
    doc.insert("openapi".into(), json!("3.0.3"));
    let mut info = Map::new();
    info.insert("title".into(), json!(data.project.name));
    if !data.project.description.trim().is_empty() {
        info.insert("description".into(), json!(data.project.description.trim()));
    }
    info.insert("version".into(), json!("1.0.0"));
    info.insert(
        "x-generated-by".into(),
        json!(format!("青丘湖 ApiStudio v{} · {}", data.version, data.generated_at)),
    );
    doc.insert("info".into(), Value::Object(info));
    if !data.base_url.is_empty() {
        doc.insert("servers".into(), json!([{ "url": data.base_url }]));
    }
    if !tags.is_empty() {
        let tag_values: Vec<Value> = tags.iter().map(|t| json!({ "name": t })).collect();
        doc.insert("tags".into(), Value::Array(tag_values));
    }
    doc.insert(
        "paths".into(),
        Value::Object(paths.into_iter().map(|(k, v)| (k, Value::Object(v))).collect()),
    );
    if !schemes.is_empty() {
        doc.insert(
            "components".into(),
            json!({ "securitySchemes": Value::Object(schemes) }),
        );
    }
    serde_json::to_string_pretty(&Value::Object(doc)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 静态 HTML
// ---------------------------------------------------------------------------

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

const DOC_CSS: &str = r#"
*{box-sizing:border-box}
body{margin:0;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;color:#1f2937;background:#f6f8fb;line-height:1.7}
a{color:#2563eb;text-decoration:none}
a:hover{text-decoration:underline}
.layout{display:flex;min-height:100vh}
.toc{width:280px;flex:none;position:sticky;top:0;align-self:flex-start;height:100vh;overflow:auto;padding:22px 18px;background:#fff;border-right:1px solid #e5e7eb}
.toc h2{font-size:13px;letter-spacing:.08em;text-transform:uppercase;color:#6b7280;margin:0 0 10px}
.toc-group{margin-bottom:14px}
.toc-group>.g{font-weight:650;font-size:13.5px;color:#111827;margin-bottom:4px}
.toc-item{display:block;padding:3px 8px;border-radius:6px;font-size:13px;color:#374151}
.toc-item:hover{background:#f1f5f9;text-decoration:none}
.toc-item .m{font-weight:700;font-size:11px;margin-right:6px}
.main{flex:1;min-width:0;padding:28px 34px 60px;max-width:1080px}
.hero{background:#fff;border:1px solid #e5e7eb;border-radius:12px;padding:24px 26px;margin-bottom:22px}
.hero h1{margin:0 0 6px;font-size:26px}
.hero p{margin:0 0 14px;color:#4b5563}
.meta{display:flex;flex-wrap:wrap;gap:8px 18px;font-size:13px;color:#6b7280}
.meta code{background:#f3f4f6;padding:1px 6px;border-radius:4px;color:#111827}
.folder{margin:26px 0 12px;font-size:19px;font-weight:700;padding-bottom:6px;border-bottom:1px solid #e5e7eb}
.api{background:#fff;border:1px solid #e5e7eb;border-radius:12px;padding:18px 20px;margin-bottom:16px}
.api-head{display:flex;align-items:center;gap:10px;flex-wrap:wrap;margin-bottom:4px}
.api-head h3{margin:0;font-size:16px}
.api-url{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:13px;background:#f3f4f6;border-radius:6px;padding:6px 10px;margin:6px 0 10px;word-break:break-all;display:block;color:#111827}
.method{display:inline-block;min-width:56px;text-align:center;font-weight:700;font-size:12px;letter-spacing:.03em;padding:2px 8px;border-radius:6px;color:#fff;background:#6b7280}
.m-GET{background:#2563eb}.m-POST{background:#16a34a}.m-PUT{background:#d97706}.m-PATCH{background:#7c3aed}.m-DELETE{background:#dc2626}.m-HEAD,.m-OPTIONS{background:#0891b2}
.desc{color:#374151;margin:0 0 10px}
.sec-title{font-size:12.5px;font-weight:650;color:#6b7280;margin:14px 0 6px;letter-spacing:.02em}
table{width:100%;border-collapse:collapse;font-size:13px;background:#fff}
th,td{border:1px solid #e5e7eb;padding:6px 10px;text-align:left;vertical-align:top}
th{background:#f9fafb;color:#4b5563;font-weight:600}
td code,.inline-code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:12.5px;background:#f3f4f6;padding:1px 5px;border-radius:4px}
pre{margin:0;background:#0f172a;color:#e2e8f0;border-radius:8px;padding:12px 14px;overflow:auto;font-size:12.5px;line-height:1.6}
pre code{font-family:ui-monospace,SFMono-Regular,Consolas,monospace}
ul.assert{margin:0;padding-left:18px;font-size:13px;color:#374151}
.badge{display:inline-block;font-size:12px;padding:2px 8px;border-radius:99px;background:#eef2ff;color:#4338ca;margin-right:6px}
footer{margin-top:30px;color:#9ca3af;font-size:12px;text-align:center}
@media (max-width:860px){.layout{display:block}.toc{width:auto;height:auto;position:static;border-right:none;border-bottom:1px solid #e5e7eb}.main{padding:18px 14px 40px}}
"#;

fn render_html(data: &DocData) -> String {
    let mut body = String::new();
    let secs = sections(data);

    // 目录
    body.push_str("<aside class=\"toc\"><h2>目录</h2>");
    if secs.is_empty() {
        body.push_str("<div class=\"toc-item\">暂无接口</div>");
    }
    for (path, _, apis) in &secs {
        body.push_str("<div class=\"toc-group\">");
        body.push_str(&format!("<div class=\"g\">{}</div>", esc(path)));
        for api in apis {
            let method = api.spec.method.to_uppercase();
            body.push_str(&format!(
                "<a class=\"toc-item\" href=\"#api-{}\"><span class=\"m\" style=\"color:inherit\">{}</span>{}</a>",
                api.id,
                esc(&method),
                esc(&api.name)
            ));
        }
        body.push_str("</div>");
    }
    body.push_str("</aside>");

    body.push_str("<main class=\"main\">");
    body.push_str("<section class=\"hero\">");
    body.push_str(&format!("<h1>{}</h1>", esc(&data.project.name)));
    if !data.project.description.trim().is_empty() {
        body.push_str(&format!("<p>{}</p>", esc(data.project.description.trim())));
    }
    body.push_str("<div class=\"meta\">");
    body.push_str(&format!("<span>生成时间：{}</span>", esc(&data.generated_at)));
    body.push_str(&format!("<span>生成工具：青丘湖 ApiStudio v{}</span>", esc(&data.version)));
    body.push_str(&format!(
        "<span>接口 {} 个 · 目录 {} 个</span>",
        data.apis.len(),
        data.folders.len()
    ));
    if !data.base_url.is_empty() {
        let from = if data.base_env.is_empty() {
            "来自接口地址".to_string()
        } else {
            format!("来自环境「{}」的 baseUrl", data.base_env)
        };
        body.push_str(&format!(
            "<span>基础地址：<code>{}</code>（{}）</span>",
            esc(&data.base_url),
            esc(&from)
        ));
    }
    body.push_str("</div></section>");

    if secs.is_empty() {
        body.push_str("<div class=\"api\"><p class=\"desc\">该项目暂无接口。</p></div>");
    }

    for (path, _, apis) in &secs {
        body.push_str(&format!("<h2 class=\"folder\">{}</h2>", esc(path)));
        for api in apis {
            let spec = &api.spec;
            let method = spec.method.to_uppercase();
            let (raw_path, url_query) = split_url(&spec.url);
            body.push_str(&format!("<section class=\"api\" id=\"api-{}\">", api.id));
            body.push_str("<div class=\"api-head\">");
            body.push_str(&format!(
                "<span class=\"method m-{}\">{}</span><h3>{}</h3>",
                esc(&method),
                esc(&method),
                esc(&api.name)
            ));
            body.push_str("</div>");
            body.push_str(&format!(
                "<code class=\"api-url\">{} {}</code>",
                esc(&method),
                esc(&spec.url)
            ));
            if !api.description.trim().is_empty() {
                body.push_str(&format!("<p class=\"desc\">{}</p>", esc(api.description.trim())));
            }

            let params = api_params(api, &raw_path, &url_query);
            if !params.is_empty() {
                body.push_str("<div class=\"sec-title\">请求参数</div>");
                body.push_str("<table><thead><tr><th style=\"width:80px\">位置</th><th style=\"width:200px\">名称</th><th>示例值</th><th>说明</th></tr></thead><tbody>");
                for p in &params {
                    body.push_str(&format!(
                        "<tr><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                        esc(p.location),
                        esc(&p.name),
                        if p.example.is_empty() { "—".to_string() } else { format!("<code>{}</code>", esc(&p.example)) },
                        if p.description.is_empty() { "—".to_string() } else { esc(&p.description) }
                    ));
                }
                body.push_str("</tbody></table>");
            }

            let bt = spec.body_type.as_str();
            let has_form = |rows: &[KeyValue]| rows.iter().any(|k| k.enabled && !k.key.trim().is_empty());
            if bt == "urlencoded" || bt == "form_data" {
                let rows = if bt == "urlencoded" { &spec.urlencoded } else { &spec.form_data };
                body.push_str(&format!("<div class=\"sec-title\">请求体（{}）</div>", esc(body_mime(bt))));
                body.push_str("<table><thead><tr><th style=\"width:220px\">字段</th><th>示例值</th><th>说明</th></tr></thead><tbody>");
                for kv in rows.iter().filter(|k| k.enabled && !k.key.trim().is_empty()) {
                    body.push_str(&format!(
                        "<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                        esc(&kv.key),
                        if kv.value.is_empty() { "—".to_string() } else { format!("<code>{}</code>", esc(&kv.value)) },
                        if kv.description.is_empty() { "—".to_string() } else { esc(&kv.description) }
                    ));
                }
                body.push_str("</tbody></table>");
            } else if bt != "none" || !spec.body.trim().is_empty() || has_form(&spec.form_data) {
                let mime = body_mime(bt);
                body.push_str(&format!(
                    "<div class=\"sec-title\">请求体{}</div>",
                    if mime.is_empty() { String::new() } else { format!("（{}）", esc(mime)) }
                ));
                if !spec.body.trim().is_empty() {
                    body.push_str(&format!("<pre><code>{}</code></pre>", esc(spec.body.trim_end())));
                } else if bt == "binary" {
                    body.push_str("<p class=\"desc\">二进制文件流。</p>");
                }
            }

            if let Some(auth) = auth_desc(&spec.auth) {
                body.push_str(&format!(
                    "<div class=\"sec-title\">认证</div><div><span class=\"badge\">{}</span></div>",
                    esc(&auth)
                ));
            }

            let assertions = active_assertions(spec);
            if !assertions.is_empty() {
                body.push_str("<div class=\"sec-title\">断言</div><ul class=\"assert\">");
                for a in &assertions {
                    body.push_str(&format!("<li>{}</li>", esc(a)));
                }
                body.push_str("</ul>");
            }
            if !spec.pre_script.trim().is_empty() {
                body.push_str("<div class=\"sec-title\">前置脚本</div>");
                body.push_str(&format!("<pre><code>{}</code></pre>", esc(spec.pre_script.trim_end())));
            }
            if !spec.post_script.trim().is_empty() {
                body.push_str("<div class=\"sec-title\">后置脚本</div>");
                body.push_str(&format!("<pre><code>{}</code></pre>", esc(spec.post_script.trim_end())));
            }
            body.push_str("</section>");
        }
    }
    body.push_str("<footer>由 青丘湖 ApiStudio 生成</footer></main>");

    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\" />\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n<title>{} · API 文档</title>\n<style>{}</style>\n</head>\n<body>\n<div class=\"layout\">{}</div>\n</body>\n</html>\n",
        esc(&data.project.name),
        DOC_CSS,
        body
    )
}

// ---------------------------------------------------------------------------
// 对外入口
// ---------------------------------------------------------------------------

/// 生成文档：format 支持 markdown / openapi / html。
pub fn generate_docs(conn: &Connection, project_id: i64, format: &str) -> Result<String, String> {
    let data = load(conn, project_id)?;
    match format {
        "markdown" | "md" => Ok(render_markdown(&data)),
        "openapi" => render_openapi(&data),
        "html" => Ok(render_html(&data)),
        other => Err(format!("不支持的文档格式: {other}（可选 markdown/openapi/html）")),
    }
}

/// 文档文件扩展名。
pub fn doc_extension(format: &str) -> &'static str {
    match format {
        "markdown" | "md" => "md",
        "openapi" => "openapi.json",
        "html" => "html",
        _ => "txt",
    }
}

/// 项目名安全化为文件名片段：去掉 Windows 不允许的字符，空白替换为短横线。
pub fn safe_file_stem(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_whitespace() {
            out.push('-');
        } else if !matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !ch.is_control() {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() { "project".into() } else { trimmed }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_conn() -> Connection {
        let conn = db::init_memory().unwrap();
        let mut env = db::list_environments(&conn).unwrap().remove(0);
        env.vars.push(KeyValue::new("baseUrl", "http://127.0.0.1:3658"));
        db::save_environment(&conn, &env).unwrap();
        let project = db::save_project(&conn, &Project { name: "订单服务".into(), description: "订单相关接口".into(), ..Default::default() }).unwrap();
        let folder = db::save_folder(&conn, &Folder { project_id: project.id, name: "用户中心".into(), ..Default::default() }).unwrap();
        db::save_api(
            &conn,
            &ApiDoc {
                project_id: project.id,
                folder_id: folder.id,
                name: "用户列表".into(),
                description: "分页查询用户".into(),
                spec: RequestSpec {
                    method: "GET".into(),
                    url: "{{baseUrl}}/api/users".into(),
                    query: vec![KeyValue::new("page", "1")],
                    headers: vec![KeyValue::new("X-Trace", "abc")],
                    assertions: vec![
                        Assertion { name: "状态码 200".into(), source: "status_code".into(), operator: "eq".into(), value: "200".into(), ..Default::default() },
                        Assertion { name: "code 为 0".into(), source: "jsonpath".into(), target: "$.code".into(), operator: "eq".into(), value: "0".into(), ..Default::default() },
                    ],
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        db::save_api(
            &conn,
            &ApiDoc {
                project_id: project.id,
                name: "创建订单".into(),
                spec: RequestSpec {
                    method: "POST".into(),
                    url: "{{baseUrl}}/api/orders/{{orderId}}".into(),
                    headers: vec![KeyValue::new("Authorization", "Bearer secret-token-123456")],
                    auth: AuthConfig { auth_type: "bearer".into(), bearer_token: "{{token}}".into(), ..Default::default() },
                    body_type: "json".into(),
                    body: r#"{"sku":"A-1","qty":2}"#.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        conn
    }

    #[test]
    fn markdown_contains_sections_params_and_assertions() {
        let conn = demo_conn();
        let project_id = db::list_projects(&conn).unwrap().iter().find(|p| p.name == "订单服务").unwrap().id;
        let md = generate_docs(&conn, project_id, "markdown").unwrap();
        assert!(md.contains("# 订单服务"));
        assert!(md.contains("## 用户中心"));
        assert!(md.contains("### GET 用户列表"));
        assert!(md.contains("| Query | `page` | `1` |"));
        assert!(md.contains("| Header | `X-Trace` | `abc` |"));
        assert!(md.contains("状态码 eq 200"));
        assert!(md.contains("JSONPath $.code eq 0"));
        assert!(md.contains("```json"));
        assert!(md.contains("Bearer Token：`{{token}}`"));
        assert!(md.contains("### POST 创建订单"));
        // 字面量密钥脱敏，模板变量保留
        assert!(md.contains("Bearer Token：`{{token}}`"));
        assert!(!md.contains("secret-token-123456"));
        assert!(md.contains("api-"));
    }

    #[test]
    fn openapi_is_valid_and_round_trips_through_importer() {
        let conn = demo_conn();
        let project_id = db::list_projects(&conn).unwrap().iter().find(|p| p.name == "订单服务").unwrap().id;
        let text = generate_docs(&conn, project_id, "openapi").unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["openapi"], "3.0.3");
        assert_eq!(doc["info"]["title"], "订单服务");
        assert_eq!(doc["servers"][0]["url"], "http://127.0.0.1:3658");
        let op = &doc["paths"]["/api/users"]["get"];
        assert_eq!(op["summary"], "用户列表");
        assert_eq!(op["parameters"][0]["name"], "page");
        assert_eq!(op["parameters"][0]["in"], "query");
        assert_eq!(op["responses"]["200"]["description"], "预期响应");
        assert!(op.get("security").is_none(), "无认证接口不应带 security");

        let create = &doc["paths"]["/api/orders/{orderId}"]["post"];
        assert_eq!(create["requestBody"]["content"]["application/json"]["example"]["sku"], "A-1");
        assert_eq!(create["parameters"][0]["in"], "path");
        assert_eq!(create["parameters"][0]["required"], true);
        assert_eq!(create["security"][0]["bearerAuth"], json!([]));
        assert!(doc["components"]["securitySchemes"]["bearerAuth"].is_object());

        // 生成的 OpenAPI 能被现有导入器识别并还原出接口
        let summary = crate::convert::import_collection(&conn, 0, "auto", &text).unwrap();
        assert_eq!(summary.format, "openapi");
        assert!(summary.api_count >= 2, "导入应还原出至少 2 个接口，实际 {}", summary.api_count);
    }

    #[test]
    fn html_is_self_contained_and_escapes_content() {
        let conn = db::init_memory().unwrap();
        let project = db::save_project(&conn, &Project { name: "XSS <script>".into(), description: "a & b".into(), ..Default::default() }).unwrap();
        db::save_api(
            &conn,
            &ApiDoc {
                project_id: project.id,
                name: "带 <标签>".into(),
                spec: RequestSpec {
                    method: "GET".into(),
                    url: "{{baseUrl}}/api/x".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let html = generate_docs(&conn, project.id, "html").unwrap();
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<style>"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("XSS &lt;script&gt;"));
        assert!(html.contains("a &amp; b"));
        assert!(html.contains("带 &lt;标签&gt;"));
        assert!(html.contains("class=\"method m-GET\""));
        assert!(html.contains("href=\"#api-"));
        // 不引入外部资源
        assert!(!html.contains("http://") || !html.contains("<script src"));
        assert!(!html.contains("<link "));
    }

    #[test]
    fn file_stem_is_sanitized() {
        assert_eq!(safe_file_stem("订单/服务: v1?"), "订单服务-v1");
        assert_eq!(safe_file_stem("  "), "project");
        assert_eq!(doc_extension("markdown"), "md");
        assert_eq!(doc_extension("openapi"), "openapi.json");
    }
}
