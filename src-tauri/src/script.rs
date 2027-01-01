//! 脚本沙箱：在 Rust 内嵌的 Boa（纯 Rust JS 引擎）里执行 Postman 风格的预执行、后执行脚本。
//!
//! 支持的主要 API（`pm` 与别名 `apt` 等价）：
//! - `pm.variables.get/set/unset/has/toObject`
//! - `pm.environment.get/set/unset/has`
//! - `pm.globals.get/set/unset/has`
//! - `pm.request.method/url/headers.add/upsert/remove/get/body`
//! - `pm.response.code/status/responseTime/responseSize/text()/json()/headers.get()/to.have.status()`
//! - `pm.test(name, fn)`、`pm.expect(value).to...`（chai 风格断言）
//! - `console.log/info/warn/error`

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use boa_engine::{Context, Source};
use serde::{Deserialize, Serialize};

use crate::model::{HttpResponsePayload, KeyValue, TestResult};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScriptOutcome {
    /// 脚本执行后完整的变量视图（合并了脚本里的 set）。
    #[serde(default)]
    pub vars: HashMap<String, String>,
    #[serde(default)]
    pub environment_set: HashMap<String, String>,
    #[serde(default)]
    pub environment_unset: Vec<String>,
    #[serde(default)]
    pub globals_set: HashMap<String, String>,
    #[serde(default)]
    pub globals_unset: Vec<String>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub tests: Vec<TestResult>,
    #[serde(default)]
    pub logs: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Serialize)]
struct ScriptRequest<'a> {
    method: &'a str,
    url: &'a str,
    headers: Vec<(String, String)>,
    body: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScriptResponse<'a> {
    code: u16,
    status: &'a str,
    headers: Vec<(String, String)>,
    body: &'a str,
    response_time: u64,
    response_size: u64,
}

#[derive(Serialize)]
struct ScriptInput<'a> {
    vars: HashMap<String, String>,
    request: ScriptRequest<'a>,
    response: Option<ScriptResponse<'a>>,
}

const PRELUDE: &str = r##"
var __pm_input = __PM_INPUT__;
var __pm_state = {
  vars: {},
  environment: {},
  environment_unset: [],
  globals: {},
  globals_unset: [],
  logs: [],
  tests: [],
  error: null,
  requestHeaders: [],
  requestUrl: __pm_input.request.url,
  requestMethod: __pm_input.request.method
};
(function () {
  for (var k in __pm_input.vars) {
    if (Object.prototype.hasOwnProperty.call(__pm_input.vars, k)) { __pm_state.vars[k] = __pm_input.vars[k]; }
  }
  for (var i = 0; i < __pm_input.request.headers.length; i++) {
    __pm_state.requestHeaders.push({ key: __pm_input.request.headers[i][0], value: __pm_input.request.headers[i][1], enabled: true });
  }
})();

function __pm_fmt(v) {
  if (v === undefined) return "undefined";
  if (v === null) return "null";
  if (typeof v === "string") return v;
  if (typeof v === "object") { try { return JSON.stringify(v); } catch (e) { return String(v); } }
  return String(v);
}

function __pm_deep_equal(a, b) {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") return false;
  var aArr = Object.prototype.toString.call(a) === "[object Array]";
  var bArr = Object.prototype.toString.call(b) === "[object Array]";
  if (aArr !== bArr) return false;
  if (aArr) {
    if (a.length !== b.length) return false;
    for (var i = 0; i < a.length; i++) { if (!__pm_deep_equal(a[i], b[i])) return false; }
    return true;
  }
  var ka = Object.keys(a), kb = Object.keys(b);
  if (ka.length !== kb.length) return false;
  for (var j = 0; j < ka.length; j++) {
    if (!Object.prototype.hasOwnProperty.call(b, ka[j])) return false;
    if (!__pm_deep_equal(a[ka[j]], b[ka[j]])) return false;
  }
  return true;
}

