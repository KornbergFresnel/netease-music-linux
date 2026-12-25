use std::collections::HashMap;

use tauri::{AppHandle, Emitter, State};

use crate::desktop::lyrics;
use crate::AppState;

#[derive(Clone, serde::Serialize)]
struct SettingsChanged {
    key: String,
    value: String,
}

#[tauri::command]
pub fn settings_get_all(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    state.storage.get_all_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    state
        .storage
        .set_setting(&key, &value)
        .map_err(|e| e.to_string())?;

    // 桌面歌词的置顶开关立即作用到歌词窗口
    if key == lyrics::SETTING_ALWAYS_ON_TOP {
        lyrics::apply_always_on_top(&app, lyrics::setting_enabled(Some(&value)));
    }

    // 预加载开关与音质变化立即反映到后台预加载队列
    if key == crate::audio::prefetch::PRELOAD_SETTING_KEY {
        crate::audio::prefetch::set_enabled(
            &app,
            crate::audio::prefetch::parse_enabled_value(&value),
        );
    } else if key == crate::audio::AUDIO_LEVEL_SETTING_KEY {
        crate::audio::prefetch::refresh(&app);
    }

    // 通知其他窗口（主窗口设置页 / 桌面歌词窗口）实时同步设置变化
    let _ = app.emit(
        "settings://changed",
        SettingsChanged {
            key: key.clone(),
            value: value.clone(),
        },
    );
    Ok(())
}
