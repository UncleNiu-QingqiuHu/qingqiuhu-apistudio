//! 无界面执行器（Headless Runner）：命令行参数解析、内存索引构建、凭据三层注入、
//! 用例集 / 流程 / 单用例的调度执行与退出码契约（0-5）。
//!
//! 纯净性硬约束：运行期间对工作区只读——不写文件、不落 SQLite、不创建 write.lock、
//! 不写 local-secrets（索引走内存库且工作区行 uid 置空使 vault 读写全部短路）；
//! 凭据只进内存，不写入任何报告；运行结束后工作区 Git 状态必须与运行前一致。
//!
//! 执行语义与图形界面共用同一份实现（`runner::run_test_case` / `runner::run_flow`），
//! 不存在第二套执行行为。

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use futures_util::stream::FuturesUnordered;
use futures_util::StreamExt;
use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use serde_json::Value;

use crate::db;
use crate::http::HttpEngine;
use crate::index;
use crate::inherit;
use crate::model::*;
use crate::runner::{self, SharedDb};
use crate::runtime;
use crate::store::{self, KIND_API, KIND_CASE, KIND_ENV, KIND_FLOW, KIND_FOLDER, KIND_PROJECT, KIND_SUITE};
use crate::vault;
use crate::workspace;

// ---------------------------------------------------------------------------
// 命令行参数
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReporterKind {
    Console,
    Json,
    Junit,
    Html,
}

#[derive(Debug, Clone)]
pub enum RunTarget {
    Suite(String),
    Flow(String),
    Case(String),
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub workspace: PathBuf,
    pub target: RunTarget,
    /// `--env <名称|uid>`；None 时使用仓库内环境定义。
    pub env: Option<String>,
    /// `--secrets <路径|->`；`-` 表示从标准输入读取。
    pub secrets: Option<String>,
    /// `--var k=v` 可重复。
    pub vars: Vec<(String, String)>,
    pub reporters: Vec<ReporterKind>,
    pub out_dir: PathBuf,
    pub fail_fast: bool,
    pub timeout_ms: Option<u64>,
    pub concurrency: usize,
    pub quiet: bool,
}

#[derive(Debug, Clone)]
pub enum Command {
    /// 无 `--run` / `--list`：进入原有 MCP stdio 服务模式。
    McpService,
    List { workspace: PathBuf, json: bool },
    Run(Box<RunOptions>),
}

const USAGE: &str = "用法:\n  apistudio-mcp --check-workspace <工作区目录>\n  apistudio-mcp --list <工作区目录> [--reporter json]\n  apistudio-mcp --run <工作区目录> (--suite <名称|uid> | --flow <名称|uid> | --case <名称|uid>)\n                    [--env <名称|uid>] [--secrets <路径|->] [--var k=v]...\n                    [--reporter console,json,junit,html] [--out <目录>] [--fail-fast]\n                    [--timeout <毫秒>] [--concurrency <n>] [--quiet]";

fn normalize_env_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect()
}

fn parse_reporters(raw: &str) -> Result<Vec<ReporterKind>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let kind = match part {
            "console" => ReporterKind::Console,
            "json" => ReporterKind::Json,
            "junit" => ReporterKind::Junit,
            "html" => ReporterKind::Html,
            other => return Err(format!("未知报告器: {other}（可选 console/json/junit/html）")),
        };
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    if out.is_empty() {
        out.push(ReporterKind::Console);
    }
    Ok(out)
}

