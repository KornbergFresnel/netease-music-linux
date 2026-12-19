use serde::Serialize;
use tauri::{AppHandle, State};

use crate::desktop;
use crate::AppState;

#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub session_type: String,
    pub is_wayland: bool,
    pub config_dir: String,
    pub data_dir: String,
    pub cache_dir: String,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        name: "Netease Linux".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        session_type: desktop::session_type(),
        is_wayland: desktop::is_wayland(),
        config_dir: state.storage.config_dir().display().to_string(),
        data_dir: state.storage.data_dir().display().to_string(),
        cache_dir: state.storage.cache_dir().display().to_string(),
    }
}

/// 切换桌面歌词窗口的显示状态，返回切换后是否可见。
#[tauri::command]
pub fn lyrics_toggle(app: AppHandle) -> Result<bool, String> {
    desktop::lyrics::toggle(&app)
}
