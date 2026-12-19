//! 本地音乐命令：目录配置、扫描与指定文件读取。

use std::path::PathBuf;

use tauri::State;

use crate::local_music::{self, LocalScanResult, LocalTrack, LOCAL_COVERS_DIR};
use crate::AppState;

fn covers_dir(state: &AppState) -> PathBuf {
    state.storage.data_dir().join(LOCAL_COVERS_DIR)
}

#[tauri::command]
pub fn local_music_dirs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(local_music::load_dirs(&state.storage))
}

/// 保存音乐扫描目录（规范化并去重）。
#[tauri::command]
pub fn local_music_set_dirs(
    state: State<'_, AppState>,
    dirs: Vec<String>,
) -> Result<Vec<String>, String> {
    local_music::save_dirs(&state.storage, &dirs)
}

/// 扫描音乐目录。传入 `dirs` 时先持久化再扫描；不传则使用已保存/默认目录。
#[tauri::command]
pub async fn local_music_scan(
    state: State<'_, AppState>,
    dirs: Option<Vec<String>>,
) -> Result<LocalScanResult, String> {
    let (target_dirs, covers) = match dirs {
        Some(dirs) => (local_music::save_dirs(&state.storage, &dirs)?, covers_dir(&state)),
        None => (local_music::load_dirs(&state.storage), covers_dir(&state)),
    };
    tauri::async_runtime::spawn_blocking(move || local_music::scan_dirs(&target_dirs, &covers))
        .await
        .map_err(|e| format!("扫描任务失败：{e}"))
}

/// 读取指定音频文件（文件关联 / `netease://` 外部唤醒时使用）。
#[tauri::command]
pub async fn local_music_read_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<LocalTrack>, String> {
    let covers = covers_dir(&state);
    tauri::async_runtime::spawn_blocking(move || local_music::read_files(&paths, &covers))
        .await
        .map_err(|e| format!("读取任务失败：{e}"))?
}
