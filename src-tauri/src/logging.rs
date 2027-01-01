//! 运行日志：把启动信息、故障与报错追加写入 `<数据目录>/logs/apistudio-YYYY-MM-DD.log`。
//!
//! 日志按天分文件，默认保留 14 天；写入失败静默忽略，绝不影响业务主流程。
//! 仅记录诊断所需文本（命令名、错误信息、panic 位置），不记录模型 API Key 或凭据明文。

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, OnceLock};

use chrono::{Duration, Local};

const LOG_SUBDIR: &str = "logs";
const LOG_PREFIX: &str = "apistudio-";
const RETAIN_DAYS: i64 = 14;
const MAX_MESSAGE_CHARS: usize = 2000;

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());
static PANIC_HOOK: Once = Once::new();

/// 当前数据目录下的日志目录（惰性解析，与 `runtime::data_info().root` 保持一致）。
pub fn log_dir() -> PathBuf {
    LOG_DIR.get_or_init(|| crate::runtime::data_info().root.join(LOG_SUBDIR)).clone()
}

/// 初始化日志目录并清理超期日志；应在应用启动早期调用一次。
pub fn init() {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    cleanup(&dir, Local::now().date_naive());
}

/// 把单条日志清洗为单行文本：去换行、限长，避免多行内容破坏日志边界或撑爆文件。
fn sanitize(text: &str, max_chars: usize) -> String {
    let single: String = text
        .chars()
        .map(|c| match c {
            '\r' | '\n' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = single.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn level_name(level: &str) -> &'static str {
    match level.trim().to_ascii_uppercase().as_str() {
        "ERROR" => "ERROR",
        "WARN" | "WARNING" => "WARN",
        "DEBUG" => "DEBUG",
        _ => "INFO",
    }
}

fn format_line(level: &str, target: &str, message: &str) -> String {
    let now = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let target = sanitize(target, 40);
    let target = if target.is_empty() { "app".to_string() } else { target };
    let message = sanitize(message, MAX_MESSAGE_CHARS);
    format!("[{now}] [{level}] [{target}] {message}\n", level = level_name(level))
}

fn append_line(dir: &Path, line: &str) -> Option<PathBuf> {
    let _guard = WRITE_LOCK.lock().ok();
    fs::create_dir_all(dir).ok()?;
    let file = dir.join(format!("{LOG_PREFIX}{}.log", Local::now().format("%Y-%m-%d")));
    let mut f = OpenOptions::new().create(true).append(true).open(&file).ok()?;
    f.write_all(line.as_bytes()).ok()?;
    Some(file)
}

/// 写入一条日志；`level` 取 INFO / WARN / ERROR / DEBUG，`target` 为来源模块。
pub fn log(level: &str, target: &str, message: &str) {
    let line = format_line(level, target, message);
    let _ = append_line(&log_dir(), &line);
}

pub fn info(target: &str, message: &str) {
    log("INFO", target, message);
}

pub fn warn(target: &str, message: &str) {
    log("WARN", target, message);
}

pub fn error(target: &str, message: &str) {
    log("ERROR", target, message);
}

/// 安装 panic 钩子：先把 panic 位置与消息写入日志，再交回原有钩子输出到 stderr。
pub fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "未知 panic 载荷".to_string()
            };
            error("panic", &format!("{location}: {payload}"));
            previous(info);
        }));
    });
}

/// 删除超过保留天数的旧日志文件；非本程序命名的文件与解析失败的文件不动。
fn cleanup(dir: &Path, today: chrono::NaiveDate) {
    let cutoff = today - Duration::days(RETAIN_DAYS);
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if !name.starts_with(LOG_PREFIX) || !name.ends_with(".log") {
            continue;
        }
        let stamp = name.trim_start_matches(LOG_PREFIX).trim_end_matches(".log");
        if let Ok(date) = chrono::NaiveDate::parse_from_str(stamp, "%Y-%m-%d") {
            if date < cutoff {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// 前端上报运行事件与错误的统一入口（日志写入失败不影响调用方）。
#[tauri::command(rename_all = "snake_case")]
pub fn log_event(level: String, target: String, message: String) {
    log(&level, &target, &message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_line_is_single_line_and_limited() {
        let line = format_line("error", "frontend", "line1\nline2\r\nline3");
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1, "应仅保留结尾换行: {line}");
        assert!(line.contains("[ERROR] [frontend] line1 line2  line3"), "{line}");

        let long = "x".repeat(MAX_MESSAGE_CHARS + 50);
        let line = format_line("info", "app", &long);
        assert!(line.contains('…'));
        assert!(line.chars().count() < MAX_MESSAGE_CHARS + 80);
    }

    #[test]
    fn append_and_cleanup_old_logs() {
        let dir = tempfile::tempdir().unwrap();
        let line = format_line("WARN", "updater", "检查更新失败");
        let file = append_line(dir.path(), &line).expect("写入日志失败");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("[WARN] [updater] 检查更新失败"));

        let today = chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        let old = dir.path().join(format!("{LOG_PREFIX}2026-12-01.log"));
        let keep = dir.path().join(format!("{LOG_PREFIX}2027-01-01.log"));
        let other = dir.path().join("important.log");
        std::fs::write(&old, "old").unwrap();
        std::fs::write(&keep, "keep").unwrap();
        std::fs::write(&other, "other").unwrap();
        cleanup(dir.path(), today);
        assert!(!old.exists(), "超过 14 天的日志应清理");
        assert!(keep.exists(), "保留期内的日志应保留");
        assert!(other.exists(), "非程序命名的文件不应删除");
    }
}
