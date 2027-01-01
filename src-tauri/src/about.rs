//! 关于与许可：静态元数据 + 编译期嵌入的许可全文，运行期不依赖外部文件。

use chrono::{Datelike, Local};
use serde::Serialize;

use crate::runtime::{data_info, default_db_path};

pub const APP_NAME: &str = "青丘湖 ApiStudio";
pub const APP_NAME_EN: &str = "qingqiuhu-apistudio";
pub const AUTHOR_NAME: &str = "Mr. Z";
pub const AUTHOR_EMAIL: &str = "bob@qingqiuhu.com";
pub const AUTHOR_QQ: &str = "40061980";
pub const AUTHOR_QQ_GROUP: &str = "292621190";
pub const WEBSITE_URL: &str = "https://www.qingqiuhu.com";
pub const REPO_URL: &str = "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio";
pub const WIKI_URL: &str = "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki";
pub const COMMUNITY_URL: &str = "https://www.pheks.com/community/";
/// 版权起始年份；结束年份取运行时当前年份，跨年后无需发版即可自动顺延。
const COPYRIGHT_START_YEAR: i32 = 2025;

pub const LICENSE_NAME: &str = "MIT License";
/// 许可全文在编译期嵌入，避免打包漏带。
pub const LICENSE_TEXT: &str = include_str!("../../LICENSE");

/// 生成版权声明：起始年与当前年相同显示单年，否则显示年份区间。
pub fn copyright_line(year: i32) -> String {
    if year > COPYRIGHT_START_YEAR {
        format!("Copyright © {COPYRIGHT_START_YEAR}-{year} {AUTHOR_NAME}")
    } else {
        format!("Copyright © {COPYRIGHT_START_YEAR} {AUTHOR_NAME}")
    }
}

fn platform_display() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    format!("{os} · {}", std::env::consts::ARCH)
}

/// 「关于」页所需的静态信息与运行环境快照。
#[derive(Debug, Serialize)]
pub struct AboutInfo {
    pub name: String,
    pub name_en: String,
    pub version: String,
    pub platform_display: String,
    pub author: String,
    pub email: String,
    pub qq: String,
    pub qq_group: String,
    pub website: String,
    pub repository: String,
    pub wiki: String,
    pub community: String,
    pub copyright: String,
    pub license: String,
    /// 数据目录（数据库、更新与关闭行为偏好所在目录）。
    pub data_root: String,
    /// 数据库文件完整路径。
    pub db_path: String,
    /// 数据目录落点模式说明（软件同目录 / 回退用户目录 / 自定义路径）。
    pub data_mode: String,
    /// 本次启动从旧用户数据目录复制过来的文件名。
    pub data_migrated: Vec<String>,
    /// 迁移来源目录。
    pub data_migrated_from: String,
}

#[tauri::command]
pub fn about_info() -> AboutInfo {
    let data = data_info();
    let db_path = default_db_path();
    AboutInfo {
        name: APP_NAME.into(),
        name_en: APP_NAME_EN.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        platform_display: platform_display(),
        author: AUTHOR_NAME.into(),
        email: AUTHOR_EMAIL.into(),
        qq: AUTHOR_QQ.into(),
        qq_group: AUTHOR_QQ_GROUP.into(),
        website: WEBSITE_URL.into(),
        repository: REPO_URL.into(),
        wiki: WIKI_URL.into(),
        community: COMMUNITY_URL.into(),
        copyright: copyright_line(Local::now().year()),
        license: LICENSE_NAME.into(),
        data_root: data.root.display().to_string(),
        db_path: db_path.display().to_string(),
        data_mode: data.mode.display().to_string(),
        data_migrated: data.migrated.clone(),
        data_migrated_from: data.migrated_from.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
    }
}

#[tauri::command]
pub fn license_text() -> &'static str {
    LICENSE_TEXT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_text_is_embedded() {
        assert!(LICENSE_TEXT.starts_with("MIT License"));
        assert!(LICENSE_TEXT.contains("Permission is hereby granted"));
        assert!(LICENSE_TEXT.contains(AUTHOR_NAME));
    }

    #[test]
    fn copyright_line_handles_single_and_range_years() {
        assert_eq!(copyright_line(COPYRIGHT_START_YEAR), format!("Copyright © {COPYRIGHT_START_YEAR} {AUTHOR_NAME}"));
        assert_eq!(
            copyright_line(COPYRIGHT_START_YEAR + 1),
            format!("Copyright © {COPYRIGHT_START_YEAR}-{} {AUTHOR_NAME}", COPYRIGHT_START_YEAR + 1)
        );
    }

    #[test]
    fn about_info_fills_expected_fields() {
        let info = about_info();
        assert_eq!(info.name, APP_NAME);
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.license, LICENSE_NAME);
        assert!(!info.data_root.is_empty());
        assert!(!info.data_mode.is_empty());
    }
}
