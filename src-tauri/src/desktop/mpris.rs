//! MPRIS2 D-Bus 服务：`org.mpris.MediaPlayer2.netease-linux`。
//!
//! - 向 GNOME Shell 媒体卡片、锁屏 / 通知中心、`playerctl`、`gdbus` 等暴露播放状态与元数据；
//! - 接受外部控制：Play / Pause / PlayPause / Stop / Next / Previous / Seek / SetPosition /
//!   LoopStatus / Shuffle / Volume / Raise / Quit；
//! - 通过 `Seeked` 信号同步外部 Seek 后的真实位置。
//!
//! 线程模型：`mpris_server::Player` 内部使用 `Rc<LocalServer>`（`!Send`），因此放在独立线程的
//! current-thread tokio runtime + `LocalSet` 上运行；播放状态机通过无界通道把轻量快照发送到
//! 该线程，线程内对比差异后再更新 D-Bus 属性（避免无意义广播）。

use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use std::time::Instant;

use mpris_server::zbus::Result as ZbusResult;
use mpris_server::{
    LoopStatus, Metadata, PlaybackStatus as MprisPlaybackStatus, Player, Time, TrackId,
};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::audio::{
    self, PlaybackStatus, PlayerState, RepeatMode, Track,
};
use crate::AppState;

pub const BUS_NAME: &str = "org.mpris.MediaPlayer2.netease-linux";
const BUS_SUFFIX: &str = "netease-linux";
const TRACK_PATH_PREFIX: &str = "/org/netease/linux/track/";
/// 判定为外部 Seek 的位置偏差阈值（毫秒），避开 ticker 250ms 刷新与引擎进度的正常抖动。
const SEEK_DETECT_THRESHOLD_MS: i64 = 1500;

/// 发送到 MPRIS 线程的轻量状态快照（不复制整条播放队列）。
#[derive(Debug, Clone)]
struct Snapshot {
    status: PlaybackStatus,
    track: Option<Track>,
    position_ms: u64,
    volume: f32,
    muted: bool,
    repeat_mode: RepeatMode,
    shuffle: bool,
    has_queue: bool,
}

impl From<&PlayerState> for Snapshot {
    fn from(state: &PlayerState) -> Self {
        Self {
            status: state.status,
            track: state.track.clone(),
            position_ms: state.position_ms,
            volume: state.volume,
            muted: state.muted,
            repeat_mode: state.repeat_mode,
            shuffle: state.shuffle,
            has_queue: !state.queue.is_empty() && state.track.is_some(),
        }
    }
}

static SENDER: OnceLock<UnboundedSender<Snapshot>> = OnceLock::new();

/// 播放状态变化时由 `audio::emit` 调用：异步投递到 MPRIS 线程，不阻塞播放状态机。
pub fn update_state(state: &PlayerState) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.send(Snapshot::from(state));
    }
}

/// 启动 MPRIS2 服务（应在 `AppState` 已 `manage` 之后调用）。
pub fn setup(app: &AppHandle) {
    let (tx, mut rx) = unbounded_channel::<Snapshot>();
    if SENDER.set(tx).is_err() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        update_state(&audio::snapshot(state.inner()));
    }

    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("mpris-server".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("failed to create MPRIS runtime: {err}");
                    return;
                }
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, async move {
                let player = match build_player(&app).await {
                    Ok(player) => player,
                    Err(err) => {
                        eprintln!("failed to register MPRIS service {BUS_NAME}: {err}");
                        return;
                    }
                };
                eprintln!("MPRIS2 service registered: {BUS_NAME}");
                tokio::task::spawn_local(player.run());

                let mut view = PlayerView::default();
                while let Some(snapshot) = rx.recv().await {
                    if let Err(err) = view.apply(&player, &snapshot).await {
                        eprintln!("failed to update MPRIS state: {err}");
                    }
                }
            });
        });
    if let Err(err) = spawned {
        eprintln!("failed to spawn MPRIS thread: {err}");
    }
}

