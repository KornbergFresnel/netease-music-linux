//! Ubuntu Desktop 集成：系统托盘、桌面歌词窗口、MPRIS2 D-Bus 媒体控制、切歌通知、全局快捷键。

pub mod deeplink;
pub mod lyrics;
pub mod mpris;
pub mod notifications;
pub mod shortcuts;
pub mod tray;

/// 当前图形会话类型（`wayland` / `x11` / `unknown`）。
pub fn session_type() -> String {
    std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into())
}

pub fn is_wayland() -> bool {
    session_type().eq_ignore_ascii_case("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}
