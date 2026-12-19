//! 切歌桌面通知（经 `tauri-plugin-notification`，Linux 下走 org.freedesktop.Notifications / D-Bus）。

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::audio::Track;
use crate::AppState;

/// 设置项：是否在切歌时弹出桌面通知（"1" 开启 / "0" 关闭，默认开启）。
pub const NOTIFICATIONS_SETTING_KEY: &str = "notifications_enabled";

/// 上一次已通知的曲目 id：单曲循环重载同一首时不会重复弹通知。
static LAST_NOTIFIED_TRACK: Mutex<Option<u64>> = Mutex::new(None);

pub fn notifications_enabled(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|state| state.storage.get_setting(NOTIFICATIONS_SETTING_KEY).ok().flatten())
        .map(|value| !matches!(value.trim(), "0" | "false"))
        .unwrap_or(true)
}

/// 新曲目真正开始播放时调用（在 `finish_loaded` 中，已释放播放器锁）。
pub fn notify_track_started(app: &AppHandle, track: &Track) {
    if !notifications_enabled(app) {
        return;
    }
    {
        let mut last = LAST_NOTIFIED_TRACK.lock().unwrap_or_else(|e| e.into_inner());
        if *last == Some(track.id) {
            return;
        }
        *last = Some(track.id);
    }
    let body = if track.album.trim().is_empty() {
        track.artists.clone()
    } else {
        format!("{} · {}", track.artists, track.album)
    };
    if let Err(err) = app
        .notification()
        .builder()
        .title(track.name.clone())
        .body(body)
        .show()
    {
        eprintln!("failed to show track notification: {err}");
    }
}
