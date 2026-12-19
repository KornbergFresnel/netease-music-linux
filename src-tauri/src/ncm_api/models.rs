//! 暴露给前端的数据模型（字段为 snake_case，与前端 TypeScript 类型一一对应）。

use serde::{Deserialize, Serialize};

use super::auth::StorageKind;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserProfile {
    pub user_id: u64,
    pub nickname: String,
    pub avatar_url: String,
    pub vip_type: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub id: u64,
    pub name: String,
    pub cover_url: String,
    pub track_count: u32,
    pub play_count: u64,
    pub creator_nickname: String,
    /// 创建者用户 ID（用于判断是否为当前用户自己的歌单）
    pub creator_id: u64,
    pub description: String,
    /// 5 = 我喜欢的音乐（红心歌单）
    pub special_type: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Song {
    pub id: u64,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub album_id: u64,
    pub cover_url: String,
    pub duration_ms: u64,
    /// 0 免费 / 1 VIP / 4 购买专辑 / 8 低音质免费等（网易云原始 fee 字段）
    pub fee: u32,
    /// 副标题（别名 / 译名）
    pub alias: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistDetail {
    pub playlist: PlaylistSummary,
    pub tracks: Vec<Song>,
    /// 歌单完整曲目数（tracks 可能因 limit 被截断）
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub songs: Vec<Song>,
    pub song_count: u64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chart {
    pub id: u64,
    pub name: String,
    pub cover_url: String,
    pub update_frequency: String,
    pub description: String,
    pub track_count: u32,
    pub play_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Lyric {
    pub lrc: String,
    pub tlyric: String,
    /// 逐字歌词（yrc），可能为空
    pub yrc: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoginQr {
    pub key: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QrCheck {
    /// 800 过期 / 801 等待扫码 / 802 已扫码待确认 / 803 登录成功
    pub code: i64,
    pub message: String,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    pub user: Option<UserProfile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub logged_in: bool,
    pub user: Option<UserProfile>,
    pub storage: Option<StorageKind>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SongUrl {
    pub url: Option<String>,
    pub level: String,
    pub br: u64,
    pub size: u64,
    pub kind: String,
    pub message: String,
}
