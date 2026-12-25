//! AI 推歌台：偏好初始化、候选歌曲召回、AI 选歌、播放反馈与偏好持续演化。
//!
//! 流程：
//! 1. 用户选择若干自己的歌单或歌曲作为初始偏好 → 拉取种子歌曲 → 交给 AI 总结成口味画像。
//! 2. 结合画像关键词/歌手，从网易云搜索、每日推荐、私人 FM 召回候选池。
//! 3. AI 从候选池中挑选下一批歌曲并给出推荐理由，注入播放器队列开始播放。
//! 4. 用户「喜欢 / 不喜欢 / 跳过」→ 记录反馈；「不喜欢」立即切歌；喜欢/不喜欢会触发
//!    AI 在后台更新本轮偏好画像，后续选歌参考最新画像与反馈。
//! 5. 初始化、画像与历史持久化到 SQLite settings，随时可重置。

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::ai::llm::{extract_json_text, LlmClient};
use crate::audio::{self, RepeatMode, Track};
use crate::ncm_api::Song;
use crate::storage::Storage;
use crate::AppState;

pub const STATION_STATE_EVENT: &str = "ai://state";

const SEEDS_KEY: &str = "ai_station_seeds";
const PROFILE_KEY: &str = "ai_station_profile";
const HISTORY_KEY: &str = "ai_station_history";

const MAX_HISTORY: usize = 300;
/// 每次让 AI 挑选的曲目数量
const PICK_BATCH: usize = 4;
/// 待播队列少于该数量时后台补充下一批
const PREFETCH_MIN_UPCOMING: usize = 2;
/// 分析初始口味时最多放进提示词的歌曲数
const MAX_SEED_PROMPT_SONGS: usize = 120;
/// 选歌时最多提供给 AI 的候选数
const MAX_CANDIDATES_FOR_PROMPT: usize = 40;
/// 本地候选池上限
const MAX_POOL_SONGS: usize = 500;
/// 反馈提示词中最多包含的最近反馈条数
const MAX_FEEDBACK_FOR_PROMPT: usize = 16;
/// 候选池多久后重新刷新（秒）
const POOL_STALE_SECS: u64 = 600;

const PROFILE_SYSTEM_PROMPT: &str = r#"你是一位专业的音乐推荐助手。你会根据用户提供的歌曲列表，总结其音乐口味，用于后续个性化选歌。
只输出一个 JSON 对象，不要输出任何解释或 Markdown 代码块。JSON 格式：
{"summary":"一句话概括用户口味（不超过 60 字）","favorite_artists":["歌手1","歌手2"],"keywords":["风格关键词1","关键词2"],"avoid":["尽量避开的风格或艺人"]}
要求：
- favorite_artists 最多 10 个，选择在列表里反复出现或最有代表性的歌手
- keywords 最多 8 个，描述曲风、语种、年代、情绪等适合用于搜索的关键词（例如：华语流行、民谣、R&B、摇滚、粤语、纯音乐、2000年代）
- avoid 可以为空；仅当列表中有明显与主流口味冲突的内容时才填写
- 所有内容使用简体中文"#;

const EVOLVE_SYSTEM_PROMPT: &str = r#"你是用户的 AI DJ，需要根据用户最新的「喜欢 / 不喜欢」反馈更新其本轮音乐口味画像。
只输出更新后的完整画像 JSON，不要输出任何解释或 Markdown 代码块，格式：
{"summary":"一句话概括当前口味（不超过 60 字）","favorite_artists":["歌手"],"keywords":["风格关键词"],"avoid":["尽量避开"]}
要求：
- 被「喜欢」的歌曲：强化其歌手与风格关键词；被「不喜欢」的歌曲：加入 avoid，并弱化或移除相关关键词与歌手
- 「跳过」只表示没听完，轻微降低倾向即可，不要当作强烈排斥
- 保持画像简洁：favorite_artists 最多 10 个，keywords 最多 8 个，avoid 最多 8 个
- 不要编造与种子歌曲或反馈无关的内容；使用简体中文"#;

const SELECT_SYSTEM_PROMPT: &str = r#"你是一位懂用户的 AI DJ，正在为用户实时挑选接下来要播放的歌曲。
你会看到用户当前的口味画像、最近的喜欢/不喜欢反馈，以及一批候选歌曲（带歌曲 ID）。
请严格遵守：
1. 只能选择候选列表中存在的歌曲 ID，严禁编造 ID。
2. 优先贴合用户喜欢的歌手与风格，同时保持适度探索和多样性，相邻推荐不要都是同一歌手。
3. 用户点了「不喜欢」的歌曲、歌手或风格要尽量避开；「喜欢」的可以多推荐同类型歌曲。
4. 推荐理由简短自然、有针对性（20 字以内），像朋友推荐一样，不要出现「根据算法 / 模型 / 数据」等字眼。
只输出 JSON：{"picks":[{"id":123,"reason":"..."}]}"#;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SeedSelection {
    #[serde(default)]
    pub playlist_ids: Vec<u64>,
    #[serde(default)]
    pub song_ids: Vec<u64>,
}

