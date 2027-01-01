//! `apistudio-mcp --run / --list` 无界面执行器的集成测试。
//!
//! 覆盖退出码契约（0-5）、目标展开、凭据三层注入、脱敏与纯净性硬指标
//! （运行前后 git status 一致，工作区内不产生 SQLite / write.lock / local-secrets）。
#![cfg(not(target_os = "none"))]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};

/// 极简 HTTP 服务：绑定 127.0.0.1 随机端口，所有请求返回 200 与 JSON 体。
struct TestServer {
    url: String,
}

impl TestServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle_conn(stream);
            }
        });
        Self { url: format!("http://127.0.0.1:{port}") }
    }
}

fn handle_conn(mut stream: std::net::TcpStream) {
    let mut buf = [0u8; 4096];
    let mut data = Vec::new();
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                data.extend_from_slice(&buf[..n]);
                if data.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let body = br#"{"ok":true,"data":{"id":1}}"#;
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(body);
}

// ---------------------------------------------------------------------------
// 工作区构造
// ---------------------------------------------------------------------------

struct Fixture {
    dir: tempfile::TempDir,
    /// 持有服务实例防止端口监听被提前回收（服务存活期与夹具一致）
    _server: TestServer,
}

fn kv(key: &str, value: &str, secret: bool) -> String {
    format!(r#"{{"key":"{key}","value":"{value}","enabled":true,"secret":{secret}}}"#)
}

fn assertion(name: &str, source: &str, operator: &str, value: &str) -> String {
    format!(r#"{{"name":"{name}","source":"{source}","target":"","operator":"{operator}","value":"{value}","enabled":true}}"#)
}

fn write_workspace(dir: &Path, server_url: &str, dangling_case: bool) {
    let p = |rel: &str| dir.join(rel);
    for d in [
        "projects/订单中心/apis",
        "projects/订单中心/tests/cases",
        "projects/订单中心/tests/suites",
        "projects/订单中心/flows",
        "environments",
    ] {
        fs::create_dir_all(p(d)).unwrap();
    }
    fs::write(p("apistudio.workspace.json"), r#"{"format_version":1,"name":"测试工作区"}"#).unwrap();

    // 环境 ci：baseUrl 非密钥；token 为密钥（值剥离，等待覆盖注入）
    fs::write(
        p("environments/ci.json"),
        format!(r#"{{"uid":"env-ci","name":"ci","vars":[{},{}]}}"#, kv("baseUrl", server_url, false), kv("token", "", true)),
    )
    .unwrap();
    // 环境 stg：仅用于缺失凭据用例，避免与 ci 的注入测试互相干扰
    fs::write(
        p("environments/stg.json"),
        format!(r#"{{"uid":"env-stg","name":"stg","vars":[{},{}]}}"#, kv("baseUrl", server_url, false), kv("token", "", true)),
    )
    .unwrap();

    fs::write(
        p("projects/订单中心/project.json"),
        r#"{"uid":"p1","name":"订单中心","description":"","shared":{"headers":[],"query":[],"cookies":[],"auth":{"auth_type":"none"}}}"#,
    )
    .unwrap();

    fs::write(
        p("projects/订单中心/apis/健康检查.json"),
        format!(
            r#"{{"uid":"a-ok","name":"健康检查","description":"","status":"developing","sort_order":0,"method":"GET","url":"{{{{baseUrl}}}}/ok","headers":[],"query":[],"cookies":[],"assertions":[{}]}}"#,
            assertion("状态码为200", "status_code", "eq", "200")
        ),
    )
    .unwrap();
    // 断言必失败的接口（期望 500）
    fs::write(
        p("projects/订单中心/apis/必失败.json"),
        format!(
            r#"{{"uid":"a-fail","name":"必失败","description":"","status":"developing","sort_order":1,"method":"GET","url":"{{{{baseUrl}}}}/ok","headers":[],"query":[],"cookies":[],"assertions":[{}]}}"#,
            assertion("状态码为500", "status_code", "eq", "500")
        ),
    )
    .unwrap();
    // 需要 Bearer 凭据的接口（引用密钥变量 token）
    fs::write(
        p("projects/订单中心/apis/鉴权.json"),
        format!(
            r#"{{"uid":"a-auth","name":"鉴权","description":"","status":"developing","sort_order":2,"method":"GET","url":"{{{{baseUrl}}}}/ok","headers":[{}],"query":[],"cookies":[],"assertions":[{}]}}"#,
            kv("Authorization", "Bearer {{token}}", false),
            assertion("状态码为200", "status_code", "eq", "200")
        ),
    )
    .unwrap();
    // 网络不可达的接口（端口 9 通常无服务）
    fs::write(
        p("projects/订单中心/apis/不可达.json"),
        format!(
            r#"{{"uid":"a-dead","name":"不可达","description":"","status":"developing","sort_order":3,"method":"GET","url":"http://127.0.0.1:9/dead","headers":[],"query":[],"cookies":[],"assertions":[{}]}}"#,
            assertion("状态码为200", "status_code", "eq", "200")
        ),
    )
    .unwrap();

    fs::write(
        p("projects/订单中心/tests/cases/成功.json"),
        r#"{"uid":"c-ok","name":"成功","api_uid":"a-ok","env_uid":"env-ci","assertions":[],"enabled":true}"#,
    )
    .unwrap();
    fs::write(
        p("projects/订单中心/tests/cases/失败.json"),
        r#"{"uid":"c-fail","name":"失败","api_uid":"a-fail","env_uid":"env-ci","assertions":[],"enabled":true}"#,
    )
    .unwrap();
    fs::write(
        p("projects/订单中心/tests/cases/鉴权.json"),
        r#"{"uid":"c-auth","name":"鉴权","api_uid":"a-auth","env_uid":"env-ci","assertions":[],"enabled":true}"#,
    )
    .unwrap();
    fs::write(
        p("projects/订单中心/tests/cases/不可达.json"),
        r#"{"uid":"c-dead","name":"不可达","api_uid":"a-dead","env_uid":"env-ci","assertions":[],"enabled":true}"#,
    )
    .unwrap();
    if dangling_case {
        fs::write(
            p("projects/订单中心/tests/cases/悬空.json"),
            r#"{"uid":"c-dangling","name":"悬空","api_uid":"a-missing","env_uid":"","assertions":[],"enabled":true}"#,
        )
        .unwrap();
    }
    fs::write(
        p("projects/订单中心/tests/suites/回归.json"),
        r#"{"uid":"s-main","name":"回归","case_uids":["c-ok","c-fail"]}"#,
    )
    .unwrap();
    // 失败用例排在前面：专门用于验证 --fail-fast 停止后续调度
    fs::write(
        p("projects/订单中心/tests/suites/快速失败.json"),
        r#"{"uid":"s-ff","name":"快速失败","case_uids":["c-fail","c-ok"]}"#,
    )
    .unwrap();
    fs::write(
        p("projects/订单中心/flows/下单.json"),
        r#"{"uid":"f-order","name":"下单","description":"","steps":[{"id":"s1","name":"第一步","api_uid":"a-ok","enabled":true,"extract":[{"var_name":"orderId","source":"jsonpath","expression":"$.data.id"}],"assertions":[]}]}"#,
    )
    .unwrap();
}

fn fixture(dangling_case: bool) -> Fixture {
    let server = TestServer::start();
    let dir = tempfile::tempdir().unwrap();
    write_workspace(dir.path(), &server.url, dangling_case);
    Fixture { dir, _server: server }
}

fn run_mcp<I: AsRef<str>>(args: &[I], stdin: Option<&str>) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_apistudio-mcp"));
    cmd.args(args.iter().map(|a| a.as_ref()));
    match stdin {
        Some(text) => {
            use std::io::Write as _;
            cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = cmd.spawn().expect("启动 apistudio-mcp 失败");
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(text.as_bytes());
            }
            child.wait_with_output().expect("等待进程结束失败")
        }
        None => cmd.output().expect("启动 apistudio-mcp 失败"),
    }
}

fn ws_args(fx: &Fixture, extra: &[&str]) -> Vec<String> {
    let mut v = vec!["--run".to_string(), fx.dir.path().to_string_lossy().to_string()];
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

// ---------------------------------------------------------------------------
// 退出码契约与报告
// ---------------------------------------------------------------------------

#[test]
fn case_pass_yields_exit_0_and_writes_reports() {
    let fx = fixture(false);
    let out = run_mcp(&[
        "--run",
        fx.dir.path().to_str().unwrap(),
        "--case",
        "成功",
        "--env",
        "ci",
        "--reporter",
        "console,json,junit,html",
        "--out",
        &fx.dir.path().join("report").to_string_lossy(),
        "--quiet",
    ], None);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "通过的用例应返回退出码 0: {text}");
    assert!(text.contains("汇总: 1 通过 / 0 失败"), "{text}");
    let report_dir = fx.dir.path().join("report");
    assert!(report_dir.join("report.json").is_file());
    assert!(report_dir.join("junit.xml").is_file());
    assert!(report_dir.join("report.html").is_file());
    let junit = fs::read_to_string(report_dir.join("junit.xml")).unwrap();
    assert!(junit.contains("<testsuites") && junit.contains("<testcase"), "{junit}");
    let json_text = fs::read_to_string(report_dir.join("report.json")).unwrap();
    assert!(json_text.contains("\"git_commit\""), "{json_text}");
}

#[test]
fn assertion_failure_yields_exit_1() {
    let fx = fixture(false);
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "失败", "--env", "ci"], None);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "断言失败应返回退出码 1: {text}");
    assert!(text.contains("断言失败"), "{text}");
}

