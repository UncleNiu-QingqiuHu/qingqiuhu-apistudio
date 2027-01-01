//! 本地 Mock 服务：基于 axum 在 127.0.0.1 上按规则返回模拟响应。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};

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

/// 规则缓存：请求路径只读 Arc 快照（clone 即走），完全不触碰 SQLite；
/// 刷新时机为启动时、GUI 增删规则后与 status() 轮询兜底（协作导入等旁路写入最迟随下一次轮询生效）。
type RulesSlot = Arc<RwLock<Arc<Vec<MockRule>>>>;

fn load_rules_from_db(db: &Arc<Mutex<Connection>>) -> Arc<Vec<MockRule>> {
    Arc::new(
        db.lock()
            .ok()
            .and_then(|c| db::list_mock_rules(&c, 0).ok())
            .unwrap_or_default(),
    )
}

#[derive(Clone)]
struct MockCtx {
    rules: RulesSlot,
    logs: Arc<Mutex<VecDeque<MockHit>>>,
}

struct MockInner {
    running: bool,
    port: u16,
    shutdown: Option<oneshot::Sender<()>>,
}

pub struct MockManager {
    db: Arc<Mutex<Connection>>,
    rules: RulesSlot,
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

/// 回环来源判断：仅 localhost / 127.0.0.1 / [::1] 且 scheme 为 http/https 的 Origin 视为本机前端。
/// 外部网页（如 https://evil.com）不算回环来源，即使解析后 IP 指向本机也不放行。
fn is_loopback_origin(origin: &str) -> bool {
    let Ok(u) = url::Url::parse(origin) else { return false };
    if u.scheme() != "http" && u.scheme() != "https" {
        return false;
    }
    match u.host_str() {
        Some("localhost") => true,
        // url crate 对 IPv6 的 host_str 带方括号（如 "[::1]"），剥壳后再解析
        Some(h) => {
            let bare = h.trim_start_matches('[').trim_end_matches(']');
            bare.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
        }
        None => false,
    }
}

/// 统一写入 CORS 头：仅对回环来源（本机前端页面）回显 Origin 并允许携带凭据，便于本地开发联调；
/// 外部网页的 Origin 一律不给 ACAO，浏览器将阻断其跨源读取响应（简单请求仍会到达服务端，
/// 与首次审查基线一致——污染日志/触发延迟的风险保留，但响应内容不可读）；无 Origin（curl/本机同源）给 `*`。
fn apply_cors(hm: &mut HeaderMap, origin: Option<&str>) {
    match origin {
        Some(o) if is_loopback_origin(o) => {
            if let Ok(v) = HeaderValue::from_str(o) {
                hm.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
            }
            hm.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
            hm.insert(header::VARY, HeaderValue::from_static("Origin"));
        }
        Some(_) => {
            // 非回环来源：刻意不加 ACAO，跨源读取被浏览器拦截
        }
        None => {
            hm.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        }
    }
}

async fn handle_mock(State(ctx): State<MockCtx>, req: Request) -> Response {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let origin = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_string);
    // 浏览器跨源预检：在规则匹配前短路返回 204，避免把 OPTIONS 当普通请求去匹配规则
    if method == "OPTIONS" && req.headers().contains_key("access-control-request-method") {
        let mut hm = HeaderMap::new();
        apply_cors(&mut hm, origin.as_deref());
        hm.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS"),
        );
        let allow_headers = req
            .headers()
            .get("access-control-request-headers")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| "*".to_string());
        if let Ok(v) = HeaderValue::from_str(&allow_headers) {
            hm.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, v);
        }
        hm.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
        return (StatusCode::NO_CONTENT, hm).into_response();
    }
    let logged_path = match req.uri().query() {
        Some(q) => format!("{path}?{q}"),
        None => path.clone(),
    };
    let rules = ctx.rules.read().map(|r| r.clone()).unwrap_or_default();
    let matched = rules.iter().filter(|r| r.enabled).find(|r| rule_matches(r, &method, &path));

    let (status, mut headers, body, rule_name) = match matched {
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

    apply_cors(&mut headers, origin.as_deref());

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
        let rules: RulesSlot = Arc::new(RwLock::new(load_rules_from_db(&db)));
        Self {
            db,
            rules,
            logs: Arc::new(Mutex::new(VecDeque::new())),
            inner: Mutex::new(MockInner { running: false, port: 0, shutdown: None }),
        }
    }

    /// 刷新规则缓存：GUI 增删规则后与 status() 轮询兜底时调用，锁竞争窗口极短。
    pub fn reload_rules(&self) {
        let fresh = load_rules_from_db(&self.db);
        if let Ok(mut slot) = self.rules.write() {
            *slot = fresh;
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

        let ctx = MockCtx { rules: self.rules.clone(), logs: self.logs.clone() };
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
        // 轮询兜底刷新：前端每 2.5s 拉一次 status，协作导入等旁路写入的规则最迟随下一次轮询进入缓存
        self.reload_rules();
        let (running, port) = self
            .inner
            .lock()
            .map(|i| (i.running, i.port))
            .unwrap_or((false, 0));
        let rule_count = self.rules.read().map(|r| r.len()).unwrap_or(0);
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

    /// 取一个本机空闲端口（绑定 0 后释放，紧接着交给 Mock 服务使用）
    fn free_port() -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        port
    }

    #[tokio::test]
    #[allow(deprecated)] // 与 http.rs 一致：工具链下仅 ring 提供者可用
    async fn mock_responses_carry_cors_headers_and_answer_preflight() {
        // reqwest 使用 rustls-no-provider，测试里直接构造客户端前先装一次加密提供者
        let _ = rustls::crypto::ring::default_provider().install_default();
        let conn = db::init_memory().unwrap();
        let rule = MockRule {
            name: "users".into(),
            method: "GET".into(),
            path: "/api/users".into(),
            status_code: 200,
            body: r#"{"ok":true}"#.into(),
            enabled: true,
            ..Default::default()
        };
        db::save_mock_rule(&conn, &rule).unwrap();
        let manager = MockManager::new(Arc::new(Mutex::new(conn)));
        let port = free_port();
        manager.start(port).unwrap();
        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::new();

        // 普通请求（无 Origin）：给出通配 ACAO
        let resp = client.get(format!("{base}/api/users")).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(resp.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()), Some("*"));

        // 带 Origin 的普通请求：回显来源并允许凭据
        let resp = client
            .get(format!("{base}/api/users"))
            .header("Origin", "http://localhost:5173")
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
            Some("http://localhost:5173")
        );
        assert_eq!(resp.headers().get("access-control-allow-credentials").and_then(|v| v.to_str().ok()), Some("true"));

        // 404 未命中响应同样带 CORS 头，避免浏览器把 404 变成不可读的跨源错误
        let resp = client.get(format!("{base}/api/missing")).header("Origin", "http://localhost:5173").send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 404);
        assert_eq!(
            resp.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
            Some("http://localhost:5173")
        );

        // 外部网页来源：不给 ACAO，浏览器侧跨源读取被拦截（S3 收紧）
        let resp = client.get(format!("{base}/api/users")).header("Origin", "https://evil.com").send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(resp.headers().get("access-control-allow-origin"), None);
        assert_eq!(resp.headers().get("access-control-allow-credentials"), None);

        // 预检请求：短路返回 204，回显允许方法与请求头，且不计入命中日志
        let resp = client
            .request(reqwest::Method::OPTIONS, format!("{base}/api/users"))
            .header("Origin", "http://localhost:5173")
            .header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "content-type, authorization")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 204);
        assert!(resp.headers().get("access-control-allow-methods").and_then(|v| v.to_str().ok()).unwrap_or("").contains("POST"));
        assert_eq!(
            resp.headers().get("access-control-allow-headers").and_then(|v| v.to_str().ok()),
            Some("content-type, authorization")
        );
        assert_eq!(manager.status().logs.len(), 4, "OPTIONS 预检不应写入命中日志（4 = 3 个命中请求 + 1 个 evil.com 请求，后者虽不可读但仍到达服务端）");

        manager.stop().unwrap();
    }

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

    #[test]
    fn loopback_origin_detection() {
        assert!(is_loopback_origin("http://localhost:5173"));
        assert!(is_loopback_origin("http://127.0.0.1:8080"));
        assert!(is_loopback_origin("https://localhost"));
        assert!(is_loopback_origin("http://[::1]:3000"));
        assert!(is_loopback_origin("http://127.1")); // 解析为 127.0.0.1，属回环
        // 外部来源一律不放行
        assert!(!is_loopback_origin("https://evil.com"));
        assert!(!is_loopback_origin("http://10.0.0.5:5173"));
        // 内网域名即使解析到本机也不放行（不做 DNS 解析，按字面 host 判断）
        assert!(!is_loopback_origin("https://localhost.evil.com"));
        assert!(!is_loopback_origin("ftp://localhost"));
        assert!(!is_loopback_origin("not-a-url"));
    }
}
