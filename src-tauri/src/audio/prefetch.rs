//! 播放队列预加载：当前曲目开始播放后，在后台顺序下载队列中接下来的若干首歌曲，
//! 使切歌、曲末交叉淡化以及 AI 推歌台的自动续播都能直接命中本地缓存。
//!
//! 设计要点：
//! - 单一后台 worker 顺序处理，避免多首预加载同时抢带宽把正在播放的加载拖慢；
//! - `PrefetchManager::epoch` 在播放上下文变化（切歌、队列/模式变化、关闭预加载等）时递增，
//!   worker 据此丢弃旧的待办列表；正在下载的曲目若仍是当前曲目或仍在待预加载列表中则继续完成，
//!   否则立即中止并清理 `.part` 临时文件；
//! - 跳过本地曲目、随机播放与单曲循环（下一首无法提前确定或无需重复下载）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

use crate::audio::{
    cache_limit_bytes, current_level, lock_player, PlaybackError, PlaybackStatus, PlayerState,
    RepeatMode, Track,
};
use crate::storage::Storage;
use crate::AppState;

/// 提前预加载的后续曲目数量。
pub const PRELOAD_AHEAD: usize = 2;
/// 是否启用预加载的设置项（默认开启）。
pub const PRELOAD_SETTING_KEY: &str = "preload_enabled";

/// 解析预加载开关的设置值；除显式关闭值外一律视为开启。
pub fn parse_enabled_value(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// 读取设置中的预加载开关（未设置时默认开启）。
pub fn preload_enabled(storage: &Storage) -> bool {
    match storage.get_setting(PRELOAD_SETTING_KEY).ok().flatten() {
        Some(value) => parse_enabled_value(&value),
        None => true,
    }
}

/// 预加载协调器：保存在 `AppState` 中，持有代际号、开关缓存与 worker 唤醒信号。
pub struct PrefetchManager {
    epoch: AtomicU64,
    enabled: AtomicBool,
    notify: Notify,
}

impl PrefetchManager {
    pub fn new(enabled: bool) -> Self {
        Self {
            epoch: AtomicU64::new(0),
            enabled: AtomicBool::new(enabled),
            notify: Notify::new(),
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// 丢弃旧预加载计划并唤醒 worker 重新计算。
    fn schedule(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.notify.notify_one();
    }

    fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        self.schedule();
    }
}

/// 播放上下文发生变化（切歌、队列/随机/循环模式变化、音质变化）时调用，
/// 让 worker 按最新队列重新预加载；不满足预加载条件时也会取消过期任务。
pub fn refresh(app: &AppHandle) {
    app.state::<AppState>().prefetch.schedule();
}

/// 取消当前预加载计划（停止、加载新曲目等场景）。
pub fn cancel(app: &AppHandle) {
    app.state::<AppState>().prefetch.schedule();
}

/// 设置页切换预加载开关后同步到内存并立即生效。
pub fn set_enabled(app: &AppHandle, enabled: bool) {
    app.state::<AppState>().prefetch.set_enabled(enabled);
}

/// 启动后台预加载 worker（应用启动时调用一次）。
pub fn spawn_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let (epoch, jobs) = {
                let state = app.state::<AppState>();
                let epoch = state.prefetch.epoch();
                let jobs = if state.prefetch.is_enabled() {
                    desired_jobs(&state)
                } else {
                    Vec::new()
                };
                (epoch, jobs)
            };
            if !jobs.is_empty() {
                run_jobs(&app, epoch, jobs).await;
            }
            app.state::<AppState>()
                .prefetch
                .notify
                .notified()
                .await;
        }
    });
}

/// 当前播放状态下值得预加载的后续曲目。
fn desired_jobs(state: &AppState) -> Vec<Track> {
    let p = lock_player(state);
    if !matches!(
        p.status,
        PlaybackStatus::Playing | PlaybackStatus::Paused
    ) {
        return Vec::new();
    }
    upcoming_tracks(&p, PRELOAD_AHEAD)
}

/// 当前曲目之后即将播放的曲目在队列中的下标（最多 `ahead` 个）。
///
/// 随机播放与单曲循环无法提前确定/无需预加载，返回空列表；
/// 本地曲目直接解码磁盘文件，也跳过（继续向后寻找可预加载的在线曲目）。
fn upcoming_indices(p: &PlayerState, ahead: usize) -> Vec<usize> {
    if ahead == 0 || p.shuffle || p.repeat_mode == RepeatMode::One {
        return Vec::new();
    }
    let len = p.queue.len();
    if len <= 1 {
        return Vec::new();
    }
    let current = p.current_index.unwrap_or(0);
    let mut sequence: Vec<usize> = Vec::with_capacity(len);
    if current + 1 < len {
        sequence.extend(current + 1..len);
    }
    if p.repeat_mode == RepeatMode::All {
        sequence.extend(0..=current);
    }
    let mut out: Vec<usize> = Vec::new();
    for idx in sequence {
        if idx == current {
            continue;
        }
        let Some(track) = p.queue.get(idx) else {
            continue;
        };
        if track.local_path.is_some() {
            continue;
        }
        if out.iter().any(|&prev| p.queue[prev].id == track.id) {
            continue;
        }
        out.push(idx);
        if out.len() >= ahead {
            break;
        }
    }
    out
}

/// 计算当前曲目之后即将播放的曲目列表（最多 `ahead` 首）。
fn upcoming_tracks(p: &PlayerState, ahead: usize) -> Vec<Track> {
    upcoming_indices(p, ahead)
        .into_iter()
        .filter_map(|idx| p.queue.get(idx).cloned())
        .collect()
}