impl SeedSelection {
    pub fn is_empty(&self) -> bool {
        self.playlist_ids.is_empty() && self.song_ids.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct TasteProfile {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub favorite_artists: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub avoid: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackKind {
    Like,
    Dislike,
    Skip,
    Unavailable,
}

impl FeedbackKind {
    pub fn label(self) -> &'static str {
        match self {
            FeedbackKind::Like => "喜欢",
            FeedbackKind::Dislike => "不喜欢",
            FeedbackKind::Skip => "跳过",
            FeedbackKind::Unavailable => "无法播放",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationPick {
    pub song: Song,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationHistoryItem {
    pub song: Song,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub feedback: Option<FeedbackKind>,
    pub played_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiStationSnapshot {
    /// 快照版本号：每次生成快照严格递增，前端据此丢弃晚到的旧快照。
    pub revision: u64,
    /// AI 服务是否已配置完整（服务地址、模型、密钥）。
    pub configured: bool,
    pub has_seeds: bool,
    pub seed_playlists: Vec<u64>,
    pub seed_songs: Vec<u64>,
    pub profile: Option<TasteProfile>,
    /// 正在准备偏好或挑选首批歌曲（暖启动 / 恢复播放）
    pub warming: bool,
    pub warming_text: Option<String>,
    /// 推歌台当前是否掌控播放队列
    pub active: bool,
    /// 正在后台挑选下一批歌曲
    pub fetching: bool,
    /// 正在根据反馈更新口味画像
    pub updating_profile: bool,
    pub current: Option<StationPick>,
    pub current_feedback: Option<FeedbackKind>,
    pub queue: Vec<StationPick>,
    pub history: Vec<StationHistoryItem>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct AiStation {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<StationState>,
    /// 串行化「选歌并追加队列」流程
    gen_lock: tokio::sync::Mutex<()>,
    /// 串行化后台偏好画像更新
    pref_lock: tokio::sync::Mutex<()>,
    epoch: AtomicU64,
    updating_count: AtomicUsize,
    /// 快照版本号，保证命令返回与事件推送乱序时旧状态不会覆盖新状态
    snapshot_revision: AtomicU64,
}

struct StationState {
    seeds: Option<SeedSelection>,
    profile: Option<TasteProfile>,
    history: Vec<StationHistoryItem>,
    queue: Vec<StationPick>,
    current: Option<StationPick>,
    active: bool,
    warming: bool,
    warming_text: Option<String>,
    fetching: bool,
    error: Option<String>,

    // 仅运行期保留的状态
    candidates: Vec<Song>,
    pool_revision: u64,
    profile_revision: u64,
    pool_fetched_at: Option<Instant>,
    refresh_round: u64,
    seed_catalog: HashSet<u64>,
    failed_ids: HashSet<u64>,
    feedback_revision: u64,
    last_profile_attempt_revision: u64,
}

impl StationState {
    fn persist_seeds(&self, storage: &Storage) {
        match &self.seeds {
            Some(seed) if !seed.is_empty() => {
                if let Ok(raw) = serde_json::to_string(seed) {
                    let _ = storage.set_setting(SEEDS_KEY, &raw);
                }
            }
            _ => {
                let _ = storage.delete_setting(SEEDS_KEY);
            }
        }
    }

    fn persist_profile(&self, storage: &Storage) {
        match &self.profile {
            Some(profile) => {
                if let Ok(raw) = serde_json::to_string(profile) {
                    let _ = storage.set_setting(PROFILE_KEY, &raw);
                }
            }
            None => {
                let _ = storage.delete_setting(PROFILE_KEY);
            }
        }
    }

    fn persist_history(&self, storage: &Storage) {
        if let Ok(raw) = serde_json::to_string(&self.history) {
            let _ = storage.set_setting(HISTORY_KEY, &raw);
        }
    }
}

enum StartDecision {
    SkipAfterError,
    Warm,
    Picks(Vec<StationPick>),
    Fresh,
}

impl AiStation {
    pub fn new(storage: &Storage) -> Self {
        let seeds = read_json::<SeedSelection>(storage, SEEDS_KEY).filter(|s| !s.is_empty());
        let profile = read_json::<TasteProfile>(storage, PROFILE_KEY).map(sanitize_profile);
        let history = read_json::<Vec<StationHistoryItem>>(storage, HISTORY_KEY).unwrap_or_default();
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(StationState {
                    seeds,
                    profile,
                    history,
                    queue: Vec::new(),
                    current: None,
                    active: false,
                    warming: false,
                    warming_text: None,
                    fetching: false,
                    error: None,
                    candidates: Vec::new(),
                    pool_revision: 0,
                    profile_revision: 1,
                    pool_fetched_at: None,
                    refresh_round: 0,
                    seed_catalog: HashSet::new(),
                    failed_ids: HashSet::new(),
                    feedback_revision: 0,
                    last_profile_attempt_revision: 0,
                }),
                gen_lock: tokio::sync::Mutex::new(()),
                pref_lock: tokio::sync::Mutex::new(()),
                epoch: AtomicU64::new(0),
                updating_count: AtomicUsize::new(0),
                snapshot_revision: AtomicU64::new(0),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, StationState> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn current_epoch(&self) -> u64 {
        self.inner.epoch.load(Ordering::SeqCst)
    }

    fn snapshot_locked(
        &self,
        storage: &Storage,
        llm: &LlmClient,
        s: &StationState,
    ) -> AiStationSnapshot {
        let (seed_playlists, seed_songs, has_seeds) = match &s.seeds {
            Some(seed) => (
                seed.playlist_ids.clone(),
                seed.song_ids.clone(),
                !seed.is_empty(),
            ),
            None => (Vec::new(), Vec::new(), false),
        };
        let current_feedback = s.current.as_ref().and_then(|cur| {
            s.history
                .iter()
                .rev()
                .find(|h| h.song.id == cur.song.id)
                .and_then(|h| h.feedback)
        });
        AiStationSnapshot {
            revision: self
                .inner
                .snapshot_revision
                .fetch_add(1, Ordering::SeqCst)
                + 1,
            configured: llm.is_configured(storage),
            has_seeds,
            seed_playlists,
            seed_songs,
            profile: s.profile.clone(),
            warming: s.warming,
            warming_text: s.warming_text.clone(),
            active: s.active,
            fetching: s.fetching,
            updating_profile: self.inner.updating_count.load(Ordering::SeqCst) > 0,
            current: s.current.clone(),
            current_feedback,
            queue: s.queue.clone(),
            history: s.history.clone(),
            error: s.error.clone(),
        }
    }

    pub fn snapshot(&self, state: &AppState) -> AiStationSnapshot {
        let s = self.lock();
        self.snapshot_locked(&state.storage, &state.llm, &s)
    }

    fn emit_from_app(&self, app: &AppHandle) {
        let state = app.state::<AppState>();
        let snap = {
            let s = self.lock();
            self.snapshot_locked(&state.storage, &state.llm, &s)
        };
        let _ = app.emit(STATION_STATE_EVENT, snap);
    }

    // ------------------------------------------------------------------
    // 初始化 / 重置 / 开始播放
    // ------------------------------------------------------------------

    /// 保存初始偏好并开始暖启动（后台构建画像并挑选首批歌曲）。
    pub fn initialize(
        &self,
        app: &AppHandle,
        playlist_ids: Vec<u64>,
        song_ids: Vec<u64>,
    ) -> Result<AiStationSnapshot, String> {
        let playlist_ids = dedupe_ids(playlist_ids);
        let song_ids = dedupe_ids(song_ids);
        if playlist_ids.is_empty() && song_ids.is_empty() {
            return Err("请至少选择一个歌单或几首歌曲作为初始偏好".into());
        }
        let state = app.state::<AppState>();
        let epoch = self.inner.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let (snap, was_active) = {
            let mut s = self.lock();
            let was_active = s.active;
            s.seeds = Some(SeedSelection {
                playlist_ids,
                song_ids,
            });
            s.profile = None;
            s.history.clear();
            s.queue.clear();
            s.current = None;
            s.active = false;
            s.warming = true;
            s.warming_text = Some("正在读取你选择的歌单与歌曲…".into());
            s.fetching = false;
            s.error = None;
            s.candidates.clear();
            s.pool_revision = 0;
            s.profile_revision = 1;
            s.pool_fetched_at = None;
            s.refresh_round = 0;
            s.seed_catalog.clear();
            s.failed_ids.clear();
            s.feedback_revision = 0;
            s.last_profile_attempt_revision = 0;
            s.persist_seeds(&state.storage);
            let _ = state.storage.delete_setting(PROFILE_KEY);
            let _ = state.storage.delete_setting(HISTORY_KEY);
            let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
            (snap, was_active)
        };
        if was_active {
            audio::stop(app, &state);
        }
        let _ = app.emit(STATION_STATE_EVENT, snap.clone());
        self.spawn_warm_start(app.clone(), epoch);
        Ok(snap)
    }

    /// 清空初始化选择、画像、历史与队列，回到初始化界面。
    pub fn reset(&self, app: &AppHandle) -> AiStationSnapshot {
        let state = app.state::<AppState>();
        let was_active = { self.lock().active };
        self.inner.epoch.fetch_add(1, Ordering::SeqCst);
        let snap = {
            let mut s = self.lock();
            s.seeds = None;
            s.profile = None;
            s.history.clear();
            s.queue.clear();
            s.current = None;
            s.active = false;
            s.warming = false;
            s.warming_text = None;
            s.fetching = false;
            s.error = None;
            s.candidates.clear();
            s.pool_revision = 0;
            s.profile_revision = 0;
            s.pool_fetched_at = None;
            s.refresh_round = 0;
            s.seed_catalog.clear();
            s.failed_ids.clear();
            s.feedback_revision = 0;
            s.last_profile_attempt_revision = 0;
            let _ = state.storage.delete_setting(SEEDS_KEY);
            let _ = state.storage.delete_setting(PROFILE_KEY);
            let _ = state.storage.delete_setting(HISTORY_KEY);
            self.snapshot_locked(&state.storage, &state.llm, &s)
        };
        if was_active {
            audio::stop(app, &state);
        }
        let _ = app.emit(STATION_STATE_EVENT, snap.clone());
        snap
    }

    /// 开始 / 继续收听（首次初始化后的启动、应用重启后的恢复、或出错后的重试）。
    pub fn start(&self, app: &AppHandle) -> Result<AiStationSnapshot, String> {
        let state = app.state::<AppState>();
        let epoch = self.current_epoch();
        let (snap, decision) = {
            let mut s = self.lock();
            let has_seeds = s.seeds.as_ref().map(|x| !x.is_empty()).unwrap_or(false);
            if !has_seeds {
                return Err("请先选择歌单或歌曲作为初始偏好".into());
            }
            if s.active && s.error.is_none() {
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                return Ok(snap);
            }
            if s.warming || s.fetching {
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                return Ok(snap);
            }
            if s.active {
                // 播放中出错后重试：清掉错误并推进到下一首
                s.error = None;
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                (snap, StartDecision::SkipAfterError)
            } else if s.profile.is_none() {
                s.warming = true;
                s.warming_text = Some("正在读取你选择的歌单与歌曲…".into());
                s.error = None;
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                (snap, StartDecision::Warm)
            } else if !s.queue.is_empty() {
                let picks = std::mem::take(&mut s.queue);
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                (snap, StartDecision::Picks(picks))
            } else {
                s.warming = true;
                s.warming_text = Some("正在挑选为你推荐的歌曲…".into());
                s.error = None;
                let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
                (snap, StartDecision::Fresh)
            }
        };

        match decision {
            StartDecision::SkipAfterError => {
                let _ = app.emit(STATION_STATE_EVENT, snap.clone());
                self.spawn_skip_to_next(app.clone(), epoch);
                Ok(snap)
            }
            StartDecision::Warm => {
                let _ = app.emit(STATION_STATE_EVENT, snap.clone());
                self.spawn_warm_start(app.clone(), epoch);
                Ok(snap)
            }
            StartDecision::Picks(picks) => {
                let _ = app.emit(STATION_STATE_EVENT, snap);
                self.start_with_picks(app, epoch, picks)
            }
            StartDecision::Fresh => {
                let _ = app.emit(STATION_STATE_EVENT, snap.clone());
                self.spawn_start_fresh(app.clone(), epoch);
                Ok(snap)
            }
        }
    }

    fn spawn_warm_start(&self, app: AppHandle, epoch: u64) {
        let station = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = station.warm_start(&app, epoch).await {
                let changed = {
                    let mut s = station.lock();
                    if station.current_epoch() == epoch {
                        s.warming = false;
                        s.warming_text = None;
                        s.fetching = false;
                        s.error = Some(err);
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    station.emit_from_app(&app);
                }
            }
        });
    }

    async fn warm_start(&self, app: &AppHandle, epoch: u64) -> Result<(), String> {
        let state = app.state::<AppState>();
        let seeds = {
            let s = self.lock();
            if self.current_epoch() != epoch {
                return Ok(());
            }
            s.seeds
                .clone()
                .filter(|seed| !seed.is_empty())
                .ok_or("尚未选择初始偏好")?
        };
        let ncm = state.ncm.clone();

        // 1. 读取所选歌单与单独挑选的歌曲
        let mut songs: Vec<Song> = Vec::new();
        let mut seen: HashSet<u64> = HashSet::new();
        let mut errors: Vec<String> = Vec::new();
        for playlist_id in &seeds.playlist_ids {
            if self.current_epoch() != epoch {
                return Ok(());
            }
            match ncm.playlist_detail(*playlist_id, Some(300)).await {
                Ok(detail) => {
                    for song in detail.tracks {
                        if seen.insert(song.id) {
                            songs.push(song);
                        }
                    }
                }
                Err(err) => errors.push(err.to_string()),
            }
        }
        let missing_song_ids: Vec<u64> = seeds
            .song_ids
            .iter()
            .copied()
            .filter(|id| !seen.contains(id))
            .collect();
        if !missing_song_ids.is_empty() {
            if self.current_epoch() != epoch {
                return Ok(());
            }
            match ncm.song_detail(&missing_song_ids).await {
                Ok(list) => {
                    for song in list {
                        if seen.insert(song.id) {
                            songs.push(song);
                        }
                    }
                }
                Err(err) => errors.push(err.to_string()),
            }
        }
        if songs.is_empty() {
            return Err(if errors.is_empty() {
                "所选歌单和歌曲里没有可用的歌曲，请换一批再试".into()
            } else {
                format!("读取所选内容失败：{}", errors.join("；"))
            });
        }
        let total_songs = songs.len();
        {
            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return Ok(());
            }
            s.seed_catalog = songs.iter().map(|song| song.id).collect();
            s.warming_text = Some(format!("正在分析你选择的 {total_songs} 首歌…"));
        }
        self.emit_from_app(app);

        // 2. 让 AI 总结口味画像（失败则用本地启发式画像兜底）
        let config = state.llm.resolve_config(&state.storage)?;
        let lines = sample_song_lines(&songs, MAX_SEED_PROMPT_SONGS);
        let user_prompt = build_profile_prompt(&lines, total_songs);
        let raw = state
            .llm
            .chat(&config, PROFILE_SYSTEM_PROMPT, &user_prompt)
            .await
            .map_err(|err| format!("分析音乐口味失败：{err}"))?;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        let mut profile =
            sanitize_profile(parse_profile_response(&raw).unwrap_or_else(|| heuristic_profile(&songs)));
        if profile.favorite_artists.is_empty() && profile.keywords.is_empty() {
            profile.favorite_artists = heuristic_profile(&songs).favorite_artists;
            if profile.summary.is_empty() {
                profile.summary = heuristic_profile(&songs).summary;
            }
        }
        {
            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return Ok(());
            }
            s.profile = Some(profile);
            s.profile_revision = s.profile_revision.wrapping_add(1);
            s.warming_text = Some("正在为你挑选第一首歌…".into());
            s.persist_profile(&state.storage);
        }
        self.emit_from_app(app);

        // 3. 召回候选并让 AI 挑选首批歌曲
        let picks = self.generate_picks(app, epoch).await?;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        if picks.is_empty() {
            return Err("暂时没有找到合适的歌曲，请稍后重试".into());
        }
        self.start_with_picks(app, epoch, picks)?;
        Ok(())
    }

    fn spawn_start_fresh(&self, app: AppHandle, epoch: u64) {
        let station = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = station.start_fresh_task(&app, epoch).await {
                let changed = {
                    let mut s = station.lock();
                    if station.current_epoch() == epoch {
                        s.warming = false;
                        s.warming_text = None;
                        s.fetching = false;
                        s.error = Some(err);
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    station.emit_from_app(&app);
                }
            }
        });
    }

    async fn start_fresh_task(&self, app: &AppHandle, epoch: u64) -> Result<(), String> {
        let _guard = self.inner.gen_lock.lock().await;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        {
            let s = self.lock();
            if s.active {
                return Ok(());
            }
        }
        let picks = self.generate_picks_locked(app, epoch).await?;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        if picks.is_empty() {
            return Err("暂时没有找到合适的歌曲，请稍后再试".into());
        }
        self.start_with_picks(app, epoch, picks)?;
        Ok(())
    }

    fn start_with_picks(
        &self,
        app: &AppHandle,
        epoch: u64,
        picks: Vec<StationPick>,
    ) -> Result<AiStationSnapshot, String> {
        if picks.is_empty() {
            return Err("暂时没有可播放的推荐歌曲".into());
        }
        let state = app.state::<AppState>();
        let snap = {
            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return Err("推歌会话已重置".into());
            }
            s.active = true;
            s.warming = false;
            s.warming_text = None;
            s.fetching = false;
            s.error = None;
            s.current = Some(picks[0].clone());
            s.queue = picks[1..].to_vec();
            self.snapshot_locked(&state.storage, &state.llm, &s)
        };
        let tracks: Vec<Track> = picks.iter().map(|pick| song_to_track(&pick.song)).collect();
        let _ = app.emit(STATION_STATE_EVENT, snap);
        audio::set_shuffle(app, &state, false);
        audio::set_repeat_mode(app, &state, RepeatMode::Off);
        audio::play_queue(app, &state, tracks, 0);
        // play_queue 会同步触发曲目切换回调（写入已播放历史），返回最新快照
        Ok(self.snapshot(&state))
    }

    // ------------------------------------------------------------------
    // 选歌
    // ------------------------------------------------------------------

    async fn generate_picks(
        &self,
        app: &AppHandle,
        epoch: u64,
    ) -> Result<Vec<StationPick>, String> {
        let _guard = self.inner.gen_lock.lock().await;
        {
            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return Err("推歌会话已重置".into());
            }
            if s.profile.is_none() {
                return Err("音乐偏好尚未准备好".into());
            }
            if !s.warming {
                s.fetching = true;
            }
        }
        self.emit_from_app(app);
        let result = self.generate_picks_locked(app, epoch).await;
        {
            let mut s = self.lock();
            if self.current_epoch() == epoch {
                s.fetching = false;
            }
        }
        self.emit_from_app(app);
        result
    }

    /// 需在持有 `gen_lock` 的前提下调用。
    async fn generate_picks_locked(
        &self,
        app: &AppHandle,
        epoch: u64,
    ) -> Result<Vec<StationPick>, String> {
        let state = app.state::<AppState>();
        let profile_snapshot = {
            let s = self.lock();
            if self.current_epoch() != epoch {
                return Err("推歌会话已重置".into());
            }
            s.profile.clone().ok_or("音乐偏好尚未准备好")?
        };
        self.refresh_candidates(app, epoch, &profile_snapshot).await?;
        if self.current_epoch() != epoch {
            return Err("推歌会话已重置".into());
        }
        let is_vip = state
            .ncm
            .session_info()
            .await
            .user
            .map(|user| user.vip_type > 0)
            .unwrap_or(false);
        let (profile, history, queue, current, seed_catalog, failed_ids, pool) = {
            let s = self.lock();
            if self.current_epoch() != epoch {
                return Err("推歌会话已重置".into());
            }
            (
                s.profile.clone().ok_or("音乐偏好尚未准备好")?,
                s.history.clone(),
                s.queue.clone(),
                s.current.clone(),
                s.seed_catalog.clone(),
                s.failed_ids.clone(),
                s.candidates.clone(),
            )
        };

        let mut excluded: HashSet<u64> = HashSet::new();
        for item in &history {
            excluded.insert(item.song.id);
        }
        for pick in &queue {
            excluded.insert(pick.song.id);
        }
        if let Some(cur) = &current {
            excluded.insert(cur.song.id);
        }
        for id in &failed_ids {
            excluded.insert(*id);
        }
        // 优先避开初始种子歌曲，鼓励发现新歌；候选不足时再放宽
        let mut seed_excluded = excluded.clone();
        seed_excluded.extend(seed_catalog.iter().copied());

        let mut candidates = select_candidates(
            &pool,
            &profile,
            &history,
            &seed_excluded,
            is_vip,
            MAX_CANDIDATES_FOR_PROMPT,
        );
        if candidates.len() < PICK_BATCH {
            let relaxed = select_candidates(
                &pool,
                &profile,
                &history,
                &excluded,
                is_vip,
                MAX_CANDIDATES_FOR_PROMPT,
            );
            let existing: HashSet<u64> = candidates.iter().map(|song| song.id).collect();
            for song in relaxed {
                if !existing.contains(&song.id) && candidates.len() < MAX_CANDIDATES_FOR_PROMPT {
                    candidates.push(song);
                }
            }
        }
        if candidates.is_empty() {
            return Err("暂时没有找到更多可推荐的歌曲，可以稍后再试".into());
        }

        let config = state.llm.resolve_config(&state.storage)?;
        let prompt = build_select_prompt(&profile, &history, &candidates, PICK_BATCH);
        let raw = state
            .llm
            .chat(&config, SELECT_SYSTEM_PROMPT, &prompt)
            .await
            .map_err(|err| format!("AI 选歌失败：{err}"))?;
        let mut picks = parse_picks_response(&raw, &candidates, PICK_BATCH);
        if picks.is_empty() {
            picks = heuristic_picks(&candidates, &profile, &history, PICK_BATCH);
        }
        if picks.is_empty() {
            return Err("AI 没有挑选出可播放的歌曲，请重试".into());
        }
        Ok(picks)
    }

    async fn refresh_candidates(
        &self,
        app: &AppHandle,
        epoch: u64,
        profile: &TasteProfile,
    ) -> Result<Vec<Song>, String> {
        let state = app.state::<AppState>();
        let need = {
            let s = self.lock();
            let used = |song: &Song| candidate_is_used(song, &s);
            let unplayed = s.candidates.iter().filter(|song| !used(song)).count();
            let stale = s
                .pool_fetched_at
                .map(|t| t.elapsed() > Duration::from_secs(POOL_STALE_SECS))
                .unwrap_or(true);
            if s.pool_revision != s.profile_revision || unplayed < 12 || stale {
                Some((s.refresh_round, s.candidates.is_empty() || stale))
            } else {
                None
            }
        };

        if let Some((round, include_discovery)) = need {
            let ncm = state.ncm.clone();
            let mut gathered: Vec<Song> = Vec::new();
            let mut success = false;
            let queries = build_search_queries(profile);
            let offset = ((round % 3) * 20) as u32;
            for query in &queries {
                if self.current_epoch() != epoch {
                    return Err("推歌会话已重置".into());
                }
                match ncm.search(query, Some(20), Some(offset)).await {
                    Ok(result) => {
                        success = true;
                        gathered.extend(result.songs);
                    }
                    Err(err) => eprintln!("station search '{query}' failed: {err}"),
                }
            }
            if include_discovery {
                if self.current_epoch() != epoch {
                    return Err("推歌会话已重置".into());
                }
                match ncm.recommend_songs().await {
                    Ok(list) => {
                        if !list.is_empty() {
                            success = true;
                        }
                        gathered.extend(list);
                    }
                    Err(err) => eprintln!("station recommend_songs failed: {err}"),
                }
                if self.current_epoch() != epoch {
                    return Err("推歌会话已重置".into());
                }
                match ncm.personal_fm().await {
                    Ok(list) => {
                        if !list.is_empty() {
                            success = true;
                        }
                        gathered.extend(list);
                    }
                    Err(err) => eprintln!("station personal_fm failed: {err}"),
                }
            }

            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return Err("推歌会话已重置".into());
            }
            if success || !s.candidates.is_empty() {
                let mut known: HashSet<u64> = s.candidates.iter().map(|song| song.id).collect();
                for song in gathered {
                    if known.insert(song.id) {
                        s.candidates.push(song);
                    }
                }
                if s.candidates.len() > MAX_POOL_SONGS {
                    let overflow = s.candidates.len() - MAX_POOL_SONGS;
                    s.candidates.drain(0..overflow);
                }
                s.pool_revision = s.profile_revision;
                s.pool_fetched_at = Some(Instant::now());
                s.refresh_round = s.refresh_round.wrapping_add(1);
            } else if s.candidates.is_empty() {
                return Err("暂时无法从曲库获取候选歌曲，请检查网络后重试".into());
            }
        }

        let pool = { self.lock().candidates.clone() };
        if pool.is_empty() {
            return Err("暂时无法获取候选歌曲，请稍后重试".into());
        }
        Ok(pool)
    }

    fn spawn_ensure_upcoming(&self, app: AppHandle) {
        let station = self.clone();
        let epoch = self.current_epoch();
        tauri::async_runtime::spawn(async move {
            station.ensure_upcoming_task(app, epoch).await;
        });
    }

    async fn ensure_upcoming_task(&self, app: AppHandle, epoch: u64) {
        let _guard = self.inner.gen_lock.lock().await;
        if self.current_epoch() != epoch {
            return;
        }
        let need = {
            let s = self.lock();
            s.active && s.queue.len() < PREFETCH_MIN_UPCOMING
        };
        if !need {
            return;
        }
        {
            let mut s = self.lock();
            if self.current_epoch() != epoch || !s.active {
                return;
            }
            s.fetching = true;
        }
        self.emit_from_app(&app);

        let result = self.generate_picks_locked(&app, epoch).await;
        let mut to_append: Vec<StationPick> = Vec::new();
        let mut failed: Option<String> = None;
        {
            let mut s = self.lock();
            if self.current_epoch() != epoch {
                return;
            }
            s.fetching = false;
            match result {
                Ok(picks) if !picks.is_empty() => {
                    if s.active {
                        let mut fresh = Vec::new();
                        for pick in picks {
                            if !s.queue.iter().any(|p| p.song.id == pick.song.id)
                                && s.current.as_ref().map(|c| c.song.id) != Some(pick.song.id)
                            {
                                fresh.push(pick);
                            }
                        }
                        s.queue.extend(fresh.clone());
                        to_append = fresh;
                        s.error = None;
                    }
                }
                Ok(_) => {}
                Err(err) => failed = Some(err),
            }
        }
        if !to_append.is_empty() {
            let state = app.state::<AppState>();
            let tracks: Vec<Track> = to_append
                .iter()
                .map(|pick| song_to_track(&pick.song))
                .collect();
            audio::append_queue(&app, &state, tracks);
        } else if let Some(err) = failed {
            let mut s = self.lock();
            if self.current_epoch() == epoch {
                s.error = Some(format!("AI 暂时无法获取更多歌曲：{err}"));
            }
        }
        self.emit_from_app(&app);
    }

    // ------------------------------------------------------------------
    // 反馈与偏好演化
    // ------------------------------------------------------------------

    pub async fn like(
        &self,
        app: &AppHandle,
        song_id: u64,
        liked: bool,
    ) -> Result<AiStationSnapshot, String> {
        let state = app.state::<AppState>();
        {
            let s = self.lock();
            let known = s.history.iter().any(|h| h.song.id == song_id)
                || s.current.as_ref().map(|p| p.song.id) == Some(song_id);
            if !known {
                return Err("这首歌已不在本轮推歌中".into());
            }
        }
        state
            .ncm
            .like_song(song_id, liked)
            .await
            .map_err(|err| format!("红心操作失败：{err}"))?;
        self.record_like_feedback(app, song_id, liked)
    }

    /// 记录喜欢 / 取消喜欢（不调用网易云接口），用于已有红心操作同步反馈。
    fn record_like_feedback(
        &self,
        app: &AppHandle,
        song_id: u64,
        liked: bool,
    ) -> Result<AiStationSnapshot, String> {
        let state = app.state::<AppState>();
        let epoch = self.current_epoch();
        let (snap, changed) = {
            let mut s = self.lock();
            let known = s.history.iter().any(|h| h.song.id == song_id)
                || s.current.as_ref().map(|p| p.song.id) == Some(song_id);
            if !known {
                return Err("这首歌已不在本轮推歌中".into());
            }
            let mut changed = false;
            if let Some(item) = s.history.iter_mut().rev().find(|h| h.song.id == song_id) {
                let next = if liked {
                    Some(FeedbackKind::Like)
                } else if item.feedback == Some(FeedbackKind::Like) {
                    None
                } else {
                    item.feedback
                };
                if next != item.feedback {
                    item.feedback = next;
                    changed = true;
                }
            } else if let Some(current) = s
                .current
                .clone()
                .filter(|pick| pick.song.id == song_id)
            {
                s.history.push(StationHistoryItem {
                    song: current.song,
                    reason: current.reason,
                    feedback: if liked {
                        Some(FeedbackKind::Like)
                    } else {
                        None
                    },
                    played_at: now_secs(),
                });
                changed = true;
            }
            if changed {
                s.feedback_revision = s.feedback_revision.wrapping_add(1);
                s.persist_history(&state.storage);
            }
            let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
            (snap, changed)
        };
        let _ = app.emit(STATION_STATE_EVENT, snap.clone());
        if changed {
            self.spawn_evolve_profile(app.clone(), epoch);
        }
        Ok(snap)
    }

    pub fn dislike(&self, app: &AppHandle, song_id: u64) -> Result<AiStationSnapshot, String> {
        let state = app.state::<AppState>();
        let epoch = self.current_epoch();
        let (snap, changed) = {
            let mut s = self.lock();
            let is_current = s.current.as_ref().map(|p| p.song.id) == Some(song_id);
            let known = is_current || s.history.iter().any(|h| h.song.id == song_id);
            if !known {
                return Err("这首歌已不在本轮推歌中".into());
            }
            let mut changed = false;
            if let Some(item) = s.history.iter_mut().rev().find(|h| h.song.id == song_id) {
                if item.feedback != Some(FeedbackKind::Dislike) {
                    item.feedback = Some(FeedbackKind::Dislike);
                    changed = true;
                }
            } else if let Some(current) = s.current.clone() {
                s.history.push(StationHistoryItem {
                    song: current.song,
                    reason: current.reason,
                    feedback: Some(FeedbackKind::Dislike),
                    played_at: now_secs(),
                });
                changed = true;
            }
            if changed {
                s.feedback_revision = s.feedback_revision.wrapping_add(1);
                s.persist_history(&state.storage);
            }
            let snap = self.snapshot_locked(&state.storage, &state.llm, &s);
            (snap, changed)
        };
        let _ = app.emit(STATION_STATE_EVENT, snap.clone());
        if changed {
            self.spawn_evolve_profile(app.clone(), epoch);
        }
        // 用户点了不喜欢 → 立即切到下一首
        let should_advance = {
            let mut s = self.lock();
            let is_current = s.current.as_ref().map(|p| p.song.id) == Some(song_id);
            if is_current && s.active {
                s.error = None;
                true
            } else {
                false
            }
        };
        if should_advance {
            self.advance_or_spawn(app);
        }
        Ok(self.snapshot(&state))
    }

    pub fn skip(&self, app: &AppHandle) -> Result<AiStationSnapshot, String> {
        let state = app.state::<AppState>();
        let snap = {
            let mut s = self.lock();
            let Some(current) = s.current.clone() else {
                return Err("当前没有正在播放的推荐歌曲".into());
            };
            let mut changed = false;
            if let Some(item) = s
                .history
                .iter_mut()
                .rev()
                .find(|h| h.song.id == current.song.id)
            {
                if item.feedback.is_none() {
                    item.feedback = Some(FeedbackKind::Skip);
                    changed = true;
                }
            } else {
                s.history.push(StationHistoryItem {
                    song: current.song.clone(),
                    reason: current.reason.clone(),
                    feedback: Some(FeedbackKind::Skip),
                    played_at: now_secs(),
                });
                changed = true;
            }
            if changed {
                s.persist_history(&state.storage);
            }
            self.snapshot_locked(&state.storage, &state.llm, &s)
        };
        let _ = app.emit(STATION_STATE_EVENT, snap);
        if self.lock().active {
            self.advance_or_spawn(app);
        }
        // 切歌在 advance_or_spawn 中同步更新了 current / queue，返回最新快照
        Ok(self.snapshot(&state))
    }

    fn advance_or_spawn(&self, app: &AppHandle) {
        let state = app.state::<AppState>();
        let active = { self.lock().active };
        if !active {
            return;
        }
        if audio_has_next(&state) {
            audio::set_shuffle(app, &state, false);
            audio::next(app, &state);
        } else {
            let epoch = self.current_epoch();
            self.spawn_skip_to_next(app.clone(), epoch);
        }
    }

    fn spawn_skip_to_next(&self, app: AppHandle, epoch: u64) {
        let station = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = station.skip_to_next_task(&app, epoch).await {
                let changed = {
                    let mut s = station.lock();
                    if station.current_epoch() == epoch {
                        s.fetching = false;
                        if s.active {
                            s.error = Some(format!("AI 暂时无法推荐下一首：{err}"));
                        }
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    station.emit_from_app(&app);
                }
            }
        });
    }

    async fn skip_to_next_task(&self, app: &AppHandle, epoch: u64) -> Result<(), String> {
        let _guard = self.inner.gen_lock.lock().await;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        let state = app.state::<AppState>();
        {
            let s = self.lock();
            if !s.active {
                return Ok(());
            }
        }
        if !audio_has_next(&state) {
            {
                let mut s = self.lock();
                if self.current_epoch() != epoch || !s.active {
                    return Ok(());
                }
                s.fetching = true;
            }
            self.emit_from_app(app);
            let result = self.generate_picks_locked(app, epoch).await;
            let to_append: Vec<StationPick> = {
                let mut s = self.lock();
                if self.current_epoch() != epoch {
                    return Ok(());
                }
                s.fetching = false;
                let picks = result?;
                if !s.active {
                    return Ok(());
                }
                let mut fresh = Vec::new();
                for pick in picks {
                    if !s.queue.iter().any(|p| p.song.id == pick.song.id)
                        && s.current.as_ref().map(|c| c.song.id) != Some(pick.song.id)
                    {
                        fresh.push(pick);
                    }
                }
                s.queue.extend(fresh.clone());
                if !fresh.is_empty() {
                    s.error = None;
                }
                fresh
            };
            if !to_append.is_empty() {
                let tracks: Vec<Track> = to_append
                    .iter()
                    .map(|pick| song_to_track(&pick.song))
                    .collect();
                audio::append_queue(app, &state, tracks);
            }
            self.emit_from_app(app);
            if !audio_has_next(&state) {
                return Err("暂时没有更多可推荐的歌曲".into());
            }
        }
        audio::set_shuffle(app, &state, false);
        audio::next(app, &state);
        Ok(())
    }

    fn spawn_evolve_profile(&self, app: AppHandle, epoch: u64) {
        self.inner.updating_count.fetch_add(1, Ordering::SeqCst);
        self.emit_from_app(&app);
        let station = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = station.evolve_profile_task(&app, epoch).await {
                eprintln!("station profile update skipped: {err}");
            }
            station.inner.updating_count.fetch_sub(1, Ordering::SeqCst);
            station.emit_from_app(&app);
        });
    }

    async fn evolve_profile_task(&self, app: &AppHandle, epoch: u64) -> Result<(), String> {
        let _guard = self.inner.pref_lock.lock().await;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        let state = app.state::<AppState>();
        let (profile, history, revision) = {
            let mut s = self.lock();
            let revision = s.feedback_revision;
            if revision == 0 || revision <= s.last_profile_attempt_revision {
                return Ok(());
            }
            let Some(profile) = s.profile.clone() else {
                return Ok(());
            };
            s.last_profile_attempt_revision = revision;
            (profile, s.history.clone(), revision)
        };
        let config = state.llm.resolve_config(&state.storage)?;
        let prompt = build_evolve_prompt(&profile, &history, MAX_FEEDBACK_FOR_PROMPT);
        let raw = state
            .llm
            .chat(&config, EVOLVE_SYSTEM_PROMPT, &prompt)
            .await?;
        if self.current_epoch() != epoch {
            return Ok(());
        }
        let Some(updated) = parse_profile_response(&raw) else {
            return Err("AI 返回的偏好格式无效".into());
        };
        let updated = sanitize_profile(updated);
        if updated.summary.is_empty()
            && updated.favorite_artists.is_empty()
            && updated.keywords.is_empty()
            && updated.avoid.is_empty()
        {
            return Err("AI 返回的偏好内容为空".into());
        }
        let mut s = self.lock();
        if self.current_epoch() != epoch {
            return Ok(());
        }
        s.profile = Some(updated);
        s.profile_revision = s.profile_revision.wrapping_add(1);
        s.last_profile_attempt_revision = revision;
        s.persist_profile(&state.storage);
        Ok(())
    }
}

