//! 音频下载与本地缓存：`<cache>/audio/{track_id}_{level}.{ext}`。
//!
//! 播放前先查缓存；未命中则从网易云 CDN 播放地址流式下载到 `.part` 临时文件，
//! 校验通过后原子重命名为正式缓存文件。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::audio::PlaybackError;
use crate::ncm_api::{proxy, USER_AGENT};

/// 单曲缓存上限（无损 FLAC 通常 20–60MB，留足余量）。
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// 小于该大小的文件视为下载不完整/错误页面。
const MIN_BYTES: u64 = 1024;
const AUDIO_EXTS: [&str; 4] = ["mp3", "flac", "m4a", "wav"];

fn build_audio_client(proxy_url: Option<&str>) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180));
    let builder = proxy::apply_proxy(builder, proxy_url)?;
    builder
        .build()
        .map_err(|err| format!("创建音频下载客户端失败：{err}"))
}

#[derive(Clone)]
pub struct AudioCache {
    dir: PathBuf,
    http: Arc<RwLock<reqwest::Client>>,
    /// 按「曲目 + 音质」粒度的异步锁，避免预取与正式加载同时写同一个 `.part` 文件。
    ensure_locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

impl AudioCache {
    pub fn new(dir: PathBuf) -> Self {
        if let Err(err) = std::fs::create_dir_all(&dir) {
            eprintln!("failed to create audio cache dir {}: {err}", dir.display());
        }
        let http = build_audio_client(None).unwrap_or_else(|err| {
            eprintln!("{err}");
            reqwest::Client::new()
        });
        Self {
            dir,
            http: Arc::new(RwLock::new(http)),
            ensure_locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 设置代理地址（`None` 或空字符串表示直连），立即重建下载客户端。
    pub fn set_proxy(&self, proxy_url: Option<&str>) -> Result<(), String> {
        let client = build_audio_client(proxy_url)?;
        *self.http.write().unwrap_or_else(|e| e.into_inner()) = client;
        Ok(())
    }

    /// 当音频缓存总大小超过 `limit_bytes`（> 0）时，按最近修改时间从旧到新删除文件，
    /// 直到总大小回落到上限的 80% 以下；返回删除的文件数。跳过 `.part` 临时文件。
    pub fn enforce_limit(&self, limit_bytes: u64) -> usize {
        if limit_bytes == 0 {
            return 0;
        }
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return 0;
        };
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total = 0u64;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("part") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let size = meta.len();
            total = total.saturating_add(size);
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((path, size, modified));
        }
        if total <= limit_bytes {
            return 0;
        }
        files.sort_by_key(|(_, _, modified)| *modified);
        let target = limit_bytes / 5 * 4;
        let mut removed = 0usize;
        for (path, size, _) in files {
            if total <= target {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
                removed += 1;
            }
        }
        removed
    }

    /// 按曲目 id 与音质档位生成缓存路径（扩展名由服务端返回的格式决定）。
    pub fn cache_path(&self, track_id: u64, level: &str, kind: &str) -> PathBuf {
        self.dir
            .join(format!("{track_id}_{level}.{}", normalize_ext(kind)))
    }

    /// 查找已缓存的音频文件（尝试全部已知扩展名）。
    pub fn find_cached(&self, track_id: u64, level: &str) -> Option<PathBuf> {
        AUDIO_EXTS.iter().find_map(|ext| {
            let path = self
                .dir
                .join(format!("{track_id}_{level}.{ext}"));
            if valid_file(&path) {
                Some(path)
            } else {
                None
            }
        })
    }

    /// 确保音频已缓存：命中直接返回路径，否则从 `url` 流式下载。
    /// 同一曲目与音质的并发调用会串行化，后到者直接复用先完成的结果。
    pub async fn ensure(
        &self,
        url: &str,
        track_id: u64,
        level: &str,
        kind: &str,
    ) -> Result<PathBuf, PlaybackError> {
        self.ensure_cancellable(url, track_id, level, kind, || false)
            .await
    }

