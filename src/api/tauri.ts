import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type PlaybackStatus =
  | "idle"
  | "buffering"
  | "playing"
  | "paused"
  | "stopped"
  | "error";

export type RepeatMode = "off" | "one" | "all";

export interface Track {
  id: number;
  name: string;
  artists: string;
  album: string;
  cover_url: string | null;
  duration_ms: number;
  /** 本地音乐文件绝对路径；存在时由 Rust 端直接解码播放（不走网易云接口与缓存） */
  local_path?: string | null;
}

export interface PlayerState {
  status: PlaybackStatus;
  track: Track | null;
  position_ms: number;
  duration_ms: number;
  volume: number;
  muted: boolean;
  repeat_mode: RepeatMode;
  shuffle: boolean;
  queue: Track[];
  current_index: number | null;
  /** 播放失败时的用户可读错误信息（status === "error" 时有效） */
  error: string | null;
}

export interface AppInfo {
  name: string;
  version: string;
  session_type: string;
  is_wayland: boolean;
  config_dir: string;
  data_dir: string;
  cache_dir: string;
}

// ---------------------------------------------------------------------------
// 网易云协议层类型（与 Rust `ncm_api::models` 一一对应）
// ---------------------------------------------------------------------------

export interface UserProfile {
  user_id: number;
  nickname: string;
  avatar_url: string;
  vip_type: number;
}

export interface PlaylistSummary {
  id: number;
  name: string;
  cover_url: string;
  track_count: number;
  play_count: number;
  creator_nickname: string;
  /** 创建者用户 ID（用于判断是否为当前用户自己的歌单） */
  creator_id: number;
  description: string;
  /** 5 = 我喜欢的音乐（红心歌单） */
  special_type: number;
}

export interface Song {
  id: number;
  name: string;
  artists: string;
  album: string;
  album_id: number;
  cover_url: string;
  duration_ms: number;
  /** 0 免费 / 1 VIP / 4 购买专辑 / 8 低音质免费等 */
  fee: number;
  alias: string;
}

export interface PlaylistDetail {
  playlist: PlaylistSummary;
  tracks: Song[];
  /** 歌单完整曲目数（tracks 可能因 limit 被截断） */
  total: number;
}

export interface SearchResult {
  songs: Song[];
  song_count: number;
  has_more: boolean;
}

export interface Chart {
  id: number;
  name: string;
  cover_url: string;
  update_frequency: string;
  description: string;
  track_count: number;
  play_count: number;
}

export interface Lyric {
  lrc: string;
  tlyric: string;
  /** 逐字歌词（yrc），可能为空 */
  yrc: string;
}

export interface LoginQr {
  key: string;
  url: string;
}

export interface QrCheck {
  /** 800 过期 / 801 等待扫码 / 802 已扫码待确认 / 803 登录成功 */
  code: number;
  message: string;
  nickname: string | null;
  avatar_url: string | null;
  user: UserProfile | null;
}

export type StorageKind = "keyring" | "file";

export interface SessionInfo {
  logged_in: boolean;
  user: UserProfile | null;
  storage: StorageKind | null;
}

export interface SongUrl {
  url: string | null;
  level: string;
  br: number;
  size: number;
  kind: string;
  message: string;
}

export interface CacheStats {
  audio_bytes: number;
  audio_files: number;
  cover_bytes: number;
  cover_files: number;
  total_bytes: number;
}

export type CacheKind = "audio" | "cover" | "all";

export interface LocalTrack {
  id: number;
  path: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  file_name: string;
  /** 提取到 `<data>/local_covers` 的内嵌封面路径，无封面为 null */
  cover_path: string | null;
}

export interface LocalScanResult {
  dirs: string[];
  tracks: LocalTrack[];
  errors: string[];
}

// ---------------------------------------------------------------------------
// AI 服务与 AI 推歌台
// ---------------------------------------------------------------------------

export interface LlmConfigView {
  base_url: string;
  model: string;
  has_api_key: boolean;
}

export interface TasteProfile {
  summary: string;
  favorite_artists: string[];
  keywords: string[];
  avoid: string[];
}

export type FeedbackKind = "like" | "dislike" | "skip" | "unavailable";

export interface StationPick {
  song: Song;
  reason: string;
}

export interface StationHistoryItem {
  song: Song;
  reason: string;
  feedback: FeedbackKind | null;
  played_at: number;
}