// ----------------------------------------------------------------------
// 播放器回调（由 audio 模块在曲目切换 / 失败 / 外部替换队列时调用）
// ----------------------------------------------------------------------

/// 把推歌台状态同步到播放器切换到的曲目上。返回是否需要持久化历史记录。
fn sync_station_track(s: &mut StationState, song_id: u64) -> bool {
    let mut history_changed = false;
    let current_id = s.current.as_ref().map(|p| p.song.id);
    if current_id == Some(song_id) {
        if s.history.last().map(|h| h.song.id) != Some(song_id) {
            if let Some(pick) = s.current.clone() {
                push_history(s, &pick, None);
                history_changed = true;
            }
        }
    } else if let Some(pos) = s.queue.iter().position(|pick| pick.song.id == song_id) {
        let pick = s.queue.remove(pos);
        s.current = Some(pick.clone());
        push_history(s, &pick, None);
        history_changed = true;
    } else if let Some(item) = s
        .history
        .iter()
        .rev()
        .find(|item| item.song.id == song_id)
        .cloned()
    {
        // 用户按「上一首」回到历史曲目
        s.current = Some(StationPick {
            song: item.song,
            reason: item.reason,
        });
    } else {
        // 出现了不属于推歌台队列的曲目
        s.active = false;
        s.current = None;
        s.queue.clear();
    }
    history_changed
}

