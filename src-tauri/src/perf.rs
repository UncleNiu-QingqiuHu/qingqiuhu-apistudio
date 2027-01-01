//! 压测执行：在 Rust 侧直接并发调用 HTTP 引擎，不写历史、不持久化环境变量。
//!
//! 统计口径与前端原有压测面板保持一致：
//! - 延迟取每个请求自身的墙钟耗时（`Instant`，毫秒 f64）
//! - 百分位：延迟升序排序后 `idx = min(len-1, max(0, ceil(p/100*len)-1))`
//! - 桶：`<=50`、`<=100`、`<=200`、`<=500`、`<=1000`、其余（固定 6 个）

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::http::{execute_scoped, EngineVars, HttpEngine};
use crate::model::{KeyValue, RequestSpec};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PerfStatusCount {
    pub status: u16,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PerfErrorCount {
    pub message: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PerfReport {
    pub total: usize,
    pub success: usize,
    pub failed: usize,
    pub elapsed_ms: u64,
    pub qps: f64,
    pub avg_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub statuses: Vec<PerfStatusCount>,
    /// 固定 6 个桶：0–50、50–100、100–200、200–500、500–1000、≥1000 ms（左边为 inclusive 上界）
    pub buckets: Vec<usize>,
    /// 出现最多的错误信息（最多 6 条，按次数降序）
    pub errors: Vec<PerfErrorCount>,
}

const BUCKET_COUNT: usize = 6;
const MAX_REPORTED_ERRORS: usize = 6;

/// 百分位：升序排序后的延迟数组，返回 f64 毫秒；空数组返回 0。
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let len = sorted.len() as f64;
    let raw = (p / 100.0 * len).ceil() - 1.0;
    let max_idx = sorted.len() as f64 - 1.0;
    let idx = if raw < 0.0 {
        0.0
    } else if raw > max_idx {
        max_idx
    } else {
        raw
    };
    sorted[idx as usize]
}

/// 纯统计函数：把样本 `(status, latency_ms, error_message)` 汇总为 `PerfReport`。
pub fn compute_report(samples: &[(u16, f64, String)], elapsed_ms: u64) -> PerfReport {
    let total = samples.len();
    let mut report = PerfReport { total, elapsed_ms, buckets: vec![0; BUCKET_COUNT], ..Default::default() };
    if total == 0 {
        return report;
    }

    let mut success = 0usize;
    let mut latencies: Vec<f64> = Vec::with_capacity(total);
    let mut status_counts: BTreeMap<u16, usize> = BTreeMap::new();
    let mut error_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut sum = 0.0f64;

    for (status, latency_ms, err) in samples {
        let latency = if latency_ms.is_finite() && *latency_ms >= 0.0 { *latency_ms } else { 0.0 };
        latencies.push(latency);
        sum += latency;

        // 网络错误 status 记 0 不计成功；有响应时 status < 400 计成功
        if *status != 0 && *status < 400 {
            success += 1;
        }
        *status_counts.entry(*status).or_insert(0) += 1;
        if !err.is_empty() {
            *error_counts.entry(err.clone()).or_insert(0) += 1;
        }

        let bucket = if latency <= 50.0 {
            0
        } else if latency <= 100.0 {
            1
        } else if latency <= 200.0 {
            2
        } else if latency <= 500.0 {
            3
        } else if latency <= 1000.0 {
            4
        } else {
            5
        };
        report.buckets[bucket] += 1;
    }

    report.success = success;
    report.failed = total - success;
    report.avg_ms = sum / total as f64;

    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    report.p50_ms = percentile(&latencies, 50.0);
    report.p95_ms = percentile(&latencies, 95.0);
    report.p99_ms = percentile(&latencies, 99.0);
    report.max_ms = *latencies.last().unwrap_or(&0.0);

    report.qps = if elapsed_ms > 0 {
        total as f64 / (elapsed_ms as f64 / 1000.0)
    } else {
        0.0
    };

    report.statuses = status_counts.into_iter().map(|(status, count)| PerfStatusCount { status, count }).collect();

    let mut errors: Vec<PerfErrorCount> =
        error_counts.into_iter().map(|(message, count)| PerfErrorCount { message, count }).collect();
    errors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.message.cmp(&b.message)));
    errors.truncate(MAX_REPORTED_ERRORS);
    report.errors = errors;

    report
}

