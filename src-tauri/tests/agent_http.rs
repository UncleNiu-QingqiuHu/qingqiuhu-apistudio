//! 用本地 mock 服务回归验证「测试连接」与「获取模型列表」的请求行为：
//! 端点拼接、鉴权头、不发送 max_tokens（兼容拒绝 max_tokens 的新模型）、非标准 /models 响应与错误提示。

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

use qingqiuhu_apistudio_lib::agent::{list_models, test_connection};
use qingqiuhu_apistudio_lib::model::AgentConfig;

#[derive(Debug)]
struct Recorded {
    method: String,
    path: String,
    headers: String,
    body: String,
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn route(method: &str, path: &str, body: &str) -> (&'static str, &'static str) {
    if path.starts_with("/forbidden/") {
        return ("401 Unauthorized", r#"{"error":{"message":"invalid api key"}}"#);
    }
    if method == "POST" && path.ends_with("/chat/completions") {
        // 模拟 gpt-5 / o 系列：只要请求体带 max_tokens 就直接 400
        if body.contains("\"max_tokens\"") {
            return (
                "400 Bad Request",
                r#"{"error":{"message":"Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead."}}"#,
            );
        }
        return (
            "200 OK",
            r#"{"id":"chatcmpl-mock","model":"mock-model","choices":[{"index":0,"message":{"role":"assistant","content":"pong"},"finish_reason":"stop"}]}"#,
        );
    }
    if method == "GET" && path == "/v1/models" {
        return ("200 OK", r#"{"object":"list","data":[{"id":"mock-model"},{"id":"alpha-model"},{"id":"mock-model"}]}"#);
    }
    if method == "GET" && path == "/alt/models" {
        // 非标准响应：models 数组 + name 字段
        return ("200 OK", r#"{"models":[{"name":"alt-b"},{"id":"alt-a"}]}"#);
    }
    ("404 Not Found", r#"{"error":"not found"}"#)
}

async fn handle(mut sock: TcpStream, log: Arc<Mutex<Vec<Recorded>>>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let content_length = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.eq_ignore_ascii_case("content-length") { v.trim().parse::<usize>().ok() } else { None }
        })
        .unwrap_or(0);
    while buf.len() < header_end + content_length {
        let n = match sock.read(&mut tmp).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = String::from_utf8_lossy(&buf[header_end..(header_end + content_length).min(buf.len())]).to_string();
    let first = head.lines().next().unwrap_or("").to_string();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    log.lock().await.push(Recorded { method: method.clone(), path: path.clone(), headers: head.clone(), body: body.clone() });

    let (status, json) = route(&method, &path, &body);
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
        json.len()
    );
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

async fn spawn_mock() -> (String, Arc<Mutex<Vec<Recorded>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else { break };
            let log3 = log2.clone();
            tokio::spawn(handle(sock, log3));
        }
    });
    (format!("http://{addr}"), log)
}

fn install_provider() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn config(base: &str) -> AgentConfig {
    AgentConfig {
        base_url: base.to_string(),
        api_key: "sk-test".into(),
        model: "mock-model".into(),
        ..AgentConfig::default()
    }
}

#[tokio::test]
async fn test_connection_omits_max_tokens_and_reports_success() {
    install_provider();
    let (base, log) = spawn_mock().await;
    let cfg = config(&format!("{base}/v1"));
    let msg = test_connection(&cfg).await.unwrap();
    assert_eq!(msg, "连接成功，模型: mock-model");

    let reqs = log.lock().await;
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r.method, "POST");
    assert_eq!(r.path, "/v1/chat/completions");
    assert!(r.headers.to_ascii_lowercase().contains("authorization: bearer sk-test"), "{}", r.headers);
    assert!(!r.body.contains("max_tokens"), "测试连接不应再发送 max_tokens: {}", r.body);
    let body: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(body["model"], "mock-model");
    assert_eq!(body["stream"], false);
}

#[tokio::test]
async fn test_connection_accepts_base_with_chat_completions_suffix() {
    install_provider();
    let (base, log) = spawn_mock().await;
    let cfg = config(&format!("{base}/v1/chat/completions"));
    assert_eq!(test_connection(&cfg).await.unwrap(), "连接成功，模型: mock-model");
    assert_eq!(log.lock().await[0].path, "/v1/chat/completions");
}

#[tokio::test]
async fn list_models_handles_standard_and_chat_completions_base() {
    install_provider();
    let (base, log) = spawn_mock().await;
    let mut cfg = config(&format!("{base}/v1"));
    let expected = vec!["alpha-model".to_string(), "mock-model".to_string()];
    assert_eq!(list_models(&cfg).await.unwrap(), expected);
    cfg.base_url = format!("{base}/v1/chat/completions");
    assert_eq!(list_models(&cfg).await.unwrap(), expected);

    let reqs = log.lock().await;
    assert_eq!(reqs.len(), 2);
    for r in reqs.iter() {
        assert_eq!(r.method, "GET");
        assert_eq!(r.path, "/v1/models");
        assert!(r.headers.to_ascii_lowercase().contains("authorization: bearer sk-test"), "{}", r.headers);
    }
}

#[tokio::test]
async fn list_models_parses_models_array_with_name_field() {
    install_provider();
    let (base, _log) = spawn_mock().await;
    let cfg = config(&format!("{base}/alt"));
    assert_eq!(list_models(&cfg).await.unwrap(), vec!["alt-a".to_string(), "alt-b".to_string()]);
}

#[tokio::test]
async fn list_models_explains_missing_models_endpoint() {
    install_provider();
    let (base, _log) = spawn_mock().await;
    let cfg = config(&format!("{base}/nomodels"));
    let err = list_models(&cfg).await.unwrap_err();
    assert!(err.contains("未提供模型列表接口"), "{err}");
    assert!(err.contains(&format!("{base}/nomodels/models")), "{err}");
}

#[tokio::test]
async fn errors_include_auth_hint_and_input_validation() {
    install_provider();
    let (base, _log) = spawn_mock().await;
    let mut cfg = config(&format!("{base}/forbidden"));
    let err = test_connection(&cfg).await.unwrap_err();
    assert!(err.contains("401"), "{err}");
    assert!(err.contains("请检查 API Key"), "{err}");
    assert!(err.contains(&format!("{base}/forbidden/chat/completions")), "{err}");

    cfg.base_url = format!("{base}/v1");
    cfg.model = "  ".into();
    assert_eq!(test_connection(&cfg).await.unwrap_err(), "请先填写模型名称");

    cfg.model = "mock-model".into();
    cfg.api_key = String::new();
    // 本地地址不强制 API Key（对应 Ollama 等本地模型）
    assert!(list_models(&cfg).await.is_ok());
    cfg.base_url = "https://api.example.com/v1".into();
    assert_eq!(list_models(&cfg).await.unwrap_err(), "请先填写 API Key");
}