/// 播放器切换到某首曲目（发起加载）时同步推歌台的当前曲目与待播队列。
///
/// 必须在切歌发起时立即调用，而不是等新曲目解码完成后再更新，
/// 否则加载期间前端显示的仍是上一首，与播放器实际曲目和播放状态错位。
/// 若新曲目后续加载失败，[`on_track_error`] 会将其标记为「无法播放」并继续切歌。
pub fn on_track_switched(app: &AppHandle, song_id: u64) {
    let app_state = app.state::<AppState>();
    let station = app_state.ai_station.clone();
    let need_more;
    {
        let mut s = station.lock();
        if !s.active {
            return;
        }
        if sync_station_track(&mut s, song_id) {
            s.persist_history(&app_state.storage);
        }
        need_more = s.active && s.queue.len() < PREFETCH_MIN_UPCOMING;
        let snap = station.snapshot_locked(&app_state.storage, &app_state.llm, &s);
        drop(s);
        let _ = app.emit(STATION_STATE_EVENT, snap);
    }
    if need_more {
        station.spawn_ensure_upcoming(app.clone());
    }
}

pub fn on_track_error(app: &AppHandle, song_id: u64) {
    let app_state = app.state::<AppState>();
    let station = app_state.ai_station.clone();
    let epoch = station.current_epoch();
    let (should_advance, snap) = {
        let mut s = station.lock();
        if !s.active {
            return;
        }
        let belongs = s.current.as_ref().map(|p| p.song.id) == Some(song_id)
            || s.queue.iter().any(|p| p.song.id == song_id)
            || s.history.iter().any(|h| h.song.id == song_id);
        if !belongs {
            return;
        }
        s.failed_ids.insert(song_id);
        let mut changed = false;
        if let Some(item) = s.history.iter_mut().rev().find(|h| h.song.id == song_id) {
            if item.feedback.is_none() {
                item.feedback = Some(FeedbackKind::Unavailable);
                changed = true;
            }
        }
        let was_current = s.current.as_ref().map(|p| p.song.id) == Some(song_id);
        s.queue.retain(|p| p.song.id != song_id);
        if was_current {
            s.current = None;
        }
        if changed {
            s.persist_history(&app_state.storage);
        }
        let snap = station.snapshot_locked(&app_state.storage, &app_state.llm, &s);
        (s.active && s.current.is_none(), snap)
    };
    let _ = app.emit(STATION_STATE_EVENT, snap);
    if should_advance {
        let station = app_state.ai_station.clone();
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = station.skip_to_next_task(&app_handle, epoch).await {
                let changed = {
                    let mut s = station.lock();
                    if station.current_epoch() == epoch {
                        s.fetching = false;
                        if s.active {
                            s.error = Some(format!("播放失败，暂时无法切换到下一首：{err}"));
                        }
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    station.emit_from_app(&app_handle);
                }
            }
        });
    }
}

