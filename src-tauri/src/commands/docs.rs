//! 接口文档与受控导出目录相关命令：文档生成、导出落盘、打开数据/日志/导出目录。
//!
//! 这些函数与命令注册解耦到独立子模块，避免入口文件继续膨胀；路径白名单与写盘逻辑集中在此处。

use tauri::State;

use crate::db;
use crate::docs;
use crate::runtime::default_db_path;
use crate::AppState;

// ---------------------------------------------------------------------------
// 接口文档
// ---------------------------------------------------------------------------

#[tauri::command(async, rename_all = "snake_case")]
pub fn generate_docs(state: State<'_, AppState>, project_id: i64, format: String, lang: Option<String>) -> Result<String, String> {
    let lang = docs::DocLang::parse(lang.as_deref().unwrap_or("zh"))?;
    let conn = state.core.db.lock().map_err(|e| e.to_string())?;
    docs::generate_docs(&conn, project_id, &format, lang)
}

/// 数据目录根：与 `about_info` 的 `data_root`、导出文件的落点保持同一来源。
fn data_base_dir() -> std::path::PathBuf {
    default_db_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// 解析前端可请求打开的受控目录：`data` 为数据目录根、`exports` 为数据目录下的导出子目录。
///
/// 只接受白名单取值，避免把任意路径交给系统默认程序打开。
fn app_folder_path(kind: &str, base: &std::path::Path) -> Result<std::path::PathBuf, String> {
    match kind {
        "data" => Ok(base.to_path_buf()),
        "exports" => Ok(base.join("exports")),
        "logs" => Ok(base.join("logs")),
        other => Err(format!("不支持的目录类型: {other}（可选 data/exports/logs）")),
    }
}

/// 用系统文件管理器打开应用自己的目录。
///
/// 走 Rust 侧 opener API 而非前端 `plugin:opener|open_path`：后者受 ACL 路径作用域限制，而数据目录在便携模式
/// （程序同目录）、用户目录回退与 `APISTUDIO_DB` 自定义路径下位置不固定，静态 scope 无法覆盖全部模式，
/// 在 ACL 里放开宽泛路径又会让前端具备打开任意路径的能力，因此收敛为只允许打开这两个受控目录。
#[tauri::command(async, rename_all = "snake_case")]
pub fn open_app_folder(kind: String) -> Result<(), String> {
    let dir = app_folder_path(&kind, &data_base_dir())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败 {}: {e}", dir.display()))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>).map_err(|e| format!("打开目录失败 {}: {e}", dir.display()))
}

/// 把导出内容写入数据目录下的 `exports/`，返回完整路径、目录与文件名。
pub(super) fn write_export_file(project_name: &str, slug: &str, ext: &str, content: &str) -> Result<docs::DocExport, String> {
    let base_dir = data_base_dir();
    let dir = base_dir.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建导出目录失败 {}: {e}", dir.display()))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let file_name = format!("{}-{}-{}.{}", docs::safe_file_stem(project_name), slug, stamp, ext);
    let path = dir.join(&file_name);
    std::fs::write(&path, content).map_err(|e| format!("写入文件失败 {}: {e}", path.display()))?;
    Ok(docs::DocExport {
        path: path.display().to_string(),
        dir: dir.display().to_string(),
        file_name,
    })
}

#[tauri::command(async, rename_all = "snake_case")]
pub fn export_docs_file(state: State<'_, AppState>, project_id: i64, format: String, lang: Option<String>) -> Result<docs::DocExport, String> {
    let lang = docs::DocLang::parse(lang.as_deref().unwrap_or("zh"))?;
    let (content, project_name) = {
        let conn = state.core.db.lock().map_err(|e| e.to_string())?;
        let content = docs::generate_docs(&conn, project_id, &format, lang)?;
        let project = db::get_project(&conn, project_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "项目不存在".to_string())?;
        (content, project.name)
    };
    let slug = match format.as_str() {
        "markdown" | "md" => "markdown",
        "openapi" => "openapi",
        "html" => "html",
        other => return Err(format!("不支持的文档格式: {other}（可选 markdown/openapi/html）")),
    };
    let slug = if lang == docs::DocLang::En { format!("{slug}-en") } else { slug.to_string() };
    write_export_file(&project_name, &slug, docs::doc_extension(&format), &content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn app_folder_path_whitelists_data_and_exports() {
        let base = Path::new("/tmp/apistudio-data");
        assert_eq!(app_folder_path("data", base).unwrap(), base);
        assert_eq!(app_folder_path("exports", base).unwrap(), base.join("exports"));
        assert_eq!(app_folder_path("logs", base).unwrap(), base.join("logs"));
    }

    #[test]
    fn app_folder_path_rejects_unknown_kind() {
        let base = Path::new("/tmp/apistudio-data");
        for bad in ["", "DATA", "downloads", "..", "../etc", "data/../../windows"] {
            let err = app_folder_path(bad, base).unwrap_err();
            assert!(err.contains("不支持的目录类型"), "kind={bad:?} err={err}");
        }
    }
}
