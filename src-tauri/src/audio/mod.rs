//! 播放状态机与异步加载管线。
//!
//! - [`engine::AudioEngine`]：rodio（symphonia 解码 + cpal 输出）封装，负责真实发声与进度。
//! - [`cache::AudioCache`]：根据播放地址流式下载音频到本地缓存（`<cache>/audio`）。
//! - 本模块：维护 `PlayerState`，把 播放/暂停/Seek/音量/切歌/循环/随机 等命令映射到引擎，
//!   并在 tokio 任务里完成「解析播放地址 → 下载/命中缓存 → 解码播放」。
//!
//! 并发控制：
//! - `AppState.load_seq` 单调递增，每次发起新加载都会自增；异步加载在关键步骤后比对序号，
//!   过期请求直接丢弃（快速连续切歌时不会出现旧曲目覆盖新曲目）。
//! - `AudioEngine::load_token` 与 `load_seq` 同步，确保只有最新请求能把播放器装入引擎。
//! - 所有状态修改与 `player://state` 广播都在持有 `player` 互斥锁时完成，保证事件顺序。

pub mod cache;
pub mod engine;
pub mod prefetch;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::MutexGuard;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tauri::{AppHandle, Emitter, Manager};

use crate::storage::Storage;
use crate::AppState;
pub use cache::AudioCache;
pub use engine::{AudioEngine, LoadOutcome};

pub const PLAYER_STATE_EVENT: &str = "player://state";
pub const TICK_MS: u64 = 250;
/// 默认音质档位（exhigh = 极高，320k mp3；账号支持时无损可在设置中切换）。
pub const DEFAULT_AUDIO_LEVEL: &str = "exhigh";
pub const AUDIO_LEVELS: [&str; 4] = ["standard", "higher", "exhigh", "lossless"];
pub const AUDIO_LEVEL_SETTING_KEY: &str = "audio_level";
/// 音频缓存上限设置项（单位 MB，0 表示不限制）。
pub const CACHE_LIMIT_SETTING_KEY: &str = "cache_limit_mb";
pub const DEFAULT_CACHE_LIMIT_MB: u64 = 1024;
/// 歌曲渐入渐出时长设置项（毫秒，0 表示关闭）。
pub const FADE_SETTING_KEY: &str = "audio_fade_ms";
/// 默认渐入渐出时长（毫秒）。
pub const DEFAULT_FADE_MS: u64 = 1000;
/// 渐入渐出时长上限（毫秒）。
pub const MAX_FADE_MS: u64 = 5000;

#[derive(Debug, Error)]
pub enum PlaybackError {
    #[error("{0}")]
    Message(String),
    #[error("已取消")]
    Cancelled,
    #[error("网络错误：{0}")]
    Network(#[from] reqwest::Error),
    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("音频解码失败：{0}")]
    Decode(String),
    #[error("音频输出设备不可用：{0}")]
    Output(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub duration_ms: u64,
    /// 本地音乐文件的绝对路径；存在时直接从磁盘解码播放，不经过网易云接口与缓存。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackStatus {
    Idle,
    Buffering,
    Playing,
    Paused,
    Stopped,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    Off,
    One,
    All,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerState {
    pub status: PlaybackStatus,
    pub track: Option<Track>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub volume: f32,
    pub muted: bool,
    pub repeat_mode: RepeatMode,
    pub shuffle: bool,
    pub queue: Vec<Track>,
    pub current_index: Option<usize>,
    /// 播放失败时的用户可读错误信息（status == Error 时有效）。
    pub error: Option<String>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            track: None,
            position_ms: 0,
            duration_ms: 0,
            volume: 0.8,
            muted: false,
            repeat_mode: RepeatMode::Off,
            shuffle: false,
            queue: Vec::new(),
            current_index: None,
            error: None,
        }
    }
}

impl PlayerState {
    /// 随机模式下随机取一个不同于当前的索引；顺序模式取下一个（循环回绕）。
    pub fn next_index(&self) -> usize {
        let len = self.queue.len();
        if len == 0 {
            return 0;
        }
        let current = self.current_index.unwrap_or(0);
        if self.shuffle && len > 1 {
            use rand::Rng;
            let mut idx = rand::thread_rng().gen_range(0..len - 1);
            if idx >= current {
                idx += 1;
            }
            idx
        } else {
            (current + 1) % len
        }
    }