function __pm_expect(actual, negate) {
  function check(cond, msg) {
    if (negate ? cond : !cond) throw new Error((negate ? "断言取反后失败: " : "") + msg);
  }
  var api = {};
  api.equal = function (v) { check(actual === v, __pm_fmt(actual) + " to equal " + __pm_fmt(v)); return api; };
  api.eql = function (v) { check(__pm_deep_equal(actual, v), __pm_fmt(actual) + " to deeply equal " + __pm_fmt(v)); return api; };
  api.include = function (v) {
    var ok = false;
    if (typeof actual === "string") { ok = actual.indexOf(String(v)) >= 0; }
    else if (Object.prototype.toString.call(actual) === "[object Array]") {
      for (var i = 0; i < actual.length; i++) { if (__pm_deep_equal(actual[i], v)) ok = true; }
    } else if (actual && typeof actual === "object") {
      if (v && typeof v === "object") { ok = Object.keys(v).every(function (k) { return __pm_deep_equal(actual[k], v[k]); }); }
      else { ok = (v in actual); }
    }
    check(ok, __pm_fmt(actual) + " to include " + __pm_fmt(v));
    return api;
  };
  api.contain = api.include;
  api.contains = api.include;
  api.includes = api.include;
  api.property = function (k, v) {
    var has = actual !== null && actual !== undefined && typeof actual === "object" && (k in actual);
    check(has, __pm_fmt(actual) + " to have property " + k);
    if (arguments.length > 1 && has) { check(__pm_deep_equal(actual[k], v), "property " + k + " to equal " + __pm_fmt(v)); }
    return api;
  };
  api.lengthOf = function (n) {
    var len = (actual === null || actual === undefined) ? undefined : actual.length;
    check(len === n, __pm_fmt(actual) + " to have length " + n);
    return api;
  };
  api.match = function (re) { check(re.test(String(actual)), __pm_fmt(actual) + " to match " + re); return api; };
  api.above = function (n) { check(typeof actual === "number" && actual > n, __pm_fmt(actual) + " to be above " + n); return api; };
  api.greaterThan = api.above;
  api.below = function (n) { check(typeof actual === "number" && actual < n, __pm_fmt(actual) + " to be below " + n); return api; };
  api.lessThan = api.below;
  api.least = function (n) { check(typeof actual === "number" && actual >= n, __pm_fmt(actual) + " to be at least " + n); return api; };
  api.most = function (n) { check(typeof actual === "number" && actual <= n, __pm_fmt(actual) + " to be at most " + n); return api; };
  api.a = function (t) {
    var actualType = Object.prototype.toString.call(actual) === "[object Array]" ? "array" : (actual === null ? "null" : typeof actual);
    check(actualType === String(t).toLowerCase(), __pm_fmt(actual) + " to be a " + t);
    return api;
  };
  api.an = api.a;
  api.oneOf = function (list) { check(list.indexOf(actual) >= 0, __pm_fmt(actual) + " to be one of " + __pm_fmt(list)); return api; };
  api.to = api; api.be = api; api.have = api; api.that = api; api.which = api; api.and = api; api.deep = api;
  api.eq = api.equal;
  api.equals = api.equal;
  api.length = api.lengthOf;
  api.within = function (a, b) { check(typeof actual === "number" && actual >= a && actual <= b, __pm_fmt(actual) + " to be within " + a + ".." + b); return api; };
  Object.defineProperty(api, "not", { get: function () { return __pm_expect(actual, !negate); } });
  Object.defineProperty(api, "true", { get: function () { check(actual === true, __pm_fmt(actual) + " to be true"); return api; } });
  Object.defineProperty(api, "false", { get: function () { check(actual === false, __pm_fmt(actual) + " to be false"); return api; } });
  Object.defineProperty(api, "null", { get: function () { check(actual === null, __pm_fmt(actual) + " to be null"); return api; } });
  Object.defineProperty(api, "undefined", { get: function () { check(actual === undefined, __pm_fmt(actual) + " to be undefined"); return api; } });
  Object.defineProperty(api, "ok", { get: function () { check(!!actual, __pm_fmt(actual) + " to be truthy"); return api; } });
  Object.defineProperty(api, "empty", { get: function () {
    var isEmpty = false;
    if (typeof actual === "string" || Object.prototype.toString.call(actual) === "[object Array]") { isEmpty = actual.length === 0; }
    else if (actual && typeof actual === "object") { isEmpty = Object.keys(actual).length === 0; }
    check(isEmpty, __pm_fmt(actual) + " to be empty");
    return api;
  } });
  return api;
}

