//! 运行时核心：数据目录解析、数据库、HTTP 引擎与 Mock 管理器，供 Tauri 命令、API Agent 与 MCP（stdio）共用。
//!
//! 数据落点规则（便携优先）：
//! 1. 设置 `APISTUDIO_DB` 时以该路径为准（测试与多实例用）；
//! 2. 设置 `APISTUDIO_DATA_ROOT` 时以该目录为数据根（测试与多实例用，影响锁目录等派生路径）；
//! 3. 否则优先写到可执行文件同级的 `Data` 目录，数据库、工作区、凭据、日志与导出都在其中，软件文件夹整体拷走即可带走全部数据；
//! 4. 程序目录不可写（例如安装到 Program Files、macOS `.app` 包内或只读挂载）时回退到系统用户数据目录下的 `Data` 目录；
//! 5. 首次以新布局启动时，若 `Data` 目录还没有数据库，而软件目录（旧版便携位置）或旧用户数据目录里有，则把数据库、工作区、凭据与偏好文件复制过来，旧文件保留不删。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rusqlite::Connection;

use crate::db;
use crate::http::HttpEngine;
use crate::mock::MockManager;
use crate::model::AppSettings;

pub const APP_IDENTIFIER: &str = "com.qingqiuhu.apistudio";
pub const DB_FILE_NAME: &str = "qingqiuhu-apistudio.db";
/// 可执行文件同级（或用户数据目录下）存放全部运行数据的子目录名。
pub const DATA_DIR_NAME: &str = "Data";

/// 数据目录内由各模块自管、迁移时需要一并搬运的文件。
const DATA_FILES: [&str; 5] = [
    DB_FILE_NAME,
    "qingqiuhu-apistudio.db-wal",
    "qingqiuhu-apistudio.db-shm",
    "update.json",
    "window.json",
];

/// 数据目录内由各模块自管、迁移时需要一并搬运的子目录（默认工作区、凭据覆盖、主密钥、导出、锁、钩子与签名库）。
const DATA_DIRS: [&str; 7] = [
    "workspace",
    "local-secrets",
    "keystore",
    "exports",
    "locks",
    "empty-hooks",
    "codesign",
];

/// 数据目录落点模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataMode {
    /// 软件同目录（便携优先）。
    Portable,
    /// 软件目录不可写时回退到用户数据目录。
    UserData,
    /// 由 `APISTUDIO_DB` 显式指定。
    Custom,
}

impl DataMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DataMode::Portable => "portable",
            DataMode::UserData => "user_data",
            DataMode::Custom => "custom",
        }
    }

    /// 面向界面的说明文案。
    pub fn display(self) -> &'static str {
        match self {
            DataMode::Portable => "软件同目录 Data 目录（便携模式）",
            DataMode::UserData => "用户数据目录 Data 子目录（软件目录不可写，已回退）",
            DataMode::Custom => "自定义路径（APISTUDIO_DB）",
        }
    }
}

/// 启动时解析出来的一次性数据目录信息。
#[derive(Debug, Clone)]
pub struct DataInfo {
    pub root: PathBuf,
    pub mode: DataMode,
    /// 本次启动从旧用户数据目录复制过来的文件名；为空表示没有迁移。
    pub migrated: Vec<String>,
    /// 迁移来源目录。
    pub migrated_from: Option<PathBuf>,
}

static RESOLVED: OnceLock<DataInfo> = OnceLock::new();

