//! Phase 3 真实播放链路探针：播放地址解析 → 下载/缓存 → rodio 解码输出 → 进度/Seek/暂停/曲末。
//!
//! 运行：`cargo run --example audio_probe`
//! 需要已登录（复用应用保存的 Keyring / 文件凭据）。
//! 会以很低的音量（0.05）播放《孤勇者》数秒，并验证暂停、Seek 与曲末检测；首次运行会下载约 10MB 音频到 XDG 缓存目录。

use std::time::{Duration, Instant};

use directories::ProjectDirs;
use netease_linux_lib::audio::{AudioCache, AudioEngine, LoadOutcome};
use netease_linux_lib::ncm_api::NcmClient;

const SONG_GU_YONG_ZHE: u64 = 1901371647; // 陈奕迅《孤勇者》
const SONG_QING_TIAN: u64 = 186016; // 周杰伦《晴天》（无版权，用于验证友好报错）

const LEVEL: &str = "exhigh";

async fn sleep_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

#[tokio::main]
async fn main() {
    let mut failures = 0usize;
    let dirs = ProjectDirs::from("com", "netease-linux", "netease-linux")
        .expect("cannot determine XDG project directories");
    let config_dir = dirs.config_dir().to_path_buf();
    let audio_cache_dir = dirs.cache_dir().join("audio");

    let client = match NcmClient::new(&config_dir) {
        Ok(client) => client,
        Err(err) => {
            eprintln!("[FAIL] NcmClient::new: {err}");
            std::process::exit(1);
        }
    };
    let session = client.session_info().await;
    println!(
        "session: logged_in={} user={:?} storage={:?}",
        session.logged_in,
        session.user.as_ref().map(|u| u.nickname.as_str()),
        session.storage
    );
    if !session.logged_in {
        println!("[WARN] 未检测到登录态：在线播放地址可能需要登录，后续步骤可能失败");
    }

    // ------------------------------------------------------------------
    // 1. 播放地址解析 + 无版权歌曲的友好错误
    // ------------------------------------------------------------------
    println!("\n== 1. 播放地址解析 ==");
    let started = Instant::now();
    let url_info = match client.song_url(SONG_GU_YONG_ZHE, LEVEL).await {
        Ok(info) => {
            println!(
                "[ OK ] song_url(孤勇者, {LEVEL}) ({} ms): level={} br={} size={} type={} url={}",
                started.elapsed().as_millis(),
                info.level,
                info.br,
                info.size,
                info.kind,
                info.url
                    .as_deref()
                    .map(|u| format!("{}…({} 字符)", &u[..u.len().min(48)], u.len()))
                    .unwrap_or_else(|| "<无>".into())
            );
            Some(info)
        }
        Err(err) => {
            failures += 1;
            println!("[FAIL] song_url(孤勇者, {LEVEL}): {err}");
            None
        }
    };

    match client.song_url(SONG_QING_TIAN, LEVEL).await {
        Ok(info) => {
            println!(
                "[INFO] song_url(晴天) 返回了地址（url={:?}），跳过错误用例",
                info.url.is_some()
            );
        }
        Err(err) => {
            println!("[ OK ] song_url(晴天) 按预期报错：{err}");
        }
    }

    let Some(url_info) = url_info else {
        eprintln!("\n无法获取播放地址，终止音频引擎探测");
        std::process::exit(1);
    };
    let Some(url) = url_info.url.clone() else {
        eprintln!("\n播放地址为空，终止音频引擎探测");
        std::process::exit(1);
    };

    // ------------------------------------------------------------------
    // 2. 下载与缓存
    // ------------------------------------------------------------------
    println!("\n== 2. 下载与缓存 ==");
    let cache = AudioCache::new(audio_cache_dir.clone());
    println!("cache dir: {}", cache.dir().display());
    let started = Instant::now();
    let path = match cache.ensure(&url, SONG_GU_YONG_ZHE, LEVEL, &url_info.kind).await {
        Ok(path) => {
            let meta = std::fs::metadata(&path).ok();
            println!(
                "[ OK ] cache.ensure ({} ms) -> {} ({} bytes)",
                started.elapsed().as_millis(),
                path.display(),
                meta.map(|m| m.len()).unwrap_or(0)
            );
            path
        }
        Err(err) => {
            eprintln!("[FAIL] cache.ensure: {err}");
            std::process::exit(1);
        }
    };
    let started = Instant::now();
    match cache.ensure(&url, SONG_GU_YONG_ZHE, LEVEL, &url_info.kind).await {
        Ok(hit) if hit == path && started.elapsed() < Duration::from_millis(200) => {
            println!("[ OK ] 第二次 ensure 命中本地缓存（{} ms）", started.elapsed().as_millis());
        }
        Ok(hit) => println!("[INFO] 第二次 ensure 返回 {}（{} ms）", hit.display(), started.elapsed().as_millis()),
        Err(err) => {
            failures += 1;
            println!("[FAIL] 缓存命中检查: {err}");
        }
    }

    // ------------------------------------------------------------------
    // 3. rodio 音频引擎
    // ------------------------------------------------------------------
    println!("\n== 3. rodio 音频引擎 ==");
    let engine = AudioEngine::new();
    match engine.output_desc() {
        Ok(desc) => println!("[ OK ] 输出设备已打开：{desc}"),
        Err(err) => println!("[FAIL] 无法打开输出设备：{err}"),
    }
    let volume = 0.05;
    engine.set_volume(volume);
    println!("测试音量：{volume}");

    // 模拟一次加载令牌
    let seq = 1;
    engine.cancel_pending(seq);
    let started = Instant::now();
    match engine.load_file(&path, 0, true, seq) {
        Ok(LoadOutcome::Loaded(total)) => {
            println!(
                "[ OK ] load_file 成功（{} ms），解码器总时长 = {:?} ms",
                started.elapsed().as_millis(),
                total
            );
        }
        Ok(LoadOutcome::Cancelled) => {
            failures += 1;
            println!("[FAIL] load_file 被意外取消");
        }
        Err(err) => {
            eprintln!("[FAIL] load_file: {err}");
            std::process::exit(1);
        }
    }

    // 3.1 播放进度推进
    let mut last_pos = engine.position_ms().unwrap_or(0);
    println!("起始位置：{last_pos} ms");
    for i in 1..=5 {
        sleep_ms(400).await;
        let pos = engine.position_ms().unwrap_or(0);
        println!("  +{} ms: position={} ms", i * 400, pos);
        if pos <= last_pos {
            failures += 1;
            println!("[FAIL] 播放进度没有推进");
        }
        last_pos = pos;
    }
    if last_pos >= 1_200 {
        println!("[ OK ] 真实播放进度推进正常（{last_pos} ms）");
    } else {
        failures += 1;
        println!("[FAIL] 播放进度推进过慢：{last_pos} ms");
    }

    // 3.2 Seek
    let target = 60_000;
    match engine.seek(target) {
        Ok(()) => {
            sleep_ms(500).await;
            let pos = engine.position_ms().unwrap_or(0);
            println!("seek({target}) -> position={pos} ms");
            if pos >= target && pos < target + 3_000 {
                println!("[ OK ] Seek 生效");
            } else {
                failures += 1;
                println!("[FAIL] Seek 后位置异常：{pos} ms");
            }
        }
        Err(err) => {
            failures += 1;
            println!("[FAIL] seek: {err}");
        }
    }

    // 3.3 暂停 / 恢复
    engine.pause();
    sleep_ms(200).await;
    let paused_a = engine.position_ms().unwrap_or(0);
    sleep_ms(600).await;
    let paused_b = engine.position_ms().unwrap_or(0);
    println!("暂停期间位置：{paused_a} -> {paused_b} ms");
    if paused_a == paused_b {
        println!("[ OK ] 暂停后进度保持不动");
    } else {
        failures += 1;
        println!("[FAIL] 暂停后进度仍在变化");
    }
    engine.resume();
    sleep_ms(500).await;
    let resumed = engine.position_ms().unwrap_or(0);
    println!("恢复后位置：{resumed} ms");
    if resumed > paused_b {
        println!("[ OK ] 恢复播放后进度继续推进");
    } else {
        failures += 1;
        println!("[FAIL] 恢复播放后进度未推进");
    }

    // 3.4 曲末检测：重新加载拿到总时长，跳到结尾前 1.0 秒，等待播放结束
    engine.cancel_pending(2);
    match engine.load_file(&path, 0, true, 2) {
        Ok(LoadOutcome::Loaded(Some(total))) => {
            let near_end = total.saturating_sub(1_000);
            let _ = engine.seek(near_end);
            sleep_ms(1_900).await;
            let finished = engine.is_finished();
            println!("曲末检测：total={total} ms, seek({near_end}), finished={finished}");
            if finished {
                println!("[ OK ] 曲末自动结束（is_finished=true），ticker 将据此自动切歌");
            } else {
                failures += 1;
                println!("[FAIL] 播放到结尾后 is_finished 仍为 false");
            }
        }
        Ok(LoadOutcome::Cancelled) => {
            failures += 1;
            println!("[FAIL] 曲末测试加载被取消");
        }
        Ok(LoadOutcome::Loaded(None)) => {
            failures += 1;
            println!("[FAIL] 解码器未报告总时长，无法进行曲末测试");
        }
        Err(err) => {
            failures += 1;
            println!("[FAIL] 曲末测试加载失败：{err}");
        }
    }

    engine.stop();
    println!("\n=== 探针结束：failures={failures} ===");
    if failures > 0 {
        std::process::exit(1);
    }
}