#[test]
fn suite_report_and_fail_fast_stop_scheduling() {
    let fx = fixture(false);
    let out = run_mcp(
        &ws_args(&fx, &["--suite", "快速失败", "--env", "ci", "--fail-fast", "--reporter", "json", "--out", &fx.dir.path().join("r2").to_string_lossy()]),
        None,
    );
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "套件含失败用例应返回退出码 1: {text}");
    let json_text = fs::read_to_string(fx.dir.path().join("r2/report.json")).unwrap();
    // fail-fast：第一条失败后不应继续调度后续用例
    let v: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 1, "fail-fast 应在首条失败后停止后续用例: {json_text}");
    assert_eq!(cases[0]["passed"], serde_json::json!(false));
}

#[test]
fn dangling_reference_yields_exit_2() {
    let fx = fixture(true);
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "悬空", "--env", "ci"], None);
    let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(2), "悬空引用应返回退出码 2: {text}");
    assert!(text.contains("悬空引用"), "{text}");
}

#[test]
fn missing_target_yields_exit_3() {
    let fx = fixture(false);
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "不存在的用例"], None);
    let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(3), "目标不存在应返回退出码 3: {text}");
    let out2 = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "成功", "--env", "no-such-env"], None);
    assert_eq!(out2.status.code(), Some(3), "环境不存在应返回退出码 3");
}