/// 前端播放了其他页面的队列时，推歌台让出播放控制权（保留画像与历史）。
/// 用户通过播放栏红心按钮喜欢 / 取消喜欢了本轮推歌中的歌曲（网易云侧已处理），
/// 同步到推歌台反馈，让 AI 继续迭代偏好。不在本轮推歌中的歌曲会被忽略。
pub fn on_external_like(app: &AppHandle, song_id: u64, liked: bool) {
    let app_state = app.state::<AppState>();
    let station = app_state.ai_station.clone();
    let _ = station.record_like_feedback(app, song_id, liked);
}

pub fn on_external_queue(app: &AppHandle) {
    let app_state = app.state::<AppState>();
    let station = app_state.ai_station.clone();
    let snap = {
        let mut s = station.lock();
        let warming = s.warming;
        if !s.active && s.current.is_none() && s.queue.is_empty() && !warming && !s.fetching {
            None
        } else {
            if warming {
                // 取消正在进行的暖启动，避免之后抢回播放器
                station.inner.epoch.fetch_add(1, Ordering::SeqCst);
            }
            s.active = false;
            s.current = None;
            s.queue.clear();
            s.fetching = false;
            s.warming = false;
            s.warming_text = None;
            Some(station.snapshot_locked(&app_state.storage, &app_state.llm, &s))
        }
    };
    if let Some(snap) = snap {
        let _ = app.emit(STATION_STATE_EVENT, snap);
    }
}

