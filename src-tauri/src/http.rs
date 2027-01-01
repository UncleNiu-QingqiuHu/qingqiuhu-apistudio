//! HTTP 执行引擎：预脚本 → 变量替换 → 认证/Cookie/Body 构造 → 发送 → 后脚本 → 断言。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::StreamExt;
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use reqwest::{Body, Client, Method, Url};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

use crate::assert;
use crate::cookies::CookieJar;
use crate::model::*;
use crate::script;
use crate::variables;

#[allow(deprecated)] // ring 提供者在本机 Windows 工具链下无需 cmake/nasm；aws-lc 无法构建
fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // 忽略重复安装（测试里可能多次调用）
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Clone)]
pub struct HttpEngine {
    verify_client: Client,
    insecure_client: Client,
    pub verify_tls: bool,
    pub timeout_ms: u64,
    /// 按项目作用域隔离的 Cookie 罐：自动回传响应里的 Set-Cookie
    pub cookies: std::sync::Arc<CookieJar>,
}

impl HttpEngine {
    pub fn new(settings: &AppSettings) -> Result<Self, String> {
        Self::with_cookies(settings, std::sync::Arc::new(CookieJar::new()))
    }

    /// 复用已有 Cookie 罐重建引擎（设置变更时保留会话内已收到的 Cookie）。
    pub fn with_cookies(settings: &AppSettings, cookies: std::sync::Arc<CookieJar>) -> Result<Self, String> {
        ensure_crypto_provider();
        let ua = format!("Qingqiuhu-APStudio/{}", env!("CARGO_PKG_VERSION"));
        let follow = settings.follow_redirects;
        let build = |insecure: bool| -> Result<Client, String> {
            let policy = if follow { Policy::limited(10) } else { Policy::none() };
            let mut b = Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .redirect(policy)
                .user_agent(ua.clone());
            if insecure {
                b = b.danger_accept_invalid_certs(true);
            }
            b.build().map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
        };
        Ok(Self {
            verify_client: build(false)?,
            insecure_client: build(true)?,
            verify_tls: settings.verify_tls,
            timeout_ms: settings.timeout_ms.max(1),
            cookies,
        })
    }

    fn client(&self) -> &Client {
        if self.verify_tls { &self.verify_client } else { &self.insecure_client }
    }
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push_str("…(已截断)");
    out
}

fn guess_content_kind(body: &str) -> String {
    let t = body.trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        return "json".into();
    }
    if t.starts_with('<') {
        let lower = t.chars().take(256).collect::<String>().to_lowercase();
        if lower.contains("<html") || lower.contains("<!doctype html") {
            return "html".into();
        }
        return "xml".into();
    }
    "text".into()
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

fn remove_header(headers: &mut Vec<(String, String)>, name: &str) {
    headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
}

fn map_to_vars(map: &BTreeMap<String, String>) -> Vec<KeyValue> {
    map.iter().map(|(k, v)| KeyValue::new(k.clone(), v.clone())).collect()
}

#[allow(clippy::too_many_arguments)]
fn apply_script_outcome(
    outcome: script::ScriptOutcome,
    vars_map: &mut BTreeMap<String, String>,
    env_set: &mut BTreeMap<String, String>,
    env_unset: &mut Vec<String>,
    global_set: &mut BTreeMap<String, String>,
    global_unset: &mut Vec<String>,
    tests: &mut Vec<TestResult>,
    logs: &mut Vec<String>,
    script_error: &mut Option<String>,
) {
    for (k, v) in &outcome.vars {
        vars_map.insert(k.clone(), v.clone());
    }
    for (k, v) in &outcome.environment_set {
        env_set.insert(k.clone(), v.clone());
    }
    for k in &outcome.environment_unset {
        env_unset.push(k.clone());
    }
    for (k, v) in &outcome.globals_set {
        global_set.insert(k.clone(), v.clone());
    }
    for k in &outcome.globals_unset {
        global_unset.push(k.clone());
    }
    tests.extend(outcome.tests);
    logs.extend(outcome.logs);
    if let Some(err) = outcome.error {
        if script_error.is_none() {
            *script_error = Some(err);
        }
    }
}

/// 一次执行的输入变量集。
pub struct EngineVars<'a> {
    pub global_vars: &'a [KeyValue],
    pub env_vars: &'a [KeyValue],
    pub runtime_vars: &'a [KeyValue],
}

/// 执行一次完整请求。网络层错误返回 Err；脚本错误记录在 outcome.script_error 中。
pub async fn execute(engine: &HttpEngine, spec: &RequestSpec, vars: EngineVars<'_>) -> Result<ExecuteOutcome, String> {
    Ok(execute_impl(engine, spec, vars, None, None).await?.0)
}

