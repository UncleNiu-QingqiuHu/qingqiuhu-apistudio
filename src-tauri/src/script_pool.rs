//! 脚本 worker 池：常驻子进程复用，把隔离执行的开销从"每请求一个进程"摊薄到"每会话一个进程"。
//!
//! 隔离语义边界：
//! - 每个 job 在独立的 Boa `Context` 中执行（`run_script` 内部每次新建），上下文级隔离不变；
//! - 死循环由引擎循环限额先拦、父进程墙钟超时 kill 兜底，kill 只损失该 worker，池自动补位；
//! - worker 崩溃（EOF/管道断裂）由调用方降级一次性 spawn 重试；
//! - 按 job 数、空闲时长与池上限回收 worker，防止长会话内存缓慢增长与空闲占用。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::script::{ScriptOutcome, SCRIPT_EXEC_TIMEOUT, SCRIPT_WORKER_ARG, read_frame, write_frame};

/// 单 worker 服务的 job 数上限：达到后由父进程主动回收重建，防止长会话内存增长。
const JOBS_RETIRE: u64 = 2048;

/// 空闲回收阈值：超过该时长未接到 job 的 worker 在下次借用时被回收。
const IDLE_RETIRE: Duration = Duration::from_secs(60);

/// 池内允许挂起的空闲 worker 数上限：超过部分在归还时立即回收。
const MAX_IDLE: usize = 4;

/// reader 线程回传的单帧结果。
enum FrameMsg {
    Data(Vec<u8>),
    Broken,
}

enum RecvKind {
    Data(Vec<u8>),
    Broken,
    Timeout,
}

/// 与单个 worker 子进程的会话管道；同一会话同一时间只允许一个 job 在途。
struct WorkerSession {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr_buf: Arc<Mutex<Vec<u8>>>,
    rx: Receiver<FrameMsg>,
}