// ----------------------------------------------------------------------
// 工具函数
// ----------------------------------------------------------------------

fn read_json<T: for<'de> Deserialize<'de>>(storage: &Storage, key: &str) -> Option<T> {
    let raw = storage.get_setting(key).ok().flatten()?;
    if raw.trim().is_empty() {
        return None;
    }
    serde_json::from_str(&raw).ok()
}

fn dedupe_ids(ids: Vec<u64>) -> Vec<u64> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(*id)).collect()
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn song_to_track(song: &Song) -> Track {
    Track {
        id: song.id,
        name: song.name.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        cover_url: if song.cover_url.is_empty() {
            None
        } else {
            Some(song.cover_url.clone())
        },
        duration_ms: song.duration_ms,
        local_path: None,
    }
}

fn push_history(s: &mut StationState, pick: &StationPick, feedback: Option<FeedbackKind>) {
    if s.history.last().map(|h| h.song.id) == Some(pick.song.id) {
        return;
    }
    s.history.push(StationHistoryItem {
        song: pick.song.clone(),
        reason: pick.reason.clone(),
        feedback,
        played_at: now_secs(),
    });
    if s.history.len() > MAX_HISTORY {
        let overflow = s.history.len() - MAX_HISTORY;
        s.history.drain(0..overflow);
    }
}

fn audio_has_next(state: &AppState) -> bool {
    let p = state.player.lock().unwrap_or_else(|e| e.into_inner());
    match (p.current_index, p.queue.len()) {
        (Some(idx), len) => idx + 1 < len,
        _ => false,
    }
}

fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn sanitize_profile(profile: TasteProfile) -> TasteProfile {
    TasteProfile {
        summary: truncate_chars(normalize_ws(&profile.summary).trim(), 160),
        favorite_artists: clean_list(profile.favorite_artists, 12, 40),
        keywords: clean_list(profile.keywords, 12, 30),
        avoid: clean_list(profile.avoid, 10, 30),
    }
}