function __pm_make_headers(list) {
  return {
    add: function (a, b) {
      var k = (a && typeof a === "object") ? a.key : a;
      var v = (a && typeof a === "object") ? a.value : b;
      list.push({ key: String(k), value: String(v), enabled: true });
    },
    upsert: function (a, b) {
      var k = (a && typeof a === "object") ? a.key : a;
      var v = (a && typeof a === "object") ? a.value : b;
      for (var i = 0; i < list.length; i++) {
        if (String(list[i].key).toLowerCase() === String(k).toLowerCase()) { list[i].value = String(v); list[i].enabled = true; return; }
      }
      list.push({ key: String(k), value: String(v), enabled: true });
    },
    remove: function (key) {
      for (var i = list.length - 1; i >= 0; i--) {
        if (String(list[i].key).toLowerCase() === String(key).toLowerCase()) { list.splice(i, 1); }
      }
      return true;
    },
    get: function (key) {
      for (var i = 0; i < list.length; i++) {
        if (list[i].enabled && String(list[i].key).toLowerCase() === String(key).toLowerCase()) { return list[i].value; }
      }
      return undefined;
    }
  };
}

var __pm_resp_headers = (__pm_input.response && __pm_input.response.headers) ? __pm_input.response.headers : [];
function __pm_resp_text() { return (__pm_input.response && __pm_input.response.body) ? __pm_input.response.body : ""; }
function __pm_resp_json() { return JSON.parse(__pm_resp_text()); }
function __pm_resp_header_get(name) {
  for (var i = 0; i < __pm_resp_headers.length; i++) {
    if (String(__pm_resp_headers[i][0]).toLowerCase() === String(name).toLowerCase()) { return __pm_resp_headers[i][1]; }
  }
  return undefined;
}

var __pm_response = {
  code: (__pm_input.response ? __pm_input.response.code : 0),
  status: (__pm_input.response ? __pm_input.response.status : ""),
  responseTime: (__pm_input.response ? __pm_input.response.responseTime : 0),
  responseSize: (__pm_input.response ? __pm_input.response.responseSize : 0),
  text: __pm_resp_text,
  json: __pm_resp_json,
  headers: { get: __pm_resp_header_get, toObject: function () { var o = {}; for (var i = 0; i < __pm_resp_headers.length; i++) { o[__pm_resp_headers[i][0]] = __pm_resp_headers[i][1]; } return o; } }
};
__pm_response.to = {
  have: {
    status: function (code) {
      if (__pm_response.code !== code) { throw new Error("期望状态码为 " + code + "，实际为 " + __pm_response.code); }
    }
  }
};

var __pm_console = {
  log: function () { var a = []; for (var i = 0; i < arguments.length; i++) { a.push(__pm_fmt(arguments[i])); } __pm_state.logs.push(a.join(" ")); },
  info: function () { __pm_console.log.apply(null, arguments); },
  warn: function () { var a = []; for (var i = 0; i < arguments.length; i++) { a.push(__pm_fmt(arguments[i])); } __pm_state.logs.push("[warn] " + a.join(" ")); },
  error: function () { var a = []; for (var i = 0; i < arguments.length; i++) { a.push(__pm_fmt(arguments[i])); } __pm_state.logs.push("[error] " + a.join(" ")); }
};

var __pm_request = {
  method: __pm_input.request.method,
  url: __pm_input.request.url,
  headers: __pm_make_headers(__pm_state.requestHeaders),
  body: __pm_input.request.body
};