fn env_db_override() -> Option<PathBuf> {
    let raw = std::env::var("APISTUDIO_DB").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// `APISTUDIO_DATA_ROOT` 覆盖：显式指定数据根目录（含写锁目录等派生路径），
/// 主要供测试为整个测试进程注入独立数据根，避免锁文件写进真实数据目录。
fn env_root_override() -> Option<PathBuf> {
    let raw = std::env::var("APISTUDIO_DATA_ROOT").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// 仅供测试：把本进程的数据根目录覆盖到指定路径（写 `APISTUDIO_DATA_ROOT`）。
///
/// Rust 2024 下 `env::set_var` 为 unsafe，统一收敛在此，测试代码不再各自散布 unsafe 块；
/// 应在测试进程首次取锁 / 解析数据目录之前调用（通常放在测试模块的公共初始化里）。
pub fn set_data_root_for_tests(path: &Path) {
    // SAFETY: 测试进程启动阶段调用，此后所有线程只读该变量；不影响其它进程。
    unsafe { std::env::set_var("APISTUDIO_DATA_ROOT", path) };
}

/// 系统用户数据目录下的应用子目录（旧版本的数据位置，也是程序目录不可写时的回退位置）。
fn app_data_root() -> PathBuf {
    let base = if cfg!(target_os = "windows") {
        std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir())
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .unwrap_or_else(|_| std::env::temp_dir())
    } else {
        std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|_| std::env::temp_dir())
    };
    base.join(APP_IDENTIFIER)
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// 探测目录是否可写：建目录并实际写一个探针文件后删除，避免只建目录不触盘导致权限问题延后暴露。
fn probe_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(".apistudio-write-{}-{stamp}", std::process::id()));
    match std::fs::write(&probe, b"1") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 解析数据目录落点（不写业务文件，只探测可写性）。
fn resolve() -> DataInfo {
    if let Some(root) = env_root_override() {
        return DataInfo { root, mode: DataMode::Custom, migrated: Vec::new(), migrated_from: None };
    }
    if let Some(db) = env_db_override() {
        let root = db
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        return DataInfo { root, mode: DataMode::Custom, migrated: Vec::new(), migrated_from: None };
    }
    let exe = exe_dir();
    let portable_root = exe.join(DATA_DIR_NAME);
    if probe_writable(&portable_root) {
        return DataInfo { root: portable_root, mode: DataMode::Portable, migrated: Vec::new(), migrated_from: None };
    }
    let fallback = app_data_root().join(DATA_DIR_NAME);
    let _ = std::fs::create_dir_all(&fallback);
    DataInfo { root: fallback, mode: DataMode::UserData, migrated: Vec::new(), migrated_from: None }
}

/// 递归复制目录：只补充目标中不存在的文件，绝不覆盖已有内容，返回是否复制了至少一个文件。
fn copy_dir_missing(src: &Path, dst: &Path) -> bool {
    let mut copied = false;
    let Ok(rd) = std::fs::read_dir(src) else { return false };
    for entry in rd.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            if std::fs::create_dir_all(&to).is_err() {
                continue;
            }
            copied |= copy_dir_missing(&from, &to);
        } else if from.is_file() && !to.exists() {
            match std::fs::copy(&from, &to) {
                Ok(_) => copied = true,
                Err(e) => eprintln!("[data] 迁移 {} 失败：{e}", from.display()),
            }
        }
    }
    copied
}

/// 把旧数据目录里的数据库、偏好文件与子目录复制到新目录（Data）。
///
/// 只复制、不删除原文件；新目录已有数据库时整步跳过，绝不覆盖已有数据。
fn migrate_files(old: &Path, new: &Path) -> (Vec<String>, Option<PathBuf>) {
    if new.join(DB_FILE_NAME).exists() {
        return (Vec::new(), None);
    }
    if std::fs::create_dir_all(new).is_err() {
        return (Vec::new(), None);
    }
    let mut migrated = Vec::new();
    for name in DATA_FILES {
        let src = old.join(name);
        let dst = new.join(name);
        if !src.is_file() || dst.exists() {
            continue;
        }
        match std::fs::copy(&src, &dst) {
            Ok(_) => migrated.push(name.to_string()),
            Err(e) => eprintln!("[data] 迁移 {name} 失败：{e}"),
        }
    }
    for name in DATA_DIRS {
        let src = old.join(name);
        let dst = new.join(name);
        if !src.is_dir() {
            continue;
        }
        if std::fs::create_dir_all(&dst).is_ok() && copy_dir_missing(&src, &dst) {
            migrated.push(name.to_string());
        }
    }
    if migrated.is_empty() {
        (migrated, None)
    } else {
        (migrated, Some(old.to_path_buf()))
    }
}

