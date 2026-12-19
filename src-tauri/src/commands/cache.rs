//! 缓存管理命令：统计与清理 `<cache>/audio` 与 `<cache>/cover`。

use std::path::Path;

use serde::Serialize;
use tauri::State;

use crate::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct CacheStats {
    pub audio_bytes: u64,
    pub audio_files: u64,
    pub cover_bytes: u64,
    pub cover_files: u64,
    pub total_bytes: u64,
}

fn dir_stats(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                files += 1;
            }
        }
    }
    (bytes, files)
}

fn stats_for(cache_dir: &Path) -> CacheStats {
    let (audio_bytes, audio_files) = dir_stats(&cache_dir.join("audio"));
    let (cover_bytes, cover_files) = dir_stats(&cache_dir.join("cover"));
    CacheStats {
        audio_bytes,
        audio_files,
        cover_bytes,
        cover_files,
        total_bytes: audio_bytes.saturating_add(cover_bytes),
    }
}

fn clear_dir(dir: &Path) -> Result<(), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("读取缓存目录失败：{err}")),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = entry
            .metadata()
            .map_err(|err| format!("读取缓存文件信息失败（{}）：{err}", path.display()))?;
        let result = if meta.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(err) = result {
            if err.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("清理缓存失败（{}）：{err}", path.display()));
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cache_stats(state: State<'_, AppState>) -> CacheStats {
    stats_for(&state.storage.cache_dir())
}

/// 清理缓存：`kind` 为 `audio` / `cover` / `all`（缺省 `all`），返回清理后的统计。
#[tauri::command]
pub fn cache_clear(state: State<'_, AppState>, kind: Option<String>) -> Result<CacheStats, String> {
    let cache_dir = state.storage.cache_dir();
    match kind.as_deref().unwrap_or("all") {
        "audio" => clear_dir(&cache_dir.join("audio"))?,
        "cover" => clear_dir(&cache_dir.join("cover"))?,
        "all" => {
            clear_dir(&cache_dir.join("audio"))?;
            clear_dir(&cache_dir.join("cover"))?;
        }
        other => return Err(format!("未知的缓存类型：{other}")),
    }
    Ok(stats_for(&cache_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_and_clear_cache_dirs() {
        let dir = std::env::temp_dir().join(format!(
            "netease-cache-cmd-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let audio = dir.join("audio");
        let cover = dir.join("cover");
        std::fs::create_dir_all(&audio).unwrap();
        std::fs::create_dir_all(&cover).unwrap();
        std::fs::write(audio.join("1_exhigh.mp3"), vec![1u8; 2048]).unwrap();
        std::fs::write(cover.join("1.jpg"), vec![2u8; 512]).unwrap();

        let stats = stats_for(&dir);
        assert_eq!(stats.audio_bytes, 2048);
        assert_eq!(stats.audio_files, 1);
        assert_eq!(stats.cover_bytes, 512);
        assert_eq!(stats.cover_files, 1);
        assert_eq!(stats.total_bytes, 2560);

        clear_dir(&audio).unwrap();
        let stats = stats_for(&dir);
        assert_eq!(stats.audio_files, 0);
        assert_eq!(stats.cover_files, 1);

        clear_dir(&cover).unwrap();
        clear_dir(&dir.join("missing")).unwrap();
        assert_eq!(stats_for(&dir).total_bytes, 0);

        std::fs::remove_dir_all(dir).unwrap();
    }
}