var pm = {
  variables: {
    get: function (k) { return __pm_state.vars[k]; },
    set: function (k, v) { __pm_state.vars[String(k)] = String(v); },
    unset: function (k) { delete __pm_state.vars[String(k)]; },
    has: function (k) { return Object.prototype.hasOwnProperty.call(__pm_state.vars, k); },
    toObject: function () { var o = {}; for (var k in __pm_state.vars) { if (Object.prototype.hasOwnProperty.call(__pm_state.vars, k)) { o[k] = __pm_state.vars[k]; } } return o; }
  },
  environment: {
    get: function (k) { return __pm_state.environment[k] !== undefined ? __pm_state.environment[k] : __pm_state.vars[k]; },
    set: function (k, v) { __pm_state.environment[String(k)] = String(v); __pm_state.vars[String(k)] = String(v); },
    unset: function (k) { __pm_state.environment_unset.push(String(k)); delete __pm_state.vars[String(k)]; },
    has: function (k) { return __pm_state.environment[k] !== undefined; }
  },
  globals: {
    get: function (k) { return __pm_state.globals[k] !== undefined ? __pm_state.globals[k] : __pm_state.vars[k]; },
    set: function (k, v) { __pm_state.globals[String(k)] = String(v); __pm_state.vars[String(k)] = String(v); },
    unset: function (k) { __pm_state.globals_unset.push(String(k)); delete __pm_state.vars[String(k)]; },
    has: function (k) { return __pm_state.globals[k] !== undefined; }
  },
  request: __pm_request,
  response: __pm_response,
  expect: function (value) { return __pm_expect(value, false); },
  test: function (name, fn) {
    var entry = { name: String(name), passed: true, message: "" };
    __pm_state.tests.push(entry);
    try { fn(); } catch (e) { entry.passed = false; entry.message = String(e && e.message ? e.message : e); }
  }
};
var apt = pm;
var console = __pm_console;
"##;

fn build_program(script: &str, input_json: &str) -> String {
    let mut code = String::with_capacity(PRELUDE.len() + script.len() + 1024);
    code.push_str(PRELUDE.replace("__PM_INPUT__", input_json).as_str());
    code.push_str("\ntry {\n(function () {\n");
    code.push_str(script);
    code.push_str("\n})();\n} catch (e) {\n  __pm_state.error = String(e && e.message ? e.message : e);\n}\n");
    code.push_str(
        r#"
(function () {
  var envSet = {}, globSet = {};
  var k;
  for (k in __pm_state.environment) { if (Object.prototype.hasOwnProperty.call(__pm_state.environment, k)) { envSet[k] = __pm_state.environment[k]; } }
  for (k in __pm_state.globals) { if (Object.prototype.hasOwnProperty.call(__pm_state.globals, k)) { globSet[k] = __pm_state.globals[k]; } }
  return JSON.stringify({
    vars: __pm_state.vars,
    environment_set: envSet,
    environment_unset: __pm_state.environment_unset,
    globals_set: globSet,
    globals_unset: __pm_state.globals_unset,
    headers: __pm_state.requestHeaders,
    url: __pm_request.url,
    method: __pm_request.method,
    tests: __pm_state.tests,
    logs: __pm_state.logs,
    error: __pm_state.error
  });
})();
"#,
    );
    code
}

/// 单帧循环迭代上限，用于阻断 `while(true){}` 一类死循环把调用线程永久卡死。
/// Boa 0.22 没有中断/超时钩子（整个 crate 不存在 interrupt handler），只能用引擎自带的运行时限额；
/// 该限额按调用帧计数，递归由默认的 recursion_limit(512) 与栈上限兜底。
const SCRIPT_LOOP_ITERATION_LIMIT: u64 = 5_000_000;

/// 把 Boa 的限额错误翻译成用户可读的中文，其余错误保留原文。
fn describe_js_error(e: boa_engine::JsError) -> String {
    let raw = e.to_string();
    if raw.contains("maximum number of iteration loops") {
        format!("脚本执行超出循环上限（单次最多 {SCRIPT_LOOP_ITERATION_LIMIT} 次迭代）")
    } else if raw.contains("maximum number of recursive calls") || raw.contains("maximum stack size") {
        format!("脚本执行超出递归/调用栈上限：{raw}")
    } else {
        raw
    }
}

fn eval_js(code: &str) -> Result<String, String> {
    let mut context = Context::default();
    context.runtime_limits_mut().set_loop_iteration_limit(SCRIPT_LOOP_ITERATION_LIMIT);
    let value = context.eval(Source::from_bytes(code.as_bytes())).map_err(describe_js_error)?;
    let text = value.to_string(&mut context).map_err(describe_js_error)?;
    Ok(text.to_std_string_escaped())
}

