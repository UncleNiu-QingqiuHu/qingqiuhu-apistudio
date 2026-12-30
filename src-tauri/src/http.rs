//! HTTP 执行引擎：预脚本 → 变量替换 → 认证/Cookie/Body 构造 → 发送 → 后脚本 → 断言。

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::StreamExt;
use reqwest::header::{HeaderName, HeaderValue};
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Url};

use crate::assert;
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
}

impl HttpEngine {
    pub fn new(settings: &AppSettings) -> Result<Self, String> {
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
        let out = script::run_script(&spec.pre_script, &current_vars, &method, &url_template, &effective_headers, &spec.body, None);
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

    // 2. URL 与查询参数
    let url_sub = variables::substitute(&url_template, &vars_for_sub);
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
            let k = variables::substitute(kv.key.trim(), &vars_for_sub);
            if k.is_empty() {
                continue;
            }
            let v = variables::substitute(&kv.value, &vars_for_sub);
            qp.append_pair(&k, &v);
        }
    }

    // 3. 请求头
    let mut final_headers: Vec<(String, String)> = Vec::new();
    for kv in &effective_headers {
        if !kv.enabled {
            continue;
        }
        let k = variables::substitute(kv.key.trim(), &vars_for_sub);
        if k.is_empty() {
            continue;
        }
        let v = variables::substitute(&kv.value, &vars_for_sub);
        final_headers.push((k, v));
    }

    // 4. 认证
    let auth = &spec.auth;
    match auth.auth_type.as_str() {
        "bearer" => {
            let token = variables::substitute(&auth.bearer_token, &vars_for_sub);
            if !token.trim().is_empty() {
                final_headers.push(("Authorization".into(), format!("Bearer {}", token.trim())));
            }
        }
        "basic" => {
            let user = variables::substitute(&auth.basic_username, &vars_for_sub);
            let pass = variables::substitute(&auth.basic_password, &vars_for_sub);
            let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
            final_headers.push(("Authorization".into(), format!("Basic {encoded}")));
        }
        "apikey" => {
            let name = variables::substitute(&auth.api_key_name, &vars_for_sub);
            let value = variables::substitute(&auth.api_key_value, &vars_for_sub);
            if !name.trim().is_empty() {
                if auth.api_key_in == "query" {
                    url.query_pairs_mut().append_pair(name.trim(), &value);
                } else {
                    final_headers.push((name.trim().to_string(), value));
                }
            }
        }
        "oauth2" => {
            let token = variables::substitute(&auth.oauth2_token, &vars_for_sub);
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
                variables::substitute(c.key.trim(), &vars_for_sub),
                variables::substitute(&c.value, &vars_for_sub)
            )
        })
        .collect();
    if !cookie_pairs.is_empty() {
        remove_header(&mut final_headers, "cookie");
        final_headers.push(("Cookie".into(), cookie_pairs.join("; ")));
    }

    let method_parsed = Method::from_bytes(method.as_bytes()).map_err(|e| format!("非法的请求方法 {method}: {e}"))?;
    let mut builder = engine
        .client()
        .request(method_parsed, url.clone())
        .timeout(Duration::from_millis(engine.timeout_ms));

    // 6. Body 与默认 Content-Type
    let body_type = spec.body_type.as_str();
    let mut body_preview_bytes: Vec<u8> = Vec::new();
    match body_type {
        "json" | "graphql" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/json; charset=utf-8".into()));
            }
            let body = variables::substitute(&spec.body, &vars_for_sub);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "xml" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "application/xml; charset=utf-8".into()));
            }
            let body = variables::substitute(&spec.body, &vars_for_sub);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "html" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "text/html; charset=utf-8".into()));
            }
            let body = variables::substitute(&spec.body, &vars_for_sub);
            body_preview_bytes = body.as_bytes().to_vec();
            builder = builder.body(body);
        }
        "text" => {
            if !has_header(&final_headers, "content-type") {
                final_headers.push(("Content-Type".into(), "text/plain; charset=utf-8".into()));
            }
            let body = variables::substitute(&spec.body, &vars_for_sub);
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
                let k = variables::substitute(kv.key.trim(), &vars_for_sub);
                if k.is_empty() {
                    continue;
                }
                let v = variables::substitute(&kv.value, &vars_for_sub);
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
                let k = variables::substitute(kv.key.trim(), &vars_for_sub);
                if k.is_empty() {
                    continue;
                }
                let v = variables::substitute(&kv.value, &vars_for_sub);
                if let Some(path) = v.strip_prefix('@') {
                    let path = path.trim();
                    let bytes = tokio::fs::read(path).await.map_err(|e| format!("读取上传文件失败 {path}: {e}"))?;
                    let file_name = std::path::Path::new(path)
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "file".into());
                    if body_preview_bytes.len() < 16 * 1024 {
                        body_preview_bytes.extend_from_slice(format!("{k}=@{path}; ").as_bytes());
                    }
                    form = form.part(k, Part::bytes(bytes).file_name(file_name));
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
            let raw = variables::substitute(&spec.body, &vars_for_sub);
            let path = raw.trim();
            let bytes = if !path.is_empty() && std::path::Path::new(path).is_file() {
                tokio::fs::read(path).await.map_err(|e| format!("读取二进制文件失败 {path}: {e}"))?
            } else {
                raw.into_bytes()
            };
            body_preview_bytes = bytes.iter().take(16 * 1024).copied().collect();
            builder = builder.body(bytes);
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
    let headers: Vec<KeyValue> = resp
        .headers()
        .iter()
        .map(|(k, v)| KeyValue::new(k.as_str(), v.to_str().unwrap_or("<binary>")))
        .collect();

    let mut buf: Vec<u8> = Vec::new();
    let mut total: u64 = 0;
    let mut truncated = false;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("读取响应失败: {e}"))?;
        total += chunk.len() as u64;
        if buf.len() < MAX_BODY_BYTES {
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
    };

    // 9. 后执行脚本
    if !spec.post_script.trim().is_empty() {
        let current_vars = map_to_vars(&vars_map);
        let out = script::run_script(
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

    // 10. 断言
    tests.extend(assert::evaluate_assertions(&spec.assertions, &response));

    Ok(ExecuteOutcome {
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
    })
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
}