/// 并发执行压测：直接调用 `crate::http::execute_scoped`（cookie_scope 传项目 id），不写历史、不持久化环境变量。
/// - `total` 次请求，`concurrency` 个并发（上限夹在 1..=total）
/// - 每次完成调用 `progress(done, total)`（若提供）
/// - `cancel` 置 true 后不再发起新请求，并尽快收集已完成结果返回（不取消在途请求）
/// - `success` 判定：网络错误不计成功；有响应时 `response.status < 400` 计成功
/// - 网络错误 status 记 0，错误信息取 `Err(String)` 文本
/// - 延迟用每个请求自身的墙钟耗时（`std::time::Instant`），单位毫秒（f64）
#[allow(clippy::too_many_arguments)]
pub async fn run(
    engine: HttpEngine,
    spec: RequestSpec,
    global_vars: Vec<KeyValue>,
    env_vars: Vec<KeyValue>,
    cookie_scope: Option<i64>,
    concurrency: usize,
    total: usize,
    cancel: Arc<AtomicBool>,
    progress: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>,
) -> PerfReport {
    let started = Instant::now();
    if total == 0 {
        return compute_report(&[], 0);
    }

    let concurrency = concurrency.max(1).min(total);
    let sem = Arc::new(Semaphore::new(concurrency));
    let done = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(total);

    for _ in 0..total {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let engine = engine.clone();
        let spec = spec.clone();
        let global_vars = global_vars.clone();
        let env_vars = env_vars.clone();
        let cancel = cancel.clone();
        let sem = sem.clone();
        let done = done.clone();
        let progress = progress.clone();

        handles.push(tokio::spawn(async move {
            let Ok(permit) = sem.acquire_owned().await else {
                return None;
            };
            if cancel.load(Ordering::SeqCst) {
                drop(permit);
                return None;
            }

            let t0 = Instant::now();
            let vars = EngineVars { global_vars: &global_vars, env_vars: &env_vars, runtime_vars: &[] };
            let sample = match execute_scoped(&engine, &spec, vars, cookie_scope).await {
                Ok(out) => {
                    let latency_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    (out.response.status, latency_ms, String::new())
                }
                Err(msg) => {
                    let latency_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    (0u16, latency_ms, msg)
                }
            };

            let finished = done.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(cb) = &progress {
                cb(finished, total);
            }
            drop(permit);
            Some(sample)
        }));
    }

    let mut samples: Vec<(u16, f64, String)> = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(Some(sample)) = handle.await {
            samples.push(sample);
        }
    }

    let elapsed_ms = started.elapsed().as_millis() as u64;
    compute_report(&samples, elapsed_ms)
}

// ---------------------------------------------------------------------------
// 运行中压测句柄：供前端通过 run_id 取消
// ---------------------------------------------------------------------------

static ACTIVE_RUNS: OnceLock<Mutex<HashMap<u64, Arc<AtomicBool>>>> = OnceLock::new();

fn active_runs() -> &'static Mutex<HashMap<u64, Arc<AtomicBool>>> {
    ACTIVE_RUNS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 登记一次压测并返回其取消标志；同一 run_id 重复登记会覆盖旧标志。
pub fn register_run(run_id: u64) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    active_runs().lock().unwrap_or_else(|e| e.into_inner()).insert(run_id, flag.clone());
    flag
}

