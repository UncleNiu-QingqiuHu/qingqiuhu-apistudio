use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyValue {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self { key: String::new(), value: String::new(), enabled: true }
    }
}

fn default_true() -> bool {
    true
}

/// 保存在本地 SQLite 里的一个接口定义。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ApiDoc {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub body_type: String,
    #[serde(default)]
    pub updated_at: String,
}

/// 前端发起一次请求时提交的载荷，附带当前环境变量表。
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SendRequestPayload {
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub body_type: String,
    #[serde(default)]
    pub vars: Vec<KeyValue>,
}

/// 回传给前端的响应。body 已在 Rust 侧按上限截断，避免大响应灌进 WebView 堆。
#[derive(Debug, Clone, Serialize)]
pub struct HttpResponsePayload {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<KeyValue>,
    pub body: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub truncated: bool,
}