/// 解析 `--run` / `--list` 模式参数；无这两个模式时返回 `McpService`。
/// 参数非法返回 Err（对应退出码 3）。
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    if let Some(pos) = args.iter().position(|a| a == "--list") {
        let Some(dir) = args.get(pos + 1).filter(|d| !d.starts_with("--")) else {
            return Err("--list 需要工作区目录参数".into());
        };
        let mut json = false;
        let rest = &args[pos + 2..];
        let mut i = 0;
        while i < rest.len() {
            match rest[i].as_str() {
                "--reporter" => {
                    let v = rest.get(i + 1).ok_or("--reporter 缺少参数")?;
                    if v.trim() == "json" {
                        json = true;
                    } else if v.trim() != "console" {
                        return Err("--list 仅支持 console 或 json 报告器".into());
                    }
                    i += 2;
                }
                "--suite" | "--flow" | "--case" | "--run" => return Err("--list 不接受目标与运行选项".into()),
                other => return Err(format!("--list 未知选项: {other}")),
            }
        }
        return Ok(Command::List { workspace: PathBuf::from(dir), json });
    }

    let Some(pos) = args.iter().position(|a| a == "--run") else {
        // 无 --run/--list 时本应进入 MCP stdio 服务模式（该模式不接任何命令行参数）；
        // 出现程序名之外的任何参数（例如把 --run 敲成 --runn）都直接报用法并退出 3，
        // 避免静默回落到 stdio 后因 stdin EOF 而安静退出 0，给 CI 造出「假绿」。
        if args.len() > 1 {
            return Err(format!("未知参数: {}\n{USAGE}", args[1..].join(" ")));
        }
        return Ok(Command::McpService);
    };
    let Some(dir) = args.get(pos + 1).filter(|d| !d.starts_with("--")) else {
        return Err("--run 需要工作区目录参数".into());
    };
    let mut target: Option<RunTarget> = None;
    let mut env = None;
    let mut secrets = None;
    let mut vars = Vec::new();
    let mut reporters = vec![ReporterKind::Console];
    let mut out_dir = PathBuf::from("apistudio-report");
    let mut fail_fast = false;
    let mut timeout_ms = None;
    let mut concurrency = 1usize;
    let mut quiet = false;

    let rest = &args[pos + 2..];
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        let next = |offset: usize| -> Result<String, String> {
            rest.get(i + offset).map(|s| s.to_string()).ok_or_else(|| format!("{arg} 缺少参数"))
        };
        match arg {
            "--suite" => {
                if target.is_some() {
                    return Err("--suite/--flow/--case 互斥，只能指定一个".into());
                }
                target = Some(RunTarget::Suite(next(1)?));
                i += 2;
            }
            "--flow" => {
                if target.is_some() {
                    return Err("--suite/--flow/--case 互斥，只能指定一个".into());
                }
                target = Some(RunTarget::Flow(next(1)?));
                i += 2;
            }
            "--case" => {
                if target.is_some() {
                    return Err("--suite/--flow/--case 互斥，只能指定一个".into());
                }
                target = Some(RunTarget::Case(next(1)?));
                i += 2;
            }
            "--env" => {
                env = Some(next(1)?);
                i += 2;
            }
            "--secrets" => {
                secrets = Some(next(1)?);
                i += 2;
            }
            "--var" => {
                let raw = next(1)?;
                let (k, v) = raw.split_once('=').ok_or_else(|| format!("--var 需要 k=v 形式: {raw}"))?;
                vars.push((k.trim().to_string(), v.to_string()));
                i += 2;
            }
            "--reporter" => {
                reporters = parse_reporters(&next(1)?)?;
                i += 2;
            }
            "--out" => {
                out_dir = PathBuf::from(next(1)?);
                i += 2;
            }
            "--fail-fast" => {
                fail_fast = true;
                i += 1;
            }
            "--timeout" => {
                timeout_ms = Some(next(1)?.parse::<u64>().map_err(|_| "--timeout 需要毫秒数".to_string())?);
                i += 2;
            }
            "--concurrency" => {
                concurrency = next(1)?.parse::<usize>().map_err(|_| "--concurrency 需要正整数".to_string())?;
                if concurrency == 0 {
                    return Err("--concurrency 必须 >= 1".into());
                }
                i += 2;
            }
            "--quiet" => {
                quiet = true;
                i += 1;
            }
            other => return Err(format!("未知选项: {other}\n{USAGE}")),
        }
    }
    let Some(target) = target else {
        return Err("--run 需要 --suite / --flow / --case 之一指定运行目标\n{USAGE}".replace("{USAGE}", USAGE));
    };
    Ok(Command::Run(Box::new(RunOptions {
        workspace: PathBuf::from(dir),
        target,
        env,
        secrets,
        vars,
        reporters,
        out_dir,
        fail_fast,
        timeout_ms,
        concurrency,
        quiet,
    })))
}

// ---------------------------------------------------------------------------
// 错误与退出码
// ---------------------------------------------------------------------------

/// 错误分类与退出码一一对应（见 docs/headless-runner.md 第 4 节）。
#[derive(Debug)]
pub enum HeadlessError {
    /// 工作区损坏、文件解析失败、引用悬空、格式版本不受支持 → 2
    Data(String),
    /// 参数错误：目标不存在、环境不存在、选项互斥 → 3
    Args(String),
    /// 凭据缺失或凭据覆盖文件不可用 → 4
    Credentials(String),
    /// 执行期错误：网络不可达、超时、脚本沙箱异常 → 5
    Runtime(String),
}

impl std::fmt::Display for HeadlessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HeadlessError::Data(m) => write!(f, "{m}"),
            HeadlessError::Args(m) => write!(f, "{m}"),
            HeadlessError::Credentials(m) => write!(f, "{m}"),
            HeadlessError::Runtime(m) => write!(f, "{m}"),
        }
    }
}

impl HeadlessError {
    pub fn exit_code(&self) -> i32 {
        match self {
            HeadlessError::Data(_) => 2,
            HeadlessError::Args(_) => 3,
            HeadlessError::Credentials(_) => 4,
            HeadlessError::Runtime(_) => 5,
        }
    }
}

// ---------------------------------------------------------------------------
// 运行报告（报告器的统一数据源；不含响应体，凭据经 redact::scrub 脱敏）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Default)]
pub struct RunReport {
    pub kind: String,
    pub target_name: String,
    pub workspace: String,
    pub git_commit: String,
    pub git_branch: String,
    pub env_name: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: i64,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    #[serde(default)]
    pub cases: Vec<TestCaseResult>,
    #[serde(default)]
    pub steps: Vec<FlowStepResult>,
}

