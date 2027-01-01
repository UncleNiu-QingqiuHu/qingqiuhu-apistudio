//! Git 工作区的文件格式与路径规则：uid、命名清洗、文件 DTO、原子写入、凭据剥离与本地覆盖。
//!
//! 工作区目录是唯一事实源，SQLite 里保存的是索引；文件格式（第 3 节）不写数值 id 与时间戳，
//! 凭据字段写入文件时恒为空，真实值保存在应用数据目录的本地覆盖文件里。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{ApiDoc, AuthConfig, Environment, Flow, Folder, KeyValue, MockRule, Project, RequestSpec, SharedParams, TestCase, TestSuite};

pub const FORMAT_VERSION: u32 = 1;
pub const WORKSPACE_FILE: &str = "apistudio.workspace.json";
pub const MANAGED_DIRS: [&str; 6] = [
    WORKSPACE_FILE,
    "projects",
    "environments",
    ".gitattributes",
    ".gitignore",
    "README.md",
];

// ---------------------------------------------------------------------------
// uid
// ---------------------------------------------------------------------------

/// 生成时间有序的 uid（UUIDv7 布局：48 位毫秒时间戳 + 版本 7 + 随机位）。
pub fn new_uid() -> String {
    let raw = uuid::Uuid::new_v4();
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut b = *raw.as_bytes();
    b[0] = (millis >> 40) as u8;
    b[1] = (millis >> 32) as u8;
    b[2] = (millis >> 24) as u8;
    b[3] = (millis >> 16) as u8;
    b[4] = (millis >> 8) as u8;
    b[5] = millis as u8;
    b[6] = (b[6] & 0x0f) | 0x70;
    b[8] = (b[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(b).to_string()
}

// ---------------------------------------------------------------------------
// 文件 DTO（不含数值 id 与时间戳）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceMeta {
    pub format_version: u32,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileProject {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub shared: SharedParams,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileFolder {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub shared: SharedParams,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileApi {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(flatten)]
    pub spec: RequestSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileEnv {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub vars: Vec<KeyValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileMock {
    pub uid: String,
    pub name: String,
    pub method: String,
    pub path: String,
    pub status_code: u16,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default = "crate::workspace::default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileCase {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub api_uid: String,
    #[serde(default)]
    pub env_uid: String,
    #[serde(default)]
    pub assertions: Vec<crate::model::Assertion>,
    #[serde(default = "crate::workspace::default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileSuite {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub case_uids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileFlowStep {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub api_uid: String,
    #[serde(default = "crate::workspace::default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub extract: Vec<crate::model::ExtractRule>,
    #[serde(default)]
    pub assertions: Vec<crate::model::Assertion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileFlow {
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub steps: Vec<FileFlowStep>,
}

pub fn default_true() -> bool {
    true
}

// ---------------------------------------------------------------------------
// 模型 → 文件 DTO（凭据不经由文件流转）
// ---------------------------------------------------------------------------

fn strip_auth(auth: &AuthConfig) -> (AuthConfig, Value) {
    let mut out = auth.clone();
    let mut secrets = serde_json::Map::new();
    for (name, value) in [
        ("bearer_token", &mut out.bearer_token),
        ("basic_username", &mut out.basic_username),
        ("basic_password", &mut out.basic_password),
        ("api_key_value", &mut out.api_key_value),
        ("oauth2_token", &mut out.oauth2_token),
    ] {
        if !value.is_empty() {
            secrets.insert(name.to_string(), Value::String(value.clone()));
            value.clear();
        }
    }
    (out, Value::Object(secrets))
}

fn apply_auth(auth: &mut AuthConfig, secrets: &Value) {
    let Some(map) = secrets.as_object() else { return };
    for (name, value) in map {
        let Some(s) = value.as_str() else { continue };
        match name.as_str() {
            "bearer_token" => auth.bearer_token = s.to_string(),
            "basic_username" => auth.basic_username = s.to_string(),
            "basic_password" => auth.basic_password = s.to_string(),
            "api_key_value" => auth.api_key_value = s.to_string(),
            "oauth2_token" => auth.oauth2_token = s.to_string(),
            _ => {}
        }
    }
}

/// 取消分享包的凭据字段（导出物口径：分享包、OpenAPI、Postman 中凭据恒为空）。
pub fn sanitize_shared(shared: &SharedParams) -> SharedParams {
    let mut out = shared.clone();
    out.headers.retain(|kv| !is_sensitive_key(&kv.key));
    let (auth, _) = strip_auth(&shared.auth);
    out.auth = auth;
    out
}

pub fn is_sensitive_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    ["authorization", "token", "password", "secret", "api_key", "apikey", "cookie", "cookie2"].iter().any(|s| k.contains(s))
}

/// 把接口里 AuthConfig 的凭据剥离，返回（剥离后的 spec，凭据覆盖 JSON）。
pub fn strip_spec_secrets(spec: &RequestSpec) -> (RequestSpec, Value) {
    let mut out = spec.clone();
    let (auth, secrets) = strip_auth(&spec.auth);
    out.auth = auth;
    (out, secrets)
}

/// 分享包与 OpenAPI/Postman 导出统一用这个函数剥掉全部字面量凭据与敏感请求头。
pub fn sanitize_spec_for_export(spec: &RequestSpec) -> RequestSpec {
    let (mut out, _) = strip_spec_secrets(spec);
    out.headers.retain(|kv| !is_sensitive_key(&kv.key));
    out.cookies.retain(|kv| !is_sensitive_key(&kv.key));
    out
}

pub fn api_to_file(api: &ApiDoc, uid: &str, secrets: &mut Value) -> FileApi {
    let (spec, own) = strip_spec_secrets(&api.spec);
    let merged = merge_secret_values(secrets, &own);
    *secrets = merged; // 由调用方决定是否持久化到本地覆盖
    FileApi {
        uid: uid.to_string(),
        name: api.name.clone(),
        description: api.description.clone(),
        status: if api.status.is_empty() { "developing".into() } else { api.status.clone() },
        sort_order: api.sort_order,
        spec,
    }
}

fn merge_secret_values(base: &Value, extra: &Value) -> Value {
    let mut map = base.as_object().cloned().unwrap_or_default();
    if let Some(e) = extra.as_object() {
        for (k, v) in e {
            if !v.as_str().unwrap_or("").is_empty() {
                map.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(map)
}

pub fn file_to_api(file: &FileApi, secrets: &Value) -> RequestSpec {
    let mut spec = file.spec.clone();
    apply_auth(&mut spec.auth, secrets);
    spec
}

pub fn env_to_file(env: &Environment, uid: &str, secrets: &mut Value) -> FileEnv {
    let mut vars = env.vars.clone();
    let mut map = serde_json::Map::new();
    for kv in vars.iter_mut() {
        if kv.secret && !kv.value.is_empty() {
            map.insert(kv.key.clone(), Value::String(kv.value.clone()));
            kv.value.clear();
        }
    }
    if !map.is_empty() {
        *secrets = Value::Object(map);
    }
    FileEnv { uid: uid.to_string(), name: env.name.clone(), vars }
}

pub fn file_to_env(file: &FileEnv, secrets: &Value) -> Vec<KeyValue> {
    let mut vars = file.vars.clone();
    if let Some(map) = secrets.as_object() {
        for kv in vars.iter_mut() {
            if kv.secret {
                if let Some(v) = map.get(&kv.key).and_then(|v| v.as_str()) {
                    kv.value = v.to_string();
                }
            }
        }
    }
    vars
}

pub fn folder_to_file(f: &Folder, uid: &str) -> FileFolder {
    FileFolder { uid: uid.to_string(), name: f.name.clone(), sort_order: f.sort_order, shared: f.shared.clone() }
}

pub fn project_to_file(p: &Project, uid: &str) -> FileProject {
    FileProject { uid: uid.to_string(), name: p.name.clone(), description: p.description.clone(), shared: p.shared.clone() }
}

pub fn mock_to_file(m: &MockRule, uid: &str) -> FileMock {
    FileMock {
        uid: uid.to_string(),
        name: m.name.clone(),
        method: m.method.clone(),
        path: m.path.clone(),
        status_code: m.status_code,
        headers: m.headers.clone(),
        body: m.body.clone(),
        delay_ms: m.delay_ms,
        enabled: m.enabled,
    }
}

pub fn file_to_mock(file: &FileMock, project_id: i64) -> MockRule {
    MockRule {
        id: 0,
        project_id,
        name: file.name.clone(),
        method: file.method.clone(),
        path: file.path.clone(),
        status_code: file.status_code,
        headers: file.headers.clone(),
        body: file.body.clone(),
        delay_ms: file.delay_ms,
        enabled: file.enabled,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

pub fn case_to_file(c: &TestCase, uid: &str, api_uid: &str, env_uid: &str) -> FileCase {
    FileCase {
        uid: uid.to_string(),
        name: c.name.clone(),
        api_uid: api_uid.to_string(),
        env_uid: env_uid.to_string(),
        assertions: c.assertions.clone(),
        enabled: c.enabled,
    }
}

pub fn suite_to_file(s: &TestSuite, uid: &str, case_uids: Vec<String>) -> FileSuite {
    FileSuite { uid: uid.to_string(), name: s.name.clone(), case_uids }
}

pub fn flow_to_file(f: &Flow, uid: &str, step_api_uids: &[String]) -> FileFlow {
    FileFlow {
        uid: uid.to_string(),
        name: f.name.clone(),
        description: f.description.clone(),
        steps: f
            .steps
            .iter()
            .enumerate()
            .map(|(i, st)| FileFlowStep {
                id: st.id.clone(),
                name: st.name.clone(),
                api_uid: step_api_uids.get(i).cloned().unwrap_or_default(),
                enabled: st.enabled,
                extract: st.extract.clone(),
                assertions: st.assertions.clone(),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// 命名清洗与 JSON 读写
// ---------------------------------------------------------------------------

/// 把实体名称清洗成可用的文件/目录名：替换 Windows 非法字符、去掉首尾空白与末尾点、保留名加下划线、空名回落。
pub fn sanitize_file_name(raw: &str) -> String {
    let mut s: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    if s.is_empty() {
        return "untitled".into();
    }
    let upper = s.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.push('_');
    }
    // 单段限制在 96 字符以内，为 ~n 后缀与扩展名留余量
    if s.chars().count() > 96 {
        s = s.chars().take(96).collect();
    }
    s
}

/// 目标路径被占用时（忽略自身），在原名后追加 ~2、~3 直到不冲突（Windows/macOS 大小写折叠一起比较）。
pub fn dedupe_path(target: &Path, occupied: &[PathBuf]) -> PathBuf {
    let taken = |p: &Path| -> bool {
        let a = p.to_string_lossy().to_lowercase();
        occupied.iter().any(|o| o != p && o.to_string_lossy().to_lowercase() == a)
    };
    if !taken(target) {
        return target.to_path_buf();
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target.file_stem().and_then(|s| s.to_str()).unwrap_or("untitled");
    let ext = target.extension().and_then(|s| s.to_str());
    for i in 2..10_000 {
        let name = match ext {
            Some(e) => format!("{stem}~{i}.{e}"),
            None => format!("{stem}~{i}"),
        };
        let cand = parent.join(name);
        if !taken(&cand) {
            return cand;
        }
    }
    target.to_path_buf()
}

/// 稳定排序的 JSON 文本：两空格缩进、UTF-8、LF、结尾换行。
pub fn to_canonical_json<T: Serialize>(value: &T) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// 原子写入：同目录临时文件 → fsync → 改名覆盖。
pub fn atomic_write(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败 {}: {e}", parent.display()))?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = parent.join(format!(".{name}.tmp-{}-{}", std::process::id(), new_uid().split('-').next().unwrap_or("0")));
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("写入临时文件失败 {}: {e}", tmp.display()))?;
        f.write_all(content).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换文件失败 {}: {e}", path.display())
    })
}

pub fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("读取失败 {}: {e}", path.display()))
}

/// 文件是否带 Git 冲突标记。
pub fn has_conflict_marker(content: &str) -> bool {
    content.contains("<<<<<<< ") || content.contains("\n=======\n") && content.contains(">>>>>>> ")
}

pub fn mtime_millis(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 本地凭据覆盖：<数据目录>/local-secrets/<工作区 id>/<实体 uid>.json
// ---------------------------------------------------------------------------

pub fn secrets_dir(workspace_id: i64) -> PathBuf {
    crate::runtime::data_info().root.join("local-secrets").join(workspace_id.to_string())
}

pub fn secrets_path(workspace_id: i64, uid: &str) -> PathBuf {
    secrets_dir(workspace_id).join(format!("{uid}.json"))
}

pub fn load_secret(workspace_id: i64, uid: &str) -> Value {
    let path = secrets_path(workspace_id, uid);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null)
}

pub fn save_secret(workspace_id: i64, uid: &str, value: &Value) -> Result<(), String> {
    if value.as_object().map(|m| m.is_empty()).unwrap_or(true) {
        // 没有需要保留的凭据时清掉旧覆盖，避免残留
        let _ = std::fs::remove_file(secrets_path(workspace_id, uid));
        return Ok(());
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    atomic_write(&secrets_path(workspace_id, uid), text.as_bytes())
}

pub fn remove_secret(workspace_id: i64, uid: &str) {
    let _ = std::fs::remove_file(secrets_path(workspace_id, uid));
}

// ---------------------------------------------------------------------------
// 工作区脚手架
// ---------------------------------------------------------------------------

pub const GITATTRIBUTES: &str = "*.json text eol=lf\n";
pub const GITIGNORE: &str = "*.tmp-*\n.apistudio/\n";
pub const README_MD: &str = "# 青丘湖 ApiStudio 工作区\n\n本目录由青丘湖 ApiStudio 管理，请通过应用修改接口定义，不要手工编辑其中的 JSON 文件。\n";

/// 在工作区目录写入元信息与配套文件（不覆盖已有的元信息文件）。
pub fn scaffold_workspace(dir: &Path, name: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir.join("projects")).map_err(|e| format!("创建工作区目录失败: {e}"))?;
    std::fs::create_dir_all(dir.join("environments")).map_err(|e| format!("创建工作区目录失败: {e}"))?;
    let meta = dir.join(WORKSPACE_FILE);
    if !meta.exists() {
        let text = to_canonical_json(&WorkspaceMeta { format_version: FORMAT_VERSION, name: name.to_string() })?;
        atomic_write(&meta, text.as_bytes())?;
    }
    let files = [(".gitattributes", GITATTRIBUTES), (".gitignore", GITIGNORE), ("README.md", README_MD)];
    for (name, content) in files {
        let p = dir.join(name);
        if !p.exists() {
            atomic_write(&p, content.as_bytes())?;
        }
    }
    Ok(())
}

pub fn read_workspace_meta(dir: &Path) -> Option<WorkspaceMeta> {
    std::fs::read_to_string(dir.join(WORKSPACE_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<WorkspaceMeta>(&s).ok())
}

/// 目录是否是青丘湖 ApiStudio 工作区（有元信息文件）。
pub fn is_workspace_dir(dir: &Path) -> bool {
    dir.join(WORKSPACE_FILE).is_file()
}

/// 工作区是否已启用协作（存在 `.git`）。
pub fn is_collab(dir: &Path) -> bool {
    dir.join(".git").exists()
}