    pub fn prev_index(&self) -> usize {
        let len = self.queue.len();
        if len == 0 {
            return 0;
        }
        let current = self.current_index.unwrap_or(0);
        (current + len - 1) % len
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = self.volume == 0.0;
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = match self.repeat_mode {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
    }
}

/// 读取设置中的音质档位，非法值回退到默认档位。
pub fn current_level(storage: &Storage) -> String {
    match storage.get_setting(AUDIO_LEVEL_SETTING_KEY).ok().flatten() {
        Some(level) if AUDIO_LEVELS.contains(&level.as_str()) => level,
        _ => DEFAULT_AUDIO_LEVEL.to_string(),
    }
}

/// 解析渐入渐出时长设置：缺省/非法值回退到默认值，负数按关闭处理，过大值截断。
pub fn parse_fade_ms(raw: Option<&str>) -> u64 {
    match raw
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<i64>().ok())
    {
        Some(ms) if ms <= 0 => 0,
        Some(ms) => (ms as u64).min(MAX_FADE_MS),
        None => DEFAULT_FADE_MS,
    }
}

/// 读取设置中的渐入渐出时长（毫秒）。
pub fn current_fade_ms(storage: &Storage) -> u64 {
    parse_fade_ms(storage.get_setting(FADE_SETTING_KEY).ok().flatten().as_deref())
}

/// 读取设置中的音频缓存上限（字节，0 表示不限制）。
pub(crate) fn cache_limit_bytes(storage: &Storage) -> u64 {
    let limit_mb = storage
        .get_setting(CACHE_LIMIT_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_CACHE_LIMIT_MB);
    limit_mb.saturating_mul(1024 * 1024)
}

fn lock_player(state: &AppState) -> MutexGuard<'_, PlayerState> {
    state.player.lock().unwrap_or_else(|e| e.into_inner())
}

fn emit(app: &AppHandle, snapshot: &PlayerState) {
    let _ = app.emit(PLAYER_STATE_EVENT, snapshot);
    crate::desktop::mpris::update_state(snapshot);
}

fn is_current(app: &AppHandle, seq: u64) -> bool {
    app.state::<AppState>()
        .load_seq
        .load(Ordering::SeqCst)
        == seq
}

pub fn snapshot(state: &AppState) -> PlayerState {
    lock_player(state).clone()
}

// ----------------------------------------------------------------------
// 播放控制（由 commands/player.rs 调用；返回最新状态，变化已广播）
// ----------------------------------------------------------------------

pub fn toggle_play(app: &AppHandle, state: &AppState) -> PlayerState {
    enum Action {
        None,
        Pause,
        Resume,
        Load,
    }
    let fade_ms = current_fade_ms(&state.storage);
    let (snapshot, action) = {
        let mut p = lock_player(state);
        let action = match p.status {
            PlaybackStatus::Playing => {
                p.status = PlaybackStatus::Paused;
                emit(app, &p);
                Action::Pause
            }
            PlaybackStatus::Paused => {
                if state.audio.has_player() {
                    p.status = PlaybackStatus::Playing;
                    emit(app, &p);
                    Action::Resume
                } else {
                    p.status = PlaybackStatus::Buffering;
                    p.error = None;
                    p.position_ms = 0;
                    Action::Load
                }
            }
            PlaybackStatus::Buffering => Action::None,
            PlaybackStatus::Idle | PlaybackStatus::Stopped | PlaybackStatus::Error => {
                if p.track.is_some() && !p.queue.is_empty() {
                    p.status = PlaybackStatus::Buffering;
                    p.error = None;
                    p.position_ms = 0;
                    Action::Load
                } else {
                    Action::None
                }
            }
        };
        (p.clone(), action)
    };

    match action {
        Action::None => snapshot,
        Action::Pause => {
            state.audio.pause_with_fade(fade_ms);
            snapshot
        }
        Action::Resume => {
            state.audio.resume_with_fade(fade_ms);
            snapshot
        }
        Action::Load => {
            dispatch_load(app, snapshot.clone(), 0);
            snapshot
        }
    }
}

pub fn next(app: &AppHandle, state: &AppState) -> PlayerState {
    let idx = {
        let p = lock_player(state);
        if p.queue.is_empty() {
            return p.clone();
        }
        p.next_index()
    };
    play_index(app, state, idx, 0)
}

