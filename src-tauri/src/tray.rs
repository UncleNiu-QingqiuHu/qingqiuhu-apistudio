//! 关闭行为与系统托盘：关闭按钮可选择每次询问、最小化到托盘或直接退出。
//!
//! 设计：
//! - 关闭行为持久化在数据目录 `window.json`，缺省为「每次询问」；
//! - 选择「最小化到系统托盘」后拦截关闭请求并隐藏主窗口，程序在托盘继续运行；
//! - 托盘左键恢复并置前主窗口，右键菜单提供「显示主窗口」与「退出」；
//! - 「每次询问」时拦截关闭并向前端推送 `app:close-requested`，由前端弹窗让用户选择。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WindowEvent};

use crate::runtime::default_db_path;

/// 关闭请求事件名：行为为「每次询问」时推送给前端。
pub const CLOSE_REQUESTED_EVENT: &str = "app:close-requested";

/// 关闭行为偏好文件名，与数据库同目录存放。
const CONFIG_FILE: &str = "window.json";
const TRAY_ID: &str = "main-tray";
const MENU_SHOW: &str = "tray-show";
const MENU_QUIT: &str = "tray-quit";

/// 点击窗口关闭按钮时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloseAction {
    /// 每次关闭都询问用户。
    #[default]
    Ask,
    /// 最小化到系统托盘。
    Tray,
    /// 直接退出程序。
    Exit,
}

/// 托盘与关闭行为状态，放在 Tauri 的 manage 里由窗口事件与命令共享。
pub struct TrayState {
    action: Mutex<CloseAction>,
}

impl TrayState {
    pub fn new() -> Self {
        Self { action: Mutex::new(load_action()) }
    }

    fn action(&self) -> CloseAction {
        *lock(&self.action)
    }

    fn set_action(&self, action: CloseAction) {
        *lock(&self.action) = action;
    }
}

impl Default for TrayState {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn config_path() -> PathBuf {
    default_db_path()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(CONFIG_FILE)
}

fn parse_action(text: &str) -> Result<CloseAction, serde_json::Error> {
    serde_json::from_str(text)
}

fn load_action() -> CloseAction {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_action(&text).unwrap_or_else(|e| {
            eprintln!("[tray] 关闭行为偏好解析失败（{}）：{e}，沿用默认值", path.display());
            CloseAction::default()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => CloseAction::default(),
        Err(e) => {
            eprintln!("[tray] 读取关闭行为偏好失败（{}）：{e}，沿用默认值", path.display());
            CloseAction::default()
        }
    }
}

fn save_action(action: CloseAction) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let text = serde_json::to_string_pretty(&action).map_err(|e| format!("序列化关闭行为失败：{e}"))?;
    std::fs::write(&path, text).map_err(|e| format!("写入关闭行为失败：{e}"))
}

/// 把主窗口找回来并置前。
fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 隐藏主窗口到系统托盘。
fn hide_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

/// 构建托盘图标与菜单；在 setup 阶段调用。
pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id(MENU_SHOW, "显示主窗口").build(app)?;
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "退出").build(app)?;
    let menu = MenuBuilder::new(app).item(&show).separator().item(&quit).build()?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("青丘湖 API Studio")
        .menu(&menu)
        // 左键只负责唤回窗口，菜单放到右键，避免每次点图标都弹菜单
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main(app),
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    // 复用窗口默认图标（即 icons 目录生成的那份），不再单独内嵌一张图
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// 关闭请求拦截：按持久化的关闭行为决定隐藏到托盘、直接退出或交给前端询问。
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    let action = app.try_state::<TrayState>().map(|s| s.action()).unwrap_or_default();
    match action {
        CloseAction::Exit => {
            // 放行关闭请求，最后一个窗口关闭后应用退出。
        }
        CloseAction::Tray => {
            api.prevent_close();
            let _ = window.hide();
        }
        CloseAction::Ask => {
            api.prevent_close();
            let _ = window.emit(CLOSE_REQUESTED_EVENT, ());
        }
    }
}

// ---------------------------------------------------------------- IPC 命令

#[tauri::command]
pub fn close_action_get(state: State<'_, TrayState>) -> CloseAction {
    state.inner().action()
}

#[tauri::command]
pub fn close_action_set(state: State<'_, TrayState>, action: CloseAction) -> Result<CloseAction, String> {
    save_action(action)?;
    state.inner().set_action(action);
    Ok(action)
}

/// 前端弹窗中的选择：按需记住偏好，然后隐藏到托盘或直接退出。
#[tauri::command]
pub fn close_decision(
    app: AppHandle,
    state: State<'_, TrayState>,
    action: CloseAction,
    remember: bool,
) -> Result<(), String> {
    match action {
        CloseAction::Ask => return Err("无效的关闭方式".into()),
        _ => {}
    }
    if remember {
        save_action(action)?;
        state.inner().set_action(action);
    }
    match action {
        CloseAction::Tray => {
            hide_main(&app);
            Ok(())
        }
        CloseAction::Exit => {
            app.exit(0);
            Ok(())
        }
        CloseAction::Ask => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_action_defaults_to_ask() {
        assert_eq!(CloseAction::default(), CloseAction::Ask);
        let parsed: CloseAction = parse_action("\"tray\"").expect("应能解析 tray");
        assert_eq!(parsed, CloseAction::Tray);
    }

    #[test]
    fn close_action_serializes_snake_case() {
        assert_eq!(serde_json::to_string(&CloseAction::Ask).unwrap(), "\"ask\"");
        assert_eq!(serde_json::to_string(&CloseAction::Tray).unwrap(), "\"tray\"");
        assert_eq!(serde_json::to_string(&CloseAction::Exit).unwrap(), "\"exit\"");
    }

    #[test]
    fn close_action_roundtrips_through_config_text() {
        for action in [CloseAction::Ask, CloseAction::Tray, CloseAction::Exit] {
            let text = serde_json::to_string_pretty(&action).unwrap();
            assert_eq!(parse_action(&text).unwrap(), action);
        }
    }
}