/// 执行一段脚本。`script` 为空时返回默认结果（不报错）。
/// `vars` 是已经合并好的变量全集；`request` 是当前请求摘要；`response` 仅在 post 阶段传入。
pub fn run_script(
    script: &str,
    vars: &[KeyValue],
    method: &str,
    url: &str,
    headers: &[KeyValue],
    body: &str,
    response: Option<&HttpResponsePayload>,
) -> ScriptOutcome {
    let var_map: HashMap<String, String> = vars
        .iter()
        .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
        .map(|kv| (kv.key.trim().to_string(), kv.value.clone()))
        .collect();

    let input = ScriptInput {
        vars: var_map,
        request: ScriptRequest {
            method,
            url,
            headers: headers
                .iter()
                .filter(|kv| kv.enabled && !kv.key.trim().is_empty())
                .map(|kv| (kv.key.clone(), kv.value.clone()))
                .collect(),
            body,
        },
        response: response.map(|r| ScriptResponse {
            code: r.status,
            status: r.status_text.as_str(),
            headers: r.headers.iter().map(|h| (h.key.clone(), h.value.clone())).collect(),
            body: r.body.as_str(),
            response_time: r.duration_ms,
            response_size: r.size_bytes,
        }),
    };

    let Ok(input_json) = serde_json::to_string(&input) else {
        return ScriptOutcome { error: Some("构造脚本输入失败".into()), ..Default::default() };
    };

    let program = build_program(script, &input_json);
    match eval_js(&program) {
        Ok(json) => match serde_json::from_str::<ScriptOutcome>(&json) {
            Ok(outcome) => outcome,
            Err(e) => ScriptOutcome { error: Some(format!("脚本返回结果解析失败: {e}")), ..Default::default() },
        },
        Err(e) => ScriptOutcome { error: Some(format!("脚本执行失败: {e}")), ..Default::default() },
    }
}

/// 脚本子进程入口参数：父进程通过 stdin 传入一份 JSON。
#[derive(Debug, Serialize, Deserialize)]
pub struct ScriptJob {
    pub script: String,
    pub vars: Vec<KeyValue>,
    pub method: String,
    pub url: String,
    pub headers: Vec<KeyValue>,
    pub body: String,
    pub response: Option<HttpResponsePayload>,
}

/// 子进程超时上限：超过后由父进程 kill 并回收，内存与 CPU 随进程一起释放。
const SCRIPT_EXEC_TIMEOUT: Duration = Duration::from_secs(5);

/// 子进程入口标记参数，由 `main.rs` 在进入 Tauri 之前分流。
pub const SCRIPT_WORKER_ARG: &str = "--eval-script";

