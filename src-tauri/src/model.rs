//! 青丘湖 ApiStudio 的全部领域模型。
//! 这些结构同时用于 SQLite 持久化、Tauri IPC 与 MCP 工具输出，字段统一采用 snake_case。

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn default_true() -> bool {
    true
}

/// 参数数据类型的默认值：接口参数行未显式指定类型时一律按 string 处理。
pub fn default_kv_type() -> String {
    "string".to_string()
}

fn is_default_kv_type(t: &str) -> bool {
    t.is_empty() || t == "string"
}

/// 键值行，用于 query / headers / cookies / form-data / urlencoded / 变量表。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyValue {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// 数据类型标注（string / number / integer / boolean / object / array / null / any），仅用于接口文档说明，
    /// 不改变实际发送的值；默认 string 且不写出到 JSON，保持旧数据与 MCP 输出结构不变。
    #[serde(rename = "type", default = "default_kv_type", skip_serializing_if = "is_default_kv_type")]
    pub value_type: String,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self {
            key: String::new(),
            value: String::new(),
            enabled: true,
            description: String::new(),
            value_type: default_kv_type(),
        }
    }
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
            description: String::new(),
            value_type: default_kv_type(),
        }
    }
}

/// 项目 / 目录级统一参数：其下接口未显式配置同名 Key 时继承使用，优先级 接口 > 各级目录（就近优先）> 项目。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SharedParams {
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub cookies: Vec<KeyValue>,
    /// 认证配置；auth_type 为 none 时视为未配置，继续向上层查找
    #[serde(default)]
    pub auth: AuthConfig,
}

impl SharedParams {
    pub fn is_empty(&self) -> bool {
        self.headers.is_empty() && self.query.is_empty() && self.cookies.is_empty() && !self.auth.is_configured()
    }
}

// ---------------------------------------------------------------------------
// 项目 / 目录 / 接口
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Project {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 项目级统一参数（Header / Query / Cookie），供项目下接口继承
    #[serde(default)]
    pub shared: SharedParams,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Folder {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    /// 0 表示项目根目录。
    #[serde(default)]
    pub parent_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sort_order: i64,
    /// 目录级统一参数（Header / Query / Cookie），供目录及子目录下接口继承
    #[serde(default)]
    pub shared: SharedParams,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// 认证配置：none / bearer / basic / apikey / oauth2。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuthConfig {
    #[serde(default = "default_auth_type")]
    pub auth_type: String,
    #[serde(default)]
    pub bearer_token: String,
    #[serde(default)]
    pub basic_username: String,
    #[serde(default)]
    pub basic_password: String,
    #[serde(default)]
    pub api_key_name: String,
    #[serde(default)]
    pub api_key_value: String,
    /// header | query
    #[serde(default = "default_api_key_in")]
    pub api_key_in: String,
    /// OAuth2 简化模式：直接填写 Access Token。
    #[serde(default)]
    pub oauth2_token: String,
    #[serde(default = "default_bearer_prefix")]
    pub oauth2_header_prefix: String,
    /// header | query
    #[serde(default = "default_header_where")]
    pub oauth2_add_to: String,
    #[serde(default)]
    pub oauth2_query_name: String,
}

fn default_auth_type() -> String {
    "none".into()
}
fn default_api_key_in() -> String {
    "header".into()
}
fn default_bearer_prefix() -> String {
    "Bearer".into()
}
fn default_header_where() -> String {
    "header".into()
}

impl AuthConfig {
    /// 是否真正配置了认证：auth_type 为空或 none 视为未配置（统一参数继承时跳过）。
    pub fn is_configured(&self) -> bool {
        let kind = self.auth_type.trim().to_ascii_lowercase();
        !kind.is_empty() && kind != "none"
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            auth_type: default_auth_type(),
            bearer_token: String::new(),
            basic_username: String::new(),
            basic_password: String::new(),
            api_key_name: String::new(),
            api_key_value: String::new(),
            api_key_in: default_api_key_in(),
            oauth2_token: String::new(),
            oauth2_header_prefix: default_bearer_prefix(),
            oauth2_add_to: default_header_where(),
            oauth2_query_name: String::new(),
        }
    }
}