/// 退出码映射：任一执行错误（网络/超时/脚本）→ 5；否则存在断言失败 → 1；否则 0。
pub fn exit_code_of(report: &RunReport) -> i32 {
    let exec_error = report.cases.iter().any(|c| c.error.is_some()) || report.steps.iter().any(|s| s.error.is_some());
    if exec_error {
        5
    } else if report.failed > 0 {
        1
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 工作区加载与目标解析
// ---------------------------------------------------------------------------

struct Loaded {
    conn: Connection,
}

fn load_workspace(root: &Path) -> Result<Loaded, HeadlessError> {
    if !workspace::is_workspace_dir(root) {
        return Err(HeadlessError::Data(format!("不是 ApiStudio 工作区（缺少 {}）: {}", workspace::WORKSPACE_FILE, root.display())));
    }
    let (conn, ws_id, _summary) = index::build_in_memory(root).map_err(HeadlessError::Data)?;
    let report = index::verify_workspace(&conn, ws_id).map_err(HeadlessError::Data)?;
    let mut problems: Vec<String> = Vec::new();
    if !report.format_ok {
        problems.push(report.format_state.describe().into());
    }
    for f in &report.invalid_files {
        problems.push(format!("非法文件: {f}"));
    }
    for d in &report.dangling {
        problems.push(format!("悬空引用: {} {} {}", d.file, d.kind, d.detail));
    }
    if !problems.is_empty() {
        return Err(HeadlessError::Data(problems.join("\n")));
    }
    Ok(Loaded { conn })
}

enum Resolved {
    Suite(i64),
    Flow(i64),
    Case(i64),
}

fn resolve_target(conn: &Connection, target: &RunTarget) -> Result<Resolved, HeadlessError> {
    let (kind_table, kind, sel) = match target {
        RunTarget::Suite(s) => ("test_suites", KIND_SUITE, s),
        RunTarget::Flow(s) => ("flows", KIND_FLOW, s),
        RunTarget::Case(s) => ("test_cases", KIND_CASE, s),
    };
    // 数字 id → uid → 名称
    if let Ok(id) = sel.parse::<i64>() {
        let hit: Option<i64> = conn
            .query_row(&format!("SELECT id FROM {kind_table} WHERE id = ?1"), params![id], |r| r.get(0))
            .ok();
        if hit.is_some() {
            return Ok(match target {
                RunTarget::Suite(_) => Resolved::Suite(id),
                RunTarget::Flow(_) => Resolved::Flow(id),
                RunTarget::Case(_) => Resolved::Case(id),
            });
        }
        return Err(HeadlessError::Args(format!("{kind} #{id} 不存在")));
    }
    if let Some(id) = store::lookup_by_uid(conn, kind, sel) {
        return Ok(match target {
            RunTarget::Suite(_) => Resolved::Suite(id),
            RunTarget::Flow(_) => Resolved::Flow(id),
            RunTarget::Case(_) => Resolved::Case(id),
        });
    }
    let sql = format!("SELECT id, name FROM {kind_table} ORDER BY id ASC");
    let rows: Vec<(i64, String)> = conn
        .prepare(&sql)
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(|e| HeadlessError::Data(e.to_string()))?;
    if let Some((id, _name)) = rows.into_iter().find(|(_, n)| n == sel) {
        return Ok(match target {
            RunTarget::Suite(_) => Resolved::Suite(id),
            RunTarget::Flow(_) => Resolved::Flow(id),
            RunTarget::Case(_) => Resolved::Case(id),
        });
    }
    Err(HeadlessError::Args(format!("找不到 {kind}「{sel}」：名称、uid 与数字 id 均未命中，可用 --list 查看目标清单")))
}

fn resolve_env_selection(conn: &Connection, env: &str) -> Result<(i64, String), HeadlessError> {
    let envs = db::list_environments(conn).map_err(|e| HeadlessError::Data(e.to_string()))?;
    if let Some(e) = envs.iter().find(|e| e.name == env) {
        return Ok((e.id, e.name.clone()));
    }
    if let Some(id) = store::lookup_by_uid(conn, KIND_ENV, env) {
        if let Some(e) = envs.iter().find(|e| e.id == id) {
            return Ok((e.id, e.name.clone()));
        }
    }
    if let Ok(id) = env.parse::<i64>() {
        if let Some(e) = envs.iter().find(|e| e.id == id) {
            return Ok((e.id, e.name.clone()));
        }
    }
    Err(HeadlessError::Args(format!("环境「{env}」不存在，可用 --list 查看环境")))
}

// ---------------------------------------------------------------------------
// 凭据三层来源：--secrets（文件/标准输入）> 环境变量注入 > 本机加密覆盖
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Overrides {
    /// (环境名, 键名) → 值（--secrets 带环境作用域与环境变量注入）
    scoped: BTreeMap<(String, String), String>,
    /// 键名 → 值（--secrets 扁平写法、"*" 作用域与认证字段覆盖）
    plain: BTreeMap<String, String>,
    /// 环境变量注入命中时回显的换算对照（键名清单，不含值）
    mappings: Vec<String>,
    /// 全部密钥明文值（报告层做值级脱敏用，绝不写入任何输出）
    values: Vec<String>,
}

fn parse_secrets_text(text: &str) -> Result<Overrides, String> {
    let v: Value = serde_json::from_str(text.trim()).map_err(|e| format!("凭据覆盖文件不是合法 JSON: {e}"))?;
    let mut out = Overrides::default();
    let Value::Object(map) = v else {
        return Err("凭据覆盖文件应为 JSON 对象".into());
    };
    // 逐条目判定：值是对象 → 带环境作用域（"*" 视为全局）；否则按扁平键值处理
    for (scope, val) in map {
        if let Value::Object(items) = val {
            for (k, v) in items {
                let Some(s) = v.as_str() else { continue };
                if s.is_empty() {
                    continue;
                }
                if scope == "*" {
                    out.plain.insert(k, s.to_string());
                } else {
                    out.scoped.insert((scope.to_string(), k), s.to_string());
                }
                out.values.push(s.to_string());
            }
        } else {
            let Some(s) = val.as_str() else { continue };
            if !s.is_empty() {
                out.plain.insert(scope, s.to_string());
                out.values.push(s.to_string());
            }
        }
    }
    Ok(out)
}

fn load_secret_overrides(conn: &Connection, opts: &RunOptions) -> Result<Overrides, HeadlessError> {
    let mut o = Overrides::default();
    // 第 1 层：--secrets 文件或标准输入（最高优先）
    if let Some(spec) = &opts.secrets {
        let text = if spec == "-" {
            use std::io::Read;
            let mut buf = String::new();
            std::io::stdin().read_to_string(&mut buf).map_err(|e| HeadlessError::Credentials(format!("读取标准输入失败: {e}")))?;
            buf
        } else {
            std::fs::read_to_string(spec).map_err(|e| HeadlessError::Credentials(format!("读取凭据覆盖文件 {spec} 失败: {e}")))?
        };
        let parsed = parse_secrets_text(&text).map_err(HeadlessError::Credentials)?;
        o.scoped = parsed.scoped;
        o.plain = parsed.plain;
    }
    // 第 2 层：环境变量注入 APISTUDIO_SECRET_<环境名>_<键名>；
    // 按 (环境名, 键名) 对换算期望名称精确匹配，避免名称含下划线时的歧义
    let envs = db::list_environments(conn).map_err(|e| HeadlessError::Data(e.to_string()))?;
    for e in &envs {
        for kv in &e.vars {
            if !kv.secret {
                continue;
            }
            let name = format!("APISTUDIO_SECRET_{}_{}", normalize_env_name(&e.name), normalize_env_name(&kv.key));
            if let Ok(val) = std::env::var(&name) {
                if !val.is_empty() {
                    let key = (e.name.clone(), kv.key.clone());
                    if !o.scoped.contains_key(&key) {
                        o.mappings.push(format!("{name} -> {}/{}", e.name, kv.key));
                        o.scoped.insert(key, val.clone());
                        o.values.push(val);
                    }
                }
            }
        }
    }
    Ok(o)
}

/// 本机加密覆盖（第 3 层）的只读访问：按工作区路径在应用库中找到 (ws_id, uid) 映射，
/// 用主密钥在内存解密；应用库不存在或路径未登记时跳过该层（持续集成场景即如此）。
struct VaultMap {
    conn: Connection,
    ws_id: i64,
}

fn open_vault_map(root: &Path) -> Option<VaultMap> {
    let path = runtime::default_db_path();
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, path FROM workspaces")
        .ok()?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()?
        .collect::<Result<_, _>>()
        .ok()?;
    let want = root.canonicalize().ok();
    let ws_id = rows.into_iter().find(|(_, p)| {
        let pb = PathBuf::from(p);
        match (&want, pb.canonicalize()) {
            (Some(a), Ok(b)) => a == &b,
            _ => p.as_str() == root.to_string_lossy(),
        }
    })?
    .0;
    Some(VaultMap { conn, ws_id })
}

fn vault_items(map: &Option<VaultMap>, uid: &str, used_keys: &mut Vec<String>) -> BTreeMap<String, String> {
    let Some(m) = map else { return BTreeMap::new() };
    match vault::read_items(&m.conn, m.ws_id, uid) {
        Ok(items) => {
            used_keys.extend(items.keys().cloned());
            items
        }
        Err(e) => {
            eprintln!("[apistudio] 本机凭据覆盖解密失败（按缺失处理）: {e}");
            BTreeMap::new()
        }
    }
}

/// 把凭据水合进内存库：接口与统一参数的认证字段、环境的 secret 变量。
/// 只写内存库，不触碰磁盘；同时把 `--var` 应用到指定环境。
fn hydrate_workspace(
    conn: &Connection,
    map: &Option<VaultMap>,
    o: &Overrides,
    env_override: Option<(i64, &[(String, String)])>,
    used_keys: &mut Vec<String>,
    secret_values: &mut Vec<String>,
) -> Result<(), HeadlessError> {
    // 认证字段填充：先回填本机加密覆盖，再把仍然为空的字段用明文覆盖补齐
    fn fill_auth(auth: &mut AuthConfig, items: &BTreeMap<String, String>, o: &Overrides, used_keys: &mut Vec<String>, secret_values: &mut Vec<String>) {
        vault::apply_auth(auth, items);
        for (name, slot) in [
            ("bearer_token", &mut auth.bearer_token),
            ("basic_username", &mut auth.basic_username),
            ("basic_password", &mut auth.basic_password),
            ("api_key_value", &mut auth.api_key_value),
            ("oauth2_token", &mut auth.oauth2_token),
        ] {
            if slot.is_empty() {
                if let Some(v) = o.plain.get(name) {
                    *slot = v.clone();
                    used_keys.push(name.to_string());
                    secret_values.push(v.clone());
                }
            }
        }
    }

    // 接口认证
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, spec FROM apis")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(|e| HeadlessError::Data(e.to_string()))?;
    for (id, spec_json) in rows {
        let Some(uid) = store::entity_uid(conn, KIND_API, id) else { continue };
        let items = vault_items(map, &uid, used_keys);
        secret_values.extend(items.values().cloned());
        let mut spec: RequestSpec = serde_json::from_str(&spec_json).map_err(|e| HeadlessError::Data(format!("接口 #{id} spec 解析失败: {e}")))?;
        fill_auth(&mut spec.auth, &items, o, used_keys, secret_values);
        let updated = serde_json::to_string(&spec).map_err(|e| HeadlessError::Data(e.to_string()))?;
        conn.execute("UPDATE apis SET spec = ?1 WHERE id = ?2", params![updated, id]).map_err(|e| HeadlessError::Data(e.to_string()))?;
    }

    // 项目 / 目录统一参数认证
    for (table, kind) in [("projects", KIND_PROJECT), ("folders", KIND_FOLDER)] {
        let rows: Vec<(i64, String)> = conn
            .prepare(&format!("SELECT id, shared FROM {table}"))
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(|e| HeadlessError::Data(e.to_string()))?;
        for (id, shared_json) in rows {
            let Some(uid) = store::entity_uid(conn, kind, id) else { continue };
            let items = vault_items(map, &uid, used_keys);
            secret_values.extend(items.values().cloned());
            let mut shared: SharedParams = serde_json::from_str(&shared_json).map_err(|e| HeadlessError::Data(format!("{table} #{id} shared 解析失败: {e}")))?;
            fill_auth(&mut shared.auth, &items, o, used_keys, secret_values);
            let updated = serde_json::to_string(&shared).map_err(|e| HeadlessError::Data(e.to_string()))?;
            conn.execute(&format!("UPDATE {table} SET shared = ?1 WHERE id = ?2"), params![updated, id]).map_err(|e| HeadlessError::Data(e.to_string()))?;
        }
    }

    // 环境 secret 变量
    let rows: Vec<(i64, String, String)> = conn
        .prepare("SELECT id, name, vars FROM environments")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
        .map_err(|e| HeadlessError::Data(e.to_string()))?;
    for (id, name, vars_json) in rows {
        let Some(uid) = store::entity_uid(conn, KIND_ENV, id) else { continue };
        let items = vault_items(map, &uid, used_keys);
        secret_values.extend(items.values().cloned());
        let mut vars: Vec<KeyValue> = serde_json::from_str(&vars_json).map_err(|e| HeadlessError::Data(format!("环境 #{id} vars 解析失败: {e}")))?;
        for kv in vars.iter_mut() {
            if kv.secret && kv.enabled && kv.value.is_empty() {
                let from_vault = items.get(&kv.key);
                let from_scoped = o.scoped.get(&(name.clone(), kv.key.clone()));
                let from_plain = o.plain.get(&kv.key);
                if let Some(v) = from_vault.or(from_scoped).or(from_plain) {
                    kv.value = v.clone();
                    used_keys.push(kv.key.clone());
                    secret_values.push(v.clone());
                }
            }
        }
        // --var 运行期覆盖 / 追加（仅指定环境）
        if let Some((sel_id, extra)) = env_override {
            if sel_id == id {
                for (k, v) in extra {
                    if let Some(kv) = vars.iter_mut().find(|kv| &kv.key == k) {
                        kv.value = v.clone();
                        kv.enabled = true;
                    } else {
                        vars.push(KeyValue::new(k.as_str(), v.as_str()));
                    }
                }
            }
        }
        let updated = serde_json::to_string(&vars).map_err(|e| HeadlessError::Data(e.to_string()))?;
        conn.execute("UPDATE environments SET vars = ?1 WHERE id = ?2", params![updated, id]).map_err(|e| HeadlessError::Data(e.to_string()))?;
    }
    Ok(())
}

/// 无界面运行下把指定环境写进内存库的 meta.settings（绕开 db::save_settings，
/// 避免触发设置凭据加密落盘路径），供 runner 的环境回退解析命中 --env 指定的环境。
fn seed_active_env(conn: &Connection, env_id: i64) -> Result<(), HeadlessError> {
    let settings = AppSettings { active_env_id: env_id, ..Default::default() };
    let text = serde_json::to_string(&settings).map_err(|e| HeadlessError::Data(e.to_string()))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('settings', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![text],
    )
    .map(|_| ())
    .map_err(|e| HeadlessError::Data(e.to_string()))
}

// ---------------------------------------------------------------------------
// 缺失凭据检测（退出码 4）
// ---------------------------------------------------------------------------

fn placeholders_in(text: &str, out: &mut HashSet<String>) {
    let mut rest = text;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(j) => {
                let name = after[..j].trim().to_string();
                if !name.is_empty() {
                    out.insert(name);
                }
                rest = &after[j + 2..];
            }
            None => break,
        }
    }
}

