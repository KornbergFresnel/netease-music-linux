//! 网易云业务命令：前端通过 `invoke("ncm_*")` 调用（异步命令，不阻塞 UI 线程）。

use tauri::{AppHandle, State};

use crate::ncm_api::{
    Chart, LoginQr, Lyric, PlaylistDetail, PlaylistSummary, QrCheck, SearchResult, SessionInfo,
    Song, SongUrl,
};
use crate::AppState;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn ncm_session_info(state: State<'_, AppState>) -> Result<SessionInfo, String> {
    Ok(state.ncm.session_info().await)
}

#[tauri::command]
pub async fn ncm_login_qr_start(state: State<'_, AppState>) -> Result<LoginQr, String> {
    state.ncm.login_qr_start().await.map_err(err)
}

#[tauri::command]
pub async fn ncm_login_qr_check(
    state: State<'_, AppState>,
    key: String,
) -> Result<QrCheck, String> {
    state.ncm.login_qr_check(&key).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_logout(state: State<'_, AppState>) -> Result<(), String> {
    state.ncm.logout().await.map_err(err)
}

#[tauri::command]
pub async fn ncm_user_playlists(
    state: State<'_, AppState>,
    uid: Option<u64>,
) -> Result<Vec<PlaylistSummary>, String> {
    state.ncm.user_playlists(uid).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_playlist_detail(
    state: State<'_, AppState>,
    id: u64,
    limit: Option<usize>,
) -> Result<PlaylistDetail, String> {
    state.ncm.playlist_detail(id, limit).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_recommend_songs(state: State<'_, AppState>) -> Result<Vec<Song>, String> {
    state.ncm.recommend_songs().await.map_err(err)
}

#[tauri::command]
pub async fn ncm_toplist(state: State<'_, AppState>) -> Result<Vec<Chart>, String> {
    state.ncm.toplist().await.map_err(err)
}

#[tauri::command]
pub async fn ncm_search(
    state: State<'_, AppState>,
    keywords: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<SearchResult, String> {
    state
        .ncm
        .search(keywords.trim(), limit, offset)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn ncm_lyric(state: State<'_, AppState>, id: u64) -> Result<Lyric, String> {
    state.ncm.lyric(id).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_song_url(
    state: State<'_, AppState>,
    id: u64,
    level: Option<String>,
) -> Result<SongUrl, String> {
    state
        .ncm
        .song_url(id, level.as_deref().unwrap_or(crate::audio::DEFAULT_AUDIO_LEVEL))
        .await
        .map_err(err)
}

// ---------------------------------------------------------------------------
// Phase 5：私人 FM、红心与歌单管理
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ncm_personal_fm(state: State<'_, AppState>) -> Result<Vec<Song>, String> {
    state.ncm.personal_fm().await.map_err(err)
}

#[tauri::command]
pub async fn ncm_fm_trash(state: State<'_, AppState>, song_id: u64) -> Result<(), String> {
    state.ncm.fm_trash(song_id).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_liked_ids(
    state: State<'_, AppState>,
    uid: Option<u64>,
) -> Result<Vec<u64>, String> {
    state.ncm.liked_ids(uid).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_like_song(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: u64,
    like: bool,
) -> Result<(), String> {
    state.ncm.like_song(track_id, like).await.map_err(err)?;
    crate::ai::station::on_external_like(&app, track_id, like);
    Ok(())
}

#[tauri::command]
pub async fn ncm_playlist_create(
    state: State<'_, AppState>,
    name: String,
    privacy: Option<u32>,
) -> Result<PlaylistSummary, String> {
    state.ncm.create_playlist(&name, privacy).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_playlist_update(
    state: State<'_, AppState>,
    id: u64,
    name: Option<String>,
    desc: Option<String>,
) -> Result<(), String> {
    state
        .ncm
        .update_playlist(id, name.as_deref(), desc.as_deref())
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn ncm_playlist_delete(state: State<'_, AppState>, id: u64) -> Result<(), String> {
    state.ncm.delete_playlist(id).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_playlist_add_tracks(
    state: State<'_, AppState>,
    id: u64,
    track_ids: Vec<u64>,
) -> Result<(), String> {
    state.ncm.playlist_add_tracks(id, &track_ids).await.map_err(err)
}

#[tauri::command]
pub async fn ncm_playlist_remove_tracks(
    state: State<'_, AppState>,
    id: u64,
    track_ids: Vec<u64>,
) -> Result<(), String> {
    state
        .ncm
        .playlist_remove_tracks(id, &track_ids)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn ncm_song_detail(
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<Vec<Song>, String> {
    state.ncm.song_detail(&ids).await.map_err(err)
}