fn upcoming_contains(p: &PlayerState, track_id: u64) -> bool {
    upcoming_indices(p, PRELOAD_AHEAD)
        .into_iter()
        .any(|idx| p.queue.get(idx).map(|t| t.id) == Some(track_id))
}

/// 正在预加载的曲目是否仍然需要：若已成为当前曲目（用户在预加载途中点到它），
/// 继续下载以便正式加载直接复用；否则按预加载开关、代际号与最新待预加载列表判断。
fn should_cancel_job(app: &AppHandle, epoch: u64, track_id: u64) -> bool {
    let state = app.state::<AppState>();
    let epoch_now = state.prefetch.epoch();
    let enabled = state.prefetch.is_enabled();
    let p = lock_player(&state);
    let playable = matches!(
        p.status,
        PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Buffering
    );
    if playable && p.track.as_ref().map(|t| t.id) == Some(track_id) {
        return false;
    }
    if !enabled {
        return true;
    }
    if epoch_now == epoch {
        return false;
    }
    let still_upcoming = matches!(
        p.status,
        PlaybackStatus::Playing | PlaybackStatus::Paused
    ) && upcoming_contains(&p, track_id);
    !still_upcoming
}

async fn run_jobs(app: &AppHandle, epoch: u64, tracks: Vec<Track>) {
    for track in tracks {
        {
            let state = app.state::<AppState>();
            if state.prefetch.epoch() != epoch || !state.prefetch.is_enabled() {
                break;
            }
        }
        let (cache, ncm, level, limit_bytes) = {
            let state = app.state::<AppState>();
            (
                state.cache.clone(),
                state.ncm.clone(),
                current_level(&state.storage),
                cache_limit_bytes(&state.storage),
            )
        };
        if cache.find_cached(track.id, &level).is_some() {
            continue;
        }
        let info = match ncm.song_url(track.id, &level).await {
            Ok(info) => info,
            Err(err) => {
                eprintln!("prefetch resolve track {} failed: {err}", track.id);
                continue;
            }
        };
        let Some(url) = info.url else {
            continue;
        };
        if should_cancel_job(app, epoch, track.id) {
            break;
        }
        let cancel_app = app.clone();
        let should_cancel = move || should_cancel_job(&cancel_app, epoch, track.id);
        match cache
            .ensure_cancellable(&url, track.id, &level, &info.kind, should_cancel)
            .await
        {
            Ok(_path) => {
                if limit_bytes > 0 {
                    let removed = cache.enforce_limit(limit_bytes);
                    if removed > 0 {
                        eprintln!("audio cache pruned after prefetch: removed {removed} file(s)");
                    }
                }
            }
            Err(PlaybackError::Cancelled) => break,
            Err(err) => eprintln!("prefetch track {} failed: {err}", track.id),
        }
    }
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
            duration_ms: 180_000,
            local_path: None,
        }
    }

    fn state(queue: Vec<Track>, current: usize) -> PlayerState {
        let mut p = PlayerState::default();
        p.queue = queue;
        p.current_index = Some(current);
        p.track = p.queue.get(current).cloned();
        p.status = PlaybackStatus::Playing;
        p
    }

    #[test]
    fn upcoming_follows_sequential_order() {
        let p = state(vec![track(1), track(2), track(3), track(4)], 0);
        let ids: Vec<u64> = upcoming_tracks(&p, 2).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3]);
    }

    #[test]
    fn upcoming_stops_at_queue_end_when_repeat_off() {
        let p = state(vec![track(1), track(2), track(3)], 2);
        assert!(upcoming_tracks(&p, 2).is_empty());
        let p = state(vec![track(1), track(2), track(3)], 1);
        let ids: Vec<u64> = upcoming_tracks(&p, 2).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3]);
    }

    #[test]
    fn upcoming_wraps_when_repeat_all() {
        let mut p = state(vec![track(1), track(2), track(3)], 2);
        p.repeat_mode = RepeatMode::All;
        let ids: Vec<u64> = upcoming_tracks(&p, 2).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 2]);

        let mut p = state(vec![track(1), track(2)], 0);
        p.repeat_mode = RepeatMode::All;
        let ids: Vec<u64> = upcoming_tracks(&p, 5).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2]);
    }

    #[test]
    fn upcoming_skips_shuffle_repeat_one_and_local_tracks() {
        let mut p = state(vec![track(1), track(2), track(3)], 0);
        p.shuffle = true;
        assert!(upcoming_tracks(&p, 2).is_empty());

        let mut p = state(vec![track(1), track(2), track(3)], 0);
        p.repeat_mode = RepeatMode::One;
        assert!(upcoming_tracks(&p, 2).is_empty());

        let mut local = track(2);
        local.local_path = Some("/tmp/t2.mp3".into());
        let p = state(vec![track(1), local, track(3), track(4)], 0);
        let ids: Vec<u64> = upcoming_tracks(&p, 2).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3, 4]);
    }

    #[test]
    fn upcoming_deduplicates_track_ids() {
        let p = state(vec![track(1), track(2), track(2), track(3)], 0);
        let ids: Vec<u64> = upcoming_tracks(&p, 2).iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3]);
    }

    #[test]
    fn enabled_value_parsing() {
        for raw in ["1", "true", "on", "yes", "enabled"] {
            assert!(parse_enabled_value(raw), "{raw} should enable preload");
        }
        for raw in ["0", "false", "OFF", "no", " 0 "] {
            assert!(!parse_enabled_value(raw), "{raw} should disable preload");
        }
    }
}
