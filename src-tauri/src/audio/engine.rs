//! rodio 音频输出封装：持有系统默认输出设备流（cpal）、当前曲目 `Player` 以及淡出中的旧播放器。
//!
//! rodio 0.23 的 `MixerDeviceSink` 内含 `cpal::Stream`（非 `Send`），必须在创建它的线程
//! 上常驻；因此应用启动时在 setup 中调用 [`AudioEngine::new`]，并让 sink 与进程同生命周期，
//! 其余部分只共享 `Send + Sync` 的 `Mixer` 与 `Player` 句柄。
//!
//! 交叉淡化：切歌时旧播放器被移入 `fading` 列表并启动后台线程线性降低音量，新播放器从 0
//! 淡入到目标音量；淡出结束后后台线程停止并释放旧播放器，实现类似 Apple Music 的顺滑过渡。

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

use crate::audio::PlaybackError;

/// 淡入淡出音量更新的时间步长（毫秒）。
const FADE_STEP_MS: u64 = 16;

/// 单次加载的结果。
pub enum LoadOutcome {
    /// 加载成功，附带解码器报告的总时长（毫秒）。
    Loaded(Option<u64>),
    /// 加载期间有更新的加载请求（令牌已变化），本次结果被丢弃。
    Cancelled,
}

#[derive(Clone)]
pub struct AudioEngine {
    inner: Arc<Inner>,
}

struct Inner {
    mixer: Option<Mixer>,
    init_error: Option<String>,
    output_desc: Option<String>,
    player: Mutex<Option<Arc<Player>>>,
    /// 正在淡出的旧播放器（淡出结束后由后台线程移除并停止）。
    fading: Mutex<Vec<Arc<Player>>>,
    volume: Mutex<f32>,
    /// 当前有效的加载序号；用于在并发加载时丢弃过期结果。
    load_token: AtomicU64,
    /// 当前曲目是否已启动「曲末自然淡出」。
    end_fade: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FadeKind {
    /// 新播放器淡入。
    FadeIn,
    /// 旧播放器淡出。
    FadeOutOld,
    /// 当前曲目在结尾淡出。
    EndFade,
}

impl Inner {
    fn volume_value(&self) -> f32 {
        *self.volume.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_current(&self, player: &Arc<Player>) -> bool {
        self.player
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|p| Arc::ptr_eq(p, player))
            .unwrap_or(false)
    }

    fn is_fading(&self, player: &Arc<Player>) -> bool {
        self.fading
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|p| Arc::ptr_eq(p, player))
    }
}

