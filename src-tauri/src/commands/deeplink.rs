//! 外部唤起队列命令。

use tauri::State;

use crate::AppState;

/// 取出并清空待处理的外部打开参数（`netease://` URL 或本地音频文件路径）。
#[tauri::command]
pub fn deeplink_take_pending(state: State<'_, AppState>) -> Vec<String> {
    let mut queue = state
        .pending_open
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *queue)
}
