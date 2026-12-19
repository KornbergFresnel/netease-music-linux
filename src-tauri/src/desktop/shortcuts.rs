//! 全局快捷键：媒体键（播放/暂停、上一首、下一首、停止）与可选的 Ctrl+Alt 组合键。
//!
//! 注册失败（Wayland 下 X11 grab 不可用 / 快捷键被其他程序占用）只记录日志，不影响应用运行；
//! GNOME 等桌面环境下媒体键通常还会通过 MPRIS2 转发，因此功能不会因此缺失。

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{
    Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutEvent, ShortcutState,
};

use crate::audio;
use crate::desktop;
use crate::AppState;

/// 媒体键：与键盘上的 Play/Pause、Next、Previous、Stop 对应。
pub const MEDIA_SHORTCUTS: [&str; 4] = [
    "MediaPlayPause",
    "MediaTrackNext",
    "MediaTrackPrevious",
    "MediaStop",
];

/// 备用组合键（媒体键不可用或键盘没有媒体键时使用）。
pub const EXTRA_SHORTCUTS: [&str; 4] = [
    "Ctrl+Alt+Space",
    "Ctrl+Alt+Left",
    "Ctrl+Alt+Right",
    "Ctrl+Alt+KeyL",
];

/// 注册所有全局快捷键（插件已通过 `with_handler` 挂载 [`handle_event`]）。
pub fn setup(app: &AppHandle) {
    let mut registered = 0usize;
    let mut failed = 0usize;
    for name in MEDIA_SHORTCUTS.iter().chain(EXTRA_SHORTCUTS.iter()) {
        match app.global_shortcut().register(*name) {
            Ok(()) => registered += 1,
            Err(err) => {
                failed += 1;
                eprintln!("global shortcut `{name}` unavailable: {err}");
            }
        }
    }
    eprintln!("global shortcuts registered: {registered}, unavailable: {failed}");
}

/// 全局快捷键回调（由 tauri-plugin-global-shortcut 在主线程调用）。
pub fn handle_event(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let state = state.inner();
    let mods = shortcut.mods;
    let ctrl_alt = Modifiers::CONTROL | Modifiers::ALT;

    match (shortcut.key, mods == ctrl_alt) {
        (Code::MediaPlayPause, _) => {
            let _ = audio::toggle_play(app, state);
        }
        (Code::MediaTrackNext, _) => {
            let _ = audio::next(app, state);
        }
        (Code::MediaTrackPrevious, _) => {
            let _ = audio::prev(app, state);
        }
        (Code::MediaStop, _) => {
            let _ = audio::stop(app, state);
        }
        (Code::Space, true) => {
            let _ = audio::toggle_play(app, state);
        }
        (Code::ArrowLeft, true) => {
            let _ = audio::prev(app, state);
        }
        (Code::ArrowRight, true) => {
            let _ = audio::next(app, state);
        }
        (Code::KeyL, true) => {
            if let Err(err) = desktop::lyrics::toggle(app) {
                eprintln!("failed to toggle desktop lyrics via shortcut: {err}");
            }
        }
        _ => {}
    }
}