/// 迁移主密钥：Windows / Linux 的密钥文件已随 `keystore` 目录复制完成；macOS 的钥匙串条目按数据目录路径哈希，需要把旧路径下的密钥重新写入新路径。
fn migrate_keystore(old: &Path, new: &Path) {
    if !old.is_dir() {
        return;
    }
    let old_ks = qqhu_secret::Keystore::new(old);
    let new_ks = qqhu_secret::Keystore::new(new);
    if new_ks.exists() || !old_ks.exists() {
        return;
    }
    match old_ks.load() {
        Ok(key) => {
            if let Err(e) = new_ks.save(&key) {
                eprintln!("[data] 迁移主密钥失败：{e}");
            }
        }
        Err(e) => eprintln!("[data] 读取旧主密钥失败：{e}"),
    }
}

/// 新布局升级迁移：旧版便携位置为可执行文件同目录，旧版用户数据位置为 `%APPDATA%/com.qingqiuhu.apistudio`。
fn legacy_sources(mode: DataMode) -> Vec<PathBuf> {
    match mode {
        DataMode::Portable => vec![exe_dir(), app_data_root()],
        DataMode::UserData => vec![app_data_root()],
        DataMode::Custom => Vec::new(),
    }
}

/// 启动时调用一次：解析落点，并在软件同目录模式下把旧用户数据目录的数据复制过来。
///
/// 幂等，重复调用返回首次结果。GUI 的 setup 与 MCP 启动前各调用一次。
pub fn init_data_dir() -> &'static DataInfo {
    RESOLVED.get_or_init(|| {
        let mut info = resolve();
        for old in legacy_sources(info.mode) {
            if old == info.root || !old.is_dir() {
                continue;
            }
            let (migrated, from) = migrate_files(&old, &info.root);
            if !migrated.is_empty() {
                migrate_keystore(&old, &info.root);
                info.migrated = migrated;
                info.migrated_from = from;
                break;
            }
        }
        info
    })
}

/// 当前数据目录信息；未调用 [`init_data_dir`] 时按当前环境惰性解析（不做迁移）。
pub fn data_info() -> &'static DataInfo {
    RESOLVED.get_or_init(resolve)
}

