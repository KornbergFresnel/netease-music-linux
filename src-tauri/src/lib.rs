pub mod ai;
pub mod audio;
pub mod commands;
pub mod desktop;
pub mod local_music;
pub mod ncm_api;
pub mod storage;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{Manager, WindowEvent};
use tauri_plugin_window_state::StateFlags;

use crate::ai::llm::LlmClient;
use crate::ai::station::AiStation;
use crate::audio::prefetch::PrefetchManager;
use crate::audio::{AudioCache, AudioEngine, PlayerState};
use crate::ncm_api::NcmClient;
use crate::storage::Storage;

/// 全局应用状态：由 Tauri `manage` 注入，命令与后台任务通过 `State<AppState>` 访问。
pub struct AppState {
    pub player: Mutex<PlayerState>,
    pub storage: Storage,
    /// 网易云协议客户端（持有登录 Cookie 与 Keyring 凭据存储）。
    pub ncm: Arc<NcmClient>,
    /// rodio 音频输出引擎（持有输出设备流与当前播放器）。
    pub audio: AudioEngine,
    /// 音频下载与本地缓存（`<cache>/audio`）。
    pub cache: AudioCache,
    /// AI 服务客户端（OpenAI 兼容对话接口；密钥存钥匙串）。
    pub llm: LlmClient,
    /// AI 推歌台：偏好画像、候选池、队列与反馈演化。
    pub ai_station: AiStation,
    /// 队列预加载协调器：后台提前下载接下来的曲目。
    pub prefetch: PrefetchManager,
    /// 音源加载序号：每次切歌/重载自增，用于丢弃过期的异步加载结果。
    pub load_seq: AtomicU64,
    /// 托盘「退出」时置位，使 close 拦截放行真正的退出。
    pub quitting: AtomicBool,
    /// 待前端处理的外部打开参数（`netease://` 链接 / 本地音频文件路径）。
    pub pending_open: Mutex<Vec<String>>,
}

pub fn run() {
    tauri::Builder::default()
        // 插件注册顺序：单实例应尽早注册，避免第二实例执行后续初始化
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            desktop::deeplink::handle_args(app, &args);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(desktop::shortcuts::handle_event)
                .build(),
        )
        // 记忆主窗口尺寸/位置/最大化状态；桌面歌词窗口每次由 lyrics::toggle 重新定位
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED,
                )
                .with_denylist(&[desktop::lyrics::LYRICS_LABEL])
                .build(),
        )
        .setup(|app| {
            let storage = Storage::init()?;
            let ncm = Arc::new(NcmClient::new(storage.config_dir())?);
            let cache = AudioCache::new(storage.cache_dir().join("audio"));
            let llm = LlmClient::new(storage.config_dir())
                .map_err(|err| std::io::Error::other(err))?;
            let ai_station = AiStation::new(&storage);
            // 恢复持久化的网络代理设置（无效则忽略并直连）
            let saved_proxy = storage
                .get_setting(crate::ncm_api::proxy::PROXY_SETTING_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            if !saved_proxy.trim().is_empty() {
                match ncm.set_proxy(Some(&saved_proxy)) {
                    Ok(()) => {
                        if let Err(err) = cache.set_proxy(Some(&saved_proxy)) {
                            eprintln!("saved proxy not applied to audio cache: {err}");
                        }
                        if let Err(err) = llm.set_proxy(Some(&saved_proxy)) {
                            eprintln!("saved proxy not applied to AI client: {err}");
                        }
                    }
                    Err(err) => eprintln!("saved proxy ignored: {err}"),
                }
            }
            // 输出设备流必须在主线程创建并常驻
            let preload_enabled = audio::prefetch::preload_enabled(&storage);
            let audio = AudioEngine::new();
            let prefetch = PrefetchManager::new(preload_enabled);
            app.manage(AppState {
                player: Mutex::new(PlayerState::default()),
                storage,
                ncm,
                audio,
                cache,
                llm,
                ai_station,
                prefetch,
                load_seq: AtomicU64::new(0),
                quitting: AtomicBool::new(false),
                pending_open: Mutex::new(Vec::new()),
            });

            let startup_args: Vec<String> = std::env::args().skip(1).collect();
            desktop::deeplink::handle_args(app.handle(), &startup_args);

            if let Err(err) = desktop::tray::setup(app.handle()) {
                eprintln!("failed to setup system tray: {err}");
            }
            // 恢复桌面歌词窗口的置顶设置（默认开启）
            desktop::lyrics::apply_saved_always_on_top(app.handle());
            audio::spawn_ticker(app.handle().clone());
            audio::prefetch::spawn_worker(app.handle().clone());
            desktop::mpris::setup(app.handle());
            desktop::shortcuts::setup(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            // 主窗口关闭 → 最小化到托盘；真正退出走托盘菜单「退出」
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.state::<AppState>();
                    if !state.quitting.load(Ordering::SeqCst) {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::lyrics_toggle,
            commands::player_get_state,
            commands::player_toggle_play,
            commands::player_next,
            commands::player_prev,
            commands::player_play_queue,
            commands::player_seek,
            commands::player_set_volume,
            commands::player_toggle_shuffle,
            commands::player_cycle_repeat,
            commands::settings_get_all,
            commands::settings_set,
            commands::cache_stats,
            commands::cache_clear,
            commands::proxy_set,
            commands::ncm_session_info,
            commands::ncm_login_qr_start,
            commands::ncm_login_qr_check,
            commands::ncm_logout,
            commands::ncm_user_playlists,
            commands::ncm_playlist_detail,
            commands::ncm_recommend_songs,
            commands::ncm_toplist,
            commands::ncm_search,
            commands::ncm_lyric,
            commands::ncm_song_url,
            commands::ncm_personal_fm,
            commands::ncm_fm_trash,
            commands::ncm_liked_ids,
            commands::ncm_like_song,
            commands::ncm_playlist_create,
            commands::ncm_playlist_update,
            commands::ncm_playlist_delete,
            commands::ncm_playlist_add_tracks,
            commands::ncm_playlist_remove_tracks,
            commands::ncm_song_detail,
            commands::local_music_dirs,
            commands::local_music_set_dirs,
            commands::local_music_scan,
            commands::local_music_read_files,
            commands::deeplink_take_pending,
            commands::llm_get_config,
            commands::llm_set_config,
            commands::llm_set_api_key,
            commands::llm_clear_api_key,
            commands::llm_test,
            commands::ai_station_snapshot,
            commands::ai_station_initialize,
            commands::ai_station_start,
            commands::ai_station_reset,
            commands::ai_station_like,
            commands::ai_station_dislike,
            commands::ai_station_skip,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Netease Linux");
}
