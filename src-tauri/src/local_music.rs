//! 本地音乐扫描：递归扫描用户配置的音乐目录，使用 `lofty` 读取标签、时长与内嵌封面。
//!
//! - 支持格式：MP3 / FLAC / M4A / MP4 / OGG / WAV（与音频引擎解码能力一致）。
//! - 内嵌封面提取到 `<data>/local_covers/local_<id>.<ext>`，由前端经 asset 协议显示，
//!   不随缓存清理而删除。
//! - 本地曲目 `id` 取自文件绝对路径的稳定哈希（限制在 2^53 以内，安全传给前端 JS）。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use directories::UserDirs;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture};
use lofty::prelude::Accessor;
use lofty::probe::read_from_path;
use serde::{Deserialize, Serialize};

use crate::storage::Storage;

/// 设置项：用户配置的音乐扫描目录（JSON 字符串数组）。
pub const LOCAL_DIRS_SETTING_KEY: &str = "local_music_dirs";
pub const LOCAL_COVERS_DIR: &str = "local_covers";
pub const SUPPORTED_EXTENSIONS: [&str; 6] = ["mp3", "flac", "m4a", "mp4", "ogg", "wav"];
const MAX_ERRORS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalTrack {
    pub id: u64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub file_name: String,
    /// 提取出的内嵌封面文件路径（位于 `<data>/local_covers`），无封面为 None。
    pub cover_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalScanResult {
    pub dirs: Vec<String>,
    pub tracks: Vec<LocalTrack>,
    pub errors: Vec<String>,
}

/// 首次使用时建议的默认目录：XDG 音乐目录（存在时）。
pub fn default_dirs() -> Vec<String> {
    if let Some(dirs) = UserDirs::new() {
        if let Some(audio) = dirs.audio_dir() {
            if audio.is_dir() {
                return vec![audio.to_string_lossy().to_string()];
            }
        }
        let music = dirs.home_dir().join("Music");
        if music.is_dir() {
            return vec![music.to_string_lossy().to_string()];
        }
    }
    Vec::new()
}

/// 读取已保存的扫描目录；从未配置过时回退到默认目录。
pub fn load_dirs(storage: &Storage) -> Vec<String> {
    match storage.get_setting(LOCAL_DIRS_SETTING_KEY).ok().flatten() {
        Some(raw) => serde_json::from_str::<Vec<String>>(&raw)
            .map(|dirs| normalize_dirs(&dirs))
            .unwrap_or_default(),
        None => default_dirs(),
    }
}

/// 保存扫描目录（规范化后的 JSON 数组）。
pub fn save_dirs(storage: &Storage, dirs: &[String]) -> Result<Vec<String>, String> {
    let normalized = normalize_dirs(dirs);
    let json = serde_json::to_string(&normalized).map_err(|e| e.to_string())?;
    storage
        .set_setting(LOCAL_DIRS_SETTING_KEY, &json)
        .map_err(|e| e.to_string())?;
    Ok(normalized)
}

/// 去空白、展开 `~`、去重（保持顺序）。
pub fn normalize_dirs(dirs: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let home = UserDirs::new().map(|d| d.home_dir().to_path_buf());
    for raw in dirs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let expanded = if trimmed == "~" {
            home.as_ref().map(|h| h.to_string_lossy().to_string())
        } else if let Some(rest) = trimmed.strip_prefix("~/") {
            home.as_ref().map(|h| h.join(rest).to_string_lossy().to_string())
        } else {
            Some(trimmed.to_string())
        };
        if let Some(dir) = expanded {
            if seen.insert(dir.clone()) {
                out.push(dir);
            }
        }
    }
    out
}

pub fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// 稳定曲目 ID：FNV-1a 64 位哈希并截断到 2^53 以下，保证 JSON / JS number 精度无损。
pub fn track_id_for_path(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let id = hash & 0x001f_ffff_ffff_ffff;
    if id == 0 {
        1
    } else {
        id
    }
}

/// 递归扫描目录，返回曲目列表（按歌手、标题排序）与错误信息。
pub fn scan_dirs(dirs: &[String], covers_dir: &Path) -> LocalScanResult {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for raw in dirs {
        let dir = PathBuf::from(raw);
        if !dir.exists() {
            push_error(&mut errors, format!("目录不存在：{}", dir.display()));
            continue;
        }
        if !dir.is_dir() {
            push_error(&mut errors, format!("不是目录：{}", dir.display()));
            continue;
        }
        walk_dir(&dir, &mut files, &mut errors);
    }
    files.sort();

    let mut tracks = Vec::new();
    for file in files {
        let (track, warning) = read_track(&file, covers_dir);
        if let Some(message) = warning {
            push_error(&mut errors, message);
        }
        tracks.push(track);
    }
    tracks.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });

    LocalScanResult {
        dirs: dirs.to_vec(),
        tracks,
        errors,
    }
}

/// 读取指定音频文件（用于文件关联 / 协议唤起等场景）。
pub fn read_files(paths: &[String], covers_dir: &Path) -> Result<Vec<LocalTrack>, String> {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw.trim());
        if raw.trim().is_empty() {
            continue;
        }
        if !path.is_file() {
            skipped.push(format!("文件不存在：{}", path.display()));
            continue;
        }
        if !is_supported_audio(&path) {
            skipped.push(format!("不支持的音频格式：{}", path.display()));
            continue;
        }
        let (track, warning) = read_track(&path, covers_dir);
        if let Some(message) = warning {
            eprintln!("local music: {message}");
        }
        out.push(track);
    }
    if out.is_empty() {
        return Err(if skipped.is_empty() {
            "没有指定音频文件".into()
        } else {
            skipped.join("；")
        });
    }
    Ok(out)
}