export interface AiStationSnapshot {
  /** 快照版本号：每次生成严格递增，用于丢弃乱序到达的旧快照 */
  revision: number;
  /** AI 服务是否已配置完整（服务地址、模型、密钥） */
  configured: boolean;
  has_seeds: boolean;
  seed_playlists: number[];
  seed_songs: number[];
  profile: TasteProfile | null;
  /** 正在准备偏好或挑选首批歌曲（暖启动 / 恢复播放） */
  warming: boolean;
  warming_text: string | null;
  /** 推歌台当前是否掌控播放队列 */
  active: boolean;
  /** 正在后台挑选下一批歌曲 */
  fetching: boolean;
  /** 正在根据反馈更新口味画像 */
  updating_profile: boolean;
  current: StationPick | null;
  current_feedback: FeedbackKind | null;
  queue: StationPick[];
  history: StationHistoryItem[];
  error: string | null;
}

export const tauri = {
  appInfo: () => invoke<AppInfo>("app_info"),

  playerGetState: () => invoke<PlayerState>("player_get_state"),
  playerTogglePlay: () => invoke<PlayerState>("player_toggle_play"),
  playerNext: () => invoke<PlayerState>("player_next"),
  playerPrev: () => invoke<PlayerState>("player_prev"),
  playerPlayQueue: (tracks: Track[], startIndex = 0) =>
    invoke<PlayerState>("player_play_queue", { tracks, startIndex }),
  playerSeek: (positionMs: number) => invoke<PlayerState>("player_seek", { positionMs }),
  playerSetVolume: (volume: number) => invoke<PlayerState>("player_set_volume", { volume }),
  playerToggleShuffle: () => invoke<PlayerState>("player_toggle_shuffle"),
  playerCycleRepeat: () => invoke<PlayerState>("player_cycle_repeat"),

  lyricsToggle: () => invoke<boolean>("lyrics_toggle"),

  settingsGetAll: () => invoke<Record<string, string>>("settings_get_all"),
  settingsSet: (key: string, value: string) => invoke<void>("settings_set", { key, value }),

  cacheStats: () => invoke<CacheStats>("cache_stats"),
  cacheClear: (kind: CacheKind = "all") => invoke<CacheStats>("cache_clear", { kind }),
  /** 设置网络代理；传 null / 空字符串恢复直连。返回规范化后的代理地址（直连为 null）。 */
  proxySet: (proxyUrl: string | null) => invoke<string | null>("proxy_set", { proxyUrl }),

  ncmSessionInfo: () => invoke<SessionInfo>("ncm_session_info"),
  ncmLoginQrStart: () => invoke<LoginQr>("ncm_login_qr_start"),
  ncmLoginQrCheck: (key: string) => invoke<QrCheck>("ncm_login_qr_check", { key }),
  ncmLogout: () => invoke<void>("ncm_logout"),
  ncmUserPlaylists: (uid?: number) =>
    invoke<PlaylistSummary[]>("ncm_user_playlists", { uid: uid ?? null }),
  ncmPlaylistDetail: (id: number, limit?: number) =>
    invoke<PlaylistDetail>("ncm_playlist_detail", { id, limit: limit ?? null }),
  ncmRecommendSongs: () => invoke<Song[]>("ncm_recommend_songs"),
  ncmToplist: () => invoke<Chart[]>("ncm_toplist"),
  ncmSearch: (keywords: string, limit = 30, offset = 0) =>
    invoke<SearchResult>("ncm_search", { keywords, limit, offset }),
  ncmLyric: (id: number) => invoke<Lyric>("ncm_lyric", { id }),
  ncmSongUrl: (id: number, level = "standard") =>
    invoke<SongUrl>("ncm_song_url", { id, level }),
  ncmSongDetail: (ids: number[]) => invoke<Song[]>("ncm_song_detail", { ids }),

  // Phase 5：私人 FM、红心与歌单管理
  ncmPersonalFm: () => invoke<Song[]>("ncm_personal_fm"),
  ncmFmTrash: (songId: number) => invoke<void>("ncm_fm_trash", { songId }),
  ncmLikedIds: (uid?: number) => invoke<number[]>("ncm_liked_ids", { uid: uid ?? null }),
  ncmLikeSong: (trackId: number, like: boolean) =>
    invoke<void>("ncm_like_song", { trackId, like }),
  ncmPlaylistCreate: (name: string, privacy = 0) =>
    invoke<PlaylistSummary>("ncm_playlist_create", { name, privacy }),
  ncmPlaylistUpdate: (id: number, patch: { name?: string; desc?: string }) =>
    invoke<void>("ncm_playlist_update", {
      id,
      name: patch.name ?? null,
      desc: patch.desc ?? null,
    }),
  ncmPlaylistDelete: (id: number) => invoke<void>("ncm_playlist_delete", { id }),
  ncmPlaylistAddTracks: (id: number, trackIds: number[]) =>
    invoke<void>("ncm_playlist_add_tracks", { id, trackIds }),
  ncmPlaylistRemoveTracks: (id: number, trackIds: number[]) =>
    invoke<void>("ncm_playlist_remove_tracks", { id, trackIds }),

  // Phase 5：本地音乐
  localMusicDirs: () => invoke<string[]>("local_music_dirs"),
  localMusicSetDirs: (dirs: string[]) => invoke<string[]>("local_music_set_dirs", { dirs }),
  localMusicScan: (dirs?: string[]) =>
    invoke<LocalScanResult>("local_music_scan", { dirs: dirs ?? null }),
  localMusicReadFiles: (paths: string[]) =>
    invoke<LocalTrack[]>("local_music_read_files", { paths }),

  // 外部唤起（协议 / 文件关联）
  deeplinkTakePending: () => invoke<string[]>("deeplink_take_pending"),

  // AI 服务配置
  llmGetConfig: () => invoke<LlmConfigView>("llm_get_config"),
  llmSetConfig: (baseUrl: string, model: string) =>
    invoke<LlmConfigView>("llm_set_config", { baseUrl, model }),
  llmSetApiKey: (apiKey: string) => invoke<LlmConfigView>("llm_set_api_key", { apiKey }),
  llmClearApiKey: () => invoke<LlmConfigView>("llm_clear_api_key"),
  llmTest: () => invoke<string>("llm_test"),

  // AI 推歌台
  aiStationSnapshot: () => invoke<AiStationSnapshot>("ai_station_snapshot"),
  aiStationInitialize: (playlistIds: number[], songIds: number[]) =>
    invoke<AiStationSnapshot>("ai_station_initialize", { playlistIds, songIds }),
  aiStationStart: () => invoke<AiStationSnapshot>("ai_station_start"),
  aiStationReset: () => invoke<AiStationSnapshot>("ai_station_reset"),
  aiStationLike: (songId: number, liked: boolean) =>
    invoke<AiStationSnapshot>("ai_station_like", { songId, liked }),
  aiStationDislike: (songId: number) =>
    invoke<AiStationSnapshot>("ai_station_dislike", { songId }),
  aiStationSkip: () => invoke<AiStationSnapshot>("ai_station_skip"),
};

