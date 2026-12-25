// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    configure_webkit_renderer();
    prefer_x11_backend_on_wayland();
    netease_linux_lib::run()
}

/// 关闭 WebKitGTK 的 DMA-BUF 渲染器。
///
/// WebKitGTK 默认启用 DMA-BUF 渲染器，在部分 NVIDIA / EGL 驱动环境下可能无法创建
/// GBM EGL display，进程会直接中止（表现为点击应用图标偶尔打不开、没有任何窗口）。
/// 这里默认退出该渲染器以走兼容渲染路径；如需强制启用，可显式设置环境变量
/// `WEBKIT_DISABLE_DMABUF_RENDERER=0`。
#[cfg(target_os = "linux")]
fn configure_webkit_renderer() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(not(target_os = "linux"))]
fn configure_webkit_renderer() {}

/// 在 Wayland 会话中优先使用 X11（XWayland）后端。
///
/// Wayland 合成器不允许客户端设置 `keep-above`，GTK 的 `set_keep_above` 在 Wayland 后端下无效，
/// 桌面歌词窗口会被其他应用窗口遮挡。当系统提供 XWayland（存在 `DISPLAY`）时切换到 X11 后端，
/// 使「始终置顶」真正生效（XWayland 窗口的 `_NET_WM_STATE_ABOVE` 会被 Mutter 遵循）。
/// 如需强制使用原生 Wayland，可设置环境变量 `NETEASE_APP_NATIVE_WAYLAND=1`（此时置顶不可用）。
#[cfg(target_os = "linux")]
fn prefer_x11_backend_on_wayland() {
    let force_native = std::env::var("NETEASE_APP_NATIVE_WAYLAND")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    if force_native || std::env::var_os("GDK_BACKEND").is_some() {
        return;
    }
    let non_empty = |key: &str| {
        std::env::var_os(key)
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    };
    let on_wayland = non_empty("WAYLAND_DISPLAY")
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
    if on_wayland && non_empty("DISPLAY") {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

#[cfg(not(target_os = "linux"))]
fn prefer_x11_backend_on_wayland() {}
