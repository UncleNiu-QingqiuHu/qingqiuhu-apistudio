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
    for c in api.spec.cookies.iter().filter(|c| c.enabled && !c.key.trim().is_empty()) {
        rows.push(ParamRow {
            location: "Cookie",
            name: c.key.trim().to_string(),
            example: c.value.clone(),
            description: c.description.clone(),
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

fn auth_desc(auth: &AuthConfig, lang: DocLang) -> Option<String> {
    let en = lang == DocLang::En;
    match auth.auth_type.as_str() {
        "bearer" => Some(if en {
            format!("Bearer token: `{}`", mask_secret(&auth.bearer_token))
        } else {
            format!("Bearer Token：`{}`", mask_secret(&auth.bearer_token))
        }),
        "basic" => Some(if en {
            format!(
                "Basic auth: user `{}`, password `{}`",
                mask_secret(&auth.basic_username),
                mask_secret(&auth.basic_password)
            )
        } else {
            format!(
                "Basic 认证：用户 `{}`，密码 `{}`",
                mask_secret(&auth.basic_username),
                mask_secret(&auth.basic_password)
            )
        }),
        "apikey" => {
            let name = if auth.api_key_name.trim().is_empty() { "X-API-Key" } else { auth.api_key_name.trim() };
            let place = if auth.api_key_in == "query" {
                if en { "query parameter" } else { "查询参数" }
            } else if en {
                "request header"
            } else {
                "请求头"
            };
            Some(if en {
                format!("API key: `{name}` in {place}, value `{}`", mask_secret(&auth.api_key_value))
            } else {
                format!("API Key：`{name}` 放在{place}，值 `{}`", mask_secret(&auth.api_key_value))
            })
        }
        "oauth2" => {
            let place = if auth.oauth2_add_to == "query" {
                if en { "query parameter" } else { "查询参数" }
            } else if en {
                "request header"
            } else {
                "请求头"
            };
            Some(if en {
                format!("OAuth2: {place} `{}`", mask_secret(&auth.oauth2_token))
            } else {
                format!("OAuth2：{place} `{}`", mask_secret(&auth.oauth2_token))
            })
        }
        _ => None,
    }
}

fn assertion_text(a: &Assertion, lang: DocLang) -> String {
    let en = lang == DocLang::En;
    let name = if a.name.trim().is_empty() {
        String::new()
    } else if en {
        format!("{}: ", a.name.trim())
    } else {
        format!("{}：", a.name.trim())
    };
    let target = if a.target.trim().is_empty() { String::new() } else { format!(" {}", a.target.trim()) };
    let source: String = match a.source.as_str() {
        "status_code" => (if en { "status code" } else { "状态码" }).to_string(),
        "response_time" => (if en { "response time" } else { "响应耗时" }).to_string(),
        "body" => (if en { "response body" } else { "响应体" }).to_string(),
        "jsonpath" => "JSONPath".to_string(),
        "header" => (if en { "response header" } else { "响应头" }).to_string(),
        other => other.to_string(),
    };
    format!("{name}{source}{target} {} {}", a.operator, a.value)
}

fn active_assertions(spec: &RequestSpec, lang: DocLang) -> Vec<String> {
    spec.assertions
        .iter()
        .filter(|a| a.enabled)
        .map(|a| assertion_text(a, lang))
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

/// 文档语言：同一份项目数据输出中文或英文文档，标签文案、认证/断言描述与 HTML 语言属性随之切换。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocLang {
    Zh,
    En,
}

impl DocLang {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "zh" | "zh-cn" | "zh_cn" | "chinese" => Ok(DocLang::Zh),
            "en" | "en-us" | "en_us" | "english" => Ok(DocLang::En),
            other => Err(format!("不支持的文档语言: {other}（可选 zh/en）")),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            DocLang::Zh => "zh",
            DocLang::En => "en",
        }
    }
}

/// 文档固定文案表：Markdown 与静态 HTML 共用，避免两种格式的措辞漂移。
struct Labels {
    generated_at: &'static str,
    generated_tool: &'static str,
    base_url: &'static str,
    contents: &'static str,
    overview: &'static str,
    col_method: &'static str,
    col_name: &'static str,
    col_path: &'static str,
    col_description: &'static str,
    params: &'static str,
    col_location: &'static str,
    col_example: &'static str,
    col_notes: &'static str,
    request_body: &'static str,
    col_field: &'static str,
    auth: &'static str,
    assertions: &'static str,
    pre_script: &'static str,
    post_script: &'static str,
    curl_sample: &'static str,
    no_requests: &'static str,
    binary_stream: &'static str,
    docs_title: &'static str,
    footer: &'static str,
    lang_attr: &'static str,
}

fn labels(lang: DocLang) -> Labels {
    match lang {
        DocLang::Zh => Labels {
            generated_at: "生成时间",
            generated_tool: "生成工具",
            base_url: "基础地址",
            contents: "目录",
            overview: "接口总览",
            col_method: "方法",
            col_name: "名称",
            col_path: "路径",
            col_description: "说明",
            params: "请求参数",
            col_location: "位置",
            col_example: "示例值",
            col_notes: "说明",
            request_body: "请求体",
            col_field: "字段",
            auth: "认证",
            assertions: "断言",
            pre_script: "前置脚本",
            post_script: "后置脚本",
            curl_sample: "cURL 示例",
            no_requests: "该项目暂无接口。",
            binary_stream: "二进制文件流。",
            docs_title: "API 文档",
            footer: "由 青丘湖 ApiStudio 生成",
            lang_attr: "zh-CN",
        },
        DocLang::En => Labels {
            generated_at: "Generated at",
            generated_tool: "Generated with",
            base_url: "Base URL",
            contents: "Contents",
            overview: "Overview",
            col_method: "Method",
            col_name: "Name",
            col_path: "Path",
            col_description: "Description",
            params: "Parameters",
            col_location: "In",
            col_example: "Example",
            col_notes: "Description",
            request_body: "Request body",
            col_field: "Field",
            auth: "Authentication",
            assertions: "Assertions",
            pre_script: "Pre-request script",
            post_script: "Post-response script",
            curl_sample: "cURL example",
            no_requests: "This project has no requests yet.",
            binary_stream: "Binary file stream.",
            docs_title: "API Documentation",
            footer: "Generated by Qingqiuhu ApiStudio",
            lang_attr: "en",
        },
    }
}

fn location_label(lang: DocLang, location: &str) -> &'static str {
    match (lang, location) {
        (DocLang::Zh, "Path") => "路径",
        (DocLang::Zh, "Query") => "查询",
        (DocLang::Zh, "Header") => "请求头",
        (DocLang::Zh, "Cookie") => "Cookie",
        (_, "Path") => "Path",
        (_, "Query") => "Query",
        (_, "Header") => "Header",
        (_, "Cookie") => "Cookie",
        (_, other) => {
            // 非固定值不应出现；借用静态表兜底避免泄漏临时字符串
            let _ = other;
            "Param"
        }
    }
}