/// 取消指定压测，返回是否找到。
pub fn cancel_run(run_id: u64) -> bool {
    let guard = active_runs().lock().unwrap_or_else(|e| e.into_inner());
    match guard.get(&run_id) {
        Some(flag) => {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// 压测结束后清理登记项。
pub fn unregister_run(run_id: u64) {
    active_runs().lock().unwrap_or_else(|e| e.into_inner()).remove(&run_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use crate::model::AppSettings;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn test_engine() -> HttpEngine {
        HttpEngine::new(&AppSettings::default()).unwrap()
    }

    /// 起一个本地 HTTP mock 服务，按路径返回固定状态码，共接收 `expected` 个连接。
    async fn spawn_mock_server(expected: usize) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for _ in 0..expected {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut raw: Vec<u8> = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        match sock.read(&mut buf).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => {
                                raw.extend_from_slice(&buf[..n]);
                                if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                            }
                        }
                    }
                    let first_line = String::from_utf8_lossy(&raw).lines().next().unwrap_or("").to_string();
                    let is_err = first_line.contains("/server-error");
                    let (status_line, body) = if is_err { ("HTTP/1.1 500 Internal Server Error", "err") } else { ("HTTP/1.1 200 OK", "ok") };
                    let resp = format!(
                        "{status_line}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.flush().await;
                });
            }
        });
        (addr, handle)
    }

    #[test]
    fn compute_report_percentiles_buckets_statuses_and_errors() {
        let sample = |status: u16, ms: f64, err: &str| (status, ms, err.to_string());
        let samples = vec![
            sample(200, 10.0, ""),
            sample(200, 50.0, ""), // 恰好落在 50ms 上界桶
            sample(404, 60.0, ""),
            sample(500, 150.0, ""),
            sample(0, 600.0, "connect refused"),
            sample(200, 1200.0, ""),
        ];
        let report = compute_report(&samples, 2000);

        assert_eq!(report.total, 6);
        assert_eq!(report.success, 3, "仅 200 计成功（404/500/网络错误均失败）");
        assert_eq!(report.failed, 3);
        assert_eq!(report.elapsed_ms, 2000);
        assert!((report.qps - 3.0).abs() < 1e-9, "qps = 6 / 2s: {}", report.qps);
        assert!((report.avg_ms - 345.0).abs() < 1e-9, "avg: {}", report.avg_ms);
        // 排序后: 10, 50, 60, 150, 600, 1200
        assert!((report.p50_ms - 60.0).abs() < 1e-9, "p50: {}", report.p50_ms);
        assert!((report.p95_ms - 1200.0).abs() < 1e-9, "p95: {}", report.p95_ms);
        assert!((report.p99_ms - 1200.0).abs() < 1e-9, "p99: {}", report.p99_ms);
        assert!((report.max_ms - 1200.0).abs() < 1e-9, "max: {}", report.max_ms);

        assert_eq!(report.buckets, vec![2, 1, 1, 0, 1, 1]);
        let statuses: Vec<(u16, usize)> = report.statuses.iter().map(|s| (s.status, s.count)).collect();
        assert_eq!(statuses, vec![(0, 1), (200, 3), (404, 1), (500, 1)]);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.errors[0].message, "connect refused");
        assert_eq!(report.errors[0].count, 1);
    }

    #[test]
    fn compute_report_empty_is_all_zero() {
        let report = compute_report(&[], 0);
        assert_eq!(report.total, 0);
        assert_eq!(report.success, 0);
        assert_eq!(report.failed, 0);
        assert_eq!(report.qps, 0.0);
        assert_eq!(report.avg_ms, 0.0);
        assert_eq!(report.p50_ms, 0.0);
        assert_eq!(report.p95_ms, 0.0);
        assert_eq!(report.p99_ms, 0.0);
        assert_eq!(report.max_ms, 0.0);
        assert!(report.statuses.is_empty());
        assert!(report.errors.is_empty());
        assert_eq!(report.buckets, vec![0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn compute_report_bucket_boundaries_and_error_ordering() {
        // 边界：恰好 100/200/500/1000 落在较小桶；略大于 1000 落最后一桶
        let s = |ms: f64| (200u16, ms, String::new());
        let report = compute_report(&[s(100.0), s(200.0), s(500.0), s(1000.0), s(1000.1)], 1000);
        assert_eq!(report.buckets, vec![0, 1, 1, 1, 1, 1]);
        assert_eq!(report.total, 5);
        assert_eq!(report.success, 5);
        assert_eq!(report.failed, 0);

        // 错误统计：按次数降序取前 6；同次数按 message 字典序
        let mut samples: Vec<(u16, f64, String)> = Vec::new();
        for i in 0..7u8 {
            let msg = format!("err-{i}");
            let repeat = if i == 0 { 4 } else { 1 };
            for _ in 0..repeat {
                samples.push((0, 1.0, msg.clone()));
            }
        }
        // 再加一个与 err-1 同次数的较大字典序消息验证稳定性
        samples.push((0, 1.0, "err-zz".to_string()));
        let report = compute_report(&samples, 0);
        assert_eq!(report.errors.len(), 6, "最多返回 6 条错误");
        assert_eq!(report.errors[0].message, "err-0");
        assert_eq!(report.errors[0].count, 4);
        // 其余同次数错误按字典序 err-1, err-2, err-3, err-4, err-5（err-6 与 err-zz 被截断）
        let rest: Vec<&str> = report.errors[1..].iter().map(|e| e.message.as_str()).collect();
        assert_eq!(rest, vec!["err-1", "err-2", "err-3", "err-4", "err-5"]);
        assert_eq!(report.qps, 0.0, "elapsed_ms 为 0 时 qps 给 0");
        assert_eq!(report.total, samples.len());
        assert_eq!(report.success, 0);
    }

    #[tokio::test]
    async fn run_returns_immediately_when_cancelled() {
        let cancel = Arc::new(AtomicBool::new(true));
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_cb = calls.clone();
        let progress: Arc<dyn Fn(usize, usize) + Send + Sync> = Arc::new(move |_, _| {
            calls_cb.fetch_add(1, Ordering::SeqCst);
        });
        let spec = RequestSpec { method: "GET".into(), url: "http://127.0.0.1:1/never".into(), ..Default::default() };
        let report = run(
            test_engine(),
            spec,
            Vec::new(),
            Vec::new(),
            None,
            2,
            5,
            cancel,
            Some(progress),
        )
        .await;
        assert_eq!(report.total, 0, "已取消时不应发出任何请求");
        assert_eq!(report.success, 0);
        assert_eq!(report.failed, 0);
        assert!(report.statuses.is_empty());
        assert_eq!(report.buckets, vec![0; 6]);
        assert_eq!(calls.load(Ordering::SeqCst), 0, "未完成请求不应触发 progress");
    }

    #[tokio::test]
    async fn run_executes_requests_concurrently_and_reports_progress() {
        let (addr, server) = spawn_mock_server(10).await;
        let spec = RequestSpec { method: "GET".into(), url: format!("http://{addr}/ok"), ..Default::default() };
        let progress_log: Arc<Mutex<Vec<(usize, usize)>>> = Arc::new(Mutex::new(Vec::new()));
        let log_cb = progress_log.clone();
        let progress: Arc<dyn Fn(usize, usize) + Send + Sync> = Arc::new(move |done, total| {
            log_cb.lock().unwrap().push((done, total));
        });

        let report = run(
            test_engine(),
            spec,
            Vec::new(),
            Vec::new(),
            Some(1),
            2,
            10,
            Arc::new(AtomicBool::new(false)),
            Some(progress),
        )
        .await;
        server.await.unwrap();

        assert_eq!(report.total, 10);
        assert_eq!(report.success, 10, "全部 200 应计成功");
        assert_eq!(report.failed, 0);
        assert_eq!(report.statuses.len(), 1);
        assert_eq!((report.statuses[0].status, report.statuses[0].count), (200, 10));
        assert_eq!(report.buckets.iter().sum::<usize>(), 10);
        assert!(report.errors.is_empty(), "成功请求不产生错误: {:?}", report.errors);
        assert!(report.p50_ms >= 0.0 && report.p99_ms >= report.p50_ms);
        assert!(report.max_ms >= report.p50_ms);
        assert!(report.avg_ms >= 0.0);

        let log = progress_log.lock().unwrap().clone();
        assert_eq!(log.len(), 10, "每次完成都应回调 progress: {:?}", log);
        assert_eq!(log.last().copied(), Some((10, 10)));
        let mut dones: Vec<usize> = log.iter().map(|(d, _)| *d).collect();
        dones.sort_unstable();
        assert_eq!(dones, (1..=10).collect::<Vec<_>>());
        assert!(log.iter().all(|(_, t)| *t == 10));
    }

    #[tokio::test]
    async fn run_counts_failed_status_and_network_errors() {
        // 500 响应：status < 400 不成立，计失败但记录状态码
        let (addr, server) = spawn_mock_server(2).await;
        let spec = RequestSpec { method: "GET".into(), url: format!("http://{addr}/server-error"), ..Default::default() };
        let report = run(
            test_engine(),
            spec,
            Vec::new(),
            Vec::new(),
            None,
            4, // 并发大于 total 时应自动夹到 total，不应多打请求
            2,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .await;
        server.await.unwrap();
        assert_eq!(report.total, 2);
        assert_eq!(report.success, 0);
        assert_eq!(report.failed, 2);
        assert_eq!(report.statuses.len(), 1);
        assert_eq!((report.statuses[0].status, report.statuses[0].count), (500, 2));

        // 网络错误：绑定后立即释放端口，确保连接被拒
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead_addr = listener.local_addr().unwrap();
        drop(listener);
        let spec = RequestSpec { method: "GET".into(), url: format!("http://{dead_addr}/dead"), ..Default::default() };
        let report = run(
            test_engine(),
            spec,
            Vec::new(),
            Vec::new(),
            None,
            1,
            1,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .await;
        assert_eq!(report.total, 1);
        assert_eq!(report.success, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(report.statuses.len(), 1);
        assert_eq!((report.statuses[0].status, report.statuses[0].count), (0, 1));
        assert_eq!(report.errors.len(), 1, "网络错误应记录错误文本");
        assert!(!report.errors[0].message.is_empty());
        assert_eq!(report.errors[0].count, 1);
    }
}