impl WorkerSession {
    fn spawn(exe: &Path) -> std::io::Result<Self> {
        let mut cmd = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .arg(SCRIPT_WORKER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdin = child.stdin.take();
        let mut stdout = child.stdout.take().ok_or_else(|| std::io::Error::other("缺少 stdout 管道"))?;
        let mut stderr = child.stderr.take().ok_or_else(|| std::io::Error::other("缺少 stderr 管道"))?;
        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let sb = Arc::clone(&stderr_buf);
        // stderr 只用于崩溃诊断（panic 文案），循环读取并限量保留，避免未读管道被写满阻塞
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                if kept.len() < 64 * 1024 {
                    kept.extend_from_slice(&chunk[..n]);
                }
            }
            if let Ok(mut slot) = sb.lock() {
                *slot = kept;
            }
        });
        let (tx, rx): (Sender<FrameMsg>, _) = channel();
        // reader 线程持续解析帧；worker 被 kill 后管道 EOF，回传 Broken 并退出
        std::thread::spawn(move || loop {
            match read_frame(&mut stdout) {
                Ok(Some(bytes)) => {
                    if tx.send(FrameMsg::Data(bytes)).is_err() {
                        return;
                    }
                }
                _ => {
                    let _ = tx.send(FrameMsg::Broken);
                    return;
                }
            }
        });
        Ok(Self { child, stdin, stderr_buf, rx })
    }

    fn write(&mut self, payload: &[u8]) -> std::io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("worker stdin 已关闭"))?;
        write_frame(stdin, payload)
    }

    fn recv(&self, timeout: Duration) -> RecvKind {
        match self.rx.recv_timeout(timeout) {
            Ok(FrameMsg::Data(bytes)) => RecvKind::Data(bytes),
            Ok(FrameMsg::Broken) | Err(RecvTimeoutError::Disconnected) => RecvKind::Broken,
            Err(RecvTimeoutError::Timeout) => RecvKind::Timeout,
        }
    }

    fn stderr_text(&self) -> String {
        self.stderr_buf.lock().map(|b| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default()
    }

    /// 立即终止并回收子进程（超时与回收路径统一走这里）。
    fn shutdown(&mut self) {
        self.stdin = None;
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

impl Drop for WorkerSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 一次往返的归宿：`Outcome` 为终态结果（含解析失败归一为 error），`Timeout` 已 kill worker，
/// `Broken` 表示管道断裂可重试。
enum Roundtrip {
    Outcome(ScriptOutcome),
    Timeout(ScriptOutcome),
    Broken(String),
}

fn roundtrip(session: &mut WorkerSession, payload: &[u8]) -> Roundtrip {
    if let Err(e) = session.write(payload) {
        return Roundtrip::Broken(format!("脚本子进程管道写入失败: {e}（{}）", session.stderr_text()));
    }
    match session.recv(SCRIPT_EXEC_TIMEOUT) {
        RecvKind::Data(bytes) => Roundtrip::Outcome(match serde_json::from_slice::<ScriptOutcome>(&bytes) {
            Ok(o) => o,
            Err(e) => ScriptOutcome { error: Some(format!("脚本子进程返回结果解析失败: {e}")), ..Default::default() },
        }),
        RecvKind::Broken => {
            let stderr = session.stderr_text();
            Roundtrip::Broken(if stderr.is_empty() {
                "脚本子进程异常退出".into()
            } else {
                format!("脚本子进程异常退出（{stderr}）")
            })
        }
        RecvKind::Timeout => {
            session.shutdown();
            Roundtrip::Timeout(ScriptOutcome {
                error: Some(format!("脚本执行超时（{} 秒），已终止脚本子进程", SCRIPT_EXEC_TIMEOUT.as_secs())),
                ..Default::default()
            })
        }
    }
}

struct WorkerEntry {
    session: WorkerSession,
    exe: PathBuf,
    jobs_done: u64,
    last_used: Instant,
}

struct PoolState {
    idle: Vec<WorkerEntry>,
    total: usize,
}

/// 全局脚本 worker 池；worker 惰性创建，上限默认取 CPU 数并夹在 2..=16。
pub struct ScriptWorkerPool {
    state: Mutex<PoolState>,
    cv: Condvar,
    max: AtomicUsize,
    spawned_total: AtomicU64,
}

/// 池路径失败原因：调用方据此降级一次性 spawn 重试。
#[derive(Debug)]
pub enum PoolError {
    /// 无法启动新的 worker（exe 不存在或系统限制）。
    SpawnFailed,
}

impl ScriptWorkerPool {
    fn new() -> Self {
        let default_max = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 16);
        Self {
            state: Mutex::new(PoolState { idle: Vec::new(), total: 0 }),
            cv: Condvar::new(),
            max: AtomicUsize::new(default_max),
            spawned_total: AtomicU64::new(0),
        }
    }

    /// 独立构建池实例（集成测试与特殊场景用；常规路径统一走 `global_pool`）。
    pub fn with_max(max: usize) -> Self {
        let pool = Self::new();
        pool.set_max(max);
        pool
    }

    /// 调整池上限（headless 按 `--concurrency` 调用；worker 数只在有新借用时增长，缩小在归还时生效）。
    pub fn set_max(&self, max: usize) {
        self.max.store(max.max(1), Ordering::Relaxed);
    }

    /// 池生命周期内累计 spawn 的 worker 数（测试与观测用）。
    pub fn spawned_total(&self) -> u64 {
        self.spawned_total.load(Ordering::Relaxed)
    }

    fn acquire(&self, exe: &Path) -> Option<WorkerEntry> {
        let mut st = self.state.lock().ok()?;
        loop {
            // 先回收空闲超时的 worker
            let now = Instant::now();
            let mut i = 0;
            while i < st.idle.len() {
                if now.duration_since(st.idle[i].last_used) > IDLE_RETIRE {
                    let mut w = st.idle.remove(i);
                    w.session.shutdown();
                    st.total -= 1;
                } else {
                    i += 1;
                }
            }
            if let Some(w) = st.idle.pop() {
                if w.exe == exe {
                    return Some(w);
                }
                // exe 变更（理论上仅测试场景）：旧 worker 立即回收
                let mut w = w;
                w.session.shutdown();
                st.total -= 1;
            }
            if st.total < self.max.load(Ordering::Relaxed) {
                st.total += 1;
                match WorkerSession::spawn(exe) {
                    Ok(session) => {
                        self.spawned_total.fetch_add(1, Ordering::Relaxed);
                        return Some(WorkerEntry { session, exe: exe.to_path_buf(), jobs_done: 0, last_used: now });
                    }
                    Err(_) => {
                        st.total -= 1;
                        return None;
                    }
                }
            }
            st = self.cv.wait(st).ok()?;
        }
    }

    fn release(&self, w: WorkerEntry, healthy: bool) {
        if let Ok(mut st) = self.state.lock() {
            if healthy && w.jobs_done < JOBS_RETIRE && st.idle.len() < MAX_IDLE {
                st.idle.push(w);
            } else {
                let mut w = w;
                w.session.shutdown();
                st.total -= 1;
            }
        }
        self.cv.notify_all();
    }

    /// 借 worker 执行一个 job。超时与业务失败均以终态 outcome 返回；
    /// 返回 `Err` 表示池路径失败（spawn 失败或 worker 崩溃），调用方应降级一次性 spawn。
    pub fn run_job(&self, exe: &Path, payload: &[u8]) -> Result<ScriptOutcome, PoolError> {
        let mut w = self.acquire(exe).ok_or(PoolError::SpawnFailed)?;
        let r = roundtrip(&mut w.session, payload);
        w.jobs_done += 1;
        w.last_used = Instant::now();
        match r {
            Roundtrip::Outcome(o) => {
                self.release(w, true);
                Ok(o)
            }
            Roundtrip::Timeout(o) => {
                self.release(w, false);
                Ok(o)
            }
            Roundtrip::Broken(_) => {
                self.release(w, false);
                Err(PoolError::SpawnFailed)
            }
        }
    }
}

static POOL: std::sync::OnceLock<ScriptWorkerPool> = std::sync::OnceLock::new();

pub fn global_pool() -> &'static ScriptWorkerPool {
    POOL.get_or_init(ScriptWorkerPool::new)
}