/// 安装 rustls 加密提供器（reqwest 以 rustls-no-provider 特性编译时必需，幂等可重复调用）。
///
/// 任何构造 reqwest::Client 的入口（HTTP 引擎、模型客户端）都必须先调它，否则首次发请求时
/// 会因进程级 Provider 缺失而 panic —— Tauri GUI 进程常被依赖链顺带装好，但 apistudio-mcp
/// 与 headless 等 CLI 进程只链接本库，必须自行保证。
#[allow(deprecated)] // ring 提供者在本机 Windows 工具链下无需 cmake/nasm；aws-lc 无法构建
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // 忽略重复安装（依赖链可能已装，测试里也可能多次调用）
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// 把 reqwest 错误的整条源链（TLS、代理、DNS、超时等根因）拼成一句可读文本。
pub fn error_chain(e: &(dyn std::error::Error + 'static)) -> String {
    let mut out = e.to_string();
    let mut cur = e.source();
    while let Some(s) = cur {
        out.push_str(" ← ");
        out.push_str(&s.to_string());
        cur = s.source();
    }
    out
}

/// 默认数据库位置：`APISTUDIO_DB` 覆盖优先，否则落在解析出的数据目录下。
/// GUI 与 MCP 进程都走这里，保证两者读写同一个库。
pub fn default_db_path() -> PathBuf {
    if let Some(db) = env_db_override() {
        return db;
    }
    data_info().root.join(DB_FILE_NAME)
}

pub struct Core {
    pub db: Arc<Mutex<Connection>>,
    pub engine: Mutex<HttpEngine>,
    pub mock: Arc<MockManager>,
}

impl Core {
    /// 打开（或创建）指定路径的数据库并构建运行时。
    pub fn open(db_path: &Path) -> Result<Arc<Core>, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败 {}: {e}", parent.display()))?;
        }
        let conn = db::init(db_path).map_err(|e| format!("初始化数据库失败: {e}"))?;
        let settings = db::get_settings(&conn).map_err(|e| format!("读取设置失败: {e}"))?;
        let engine = HttpEngine::new(&settings)?;
        let db = Arc::new(Mutex::new(conn));
        let mock = Arc::new(MockManager::new(db.clone()));
        Ok(Arc::new(Core { db, engine: Mutex::new(engine), mock }))
    }

    pub fn open_default() -> Result<Arc<Core>, String> {
        Self::open(&default_db_path())
    }

    pub fn settings(&self) -> Result<AppSettings, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        db::get_settings(&conn).map_err(|e| e.to_string())
    }

    /// 修改设置并重建 HTTP 引擎（超时、重定向、TLS 校验变更立即生效）。
    ///
    /// 内置 Mock 端口变化时同步联动：环境变量与全局变量中指向 `http://127.0.0.1:<旧端口>` /
    /// `http://localhost:<旧端口>` 的地址一并改到新端口，示例接口与自定义地址都跟着走。
    pub fn update_settings<F: FnOnce(&mut AppSettings)>(&self, f: F) -> Result<AppSettings, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
        let old_port = settings.mock_port;
        f(&mut settings);
        let port_changed = settings.mock_port != old_port;
        if port_changed {
            for kv in settings.global_vars.iter_mut() {
                if let Some(next) = db::replace_local_port(&kv.value, old_port, settings.mock_port) {
                    kv.value = next;
                }
            }
        }
        db::save_settings(&conn, &settings).map_err(|e| e.to_string())?;
        if port_changed {
            db::retarget_mock_port(&conn, old_port, settings.mock_port).map_err(|e| e.to_string())?;
        }
        // 重建引擎时保留会话内已收到的 Cookie，只刷新超时/重定向/TLS 等网络配置
        let cookies = self
            .engine
            .lock()
            .map(|e| e.cookies.clone())
            .unwrap_or_else(|e| e.into_inner().cookies.clone());
        let engine = HttpEngine::with_cookies(&settings, cookies)?;
        *self.engine.lock().map_err(|e| e.to_string())? = engine;
        Ok(settings)
    }

    pub fn engine(&self) -> Result<HttpEngine, String> {
        self.engine.lock().map(|e| e.clone()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_files_copies_data_into_empty_dir() {
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        std::fs::write(old.path().join(DB_FILE_NAME), b"db").unwrap();
        std::fs::write(old.path().join("update.json"), b"{}").unwrap();
        let (migrated, from) = migrate_files(old.path(), new.path());
        assert!(migrated.contains(&DB_FILE_NAME.to_string()));
        assert!(migrated.contains(&"update.json".to_string()));
        assert_eq!(from.as_deref(), Some(old.path()));
        assert_eq!(std::fs::read(new.path().join(DB_FILE_NAME)).unwrap(), b"db");
        // 原目录保留不删
        assert!(old.path().join(DB_FILE_NAME).is_file());
    }

    #[test]
    fn migrate_files_never_overwrites_existing_database() {
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        std::fs::write(old.path().join(DB_FILE_NAME), b"old").unwrap();
        std::fs::write(new.path().join(DB_FILE_NAME), b"new").unwrap();
        let (migrated, from) = migrate_files(old.path(), new.path());
        assert!(migrated.is_empty());
        assert!(from.is_none());
        assert_eq!(std::fs::read(new.path().join(DB_FILE_NAME)).unwrap(), b"new");
    }

    #[test]
    fn migrate_files_without_old_data_is_noop() {
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        let (migrated, from) = migrate_files(old.path(), new.path());
        assert!(migrated.is_empty());
        assert!(from.is_none());
    }

    #[test]
    fn data_mode_displays_for_ui() {
        assert!(DataMode::Portable.display().contains("软件同目录"));
        assert!(DataMode::UserData.display().contains("回退"));
        assert_eq!(DataMode::Custom.as_str(), "custom");
    }

    #[test]
    fn portable_and_user_roots_use_data_subdir() {
        let _ = APP_IDENTIFIER;
        assert_eq!(DATA_DIR_NAME, "Data");
        let exe = tempfile::tempdir().unwrap();
        let portable = exe.path().join(DATA_DIR_NAME);
        assert!(probe_writable(&portable));
        assert!(portable.is_dir());
        assert_eq!(portable.file_name().unwrap(), "Data");
    }

    #[test]
    fn migrate_moves_legacy_data_into_data_subdir() {
        let base = tempfile::tempdir().unwrap();
        let old = base.path().join("old");
        let new = base.path().join("Data");
        std::fs::create_dir_all(old.join("workspace")).unwrap();
        std::fs::create_dir_all(old.join("local-secrets").join("1")).unwrap();
        std::fs::create_dir_all(old.join("keystore")).unwrap();
        std::fs::write(old.join(DB_FILE_NAME), b"db").unwrap();
        std::fs::write(old.join("workspace").join("README.md"), b"ws").unwrap();
        std::fs::write(old.join("local-secrets").join("1").join("a.secret"), b"sec").unwrap();
        std::fs::write(old.join("keystore").join("master.key"), b"key").unwrap();
        // 旧目录中的无关文件不应被搬运
        std::fs::write(old.join("random.txt"), b"x").unwrap();

        let (migrated, from) = migrate_files(&old, &new);
        assert_eq!(from.as_deref(), Some(old.as_path()));
        assert!(migrated.contains(&DB_FILE_NAME.to_string()));
        assert!(migrated.contains(&"workspace".to_string()));
        assert!(migrated.contains(&"local-secrets".to_string()));
        assert!(migrated.contains(&"keystore".to_string()));
        assert_eq!(std::fs::read(new.join(DB_FILE_NAME)).unwrap(), b"db");
        assert_eq!(std::fs::read(new.join("workspace").join("README.md")).unwrap(), b"ws");
        assert_eq!(std::fs::read(new.join("local-secrets").join("1").join("a.secret")).unwrap(), b"sec");
        assert!(new.join("keystore").join("master.key").is_file());
        assert!(!new.join("random.txt").exists());
        // 原目录保留不删
        assert!(old.join(DB_FILE_NAME).is_file());
        assert!(old.join("workspace").join("README.md").is_file());
    }

    #[test]
    fn migrate_never_overwrites_existing_data_dir() {
        let base = tempfile::tempdir().unwrap();
        let old = base.path().join("old");
        let new = base.path().join("Data");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join(DB_FILE_NAME), b"old").unwrap();
        std::fs::write(new.join(DB_FILE_NAME), b"new").unwrap();
        std::fs::write(old.join("window.json"), b"{\"old\":true}").unwrap();
        let (migrated, from) = migrate_files(&old, &new);
        assert!(migrated.is_empty());
        assert!(from.is_none());
        assert_eq!(std::fs::read(new.join(DB_FILE_NAME)).unwrap(), b"new");
        assert!(!new.join("window.json").exists());
    }

    #[test]
    fn changing_mock_port_retargets_env_and_global_vars() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(&dir.path().join("port.db")).unwrap();

        let saved = core
            .update_settings(|s| {
                s.mock_port = 4100;
                s.global_vars = vec![
                    crate::model::KeyValue::new("mockRoot", "http://localhost:3658/mock"),
                    crate::model::KeyValue::new("remote", "https://api.example.com:3658"),
                ];
            })
            .unwrap();
        assert_eq!(saved.mock_port, 4100);
        assert_eq!(saved.global_vars[0].value, "http://localhost:4100/mock");
        assert_eq!(saved.global_vars[1].value, "https://api.example.com:3658");

        let envs = db::list_environments(&core.db.lock().unwrap()).unwrap();
        let base_url = envs[0].vars.iter().find(|v| v.key == "baseUrl").unwrap().value.clone();
        assert_eq!(base_url, "http://127.0.0.1:4100");

        // 再次改端口：全局变量与环境变量一起跟随，其余变量保持不变
        let saved = core.update_settings(|s| s.mock_port = 4200).unwrap();
        assert_eq!(saved.global_vars[0].value, "http://localhost:4200/mock");
        assert_eq!(saved.global_vars[1].value, "https://api.example.com:3658");
        let envs = db::list_environments(&core.db.lock().unwrap()).unwrap();
        let base_url = envs[0].vars.iter().find(|v| v.key == "baseUrl").unwrap().value.clone();
        assert_eq!(base_url, "http://127.0.0.1:4200");
        assert_eq!(envs[0].vars.iter().find(|v| v.key == "token").unwrap().value, "demo-token");
    }
}
