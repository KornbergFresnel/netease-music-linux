//! 播放控制命令：委托给 `audio` 模块，由其驱动真实音频引擎并广播 `player://state`。

use tauri::{AppHandle, State};

use crate::audio::{self, PlayerState, Track};
use crate::AppState;

#[tauri::command]
pub fn player_get_state(state: State<'_, AppState>) -> PlayerState {
    audio::snapshot(state.inner())
}

#[tauri::command]
pub fn player_toggle_play(app: AppHandle, state: State<'_, AppState>) -> PlayerState {
    audio::toggle_play(&app, state.inner())
}

#[tauri::command]
pub fn player_next(app: AppHandle, state: State<'_, AppState>) -> PlayerState {
    audio::next(&app, state.inner())
}

#[tauri::command]
pub fn player_prev(app: AppHandle, state: State<'_, AppState>) -> PlayerState {
    audio::prev(&app, state.inner())
}

/// 以真实曲目列表替换队列并开始播放（前端列表点击曲目时调用）。
#[tauri::command]
pub fn player_play_queue(
    app: AppHandle,
    state: State<'_, AppState>,
    tracks: Vec<Track>,
    start_index: Option<usize>,
) -> PlayerState {
    if !tracks.is_empty() {
        // 用户在前端播放了其他队列 → AI 推歌台让出播放控制权
        crate::ai::station::on_external_queue(&app);
    }
    audio::play_queue(&app, state.inner(), tracks, start_index.unwrap_or(0))
}

#[tauri::command]
pub fn player_seek(app: AppHandle, state: State<'_, AppState>, position_ms: u64) -> PlayerState {
    audio::seek(&app, state.inner(), position_ms)
}

#[tauri::command]
pub fn player_set_volume(app: AppHandle, state: State<'_, AppState>, volume: f32) -> PlayerState {
    audio::set_volume(&app, state.inner(), volume)
}

#[tauri::command]
pub fn player_toggle_shuffle(app: AppHandle, state: State<'_, AppState>) -> PlayerState {
    audio::toggle_shuffle(&app, state.inner())
}

#[tauri::command]
pub fn player_cycle_repeat(app: AppHandle, state: State<'_, AppState>) -> PlayerState {
    audio::cycle_repeat(&app, state.inner())
}
