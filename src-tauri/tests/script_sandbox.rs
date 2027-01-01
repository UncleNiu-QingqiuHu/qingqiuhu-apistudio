//! 脚本沙箱子进程隔离的端到端测试：真实拉起主程序 `--eval-script` 入口，
//! 验证正常脚本往返、循环限额、以及绕过循环限额的耗时脚本被父进程超时 kill。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use qingqiuhu_apistudio_lib::model::{HttpResponsePayload, KeyValue};
use qingqiuhu_apistudio_lib::script::{run_script_with_worker, ScriptOutcome};

fn worker_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_qingqiuhu-apistudio"))
}

fn resp() -> HttpResponsePayload {
    HttpResponsePayload {
        status: 200,
        status_text: "OK".into(),
        headers: vec![KeyValue::new("x-trace", "t-1")],
        body: r#"{"code":0,"data":{"token":"abc123"}}"#.into(),
        duration_ms: 12,
        size_bytes: 30,
        truncated: false,
        content_kind: "json".into(),
        http_version: "HTTP/1.1".into(),
    }
}

#[test]
fn normal_script_roundtrips_through_worker() {
    let script = r#"
        pm.test("状态码 200", function () { pm.expect(pm.response.code).to.equal(200); });
        pm.environment.set("token", pm.response.json().data.token);
        console.log("worker ok");
    "#;
    let out = run_script_with_worker(&worker_exe(), script, &[], "GET", "http://localhost/x", &[], "", Some(&resp()));
    assert!(out.error.is_none(), "正常脚本不应报错: {:?}", out.error);
    assert_eq!(out.environment_set.get("token").map(String::as_str), Some("abc123"));
    assert_eq!(out.tests.len(), 1);
    assert!(out.tests[0].passed);
    assert_eq!(out.logs, vec!["worker ok".to_string()]);
}

#[test]
fn infinite_loop_is_blocked_before_timeout() {
    let started = Instant::now();
    let out = run_script_with_worker(&worker_exe(), "while (true) {}", &[], "GET", "http://x", &[], "", None);
    let cost = started.elapsed();
    let error = out.error.unwrap_or_default();
    assert!(error.contains("循环上限"), "应由循环限额拦下，实际: {error}");
    assert!(cost < Duration::from_secs(5), "循环限额应在超时之前生效，实际耗时 {cost:?}");
}

#[test]
fn cpu_heavy_script_is_killed_by_parent_timeout() {
    // 循环次数 100 万低于 500 万循环限额、内存占用只有几十 KB，但反复对 1 万字符做大小写转换足以超过 5 秒
    let script = r#"var s = "x".repeat(10000); for (var i = 0; i < 1000000; i++) { s = s.toUpperCase(); }"#;
    let started = Instant::now();
    let out = run_script_with_worker(&worker_exe(), script, &[], "GET", "http://x", &[], "", None);
    let cost = started.elapsed();
    let error = out.error.unwrap_or_default();
    assert!(error.contains("超时"), "应由父进程超时终止，实际: {error}");
    assert!(cost >= Duration::from_secs(4), "超时应接近 5 秒生效，实际耗时 {cost:?}");
    assert!(cost < Duration::from_secs(15), "超时后应立即返回，实际耗时 {cost:?}");
}

#[test]
fn malformed_worker_frame_exits_without_output() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    // 非法帧：长度字段（"not-"）远超上限，worker 应立即退出且不产生任何输出
    let mut child = Command::new(worker_exe())
        .arg("--eval-script")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("拉起脚本子进程失败");
    child.stdin.take().unwrap().write_all(b"not-json").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.stdout.is_empty(),
        "非法帧不应产生输出: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );

    // 合法帧但负载不是 ScriptJob → worker 应回帧报告参数解析失败，随后因 EOF 退出
    let mut child = Command::new(worker_exe())
        .arg("--eval-script")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let payload = serde_json::to_vec(&serde_json::json!({ "not": "a job" })).unwrap();
    stdin.write_all(&(payload.len() as u32).to_le_bytes()).unwrap();
    stdin.write_all(&payload).unwrap();
    stdin.flush().unwrap();
    drop(stdin); // 关闭 stdin 触发 EOF，worker 处理完当前帧后退出
    let output = child.wait_with_output().unwrap();
    let out = &output.stdout;
    assert!(out.len() > 4, "应回传一帧结果，实际 {} 字节", out.len());
    let len = u32::from_le_bytes([out[0], out[1], out[2], out[3]]) as usize;
    assert_eq!(out.len(), 4 + len, "帧长度应与负载一致");
    let outcome: ScriptOutcome = serde_json::from_slice(&out[4..]).expect("worker 应输出合法 JSON");
    assert!(outcome.error.unwrap_or_default().contains("参数解析失败"));
}
