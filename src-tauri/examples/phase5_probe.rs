//! Phase 5 真实接口探针：私人 FM、红心 / 取消、红心列表与歌单增删改查。
//! 运行：`cargo run --example phase5_probe`
//! 探针会恢复到原始状态：取消测试红心、删除测试歌单。

use directories::ProjectDirs;
use netease_linux_lib::ncm_api::NcmClient;

#[tokio::main]
async fn main() {
    let dirs = ProjectDirs::from("com", "netease-linux", "netease-linux").expect("dirs");
    let client = NcmClient::new(dirs.config_dir()).expect("client");
    let Some(user) = client.session_info().await.user else {
        eprintln!("未登录，无法探测");
        std::process::exit(1);
    };
    println!("logged in uid={} nickname={}", user.user_id, user.nickname);
    let mut failures = 0usize;

    // 1. 私人 FM
    let fm = match client.personal_fm().await {
        Ok(list) => {
            println!("personal_fm: {} songs; first={:?}", list.len(), list.first().map(|s| (&s.name, &s.artists, s.duration_ms)));
            if list.is_empty() { failures += 1; }
            list
        }
        Err(err) => { eprintln!("personal_fm failed: {err}"); failures += 1; vec![] }
    };

    // 2. 红心列表
    let liked_before = match client.liked_ids(None).await {
        Ok(ids) => { println!("liked_ids: {} ids", ids.len()); ids }
        Err(err) => { eprintln!("liked_ids failed: {err}"); failures += 1; vec![] }
    };

    // 3. 红心 / 取消红心（选一首 FM 中未喜欢的歌，操作后恢复）
    if let Some(song) = fm.iter().find(|s| !liked_before.contains(&s.id)) {
        println!("like roundtrip song={} ({})", song.id, song.name);
        if let Err(err) = client.like_song(song.id, true).await { eprintln!("like(true) failed: {err}"); failures += 1; }
        match client.liked_ids(None).await {
            Ok(ids) if ids.contains(&song.id) => println!("  liked after like=true: yes"),
            Ok(_) => { eprintln!("  liked after like=true: no"); failures += 1; }
            Err(err) => { eprintln!("  liked_ids failed: {err}"); failures += 1; }
        }
        if let Err(err) = client.like_song(song.id, false).await { eprintln!("like(false) failed: {err}"); failures += 1; }
        match client.liked_ids(None).await {
            Ok(ids) if !ids.contains(&song.id) => println!("  liked after like=false: no (restored)"),
            Ok(_) => { eprintln!("  liked after like=false: still liked"); failures += 1; }
            Err(err) => { eprintln!("  liked_ids failed: {err}"); failures += 1; }
        }
    } else {
        println!("like roundtrip skipped (no unliked FM song)");
    }

    // 4. 歌单增删改查 + 加歌 / 移歌（清理测试歌单）
    let created = client.create_playlist("__phase5_probe__", Some(10)).await;
    match created {
        Ok(playlist) => {
            let pid = playlist.id;
            println!("create_playlist: id={pid} name={} creator_id={}", playlist.name, playlist.creator_id);
            if let Err(err) = client.update_playlist(pid, Some("__phase5_probe_renamed__"), Some("probe desc")).await {
                eprintln!("update_playlist failed: {err}"); failures += 1;
            } else {
                println!("update_playlist: ok");
            }
            let track_id = fm.first().map(|s| s.id).unwrap_or(1382778878);
            if let Err(err) = client.playlist_add_tracks(pid, &[track_id]).await {
                eprintln!("playlist_add_tracks failed: {err}"); failures += 1;
            }
            match client.playlist_detail(pid, Some(10)).await {
                Ok(detail) => {
                    println!("after add: name={} track_count={} total={}", detail.playlist.name, detail.playlist.track_count, detail.total);
                    if detail.playlist.name != "__phase5_probe_renamed__" || !detail.tracks.iter().any(|t| t.id == track_id) {
                        eprintln!("  playlist verify failed"); failures += 1;
                    }
                }
                Err(err) => { eprintln!("playlist_detail failed: {err}"); failures += 1; }
            }
            if let Err(err) = client.playlist_remove_tracks(pid, &[track_id]).await {
                eprintln!("playlist_remove_tracks failed: {err}"); failures += 1;
            }
            match client.playlist_detail(pid, Some(10)).await {
                Ok(detail) => println!("after remove: total={}", detail.total),
                Err(err) => { eprintln!("playlist_detail failed: {err}"); failures += 1; }
            }
            if let Err(err) = client.delete_playlist(pid).await {
                eprintln!("delete_playlist failed: {err}"); failures += 1;
            } else {
                let exists = client.user_playlists(None).await.map(|list| list.iter().any(|p| p.id == pid)).unwrap_or(true);
                println!("after delete: exists={exists}");
                if exists { failures += 1; }
            }
        }
        Err(err) => { eprintln!("create_playlist failed: {err}"); failures += 1; }
    }

    // 5. 私人 FM 不感兴趣（对第一首 FM 歌曲）
    if let Some(song) = fm.first() {
        match client.fm_trash(song.id).await {
            Ok(()) => println!("fm_trash: ok (song {})", song.id),
            Err(err) => { eprintln!("fm_trash failed: {err}"); failures += 1; }
        }
    }

    println!("failures={failures}");
    if failures > 0 { std::process::exit(1); }
}