/// 断言规则。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assertion {
    #[serde(default)]
    pub name: String,
    /// status_code | response_time | body | jsonpath | header
    #[serde(default = "default_assert_source")]
    pub source: String,
    /// jsonpath 表达式（如 $.data.id）、header 名称，其余类型留空。
    #[serde(default)]
    pub target: String,
    /// eq | neq | contains | not_contains | regex | gt | lt | gte | lte | exists | not_exists | is_json
    #[serde(default = "default_operator")]
    pub operator: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_assert_source() -> String {
    "status_code".into()
}
fn default_operator() -> String {
    "eq".into()
}

impl Default for Assertion {
    fn default() -> Self {
        Self {
            name: String::new(),
            source: default_assert_source(),
            target: String::new(),
            operator: default_operator(),
            value: String::new(),
            enabled: true,
        }
    }
}

fn default_method() -> String {
    "GET".into()
}
fn default_body_type() -> String {
    "none".into()
}
fn default_http_version() -> String {
    "http1.1".into()
}

/// 一次请求的完整定义（接口文档与临时请求共用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestSpec {
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    /// HTTP 协议版本：http1.1（默认）| http2
    #[serde(default = "default_http_version")]
    pub http_version: String,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub cookies: Vec<KeyValue>,
    #[serde(default)]
    pub auth: AuthConfig,
    /// none | json | xml | html | text | form_data | urlencoded | binary | graphql
    #[serde(default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub form_data: Vec<KeyValue>,
    #[serde(default)]
    pub urlencoded: Vec<KeyValue>,
    #[serde(default)]
    pub pre_script: String,
    #[serde(default)]
    pub post_script: String,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
}

impl Default for RequestSpec {
    fn default() -> Self {
        Self {
            method: default_method(),
            url: String::new(),
            http_version: default_http_version(),
            query: Vec::new(),
            headers: Vec::new(),
            cookies: Vec::new(),
            auth: AuthConfig::default(),
            body_type: default_body_type(),
            body: String::new(),
            form_data: Vec::new(),
            urlencoded: Vec::new(),
            pre_script: String::new(),
            post_script: String::new(),
            assertions: Vec::new(),
        }
    }
}

/// 保存在 SQLite 里的一个接口文档。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ApiDoc {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub folder_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 接口状态：developing（开发中）/ done（已完成）/ deprecated（已废弃），空值按 developing 处理
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(flatten)]
    pub spec: RequestSpec,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

// ---------------------------------------------------------------------------
// 环境变量
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Environment {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub vars: Vec<KeyValue>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

// ---------------------------------------------------------------------------
// 历史记录
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HistoryItem {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub api_id: Option<i64>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub status: i64,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default)]
    pub created_at: String,
}