fn spec_placeholders(spec: &RequestSpec) -> HashSet<String> {
    let mut out = HashSet::new();
    placeholders_in(&spec.url, &mut out);
    placeholders_in(&spec.body, &mut out);
    for kv in spec.headers.iter().chain(&spec.query).chain(&spec.cookies).chain(&spec.form_data).chain(&spec.urlencoded) {
        placeholders_in(&kv.value, &mut out);
    }
    placeholders_in(&spec.auth.bearer_token, &mut out);
    placeholders_in(&spec.auth.basic_username, &mut out);
    placeholders_in(&spec.auth.basic_password, &mut out);
    placeholders_in(&spec.auth.api_key_value, &mut out);
    placeholders_in(&spec.auth.oauth2_token, &mut out);
    out
}

fn missing_auth_fields(auth: &AuthConfig) -> Vec<&'static str> {
    match auth.auth_type.as_str() {
        "bearer" if auth.bearer_token.trim().is_empty() => vec!["bearer_token"],
        "basic" => {
            let mut v = Vec::new();
            if auth.basic_username.is_empty() {
                v.push("basic_username");
            }
            if auth.basic_password.is_empty() {
                v.push("basic_password");
            }
            v
        }
        "apikey" if auth.api_key_value.trim().is_empty() => vec!["api_key_value"],
        "oauth2" if auth.oauth2_token.trim().is_empty() => vec!["oauth2_token"],
        _ => Vec::new(),
    }
}