/// 带 Cookie 罐作用域的执行：`cookie_scope` 通常传项目 id，用于自动回传该作用域下保存的 Set-Cookie。
pub async fn execute_scoped(
    engine: &HttpEngine,
    spec: &RequestSpec,
    vars: EngineVars<'_>,
    cookie_scope: Option<i64>,
) -> Result<ExecuteOutcome, String> {
    Ok(execute_impl(engine, spec, vars, None, cookie_scope).await?.0)
}

/// 执行请求并把响应体按原始字节流写入 `dir` 下的文件（不截断、不做文本解码）。
/// 与「发送」共用预脚本、变量替换、认证、Body 构造与 HTTP 版本选择，不执行后脚本与断言。
pub async fn download(
    engine: &HttpEngine,
    spec: &RequestSpec,
    vars: EngineVars<'_>,
    dir: &Path,
    cookie_scope: Option<i64>,
) -> Result<DownloadSaved, String> {
    let (outcome, saved) = execute_impl(engine, spec, vars, Some(dir), cookie_scope).await?;
    let path = saved.ok_or_else(|| "下载未生成文件".to_string())?;
    let file_name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(DownloadSaved {
        path: path.display().to_string(),
        file_name,
        size_bytes: outcome.response.size_bytes,
        status: outcome.response.status,
        url: outcome.request.url,
        http_version: outcome.response.http_version,
    })
}

