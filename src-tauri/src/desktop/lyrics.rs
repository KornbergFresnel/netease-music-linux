//! 桌面歌词独立窗口（`lyrics`）：透明、无边框、置顶、不占任务栏。
//!
//! - X11：可进一步启用 `set_ignore_cursor_events(true)` 实现鼠标穿透。
//! - Wayland：Tauri 的鼠标穿透走 GTK/wry 路径并不可靠，且全局定位/置顶可能被
//!   合成器忽略；因此保持“可拖动、不穿透”的悬浮窗形态（与方案文档一致）。
//!
//! 位置：首次显示时放在主显示器底部居中；Wayland 下 `set_position` 可能无效，忽略错误即可。

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};

pub const LYRICS_LABEL: &str = "lyrics";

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
    let _ = window.set_always_on_top(true);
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
