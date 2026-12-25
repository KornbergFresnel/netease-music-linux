//! rodio 音频输出封装：持有系统默认输出设备流（cpal）、当前曲目 `Player` 以及淡出中的旧播放器。
//!
//! rodio 0.23 的 `MixerDeviceSink` 内含 `cpal::Stream`（非 `Send`），必须在创建它的线程
//! 上常驻；因此应用启动时在 setup 中调用 [`AudioEngine::new`]，并让 sink 与进程同生命周期，
//! 其余部分只共享 `Send + Sync` 的 `Mixer` 与 `Player` 句柄。
//!
//! 渐入渐出：
//! - 切歌时旧曲目在新曲目解码完成前继续播放（避免加载慢时出现静音空档），新曲目就绪后
//!   旧播放器淡出、新播放器同时淡入，实现平滑交叉淡化；
//! - 暂停时淡出后暂停，继续播放时淡入；队列末尾自然结束时淡出。
//!
//! 所有当前播放器的淡入淡出都由 [`VolumeState::gen`] 代际号协调：开始新的淡入淡出会递增
//! 代际，旧后台线程下一次更新音量时发现代际不一致便自动退出，不会覆盖新状态。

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

struct VolumeState {
    /// 用户主音量（0..=1）。
    base: f32,
    /// 当前播放器叠加的淡入淡出增益倍率（0..=1）。
    gain: f32,
    /// 当前播放器淡入淡出代际号；每次启动新的淡入淡出或替换播放器都会自增。
    gen: u64,
}

struct Inner {
    mixer: Option<Mixer>,
    init_error: Option<String>,
    output_desc: Option<String>,
    player: Mutex<Option<Arc<Player>>>,
    /// 正在淡出的旧播放器（淡出结束后由后台线程移除并停止）。
    fading: Mutex<Vec<Arc<Player>>>,
    volume: Mutex<VolumeState>,
    /// 当前有效的加载序号；用于在并发加载时丢弃过期结果。
    load_token: AtomicU64,
    /// 当前曲目是否已启动「曲末自然淡出」。
    end_fade: AtomicBool,
    /// 当前曲目是否处于暂停（含暂停淡出过程中）。
    paused: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FadeKind {
    /// 新播放器淡入。
    FadeIn,
    /// 当前曲目在结尾淡出。
    EndFade,
    /// 暂停时淡出，结束后暂停播放器。
    PauseFade,
    /// 继续播放时淡入。
    ResumeFade,
}

impl Inner {
    fn lock_volume(&self) -> MutexGuard<'_, VolumeState> {
        self.volume.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn base_volume(&self) -> f32 {
        self.lock_volume().base
    }

    fn current_player(&self) -> Option<Arc<Player>> {
        self.player
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn is_fading(&self, player: &Arc<Player>) -> bool {
        self.fading
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|p| Arc::ptr_eq(p, player))
    }

    /// 在给定代际仍然有效时更新当前播放器增益并写入实际音量。
    fn apply_gain(&self, player: &Arc<Player>, gen: u64, gain: f32) -> bool {
        let mut v = self.lock_volume();
        if v.gen != gen {
            return false;
        }
        v.gain = gain.clamp(0.0, 1.0);
        let volume = (v.base * v.gain).clamp(0.0, 1.0);
        drop(v);
        player.set_volume(volume);
        true
    }