async fn execute_impl(
    engine: &HttpEngine,
    spec: &RequestSpec,
    vars: EngineVars<'_>,
    download_dir: Option<&Path>,
    cookie_scope: Option<i64>,
) -> Result<(ExecuteOutcome, Option<PathBuf>), String> {
    let merged = variables::merge_vars(vars.global_vars, vars.env_vars, vars.runtime_vars);
    let mut vars_map: BTreeMap<String, String> = merged.iter().map(|kv| (kv.key.clone(), kv.value.clone())).collect();

    let mut env_set: BTreeMap<String, String> = BTreeMap::new();
    let mut env_unset: Vec<String> = Vec::new();
    let mut global_set: BTreeMap<String, String> = BTreeMap::new();
    let mut global_unset: Vec<String> = Vec::new();
    let mut tests: Vec<TestResult> = Vec::new();
    let mut logs: Vec<String> = Vec::new();
    let mut script_error: Option<String> = None;

    let mut method = if spec.method.trim().is_empty() { "GET".to_string() } else { spec.method.trim().to_uppercase() };
    let mut url_template = spec.url.trim().to_string();
    let mut effective_headers: Vec<KeyValue> = spec.headers.clone();

    // 1. 预执行脚本
    if !spec.pre_script.trim().is_empty() {
        let current_vars = map_to_vars(&vars_map);
        let out = script::run_script_isolated(&spec.pre_script, &current_vars, &method, &url_template, &effective_headers, &spec.body, None);
        if out.error.is_none() {
            if !out.headers.is_empty() {
                effective_headers = out.headers.clone();
            }
            if let Some(u) = &out.url {
                if !u.trim().is_empty() {
                    url_template = u.trim().to_string();
                }
            }
            if let Some(m) = &out.method {
                if !m.trim().is_empty() {
                    method = m.trim().to_uppercase();
                }
            }
        }
        apply_script_outcome(
            out,
            &mut vars_map,
            &mut env_set,
            &mut env_unset,
            &mut global_set,
            &mut global_unset,
            &mut tests,
            &mut logs,
            &mut script_error,
        );
    }

    let vars_for_sub: Vec<KeyValue> = map_to_vars(&vars_map);
    // 一次构建映射供全请求复用（P6）：URL/参数/头/body/断言的替换不再各自重建 HashMap
    let var_map = variables::VarMap::build(&vars_for_sub);

    // 2. URL 与查询参数
    let url_sub = variables::substitute_map(&url_template, &var_map);
    if !(url_sub.starts_with("http://") || url_sub.starts_with("https://")) {
        return Err(format!("URL 必须以 http:// 或 https:// 开头，当前为: {url_sub}"));
    }
    let mut url = Url::parse(&url_sub).map_err(|e| format!("URL 解析失败: {e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        for kv in &spec.query {
            if !kv.enabled {
                continue;
            }
            let k = variables::substitute_map(kv.key.trim(), &var_map);
            if k.is_empty() {
                continue;
            }
            let v = variables::substitute_map(&kv.value, &var_map);
            qp.append_pair(&k, &v);
        }
    }

    // 3. 请求头
    let mut final_headers: Vec<(String, String)> = Vec::new();
    for kv in &effective_headers {
        if !kv.enabled {
            continue;
        }
        let k = variables::substitute_map(kv.key.trim(), &var_map);
        if k.is_empty() {
            continue;
        }
        let v = variables::substitute_map(&kv.value, &var_map);
        final_headers.push((k, v));
    }

    // 4. 认证
    let auth = &spec.auth;
    match auth.auth_type.as_str() {
        "bearer" => {
            let token = variables::substitute_map(&auth.bearer_token, &var_map);
            if !token.trim().is_empty() {
                final_headers.push(("Authorization".into(), format!("Bearer {}", token.trim())));
            }
        }
        "basic" => {
            let user = variables::substitute_map(&auth.basic_username, &var_map);
            let pass = variables::substitute_map(&auth.basic_password, &var_map);
            // 与 bearer 行为对齐：用户名与密码均为空时不发送 Authorization 头，避免 `Basic Og==` 被网关拒绝
            if !user.trim().is_empty() || !pass.trim().is_empty() {
                let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                final_headers.push(("Authorization".into(), format!("Basic {encoded}")));
            }
        }
        "apikey" => {
            let name = variables::substitute_map(&auth.api_key_name, &var_map);
            let value = variables::substitute_map(&auth.api_key_value, &var_map);
            if !name.trim().is_empty() {
                if auth.api_key_in == "query" {
                    url.query_pairs_mut().append_pair(name.trim(), &value);
                } else {
                    final_headers.push((name.trim().to_string(), value));
                }
            }
        }
        "oauth2" => {
            let token = variables::substitute_map(&auth.oauth2_token, &var_map);
            if !token.trim().is_empty() {
                if auth.oauth2_add_to == "query" {
                    let name = if auth.oauth2_query_name.trim().is_empty() {
                        "access_token"
                    } else {
                        auth.oauth2_query_name.trim()
                    };
                    url.query_pairs_mut().append_pair(name, token.trim());
                } else {
                    let prefix = if auth.oauth2_header_prefix.trim().is_empty() {
                        "Bearer"
                    } else {
                        auth.oauth2_header_prefix.trim()
                    };
                    final_headers.push(("Authorization".into(), format!("{prefix} {}", token.trim())));
                }
            }
        }
        _ => {}
    }

    // 5. Cookie
    let cookie_pairs: Vec<String> = spec
        .cookies
        .iter()
        .filter(|c| c.enabled && !c.key.trim().is_empty())
        .map(|c| {
            format!(
                "{}={}",
                variables::substitute_map(c.key.trim(), &var_map),
                variables::substitute_map(&c.value, &var_map)
            )
        })
        .collect();
    if !cookie_pairs.is_empty() {
        remove_header(&mut final_headers, "cookie");
        final_headers.push(("Cookie".into(), cookie_pairs.join("; ")));
    } else if !has_header(&final_headers, "cookie") {
        // 未显式指定 Cookie 时，自动回传该作用域下保存的 Cookie（同域、同路径、未过期）
        if let Some(scope) = cookie_scope {
            if let Some(jar_cookie) = engine.cookies.header_for(scope, &url) {
                final_headers.push(("Cookie".into(), jar_cookie));
            }
        }
    }

    let method_parsed = Method::from_bytes(method.as_bytes()).map_err(|e| format!("非法的请求方法 {method}: {e}"))?;
    // HTTP 协议版本：显式指定后 reqwest 不再自动协商（https 仍走 TLS ALPN，明文 http 选 HTTP/2 时按 h2c 先验知识发送）
    let http_version = request_version(spec);
    let mut builder = engine
        .client()
        .request(method_parsed, url.clone())
        .version(http_version)
        .timeout(Duration::from_millis(engine.timeout_ms));

    // 6. Body 与默认 Content-Type
    let body_type = spec.body_type.as_str();
    let mut body_preview_bytes: Vec<u8> = Vec::new();
    match body_type {
        "json" | "graphql" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/json; charset=utf-8".into()));
            }
            let body = variables::substitute_map(&spec.body, &var_map);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "xml" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/xml; charset=utf-8".into()));
            }
            let body = variables::substitute_map(&spec.body, &var_map);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "html" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "text/html; charset=utf-8".into()));
            }
            let body = variables::substitute_map(&spec.body, &var_map);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "text" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "text/plain; charset=utf-8".into()));
            }
            let body = variables::substitute_map(&spec.body, &var_map);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "urlencoded" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/x-www-form-urlencoded; charset=utf-8".into()));
            }
            let mut parts: Vec<String> = Vec::new();
            for kv in &spec.urlencoded {
                if !kv.enabled {
                    continue;
                }
                let k = variables::substitute_map(kv.key.trim(), &var_map);
                if k.is_empty() {
                    continue;
                }
                let v = variables::substitute_map(&kv.value, &var_map);
                parts.push(format!("{}={}", urlencoding::encode(&k), urlencoding::encode(&v)));
            }
            let body = parts.join("&");
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "form_data" => {
            // multipart 由 reqwest 自行设置带 boundary 的 Content-Type，手动设置会破坏边界。
            remove_header(&mut final_headers, "content-type");
            let mut form = Form::new();
            for kv in &spec.form_data {
                if !kv.enabled {
                    continue;
                }
                let k = variables::substitute_map(kv.key.trim(), &var_map);
                if k.is_empty() {
                    continue;
                }
                let v = variables::substitute_map(&kv.value, &var_map);
                if let Some(path) = v.strip_prefix('@') {
                    let path = path.trim();
                    let file = tokio::fs::File::open(path).await.map_err(|e| format!("读取上传文件失败 {path}: {e}"))?;
                    let file_name = std::path::Path::new(path)
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "file".into());
                    if body_preview_bytes.len() < 16 * 1024 {
                        body_preview_bytes.extend_from_slice(format!("{k}=@{path}; ").as_bytes());
                    }
                    // 流式上传（P4）：文件按 64KB 块直接进请求流，不再整文件读入堆内存
                    let stream = ReaderStream::with_capacity(file, 64 * 1024);
                    form = form.part(k, Part::stream(Body::wrap_stream(stream)).file_name(file_name));
                } else {
                    if body_preview_bytes.len() < 16 * 1024 {
                        body_preview_bytes.extend_from_slice(format!("{k}={v}; ").as_bytes());
                    }
                    form = form.text(k, v);
                }
            }
            builder = builder.multipart(form);
        }
        "binary" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/octet-stream".into()));
            }
            let raw = variables::substitute_map(&spec.body, &var_map);
            let path = raw.trim();
            if !path.is_empty() && std::path::Path::new(path).is_file() {
                // 流式上传（P4）：预览只采样前 16KB，主体从文件头按 64KB 块进请求流
                let mut file = tokio::fs::File::open(path).await.map_err(|e| format!("读取二进制文件失败 {path}: {e}"))?;
                let mut buf = vec![0u8; 16 * 1024];
                let n = file.read(&mut buf).await.map_err(|e| format!("读取二进制文件失败 {path}: {e}"))?;
                body_preview_bytes = buf[..n].to_vec();
                let _ = file.seek(std::io::SeekFrom::Start(0)).await;
                builder = builder.body(Body::wrap_stream(ReaderStream::with_capacity(file, 64 * 1024)));
            } else {
                body_preview_bytes = raw.as_bytes().iter().take(16 * 1024).copied().collect();
                builder = builder.body(raw);
            }
        }
        _ => {}
    }

    // 7. 应用请求头
    for (k, v) in &final_headers {
        let name = HeaderName::from_bytes(k.as_bytes()).map_err(|_| format!("非法的请求头名称: {k}"))?;
        let val = HeaderValue::from_str(v).map_err(|_| format!("非法的请求头值（{k}）: 包含换行或非法字符"))?;
        builder = builder.header(name, val);
    }

    // 8. 发送并读取响应
    let request = builder.build().map_err(|e| format!("构造请求失败: {e}"))?;
    let executed = ExecutedRequest {
        method: request.method().to_string(),
        url: request.url().to_string(),
        headers: request.headers().iter().map(|(k, v)| KeyValue::new(k.as_str(), v.to_str().unwrap_or("<binary>"))).collect(),
        body_preview: truncate_chars(&String::from_utf8_lossy(&body_preview_bytes), 8192),
    };

    let started = Instant::now();
    let resp = engine
        .client()
        .execute(request)
        .await
        .map_err(|e| format!("请求失败: {}", describe_reqwest_error(&e)))?;

    let status = resp.status();
    let status_text = status.canonical_reason().unwrap_or("").to_string();
    let resp_version = resp.version();
    let headers: Vec<KeyValue> = resp
        .headers()
        .iter()
        .map(|(k, v)| KeyValue::new(k.as_str(), v.to_str().unwrap_or("<binary>")))
        .collect();
    if let Some(scope) = cookie_scope {
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .map(str::to_string)
            .collect();
        if !set_cookies.is_empty() {
            engine.cookies.store_response(scope, &url, &set_cookies);
        }
    }

    // 下载模式：按响应头 / URL 推断文件名并流式写入磁盘，保留原始字节（不截断）
    let mut saved_path: Option<PathBuf> = None;
    let mut file: Option<tokio::fs::File> = None;
    if let Some(dir) = download_dir {
        tokio::fs::create_dir_all(dir).await.map_err(|e| format!("创建下载目录失败 {}: {e}", dir.display()))?;
        let name = download_file_name(&headers, url.as_str());
        let (path, f) = create_unique_file(dir, &name).await?;
        saved_path = Some(path);
        file = Some(f);
    }

    let mut buf: Vec<u8> = Vec::new();
    let mut total: u64 = 0;
    let mut truncated = false;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("读取响应失败: {e}"))?;
        total += chunk.len() as u64;
        if let Some(f) = file.as_mut() {
            f.write_all(&chunk).await.map_err(|e| format!("写入下载文件失败: {e}"))?;
        } else if buf.len() < MAX_BODY_BYTES {
            let remain = MAX_BODY_BYTES - buf.len();
            let take = chunk.len().min(remain);
            buf.extend_from_slice(&chunk[..take]);
            if take < chunk.len() {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    if let Some(f) = file.as_mut() {
        f.flush().await.map_err(|e| format!("写入下载文件失败: {e}"))?;
    }
    let duration_ms = started.elapsed().as_millis() as u64;

    let body_lossy = String::from_utf8_lossy(&buf).to_string();
    let response = HttpResponsePayload {
        status: status.as_u16(),
        status_text,
        headers,
        content_kind: guess_content_kind(&body_lossy),
        body: body_lossy,
        duration_ms,
        size_bytes: total,
        truncated,
        http_version: version_label(resp_version),
    };

    // 9. 后执行脚本（下载模式只落盘响应体，不执行后脚本与断言）
    if download_dir.is_none() && !spec.post_script.trim().is_empty() {
        let current_vars = map_to_vars(&vars_map);
        let out = script::run_script_isolated(
            &spec.post_script,
            &current_vars,
            &executed.method,
            &executed.url,
            &effective_headers,
            &spec.body,
            Some(&response),
        );
        apply_script_outcome(
            out,
            &mut vars_map,
            &mut env_set,
            &mut env_unset,
            &mut global_set,
            &mut global_unset,
            &mut tests,
            &mut logs,
            &mut script_error,
        );
    }

    // 10. 断言（下载模式跳过）
    if download_dir.is_none() {
        tests.extend(assert::evaluate_assertions(&spec.assertions, &response));
    }

    Ok((
        ExecuteOutcome {
            request: executed,
            response,
            tests,
            logs,
            script_error,
            env_updates: env_set.into_iter().map(|(k, v)| KeyValue::new(k, v)).collect(),
            env_removals: env_unset,
            global_updates: global_set.into_iter().map(|(k, v)| KeyValue::new(k, v)).collect(),
            global_removals: global_unset,
            variable_updates: Vec::new(),
        },
        saved_path,
    ))
}

fn wants_http2(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "http2" | "http/2" | "h2" | "2")
}