fn push_error(errors: &mut Vec<String>, message: String) {
    if errors.len() < MAX_ERRORS {
        errors.push(message);
    }
}

fn walk_dir(dir: &Path, files: &mut Vec<PathBuf>, errors: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            push_error(errors, format!("无法读取目录 {}：{err}", dir.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        // 跳过隐藏文件/目录（.git、.thumbnails 等）
        if name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                push_error(errors, format!("无法读取 {}：{err}", path.display()));
                continue;
            }
        };
        if file_type.is_dir() {
            walk_dir(&path, files, errors);
        } else if file_type.is_file() && is_supported_audio(&path) {
            files.push(path);
        }
    }
}

/// 读取单个文件的标签；标签解析失败时仍产出一个以降级信息填充的曲目。
fn read_track(path: &Path, covers_dir: &Path) -> (LocalTrack, Option<String>) {
    let absolute = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let id = track_id_for_path(&absolute);
    let file_name = absolute
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = absolute
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| file_name.clone());

    let mut title = stem;
    let mut artist = "未知歌手".to_string();
    let mut album = String::new();
    let mut duration_ms = 0u64;
    let mut cover_path = None;
    let mut warning = None;

    match read_from_path(&absolute) {
        Ok(tagged) => {
            duration_ms = tagged.properties().duration().as_millis() as u64;
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(t) = tag.title().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                    title = t;
                }
                if let Some(a) = tag.artist().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                    artist = a;
                }
                if let Some(al) = tag.album().map(|s| s.trim().to_string()) {
                    album = al;
                }
                if let Some(picture) = tag.pictures().first() {
                    cover_path = save_cover(id, picture, covers_dir);
                }
            }
        }
        Err(err) => {
            warning = Some(format!("无法读取标签（{file_name}）：{err}"));
        }
    }

    (
        LocalTrack {
            id,
            path: absolute.to_string_lossy().to_string(),
            title,
            artist,
            album,
            duration_ms,
            file_name,
            cover_path,
        },
        warning,
    )
}

fn save_cover(id: u64, picture: &Picture, covers_dir: &Path) -> Option<String> {
    let data = picture.data();
    if data.is_empty() {
        return None;
    }
    if fs::create_dir_all(covers_dir).is_err() {
        return None;
    }
    let ext = cover_extension(picture.mime_type(), data);
    let file = covers_dir.join(format!("local_{id}.{ext}"));
    let unchanged = fs::metadata(&file)
        .map(|m| m.len() == data.len() as u64)
        .unwrap_or(false);
    if !unchanged {
        if let Err(err) = fs::write(&file, data) {
            eprintln!("failed to write local cover {}: {err}", file.display());
            return None;
        }
    }
    Some(file.to_string_lossy().to_string())
}

fn cover_extension(mime: Option<&MimeType>, data: &[u8]) -> &'static str {
    match mime.map(MimeType::as_str) {
        Some("image/png") => return "png",
        Some("image/jpeg") => return "jpg",
        Some("image/gif") => return "gif",
        Some("image/bmp") => return "bmp",
        Some("image/tiff") => return "tiff",
        Some(other) if other.eq_ignore_ascii_case("image/webp") => return "webp",
        _ => {}
    }
    // 按魔数嗅探常见图片格式
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if data.starts_with(b"GIF8") {
        "gif"
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "webp"
    } else {
        "img"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_dirs_trims_and_dedupes() {
        let dirs = normalize_dirs(&[
            "  /tmp/a ".into(),
            "".into(),
            "/tmp/a".into(),
            "/tmp/b".into(),
        ]);
        assert_eq!(dirs, vec!["/tmp/a".to_string(), "/tmp/b".to_string()]);
    }

    #[test]
    fn expands_tilde() {
        let home = UserDirs::new().expect("home").home_dir().to_path_buf();
        let dirs = normalize_dirs(&["~/Music".into()]);
        assert_eq!(dirs, vec![home.join("Music").to_string_lossy().to_string()]);
    }

    #[test]
    fn track_ids_are_stable_and_safe_for_js() {
        let a = track_id_for_path(Path::new("/music/a.mp3"));
        let b = track_id_for_path(Path::new("/music/a.mp3"));
        let c = track_id_for_path(Path::new("/music/b.mp3"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a > 0 && a <= 9_007_199_254_740_991);
    }

    #[test]
    fn recognizes_supported_extensions() {
        assert!(is_supported_audio(Path::new("/x/a.MP3")));
        assert!(is_supported_audio(Path::new("/x/a.flac")));
        assert!(!is_supported_audio(Path::new("/x/a.txt")));
        assert!(!is_supported_audio(Path::new("/x/a")));
    }

    #[test]
    fn detects_cover_extension() {
        assert_eq!(cover_extension(Some(&MimeType::Png), b""), "png");
        assert_eq!(cover_extension(None, &[0xFF, 0xD8, 0xFF, 0xE0]), "jpg");
        assert_eq!(cover_extension(None, b"\x89PNG\r\n\x1a\nrest"), "png");
        assert_eq!(cover_extension(None, b"unknown"), "img");
    }

    #[test]
    fn scans_missing_directory_with_error() {
        let dir = std::env::temp_dir().join(format!("netease_scan_missing_{}", std::process::id()));
        let covers = dir.join("covers");
        let result = scan_dirs(&[dir.to_string_lossy().to_string()], &covers);
        assert!(result.tracks.is_empty());
        assert_eq!(result.errors.len(), 1);
        assert!(result.errors[0].contains("目录不存在"));
    }
}