    /// 暂停淡出完成：在与 `resume` 相同的锁下置零音量并暂停播放器，避免与恢复操作竞态。
    fn finish_pause_fade(&self, player: &Arc<Player>, gen: u64) -> bool {
        let mut v = self.lock_volume();
        if v.gen != gen {
            return false;
        }
        v.gain = 0.0;
        player.set_volume(0.0);
        player.pause();
        true
    }
}

/// 平滑缓动曲线（smoothstep），让淡入淡出首尾更自然。
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

fn finalize_current_fade(
    inner: &Inner,
    player: &Arc<Player>,
    gen: u64,
    kind: FadeKind,
    to: f32,
) {
    match kind {
        FadeKind::FadeIn | FadeKind::ResumeFade => {
            let _ = inner.apply_gain(player, gen, to);
        }
        FadeKind::EndFade => {
            let _ = inner.apply_gain(player, gen, 0.0);
        }
        FadeKind::PauseFade => {
            inner.finish_pause_fade(player, gen);
        }
    }
}

/// 在后台线程中把当前播放器从 `from` 平滑淡到 `to`（增益倍率，最终音量 = 主音量 × 倍率）。
fn spawn_current_fade(
    inner: Arc<Inner>,
    player: Arc<Player>,
    gen: u64,
    from: f32,
    to: f32,
    duration_ms: u64,
    kind: FadeKind,
) {
    if duration_ms == 0 {
        finalize_current_fade(&inner, &player, gen, kind, to);
        return;
    }
    let cleanup_inner = inner.clone();
    let cleanup_player = player.clone();
    let result = std::thread::Builder::new()
        .name("audio-fade".into())
        .spawn(move || {
            let duration = Duration::from_millis(duration_ms.max(1));
            let start = Instant::now();
            loop {
                let t = (start.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.0);
                let gain = from + (to - from) * ease(t);
                if !inner.apply_gain(&player, gen, gain) {
                    return;
                }
                if t >= 1.0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(FADE_STEP_MS));
            }
            finalize_current_fade(&inner, &player, gen, kind, to);
        });
    if let Err(err) = result {
        eprintln!("failed to spawn audio fade thread: {err}");
        finalize_current_fade(&cleanup_inner, &cleanup_player, gen, kind, to);
    }
}