pub fn prev(app: &AppHandle, state: &AppState) -> PlayerState {
    let (snapshot, restart) = {
        let mut p = lock_player(state);
        if p.queue.is_empty() {
            return p.clone();
        }
        // 播放超过 3 秒时「上一首」先回到本曲开头（常见播放器行为）
        if p.position_ms > 3_000 && matches!(p.status, PlaybackStatus::Playing | PlaybackStatus::Paused)
        {
            p.position_ms = 0;
            emit(app, &p);
            (p.clone(), true)
        } else {
            let idx = p.prev_index();
            let track = p.queue[idx].clone();
            p.current_index = Some(idx);
            p.duration_ms = track.duration_ms;
            p.track = Some(track);
            p.position_ms = 0;
            p.status = PlaybackStatus::Buffering;
            p.error = None;
            (p.clone(), false)
        }
    };

    if restart {
        if let Err(err) = state.audio.seek(0) {
            eprintln!("seek to start failed: {err}");
        }
        snapshot
    } else {
        dispatch_load(app, snapshot.clone(), 0);
        snapshot
    }
}

/// 以一组真实曲目替换播放队列，并从 `start_index` 开始播放。
pub fn play_queue(
    app: &AppHandle,
    state: &AppState,
    tracks: Vec<Track>,
    start_index: usize,
) -> PlayerState {
    if tracks.is_empty() {
        return snapshot(state);
    }
    let snapshot = {
        let mut p = lock_player(state);
        let idx = start_index.min(tracks.len() - 1);
        let track = tracks[idx].clone();
        p.queue = tracks;
        p.current_index = Some(idx);
        p.duration_ms = track.duration_ms;
        p.track = Some(track);
        p.position_ms = 0;
        p.status = PlaybackStatus::Buffering;
        p.error = None;
        p.clone()
    };
    dispatch_load(app, snapshot.clone(), 0);
    snapshot
}

/// 向播放队列末尾追加曲目（不打断当前播放），用于 AI 推歌台持续补充待播歌曲。
pub fn append_queue(app: &AppHandle, state: &AppState, tracks: Vec<Track>) -> PlayerState {
    if tracks.is_empty() {
        return snapshot(state);
    }
    let snapshot = {
        let mut p = lock_player(state);
        p.queue.extend(tracks);
        emit(app, &p);
        p.clone()
    };
    prefetch::refresh(app);
    snapshot
}

pub fn seek(app: &AppHandle, state: &AppState, position_ms: u64) -> PlayerState {
    let (snapshot, apply_engine) = {
        let mut p = lock_player(state);
        if p.track.is_none() {
            return p.clone();
        }
        let pos = if p.duration_ms > 0 {
            position_ms.min(p.duration_ms)
        } else {
            position_ms
        };
        let apply_engine = matches!(p.status, PlaybackStatus::Playing | PlaybackStatus::Paused);
        if apply_engine || p.status == PlaybackStatus::Stopped {
            p.position_ms = pos;
            emit(app, &p);
            (p.clone(), apply_engine)
        } else {
            // Buffering / Error / Idle 阶段忽略 Seek，避免与加载流程竞争。
            return p.clone();
        }
    };
    if apply_engine {
        state.audio.cancel_end_fade();
        if let Err(err) = state.audio.seek(snapshot.position_ms) {
            eprintln!("seek failed: {err}");
        }
    }
    snapshot
}

pub fn set_volume(app: &AppHandle, state: &AppState, volume: f32) -> PlayerState {
    let (snapshot, effective) = {
        let mut p = lock_player(state);
        p.set_volume(volume);
        let effective = if p.muted { 0.0 } else { p.volume };
        emit(app, &p);
        (p.clone(), effective)
    };
    state.audio.set_volume(effective);
    snapshot
}

pub fn toggle_shuffle(app: &AppHandle, state: &AppState) -> PlayerState {
    let snapshot = {
        let mut p = lock_player(state);
        p.toggle_shuffle();
        emit(app, &p);
        p.clone()
    };
    prefetch::refresh(app);
    snapshot
}

pub fn cycle_repeat(app: &AppHandle, state: &AppState) -> PlayerState {
    let snapshot = {
        let mut p = lock_player(state);
        p.cycle_repeat();
        emit(app, &p);
        p.clone()
    };
    prefetch::refresh(app);
    snapshot
}

/// 停止播放：保留队列与当前曲目，进度归零；再次播放会从头加载当前曲目。
pub fn stop(app: &AppHandle, state: &AppState) -> PlayerState {
    let snapshot = {
        let mut p = lock_player(state);
        if p.track.is_none() {
            return p.clone();
        }
        p.status = PlaybackStatus::Stopped;
        p.position_ms = 0;
        p.error = None;
        emit(app, &p);
        p.clone()
    };
    let fade_ms = current_fade_ms(&state.storage);
    let seq = state.load_seq.fetch_add(1, Ordering::SeqCst) + 1;
    state.audio.cancel_pending_with_fade(seq, fade_ms);
    prefetch::cancel(app);
    snapshot
}