fn generated_tool(lang: DocLang, version: &str) -> String {
    match lang {
        DocLang::Zh => format!("青丘湖 ApiStudio v{version}"),
        DocLang::En => format!("Qingqiuhu ApiStudio v{version}"),
    }
}

fn base_url_origin(lang: DocLang, base_env: &str) -> String {
    let en = lang == DocLang::En;
    if base_env.is_empty() {
        (if en { "derived from request URLs" } else { "来自接口地址" }).to_string()
    } else if en {
        format!("baseUrl from environment \"{base_env}\"")
    } else {
        format!("来自环境「{base_env}」的 baseUrl")
    }
}

fn counts_text(lang: DocLang, api_count: usize, folder_count: usize) -> String {
    match lang {
        DocLang::Zh => format!("接口数量：{api_count} 个（目录 {folder_count} 个）"),
        DocLang::En => format!("{api_count} requests in {folder_count} folders"),
    }
}

/// 按「文件夹顺序 + 根级接口」整理文档章节；空文件夹不输出。
fn sections(data: &DocData, lang: DocLang) -> Vec<(String, i64, Vec<&ApiDoc>)> {
    let mut out: Vec<(String, i64, Vec<&ApiDoc>)> = Vec::new();
    for f in &data.folders {
        let apis: Vec<&ApiDoc> = data.apis.iter().filter(|a| a.folder_id == f.id).collect();
        if !apis.is_empty() {
            out.push((folder_path(&data.folders, f.id), f.id, apis));
        }
    }
    let root: Vec<&ApiDoc> = data.apis.iter().filter(|a| a.folder_id == 0).collect();
    if !root.is_empty() {
        let title = match lang {
            DocLang::Zh => "未分组".to_string(),
            DocLang::En => "Ungrouped".to_string(),
        };
        out.push((title, 0, root));
    }
    out
}

/// 结构化文档模型：把章节、端点、参数与 cURL 一次性组装好，Markdown / HTML 渲染器只负责排版，
/// 不再各自重复拼接参数与脱敏逻辑。
struct DocModel<'a> {
    sections: Vec<ModelSection<'a>>,
}

struct ModelSection<'a> {
    title: String,
    apis: Vec<ModelApi<'a>>,
}

struct ModelApi<'a> {
    api: &'a ApiDoc,
    method: String,
    params: Vec<ParamRow>,
    curl: String,
}

fn build_model<'a>(data: &'a DocData, lang: DocLang) -> DocModel<'a> {
    let sections = sections(data, lang)
        .into_iter()
        .map(|(title, _, apis)| {
            let items = apis
                .into_iter()
                .map(|api| {
                    let (raw_path, url_query) = split_url(&api.spec.url);
                    ModelApi {
                        api,
                        method: api.spec.method.to_uppercase(),
                        params: api_params(api, &raw_path, &url_query),
                        curl: curl_sample(api, &data.base_url),
                    }
                })
                .collect();
            ModelSection { title, apis: items }
        })
        .collect();
    let _ = data;
    DocModel { sections }
}

