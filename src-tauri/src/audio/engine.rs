//! rodio 音频输出封装：持有系统默认输出设备流（cpal）与当前曲目的 `Player`。
//!
//! rodio 0.23 的 `MixerDeviceSink` 内含 `cpal::Stream`（非 `Send`），必须在创建它的线程
//! 上常驻；因此应用启动时在 setup 中调用 [`AudioEngine::new`]，并让 sink 与进程同生命周期，
//! 其余部分只共享 `Send + Sync` 的 `Mixer` 与 `Player` 句柄。

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceSinkBuilder, Player, Source};

use crate::audio::PlaybackError;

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
    player: Mutex<Option<Player>>,
    volume: Mutex<f32>,
    /// 当前有效的加载序号；用于在并发加载时丢弃过期结果。
    load_token: AtomicU64,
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
                volume: Mutex::new(0.8),
                load_token: AtomicU64::new(0),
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

    /// 解码本地音频文件并替换当前播放器。返回 `Cancelled` 表示加载期间已有更新的请求。
    pub fn load_file(
        &self,
        path: &Path,
        start_ms: u64,
        autoplay: bool,
        seq: u64,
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

        let player = Player::connect_new(mixer);
        player.set_volume(self.volume());
        player.append(decoder);
        if start_ms > 0 {
            let _ = player.try_seek(Duration::from_millis(start_ms));
        }

        let mut guard = self.lock_player();
        if self.inner.load_token.load(Ordering::SeqCst) != seq {
            return Ok(LoadOutcome::Cancelled);
        }
        if autoplay {
            player.play();
        } else {
            player.pause();
        }
        *guard = Some(player);
        Ok(LoadOutcome::Loaded(total_ms))
    }

    /// 停止当前播放并释放播放器。
    pub fn stop(&self) {
        self.lock_player().take();
    }

    pub fn pause(&self) {
        if let Some(player) = self.lock_player().as_ref() {
            player.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(player) = self.lock_player().as_ref() {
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
        if let Some(player) = self.lock_player().as_ref() {
            player.set_volume(volume);
        }
    }

    pub fn volume(&self) -> f32 {
        *self.inner.volume.lock().unwrap_or_else(|e| e.into_inner())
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

    fn lock_player(&self) -> MutexGuard<'_, Option<Player>> {
        self.inner.player.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}