/// 设置随机播放开关（供 MPRIS `Shuffle` 属性等外部控制）。
pub fn set_shuffle(app: &AppHandle, state: &AppState, shuffle: bool) -> PlayerState {
    let (snapshot, changed) = {
        let mut p = lock_player(state);
        let changed = p.shuffle != shuffle;
        if changed {
            p.shuffle = shuffle;
            emit(app, &p);
        }
        (p.clone(), changed)
    };
    if changed {
        prefetch::refresh(app);
    }
    snapshot
}

/// 设置循环模式（供 MPRIS `LoopStatus` 属性等外部控制）。
pub fn set_repeat_mode(app: &AppHandle, state: &AppState, mode: RepeatMode) -> PlayerState {
    let (snapshot, changed) = {
        let mut p = lock_player(state);
        let changed = p.repeat_mode != mode;
        if changed {
            p.repeat_mode = mode;
            emit(app, &p);
        }
        (p.clone(), changed)
    };
    if changed {
        prefetch::refresh(app);
    }
    snapshot
}

// ----------------------------------------------------------------------
// 加载管线
// ----------------------------------------------------------------------

/// 切换到队列中的 `index`（`play_index` 内部会重设曲目信息并开始加载）。
fn play_index(app: &AppHandle, state: &AppState, index: usize, start_ms: u64) -> PlayerState {
    let snapshot = {
        let mut p = lock_player(state);
        if p.queue.is_empty() {
            return p.clone();
        }
        let idx = index.min(p.queue.len() - 1);
        let track = p.queue[idx].clone();
        p.current_index = Some(idx);
        p.duration_ms = track.duration_ms;
        p.track = Some(track);
        p.position_ms = start_ms;
        p.status = PlaybackStatus::Buffering;
        p.error = None;
        p.clone()
    };
    dispatch_load(app, snapshot.clone(), start_ms);
    snapshot
}

/// 重新加载当前曲目（如曲末单曲循环或停止后重新播放）。
fn start_current(app: &AppHandle, state: &AppState, start_ms: u64) -> PlayerState {
    let snapshot = {
        let mut p = lock_player(state);
        if p.track.is_none() {
            return p.clone();
        }
        p.status = PlaybackStatus::Buffering;
        p.error = None;
        p.position_ms = start_ms;
        p.clone()
    };
    dispatch_load(app, snapshot.clone(), start_ms);
    snapshot
}

/// 递增加载序号、取消过期预加载、广播 Buffering 状态，并启动异步加载任务。
fn dispatch_load(app: &AppHandle, snapshot: PlayerState, start_ms: u64) {
    let Some(track) = snapshot.track.clone() else {
        return;
    };
    let track_id = track.id;
    let (seq, fade_ms) = {
        let state = app.state::<AppState>();
        let fade_ms = current_fade_ms(&state.storage);
        let seq = state.load_seq.fetch_add(1, Ordering::SeqCst) + 1;
        state.audio.begin_load(seq, fade_ms);
        (seq, fade_ms)
    };
    prefetch::cancel(app);
    emit(app, &snapshot);
    // 切歌发起即同步推歌台当前曲目，避免等待解码/缓存加载期间界面与实际播放错位
    crate::ai::station::on_track_switched(app, track_id);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        run_load(app, seq, track, start_ms, fade_ms).await;
    });
}