/** 订阅播放器状态推送（Rust 侧每 250ms 或状态变化时发出） */
export function onPlayerState(handler: (state: PlayerState) => void): Promise<UnlistenFn> {
  return listen<PlayerState>("player://state", (event) => handler(event.payload));
}

/** 订阅系统托盘菜单触发的播放动作 */
export function onTrayAction(handler: (action: string) => void): Promise<UnlistenFn> {
  return listen<string>("tray://action", (event) => handler(event.payload));
}

/** 收到外部打开请求（`netease://` 链接 / 本地音频文件）时触发；通过 `deeplinkTakePending` 取实际参数 */
export function onDeeplinkOpen(handler: () => void): Promise<UnlistenFn> {
  return listen("deeplink://open", () => handler());
}

export interface SettingsChange {
  key: string;
  value: string;
}

/** 订阅设置变更（设置页与桌面歌词窗口之间实时同步，例如置顶开关与不透明度） */
export function onSettingsChanged(
  handler: (change: SettingsChange) => void,
): Promise<UnlistenFn> {
  return listen<SettingsChange>("settings://changed", (event) => handler(event.payload));
}

/** 订阅 AI 推歌台状态变化（偏好更新、切歌、队列补充等） */
export function onAiStationState(
  handler: (state: AiStationSnapshot) => void,
): Promise<UnlistenFn> {
  return listen<AiStationSnapshot>("ai://state", (event) => handler(event.payload));
}