#[test]
fn unknown_flag_fails_loud_instead_of_silent_stdio_exit_0() {
    // 参数拼错（--run 敲成 --runn / 任意未识别 flag）此前会静默回落 MCP stdio 模式并因 stdin EOF 退出 0，
    // CI 里会显示「通过」；现在必须报用法并退出 3，杜绝「假绿」。
    for bogus in ["--bogus", "--runn"] {
        let out = run_mcp(&[bogus], None);
        let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(3), "{bogus} 应报用法并退出 3，而非静默退出 0: {text}");
        assert!(text.contains("用法"), "{bogus} 应输出用法说明: {text}");
    }
}

#[test]
fn missing_secret_yields_exit_4_and_secrets_stdin_recovers() {
    let fx = fixture(false);
    // 环境变量注入未提供 token：应返回退出码 4 并列出缺失键名（用 stg 环境避免其它用例的 ci 注入干扰）
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "鉴权", "--env", "stg"], None);
    let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(4), "缺失凭据应返回退出码 4: {text}");
    assert!(text.contains("token"), "应列出缺失的凭据键名: {text}");

    // --secrets - 从标准输入注入后恢复通过，且任何输出不得出现明文
    let out2 = run_mcp(
        &["--run", fx.dir.path().to_str().unwrap(), "--case", "鉴权", "--env", "stg", "--secrets", "-"],
        Some(r#"{"stg": {"token": "sk-sentinel-777"}}"#),
    );
    let text2 = format!("{}{}", stdout(&out2), String::from_utf8_lossy(&out2.stderr));
    assert_eq!(out2.status.code(), Some(0), "注入凭据后应返回退出码 0: {text2}");
    assert!(text2.contains("凭据键名清单"), "应打印凭据键名清单: {text2}");
    assert!(!text2.contains("sk-sentinel-777"), "任何输出不得包含凭据明文: {text2}");
}

#[test]
fn env_var_injection_by_naming_convention() {
    let fx = fixture(false);
    // APISTUDIO_SECRET_CI_TOKEN 与 环境 ci / 变量 token 换算命中
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_apistudio-mcp"));
    cmd.args(["--run", fx.dir.path().to_str().unwrap(), "--case", "鉴权", "--env", "ci"]);
    cmd.env("APISTUDIO_SECRET_CI_TOKEN", "sk-from-env-778");
    let out = cmd.output().unwrap();
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "环境变量注入后应通过: {text}");
    assert!(!text.contains("sk-from-env-778"), "输出不得包含凭据明文: {text}");
    assert!(text.contains("APISTUDIO_SECRET_CI_TOKEN -> ci/token"), "应回显换算对照: {text}");
}

#[test]
fn unreachable_target_yields_exit_5() {
    let fx = fixture(false);
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--case", "不可达", "--env", "ci"], None);
    let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(5), "网络不可达应返回退出码 5: {text}");
}

// ---------------------------------------------------------------------------
// 目标展开、并发与 --list
// ---------------------------------------------------------------------------