fn check_api_credentials(conn: &Connection, settings: &AppSettings, api_id: i64, env_id: i64, missing: &mut Vec<String>) {
    let Ok(Some(api)) = db::get_api(conn, api_id) else { return };
    let env = match runner::resolve_env(conn, settings, env_id) {
        Ok(e) => e,
        Err(_) => return,
    };
    let spec = inherit::effective_spec(conn, api.project_id, api.folder_id, &api.spec);
    for field in missing_auth_fields(&spec.auth) {
        missing.push(format!("接口「{}」认证类型 {} 缺少 {}", api.name, spec.auth.auth_type, field));
    }
    let refs = spec_placeholders(&spec);
    for kv in &env.vars {
        if kv.secret && kv.enabled && kv.value.is_empty() && refs.contains(&kv.key) {
            missing.push(format!("环境「{}」的密钥变量 {} 未提供覆盖", env.name, kv.key));
        }
    }
}

fn check_missing_credentials(conn: &Connection, settings: &AppSettings, resolved: &Resolved, env_override: Option<i64>) -> Vec<String> {
    let mut missing = Vec::new();
    match resolved {
        Resolved::Case(id) => {
            if let Ok(Some(c)) = db::get_test_case(conn, *id) {
                check_api_credentials(conn, settings, c.api_id, env_override.unwrap_or(c.env_id), &mut missing);
            }
        }
        Resolved::Suite(id) => {
            if let Ok(Some(s)) = db::get_test_suite(conn, *id) {
                for cid in &s.case_ids {
                    if let Ok(Some(c)) = db::get_test_case(conn, *cid) {
                        if c.enabled {
                            check_api_credentials(conn, settings, c.api_id, env_override.unwrap_or(c.env_id), &mut missing);
                        }
                    }
                }
            }
        }
        Resolved::Flow(id) => {
            if let Ok(Some(f)) = db::get_flow(conn, *id) {
                for step in f.steps.iter().filter(|s| s.enabled) {
                    check_api_credentials(conn, settings, step.api_id, 0, &mut missing);
                }
            }
        }
    }
    missing
}