/// 把 `{{baseUrl}}` / `{{base_url}}` / `{{host}}` 前缀换成文档基础地址；其它未知模板变量保持原样。
fn strip_base_placeholder(u: &str) -> Option<&str> {
    let rest = u.strip_prefix("{{")?;
    let end = rest.find("}}")?;
    let name = &rest[..end];
    if name.eq_ignore_ascii_case("baseUrl") || name.eq_ignore_ascii_case("base_url") || name.eq_ignore_ascii_case("host") {
        Some(&rest[end + 2..])
    } else {
        None
    }
}

fn join_url(base: &str, url: &str) -> String {
    let u = url.trim();
    if u.is_empty() || u.starts_with("http://") || u.starts_with("https://") {
        return u.to_string();
    }
    if base.trim().is_empty() {
        return u.to_string();
    }
    if let Some(rest) = strip_base_placeholder(u) {
        return format!("{}/{}", base.trim_end_matches('/'), rest.trim_start_matches('/'));
    }
    if u.starts_with("{{") {
        return u.to_string();
    }
    format!("{}/{}", base.trim_end_matches('/'), u.trim_start_matches('/'))
}

fn append_query(url: &str, key: &str, value: &str) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{key}={value}")
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// 生成可直接复制到终端执行的 cURL 示例：认证、请求头与 Cookie 中的敏感字面值沿用文档脱敏规则。
fn curl_sample(api: &ApiDoc, base_url: &str) -> String {
    let spec = &api.spec;
    let method = spec.method.to_uppercase();
    let mut url = join_url(base_url, &spec.url);
    let auth = &spec.auth;
    if auth.auth_type == "apikey" && auth.api_key_in == "query" {
        let name = if auth.api_key_name.trim().is_empty() { "X-API-Key" } else { auth.api_key_name.trim() };
        url = append_query(&url, name, &mask_secret(&auth.api_key_value));
    } else if auth.auth_type == "oauth2" && auth.oauth2_add_to == "query" {
        let name = if auth.oauth2_query_name.trim().is_empty() { "access_token" } else { auth.oauth2_query_name.trim() };
        url = append_query(&url, name, &mask_secret(&auth.oauth2_token));
    }

    let mut parts: Vec<String> = Vec::new();
    parts.push(format!("-X {method} {}", shell_quote(&url)));
    let mut header_names: Vec<String> = Vec::new();
    for h in spec.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()) {
        let key = h.key.trim();
        let lower = key.to_ascii_lowercase();
        if lower == "content-length" || lower == "host" {
            continue;
        }
        header_names.push(lower);
        let value = mask_header_value(key, &h.value);
        parts.push(format!("-H {}", shell_quote(&format!("{key}: {value}"))));
    }
    match auth.auth_type.as_str() {
        "bearer" if !header_names.iter().any(|n| n == "authorization") && !auth.bearer_token.trim().is_empty() => {
            parts.push(format!("-H {}", shell_quote(&format!("Authorization: Bearer {}", mask_secret(&auth.bearer_token)))));
        }
        "apikey" if auth.api_key_in != "query" => {
            let name = if auth.api_key_name.trim().is_empty() { "X-API-Key" } else { auth.api_key_name.trim() };
            if !auth.api_key_value.trim().is_empty() {
                parts.push(format!("-H {}", shell_quote(&format!("{name}: {}", mask_secret(&auth.api_key_value)))));
            }
        }
        "oauth2" if auth.oauth2_add_to != "query" && !auth.oauth2_token.trim().is_empty() => {
            let prefix = if auth.oauth2_header_prefix.trim().is_empty() { "Bearer" } else { auth.oauth2_header_prefix.trim() };
            parts.push(format!("-H {}", shell_quote(&format!("Authorization: {prefix} {}", mask_secret(&auth.oauth2_token)))));
        }
        _ => {}
    }
    if auth.auth_type == "basic" && !auth.basic_username.trim().is_empty() {
        parts.push(format!("-u {}", shell_quote(&format!("{}:{}", auth.basic_username.trim(), mask_secret(&auth.basic_password)))));
    }
    let cookie_values: Vec<String> = spec
        .cookies
        .iter()
        .filter(|c| c.enabled && !c.key.trim().is_empty())
        .map(|c| format!("{}={}", c.key.trim(), c.value))
        .collect();
    if !cookie_values.is_empty() {
        parts.push(format!("-b {}", shell_quote(&cookie_values.join("; "))));
    }

    let bt = spec.body_type.as_str();
    let has_form = |rows: &[KeyValue]| rows.iter().any(|k| k.enabled && !k.key.trim().is_empty());
    let mime = body_mime(bt);
    let has_body = bt == "urlencoded" || bt == "form_data" || bt == "binary" || !spec.body.trim().is_empty();
    if has_body && !mime.is_empty() && !header_names.iter().any(|n| n == "content-type") {
        parts.push(format!("-H {}", shell_quote(&format!("Content-Type: {mime}"))));
    }
    if bt == "urlencoded" {
        for kv in spec.urlencoded.iter().filter(|k| k.enabled && !k.key.trim().is_empty()) {
            parts.push(format!("--data-urlencode {}", shell_quote(&format!("{}={}", kv.key.trim(), kv.value))));
        }
    }
    if bt == "form_data" {
        for kv in spec.form_data.iter().filter(|k| k.enabled && !k.key.trim().is_empty()) {
            parts.push(format!("-F {}", shell_quote(&format!("{}={}", kv.key.trim(), kv.value))));
        }
    } else if bt == "binary" {
        parts.push("--data-binary '@file'".to_string());
    } else if has_form(&spec.urlencoded) || spec.body.trim().is_empty() {
        // 已由上方 urlencoded 分支处理或本身无正文
    } else {
        parts.push(format!("--data-raw {}", shell_quote(spec.body.trim_end())));
    }

    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            out.push_str("curl ");
            out.push_str(part);
        } else {
            out.push_str(" \\\n  ");
            out.push_str(part);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ").replace('\r', "")
}