async fn build_player(app: &AppHandle) -> ZbusResult<Player> {
    let player = Player::builder(BUS_SUFFIX)
        .identity("Netease Linux")
        .desktop_entry("netease-linux")
        .supported_uri_schemes(["https"])
        .supported_mime_types([
            "audio/mpeg",
            "audio/flac",
            "audio/mp4",
            "audio/ogg",
            "audio/wav",
        ])
        .can_quit(true)
        .can_raise(true)
        .can_play(true)
        .can_pause(true)
        .can_seek(true)
        .can_control(true)
        .can_go_next(false)
        .can_go_previous(false)
        .build()
        .await?;

    {
        let app = app.clone();
        player.connect_raise(move |_| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        });
    }
    {
        let app = app.clone();
        player.connect_quit(move |_| {
            if let Some(state) = app.try_state::<AppState>() {
                state.quitting.store(true, Ordering::SeqCst);
            }
            app.exit(0);
        });
    }
    {
        let app = app.clone();
        player.connect_play(move |_| {
            with_app(&app, |app, state| {
                let snap = audio::snapshot(state);
                if !matches!(
                    snap.status,
                    PlaybackStatus::Playing | PlaybackStatus::Buffering
                ) {
                    let _ = audio::toggle_play(app, state);
                }
            });
        });
    }
    {
        let app = app.clone();
        player.connect_pause(move |_| {
            with_app(&app, |app, state| {
                if audio::snapshot(state).status == PlaybackStatus::Playing {
                    let _ = audio::toggle_play(app, state);
                }
            });
        });
    }
    {
        let app = app.clone();
        player.connect_play_pause(move |_| {
            with_app(&app, |app, state| {
                let _ = audio::toggle_play(app, state);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_stop(move |_| {
            with_app(&app, |app, state| {
                let _ = audio::stop(app, state);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_next(move |_| {
            with_app(&app, |app, state| {
                let _ = audio::next(app, state);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_previous(move |_| {
            with_app(&app, |app, state| {
                let _ = audio::prev(app, state);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_seek(move |_, offset| {
            with_app(&app, |app, state| {
                let current = audio::snapshot(state).position_ms as i64;
                let delta_ms = offset.as_micros() / 1000;
                let target = (current + delta_ms).max(0) as u64;
                let _ = audio::seek(app, state, target);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_set_position(move |_, track_id, position| {
            with_app(&app, |app, state| {
                let snap = audio::snapshot(state);
                if let Some(track) = &snap.track {
                    if track_id.as_str() == track_path(track.id) {
                        let target = (position.as_micros() / 1000).max(0) as u64;
                        let _ = audio::seek(app, state, target);
                    }
                }
            });
        });
    }
    {
        let app = app.clone();
        player.connect_set_loop_status(move |_, status| {
            with_app(&app, |app, state| {
                let mode = match status {
                    LoopStatus::None => RepeatMode::Off,
                    LoopStatus::Track => RepeatMode::One,
                    LoopStatus::Playlist => RepeatMode::All,
                };
                let _ = audio::set_repeat_mode(app, state, mode);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_set_shuffle(move |_, shuffle| {
            with_app(&app, |app, state| {
                let _ = audio::set_shuffle(app, state, shuffle);
            });
        });
    }
    {
        let app = app.clone();
        player.connect_set_volume(move |_, volume| {
            with_app(&app, |app, state| {
                let _ = audio::set_volume(app, state, volume as f32);
            });
        });
    }

    Ok(player)
}

fn with_app(app: &AppHandle, f: impl FnOnce(&AppHandle, &AppState)) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    f(app, state.inner());
}

fn track_path(track_id: u64) -> String {
    format!("{TRACK_PATH_PREFIX}{track_id}")
}

/// 网易云曲目艺人以 " / " 连接，拆成 MPRIS 的 `xesam:artist` 字符串数组。
fn split_artists(artists: &str) -> Vec<String> {
    let parts: Vec<String> = artists
        .split(" / ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if parts.is_empty() {
        vec![artists.to_string()]
    } else {
        parts
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MetaKey {
    id: u64,
    name: String,
    artists: String,
    album: String,
    cover_url: Option<String>,
    duration_ms: u64,
}

impl From<&Track> for MetaKey {
    fn from(track: &Track) -> Self {
        Self {
            id: track.id,
            name: track.name.clone(),
            artists: track.artists.clone(),
            album: track.album.clone(),
            cover_url: track.cover_url.clone(),
            duration_ms: track.duration_ms,
        }
    }
}

fn build_metadata(track: &Track) -> Metadata {
    let mut builder = Metadata::builder()
        .length(Time::from_millis(track.duration_ms as i64))
        .title(track.name.clone())
        .album(track.album.clone())
        .artist(split_artists(&track.artists));
    if let Ok(id) = TrackId::try_from(track_path(track.id)) {
        builder = builder.trackid(id);
    }
    if let Some(cover) = track
        .cover_url
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        builder = builder.art_url(cover.to_string());
    }
    builder.build()
}

fn mpris_loop_status(mode: RepeatMode) -> LoopStatus {
    match mode {
        RepeatMode::Off => LoopStatus::None,
        RepeatMode::One => LoopStatus::Track,
        RepeatMode::All => LoopStatus::Playlist,
    }
}

fn mpris_playback_status(status: PlaybackStatus) -> MprisPlaybackStatus {
    match status {
        PlaybackStatus::Playing | PlaybackStatus::Buffering => MprisPlaybackStatus::Playing,
        PlaybackStatus::Paused => MprisPlaybackStatus::Paused,
        PlaybackStatus::Idle | PlaybackStatus::Stopped | PlaybackStatus::Error => {
            MprisPlaybackStatus::Stopped
        }
    }
}

/// MPRIS 线程本地缓存：避免每 250ms tick 重复发送属性变更信号。
struct PlayerView {
    /// `None` 表示尚未同步过元数据（首次同步即使为空也会写入一次）。
    meta: Option<Option<MetaKey>>,
    track_id: Option<u64>,
    status: PlaybackStatus,
    last_position_ms: u64,
    last_tick: Instant,
    last_has_queue: Option<bool>,
}

impl Default for PlayerView {
    fn default() -> Self {
        Self {
            meta: None,
            track_id: None,
            status: PlaybackStatus::Idle,
            last_position_ms: 0,
            last_tick: Instant::now(),
            last_has_queue: None,
        }
    }
}

impl PlayerView {
    async fn apply(&mut self, player: &Player, snap: &Snapshot) -> ZbusResult<()> {
        let now = Instant::now();
        let track_id = snap.track.as_ref().map(|t| t.id);
        let same_track = track_id.is_some() && track_id == self.track_id;

        // 1. 元数据（仅曲目信息变化时更新）
        let meta = snap.track.as_ref().map(MetaKey::from);
        if self.meta.as_ref() != Some(&meta) {
            let metadata = match &snap.track {
                Some(track) => build_metadata(track),
                None => Metadata::new(),
            };
            player.set_metadata(metadata).await?;
            self.meta = Some(meta);
        }

        // 2. 播放状态 / 循环 / 随机 / 音量
        player
            .set_playback_status(mpris_playback_status(snap.status))
            .await?;
        player.set_loop_status(mpris_loop_status(snap.repeat_mode)).await?;
        player.set_shuffle(snap.shuffle).await?;
        let volume = if snap.muted { 0.0 } else { snap.volume as f64 };
        player.set_volume(volume).await?;

        // 3. 切歌能力
        if self.last_has_queue != Some(snap.has_queue) {
            player.set_can_go_next(snap.has_queue).await?;
            player.set_can_go_previous(snap.has_queue).await?;
            self.last_has_queue = Some(snap.has_queue);
        }

        // 4. 位置与 Seeked 信号
        let elapsed_ms = now.duration_since(self.last_tick).as_millis() as i64;
        let expected = self.last_position_ms as i64
            + if same_track && self.status == PlaybackStatus::Playing {
                elapsed_ms
            } else {
                0
            };
        let pos = snap.position_ms as i64;
        let both_active = matches!(
            snap.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused
        ) && matches!(
            self.status,
            PlaybackStatus::Playing | PlaybackStatus::Paused
        );
        if same_track && both_active && (pos - expected).abs() > SEEK_DETECT_THRESHOLD_MS {
            player.seeked(Time::from_millis(pos)).await?;
        }
        player.set_position(Time::from_millis(pos));

        self.track_id = track_id;
        self.status = snap.status;
        self.last_position_ms = snap.position_ms;
        self.last_tick = now;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_artist_credit() {
        assert_eq!(split_artists("陈奕迅"), vec!["陈奕迅"]);
        assert_eq!(split_artists("周杰伦 / 费玉清"), vec!["周杰伦", "费玉清"]);
        assert_eq!(split_artists(""), vec![""]);
    }

    #[test]
    fn maps_loop_and_playback_status() {
        assert_eq!(mpris_loop_status(RepeatMode::Off), LoopStatus::None);
        assert_eq!(mpris_loop_status(RepeatMode::One), LoopStatus::Track);
        assert_eq!(mpris_loop_status(RepeatMode::All), LoopStatus::Playlist);
        assert_eq!(
            mpris_playback_status(PlaybackStatus::Buffering),
            MprisPlaybackStatus::Playing
        );
        assert_eq!(
            mpris_playback_status(PlaybackStatus::Paused),
            MprisPlaybackStatus::Paused
        );
        assert_eq!(
            mpris_playback_status(PlaybackStatus::Stopped),
            MprisPlaybackStatus::Stopped
        );
    }

    #[test]
    fn track_path_is_valid_object_path() {
        assert!(TrackId::try_from(track_path(1901371647)).is_ok());
    }
}