// ---------------------------------------------------------------------------
// 目标展开与调度
// ---------------------------------------------------------------------------

enum CaseRef {
    Case(TestCase),
    Missing(i64, String),
}

fn collect_cases(conn: &Connection, resolved: &Resolved, env_override: Option<i64>) -> Result<Vec<CaseRef>, HeadlessError> {
    let mut out = Vec::new();
    match resolved {
        Resolved::Case(id) => {
            let c = db::get_test_case(conn, *id).map_err(|e| HeadlessError::Data(e.to_string()))?.ok_or_else(|| HeadlessError::Args(format!("用例 #{id} 不存在")))?;
            let mut c = c;
            if let Some(env) = env_override {
                c.env_id = env;
            }
            out.push(CaseRef::Case(c));
        }
        Resolved::Suite(id) => {
            let s = db::get_test_suite(conn, *id).map_err(|e| HeadlessError::Data(e.to_string()))?.ok_or_else(|| HeadlessError::Args(format!("用例集 #{id} 不存在")))?;
            for cid in &s.case_ids {
                match db::get_test_case(conn, *cid) {
                    Ok(Some(mut c)) if c.enabled => {
                        if let Some(env) = env_override {
                            c.env_id = env;
                        }
                        out.push(CaseRef::Case(c));
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => out.push(CaseRef::Missing(*cid, format!("用例 #{cid} 不存在"))),
                    Err(e) => return Err(HeadlessError::Data(e.to_string())),
                }
            }
        }
        Resolved::Flow(_) => {}
    }
    Ok(out)
}

async fn execute_cases(
    db: &SharedDb,
    engine: &HttpEngine,
    settings: &AppSettings,
    cases: Vec<CaseRef>,
    concurrency: usize,
    fail_fast: bool,
) -> Vec<TestCaseResult> {
    let mut results: Vec<(usize, TestCaseResult)> = Vec::new();
    if concurrency <= 1 {
        for (idx, cr) in cases.into_iter().enumerate() {
            let r = match cr {
                CaseRef::Case(c) => runner::run_test_case(db, engine, settings, &c).await,
                CaseRef::Missing(id, msg) => TestCaseResult { case_id: id, error: Some(msg), ..Default::default() },
            };
            let failed = !r.passed;
            results.push((idx, r));
            if fail_fast && failed {
                break;
            }
        }
    } else {
        let mut in_flight: FuturesUnordered<tokio::task::JoinHandle<(usize, TestCaseResult)>> = FuturesUnordered::new();
        let mut next = 0usize;
        let mut stop = false;
        loop {
            while !stop && next < cases.len() && in_flight.len() < concurrency {
                let idx = next;
                let cr = &cases[idx];
                next += 1;
                match cr {
                    CaseRef::Case(c) => {
                        let c = c.clone();
                        let db2 = Arc::clone(db);
                        let eng = engine.clone();
                        let st = settings.clone();
                        in_flight.push(tokio::spawn(async move {
                            let r = runner::run_test_case(&db2, &eng, &st, &c).await;
                            (idx, r)
                        }));
                    }
                    CaseRef::Missing(id, msg) => {
                        let id = *id;
                        let msg = msg.clone();
                        in_flight.push(tokio::spawn(async move {
                            (idx, TestCaseResult { case_id: id, error: Some(msg), ..Default::default() })
                        }));
                    }
                }
            }
            match in_flight.next().await {
                Some(Ok((idx, r))) => {
                    if fail_fast && !r.passed {
                        stop = true;
                    }
                    results.push((idx, r));
                }
                Some(Err(e)) => results.push((usize::MAX, TestCaseResult { error: Some(format!("并发任务失败: {e}")), ..Default::default() })),
                None => break,
            }
        }
        results.sort_by_key(|(i, _)| *i);
    }
    results.into_iter().map(|(_, r)| r).collect()
}

// ---------------------------------------------------------------------------
// Git 元信息与纯净性检查（只读命令，不改动任何 Git 状态）
// ---------------------------------------------------------------------------

fn git_args(root: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git_meta(root: &Path) -> (String, String) {
    let commit = git_args(root, &["rev-parse", "HEAD"]).unwrap_or_default();
    let branch = git_args(root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    (commit, branch)
}

fn git_status(root: &Path) -> Option<String> {
    git_args(root, &["status", "--porcelain"])
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

fn target_label(target: &RunTarget) -> (&'static str, &str) {
    match target {
        RunTarget::Suite(s) => ("用例集", s),
        RunTarget::Flow(s) => ("流程", s),
        RunTarget::Case(s) => ("用例", s),
    }
}

/// `--list`：列出可运行的用例集、流程与用例（供脚本与持续集成发现目标）。
pub fn run_list(dir: &str, json: bool) -> i32 {
    let root = PathBuf::from(dir);
    let loaded = match load_workspace(&root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return e.exit_code();
        }
    };
    let conn = &loaded.conn;
    let mut value = serde_json::json!({ "workspace": root.to_string_lossy() });
    for (key, kind) in [("suites", KIND_SUITE), ("flows", KIND_FLOW), ("cases", KIND_CASE)] {
        let table = match kind {
            KIND_SUITE => "test_suites",
            KIND_FLOW => "flows",
            _ => "test_cases",
        };
        let sql = format!("SELECT id, name FROM {table} ORDER BY id ASC");
        let rows: Vec<(i64, String)> = conn
            .prepare(&sql)
            .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        let items: Vec<Value> = rows
            .into_iter()
            .map(|(id, name)| {
                let uid = store::entity_uid(conn, kind, id).unwrap_or_default();
                serde_json::json!({ "uid": uid, "name": name })
            })
            .collect();
        value[key] = Value::Array(items);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&value).unwrap_or_default());
    } else {
        for (label, key) in [("用例集", "suites"), ("流程", "flows"), ("用例", "cases")] {
            println!("== {label} ==");
            if let Some(Value::Array(items)) = value.get(key) {
                for item in items {
                    println!("  {}  {}", item["name"].as_str().unwrap_or(""), item["uid"].as_str().unwrap_or(""));
                }
            }
        }
    }
    0
}

/// `--run`：无界面执行入口，返回进程退出码。
pub fn run_cli(opts: RunOptions) -> i32 {
    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("构建运行时失败: {e}");
            return 5;
        }
    };
    match rt.block_on(run_cli_inner(&opts)) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            e.exit_code()
        }
    }
}