fn request_version(spec: &RequestSpec) -> reqwest::Version {
    if wants_http2(&spec.http_version) { reqwest::Version::HTTP_2 } else { reqwest::Version::HTTP_11 }
}

fn version_label(version: reqwest::Version) -> String {
    match version {
        reqwest::Version::HTTP_09 => "HTTP/0.9",
        reqwest::Version::HTTP_10 => "HTTP/1.0",
        reqwest::Version::HTTP_11 => "HTTP/1.1",
        reqwest::Version::HTTP_2 => "HTTP/2",
        reqwest::Version::HTTP_3 => "HTTP/3",
        _ => "HTTP",
    }
    .to_string()
}

fn header_lookup<'a>(headers: &'a [KeyValue], name: &str) -> Option<&'a str> {
    headers.iter().find(|h| h.key.eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// 解析 Content-Disposition 中的 filename*（RFC 5987，优先）与 filename。
fn content_disposition_filename(value: &str) -> Option<String> {
    let mut plain: Option<String> = None;
    for part in value.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if key == "filename*" {
            let rest = val.split_once("''").map(|(_, r)| r).unwrap_or(val);
            let rest = rest.trim().trim_matches('"');
            if let Ok(decoded) = urlencoding::decode(rest) {
                let s = decoded.trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        } else if key == "filename" && plain.is_none() {
            let s = val.trim().trim_matches('"').trim_matches('\'').trim().to_string();
            if !s.is_empty() {
                plain = Some(s);
            }
        }
    }
    plain
}

fn extension_for_content_type(ct: &str) -> Option<&'static str> {
    let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match mime.as_str() {
        "application/json" => Some("json"),
        "text/html" => Some("html"),
        "text/xml" | "application/xml" => Some("xml"),
        "text/csv" => Some("csv"),
        "text/plain" => Some("txt"),
        "text/css" => Some("css"),
        "application/javascript" | "text/javascript" => Some("js"),
        "application/pdf" => Some("pdf"),
        "application/zip" => Some("zip"),
        "application/gzip" | "application/x-gzip" => Some("gz"),
        "application/x-tar" => Some("tar"),
        "application/x-7z-compressed" => Some("7z"),
        "application/vnd.rar" => Some("rar"),
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        "application/octet-stream" => Some("bin"),
        "application/vnd.ms-excel" => Some("xls"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Some("xlsx"),
        "application/msword" => Some("doc"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => Some("docx"),
        _ => None,
    }
}

/// 过滤文件名中的非法字符与路径分隔符，避免写到下载目录之外。
fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    trimmed.chars().take(120).collect()
}

/// 推断下载文件名：Content-Disposition → URL 末段路径 → response；无扩展名时按 Content-Type 补齐。
fn download_file_name(headers: &[KeyValue], url: &str) -> String {
    let ct = header_lookup(headers, "content-type");
    let from_url = Url::parse(url)
        .ok()
        .and_then(|u| u.path_segments().and_then(|mut segs| segs.next_back().map(|s| s.to_string())))
        .filter(|s| !s.is_empty());
    let raw = header_lookup(headers, "content-disposition")
        .and_then(content_disposition_filename)
        .or(from_url)
        .unwrap_or_else(|| "response".into());
    let mut name = sanitize_filename(&raw);
    if name.is_empty() {
        name = "response".into();
    }
    if !name.contains('.') {
        if let Some(ext) = ct.and_then(extension_for_content_type) {
            name.push('.');
            name.push_str(ext);
        }
    }
    name
}

async fn create_unique_file(dir: &Path, name: &str) -> Result<(PathBuf, tokio::fs::File), String> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 0..1000 {
        let candidate = if i == 0 { name.to_string() } else { format!("{stem} ({i}){ext}") };
        let path = dir.join(&candidate);
        match tokio::fs::OpenOptions::new().write(true).create_new(true).open(&path).await {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建下载文件失败 {}: {e}", path.display())),
        }
    }
    Err(format!("无法在下载目录创建文件：{name}"))
}

