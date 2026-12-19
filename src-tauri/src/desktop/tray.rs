//! 系统托盘（libayatana-appindicator3 / StatusNotifierItem）。
//!
//! Linux 限制：`TrayIconEvent::Click` 不会触发，左键点击只会弹出菜单，因此采用
//! **菜单优先**的设计（显示/隐藏主窗口、播放控制、桌面歌词、退出）。
//! GNOME 需安装 AppIndicator 扩展才能看到托盘图标；KDE / XFCE / Cinnamon / MATE 开箱可用。
//! 若未来需要左键单击直接切换主窗口，可改用 `ksni` crate 替换本模块的 Linux 后端。

use std::sync::atomic::Ordering;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};

use crate::desktop::lyrics;
use crate::AppState;

pub const TRAY_ACTION_EVENT: &str = "tray://action";

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let show_hide = MenuItem::with_id(app, "show_hide", "显示 / 隐藏主窗口", true, None::<&str>)?;
    let play_pause = MenuItem::with_id(app, "play_pause", "播放 / 暂停", true, None::<&str>)?;
    let prev = MenuItem::with_id(app, "prev", "上一首", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", "下一首", true, None::<&str>)?;
    let lyrics_toggle = MenuItem::with_id(app, "lyrics", "桌面歌词", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_hide,
            &play_pause,
            &prev,
            &next,
            &lyrics_toggle,
            &separator,
            &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("网易云音乐")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show_hide" => toggle_main_window(app),
            "play_pause" => {
                let _ = app.emit(TRAY_ACTION_EVENT, "toggle_play");
            }
            "prev" => {
                let _ = app.emit(TRAY_ACTION_EVENT, "prev");
            }
            "next" => {
                let _ = app.emit(TRAY_ACTION_EVENT, "next");
            }
            "lyrics" => {
                if let Err(err) = lyrics::toggle(app) {
                    eprintln!("failed to toggle lyrics window: {err}");
                }
            }
            "quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.quitting.store(true, Ordering::SeqCst);
                }
                app.exit(0);
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
    } else {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