/// 子进程入口：从 stdin 读入 [`ScriptJob`]，在独立进程内执行脚本，把 [`ScriptOutcome`] 以 JSON 写到 stdout。
/// 不初始化 Tauri、不接触数据库与网络；脚本只能经管道回传结果，内存与死循环都被限制在该进程内。
pub fn run_script_worker() {
    let mut raw = String::new();
    let outcome = match std::io::stdin().read_to_string(&mut raw) {
        Ok(_) => match serde_json::from_str::<ScriptJob>(&raw) {
            Ok(job) => run_script(
                &job.script,
                &job.vars,
                &job.method,
                &job.url,
                &job.headers,
                &job.body,
                job.response.as_ref(),
            ),
            Err(e) => ScriptOutcome { error: Some(format!("脚本子进程参数解析失败: {e}")), ..Default::default() },
        },
        Err(e) => ScriptOutcome { error: Some(format!("脚本子进程读取参数失败: {e}")), ..Default::default() },
    };
    let text = serde_json::to_string(&outcome)
        .unwrap_or_else(|e| format!("{{\"error\":\"脚本结果序列化失败: {e}\"}}"));
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

/// 在独立子进程中执行脚本：父进程以 `current_exe --eval-script` 拉起子进程，经 stdin/stdout 管道传参取结果，
/// 超过 [`SCRIPT_EXEC_TIMEOUT`] 直接 kill 子进程并回收，循环死循环与内存炸弹都不会波及主进程。
/// lib 单测下 `current_exe` 是测试 harness，自有入口不可用，此时退回进程内执行（隔离行为由集成测试覆盖）。
pub fn run_script_isolated(
    script: &str,
    vars: &[KeyValue],
    method: &str,
    url: &str,
    headers: &[KeyValue],
    body: &str,
    response: Option<&HttpResponsePayload>,
) -> ScriptOutcome {
    if cfg!(test) {
        return run_script(script, vars, method, url, headers, body, response);
    }
    match std::env::current_exe() {
        Ok(exe) => run_script_with_worker(&exe, script, vars, method, url, headers, body, response),
        Err(e) => ScriptOutcome { error: Some(format!("定位脚本子进程失败: {e}")), ..Default::default() },
    }
}

/// 指定子进程可执行文件的隔离执行实现（`run_script_isolated` 传主程序自身，集成测试传主程序二进制路径）。
#[allow(clippy::too_many_arguments)]
pub fn run_script_with_worker(
    exe: &std::path::Path,
    script: &str,
    vars: &[KeyValue],
    method: &str,
    url: &str,
    headers: &[KeyValue],
    body: &str,
    response: Option<&HttpResponsePayload>,
) -> ScriptOutcome {
    let payload = match serde_json::to_vec(&ScriptJob {
        script: script.to_string(),
        vars: vars.to_vec(),
        method: method.to_string(),
        url: url.to_string(),
        headers: headers.to_vec(),
        body: body.to_string(),
        response: response.cloned(),
    }) {
        Ok(p) => p,
        Err(e) => return ScriptOutcome { error: Some(format!("构造脚本参数失败: {e}")), ..Default::default() },
    };
    let spawned = Command::new(exe)
        .arg(SCRIPT_WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => return ScriptOutcome { error: Some(format!("启动脚本子进程失败: {e}")), ..Default::default() },
    };
    let (Some(mut stdin), Some(mut stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill();
        let _ = child.wait();
        return ScriptOutcome { error: Some("脚本子进程管道创建失败".into()), ..Default::default() };
    };
    let child = Arc::new(Mutex::new(child));

    // 读写分两条线程，避免大输入写满管道时与子进程输出互相阻塞
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
        let _ = stdin.flush();
    });
    let (tx, rx) = mpsc::channel();
    let child_reader = Arc::clone(&child);
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        let _ = stderr.read_to_end(&mut err);
        let _ = child_reader.lock().map(|mut c| c.wait());
        let _ = tx.send((out, err));
    });

    let result = rx.recv_timeout(SCRIPT_EXEC_TIMEOUT);
    match result {
        Ok((out, err)) => {
            let _ = writer.join();
            let _ = reader.join();
            let stderr_text = String::from_utf8_lossy(&err).trim().to_string();
            match serde_json::from_slice::<ScriptOutcome>(&out) {
                Ok(outcome) => outcome,
                Err(e) if out.is_empty() => ScriptOutcome {
                    error: Some(if stderr_text.is_empty() {
                        format!("脚本子进程异常退出: {e}")
                    } else {
                        format!("脚本子进程异常退出: {e}（{stderr_text}）")
                    }),
                    ..Default::default()
                },
                Err(e) => ScriptOutcome { error: Some(format!("脚本子进程返回结果解析失败: {e}")), ..Default::default() },
            }
        }
        Err(_) => {
            if let Ok(mut c) = child.lock() {
                let _ = c.kill();
                let _ = c.wait();
            }
            let _ = writer.join();
            let _ = reader.join();
            ScriptOutcome {
                error: Some(format!("脚本执行超时（{} 秒），已终止脚本子进程", SCRIPT_EXEC_TIMEOUT.as_secs())),
                ..Default::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp() -> HttpResponsePayload {
        HttpResponsePayload {
            status: 200,
            status_text: "OK".into(),
            headers: vec![KeyValue::new("x-trace", "t-1")],
            body: r#"{"code":0,"data":{"token":"abc123","list":[1,2,3]}}"#.into(),
            duration_ms: 88,
            size_bytes: 48,
            truncated: false,
            content_kind: "json".into(),
            http_version: "HTTP/1.1".into(),
        }
    }

    #[test]
    fn post_script_extracts_token_and_runs_tests() {
        let script = r#"
            pm.test("状态码 200", function () { pm.response.to.have.status(200); });
            pm.test("业务 code 为 0", function () { pm.expect(pm.response.json().code).to.equal(0); });
            pm.test("token 非空", function () { pm.expect(pm.response.json().data.token).to.be.a("string").and.have.lengthOf(6); });
            pm.test("取反断言", function () { pm.expect(pm.response.json().code).to.not.equal(1); });
            pm.test("故意失败", function () { pm.expect(1).to.equal(2); });
            pm.environment.set("token", pm.response.json().data.token);
            pm.variables.set("done", "yes");
            console.log("token is", "abc123", { n: 1 });
        "#;
        let vars = vec![KeyValue::new("host", "http://localhost")];
        let out = run_script(script, &vars, "GET", "http://localhost/x", &[], "", Some(&resp()));
        assert!(out.error.is_none(), "脚本不应报错: {:?}", out.error);
        assert_eq!(out.environment_set.get("token").map(String::as_str), Some("abc123"));
        assert_eq!(out.vars.get("done").map(String::as_str), Some("yes"));
        assert_eq!(out.tests.len(), 5);
        assert!(out.tests[0].passed && out.tests[1].passed && out.tests[2].passed && out.tests[3].passed);
        assert!(!out.tests[4].passed, "故意失败的断言应为失败");
        assert_eq!(out.logs.len(), 1);
        assert!(out.logs[0].contains("token is abc123"));
    }

    #[test]
    fn pre_script_can_modify_headers_and_url() {
        let script = r#"
            pm.variables.set("trace", "t-9");
            pm.request.headers.upsert("X-Trace", "t-9");
            pm.request.headers.add("X-Extra", "1");
            pm.request.headers.remove("X-Remove");
            pm.environment.set("ts", "123");
            console.log("pre done");
        "#;
        let vars = vec![KeyValue::new("host", "http://localhost")];
        let headers = vec![KeyValue::new("X-Remove", "yes"), KeyValue::new("X-Keep", "k")];
        let out = run_script(script, &vars, "POST", "http://localhost/api", &headers, "{\"a\":1}", None);
        assert!(out.error.is_none(), "{:?}", out.error);
        assert_eq!(out.headers.len(), 3, "X-Remove 应被删除，X-Keep、X-Trace 与 X-Extra 共 3 项保留");
        assert!(out.headers.iter().any(|h| h.key == "X-Trace" && h.value == "t-9"));
        assert!(out.headers.iter().any(|h| h.key == "X-Keep" && h.value == "k"));
        assert!(out.headers.iter().any(|h| h.key == "X-Extra" && h.value == "1"));
        assert!(out.headers.iter().all(|h| h.key != "X-Remove"));
        assert_eq!(out.environment_set.get("ts").map(String::as_str), Some("123"));
        assert_eq!(out.vars.get("trace").map(String::as_str), Some("t-9"));
    }

    #[test]
    fn script_runtime_error_is_reported() {
        let out = run_script("throw new Error('boom');", &[], "GET", "http://x", &[], "", None);
        assert_eq!(out.error.as_deref(), Some("boom"));
    }

    #[test]
    fn syntax_error_is_reported() {
        let out = run_script("function (", &[], "GET", "http://x", &[], "", None);
        assert!(out.error.is_some());
    }

    /// 死循环必须在限额内被终止，不能挂住调用线程。
    fn assert_blocked_within_budget(script: &str, expected_hint: &str) {
        let started = std::time::Instant::now();
        let out = run_script(script, &[], "GET", "http://x", &[], "", None);
        let cost = started.elapsed();
        let error = out.error.unwrap_or_default();
        assert!(error.contains(expected_hint), "脚本 `{script}` 的错误应包含 `{expected_hint}`，实际: {error:?}");
        assert!(cost.as_secs() < 10, "脚本 `{script}` 应在限额内终止，实际耗时 {cost:?}");
    }

    #[test]
    fn infinite_while_loop_is_blocked() {
        assert_blocked_within_budget("while (true) {}", "循环上限");
        assert_blocked_within_budget("for (;;) {}", "循环上限");
        assert_blocked_within_budget("do {} while (true);", "循环上限");
    }

    #[test]
    fn infinite_loop_with_try_catch_is_blocked() {
        assert_blocked_within_budget("while (true) { try { while (true) {} } catch (e) {} }", "循环上限");
    }

    #[test]
    fn infinite_recursion_is_blocked() {
        assert_blocked_within_budget("function f() { return f(); } f();", "递归");
    }

    #[test]
    fn finite_loops_within_budget_still_work() {
        let out = run_script(
            "var sum = 0; for (var i = 0; i < 10000; i++) { sum += i; } pm.variables.set('sum', String(sum));",
            &[],
            "GET",
            "http://x",
            &[],
            "",
            None,
        );
        assert!(out.error.is_none(), "限额不应影响正常循环: {:?}", out.error);
        assert_eq!(out.vars.get("sum").map(String::as_str), Some("49995000"));
    }
}