async fn run_load(app: AppHandle, seq: u64, track: Track, start_ms: u64, fade_ms: u64) {
    let (ncm, cache, audio, level, cache_limit_bytes) = {
        let state = app.state::<AppState>();
        (
            state.ncm.clone(),
            state.cache.clone(),
            state.audio.clone(),
            current_level(&state.storage),
            cache_limit_bytes(&state.storage),
        )
    };

    if !is_current(&app, seq) {
        return;
    }

    // 本地音乐：直接解码磁盘文件，不请求播放地址也不写入缓存
    if let Some(local) = track.local_path.as_ref() {
        let path = PathBuf::from(local);
        if !path.is_file() {
            finish_error(
                &app,
                seq,
                track.id,
                fade_ms,
                format!("本地文件不存在：{}", path.display()),
            );
            return;
        }
        match audio.load_file_with_fade(&path, start_ms, true, seq, fade_ms) {
            Ok(LoadOutcome::Cancelled) => {}
            Ok(LoadOutcome::Loaded(actual_ms)) => {
                finish_loaded(&app, seq, track.id, start_ms, actual_ms)
            }
            Err(err) => {
                finish_error(&app, seq, track.id, fade_ms, format!("播放失败：{err}"))
            }
        }
        return;
    }

    // 命中本地缓存时无需再请求播放地址（离线也可播放已缓存曲目）
    let path = if let Some(path) = cache.find_cached(track.id, &level) {
        path
    } else {
        let info = match ncm.song_url(track.id, &level).await {
            Ok(info) => info,
            Err(err) => {
                finish_error(
                    &app,
                    seq,
                    track.id,
                    fade_ms,
                    format!("获取播放地址失败：{err}"),
                );
                return;
            }
        };
        if !is_current(&app, seq) {
            return;
        }
        let Some(url) = info.url.clone() else {
            finish_error(
                &app,
                seq,
                track.id,
                fade_ms,
                "无法获取播放地址（可能需要 VIP 或暂无版权）".into(),
            );
            return;
        };
        let path = match cache.ensure(&url, track.id, &level, &info.kind).await {
            Ok(path) => path,
            Err(err) => {
                finish_error(
                    &app,
                    seq,
                    track.id,
                    fade_ms,
                    format!("加载音频失败：{err}"),
                );
                return;
            }
        };
        if cache_limit_bytes > 0 {
            let removed = cache.enforce_limit(cache_limit_bytes);
            if removed > 0 {
                eprintln!("audio cache pruned: removed {removed} file(s)");
            }
        }
        path
    };
    if !is_current(&app, seq) {
        return;
    }

    match audio.load_file_with_fade(&path, start_ms, true, seq, fade_ms) {
        Ok(LoadOutcome::Cancelled) => {}
        Ok(LoadOutcome::Loaded(actual_ms)) => {
            finish_loaded(&app, seq, track.id, start_ms, actual_ms)
        }
        Err(err) => {
            // 缓存文件损坏/不可读时删除，下一次播放会重新下载
            if matches!(&err, PlaybackError::Decode(_) | PlaybackError::Io(_)) {
                let _ = std::fs::remove_file(&path);
            }
            finish_error(&app, seq, track.id, fade_ms, format!("播放失败：{err}"));
        }
    }
}

fn finish_loaded(
    app: &AppHandle,
    seq: u64,
    track_id: u64,
    start_ms: u64,
    actual_ms: Option<u64>,
) {
    let state = app.state::<AppState>();
    let mut p = lock_player(&state);
    if state.load_seq.load(Ordering::SeqCst) != seq
        || p.track.as_ref().map(|t| t.id) != Some(track_id)
        || p.status != PlaybackStatus::Buffering
    {
        return;
    }
    p.status = PlaybackStatus::Playing;
    p.error = None;
    if let Some(ms) = actual_ms {
        if ms > 0 {
            p.duration_ms = ms;
        }
    }
    p.position_ms = if p.duration_ms > 0 {
        start_ms.min(p.duration_ms)
    } else {
        start_ms
    };
    emit(app, &p);
    let track = p.track.clone();
    drop(p);
    // 当前曲目开始播放后，后台预加载队列中接下来的曲目
    prefetch::refresh(app);
    if let Some(track) = track {
        crate::desktop::notifications::notify_track_started(app, &track);
    }
}

fn finish_error(app: &AppHandle, seq: u64, track_id: u64, fade_ms: u64, message: String) {
    let state = app.state::<AppState>();
    let mut p = lock_player(&state);
    if state.load_seq.load(Ordering::SeqCst) != seq
        || p.track.as_ref().map(|t| t.id) != Some(track_id)
        || p.status != PlaybackStatus::Buffering
    {
        return;
    }
    p.status = PlaybackStatus::Error;
    p.error = Some(message);
    emit(app, &p);
    drop(p);
    // 加载失败时旧曲目可能仍在播放（交叉淡化期间保留），将其淡出并停止
    state.audio.stop_with_fade(fade_ms);
    crate::ai::station::on_track_error(app, track_id);
}

// ----------------------------------------------------------------------
// 后台 ticker：同步真实播放进度并处理曲末行为
// ----------------------------------------------------------------------

enum TickAction {
    None,
    Reload,
    Goto(usize),
}