// ---------------------------------------------------------------------------
// 自动化测试
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestCase {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub api_id: i64,
    /// 0 表示跟随当前激活环境。
    #[serde(default)]
    pub env_id: i64,
    /// 为空时沿用接口自带的断言。
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestSuite {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub case_ids: Vec<i64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    #[serde(default)]
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TestCaseResult {
    pub case_id: i64,
    pub name: String,
    pub api_id: i64,
    pub api_name: String,
    pub method: String,
    pub url: String,
    pub passed: bool,
    pub status: i64,
    pub duration_ms: i64,
    pub size_bytes: i64,
    #[serde(default)]
    pub results: Vec<TestResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub body_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SuiteReport {
    pub suite_id: i64,
    pub suite_name: String,
    pub project_id: i64,
    pub env_name: String,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub duration_ms: i64,
    pub started_at: String,
    #[serde(default)]
    pub cases: Vec<TestCaseResult>,
}

// ---------------------------------------------------------------------------
// 流程测试
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtractRule {
    #[serde(default)]
    pub var_name: String,
    /// jsonpath | header | body | status
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FlowStep {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub api_id: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub extract: Vec<ExtractRule>,
    /// 为空时沿用接口自带的断言。
    #[serde(default)]
    pub assertions: Vec<Assertion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Flow {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub steps: Vec<FlowStep>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FlowStepResult {
    pub step_id: String,
    pub name: String,
    pub api_id: i64,
    pub api_name: String,
    pub method: String,
    pub url: String,
    pub passed: bool,
    pub status: i64,
    pub duration_ms: i64,
    #[serde(default)]
    pub results: Vec<TestResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub extracted: Vec<KeyValue>,
    #[serde(default)]
    pub body_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FlowReport {
    pub flow_id: i64,
    pub flow_name: String,
    pub project_id: i64,
    pub env_name: String,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub duration_ms: i64,
    pub started_at: String,
    #[serde(default)]
    pub steps: Vec<FlowStepResult>,
}

// ---------------------------------------------------------------------------
// 协作（本地文件级）：变更记录与合并
// ---------------------------------------------------------------------------

/// 项目内的一次变更记录（谁、什么时候、对什么做了什么）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChangeLogEntry {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub actor: String,
    /// create | update | delete | merge
    #[serde(default)]
    pub action: String,
    /// api | folder | environment | mock_rule | test_case | test_suite | flow | project
    #[serde(default)]
    pub target_type: String,
    #[serde(default)]
    pub target_name: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub created_at: String,
}

/// 合并预览 / 结果中的单项。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MergeItem {
    pub kind: String,
    pub name: String,
    pub detail: String,
    /// 预览：new | conflict | same；结果：added | updated | skipped | renamed
    pub status: String,
}

/// 合并预览：不修改数据库，仅列出每项将如何处理。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MergePlan {
    pub format: String,
    pub project_name: String,
    pub exported_at: String,
    pub exported_by: String,
    pub checksum_ok: bool,
    pub items: Vec<MergeItem>,
    pub new_count: usize,
    pub conflict_count: usize,
    pub same_count: usize,
}

/// 合并执行结果。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MergeResult {
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    pub renamed: usize,
    pub items: Vec<MergeItem>,
}

// ---------------------------------------------------------------------------
// 回收站
// ---------------------------------------------------------------------------

/// 回收站中的已删除接口（默认保留 90 天，超期自动清理）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TrashItem {
    pub id: i64,
    pub project_id: i64,
    pub folder_id: i64,
    /// 原目录名；目录已删除时为空串。
    pub folder_name: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub deleted_at: String,
    /// 距离自动清理的剩余天数（向上取整，已到期为 0）。
    pub remaining_days: i64,
}

// ---------------------------------------------------------------------------
// Mock
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MockRule {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_method")]
    pub method: String,
    /// 以 / 开头的路径，末尾带 * 表示前缀匹配。
    #[serde(default)]
    pub path: String,
    #[serde(default = "default_mock_status")]
    pub status_code: u16,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_mock_status() -> u16 {
    200
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MockHit {
    pub time: String,
    pub method: String,
    pub path: String,
    pub matched: bool,
    pub rule_name: String,
    pub status: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MockStatus {
    pub running: bool,
    pub port: u16,
    pub url: String,
    pub rule_count: usize,
    #[serde(default)]
    pub logs: Vec<MockHit>,
}

// ---------------------------------------------------------------------------
// 请求执行结果
// ---------------------------------------------------------------------------

/// 回传给前端的响应。body 已在 Rust 侧按上限截断，避免大响应灌进 WebView 堆。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HttpResponsePayload {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<KeyValue>,
    pub body: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub truncated: bool,
    /// 响应体内容的初步判断：json | html | xml | text
    #[serde(default)]
    pub content_kind: String,
    /// 实际协商使用的 HTTP 协议版本，如 HTTP/1.1、HTTP/2
    #[serde(default)]
    pub http_version: String,
}

/// 响应文件下载结果：响应体已按原始字节流写入磁盘。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DownloadSaved {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub status: u16,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub http_version: String,
}

/// 实际发出的请求摘要（用于「实际请求」面板与排查）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExecutedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<KeyValue>,
    pub body_preview: String,
}

/// 一次完整执行（预脚本 → 请求 → 后脚本 → 断言）的结果。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExecuteOutcome {
    pub request: ExecutedRequest,
    pub response: HttpResponsePayload,
    #[serde(default)]
    pub tests: Vec<TestResult>,
    #[serde(default)]
    pub logs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_error: Option<String>,
    /// 脚本通过 pm.environment.set 写入的变量（调用方负责持久化）。
    #[serde(default)]
    pub env_updates: Vec<KeyValue>,
    /// 脚本通过 pm.environment.unset 删除的变量名。
    #[serde(default)]
    pub env_removals: Vec<String>,
    /// 脚本通过 pm.variables.set 写入的变量。
    #[serde(default)]
    pub variable_updates: Vec<KeyValue>,
    /// 脚本通过 pm.globals.set 写入的变量。
    #[serde(default)]
    pub global_updates: Vec<KeyValue>,
    /// 脚本通过 pm.globals.unset 删除的全局变量名。
    #[serde(default)]
    pub global_removals: Vec<String>,
}

/// 前端发起一次请求时提交的载荷。
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SendRequestPayload {
    #[serde(default)]
    pub api_id: Option<i64>,
    #[serde(default)]
    pub project_id: i64,
    #[serde(default)]
    pub spec: RequestSpec,
    /// 0 表示使用当前激活环境。
    #[serde(default)]
    pub env_id: i64,
    #[serde(default = "default_true")]
    pub save_history: bool,
}

/// Agent 对话消息（供前端回传历史对话）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentToolTrace {
    pub name: String,
    pub arguments: Value,
    pub result: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentReply {
    pub content: String,
    #[serde(default)]
    pub steps: Vec<AgentToolTrace>,
    #[serde(default)]
    pub model: String,
}

/// 导入结果统计。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportSummary {
    pub format: String,
    pub project_id: i64,
    pub api_count: usize,
    pub folder_count: usize,
    pub env_count: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// AI Agent 使用的 OpenAI 兼容模型配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_steps: i64,
    /// 思考强度：low | medium | high | max（默认 medium）
    pub reasoning_effort: String,
    /// 上下文窗口（token）：300000 | 600000 | 900000（默认 600000）
    pub context_tokens: i64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".into(),
            api_key: String::new(),
            model: "gpt-4o-mini".into(),
            max_steps: 8,
            reasoning_effort: "medium".into(),
            context_tokens: 600_000,
        }
    }
}