fn ratio_of(player: &Player, base: f32) -> f32 {
    if base > 0.001 {
        (player.volume() / base).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn finish_fading(inner: &Inner, player: &Arc<Player>) {
    let removed = {
        let mut fading = inner.fading.lock().unwrap_or_else(|e| e.into_inner());
        let before = fading.len();
        fading.retain(|p| !Arc::ptr_eq(p, player));
        fading.len() != before
    };
    if removed {
        player.stop();
    }
}

/// 在后台线程中按线性曲线把播放器音量从 `from_ratio` 平滑过渡到 `to_ratio`
/// （相对主音量 `inner.volume` 的倍率，主音量变化时目标音量随之变化）。
fn spawn_fade(
    inner: Arc<Inner>,
    player: Arc<Player>,
    from_ratio: f32,
    to_ratio: f32,
    duration_ms: u64,
    kind: FadeKind,
) {
    if duration_ms == 0 {
        let base = inner.volume_value();
        player.set_volume((base * to_ratio).clamp(0.0, 1.0));
        if kind == FadeKind::FadeOutOld {
            finish_fading(&inner, &player);
        }
        return;
    }
    let result = std::thread::Builder::new()
        .name("audio-fade".into())
        .spawn(move || {
            let duration = Duration::from_millis(duration_ms.max(1));
            let start = Instant::now();
            loop {
                match kind {
                    FadeKind::FadeIn | FadeKind::EndFade => {
                        if !inner.is_current(&player) {
                            break;
                        }
                        if kind == FadeKind::EndFade && !inner.end_fade.load(Ordering::SeqCst) {
                            break;
                        }
                    }
                    FadeKind::FadeOutOld => {
                        if !inner.is_fading(&player) {
                            break;
                        }
                    }
                }
                let elapsed = start.elapsed().as_secs_f32();
                let t = (elapsed / duration.as_secs_f32()).min(1.0);
                let ratio = from_ratio + (to_ratio - from_ratio) * t;
                let base = inner.volume_value();
                player.set_volume((base * ratio).clamp(0.0, 1.0));
                if t >= 1.0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(FADE_STEP_MS));
            }
            match kind {
                FadeKind::FadeOutOld => finish_fading(&inner, &player),
                FadeKind::FadeIn => {
                    if inner.is_current(&player) {
                        player.set_volume(inner.volume_value().clamp(0.0, 1.0));
                    }
                }
                FadeKind::EndFade => {
                    if inner.end_fade.load(Ordering::SeqCst) && inner.is_current(&player) {
                        player.set_volume(0.0);
                    }
                }
            }
        });
    if let Err(err) = result {
        eprintln!("failed to spawn audio fade thread: {err}");
    }
}

impl AudioEngine {
    /// 打开系统默认音频输出设备。失败时引擎仍可用，但加载曲目会返回 `PlaybackError::Output`。
    pub fn new() -> Self {
        let (mixer, init_error, output_desc) = match DeviceSinkBuilder::open_default_sink() {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                let desc = format!("{:?}", sink.config());
                let mixer = sink.mixer().clone();
                // MixerDeviceSink 的 Drop 会关闭输出流，且其内部 cpal::Stream 不是 Send/Sync，
                // 不能放进 Tauri 全局状态；这里让其与进程同生命周期（仅泄漏很小的结构体）。
                std::mem::forget(sink);
                (Some(mixer), None, Some(desc))
            }
            Err(err) => {
                eprintln!("audio output unavailable: {err}");
                (None, Some(err.to_string()), None)
            }
        };
        Self {
            inner: Arc::new(Inner {
                mixer,
                init_error,
                output_desc,
                player: Mutex::new(None),
                fading: Mutex::new(Vec::new()),
                volume: Mutex::new(0.8),
                load_token: AtomicU64::new(0),
                end_fade: AtomicBool::new(false),
            }),
        }
    }

    pub fn available(&self) -> bool {
        self.inner.mixer.is_some()
    }

    /// 输出设备描述（用于诊断/探测）。
    pub fn output_desc(&self) -> Result<String, String> {
        match (&self.inner.output_desc, &self.inner.init_error) {
            (Some(desc), _) => Ok(desc.clone()),
            (None, Some(err)) => Err(err.clone()),
            (None, None) => Err("未找到音频输出设备".into()),
        }
    }

    /// 开始一次新的加载：记录令牌为 `seq` 并立即停止当前播放。
    /// 之后只有携带同一 `seq` 的 [`Self::load_file`] 才会生效。
    pub fn cancel_pending(&self, seq: u64) {
        self.inner.load_token.store(seq, Ordering::SeqCst);
        self.stop();
    }

    /// 开始一次新的加载并让旧曲目平滑淡出（`fade_out_ms` > 0 时）。
    /// 记录令牌为 `seq`；只有携带同一 `seq` 的加载方法才会替换播放器。
    pub fn begin_load(&self, seq: u64, fade_out_ms: u64) {
        self.inner.load_token.store(seq, Ordering::SeqCst);
        self.inner.end_fade.store(false, Ordering::SeqCst);
        let old = { self.lock_player().take() };
        let Some(old) = old else {
            return;
        };
        if fade_out_ms == 0 {
            old.stop();
            return;
        }
        let base = self.volume();
        let start_ratio = ratio_of(&old, base);
        {
            let mut fading = self.lock_fading();
            // 极快连续切歌时最多同时保留 2 个淡出中的旧播放器
            while fading.len() >= 2 {
                let stale = fading.remove(0);
                stale.stop();
            }
            fading.push(old.clone());
        }
        spawn_fade(
            self.inner.clone(),
            old,
            start_ratio,
            0.0,
            fade_out_ms,
            FadeKind::FadeOutOld,
        );
    }

    /// 解码本地音频文件并替换当前播放器。返回 `Cancelled` 表示加载期间已有更新的请求。
    pub fn load_file(
        &self,
        path: &Path,
        start_ms: u64,
        autoplay: bool,
        seq: u64,
    ) -> Result<LoadOutcome, PlaybackError> {
        self.load_file_with_fade(path, start_ms, autoplay, seq, 0)
    }

    /// 与 [`Self::load_file`] 相同，但加载成功后用 `fade_in_ms` 从 0 平滑淡入。
    pub fn load_file_with_fade(
        &self,
        path: &Path,
        start_ms: u64,
        autoplay: bool,
        seq: u64,
        fade_in_ms: u64,
    ) -> Result<LoadOutcome, PlaybackError> {
        let mixer = self.inner.mixer.as_ref().ok_or_else(|| {
            PlaybackError::Output(
                self.inner
                    .init_error
                    .clone()
                    .unwrap_or_else(|| "未找到音频输出设备".into()),
            )
        })?;

        let file = std::fs::File::open(path)?;
        let decoder =
            Decoder::try_from(file).map_err(|err| PlaybackError::Decode(err.to_string()))?;
        let total_ms = decoder
            .total_duration()
            .map(|d| d.as_millis() as u64)
            .filter(|ms| *ms > 0);

        let player = Arc::new(Player::connect_new(mixer));
        let base_volume = self.volume();
        if fade_in_ms > 0 {
            player.set_volume(0.0);
        } else {
            player.set_volume(base_volume);
        }
        player.append(decoder);
        if start_ms > 0 {
            let _ = player.try_seek(Duration::from_millis(start_ms));
        }

        let mut guard = self.lock_player();
        if self.inner.load_token.load(Ordering::SeqCst) != seq {
            player.stop();
            return Ok(LoadOutcome::Cancelled);
        }
        if autoplay {
            player.play();
        } else {
            player.pause();
        }
        self.inner.end_fade.store(false, Ordering::SeqCst);
        if let Some(previous) = guard.replace(player.clone()) {
            previous.stop();
        }
        drop(guard);

        if fade_in_ms > 0 {
            spawn_fade(
                self.inner.clone(),
                player,
                0.0,
                1.0,
                fade_in_ms,
                FadeKind::FadeIn,
            );
        }
        Ok(LoadOutcome::Loaded(total_ms))
    }

    /// 让当前曲目在 `ms` 毫秒内平滑淡出（用于队列末尾自然结束）。
    /// 返回 `true` 表示本次调用真正启动了淡出。
    pub fn fade_out_current(&self, ms: u64) -> bool {
        let Some(player) = self.lock_player().as_ref().cloned() else {
            return false;
        };
        if self.inner.end_fade.swap(true, Ordering::SeqCst) {
            return false;
        }
        let base = self.volume();
        let start_ratio = ratio_of(&player, base);
        spawn_fade(
            self.inner.clone(),
            player,
            start_ratio,
            0.0,
            ms.max(1),
            FadeKind::EndFade,
        );
        true
    }

    /// 取消曲末自然淡出并恢复当前音量（例如用户在结尾附近 Seek 回前面）。
    pub fn cancel_end_fade(&self) {
        if self.inner.end_fade.swap(false, Ordering::SeqCst) {
            let base = self.volume();
            if let Some(player) = self.lock_player().as_ref() {
                player.set_volume(base);
            }
        }
    }

    /// 停止当前播放并释放全部播放器（包括正在淡出的旧播放器）。
    pub fn stop(&self) {
        self.inner.end_fade.store(false, Ordering::SeqCst);
        if let Some(player) = self.lock_player().take() {
            player.stop();
        }
        let fading: Vec<Arc<Player>> = {
            let mut guard = self.lock_fading();
            std::mem::take(&mut *guard)
        };
        for player in fading {
            player.stop();
        }
    }

    pub fn pause(&self) {
        if let Some(player) = self.lock_player().as_ref() {
            player.pause();
        }
        let fading = self.lock_fading();
        for player in fading.iter() {
            player.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(player) = self.lock_player().as_ref() {
            player.play();
        }
        let fading = self.lock_fading();
        for player in fading.iter() {
            player.play();
        }
    }

    pub fn seek(&self, position_ms: u64) -> Result<(), PlaybackError> {
        let guard = self.lock_player();
        let Some(player) = guard.as_ref() else {
            return Ok(());
        };
        player
            .try_seek(Duration::from_millis(position_ms))
            .map_err(|err| PlaybackError::Decode(format!("seek 失败：{err}")))
    }

    pub fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        *self
            .inner
            .volume
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = volume;
        if !self.inner.end_fade.load(Ordering::SeqCst) {
            if let Some(player) = self.lock_player().as_ref() {
                player.set_volume(volume);
            }
        }
    }

    pub fn volume(&self) -> f32 {
        self.inner.volume_value()
    }

    pub fn position_ms(&self) -> Option<u64> {
        self.lock_player()
            .as_ref()
            .map(|p| p.get_pos().as_millis() as u64)
    }

    /// 当前曲目是否已播放完毕（播放器队列为空）。
    pub fn is_finished(&self) -> bool {
        match self.lock_player().as_ref() {
            Some(player) => player.empty(),
            None => false,
        }
    }

    pub fn has_player(&self) -> bool {
        self.lock_player().is_some()
    }

    fn lock_player(&self) -> MutexGuard<'_, Option<Arc<Player>>> {
        self.inner.player.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_fading(&self) -> MutexGuard<'_, Vec<Arc<Player>>> {
        self.inner.fading.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}