    /// 与 [`Self::ensure`] 相同，但下载过程中会周期检查 `should_cancel`，
    /// 返回 `true` 时中止下载并清理 `.part` 临时文件（用于取消过期的预加载）。
    pub async fn ensure_cancellable<F>(
        &self,
        url: &str,
        track_id: u64,
        level: &str,
        kind: &str,
        should_cancel: F,
    ) -> Result<PathBuf, PlaybackError>
    where
        F: Fn() -> bool + Send + Sync,
    {
        let key = format!("{track_id}_{level}");
        let lock = {
            let mut locks = self
                .ensure_locks
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            locks
                .entry(key)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone()
        };
        let _guard = lock.lock().await;
        if let Some(path) = self.find_cached(track_id, level) {
            return Ok(path);
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(PlaybackError::Message("播放地址格式无效".into()));
        }

        if should_cancel() {
            return Err(PlaybackError::Cancelled);
        }
        let ext = normalize_ext(kind);
        let path = self.dir.join(format!("{track_id}_{level}.{ext}"));
        let tmp = self.dir.join(format!("{track_id}_{level}.{ext}.part"));
        let _ = tokio::fs::remove_file(&tmp).await;

        match self.download(url, &tmp, &should_cancel).await {
            Ok(size) => {
                tokio::fs::rename(&tmp, &path).await?;
                eprintln!(
                    "audio cached: track={track_id} level={level} format={ext} size={size} -> {}",
                    path.display()
                );
                Ok(path)
            }
            Err(err) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                Err(err)
            }
        }
    }

    async fn download<F>(
        &self,
        url: &str,
        dest: &Path,
        should_cancel: &F,
    ) -> Result<u64, PlaybackError>
    where
        F: Fn() -> bool + Send + Sync,
    {
        if should_cancel() {
            return Err(PlaybackError::Cancelled);
        }
        let http = self
            .http
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let response = http
            .get(url)
            .header(reqwest::header::REFERER, "https://music.163.com/")
            .send()
            .await?;
        if should_cancel() {
            return Err(PlaybackError::Cancelled);
        }
        let status = response.status();
        if !status.is_success() {
            return Err(PlaybackError::Message(format!(
                "音频下载失败（HTTP {}）",
                status.as_u16()
            )));
        }
        if let Some(content_type) = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        {
            let ct = content_type.to_ascii_lowercase();
            if ct.starts_with("text/") || ct.contains("json") || ct.contains("html") {
                return Err(PlaybackError::Message(format!(
                    "音频下载失败：返回了非音频内容（{ct}）"
                )));
            }
        }

        let mut file = tokio::fs::File::create(dest).await?;
        let mut stream = response.bytes_stream();
        let mut total: u64 = 0;
        while let Some(chunk) = stream.next().await {
            if should_cancel() {
                return Err(PlaybackError::Cancelled);
            }
            let bytes = chunk?;
            total = total.saturating_add(bytes.len() as u64);
            if total > MAX_BYTES {
                return Err(PlaybackError::Message("音频文件过大，已取消下载".into()));
            }
            file.write_all(&bytes).await?;
        }
        file.flush().await?;
        drop(file);

        if total < MIN_BYTES {
            return Err(PlaybackError::Message("音频下载不完整（文件过小）".into()));
        }
        Ok(total)
    }
}

fn normalize_ext(kind: &str) -> &'static str {
    match kind.trim().to_ascii_lowercase().as_str() {
        "flac" => "flac",
        "m4a" | "mp4" | "aac" => "m4a",
        "wav" => "wav",
        _ => "mp3",
    }
}

fn valid_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() >= MIN_BYTES)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_audio_extensions() {
        assert_eq!(normalize_ext("flac"), "flac");
        assert_eq!(normalize_ext("MP3"), "mp3");
        assert_eq!(normalize_ext("m4a"), "m4a");
        assert_eq!(normalize_ext(""), "mp3");
        assert_eq!(normalize_ext("unknown"), "mp3");
    }

    #[test]
    fn enforce_limit_removes_oldest_files() {
        let dir = std::env::temp_dir().join(format!(
            "netease-cache-limit-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["1_exhigh.mp3", "2_exhigh.mp3", "3_exhigh.mp3"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, vec![0u8; 5000]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(i as u64 + 1))
                .unwrap();
        }
        // 临时文件不参与统计，也不会被删除
        std::fs::write(dir.join("4_exhigh.mp3.part"), vec![0u8; 5000]).unwrap();

        let cache = AudioCache::new(dir.clone());
        assert_eq!(cache.enforce_limit(0), 0);
        assert_eq!(cache.enforce_limit(20_000), 0);
        // 总量 15000 > 12000（目标 12000*0.8=9600）→ 删除最旧的两个文件
        assert_eq!(cache.enforce_limit(12_000), 2);
        assert!(!dir.join("1_exhigh.mp3").exists());
        assert!(!dir.join("2_exhigh.mp3").exists());
        assert!(dir.join("3_exhigh.mp3").exists());
        assert!(dir.join("4_exhigh.mp3.part").exists());
        assert_eq!(cache.set_proxy(Some("http://127.0.0.1:7890")), Ok(()));
        assert!(cache.set_proxy(Some("ftp://127.0.0.1:21")).is_err());
        assert_eq!(cache.set_proxy(None), Ok(()));

        std::fs::remove_dir_all(dir).unwrap();
    }
}
