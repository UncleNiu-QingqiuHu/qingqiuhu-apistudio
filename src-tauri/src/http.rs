use std::time::Instant;

use futures_util::StreamExt;
use reqwest::header::CONTENT_TYPE;
use reqwest::Method;

use crate::model::{HttpResponsePayload, KeyValue, SendRequestPayload};

/// 单次响应体进内存的上限：超过就截断，只告诉前端被截了多少。
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// 把 `{{key}}` 形式的环境变量占位符替换成真实值。
pub fn substitute(input: &str, vars: &[KeyValue]) -> String {
    if !input.contains("{{") {
        return input.to_string();
    }
    let mut out = input.to_string();
    for kv in vars {
        if !kv.enabled || kv.key.trim().is_empty() {
            continue;
        }
        let token = ["{{", kv.key.trim(), "}}"].concat();
        if out.contains(&token) {
            out = out.replace(&token, &kv.value);
        }
    }
    out
}

fn has_content_type(headers: &[KeyValue], vars: &[KeyValue]) -> bool {
    headers.iter().any(|kv| {
        kv.enabled && substitute(kv.key.trim(), vars).eq_ignore_ascii_case("content-type")
    })
}

pub async fn send(
    client: &reqwest::Client,
    req: &SendRequestPayload,
) -> Result<HttpResponsePayload, String> {
    let method = Method::from_bytes(req.method.trim().to_uppercase().as_bytes())
        .map_err(|e| format!("非法的请求方法: {e}"))?;

    let url = substitute(req.url.trim(), &req.vars);
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL 必须以 http:// 或 https:// 开头".to_string());
    }

    let mut builder = client.request(method, &url);

    let pairs: Vec<(String, String)> = req
        .query
        .iter()
        .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
        .map(|kv| {
            (
                substitute(kv.key.trim(), &req.vars),
                substitute(&kv.value, &req.vars),
            )
        })
        .collect();
    if !pairs.is_empty() {
        builder = builder.query(&pairs);
    }

    for kv in &req.headers {
        if !kv.enabled || kv.key.trim().is_empty() {
            continue;
        }
        let key = substitute(kv.key.trim(), &req.vars);
        let value = substitute(&kv.value, &req.vars);
        builder = builder.header(key.as_str(), value.as_str());
    }

    let body = substitute(&req.body, &req.vars);
    let body_type = req.body_type.as_str();
    builder = match body_type {
        "json" => {
            if !has_content_type(&req.headers, &req.vars) {
                builder.header(CONTENT_TYPE, "application/json; charset=utf-8")
            } else {
                builder
            }
        }
        "text" => {
            if !has_content_type(&req.headers, &req.vars) {
                builder.header(CONTENT_TYPE, "text/plain; charset=utf-8")
            } else {
                builder
            }
        }
        _ => builder,
    };
    if body_type == "json" || body_type == "text" {
        builder = builder.body(body);
    }

    let started = Instant::now();
    let resp = builder.send().await.map_err(|e| format!("请求失败: {e}"))?;
    let duration_ms = started.elapsed().as_millis() as u64;

    let status = resp.status();
    let headers: Vec<KeyValue> = resp
        .headers()
        .iter()
        .map(|(k, v)| KeyValue {
            key: k.to_string(),
            value: v.to_str().unwrap_or("<binary>").to_string(),
            enabled: true,
        })
        .collect();

    // 流式读取，超过上限的部分只计数不落内存 —— 这是压低 WebView 内存的关键。
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut total: u64 = 0;
    let mut truncated = false;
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

    Ok(HttpResponsePayload {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        headers,
        body: String::from_utf8_lossy(&buf).to_string(),
        duration_ms,
        size_bytes: total,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn substitute_only_replaces_enabled_vars() {
        let vars = vec![
            KeyValue { key: "host".into(), value: "example.com".into(), enabled: true },
            KeyValue { key: "off".into(), value: "nope".into(), enabled: false },
        ];
        assert_eq!(
            substitute("https://{{host}}/{{off}}", &vars),
            "https://example.com/{{off}}"
        );
        assert_eq!(substitute("no tokens", &vars), "no tokens");
    }

    #[tokio::test]
    async fn send_hits_local_server_and_applies_vars() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let echo = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let raw = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = "hello from mock";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();
            raw
        });

        let client = reqwest::Client::builder().build().unwrap();
        let req = SendRequestPayload {
            method: "GET".into(),
            url: format!("http://{}/ping", addr),
            headers: vec![KeyValue { key: "X-Token".into(), value: "{{tok}}".into(), enabled: true }],
            query: vec![KeyValue { key: "id".into(), value: "{{uid}}".into(), enabled: true }],
            body: String::new(),
            body_type: "none".into(),
            vars: vec![
                KeyValue { key: "uid".into(), value: "42".into(), enabled: true },
                KeyValue { key: "tok".into(), value: "abc".into(), enabled: true },
            ],
        };

        let resp = send(&client, &req).await.unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, "hello from mock");
        assert_eq!(resp.size_bytes, 15);
        assert!(!resp.truncated);

        let raw = echo.join().unwrap();
        let request_line = raw.lines().next().unwrap_or("");
        assert!(
            request_line.starts_with("GET /ping?id=42 "),
            "请求行应为带查询串的 GET，实际: {request_line}"
        );
        assert!(
            raw.to_lowercase().contains("x-token: abc"),
            "请求头未完成变量替换: {raw}"
        );
    }
}
