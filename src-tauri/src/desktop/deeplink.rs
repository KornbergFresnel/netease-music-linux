//! 外部唤起处理：`netease://` 协议链接与本地音频文件参数。
//!
//! - 首次启动参数与单实例回调（第二实例转发）统一经过 [`handle_args`]；
//! - 有效参数进入 `AppState.pending_open` 队列并广播 `deeplink://open` 事件，
//!   前端通过 `deeplink_take_pending` 命令原子取走队列（挂载时 + 收到事件时各取一次），
//!   避免前端尚未监听事件时丢失启动参数。

use std::path::Path;

use tauri::{AppHandle, Emitter, Manager};

use crate::local_music::is_supported_audio;
use crate::AppState;

pub const DEEPLINK_EVENT: &str = "deeplink://open";

/// 从命令行参数中提取 `netease://` URL 与受支持的本地音频文件路径。
pub fn extract_open_targets(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for arg in args {
        let trimmed = arg.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let is_url = trimmed.len() >= 10 && trimmed[..10].eq_ignore_ascii_case("netease://");
        let path = Path::new(trimmed);
        let is_file = path.is_file() && is_supported_audio(path);
        if is_url || is_file {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// 将外部参数排队并通知前端处理。
pub fn handle_args(app: &AppHandle, args: &[String]) {
    let targets = extract_open_targets(args);
    if targets.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        state
            .pending_open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(targets);
        let _ = app.emit(DEEPLINK_EVENT, ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_urls_and_existing_audio_files() {
        let dir = std::env::temp_dir().join(format!("netease_deeplink_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let song = dir.join("a.mp3");
        let text = dir.join("b.txt");
        std::fs::write(&song, b"").unwrap();
        std::fs::write(&text, b"").unwrap();
        let args = vec![
            "/usr/bin/netease-linux".to_string(),
            "--flag".to_string(),
            "netease://playlist/123".to_string(),
            "NETEASE://song/456".to_string(),
            song.to_string_lossy().to_string(),
            text.to_string_lossy().to_string(),
            dir.join("missing.mp3").to_string_lossy().to_string(),
        ];
        let targets = extract_open_targets(&args);
        assert_eq!(
            targets,
            vec![
                "netease://playlist/123".to_string(),
                "NETEASE://song/456".to_string(),
                song.to_string_lossy().to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