/// 调整全局池上限；headless 在执行开始前按并发数调用。
pub fn configure_pool(max: usize) {
    global_pool().set_max(max);
}

/// 一次性 spawn 执行（池不可用时的降级路径与兼容入口）：单帧往返后立即回收子进程。
pub fn run_one_shot(exe: &Path, payload: &[u8]) -> Result<ScriptOutcome, String> {
    let mut session = WorkerSession::spawn(exe).map_err(|e| format!("启动脚本子进程失败: {e}"))?;
    let r = roundtrip(&mut session, payload);
    session.shutdown();
    match r {
        Roundtrip::Outcome(o) | Roundtrip::Timeout(o) => Ok(o),
        Roundtrip::Broken(msg) => Err(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_through_memory_streams() {
        let mut buf = Vec::new();
        write_frame(&mut buf, b"hello").unwrap();
        let mut cur = std::io::Cursor::new(buf);
        assert_eq!(read_frame(&mut cur).unwrap().unwrap(), b"hello");
        // EOF → 干净关闭
        assert!(read_frame(&mut cur).unwrap().is_none());
        // 截断帧头 → Err
        let mut cur = std::io::Cursor::new(vec![0u8, 0, 0]);
        assert!(read_frame(&mut cur).is_err());
        // 长度超限 → Err
        let mut cur = std::io::Cursor::new(u32::MAX.to_le_bytes().to_vec());
        assert!(read_frame(&mut cur).is_err());
    }
}