fn clean_list(items: Vec<String>, max_items: usize, max_chars: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let text = truncate_chars(normalize_ws(&item).trim(), max_chars);
        if text.is_empty() {
            continue;
        }
        if out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&text))
        {
            continue;
        }
        out.push(text);
        if out.len() >= max_items {
            break;
        }
    }
    out
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(text.trim().to_string()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect(),
        Some(Value::String(text)) => text
            .split(['，', ',', '、', '/', ';', '；', '|'])
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_profile_response(raw: &str) -> Option<TasteProfile> {
    let text = extract_json_text(raw)?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let obj = value
        .get("profile")
        .filter(|v| v.is_object())
        .unwrap_or(&value);
    let summary = obj
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let favorite_artists = string_list(
        obj.get("favorite_artists")
            .or_else(|| obj.get("artists"))
            .or_else(|| obj.get("favoriteArtists")),
    );
    let keywords = string_list(obj.get("keywords"));
    let avoid = string_list(obj.get("avoid").or_else(|| obj.get("avoid_terms")));
    if summary.trim().is_empty()
        && favorite_artists.is_empty()
        && keywords.is_empty()
        && avoid.is_empty()
    {
        return None;
    }
    Some(TasteProfile {
        summary,
        favorite_artists,
        keywords,
        avoid,
    })
}

fn split_artists(artists: &str) -> Vec<String> {
    artists
        .split('/')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn heuristic_profile(songs: &[Song]) -> TasteProfile {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for song in songs {
        for artist in split_artists(&song.artists) {
            if !counts.contains_key(&artist) {
                order.push(artist.clone());
            }
            *counts.entry(artist).or_insert(0) += 1;
        }
    }
    order.sort_by(|a, b| {
        counts
            .get(b)
            .unwrap_or(&0)
            .cmp(counts.get(a).unwrap_or(&0))
    });
    let favorite_artists = order.into_iter().take(8).collect();
    TasteProfile {
        summary: format!("从你选择的 {} 首歌里，整理出你常听的歌手与相似风格", songs.len()),
        favorite_artists,
        keywords: Vec::new(),
        avoid: Vec::new(),
    }
}

fn format_song_line(song: &Song) -> String {
    let mut line = format!("{} - {}", song.name, song.artists);
    if !song.album.is_empty() {
        line.push_str(&format!("（专辑：{}）", song.album));
    }
    if !song.alias.is_empty() {
        line.push_str(&format!(" [别名：{}]", song.alias));
    }
    line
}

fn sample_song_lines(songs: &[Song], max: usize) -> Vec<String> {
    if songs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if songs.len() <= max {
        for song in songs {
            if seen.insert(song.id) {
                out.push(format_song_line(song));
            }
        }
        return out;
    }
    let step = songs.len() as f64 / max as f64;
    for index in 0..max {
        let position = ((index as f64) * step).floor() as usize;
        let song = &songs[position.min(songs.len() - 1)];
        if seen.insert(song.id) {
            out.push(format_song_line(song));
        }
    }
    out
}

fn build_profile_prompt(lines: &[String], total_songs: usize) -> String {
    let listed = if lines.len() == total_songs {
        format!("以下是用户选择的 {total_songs} 首歌：")
    } else {
        format!(
            "以下是用户选择的 {total_songs} 首歌中的 {} 首代表曲目：",
            lines.len()
        )
    };
    format!(
        "{listed}\n{}\n\n请总结这位用户的音乐口味，并按要求只输出 JSON。",
        lines.join("\n")
    )
}

fn build_search_queries(profile: &TasteProfile) -> Vec<String> {
    let mut queries = Vec::new();
    let mut seen = HashSet::new();
    for artist in profile.favorite_artists.iter().take(4) {
        let query = normalize_ws(artist);
        if !query.is_empty() && seen.insert(query.to_lowercase()) {
            queries.push(query);
        }
    }
    for keyword in profile.keywords.iter().take(4) {
        let query = normalize_ws(keyword);
        if !query.is_empty() && seen.insert(query.to_lowercase()) {
            queries.push(query);
        }
    }
    queries
}

fn candidate_is_used(song: &Song, s: &StationState) -> bool {
    if s.failed_ids.contains(&song.id) || s.seed_catalog.contains(&song.id) {
        return true;
    }
    if s.current.as_ref().map(|p| p.song.id) == Some(song.id) {
        return true;
    }
    if s.queue.iter().any(|p| p.song.id == song.id) {
        return true;
    }
    if s.history.iter().any(|h| h.song.id == song.id) {
        return true;
    }
    false
}

fn playable_for(song: &Song, is_vip: bool) -> bool {
    is_vip || !matches!(song.fee, 1 | 4)
}

fn is_avoided(song: &Song, profile: &TasteProfile) -> bool {
    if profile.avoid.is_empty() {
        return false;
    }
    let haystack = format!("{} {} {}", song.name, song.artists, song.album).to_lowercase();
    profile.avoid.iter().any(|term| {
        let term = term.trim().to_lowercase();
        term.chars().count() >= 2 && haystack.contains(&term)
    })
}

fn score_song(song: &Song, profile: &TasteProfile, history: &[StationHistoryItem]) -> i32 {
    let mut score = 0i32;
    let artists_lower = song.artists.to_lowercase();
    let haystack = format!("{} {} {}", song.name, song.artists, song.album).to_lowercase();
    for artist in &profile.favorite_artists {
        let lowered = artist.to_lowercase();
        if lowered.is_empty() {
            continue;
        }
        if artists_lower == lowered {
            score += 4;
        } else if artists_lower.contains(&lowered) {
            score += 3;
        }
    }
    for keyword in &profile.keywords {
        let lowered = keyword.to_lowercase();
        if !lowered.is_empty() && haystack.contains(&lowered) {
            score += 2;
        }
    }
    for item in history {
        let item_artists = item.song.artists.to_lowercase();
        if item_artists.is_empty() {
            continue;
        }
        match item.feedback {
            Some(FeedbackKind::Like) if artists_lower == item_artists => score += 2,
            Some(FeedbackKind::Dislike) if artists_lower == item_artists => score -= 4,
            _ => {}
        }
    }
    score
}

fn select_candidates(
    pool: &[Song],
    profile: &TasteProfile,
    history: &[StationHistoryItem],
    excluded: &HashSet<u64>,
    is_vip: bool,
    limit: usize,
) -> Vec<Song> {
    let mut scored: Vec<(i32, Song)> = pool
        .iter()
        .filter(|song| {
            !excluded.contains(&song.id) && !is_avoided(song, profile) && playable_for(song, is_vip)
        })
        .map(|song| (score_song(song, profile, history), song.clone()))
        .collect();
    scored.shuffle(&mut rand::thread_rng());
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, song)| song)
        .collect()
}

fn build_select_prompt(
    profile: &TasteProfile,
    history: &[StationHistoryItem],
    candidates: &[Song],
    batch: usize,
) -> String {
    let summary = if profile.summary.trim().is_empty() {
        "暂无"
    } else {
        profile.summary.trim()
    };
    let artists = join_or_none(&profile.favorite_artists);
    let keywords = join_or_none(&profile.keywords);
    let avoid = join_or_none(&profile.avoid);
    let feedback_lines: Vec<String> = history
        .iter()
        .rev()
        .filter_map(|item| {
            item.feedback.map(|feedback| {
                format!(
                    "[{}] {} - {}",
                    feedback.label(),
                    item.song.name,
                    item.song.artists
                )
            })
        })
        .take(MAX_FEEDBACK_FOR_PROMPT)
        .collect();
    let feedback_text = if feedback_lines.is_empty() {
        "暂无反馈".to_string()
    } else {
        feedback_lines.join("\n")
    };
    let candidate_lines: Vec<String> = candidates
        .iter()
        .map(|song| {
            let album = if song.album.is_empty() {
                "未知专辑"
            } else {
                song.album.as_str()
            };
            let seconds = song.duration_ms / 1000;
            format!(
                "id={} | {} | {} | {} | {}s",
                song.id, song.name, song.artists, album, seconds
            )
        })
        .collect();
    format!(
        "【当前口味画像】\n概述：{summary}\n喜欢的歌手：{artists}\n风格关键词：{keywords}\n尽量避开：{avoid}\n\n\
【最近的反馈（越靠前越新）】\n{feedback_text}\n\n\
【已播放】共 {} 首（请勿重复推荐）\n\n\
【候选歌曲】（只能从下列 ID 中选择）\n{}\n\n\
请从中挑选 {batch} 首接下来要推荐的歌，只输出 JSON：{{\"picks\":[{{\"id\":123,\"reason\":\"不超过 20 字的推荐理由\"}}]}}",
        history.len(),
        candidate_lines.join("\n")
    )
}

fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "暂无".to_string()
    } else {
        items.join("、")
    }
}

fn parse_picks_response(raw: &str, candidates: &[Song], batch: usize) -> Vec<StationPick> {
    let Some(text) = extract_json_text(raw) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let array = value
        .get("picks")
        .and_then(Value::as_array)
        .or_else(|| value.as_array());
    let Some(array) = array else {
        return Vec::new();
    };
    let by_id: HashMap<u64, &Song> = candidates.iter().map(|song| (song.id, song)).collect();
    let mut seen = HashSet::new();
    let mut picks = Vec::new();
    for item in array {
        let Some(id) = item.get("id").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        }) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let Some(song) = by_id.get(&id) else {
            continue;
        };
        let reason = item
            .get("reason")
            .and_then(Value::as_str)
            .map(|text| truncate_chars(normalize_ws(text).trim(), 48))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "根据你的口味挑选".to_string());
        picks.push(StationPick {
            song: (*song).clone(),
            reason,
        });
        if picks.len() >= batch {
            break;
        }
    }
    picks
}

fn heuristic_picks(
    candidates: &[Song],
    profile: &TasteProfile,
    history: &[StationHistoryItem],
    batch: usize,
) -> Vec<StationPick> {
    let mut scored: Vec<(i32, Song)> = candidates
        .iter()
        .map(|song| (score_song(song, profile, history), song.clone()))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored
        .into_iter()
        .take(batch)
        .map(|(_, song)| StationPick {
            song,
            reason: "根据你的口味为你挑选".to_string(),
        })
        .collect()
}