async fn run_cli_inner(opts: &RunOptions) -> Result<i32, HeadlessError> {
    let started = Instant::now();
    let root = opts.workspace.clone();
    let status_before = git_status(&root);

    let loaded = load_workspace(&root)?;
    let conn = loaded.conn;

    let resolved = resolve_target(&conn, &opts.target)?;
    let env_override = match &opts.env {
        Some(e) => Some(resolve_env_selection(&conn, e)?),
        None => None,
    };

    let overrides = load_secret_overrides(&conn, opts)?;
    let vault_map = open_vault_map(&root);
    let mut used_keys: Vec<String> = Vec::new();
    let mut secret_values: Vec<String> = overrides.values.clone();
    hydrate_workspace(
        &conn,
        &vault_map,
        &overrides,
        env_override.as_ref().map(|(id, _)| (*id, opts.vars.as_slice())),
        &mut used_keys,
        &mut secret_values,
    )?;
    if let Some((env_id, _)) = &env_override {
        seed_active_env(&conn, *env_id)?;
    }

    let settings = AppSettings { timeout_ms: opts.timeout_ms.unwrap_or_else(|| AppSettings::default().timeout_ms), ..Default::default() };

    let env_id_sel = env_override.map(|(id, _)| id);
    let missing = check_missing_credentials(&conn, &settings, &resolved, env_id_sel);
    if !missing.is_empty() {
        return Err(HeadlessError::Credentials(format!(
            "缺少凭据覆盖（来源优先级：--secrets > 环境变量 > 本机凭据），以下条目无值：\n  - {}",
            missing.join("\n  - ")
        )));
    }

    used_keys.sort();
    used_keys.dedup();
    if !used_keys.is_empty() {
        println!("凭据键名清单（仅键名，永不打印值）: {}", used_keys.join(", "));
        for m in &overrides.mappings {
            println!("  {m}");
        }
    }

    let (kind_label, sel) = target_label(&opts.target);
    let (commit, branch) = git_meta(&root);
    println!("{kind_label}「{sel}」— 工作区 {}（分支 {} @ {}）", root.display(), if branch.is_empty() { "-" } else { &branch }, if commit.is_empty() { "-" } else { commit.get(0..7).unwrap_or(commit.as_str()) });
    if opts.concurrency > 1 {
        println!("并发: {}  失败即停: {}  超时: {}ms", opts.concurrency, opts.fail_fast, settings.timeout_ms);
    }

    // 执行（流程由 runner::run_flow 串行执行；用例支持显式并发与 fail-fast）
    // 脚本 worker 池上限对齐并发数，保证每个并行槽位都有专属常驻 worker，脚本开销不串行化执行
    crate::script_pool::configure_pool(opts.concurrency.max(1));
    let db: SharedDb = Arc::new(Mutex::new(conn));
    let engine = HttpEngine::new(&settings).map_err(HeadlessError::Runtime)?;
    let report = if let Resolved::Flow(flow_id) = resolved {
        let flow_report = runner::run_flow(&db, &engine, &settings, flow_id).await.map_err(HeadlessError::Runtime)?;
        let total = flow_report.total;
        let passed = flow_report.passed;
        RunReport {
            kind: "flow".into(),
            target_name: flow_report.flow_name.clone(),
            env_name: flow_report.env_name.clone(),
            total,
            passed,
            failed: total - passed,
            duration_ms: flow_report.duration_ms,
            started_at: flow_report.started_at.clone(),
            steps: flow_report.steps,
            ..Default::default()
        }
    } else {
        let cases = {
            let guard = db.lock().map_err(|e| HeadlessError::Runtime(e.to_string()))?;
            collect_cases(&guard, &resolved, env_id_sel)?
        };
        let results = execute_cases(&db, &engine, &settings, cases, opts.concurrency, opts.fail_fast).await;
        let total = results.len();
        let passed = results.iter().filter(|r| r.passed).count();
        let env_name = {
            let guard = db.lock().map_err(|e| HeadlessError::Runtime(e.to_string()))?;
            runner::resolve_env(&guard, &settings, 0).map(|e| e.name).unwrap_or_default()
        };
        RunReport {
            kind: if matches!(resolved, Resolved::Suite(_)) { "suite".into() } else { "case".into() },
            target_name: sel.to_string(),
            env_name,
            total,
            passed,
            failed: total - passed,
            duration_ms: started.elapsed().as_millis() as i64,
            started_at: db::now(),
            cases: results,
            ..Default::default()
        }
    };
    let mut report = report;
    report.workspace = root.to_string_lossy().to_string();
    report.git_commit = commit;
    report.git_branch = branch;
    report.finished_at = db::now();

    // 纯净性检查：执行结束后工作区 Git 状态必须与运行前一致
    let status_after = git_status(&root);
    let clean = status_before.is_some() && status_after == status_before;

    // 报告输出（出口一律脱敏）
    crate::report::emit(&report, &opts.reporters, &opts.out_dir, opts.quiet, &secret_values);
    if status_before.is_some() {
        println!("工作区保持干净: {}", if clean { "是" } else { "否（运行期间出现了新的变更，请检查）" });
    }

    Ok(exit_code_of(&report))
}