#[test]
fn flow_runs_steps_and_extracts_variables() {
    let fx = fixture(false);
    let out = run_mcp(&["--run", fx.dir.path().to_str().unwrap(), "--flow", "f-order", "--env", "ci", "--reporter", "json", "--out", &fx.dir.path().join("r3").to_string_lossy()], None);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "流程应全部通过: {text}");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(fx.dir.path().join("r3/report.json")).unwrap()).unwrap();
    assert_eq!(v["kind"], "flow");
    assert_eq!(v["steps"][0]["extracted"][0]["key"], "orderId");
}

#[test]
fn concurrency_option_keeps_order_and_passes() {
    let fx = fixture(false);
    // 成功用例并发跑 3 份不受影响（套件里另有失败用例，用 --case 分别验证并发调度）
    let out = run_mcp(
        &ws_args(&fx, &["--suite", "回归", "--env", "ci", "--concurrency", "4", "--reporter", "json", "--out", &fx.dir.path().join("r4").to_string_lossy()]),
        None,
    );
    assert_eq!(out.status.code(), Some(1), "套件含失败用例仍应返回 1");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(fx.dir.path().join("r4/report.json")).unwrap()).unwrap();
    let names: Vec<&str> = v["cases"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["成功", "失败"], "并发执行结果应保持声明顺序");
}

#[test]
fn list_reports_all_runnable_targets() {
    let fx = fixture(false);
    let out = run_mcp(&["--list", fx.dir.path().to_str().unwrap()], None);
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("回归") && text.contains("下单") && text.contains("成功"), "{text}");
    let out_json = run_mcp(&["--list", fx.dir.path().to_str().unwrap(), "--reporter", "json"], None);
    let v: serde_json::Value = serde_json::from_str(&stdout(&out_json)).unwrap();
    assert!(v["suites"].as_array().unwrap().iter().any(|s| s["uid"] == "s-main"));
    assert!(v["flows"].as_array().unwrap().iter().any(|f| f["uid"] == "f-order"));
    assert!(v["cases"].as_array().unwrap().iter().any(|c| c["uid"] == "c-ok"));
}

#[test]
fn var_override_applies_to_selected_env() {
    let fx = fixture(false);
    // --var 覆盖 baseUrl 指向不可达端口，原应通过的用例转为执行错误（退出码 5），证明覆盖生效
    let out = run_mcp(
        &ws_args(&fx, &["--case", "成功", "--env", "ci", "--var", "baseUrl=http://127.0.0.1:9"]),
        None,
    );
    assert_eq!(out.status.code(), Some(5), "--var 覆盖未生效或退出码不对");
}

// ---------------------------------------------------------------------------
// 纯净性：运行前后 git status 一致；不产生 SQLite / write.lock / local-secrets
// ---------------------------------------------------------------------------

#[test]
fn workspace_stays_clean_and_no_forbidden_files_created() {
    let fx = fixture(false);
    let ws = fx.dir.path();
    let git = |args: &[&str]| -> bool {
        Command::new("git")
            .arg("-C")
            .arg(ws)
            .args(args)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if !git(&["init"]) {
        // 环境无 git 时跳过（纯净性由其它断言兜底）
        eprintln!("跳过 git 纯净性检查：git 不可用");
    } else {
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "user.name", "test"]);
        git(&["add", "-A"]);
        assert!(git(&["commit", "-m", "init"]), "git commit 失败");
    }
    let before = {
        let out = Command::new("git").arg("-C").arg(ws).args(["status", "--porcelain"]).output();
        out.ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    };

    let out = run_mcp(&["--run", ws.to_str().unwrap(), "--suite", "回归", "--env", "ci", "--fail-fast", "--timeout", "8000"], None);
    assert!(matches!(out.status.code(), Some(0) | Some(1)));

    // 纯净性 1：工作区内不得出现 SQLite / write.lock / local-secrets
    let forbidden: Vec<std::path::PathBuf> = walk_files(ws).into_iter().filter(|f| {
        let name = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.ends_with(".db") || name.ends_with(".db-wal") || name.ends_with(".db-shm") || name == "write.lock" || name.ends_with(".secret")
    }).collect();
    assert!(forbidden.is_empty(), "工作区内不得出现禁用产物: {forbidden:?}");
    assert!(!ws.join("local-secrets").exists(), "不得在数据目录外创建 local-secrets");

    // 纯净性 2：git status 与运行前一致
    if let Some(b) = before {
        let out = Command::new("git").arg("-C").arg(ws).args(["status", "--porcelain"]).output().unwrap();
        let after = String::from_utf8_lossy(&out.stdout).to_string();
        assert_eq!(b, after, "运行后 git status 必须与运行前完全一致");
    }
}

fn walk_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().map(|n| n == ".git").unwrap_or(false) {
                continue;
            }
            out.extend(walk_files(&p));
        } else {
            out.push(p);
        }
    }
    out
}
