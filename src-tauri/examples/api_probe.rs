//! 真实接口连通性探针（只读匿名接口 + 二维码 unikey；不修改账号数据）。
//!
//! 运行：`cargo run --example api_probe`
//! 可选：`NCM_PROBE_KEYRING=1 cargo run --example api_probe` 额外验证凭据存储的
//! 写入 → 读取 → 清除流程（会临时写入 GNOME Keyring 的 `netease-session-cookie` 条目）。

use std::time::Instant;

use netease_linux_lib::ncm_api::auth::{CredentialStore, StorageKind};
use netease_linux_lib::ncm_api::NcmClient;

const CHART_SOARING: u64 = 19723756; // 飙升榜
const SONG_QING_TIAN: u64 = 186016; // 周杰伦《晴天》

fn preview(s: &str, max_chars: usize) -> String {
    let cleaned: String = s
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    let mut chars = cleaned.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

async fn step<T, F, P>(name: &str, fut: F, report: P)
where
    F: std::future::Future<Output = Result<T, netease_linux_lib::ncm_api::NcmError>>,
    P: FnOnce(&T) -> String,
{
    let started = Instant::now();
    match fut.await {
        Ok(value) => println!(
            "[ OK ] {name} ({:>4} ms)\n       {}",
            started.elapsed().as_millis(),
            report(&value)
        ),
        Err(err) => println!(
            "[FAIL] {name} ({:>4} ms)\n       {err}",
            started.elapsed().as_millis()
        ),
    }
}

#[tokio::main]
async fn main() {
    let config_dir = std::env::temp_dir().join("netease-linux-probe-config");
    std::fs::create_dir_all(&config_dir).expect("create probe config dir");
    let client = NcmClient::new(&config_dir).expect("create NcmClient");

    println!("== 会话 ==");
    let session = client.session_info().await;
    println!(
        "[INFO] logged_in={} user={:?} storage={:?}",
        session.logged_in,
        session.user.as_ref().map(|u| &u.nickname),
        session.storage
    );

    println!("\n== 匿名只读接口 ==");
    step(
        "toplist",
        client.toplist(),
        |charts| {
            format!(
                "{} 个榜单：{}",
                charts.len(),
                charts
                    .iter()
                    .take(6)
                    .map(|c| format!("{}({})", c.name, c.track_count))
                    .collect::<Vec<_>>()
                    .join("、")
            )
        },
    )
    .await;

    step(
        "playlist_detail(飙升榜, limit=10)",
        client.playlist_detail(CHART_SOARING, Some(10)),
        |detail| {
            format!(
                "{} · total={} tracks={} · 第一首：{} - {} ({})",
                detail.playlist.name,
                detail.total,
                detail.tracks.len(),
                detail.tracks.first().map(|s| s.name.as_str()).unwrap_or("-"),
                detail.tracks.first().map(|s| s.artists.as_str()).unwrap_or("-"),
                detail.tracks.first().map(|s| s.album.as_str()).unwrap_or("-"),
            )
        },
    )
    .await;

    step(
        "search(\"周杰伦 晴天\", limit=5)",
        client.search("周杰伦 晴天", Some(5), Some(0)),
        |res| {
            format!(
                "songCount={} hasMore={} 返回 {} 首：{}",
                res.song_count,
                res.has_more,
                res.songs.len(),
                res.songs
                    .iter()
                    .map(|s| format!("{} - {} [{}]", s.name, s.artists, s.duration_ms))
                    .collect::<Vec<_>>()
                    .join("；")
            )
        },
    )
    .await;

    step(
        "song_detail([晴天])",
        client.song_detail(&[SONG_QING_TIAN]),
        |songs| {
            format!(
                "{} 首：{}",
                songs.len(),
                songs
                    .iter()
                    .map(|s| format!(
                        "{} - {} / {} fee={} {}ms cover={}",
                        s.name, s.artists, s.album, s.fee, s.duration_ms, s.cover_url
                    ))
                    .collect::<Vec<_>>()
                    .join("；")
            )
        },
    )
    .await;

    step("lyric(晴天)", client.lyric(SONG_QING_TIAN), |lyric| {
        format!(
            "lrc={} 字符 / {} 行，tlyric={} 字符 / {} 行，yrc={} 字符；预览：{}",
            lyric.lrc.chars().count(),
            lyric.lrc.lines().count(),
            lyric.tlyric.chars().count(),
            lyric.tlyric.lines().count(),
            lyric.yrc.chars().count(),
            preview(&lyric.lrc, 60)
        )
    })
    .await;
    step("lyric(孤勇者，含 yrc)", client.lyric(1901371647), |lyric| {
        format!(
            "lrc={} 行，yrc={} 字符，预览：{}",
            lyric.lrc.lines().count(),
            lyric.yrc.chars().count(),
            preview(&lyric.yrc, 60)
        )
    })
    .await;

    step(
        "song_url(孤勇者, exhigh)",
        client.song_url(1901371647, "exhigh"),
        |url| {
            format!(
                "url={} level={} br={} size={} type={} msg={}",
                url.url
                    .as_deref()
                    .map(|u| {
                        let host = u.split('/').nth(2).unwrap_or("?");
                        format!("https://{host}/…({} 字符)", u.len())
                    })
                    .unwrap_or_else(|| "<无>".into()),
                url.level,
                url.br,
                url.size,
                url.kind,
                url.message
            )
        },
    )
    .await;

    println!("\n== 二维码登录（不扫码，仅验证 unikey 与轮询状态码 801） ==");
    match client.login_qr_start().await {
        Ok(qr) => {
            println!("[ OK ] login_qr_start key={} url={}", qr.key, qr.url);
            step(
                "login_qr_check(未扫码)",
                client.login_qr_check(&qr.key),
                |check| format!("code={} message={:?}", check.code, check.message),
            )
            .await;
        }
        Err(err) => println!("[FAIL] login_qr_start: {err}"),
    }

    println!("\n== 需要登录的接口（未登录时预期返回错误） ==");
    step("recommend_songs", client.recommend_songs(), |songs| {
        format!("返回 {} 首", songs.len())
    })
    .await;
    step("user_playlists", client.user_playlists(None), |list| {
        format!("返回 {} 个歌单", list.len())
    })
    .await;

    if std::env::var("NCM_PROBE_KEYRING").is_ok() {
        println!("\n== 凭据存储（Keyring → 回退文件） ==");
        let store = CredentialStore::new(&config_dir);
        let sample = "MUSIC_U=probe-only; __csrf=probe";
        let kind = store.save(sample);
        println!(
            "[INFO] save → {}",
            match kind {
                StorageKind::Keyring => "Keyring",
                StorageKind::File => "File",
            }
        );
        let loaded = store.load();
        println!(
            "[{}] load → {:?} / {:?}",
            if loaded.as_ref().map(|(c, _)| c.as_str()) == Some(sample) {
                " OK "
            } else {
                "FAIL"
            },
            loaded.as_ref().map(|(c, _)| c.as_str()),
            loaded.as_ref().map(|(_, k)| *k)
        );
        store.clear();
        println!("[INFO] clear → load 结果 = {:?}", store.load());
    }
}