fn describe_reqwest_error(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut source: Option<&dyn std::error::Error> = std::error::Error::source(e);
    while let Some(s) = source {
        msg.push_str(" ← ");
        msg.push_str(&s.to_string());
        source = s.source();
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn test_engine() -> HttpEngine {
        HttpEngine::new(&AppSettings::default()).unwrap()
    }

    /// 启动一个只应答一次的本地 TCP 服务，返回地址与实际收到的原始请求。
    fn one_shot_server(body: &'static str, content_type: &'static str) -> (std::net::SocketAddr, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            // 读到请求头结束，再按 content-length 读 body
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).to_string();
                if let Some(pos) = text.find("\r\n\r\n") {
                    let headers_part = &text[..pos];
                    let content_length = headers_part
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.eq_ignore_ascii_case("content-length") { v.trim().parse::<usize>().ok() } else { None }
                        })
                        .unwrap_or(0);
                    if raw.len() >= pos + 4 + content_length {
                        break;
                    }
                }
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&raw).to_string()
        });
        (addr, handle)
    }

    /// 应答一次并带 Set-Cookie 的生产式服务器
    fn set_cookie_server() -> (std::net::SocketAddr, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&raw).contains("\r\n\r\n") {
                    break;
                }
            }
            let body = "ok";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nSet-Cookie: sid=abc123; Path=/; HttpOnly\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&raw).to_string()
        });
        (addr, handle)
    }

    #[tokio::test]
    async fn cookie_jar_roundtrips_set_cookie_and_respects_scope_and_explicit_cookie() {
        let engine = test_engine();
        // 第一次请求拿到 Set-Cookie，写入 scope=7 的罐子
        let (addr, server) = set_cookie_server();
        let spec = RequestSpec { url: format!("http://{addr}/login"), method: "GET".into(), ..Default::default() };
        let vars = || EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] };
        let out = execute_scoped(&engine, &spec, vars(), Some(7)).await.unwrap();
        assert_eq!(out.response.status, 200);
        let _ = server.join().unwrap();
        assert_eq!(engine.cookies.list(7).len(), 1);

        // 同 scope 第二次请求自动带上 Cookie
        let (addr, server) = set_cookie_server();
        let spec = RequestSpec { url: format!("http://{addr}/me"), method: "GET".into(), ..Default::default() };
        execute_scoped(&engine, &spec, vars(), Some(7)).await.unwrap();
        let raw = server.join().unwrap();
        assert!(raw.to_ascii_lowercase().contains("cookie: sid=abc123"), "自动回传 Cookie 失败: {raw}");

        // 其它 scope 不带 Cookie（项目隔离）
        let (addr, server) = set_cookie_server();
        let spec = RequestSpec { url: format!("http://{addr}/me"), method: "GET".into(), ..Default::default() };
        execute_scoped(&engine, &spec, vars(), Some(8)).await.unwrap();
        let raw = server.join().unwrap();
        assert!(!raw.to_ascii_lowercase().contains("cookie:"), "不同 scope 不应共享 Cookie: {raw}");

        // 显式 Cookie 优先，不被罐子覆盖
        let (addr, server) = set_cookie_server();
        let spec = RequestSpec {
            url: format!("http://{addr}/me"),
            method: "GET".into(),
            headers: vec![KeyValue::new("Cookie", "manual=1")],
            ..Default::default()
        };
        execute_scoped(&engine, &spec, vars(), Some(7)).await.unwrap();
        let raw = server.join().unwrap();
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains("cookie: manual=1"), "显式 Cookie 应保留: {raw}");
        assert!(!lower.contains("sid=abc123"), "显式 Cookie 存在时不应再注入罐子 Cookie: {raw}");
    }

    #[tokio::test]
    async fn applies_vars_auth_cookie_query_and_reports_assertions() {
        let (addr, server) = one_shot_server(r#"{"code":0,"data":{"token":"tk-1"}}"#, "application/json");
        let engine = test_engine();
        let spec = RequestSpec {
            method: "POST".into(),
            url: format!("http://{}/api/v1/items", addr),
            query: vec![KeyValue::new("id", "{{uid}}"), KeyValue { key: "skip".into(), value: "x".into(), enabled: false, ..Default::default() }],
            headers: vec![KeyValue::new("X-Token", "{{tok}}")],
            cookies: vec![KeyValue::new("sid", "s-{{uid}}")],
            auth: AuthConfig { auth_type: "bearer".into(), bearer_token: "bt-{{uid}}".into(), ..Default::default() },
            body_type: "json".into(),
            body: r#"{"name":"{{uid}}"}"#.into(),
            post_script: "pm.environment.set('token', pm.response.json().data.token); pm.test('code 0', function(){ pm.expect(pm.response.json().code).to.equal(0); });".into(),
            assertions: vec![Assertion { name: "状态码 200".into(), source: "status_code".into(), target: String::new(), operator: "eq".into(), value: "200".into(), enabled: true }],
            ..Default::default()
        };
        let env_vars = vec![KeyValue::new("uid", "42"), KeyValue::new("tok", "abc")];
        let out = execute(
            &engine,
            &spec,
            EngineVars { global_vars: &[], env_vars: &env_vars, runtime_vars: &[] },
        )
        .await
        .unwrap();

        assert_eq!(out.response.status, 200);
        assert_eq!(out.response.content_kind, "json");
        assert_eq!(out.response.size_bytes, r#"{"code":0,"data":{"token":"tk-1"}}"#.len() as u64);
        assert!(!out.response.truncated);
        assert_eq!(out.tests.len(), 2, "脚本测试 + 断言，共 2 条: {:?}", out.tests);
        assert!(out.tests.iter().all(|t| t.passed), "{:?}", out.tests);
        assert_eq!(out.env_updates.iter().find(|kv| kv.key == "token").map(|kv| kv.value.as_str()), Some("tk-1"));
        assert!(out.request.url.contains("id=42"), "query 未拼接变量: {}", out.request.url);
        assert!(!out.request.url.contains("skip"), "禁用的 query 不应发送");

        let raw = server.join().unwrap();
        let first_line = raw.lines().next().unwrap_or("");
        assert!(first_line.starts_with("POST /api/v1/items?"), "请求行异常: {first_line}");
        assert!(first_line.contains("id=42"), "query 应为 id=42: {first_line}");
        let lower = raw.to_lowercase();
        assert!(lower.contains("x-token: abc"), "自定义请求头未替换变量: {raw}");
        assert!(lower.contains("authorization: bearer bt-42"), "Bearer 认证未生效: {raw}");
        assert!(lower.contains("cookie: sid=s-42"), "Cookie 未生效: {raw}");
        assert!(lower.contains("content-type: application/json"), "默认 JSON Content-Type 缺失: {raw}");
        assert!(raw.contains(r#"{"name":"42"}"#), "请求体未替换变量: {raw}");
    }

    #[tokio::test]
    async fn urlencoded_and_basic_auth_work() {
        let (addr, server) = one_shot_server("ok", "text/plain");
        let engine = test_engine();
        let spec = RequestSpec {
            method: "POST".into(),
            url: format!("http://{}/form", addr),
            auth: AuthConfig {
                auth_type: "basic".into(),
                basic_username: "alice".into(),
                basic_password: "p@ss".into(),
                ..Default::default()
            },
            body_type: "urlencoded".into(),
            urlencoded: vec![KeyValue::new("a b", "c&d"), KeyValue::new("n", "1")],
            ..Default::default()
        };
        let out = execute(&engine, &spec, EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] })
            .await
            .unwrap();
        assert_eq!(out.response.status, 200);
        let raw = server.join().unwrap();
        let lower = raw.to_lowercase();
        // base64("alice:p@ss") = YWxpY2U6cEBzcw==
        assert!(lower.contains("authorization: basic ywxpy2u6cebzcw=="), "Basic 认证错误: {raw}");
        assert!(lower.contains("content-type: application/x-www-form-urlencoded"), "{raw}");
        assert!(raw.contains("a+b=c%26d") || raw.contains("a%20b=c%26d"), "form 编码异常: {raw}");
        assert!(raw.contains("n=1"), "{raw}");
    }

    #[tokio::test]
    async fn basic_auth_with_empty_credentials_sends_no_authorization_header() {
        // B4：Basic 用户名与密码均为空时与 bearer 行为对齐——不发送 Authorization 头，
        // 避免 `Basic Og==`（":" 的 base64）被部分网关拒绝
        let (addr, server) = one_shot_server("ok", "text/plain");
        let engine = test_engine();
        let spec = RequestSpec {
            method: "GET".into(),
            url: format!("http://{}/basic-empty", addr),
            auth: AuthConfig { auth_type: "basic".into(), ..Default::default() },
            ..Default::default()
        };
        let out = execute(&engine, &spec, EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] })
            .await
            .unwrap();
        assert_eq!(out.response.status, 200);
        let raw = server.join().unwrap();
        let lower = raw.to_lowercase();
        assert!(!lower.contains("authorization:"), "空 Basic 凭据不应发送 Authorization 头: {raw}");
    }

    #[tokio::test]
    async fn large_response_is_truncated_and_counted() {
        // 动态构造超过 2MB 的 body
        let big: &'static str = Box::leak("x".repeat(MAX_BODY_BYTES + 5000).into_boxed_str());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let total_len = big.len();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {total_len}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(big.as_bytes());
            let _ = stream.flush();
        });
        let engine = test_engine();
        let spec = RequestSpec { method: "GET".into(), url: format!("http://{addr}/big"), ..Default::default() };
        let out = execute(&engine, &spec, EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] })
            .await
            .unwrap();
        handle.join().unwrap();
        assert!(out.response.truncated);
        assert_eq!(out.response.body.len(), MAX_BODY_BYTES);
        assert_eq!(out.response.size_bytes, total_len as u64);
    }

    #[tokio::test]
    async fn invalid_url_is_rejected() {
        let engine = test_engine();
        let spec = RequestSpec { method: "GET".into(), url: "ftp://example.com".into(), ..Default::default() };
        let err = execute(&engine, &spec, EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] }).await.unwrap_err();
        assert!(err.contains("http://"), "错误信息应提示协议要求: {err}");
    }

    #[test]
    fn request_spec_defaults_http_version_when_missing() {
        let spec: RequestSpec = serde_json::from_str(r#"{"method":"GET","url":"https://example.com"}"#).unwrap();
        assert_eq!(spec.http_version, "http1.1", "旧数据缺少 http_version 时应默认 http1.1");
        assert_eq!(version_label(reqwest::Version::HTTP_11), "HTTP/1.1");
        assert!(wants_http2("http2"));
        assert!(!wants_http2("http1.1"));
        let selected = RequestSpec { http_version: "http2".into(), ..Default::default() };
        assert_eq!(selected.http_version, "http2");
    }

    #[test]
    fn download_file_name_prefers_content_disposition_and_sanitizes() {
        let kv = |k: &str, v: &str| KeyValue::new(k, v);
        assert_eq!(
            download_file_name(
                &[kv("content-disposition", "attachment; filename*=UTF-8''%E6%8A%A5%E5%91%8A.pdf")],
                "http://example.com/a/b"
            ),
            "报告.pdf"
        );
        assert_eq!(
            download_file_name(&[kv("content-disposition", "attachment; filename=\"a b.txt\"")], "http://example.com/c"),
            "a b.txt"
        );
        assert_eq!(download_file_name(&[kv("content-type", "image/png")], "http://example.com/files/pic"), "pic.png");
        assert_eq!(
            download_file_name(&[kv("content-disposition", "attachment; filename=\"../evil\\name?.bin\"")], "http://example.com/"),
            "name_.bin"
        );
        assert_eq!(download_file_name(&[kv("content-type", "application/json")], "http://example.com/api/users"), "users.json");
        assert_eq!(download_file_name(&[], "http://example.com/"), "response");
    }

    #[tokio::test]
    async fn download_streams_full_binary_body_without_memory_cap() {
        let payload: Vec<u8> = (0..(MAX_BODY_BYTES + 12345)).map(|i| (i % 251) as u8).collect();
        let expected = payload.clone();
        let total = payload.len();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"report data.bin\"\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&payload);
                let _ = stream.flush();
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let engine = test_engine();
        let spec = RequestSpec { method: "GET".into(), url: format!("http://{addr}/files/raw"), ..Default::default() };
        let vars = || EngineVars { global_vars: &[], env_vars: &[], runtime_vars: &[] };
        let saved = download(&engine, &spec, vars(), dir.path(), None).await.unwrap();
        assert_eq!(saved.file_name, "report data.bin");
        assert_eq!(saved.status, 200);
        assert_eq!(saved.size_bytes, total as u64);
        assert_eq!(saved.http_version, "HTTP/1.1");
        assert_eq!(std::fs::read(&saved.path).unwrap(), expected, "下载文件应保留完整原始字节");
        let saved2 = download(&engine, &spec, vars(), dir.path(), None).await.unwrap();
        assert_eq!(saved2.file_name, "report data (1).bin", "同名下载应自动编号而不覆盖");
        assert!(std::path::Path::new(&saved.path).exists());
        handle.join().unwrap();
    }

    #[test]
    fn http_version_selection_maps_to_reqwest_version() {
        assert_eq!(request_version(&RequestSpec::default()), reqwest::Version::HTTP_11);
        assert_eq!(request_version(&RequestSpec { http_version: "http2".into(), ..Default::default() }), reqwest::Version::HTTP_2);
        assert_eq!(request_version(&RequestSpec { http_version: "HTTP/2".into(), ..Default::default() }), reqwest::Version::HTTP_2);
        assert_eq!(request_version(&RequestSpec { http_version: "http1.1".into(), ..Default::default() }), reqwest::Version::HTTP_11);
        assert_eq!(request_version(&RequestSpec { http_version: "".into(), ..Default::default() }), reqwest::Version::HTTP_11);
    }
}