/// 旧播放器淡出：从 `from_ratio`（相对主音量）降到 0 后停止并移除。
fn spawn_fade_out_old(inner: Arc<Inner>, player: Arc<Player>, from_ratio: f32, duration_ms: u64) {
    if duration_ms == 0 {
        finish_fading(&inner, &player);
        return;
    }
    let cleanup_inner = inner.clone();
    let cleanup_player = player.clone();
    let result = std::thread::Builder::new()
        .name("audio-fade-out".into())
        .spawn(move || {
            let duration = Duration::from_millis(duration_ms.max(1));
            let start = Instant::now();
            loop {
                if !inner.is_fading(&player) {
                    return;
                }
                let t = (start.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.0);
                let ratio = from_ratio * (1.0 - ease(t));
                let base = inner.base_volume();
                player.set_volume((base * ratio).clamp(0.0, 1.0));
                if t >= 1.0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(FADE_STEP_MS));
            }
            finish_fading(&inner, &player);
        });
    if let Err(err) = result {
        eprintln!("failed to spawn audio fade thread: {err}");
        finish_fading(&cleanup_inner, &cleanup_player);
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
                volume: Mutex::new(VolumeState {
                    base: 0.8,
                    gain: 1.0,
                    gen: 0,
                }),
                load_token: AtomicU64::new(0),
                end_fade: AtomicBool::new(false),
                paused: AtomicBool::new(false),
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

    /// 与 [`Self::cancel_pending`] 类似，但让当前曲目在 `fade_ms` 内淡出后停止。
    pub fn cancel_pending_with_fade(&self, seq: u64, fade_ms: u64) {
        self.inner.load_token.store(seq, Ordering::SeqCst);
        self.stop_with_fade(fade_ms);
    }

    /// 开始一次新的加载：记录令牌为 `seq`。
    ///
    /// - `fade_ms > 0`：旧曲目继续播放，直到新曲目解码完成后再交叉淡出（加载慢时不会出现静音空档）；
    /// - `fade_ms == 0`：立即停止旧曲目，行为与旧版一致。
    pub fn begin_load(&self, seq: u64, fade_ms: u64) {
        self.inner.load_token.store(seq, Ordering::SeqCst);
        if fade_ms == 0 {
            self.stop();
        }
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

    /// 与 [`Self::load_file`] 相同，但用 `fade_ms` 做交叉淡化：旧曲淡出、新曲淡入。
    pub fn load_file_with_fade(
        &self,
        path: &Path,
        start_ms: u64,
        autoplay: bool,
        seq: u64,
        fade_ms: u64,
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
        // 在安装前保持静音，避免解码/入队期间以错误音量出声。
        player.set_volume(0.0);
        player.append(decoder);
        if start_ms > 0 {
            let _ = player.try_seek(Duration::from_millis(start_ms));
        }

        let fade_in = fade_ms > 0 && autoplay;
        let crossfade_out = fade_ms > 0 && autoplay;

        let mut guard = self.lock_player();
        if self.inner.load_token.load(Ordering::SeqCst) != seq {
            drop(guard);
            player.stop();
            return Ok(LoadOutcome::Cancelled);
        }

        // 替换当前播放器并重置增益状态；旧的淡入淡出线程因代际变化自动退出。
        let (old_gain, gen, new_volume) = {
            let mut v = self.inner.lock_volume();
            let old_gain = v.gain;
            v.gen = v.gen.wrapping_add(1);
            v.gain = if fade_in { 0.0 } else { 1.0 };
            (old_gain, v.gen, (v.base * v.gain).clamp(0.0, 1.0))
        };
        self.inner.end_fade.store(false, Ordering::SeqCst);
        self.inner.paused.store(!autoplay, Ordering::SeqCst);
        player.set_volume(new_volume);
        let previous = guard.replace(player.clone());
        if autoplay {
            player.play();
        } else {
            player.pause();
        }

        let mut old_to_fade = None;
        if let Some(previous) = previous {
            if crossfade_out && !previous.empty() {
                let mut fading = self.inner.fading.lock().unwrap_or_else(|e| e.into_inner());
                // 极快连续切歌时最多同时保留 2 个淡出中的旧播放器
                while fading.len() >= 2 {
                    let stale = fading.remove(0);
                    stale.stop();
                }
                fading.push(previous.clone());
                drop(fading);
                old_to_fade = Some(previous);
            } else {
                previous.stop();
            }
        }
        drop(guard);

        if let Some(previous) = old_to_fade {
            spawn_fade_out_old(self.inner.clone(), previous, old_gain, fade_ms);
        }
        if fade_in {
            spawn_current_fade(
                self.inner.clone(),
                player,
                gen,
                0.0,
                1.0,
                fade_ms,
                FadeKind::FadeIn,
            );
        }
        Ok(LoadOutcome::Loaded(total_ms))
    }

    /// 让当前曲目在 `ms` 毫秒内平滑淡出（用于队列末尾自然结束）。
    /// 返回 `true` 表示本次调用真正启动了淡出。
    pub fn fade_out_current(&self, ms: u64) -> bool {
        let Some(player) = self.inner.current_player() else {
            return false;
        };
        if self.inner.end_fade.swap(true, Ordering::SeqCst) {
            return false;
        }
        let (gen, from) = {
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            (v.gen, v.gain)
        };
        spawn_current_fade(
            self.inner.clone(),
            player,
            gen,
            from,
            0.0,
            ms,
            FadeKind::EndFade,
        );
        true
    }

    /// 取消曲末自然淡出并恢复当前音量（例如用户在结尾附近 Seek 回前面）。
    pub fn cancel_end_fade(&self) {
        if !self.inner.end_fade.swap(false, Ordering::SeqCst) {
            return;
        }
        if self.inner.paused.load(Ordering::SeqCst) {
            // 暂停淡出仍在进行时会自行归零并暂停；这里只清除曲末淡出标记。
            return;
        }
        let Some(player) = self.inner.current_player() else {
            return;
        };
        let (gen, volume) = {
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            v.gain = 1.0;
            (v.gen, v.base)
        };
        let _ = gen;
        player.set_volume(volume.clamp(0.0, 1.0));
    }

    /// 停止当前播放并释放全部播放器（包括正在淡出的旧播放器）。
    pub fn stop(&self) {
        self.inner.end_fade.store(false, Ordering::SeqCst);
        self.inner.paused.store(false, Ordering::SeqCst);
        let current = {
            let mut guard = self.lock_player();
            let current = guard.take();
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            v.gain = 1.0;
            current
        };
        let fading: Vec<Arc<Player>> = {
            let mut guard = self.lock_fading();
            std::mem::take(&mut *guard)
        };
        if let Some(player) = current {
            player.stop();
        }
        for player in fading {
            player.stop();
        }
    }

    /// 停止播放，但先让当前曲目在 `fade_ms` 内淡出（外部停止/快捷键停止时更柔和）。
    pub fn stop_with_fade(&self, fade_ms: u64) {
        if fade_ms == 0 {
            self.stop();
            return;
        }
        let Some(current) = self.lock_player().take() else {
            self.stop();
            return;
        };
        self.inner.end_fade.store(false, Ordering::SeqCst);
        self.inner.paused.store(false, Ordering::SeqCst);
        let from_gain = {
            let mut v = self.inner.lock_volume();
            let from = v.gain;
            v.gen = v.gen.wrapping_add(1);
            v.gain = 0.0;
            from
        };
        {
            let mut fading = self.lock_fading();
            while fading.len() >= 2 {
                let stale = fading.remove(0);
                stale.stop();
            }
            fading.push(current.clone());
        }
        spawn_fade_out_old(self.inner.clone(), current, from_gain, fade_ms);
    }

    /// 立即暂停（不淡出）。
    pub fn pause(&self) {
        self.inner.paused.store(true, Ordering::SeqCst);
        let current = self.inner.current_player();
        {
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            v.gain = 0.0;
        }
        if let Some(player) = &current {
            player.set_volume(0.0);
            player.pause();
        }
        let fading = self.lock_fading().clone();
        for player in fading {
            player.pause();
        }
    }

    /// 立即恢复播放（不淡入）。
    pub fn resume(&self) {
        self.inner.paused.store(false, Ordering::SeqCst);
        let (current, volume) = {
            let current = self.inner.current_player();
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            v.gain = 1.0;
            (current, v.base)
        };
        if let Some(player) = &current {
            player.set_volume(volume.clamp(0.0, 1.0));
            player.play();
        }
        let fading = self.lock_fading().clone();
        for player in fading {
            player.play();
        }
    }

    /// 暂停时先淡出再暂停。
    pub fn pause_with_fade(&self, fade_ms: u64) {
        if fade_ms == 0 {
            self.pause();
            return;
        }
        let Some(player) = self.inner.current_player() else {
            return;
        };
        self.inner.paused.store(true, Ordering::SeqCst);
        // 淡出的旧播放器立即暂停，避免暂停后仍能听到交叉淡化中的尾音。
        let fading = self.lock_fading().clone();
        for old in fading {
            old.pause();
        }
        let (gen, from) = {
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            (v.gen, v.gain)
        };
        spawn_current_fade(
            self.inner.clone(),
            player,
            gen,
            from,
            0.0,
            fade_ms,
            FadeKind::PauseFade,
        );
    }

    /// 继续播放时淡入。
    pub fn resume_with_fade(&self, fade_ms: u64) {
        if fade_ms == 0 {
            self.resume();
            return;
        }
        let Some(player) = self.inner.current_player() else {
            return;
        };
        self.inner.paused.store(false, Ordering::SeqCst);
        let (gen, from) = {
            let mut v = self.inner.lock_volume();
            v.gen = v.gen.wrapping_add(1);
            (v.gen, v.gain)
        };
        player.play();
        let fading = self.lock_fading().clone();
        for old in fading {
            old.play();
        }
        spawn_current_fade(
            self.inner.clone(),
            player,
            gen,
            from,
            1.0,
            fade_ms,
            FadeKind::ResumeFade,
        );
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
        let current = self.inner.current_player();
        let effective = {
            let mut v = self.inner.lock_volume();
            v.base = volume;
            (v.base * v.gain).clamp(0.0, 1.0)
        };
        if let Some(player) = current {
            player.set_volume(effective);
        }
    }

    pub fn volume(&self) -> f32 {
        self.inner.base_volume()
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

#[cfg(test)]
mod tests {
    use super::ease;

    #[test]
    fn ease_is_monotonic_and_bounded() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.5) > 0.4 && ease(0.5) < 0.6);
        let mut prev = 0.0;
        for i in 0..=100 {
            let value = ease(i as f32 / 100.0);
            assert!(value >= prev);
            prev = value;
        }
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
    }
}