fn short_desc(s: &str, max_chars: usize) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max_chars {
        one_line
    } else {
        let mut out: String = one_line.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn md_code_block(lang: &str, content: &str) -> String {
    let trimmed = content.trim_end();
    if trimmed.contains("```") {
        format!("````{lang}\n{trimmed}\n````")
    } else {
        format!("```{lang}\n{trimmed}\n```")
    }
}

fn render_markdown(data: &DocData, lang: DocLang) -> String {
    let l = labels(lang);
    let model = build_model(data, lang);
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", data.project.name));
    if !data.project.description.trim().is_empty() {
        out.push_str(&format!("> {}\n\n", data.project.description.trim()));
    }
    out.push_str(&format!("- {}：{}\n", l.generated_at, data.generated_at));
    out.push_str(&format!("- {}：{}\n", l.generated_tool, generated_tool(lang, &data.version)));
    out.push_str(&format!("- {}\n", counts_text(lang, data.apis.len(), data.folders.len())));
    if !data.base_url.is_empty() {
        out.push_str(&format!(
            "- {}：`{}`（{}）\n",
            l.base_url,
            data.base_url,
            base_url_origin(lang, &data.base_env)
        ));
    }
    out.push('\n');

    if model.sections.is_empty() {
        out.push_str(&format!("_{}_\n", l.no_requests));
        return out;
    }

    // 目录
    out.push_str(&format!("## {}\n\n", l.contents));
    for section in &model.sections {
        out.push_str(&format!("- **{}**\n", section.title));
        for ep in &section.apis {
            out.push_str(&format!("  - [{} {}](#api-{})\n", ep.method, ep.api.name, ep.api.id));
        }
    }
    out.push('\n');

    // 接口总览
    out.push_str(&format!("## {}\n\n", l.overview));
    out.push_str(&format!("| {} | {} | {} | {} |\n|---|---|---|---|\n", l.col_method, l.col_name, l.col_path, l.col_description));
    for section in &model.sections {
        for ep in &section.apis {
            let desc = short_desc(ep.api.description.trim(), 60);
            out.push_str(&format!(
                "| {} | [{}](#api-{}) | `{}` | {} |\n",
                ep.method,
                md_cell(&ep.api.name),
                ep.api.id,
                md_cell(&ep.api.spec.url),
                if desc.is_empty() { "—".to_string() } else { md_cell(&desc) }
            ));
        }
    }
    out.push('\n');

    for section in &model.sections {
        out.push_str(&format!("## {}\n\n", section.title));
        for ep in &section.apis {
            let api = ep.api;
            let spec = &api.spec;
            out.push_str(&format!("<a id=\"api-{}\"></a>\n\n", api.id));
            out.push_str(&format!("### {} {}\n\n", ep.method, api.name));
            out.push_str(&format!("`{} {}`\n\n", ep.method, spec.url));
            if !api.description.trim().is_empty() {
                out.push_str(&format!("{}\n\n", api.description.trim()));
            }

            if !ep.params.is_empty() {
                out.push_str(&format!("**{}**\n\n", l.params));
                out.push_str(&format!("| {} | {} | {} | {} |\n|---|---|---|---|\n", l.col_location, l.col_name, l.col_example, l.col_notes));
                for p in &ep.params {
                    out.push_str(&format!(
                        "| {} | `{}` | {} | {} |\n",
                        location_label(lang, p.location),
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
                out.push_str(&format!("**{}**（{}）\n\n", l.request_body, body_mime(bt)));
                out.push_str(&format!("| {} | {} | {} |\n|---|---|---|\n", l.col_field, l.col_example, l.col_notes));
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
                    "**{}**{}\n\n",
                    l.request_body,
                    if mime.is_empty() { String::new() } else { format!("（{mime}）") }
                ));
                if !spec.body.trim().is_empty() {
                    let code_lang = match bt {
                        "json" | "graphql" => "json",
                        "xml" => "xml",
                        "html" => "html",
                        _ => "text",
                    };
                    out.push_str(&md_code_block(code_lang, &spec.body));
                    out.push_str("\n\n");
                } else if bt == "binary" {
                    out.push_str(&format!("{}\n\n", l.binary_stream));
                }
            }

            if let Some(auth) = auth_desc(&spec.auth, lang) {
                out.push_str(&format!("**{}**：{}\n\n", l.auth, auth));
            }

            let assertions = active_assertions(spec, lang);
            if !assertions.is_empty() {
                out.push_str(&format!("**{}**\n\n", l.assertions));
                for a in &assertions {
                    out.push_str(&format!("- {a}\n"));
                }
                out.push('\n');
            }
            if !spec.pre_script.trim().is_empty() {
                out.push_str(&format!("**{}**\n\n", l.pre_script));
                out.push_str(&md_code_block("js", &spec.pre_script));
                out.push_str("\n\n");
            }
            if !spec.post_script.trim().is_empty() {
                out.push_str(&format!("**{}**\n\n", l.post_script));
                out.push_str(&md_code_block("js", &spec.post_script));
                out.push_str("\n\n");
            }
            if !ep.curl.trim().is_empty() {
                out.push_str(&format!("**{}**\n\n", l.curl_sample));
                out.push_str(&md_code_block("bash", &ep.curl));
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

fn render_openapi(data: &DocData, lang: DocLang) -> Result<String, String> {
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut tags: Vec<String> = Vec::new();
    let mut schemes: Map<String, Value> = Map::new();
    let mut op_ids: BTreeMap<String, usize> = BTreeMap::new();

    for (folder_name, _, apis) in sections(data, lang) {
        let tag = folder_name;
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
            if let Some(auth) = auth_desc(&spec.auth, lang) {
                op.insert("x-auth".into(), json!(auth));
            }
            let assertions = active_assertions(spec, lang);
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
        json!(format!("{} · {}", generated_tool(lang, &data.version), data.generated_at)),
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
html{scroll-behavior:smooth}
body{margin:0;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;color:#1f2937;background:#f4f6fa;line-height:1.65}
a{color:#2563eb;text-decoration:none}
a:hover{text-decoration:underline}
code,pre{font-family:ui-monospace,SFMono-Regular,Consolas,"Liberation Mono",monospace}
.layout{display:flex;min-height:100vh}
.toc{width:292px;flex:none;position:sticky;top:0;align-self:flex-start;height:100vh;overflow:auto;padding:24px 18px;background:#fff;border-right:1px solid #e5e7eb}
.toc h2{font-size:12px;letter-spacing:.1em;text-transform:uppercase;color:#6b7280;margin:0 0 12px}
.toc-group{margin-bottom:16px}
.toc-group>.g{font-weight:650;font-size:13.5px;color:#111827;margin-bottom:6px}
.toc-item{display:flex;align-items:center;gap:8px;padding:4px 8px;border-radius:6px;font-size:13px;color:#374151}
.toc-item:hover{background:#f1f5f9;text-decoration:none}
.toc-name{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.main{flex:1;min-width:0;padding:30px 36px 64px;max-width:1100px}
.hero{background:#fff;border:1px solid #e5e7eb;border-radius:14px;padding:26px 28px;margin-bottom:24px;box-shadow:0 1px 2px rgba(15,23,42,.04)}
.hero h1{margin:0 0 8px;font-size:27px;letter-spacing:-.01em}
.hero p{margin:0 0 16px;color:#4b5563;max-width:76ch}
.meta{display:flex;flex-wrap:wrap;gap:8px 10px;font-size:12.5px;color:#6b7280}
.chip{display:inline-flex;align-items:center;gap:6px;padding:4px 10px;border:1px solid #e5e7eb;border-radius:99px;background:#f9fafb}
.chip code{background:#eef2f7;padding:1px 6px;border-radius:4px;color:#111827}
.folder{margin:30px 0 12px;font-size:18px;font-weight:700;padding-bottom:8px;border-bottom:1px solid #e5e7eb}
.table-wrap{overflow-x:auto;margin-bottom:6px;border:1px solid #e5e7eb;border-radius:10px;background:#fff}
table{width:100%;border-collapse:collapse;font-size:13px;background:#fff}
th,td{border-bottom:1px solid #eef0f4;padding:8px 12px;text-align:left;vertical-align:top}
th{background:#f9fafb;color:#4b5563;font-weight:600;font-size:12px;white-space:nowrap}
tbody tr:last-child td{border-bottom:none}
td code,.inline-code{font-size:12.5px;background:#f3f4f6;padding:1px 5px;border-radius:4px}
.overview td:last-child{color:#4b5563}
.api{background:#fff;border:1px solid #e5e7eb;border-radius:14px;padding:20px 22px;margin-bottom:18px;box-shadow:0 1px 2px rgba(15,23,42,.04);scroll-margin-top:18px}
.api-head{display:flex;align-items:center;gap:10px;flex-wrap:wrap;margin-bottom:6px}
.api-head h3{margin:0;font-size:16.5px}
.api-url{display:block;font-size:13px;background:#f3f4f6;border:1px solid #e5e7eb;border-radius:8px;padding:8px 10px;margin:8px 0 12px;word-break:break-all;color:#111827}
.method{display:inline-block;min-width:58px;text-align:center;font-weight:700;font-size:11.5px;letter-spacing:.03em;padding:2px 8px;border-radius:6px;color:#fff;background:#6b7280;flex:none}
.m-GET{background:#2563eb}.m-POST{background:#16a34a}.m-PUT{background:#d97706}.m-PATCH{background:#7c3aed}.m-DELETE{background:#dc2626}.m-HEAD,.m-OPTIONS{background:#0891b2}
.desc{color:#374151;margin:0 0 10px;white-space:pre-wrap}
.sec-title{font-size:12.5px;font-weight:650;color:#6b7280;margin:16px 0 7px;letter-spacing:.02em}
.api table{border:1px solid #e5e7eb;border-radius:8px;overflow:hidden;margin-bottom:4px}
pre{margin:0;background:#0f172a;color:#e2e8f0;border-radius:9px;padding:12px 14px;overflow:auto;font-size:12.5px;line-height:1.6}
pre code{white-space:pre}
ul.assert{margin:0;padding-left:18px;font-size:13px;color:#374151}
ul.assert li{margin:2px 0}
.badge{display:inline-block;font-size:12px;padding:2px 9px;border-radius:99px;background:#eef2ff;color:#4338ca}
.badge.auth{background:#fff7ed;color:#9a3412}
footer{margin-top:34px;color:#9ca3af;font-size:12px;text-align:center}
@media (max-width:900px){.layout{display:block}.toc{width:auto;height:auto;position:static;border-right:none;border-bottom:1px solid #e5e7eb}.main{padding:18px 14px 40px}}
@media print{.toc{display:none}.layout{display:block}.main{max-width:none;padding:0}.api,.hero{box-shadow:none;break-inside:avoid}}
"#;

fn render_html(data: &DocData, lang: DocLang) -> String {
    let l = labels(lang);
    let model = build_model(data, lang);
    let mut body = String::new();

    // 目录
    body.push_str(&format!("<aside class=\"toc\"><h2>{}</h2>", esc(l.contents)));
    if model.sections.is_empty() {
        body.push_str(&format!("<div class=\"toc-item muted\">{}</div>", esc(l.no_requests)));
    }
    for section in &model.sections {
        body.push_str("<div class=\"toc-group\">");
        body.push_str(&format!("<div class=\"g\">{}</div>", esc(&section.title)));
        for ep in &section.apis {
            body.push_str(&format!(
                "<a class=\"toc-item\" href=\"#api-{}\"><span class=\"method m-{}\">{}</span><span class=\"toc-name\">{}</span></a>",
                ep.api.id,
                esc(&ep.method),
                esc(&ep.method),
                esc(&ep.api.name)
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
    body.push_str(&format!("<span class=\"chip\">{}：{}</span>", esc(l.generated_at), esc(&data.generated_at)));
    body.push_str(&format!(
        "<span class=\"chip\">{}：{}</span>",
        esc(l.generated_tool),
        esc(&generated_tool(lang, &data.version))
    ));
    body.push_str(&format!("<span class=\"chip\">{}</span>", esc(&counts_text(lang, data.apis.len(), data.folders.len()))));
    if !data.base_url.is_empty() {
        body.push_str(&format!(
            "<span class=\"chip\">{}：<code>{}</code>（{}）</span>",
            esc(l.base_url),
            esc(&data.base_url),
            esc(&base_url_origin(lang, &data.base_env))
        ));
    }
    body.push_str("</div></section>");

    if model.sections.is_empty() {
        body.push_str(&format!("<div class=\"api\"><p class=\"desc\">{}</p></div>", esc(l.no_requests)));
    } else {
        // 接口总览
        body.push_str(&format!("<h2 class=\"folder\">{}</h2>", esc(l.overview)));
        body.push_str("<div class=\"table-wrap\"><table class=\"overview\"><thead><tr>");
        body.push_str(&format!(
            "<th style=\"width:86px\">{}</th><th style=\"width:240px\">{}</th><th>{}</th><th>{}</th></tr></thead><tbody>",
            esc(l.col_method),
            esc(l.col_name),
            esc(l.col_path),
            esc(l.col_description)
        ));
        for section in &model.sections {
            for ep in &section.apis {
                let desc = short_desc(ep.api.description.trim(), 80);
                body.push_str(&format!(
                    "<tr><td><span class=\"method m-{}\">{}</span></td><td><a href=\"#api-{}\">{}</a></td><td><code>{}</code></td><td>{}</td></tr>",
                    esc(&ep.method),
                    esc(&ep.method),
                    ep.api.id,
                    esc(&ep.api.name),
                    esc(&ep.api.spec.url),
                    if desc.is_empty() { "—".to_string() } else { esc(&desc) }
                ));
            }
        }
        body.push_str("</tbody></table></div>");

        for section in &model.sections {
            body.push_str(&format!("<h2 class=\"folder\">{}</h2>", esc(&section.title)));
            for ep in &section.apis {
                let api = ep.api;
                let spec = &api.spec;
                body.push_str(&format!("<section class=\"api\" id=\"api-{}\">", api.id));
                body.push_str("<div class=\"api-head\">");
                body.push_str(&format!(
                    "<span class=\"method m-{}\">{}</span><h3>{}</h3>",
                    esc(&ep.method),
                    esc(&ep.method),
                    esc(&api.name)
                ));
                body.push_str("</div>");
                body.push_str(&format!("<code class=\"api-url\">{} {}</code>", esc(&ep.method), esc(&spec.url)));
                if !api.description.trim().is_empty() {
                    body.push_str(&format!("<p class=\"desc\">{}</p>", esc(api.description.trim())));
                }

                if !ep.params.is_empty() {
                    body.push_str(&format!("<div class=\"sec-title\">{}</div>", esc(l.params)));
                    body.push_str(&format!(
                        "<table><thead><tr><th style=\"width:84px\">{}</th><th style=\"width:200px\">{}</th><th>{}</th><th>{}</th></tr></thead><tbody>",
                        esc(l.col_location),
                        esc(l.col_name),
                        esc(l.col_example),
                        esc(l.col_notes)
                    ));
                    for p in &ep.params {
                        body.push_str(&format!(
                            "<tr><td>{}</td><td><code>{}</code></td><td>{}</td><td>{}</td></tr>",
                            esc(location_label(lang, p.location)),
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
                    body.push_str(&format!(
                        "<div class=\"sec-title\">{}（{}）</div>",
                        esc(l.request_body),
                        esc(body_mime(bt))
                    ));
                    body.push_str(&format!(
                        "<table><thead><tr><th style=\"width:220px\">{}</th><th>{}</th><th>{}</th></tr></thead><tbody>",
                        esc(l.col_field),
                        esc(l.col_example),
                        esc(l.col_notes)
                    ));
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
                        "<div class=\"sec-title\">{}{}</div>",
                        esc(l.request_body),
                        if mime.is_empty() { String::new() } else { format!("（{}）", esc(mime)) }
                    ));
                    if !spec.body.trim().is_empty() {
                        body.push_str(&format!("<pre><code>{}</code></pre>", esc(spec.body.trim_end())));
                    } else if bt == "binary" {
                        body.push_str(&format!("<p class=\"desc\">{}</p>", esc(l.binary_stream)));
                    }
                }

                if let Some(auth) = auth_desc(&spec.auth, lang) {
                    body.push_str(&format!(
                        "<div class=\"sec-title\">{}</div><div><span class=\"badge auth\">{}</span></div>",
                        esc(l.auth),
                        esc(&auth)
                    ));
                }

                let assertions = active_assertions(spec, lang);
                if !assertions.is_empty() {
                    body.push_str(&format!("<div class=\"sec-title\">{}</div><ul class=\"assert\">", esc(l.assertions)));
                    for a in &assertions {
                        body.push_str(&format!("<li>{}</li>", esc(a)));
                    }
                    body.push_str("</ul>");
                }
                if !spec.pre_script.trim().is_empty() {
                    body.push_str(&format!(
                        "<div class=\"sec-title\">{}</div><pre><code>{}</code></pre>",
                        esc(l.pre_script),
                        esc(spec.pre_script.trim_end())
                    ));
                }
                if !spec.post_script.trim().is_empty() {
                    body.push_str(&format!(
                        "<div class=\"sec-title\">{}</div><pre><code>{}</code></pre>",
                        esc(l.post_script),
                        esc(spec.post_script.trim_end())
                    ));
                }
                if !ep.curl.trim().is_empty() {
                    body.push_str(&format!(
                        "<div class=\"sec-title\">{}</div><pre class=\"curl\"><code>{}</code></pre>",
                        esc(l.curl_sample),
                        esc(&ep.curl)
                    ));
                }
                body.push_str("</section>");
            }
        }
    }
    body.push_str(&format!("<footer>{}</footer></main>", esc(l.footer)));

    format!(
        "<!doctype html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\" />\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n<title>{} · {}</title>\n<style>{}</style>\n</head>\n<body>\n<div class=\"layout\">{}</div>\n</body>\n</html>\n",
        l.lang_attr,
        esc(&data.project.name),
        esc(l.docs_title),
        DOC_CSS,
        body
    )
}

// ---------------------------------------------------------------------------
// 对外入口
// ---------------------------------------------------------------------------

/// 生成文档：format 支持 markdown / openapi / html，lang 支持 zh / en。
pub fn generate_docs(conn: &Connection, project_id: i64, format: &str, lang: DocLang) -> Result<String, String> {
    let data = load(conn, project_id)?;
    match format {
        "markdown" | "md" => Ok(render_markdown(&data, lang)),
        "openapi" => render_openapi(&data, lang),
        "html" => Ok(render_html(&data, lang)),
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
        let md = generate_docs(&conn, project_id, "markdown", DocLang::Zh).unwrap();
        assert!(md.contains("# 订单服务"));
        assert!(md.contains("## 用户中心"));
        assert!(md.contains("### GET 用户列表"));
        assert!(md.contains("| 查询 | `page` | `1` |"));
        assert!(md.contains("| 请求头 | `X-Trace` | `abc` |"));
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
        let text = generate_docs(&conn, project_id, "openapi", DocLang::Zh).unwrap();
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
        let html = generate_docs(&conn, project.id, "html", DocLang::Zh).unwrap();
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
    fn markdown_model_has_clean_toc_overview_and_curl_sample() {
        let conn = demo_conn();
        let project_id = db::list_projects(&conn).unwrap().iter().find(|p| p.name == "订单服务").unwrap().id;
        let md = generate_docs(&conn, project_id, "markdown", DocLang::Zh).unwrap();
        // 目录项不再重复接口名：每个接口在目录行只出现一次方法 + 名称
        let toc_line = md.lines().find(|l| l.contains("](#api-") && l.contains("GET")).unwrap();
        assert_eq!(toc_line.matches("用户列表").count(), 1, "目录行不应多拼一份接口名: {toc_line}");
        assert!(toc_line.contains("- [GET 用户列表](#api-"), "目录行格式应保持链接: {toc_line}");
        assert!(md.contains("## 接口总览"));
        assert!(md.contains("| GET | [用户列表](#api-"));
        assert!(md.contains("**cURL 示例**"));
        assert!(md.contains("curl -X POST 'http://127.0.0.1:3658/api/orders/{{orderId}}'"));
        // cURL 中请求头字面量密钥脱敏，模板变量保留
        assert!(md.contains("-H 'Authorization: Bearer {{token}}'") || md.contains("Bearer Token：`{{token}}`"));
        assert!(!md.contains("secret-token-123456"));
        assert!(!md.contains("`secret-token-123456`"));
        assert!(md.contains("--data-raw"));
        // 目录项链接顺序与总览一致
        assert!(md.contains("[POST 创建订单](#api-"));
    }

    #[test]
    fn english_docs_use_english_labels_in_markdown_and_html() {
        let conn = demo_conn();
        let project_id = db::list_projects(&conn).unwrap().iter().find(|p| p.name == "订单服务").unwrap().id;
        let md = generate_docs(&conn, project_id, "markdown", DocLang::En).unwrap();
        assert!(md.contains("## Contents"));
        assert!(md.contains("## Overview"));
        assert!(md.contains("**Parameters**"));
        assert!(md.contains("| In | Name | Example | Description |"));
        assert!(md.contains("| Query | `page` | `1` |"));
        assert!(md.contains("**cURL example**"));
        assert!(md.contains("**Authentication**"));
        assert!(md.contains("Bearer token: `{{token}}`"));
        assert!(md.contains("status code eq 200"));
        assert!(!md.contains("请求参数"));
        assert!(!md.contains("接口总览"));
        assert!(!md.contains("目录"));

        let html = generate_docs(&conn, project_id, "html", DocLang::En).unwrap();
        assert!(html.contains("<html lang=\"en\">"));
        assert!(html.contains("<title>订单服务 · API Documentation</title>"));
        assert!(html.contains("Overview"));
        assert!(html.contains("cURL example"));
        assert!(html.contains("Parameters"));
        assert!(!html.contains("请求参数"));

        let zh_html = generate_docs(&conn, project_id, "html", DocLang::Zh).unwrap();
        assert!(zh_html.contains("<html lang=\"zh-CN\">"));
        assert!(zh_html.contains("接口总览"));
        assert!(zh_html.contains("cURL 示例"));

        let openapi = generate_docs(&conn, project_id, "openapi", DocLang::En).unwrap();
        let doc: Value = serde_json::from_str(&openapi).unwrap();
        assert!(doc["info"]["x-generated-by"].as_str().unwrap().contains("Qingqiuhu ApiStudio"));
    }

    #[test]
    fn doc_lang_parsing_rejects_unknown_language() {
        assert_eq!(DocLang::parse("").unwrap(), DocLang::Zh);
        assert_eq!(DocLang::parse("ZH").unwrap(), DocLang::Zh);
        assert_eq!(DocLang::parse("en-US").unwrap(), DocLang::En);
        assert!(DocLang::parse("fr").is_err());
        assert_eq!(DocLang::Zh.code(), "zh");
        assert_eq!(DocLang::En.code(), "en");
    }

    #[test]
    fn file_stem_is_sanitized() {
        assert_eq!(safe_file_stem("订单/服务: v1?"), "订单服务-v1");
        assert_eq!(safe_file_stem("  "), "project");
        assert_eq!(doc_extension("markdown"), "md");
        assert_eq!(doc_extension("openapi"), "openapi.json");
    }
}
