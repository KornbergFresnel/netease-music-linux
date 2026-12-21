//! AI 服务配置与 AI 推歌台命令。

use tauri::{AppHandle, State};

use crate::ai::llm::LlmConfigView;
use crate::ai::station::AiStationSnapshot;
use crate::AppState;

// ----------------------------------------------------------------------
// AI 服务配置
// ----------------------------------------------------------------------

#[tauri::command]
pub fn llm_get_config(state: State<'_, AppState>) -> LlmConfigView {
    state.llm.config_view(&state.storage)
}

#[tauri::command]
pub fn llm_set_config(
    state: State<'_, AppState>,
    base_url: String,
    model: String,
) -> Result<LlmConfigView, String> {
    state.llm.set_config(&state.storage, &base_url, &model)
}

#[tauri::command]
pub fn llm_set_api_key(
    state: State<'_, AppState>,
    api_key: String,
) -> Result<LlmConfigView, String> {
    state.llm.set_api_key(&api_key)?;
    Ok(state.llm.config_view(&state.storage))
}

#[tauri::command]
pub fn llm_clear_api_key(state: State<'_, AppState>) -> LlmConfigView {
    state.llm.clear_api_key();
    state.llm.config_view(&state.storage)
}

#[tauri::command]
pub async fn llm_test(state: State<'_, AppState>) -> Result<String, String> {
    let config = state.llm.resolve_config(&state.storage)?;
    state
        .llm
        .chat(
            &config,
            "你是一个连接测试助手。",
            "请只回复：连接成功",
        )
        .await
}

// ----------------------------------------------------------------------
// AI 推歌台
// ----------------------------------------------------------------------

#[tauri::command]
pub fn ai_station_snapshot(state: State<'_, AppState>) -> AiStationSnapshot {
    state.ai_station.snapshot(state.inner())
}

#[tauri::command]
pub async fn ai_station_initialize(
    app: AppHandle,
    state: State<'_, AppState>,
    playlist_ids: Vec<u64>,
    song_ids: Vec<u64>,
) -> Result<AiStationSnapshot, String> {
    let session = state.ncm.session_info().await;
    if !session.logged_in {
        return Err("请先登录网易云音乐".into());
    }
    if !state.llm.is_configured(&state.storage) {
        return Err("请先在「设置 → AI 服务」中完成配置".into());
    }
    state
        .ai_station
        .initialize(&app, playlist_ids, song_ids)
}

#[tauri::command]
pub fn ai_station_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiStationSnapshot, String> {
    state.ai_station.start(&app)
}

#[tauri::command]
pub fn ai_station_reset(app: AppHandle, state: State<'_, AppState>) -> AiStationSnapshot {
    state.ai_station.reset(&app)
}

#[tauri::command]
pub async fn ai_station_like(
    app: AppHandle,
    state: State<'_, AppState>,
    song_id: u64,
    liked: bool,
) -> Result<AiStationSnapshot, String> {
    state.ai_station.like(&app, song_id, liked).await
}

#[tauri::command]
pub fn ai_station_dislike(
    app: AppHandle,
    state: State<'_, AppState>,
    song_id: u64,
) -> Result<AiStationSnapshot, String> {
    state.ai_station.dislike(&app, song_id)
}

#[tauri::command]
pub fn ai_station_skip(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiStationSnapshot, String> {
    state.ai_station.skip(&app)
}
