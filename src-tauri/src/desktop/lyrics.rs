//! 桌面歌词独立窗口（`lyrics`）：透明、无边框、可置顶、不占任务栏。
//!
//! - 始终置顶：通过 `set_always_on_top` 控制（设置项 `lyrics_always_on_top`，默认开启）。
//!   注意 Wayland 合成器不允许客户端自行设置 keep-above，GTK 在 Wayland 后端下会忽略该请求；
//!   因此应用在 Wayland 会话且存在 XWayland 时会以 X11 后端启动（见 `main.rs`），使置顶真正生效。
//! - 不透明度：设置项 `lyrics_opacity`（20–100，默认 100），由歌词窗口前端读取并应用，
//!   设置变更时后端发出 `settings://changed` 事件，设置页与歌词窗口实时同步。
//! - 位置：首次显示时放在主显示器底部居中；Wayland 下 `set_position` 可能无效，忽略错误即可。

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};

pub const LYRICS_LABEL: &str = "lyrics";
pub const SETTING_ALWAYS_ON_TOP: &str = "lyrics_always_on_top";
pub const SETTING_OPACITY: &str = "lyrics_opacity";

/// 解析布尔设置值：缺省或空值视为开启，`0` / `false` / `off` / `no` 视为关闭。
pub fn setting_enabled(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        None | Some("") => true,
        Some(v) => !matches!(
            v.to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
    }
}

fn saved_always_on_top(app: &AppHandle) -> bool {
    app.state::<crate::AppState>()
        .storage
        .get_setting(SETTING_ALWAYS_ON_TOP)
        .ok()
        .flatten()
        .as_deref()
        .map(|v| setting_enabled(Some(v)))
        .unwrap_or(true)
}

/// 将始终置顶开关应用到歌词窗口（窗口隐藏时设置也会保留到下次显示）。
pub fn apply_always_on_top(app: &AppHandle, enabled: bool) {
    if let Some(window) = app.get_webview_window(LYRICS_LABEL) {
        if let Err(err) = window.set_always_on_top(enabled) {
            eprintln!("failed to apply lyrics always-on-top={enabled}: {err}");
        }
    }
}

/// 启动时把持久化的置顶设置应用到歌词窗口。
pub fn apply_saved_always_on_top(app: &AppHandle) {
    apply_always_on_top(app, saved_always_on_top(app));
}

pub fn toggle(app: &AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window(LYRICS_LABEL)
        .ok_or_else(|| "lyrics window not found".to_string())?;

    let visible = window.is_visible().map_err(|e| e.to_string())?;
    if visible {
        window.hide().map_err(|e| e.to_string())?;
        return Ok(false);
    }

    place_bottom_center(&window);
    window.show().map_err(|e| e.to_string())?;
    // 显示后重新应用置顶设置，确保窗口位于其他应用之上
    let _ = window.set_always_on_top(saved_always_on_top(app));
    Ok(true)
}

fn place_bottom_center(window: &WebviewWindow) {
    let monitor = match window.current_monitor() {
        Ok(Some(monitor)) => Some(monitor),
        _ => window.primary_monitor().ok().flatten(),
    };
    let Some(monitor) = monitor else {
        return;
    };
    let Ok(window_size) = window.outer_size() else {
        return;
    };

    let m_pos = monitor.position();
    let m_size = monitor.size();
    let x = m_pos.x as i64 + (m_size.width as i64 - window_size.width as i64) / 2;
    let y = m_pos.y as i64 + m_size.height as i64 - window_size.height as i64 - 110;

    // Wayland 下合成器不允许客户端全局定位，失败时静默忽略
    let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
}

#[cfg(test)]
mod tests {
    use super::setting_enabled;

    #[test]
    fn always_on_top_setting_parsing() {
        assert!(setting_enabled(None));
        assert!(setting_enabled(Some("")));
        assert!(setting_enabled(Some("1")));
        assert!(setting_enabled(Some("true")));
        assert!(!setting_enabled(Some("0")));
        assert!(!setting_enabled(Some("false")));
        assert!(!setting_enabled(Some(" OFF ")));
        assert!(!setting_enabled(Some("No")));
    }
}