// ---------------------------------------------------------------------------
// 单测
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn args<const N: usize>(list: [&str; N]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_args_defaults_and_errors() {
        // 无运行模式 → MCP 服务
        assert!(matches!(parse_args(&args(["apistudio-mcp"])).unwrap(), Command::McpService));
        // 未识别 flag 不允许静默回落 stdio：直接报用法错误（对应退出码 3）
        let err = parse_args(&args(["mcp", "--bogus"])).unwrap_err();
        assert!(err.contains("--bogus") && err.contains("用法"), "{err}");
        let err = parse_args(&args(["mcp", "--runn", "ws"])).unwrap_err();
        assert!(err.contains("--runn"), "{err}");
        // 缺目标
        let err = parse_args(&args(["mcp", "--run", "ws"])).unwrap_err();
        assert!(err.contains("--suite"), "{err}");
        // 目标互斥
        let err = parse_args(&args(["mcp", "--run", "ws", "--suite", "a", "--case", "b"])).unwrap_err();
        assert!(err.contains("互斥"), "{err}");
        // 未知报告器
        let err = parse_args(&args(["mcp", "--run", "ws", "--suite", "a", "--reporter", "xml"])).unwrap_err();
        assert!(err.contains("未知报告器"), "{err}");
        // --list 不接受目标
        let err = parse_args(&args(["mcp", "--list", "ws", "--suite", "a"])).unwrap_err();
        assert!(err.contains("--list"), "{err}");
    }

    #[test]
    fn parse_args_full_run_options() {
        let cmd = parse_args(&args([
            "mcp",
            "--run",
            "ws",
            "--suite",
            "主流程",
            "--env",
            "ci",
            "--secrets",
            "-",
            "--var",
            "build=42",
            "--var",
            "tenant=acme",
            "--reporter",
            "junit,html,json",
            "--out",
            "r",
            "--fail-fast",
            "--timeout",
            "5000",
            "--concurrency",
            "4",
            "--quiet",
        ]))
        .unwrap();
        let Command::Run(o) = cmd else { panic!("应为 Run") };
        assert_eq!(o.workspace, PathBuf::from("ws"));
        assert!(matches!(o.target, RunTarget::Suite(s) if s == "主流程"));
        assert_eq!(o.env.as_deref(), Some("ci"));
        assert_eq!(o.secrets.as_deref(), Some("-"));
        assert_eq!(o.vars, vec![("build".to_string(), "42".to_string()), ("tenant".to_string(), "acme".to_string())]);
        assert_eq!(o.reporters, vec![ReporterKind::Junit, ReporterKind::Html, ReporterKind::Json]);
        assert_eq!(o.out_dir, PathBuf::from("r"));
        assert!(o.fail_fast && o.quiet);
        assert_eq!(o.timeout_ms, Some(5000));
        assert_eq!(o.concurrency, 4);
    }

    #[test]
    fn normalize_env_name_replaces_non_alnum() {
        assert_eq!(normalize_env_name("ci-环境"), "CI___");
        assert_eq!(normalize_env_name("prod_01"), "PROD_01");
    }

    #[test]
    fn parse_secrets_supports_scoped_and_flat_forms() {
        let o = parse_secrets_text(r#"{"ci": {"token": "a"}, "*": {"build": "1"}, "bearer_token": "b"}"#).unwrap();
        assert_eq!(o.scoped.get(&("ci".into(), "token".into())).map(String::as_str), Some("a"));
        assert_eq!(o.plain.get("build").map(String::as_str), Some("1"));
        assert_eq!(o.plain.get("bearer_token").map(String::as_str), Some("b"));

        let o2 = parse_secrets_text(r#"{"token": "flat"}"#).unwrap();
        assert_eq!(o2.plain.get("token").map(String::as_str), Some("flat"));

        assert!(parse_secrets_text("not json").is_err());
    }

    #[test]
    fn placeholders_scan_across_spec_fields() {
        let spec = RequestSpec {
            url: "https://{{host}}/api".into(),
            headers: vec![KeyValue::new("Authorization", "Bearer {{token}}")],
            body: r#"{"t": "{{missing}}"}"#.into(),
            ..Default::default()
        };
        let refs = spec_placeholders(&spec);
        assert!(refs.contains("host") && refs.contains("token") && refs.contains("missing"));
    }

    #[test]
    fn missing_auth_fields_by_type() {
        assert_eq!(missing_auth_fields(&AuthConfig { auth_type: "none".into(), ..Default::default() }), Vec::<&str>::new());
        assert_eq!(missing_auth_fields(&AuthConfig { auth_type: "bearer".into(), ..Default::default() }), vec!["bearer_token"]);
        assert_eq!(
            missing_auth_fields(&AuthConfig { auth_type: "basic".into(), basic_username: "u".into(), ..Default::default() }),
            vec!["basic_password"]
        );
        assert!(missing_auth_fields(&AuthConfig { auth_type: "bearer".into(), bearer_token: "x".into(), ..Default::default() }).is_empty());
    }

    #[test]
    fn exit_code_mapping_distinguishes_data_failures_from_execution_errors() {
        let mut r = RunReport { total: 2, passed: 1, failed: 1, ..Default::default() };
        r.cases.push(TestCaseResult { passed: true, ..Default::default() });
        r.cases.push(TestCaseResult { passed: false, ..Default::default() });
        assert_eq!(exit_code_of(&r), 1);
        r.cases[1].error = Some("连接超时".into());
        assert_eq!(exit_code_of(&r), 5);
        r.cases[1].passed = true;
        r.cases[1].error = None;
        r.failed = 0;
        assert_eq!(exit_code_of(&r), 0);
    }
}
