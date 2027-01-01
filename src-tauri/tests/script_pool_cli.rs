//! 脚本 worker 池集成测试：以主程序二进制为真实 worker，验证复用、并发、超时自愈与降级路径。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use qingqiuhu_apistudio_lib::model::KeyValue;
use qingqiuhu_apistudio_lib::script::ScriptJob;
use qingqiuhu_apistudio_lib::script_pool::{ScriptWorkerPool, run_one_shot};

/// 延迟对照（观测用，不做硬阈值断言避免 CI 环境抖动误报）：
/// 证明常驻池把脚本开销摊薄到每会话，压测 QPS 不再被进程启动吃掉。
#[test]
fn pool_reports_latency_vs_one_shot_baseline() {
    let exe = worker_exe();
    let script = "pm.variables.set('n', '1');";
    let payload = payload(script);
    let pool = ScriptWorkerPool::with_max(2);
    let n = 40;

    let started = Instant::now();
    for _ in 0..n {
        pool.run_job(&exe, &payload).unwrap();
    }
    let pool_per_job = started.elapsed().as_secs_f64() * 1000.0 / n as f64;

    let started = Instant::now();
    for _ in 0..n {
        run_one_shot(&exe, &payload).unwrap();
    }
    let oneshot_per_job = started.elapsed().as_secs_f64() * 1000.0 / n as f64;

    println!(
        "延迟对照（各 {n} 次 job）：池 {pool_per_job:.1}ms/job，一次性 spawn {oneshot_per_job:.1}ms/job，摊薄收益 {:.1}x",
        oneshot_per_job / pool_per_job
    );
    assert!(oneshot_per_job > pool_per_job, "池路径必须快于一次性 spawn（池 {pool_per_job:.1}ms vs 一次性 {oneshot_per_job:.1}ms）");
}

fn worker_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_qingqiuhu-apistudio"))
}

fn payload(script: &str) -> Vec<u8> {
    serde_json::to_vec(&ScriptJob {
        script: script.into(),
        vars: vec![KeyValue::new("k", "v")],
        method: "GET".into(),
        url: "http://localhost/x".into(),
        headers: vec![],
        body: String::new(),
        response: None,
    })
    .unwrap()
}

#[test]
fn pool_reuses_one_worker_across_sequential_jobs() {
    let pool = ScriptWorkerPool::with_max(2);
    let exe = worker_exe();
    for i in 0..10 {
        let out = pool
            .run_job(&exe, &payload(&format!("pm.variables.set('n', '{i}');")))
            .expect("顺序 job 不应走降级路径");
        assert!(out.error.is_none(), "脚本不应报错: {:?}", out.error);
        assert_eq!(out.vars.get("n"), Some(&i.to_string()));
        assert_eq!(out.vars.get("k").map(String::as_str), Some("v"));
    }
    assert_eq!(pool.spawned_total(), 1, "10 次顺序 job 应全程复用同一个 worker");
}

#[test]
fn pool_serves_parallel_jobs_within_max() {
    let pool = Arc::new(ScriptWorkerPool::with_max(4));
    let exe = Arc::new(worker_exe());
    let handles: Vec<_> = (0..16)
        .map(|i| {
            let pool = Arc::clone(&pool);
            let exe = Arc::clone(&exe);
            std::thread::spawn(move || {
                let out = pool
                    .run_job(&exe, &payload(&format!("pm.variables.set('n', '{i}');")))
                    .expect("并发 job 不应走降级路径");
                assert!(out.error.is_none(), "脚本不应报错: {:?}", out.error);
                assert_eq!(out.vars.get("n"), Some(&i.to_string()), "变量结果不应串号");
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert!(
        pool.spawned_total() <= 4,
        "16 个并发 job 应最多复用 4 个 worker，实际 spawn 了 {} 个",
        pool.spawned_total()
    );
}

#[test]
fn pool_recovers_after_timeout_kill() {
    let pool = ScriptWorkerPool::with_max(2);
    let exe = worker_exe();
    // CPU 密集型脚本：循环次数低于引擎循环限额，但耗时超过父进程 5 秒墙钟超时
    let heavy = r#"var s = "x".repeat(10000); for (var i = 0; i < 1000000; i++) { s = s.toUpperCase(); }"#;
    let started = Instant::now();
    let out = pool.run_job(&exe, &payload(heavy)).expect("超时属于终态，不应走降级路径");
    let cost = started.elapsed();
    assert!(out.error.as_deref().unwrap_or_default().contains("超时"), "应由父进程超时终止: {:?}", out.error);
    assert!(cost >= Duration::from_secs(4) && cost < Duration::from_secs(15), "超时应接近 5 秒生效: {cost:?}");
    // 被 kill 的 worker 不会归还池，池应补位新 worker 并正常服务后续 job
    let out = pool.run_job(&exe, &payload("pm.variables.set('n', 'ok');")).expect("恢复后的 job 不应走降级路径");
    assert!(out.error.is_none(), "{:?}", out.error);
    assert_eq!(out.vars.get("n").map(String::as_str), Some("ok"));
    assert_eq!(pool.spawned_total(), 2, "超时 kill 后应补位恰好一个新 worker");
}

#[test]
fn bad_exe_reports_spawn_failure_via_one_shot() {
    let bad = PathBuf::from("Z:/qingqiuhu-not-a-real-worker/missing.exe");
    let out = run_one_shot(&bad, &payload("pm.variables.set('n', '1');")).expect_err("坏 exe 应返回 Err");
    assert!(out.contains("启动脚本子进程失败"), "错误应说明启动失败: {out}");
}
