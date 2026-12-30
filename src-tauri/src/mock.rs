//! 本地 Mock 服务：基于 axum 在 127.0.0.1 上按规则返回模拟响应。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use rusqlite::Connection;
use tokio::sync::oneshot;

use crate::db;
use crate::model::{MockHit, MockRule, MockStatus};

const MAX_LOGS: usize = 200;

#[derive(Clone)]
struct MockCtx {
    db: Arc<Mutex<Connection>>,
    logs: Arc<Mutex<VecDeque<MockHit>>>,
}

struct MockInner {
    running: bool,
    port: u16,
    shutdown: Option<oneshot::Sender<()>>,
}

pub struct MockManager {
    db: Arc<Mutex<Connection>>,
    logs: Arc<Mutex<VecDeque<MockHit>>>,
    inner: Mutex<MockInner>,
}

fn rule_matches(rule: &MockRule, method: &str, path: &str) -> bool {
    let m_ok = rule.method.eq_ignore_ascii_case("ANY") || rule.method.eq_ignore_ascii_case(method);
    if !m_ok {
        return false;
    }
    let rule_path = rule.path.trim();
    if let Some(prefix) = rule_path.strip_suffix('*') {
        path.starts_with(prefix)
    } else {
        path == rule_path
    }
}

fn default_content_type(body: &str) -> &'static str {
    let t = body.trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        "application/json; charset=utf-8"
    } else if t.starts_with('<') {
        "application/xml; charset=utf-8"
    } else {
        "text/plain; charset=utf-8"
    }
}

async fn handle_mock(State(ctx): State<MockCtx>, req: Request) -> Response {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let logged_path = match req.uri().query() {
        Some(q) => format!("{path}?{q}"),
        None => path.clone(),
    };
    let rules = ctx
        .db
        .lock()
        .ok()
        .and_then(|c| db::list_mock_rules(&c, 0).ok())
        .unwrap_or_default();
    let matched = rules.into_iter().filter(|r| r.enabled).find(|r| rule_matches(r, &method, &path));

    let (status, headers, body, rule_name) = match matched {
        Some(rule) => {
            if rule.delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(rule.delay_ms.min(60_000))).await;
            }
            let mut hm = HeaderMap::new();
            for kv in rule.headers.iter().filter(|h| h.enabled && !h.key.trim().is_empty()) {
                if let (Ok(name), Ok(value)) = (
                    HeaderName::from_bytes(kv.key.trim().as_bytes()),
                    HeaderValue::from_str(kv.value.as_str()),
                ) {
                    hm.append(name, value);
                }
            }
            if !hm.contains_key(header::CONTENT_TYPE) {
                if let Ok(v) = HeaderValue::from_str(default_content_type(&rule.body)) {
                    hm.insert(header::CONTENT_TYPE, v);
                }
            }
            (
                StatusCode::from_u16(rule.status_code).unwrap_or(StatusCode::OK),
                hm,
                rule.body.clone(),
                rule.name.clone(),
            )
        }
        None => {
            let body = serde_json::json!({
                "error": "no mock rule matched",
                "method": method,
                "path": path,
                "hint": "请在「Mock 服务」中添加对应的规则（支持 /api/* 前缀匹配）"
            })
            .to_string();
            let mut hm = HeaderMap::new();
            if let Ok(v) = HeaderValue::from_str(default_content_type(&body)) {
                hm.insert(header::CONTENT_TYPE, v);
            }
            (StatusCode::NOT_FOUND, hm, body, String::new())
        }
    };

    if let Ok(mut logs) = ctx.logs.lock() {
        logs.push_front(MockHit {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            method: method.clone(),
            path: logged_path,
            matched: !rule_name.is_empty(),
            rule_name,
            status: status.as_u16(),
        });
        logs.truncate(MAX_LOGS);
    }

    (status, headers, body).into_response()
}

impl MockManager {
    pub fn new(db: Arc<Mutex<Connection>>) -> Self {
        Self {
            db,
            logs: Arc::new(Mutex::new(VecDeque::new())),
            inner: Mutex::new(MockInner { running: false, port: 0, shutdown: None }),
        }
    }

    /// 启动（或重启）Mock 服务，监听 127.0.0.1:port。
    pub fn start(&self, port: u16) -> Result<MockStatus, String> {
        if port < 1024 {
            return Err("Mock 端口建议使用 1024 以上，避免与系统保留端口冲突".into());
        }
        let mut inner = self.inner.lock().map_err(|e| e.to_string())?;
        if inner.running && inner.port == port {
            drop(inner);
            return Ok(self.status());
        }
        if let Some(tx) = inner.shutdown.take() {
            let _ = tx.send(());
        }
        inner.running = false;

        let std_listener = std::net::TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("Mock 服务监听 127.0.0.1:{port} 失败: {e}"))?;
        std_listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let listener = tokio::net::TcpListener::from_std(std_listener).map_err(|e| format!("Mock 监听器初始化失败: {e}"))?;

        let ctx = MockCtx { db: self.db.clone(), logs: self.logs.clone() };
        let app = Router::new().fallback(any(handle_mock)).with_state(ctx);
        let (tx, rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });
        inner.running = true;
        inner.port = port;
        inner.shutdown = Some(tx);
        drop(inner);
        Ok(self.status())
    }

    pub fn stop(&self) -> Result<MockStatus, String> {
        let mut inner = self.inner.lock().map_err(|e| e.to_string())?;
        if let Some(tx) = inner.shutdown.take() {
            let _ = tx.send(());
        }
        inner.running = false;
        drop(inner);
        Ok(self.status())
    }

    pub fn status(&self) -> MockStatus {
        let (running, port) = self
            .inner
            .lock()
            .map(|i| (i.running, i.port))
            .unwrap_or((false, 0));
        let rule_count = self
            .db
            .lock()
            .ok()
            .and_then(|c| db::list_mock_rules(&c, 0).ok())
            .map(|r| r.len())
            .unwrap_or(0);
        let logs: Vec<MockHit> = self.logs.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default();
        MockStatus {
            running,
            port,
            url: if running { format!("http://127.0.0.1:{port}") } else { String::new() },
            rule_count,
            logs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_path_matching_supports_prefix_wildcard() {
        let rule = MockRule { method: "GET".into(), path: "/api/users/*".into(), ..Default::default() };
        assert!(rule_matches(&rule, "GET", "/api/users/1"));
        assert!(rule_matches(&rule, "get", "/api/users/1"));
        assert!(!rule_matches(&rule, "POST", "/api/users/1"));
        assert!(!rule_matches(&rule, "GET", "/api/orders/1"));
        let exact = MockRule { method: "ANY".into(), path: "/health".into(), ..Default::default() };
        assert!(rule_matches(&exact, "POST", "/health"));
        assert!(!rule_matches(&exact, "POST", "/health/extra"));
    }
}