fn build_evolve_prompt(
    profile: &TasteProfile,
    history: &[StationHistoryItem],
    max_feedback: usize,
) -> String {
    let profile_json = json!({
        "summary": profile.summary,
        "favorite_artists": profile.favorite_artists,
        "keywords": profile.keywords,
        "avoid": profile.avoid,
    });
    let feedback_lines: Vec<String> = history
        .iter()
        .rev()
        .filter(|item| item.feedback.is_some())
        .take(max_feedback)
        .filter_map(|item| {
            item.feedback.map(|feedback| {
                format!(
                    "[{}] {} - {}（{}）",
                    feedback.label(),
                    item.song.name,
                    item.song.artists,
                    item.song.album
                )
            })
        })
        .collect();
    format!(
        "【当前口味画像】\n{}\n\n【最近反馈（越靠前越新）】\n{}\n\n请结合最新反馈更新画像，只输出完整 JSON。",
        profile_json,
        feedback_lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: u64, name: &str, artists: &str, fee: u32) -> Song {
        Song {
            id,
            name: name.into(),
            artists: artists.into(),
            album: "专辑".into(),
            album_id: 1,
            cover_url: String::new(),
            duration_ms: 200_000,
            fee,
            alias: String::new(),
        }
    }

    #[test]
    fn parses_profile_from_fenced_json() {
        let raw = "```json\n{\"summary\":\"喜欢华语流行\",\"favorite_artists\":[\"周杰伦\",\"陈奕迅\"],\"keywords\":[\"华语流行\", \"R&B\"],\"avoid\":[]}\n```";
        let profile = parse_profile_response(raw).expect("应能解析画像");
        assert_eq!(profile.summary, "喜欢华语流行");
        assert_eq!(profile.favorite_artists, vec!["周杰伦", "陈奕迅"]);
        assert_eq!(profile.keywords, vec!["华语流行", "R&B"]);
        assert!(parse_profile_response("{}").is_none());
    }

    #[test]
    fn sanitize_profile_dedupes_and_limits() {
        let profile = sanitize_profile(TasteProfile {
            summary: "  喜欢  民谣  ".into(),
            favorite_artists: vec!["周杰伦".into(), "周杰伦".into(), "".into()],
            keywords: vec!["民谣".into(), "民谣".into()],
            avoid: vec![],
        });
        assert_eq!(profile.summary, "喜欢 民谣");
        assert_eq!(profile.favorite_artists, vec!["周杰伦"]);
        assert_eq!(profile.keywords, vec!["民谣"]);
    }

    #[test]
    fn heuristic_profile_counts_artists() {
        let songs = vec![
            song(1, "晴天", "周杰伦", 1),
            song(2, "七里香", "周杰伦", 1),
            song(3, "十年", "陈奕迅 / 某人", 0),
        ];
        let profile = heuristic_profile(&songs);
        assert_eq!(profile.favorite_artists[0], "周杰伦");
        assert!(profile.favorite_artists.contains(&"陈奕迅".to_string()));
    }

    #[test]
    fn parses_picks_and_validates_candidate_ids() {
        let candidates = vec![
            song(10, "A", "歌手甲", 0),
            song(20, "B", "歌手乙", 0),
            song(30, "C", "歌手丙", 0),
        ];
        let raw = r#"{"picks":[{"id":20,"reason":"很适合你"},{"id":999,"reason":"不存在"},{"id":20,"reason":"重复"},{"id":"10","reason":" 第二首 "}]}"#;
        let picks = parse_picks_response(raw, &candidates, 4);
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0].song.id, 20);
        assert_eq!(picks[0].reason, "很适合你");
        assert_eq!(picks[1].song.id, 10);
        assert_eq!(picks[1].reason, "第二首");
    }

    #[test]
    fn select_candidates_filters_excluded_avoided_and_vip() {
        let mut candidates = vec![
            song(1, "VIP 歌", "歌手甲", 1),
            song(2, "普通歌", "歌手甲", 0),
            song(3, "被排除", "歌手乙", 0),
            song(4, "被避开", "歌手丙", 0),
        ];
        candidates.push(song(5, "付费专辑", "歌手丁", 4));
        let profile = TasteProfile {
            summary: "测试".into(),
            favorite_artists: vec!["歌手甲".into()],
            keywords: vec![],
            avoid: vec!["歌手丙".into()],
        };
        let mut excluded = HashSet::new();
        excluded.insert(3);
        let picked = select_candidates(&candidates, &profile, &[], &excluded, false, 10);
        let ids: Vec<u64> = picked.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![2]);
        let picked_vip = select_candidates(&candidates, &profile, &[], &excluded, true, 10);
        let vip_ids: Vec<u64> = picked_vip.iter().map(|s| s.id).collect();
        assert!(vip_ids.contains(&1));
        assert!(!vip_ids.contains(&3));
        assert!(!ids.contains(&4));
    }

    #[test]
    fn track_switched_moves_queued_pick_to_current() {
        let mut s = station_state(1);
        s.queue = vec![
            StationPick {
                song: song(2, "B", "歌手乙", 0),
                reason: "r2".into(),
            },
            StationPick {
                song: song(3, "C", "歌手丙", 0),
                reason: "r3".into(),
            },
        ];
        let history_changed = sync_station_track(&mut s, 2);
        assert!(history_changed);
        assert_eq!(s.current.as_ref().unwrap().song.id, 2);
        assert_eq!(
            s.queue.iter().map(|p| p.song.id).collect::<Vec<_>>(),
            vec![3]
        );
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.history[0].song.id, 2);
        assert!(s.history[0].feedback.is_none());
    }

    #[test]
    fn track_switched_to_same_current_records_history_once() {
        let mut s = station_state(1);
        assert!(sync_station_track(&mut s, 1));
        assert_eq!(s.history.len(), 1);
        assert!(!sync_station_track(&mut s, 1));
        assert_eq!(s.history.len(), 1);
    }

    #[test]
    fn track_switched_back_to_history_keeps_queue() {
        let mut s = station_state(2);
        s.queue = vec![StationPick {
            song: song(3, "C", "歌手丙", 0),
            reason: "r3".into(),
        }];
        s.history = vec![
            StationHistoryItem {
                song: song(1, "A", "歌手甲", 0),
                reason: "r1".into(),
                feedback: Some(FeedbackKind::Skip),
                played_at: 0,
            },
            StationHistoryItem {
                song: song(2, "B", "歌手乙", 0),
                reason: "r2".into(),
                feedback: None,
                played_at: 1,
            },
        ];
        assert!(!sync_station_track(&mut s, 1));
        assert_eq!(s.current.as_ref().unwrap().song.id, 1);
        assert_eq!(s.queue.len(), 1);
    }

    #[test]
    fn track_switched_to_unknown_deactivates_station() {
        let mut s = station_state(1);
        s.queue = vec![StationPick {
            song: song(2, "B", "歌手乙", 0),
            reason: "r2".into(),
        }];
        sync_station_track(&mut s, 999);
        assert!(!s.active);
        assert!(s.current.is_none());
        assert!(s.queue.is_empty());
    }

    fn station_state(current_id: u64) -> StationState {
        StationState {
            seeds: None,
            profile: None,
            history: Vec::new(),
            queue: Vec::new(),
            current: Some(StationPick {
                song: song(current_id, "当前", "歌手", 0),
                reason: String::new(),
            }),
            active: true,
            warming: false,
            warming_text: None,
            fetching: false,
            error: None,
            candidates: Vec::new(),
            pool_revision: 0,
            profile_revision: 0,
            pool_fetched_at: None,
            refresh_round: 0,
            seed_catalog: HashSet::new(),
            failed_ids: HashSet::new(),
            feedback_revision: 0,
            last_profile_attempt_revision: 0,
        }
    }

    #[test]
    fn prompt_includes_profile_and_candidates() {
        let profile = TasteProfile {
            summary: "喜欢民谣".into(),
            favorite_artists: vec!["陈鸿宇".into()],
            keywords: vec!["民谣".into()],
            avoid: vec!["重金属".into()],
        };
        let history = vec![StationHistoryItem {
            song: song(1, "理想三旬", "陈鸿宇", 0),
            reason: "test".into(),
            feedback: Some(FeedbackKind::Like),
            played_at: 0,
        }];
        let candidates = vec![song(2, "途中", "陈鸿宇", 0)];
        let prompt = build_select_prompt(&profile, &history, &candidates, 4);
        assert!(prompt.contains("喜欢民谣"));
        assert!(prompt.contains("陈鸿宇"));
        assert!(prompt.contains("[喜欢] 理想三旬"));
        assert!(prompt.contains("id=2"));
    }
}
