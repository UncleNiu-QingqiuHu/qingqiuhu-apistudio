//! 运行时核心：数据库、HTTP 引擎与 Mock 管理器，供 Tauri 命令、API Agent 与 MCP（stdio）共用。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::db;
use crate::http::HttpEngine;
use crate::mock::MockManager;
use crate::model::AppSettings;

pub const APP_IDENTIFIER: &str = "com.qingqiuhu.apistudio";
pub const DB_FILE_NAME: &str = "qingqiuhu-apistudio.db";

/// 默认数据库位置：与 Tauri 的 app_data_dir 保持一致，使 GUI 与 MCP 进程访问同一个库。
/// 可用环境变量 APISTUDIO_DB 覆盖（测试或多实例时使用）。
pub fn default_db_path() -> PathBuf {
    if let Ok(p) = std::env::var("APISTUDIO_DB") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = if cfg!(target_os = "windows") {
        std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir())
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME").map(|h| PathBuf::from(h).join("Library/Application Support")).unwrap_or_else(|_| std::env::temp_dir())
    } else {
        std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|_| std::env::temp_dir())
    };
    base.join(APP_IDENTIFIER).join(DB_FILE_NAME)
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
    pub fn update_settings<F: FnOnce(&mut AppSettings)>(&self, f: F) -> Result<AppSettings, String> {
        let mut conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut settings = db::get_settings(&conn).map_err(|e| e.to_string())?;
        f(&mut settings);
        db::save_settings(&conn, &settings).map_err(|e| e.to_string())?;
        let engine = HttpEngine::new(&settings)?;
        *self.engine.lock().map_err(|e| e.to_string())? = engine;
        let _ = &mut conn;
        Ok(settings)
    }

    pub fn engine(&self) -> Result<HttpEngine, String> {
        self.engine.lock().map(|e| e.clone()).map_err(|e| e.to_string())
    }
}