/// 全局设置，序列化后保存在 meta 表的 settings 键中。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub verify_tls: bool,
    pub follow_redirects: bool,
    pub timeout_ms: u64,
    pub history_limit: i64,
    pub active_env_id: i64,
    pub last_project_id: i64,
    pub global_vars: Vec<KeyValue>,
    pub agent: AgentConfig,
    pub mock_port: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            verify_tls: true,
            follow_redirects: true,
            timeout_ms: 60_000,
            history_limit: 500,
            active_env_id: 0,
            last_project_id: 0,
            global_vars: Vec::new(),
            agent: AgentConfig::default(),
            mock_port: 3658,
        }
    }
}

/// 创建项目时的默认环境名。
pub const DEFAULT_ENV_NAME: &str = "默认环境";
/// 创建数据库时的默认项目名。
pub const DEFAULT_PROJECT_NAME: &str = "默认项目";
/// 响应体入内存上限（2MB），超出部分只计数。
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_value_type_defaults_to_string_and_default_is_not_serialized() {
        let kv = KeyValue::new("page", "1");
        assert_eq!(kv.value_type, "string");
        let v = serde_json::to_value(&kv).unwrap();
        assert!(v.get("type").is_none(), "默认 string 不应写出 type 字段: {v}");
        // 旧数据不含 type 字段时反序列化回落为 string
        let back: KeyValue = serde_json::from_value(v).unwrap();
        assert_eq!(back.value_type, "string");
        // 显式标注的类型正常往返
        let typed: KeyValue = serde_json::from_value(serde_json::json!({"key": "page", "value": "1", "type": "integer"})).unwrap();
        assert_eq!(typed.value_type, "integer");
        assert_eq!(serde_json::to_value(&typed).unwrap()["type"], "integer");
    }
}