fn tick(app: &AppHandle) {
    let state = app.state::<AppState>();
    let fade_ms = current_fade_ms(&state.storage);
    let mut action = TickAction::None;
    let mut start_end_fade = false;

    {
        let mut p = lock_player(&state);
        if p.status != PlaybackStatus::Playing {
            return;
        }
        if state.audio.is_finished() {
            match p.repeat_mode {
                RepeatMode::One => action = TickAction::Reload,
                _ => {
                    let len = p.queue.len();
                    let current = p.current_index.unwrap_or(0);
                    let at_end = current + 1 >= len;
                    if len == 0 || (at_end && p.repeat_mode == RepeatMode::Off) {
                        p.position_ms = p.duration_ms;
                        p.status = PlaybackStatus::Stopped;
                        emit(app, &p);
                    } else {
                        action = TickAction::Goto(p.next_index());
                    }
                }
            }
        } else {
            if let Some(pos) = state.audio.position_ms() {
                p.position_ms = if p.duration_ms > 0 {
                    pos.min(p.duration_ms)
                } else {
                    pos
                };
            }
            let remaining = p.duration_ms.saturating_sub(p.position_ms);
            let has_duration = p.duration_ms > 0;

            // 曲末提前一个淡入淡出窗口切到下一首，让旧曲淡出与新曲淡入重叠
            if fade_ms > 0 && has_duration && remaining <= fade_ms {
                match p.repeat_mode {
                    RepeatMode::One => action = TickAction::Reload,
                    _ => {
                        let len = p.queue.len();
                        let current = p.current_index.unwrap_or(0);
                        let at_end = current + 1 >= len;
                        if len == 0 || (at_end && p.repeat_mode == RepeatMode::Off) {
                            // 队列最后一首：在结尾平滑淡出后自然停止
                            start_end_fade = true;
                        } else {
                            action = TickAction::Goto(p.next_index());
                        }
                    }
                }
            }

            emit(app, &p);
        }
    }

    if start_end_fade {
        state.audio.fade_out_current(fade_ms);
    }

    match action {
        TickAction::None => {}
        TickAction::Reload => {
            let _ = start_current(app, &state, 0);
        }
        TickAction::Goto(idx) => {
            play_index(app, &state, idx, 0);
        }
    }
}

/// 后台 ticker：每 250ms 从音频引擎读取真实播放位置并在 Playing 时广播 `player://state`。
pub fn spawn_ticker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(TICK_MS));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            tick(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u64) -> Track {
        Track {
            id,
            name: format!("t{id}"),
            artists: "a".into(),
            album: "b".into(),
            cover_url: None,
            duration_ms: 1000,
            local_path: None,
        }
    }

    #[test]
    fn next_and_prev_index_wrap() {
        let mut state = PlayerState::default();
        state.queue = vec![track(1), track(2), track(3)];
        state.current_index = Some(0);
        assert_eq!(state.next_index(), 1);
        state.current_index = Some(2);
        assert_eq!(state.next_index(), 0);
        assert_eq!(state.prev_index(), 1);
        state.current_index = Some(0);
        assert_eq!(state.prev_index(), 2);
    }

    #[test]
    fn shuffle_next_differs_from_current() {
        let mut state = PlayerState::default();
        state.queue = vec![track(1), track(2), track(3), track(4)];
        state.shuffle = true;
        for current in 0..state.queue.len() {
            state.current_index = Some(current);
            for _ in 0..16 {
                let next = state.next_index();
                assert!(next < state.queue.len());
                assert_ne!(next, current);
            }
        }
    }

    #[test]
    fn volume_zero_implies_muted() {
        let mut state = PlayerState::default();
        state.set_volume(0.0);
        assert!(state.muted);
        state.set_volume(0.5);
        assert!(!state.muted);
        state.set_volume(2.0);
        assert_eq!(state.volume, 1.0);
    }

    #[test]
    fn fade_ms_setting_parsing() {
        assert_eq!(parse_fade_ms(None), DEFAULT_FADE_MS);
        assert_eq!(parse_fade_ms(Some("")), DEFAULT_FADE_MS);
        assert_eq!(parse_fade_ms(Some("abc")), DEFAULT_FADE_MS);
        assert_eq!(parse_fade_ms(Some("0")), 0);
        assert_eq!(parse_fade_ms(Some("-200")), 0);
        assert_eq!(parse_fade_ms(Some(" 2000 ")), 2000);
        assert_eq!(parse_fade_ms(Some("99999")), MAX_FADE_MS);
    }
}
