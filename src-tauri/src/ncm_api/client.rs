//! 网易云音乐 HTTP 客户端：加解密请求、Cookie 会话、业务接口封装。

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rand::Rng;
use reqwest::header::{HeaderValue, CONTENT_TYPE, COOKIE, REFERER, USER_AGENT};
use serde_json::{json, Value};

use super::auth::{CredentialStore, StorageKind};
use super::cookie::{self, CookieMap};
use super::crypto;
use super::models::{
    Chart, LoginQr, Lyric, PlaylistDetail, PlaylistSummary, QrCheck, SearchResult, SessionInfo,
    Song, SongUrl, UserProfile,
};
use super::proxy;
use super::{CryptoType, NcmError};

const DOMAIN: &str = "https://music.163.com";
const API_DOMAIN: &str = "https://interface.music.163.com";

const UA_WEB: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36 Edg/124.0.0.0";
const UA_EAPI: &str = "NeteaseMusic 9.0.90/5038 (iPhone; iOS 16.2; zh_CN)";
#[allow(dead_code)]
const UA_LINUXAPI: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/60.0.3112.90 Safari/537.36";

// eapi 请求头中使用的桌面端环境信息（与 ncm-api-rs 保持一致）
const EAPI_OS: &str = "pc";
const EAPI_APPVER: &str = "3.1.17.204416";
const EAPI_OSVER: &str = "Microsoft-Windows-10-Professional-build-19045-64bit";
const EAPI_CHANNEL: &str = "netease";
const EAPI_VERSIONCODE: &str = "140";

/// 单次歌单详情最多返回的曲目数（防止超大歌单拖慢前端渲染）。
pub const DEFAULT_PLAYLIST_TRACK_LIMIT: usize = 500;

struct DeviceInfo {
    device_id: String,
    wnmcid: String,
    nuid: String,
}

impl DeviceInfo {
    fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let hex_chars = b"0123456789ABCDEF";
        let device_id: String = (0..52)
            .map(|_| hex_chars[rng.gen_range(0..hex_chars.len())] as char)
            .collect();
        let letters = b"abcdefghijklmnopqrstuvwxyz";
        let prefix: String = (0..6)
            .map(|_| letters[rng.gen_range(0..letters.len())] as char)
            .collect();
        let wnmcid = format!("{prefix}.{}.01.0", now_unix_millis());
        Self {
            device_id,
            wnmcid,
            nuid: random_hex(16),
        }
    }
}

struct SessionState {
    cookies: CookieMap,
    user: Option<UserProfile>,
    storage: Option<StorageKind>,
    /// 是否已经把 Cookie 写入 Keyring / 文件（用于登录态失效时清理）。
    persisted: bool,
}

pub struct NcmClient {
    http: RwLock<reqwest::Client>,
    session: RwLock<SessionState>,
    device: DeviceInfo,
    creds: CredentialStore,
    /// 可选：通过 `X-Real-IP` / `X-Forwarded-For` 声明的客户端 IP（默认关闭）。
    /// 部分网络环境（如海外 / 机房出口）请求播放地址会触发风控 `-460`，可按需设置。
    real_ip: Option<String>,
}

fn build_http_client(proxy: Option<&str>) -> Result<reqwest::Client, NcmError> {
    let builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20));
    let builder = proxy::apply_proxy(builder, proxy).map_err(NcmError::Config)?;
    Ok(builder.build()?)
}

impl NcmClient {
    pub fn new(config_dir: &Path) -> Result<Self, NcmError> {
        let http = build_http_client(None)?;
        let creds = CredentialStore::new(config_dir);
        let mut state = SessionState {
            cookies: CookieMap::new(),
            user: None,
            storage: None,
            persisted: false,
        };
        if let Some((saved, kind)) = creds.load() {
            let mut parsed = cookie::parse(&saved);
            if parsed.contains_key("MUSIC_U") {
                state.cookies.append(&mut parsed);
                state.storage = Some(kind);
                state.persisted = true;
            }
        }
        Ok(Self {
            http: RwLock::new(http),
            session: RwLock::new(state),
            device: DeviceInfo::generate(),
            creds,
            real_ip: None,
        })
    }

    /// 设置代理地址（`None` 或空字符串表示直连），立即重建 HTTP 客户端。
    pub fn set_proxy(&self, proxy: Option<&str>) -> Result<(), NcmError> {
        let client = build_http_client(proxy)?;
        *self.http.write().unwrap_or_else(|e| e.into_inner()) = client;
        Ok(())
    }

    /// 设置可选的客户端 IP 声明（用于规避特定网络环境下的风控 `-460`）。
    pub fn with_real_ip(mut self, ip: Option<String>) -> Self {
        self.real_ip = ip.filter(|s| !s.trim().is_empty());
        self
    }

    // ------------------------------------------------------------------
    // 请求核心
    // ------------------------------------------------------------------

    /// 发送原始请求并返回解析后的 JSON（供探针 / 调试使用）。
    pub async fn request_raw(
        &self,
        path: &str,
        data: Value,
        crypto_type: CryptoType,
    ) -> Result<Value, NcmError> {
        self.request(path, data, crypto_type).await
    }

    /// 发送一次加密请求并返回解析后的 JSON；Cookie 变更会自动合并并按需落盘。
    async fn request(
        &self,
        path: &str,
        data: Value,
        crypto_type: CryptoType,
    ) -> Result<Value, NcmError> {
        let (cookie_header, form, url, ua, referer) = self.build_request(path, data, crypto_type)?;

        let http = self
            .http
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut builder = http
            .post(&url)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(USER_AGENT, ua)
            .header(COOKIE, cookie_header)
            .body(form);
        if let Some(referer) = referer {
            builder = builder.header(REFERER, referer);
        }
        if let Some(ip) = &self.real_ip {
            if let (Ok(value), Ok(forwarded)) =
                (HeaderValue::from_str(ip), HeaderValue::from_str(ip))
            {
                builder = builder
                    .header("X-Real-IP", value)
                    .header("X-Forwarded-For", forwarded);
            }
        }

        let response = builder.send().await?;
        let status = response.status();
        let set_cookies: Vec<String> = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .map(str::to_string)
            .collect();
        let text = response.text().await?;

        self.apply_set_cookies(&set_cookies);

        if !status.is_success() {
            return Err(NcmError::Http(status.as_u16()));
        }

        let body: Value = serde_json::from_str(&text).map_err(|_| {
            let preview: String = text.chars().take(120).collect();
            NcmError::Parse(format!("非 JSON 响应：{preview}"))
        })?;

        if let Some(code) = body.get("code").and_then(value_as_i64) {
            let ok = code == 200 || (800..=803).contains(&code);
            if !ok {
                let message = body
                    .get("message")
                    .or_else(|| body.get("msg"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_string();
                return Err(NcmError::Api { code, message });
            }
        }
        Ok(body)
    }

    /// 根据加密方式构造 Cookie 头、表单、URL、UA 与 Referer。
    #[allow(clippy::type_complexity)]
    fn build_request(
        &self,
        path: &str,
        data: Value,
        crypto_type: CryptoType,
    ) -> Result<(HeaderValue, String, String, &'static str, Option<&'static str>), NcmError> {
        let session = self.session.read().unwrap_or_else(|e| e.into_inner());
        let mut cookies = session.cookies.clone();
        drop(session);

        let csrf = cookies.get("__csrf").cloned().unwrap_or_default();

        match crypto_type {
            CryptoType::Weapi => {
                self.inject_web_cookies(&mut cookies, path);
                let mut payload = data;
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("csrf_token".into(), Value::String(csrf));
                }
                let form = crypto::weapi(&payload)?;
                let body = serde_urlencoded::to_string(&form)
                    .map_err(|e| NcmError::Crypto(e.to_string()))?;
                let url = format!("{DOMAIN}/weapi/{}", strip_api_prefix(path));
                Ok((
                    header_value(&cookie::to_header(&cookies)),
                    body,
                    url,
                    UA_WEB,
                    Some(DOMAIN),
                ))
            }
            CryptoType::Eapi => {
                let now_ms = now_unix_millis();
                let request_id = format!("{now_ms}_{:04}", rand::thread_rng().gen_range(0..1000));
                let mut header: CookieMap = BTreeMap::new();
                header.insert("osver".into(), EAPI_OSVER.into());
                header.insert("deviceId".into(), self.device.device_id.clone());
                header.insert("os".into(), EAPI_OS.into());
                header.insert("appver".into(), EAPI_APPVER.into());
                header.insert("versioncode".into(), EAPI_VERSIONCODE.into());
                header.insert("mobilename".into(), String::new());
                header.insert("buildver".into(), now_unix_secs().to_string());
                header.insert("resolution".into(), "1920x1080".into());
                header.insert("__csrf".into(), csrf);
                header.insert("channel".into(), EAPI_CHANNEL.into());
                header.insert("requestId".into(), request_id);
                if let Some(music_u) = cookies.get("MUSIC_U") {
                    header.insert("MUSIC_U".into(), music_u.clone());
                }
                if let Some(music_a) = cookies.get("MUSIC_A") {
                    header.insert("MUSIC_A".into(), music_a.clone());
                }

                let mut payload = data;
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert(
                        "header".into(),
                        serde_json::to_value(&header).map_err(|e| NcmError::Crypto(e.to_string()))?,
                    );
                    obj.insert("e_r".into(), Value::Bool(false));
                }
                let form = crypto::eapi(path, &payload)?;
                let body = serde_urlencoded::to_string(&form)
                    .map_err(|e| NcmError::Crypto(e.to_string()))?;
                let url = format!("{API_DOMAIN}/eapi/{}", strip_api_prefix(path));
                Ok((header_value(&cookie::encode_header(&header)), body, url, UA_EAPI, None))
            }
            CryptoType::LinuxApi => {
                let linux_payload = json!({
                    "method": "POST",
                    "url": format!("{DOMAIN}{path}"),
                    "params": data,
                });
                let form = crypto::linuxapi(&linux_payload)?;
                let body = serde_urlencoded::to_string(&form)
                    .map_err(|e| NcmError::Crypto(e.to_string()))?;
                Ok((
                    header_value(&cookie::to_header(&cookies)),
                    body,
                    format!("{DOMAIN}/api/linux/forward"),
                    UA_LINUXAPI,
                    None,
                ))
            }
        }
    }

    /// 为 weapi 请求补充必要的设备 / 环境 Cookie（与 ncm-api-rs 对齐）。
    fn inject_web_cookies(&self, cookies: &mut CookieMap, path: &str) {
        let now_ms = now_unix_millis().to_string();
        cookies
            .entry("__remember_me".into())
            .or_insert_with(|| "true".into());
        cookies
            .entry("ntes_kaola_ad".into())
            .or_insert_with(|| "1".into());
        cookies.entry("_ntes_nnid".into()).or_insert_with(|| {
            format!("{},{}", self.device.nuid, now_ms)
        });
        cookies
            .entry("_ntes_nuid".into())
            .or_insert_with(|| self.device.nuid.clone());
        cookies
            .entry("WNMCID".into())
            .or_insert_with(|| self.device.wnmcid.clone());
        cookies
            .entry("WEVNSM".into())
            .or_insert_with(|| "1.0.0".into());
        cookies
            .entry("osver".into())
            .or_insert_with(|| EAPI_OSVER.into());
        cookies
            .entry("deviceId".into())
            .or_insert_with(|| self.device.device_id.clone());
        cookies
            .entry("os".into())
            .or_insert_with(|| EAPI_OS.into());
        cookies
            .entry("channel".into())
            .or_insert_with(|| EAPI_CHANNEL.into());
        cookies
            .entry("appver".into())
            .or_insert_with(|| EAPI_APPVER.into());
        if !path.contains("login") {
            cookies
                .entry("NMTID".into())
                .or_insert_with(|| random_hex(8));
        }
    }

    /// 合并响应 Cookie；仅在登录态（MUSIC_U）发生新增/变更时写入凭据存储。
    fn apply_set_cookies(&self, set_cookies: &[String]) {
        if set_cookies.is_empty() {
            return;
        }
        let mut session = self.session.write().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for raw in set_cookies {
            if cookie::merge_set_cookie(&mut session.cookies, raw) {
                changed = true;
            }
        }
        if !changed {
            return;
        }
        if session.cookies.contains_key("MUSIC_U") {
            let cookie_str = cookie::to_header(&session.cookies);
            let kind = self.creds.save(&cookie_str);
            session.storage = Some(kind);
            session.persisted = true;
        } else if session.persisted {
            self.creds.clear();
            session.storage = None;
            session.persisted = false;
        }
    }

    fn has_music_u(&self) -> bool {
        self.session
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .cookies
            .contains_key("MUSIC_U")
    }

    fn cached_user(&self) -> Option<UserProfile> {
        self.session
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .user
            .clone()
    }

    fn set_user(&self, user: Option<UserProfile>) {
        self.session
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .user = user;
    }

    fn clear_session(&self) {
        {
            let mut session = self.session.write().unwrap_or_else(|e| e.into_inner());
            session.cookies.clear();
            session.user = None;
            session.storage = None;
            session.persisted = false;
        }
        self.creds.clear();
    }

    // ------------------------------------------------------------------
    // 登录与会话
    // ------------------------------------------------------------------

    /// 生成登录二维码（key + 扫码 URL，二维码图片由前端渲染）。
    pub async fn login_qr_start(&self) -> Result<LoginQr, NcmError> {
        let body = self
            .request("/api/login/qrcode/unikey", json!({ "type": 3 }), CryptoType::Eapi)
            .await?;
        let key = body
            .get("unikey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| NcmError::Parse("二维码响应缺少 unikey".into()))?
            .to_string();
        let url = format!("https://music.163.com/login?codekey={key}");
        Ok(LoginQr { key, url })
    }

    /// 轮询二维码状态：800 过期 / 801 等待扫码 / 802 已扫码待确认 / 803 登录成功。
    pub async fn login_qr_check(&self, key: &str) -> Result<QrCheck, NcmError> {
        let body = self
            .request(
                "/api/login/qrcode/client/login",
                json!({ "key": key, "type": 3 }),
                CryptoType::Eapi,
            )
            .await?;
        let code = body.get("code").and_then(value_as_i64).unwrap_or(0);
        let message = body
            .get("message")
            .or_else(|| body.get("msg"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut nickname = body
            .get("nickname")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut avatar_url = body
            .get("avatarUrl")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut user = None;

        if code == 803 {
            user = self.account().await.ok().flatten();
            if nickname.is_none() {
                nickname = user.as_ref().map(|u| u.nickname.clone());
            }
            if avatar_url.is_none() {
                avatar_url = user.as_ref().map(|u| u.avatar_url.clone());
            }
        }

        Ok(QrCheck {
            code,
            message,
            nickname,
            avatar_url,
            user,
        })
    }

    /// 拉取当前登录账号信息；未登录或 Cookie 失效时返回 `Ok(None)`。
    pub async fn account(&self) -> Result<Option<UserProfile>, NcmError> {
        if !self.has_music_u() {
            return Ok(None);
        }
        match self
            .request("/api/nuser/account/get", json!({}), CryptoType::Weapi)
            .await
        {
            Ok(body) => {
                let profile = body.get("profile").and_then(profile_from_json);
                self.set_user(profile.clone());
                Ok(profile)
            }
            Err(NcmError::Api { code, .. }) if code == 301 || code == 400 => {
                self.clear_session();
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    /// 当前会话信息（必要时会向服务端校验一次 Cookie）。
    pub async fn session_info(&self) -> SessionInfo {
        if !self.has_music_u() {
            return SessionInfo {
                logged_in: false,
                user: None,
                storage: None,
            };
        }
        let user = match self.cached_user() {
            Some(user) => Some(user),
            None => self.account().await.unwrap_or(None),
        };
        let storage = {
            let session = self.session.read().unwrap_or_else(|e| e.into_inner());
            if session.cookies.contains_key("MUSIC_U") {
                session.storage
            } else {
                None
            }
        };
        SessionInfo {
            logged_in: storage.is_some(),
            user,
            storage,
        }
    }

    /// 退出登录：通知服务端（失败忽略）并清除本地 Cookie 与凭据。
    pub async fn logout(&self) -> Result<(), NcmError> {
        if self.has_music_u() {
            let _ = self
                .request("/api/logout", json!({}), CryptoType::Weapi)
                .await;
        }
        self.clear_session();
        Ok(())
    }

    async fn require_uid(&self, uid: Option<u64>) -> Result<u64, NcmError> {
        if let Some(uid) = uid {
            return Ok(uid);
        }
        if let Some(user) = self.cached_user() {
            return Ok(user.user_id);
        }
        match self.account().await? {
            Some(user) => Ok(user.user_id),
            None => Err(NcmError::NotLoggedIn),
        }
    }

    // ------------------------------------------------------------------
    // 歌单 / 推荐 / 榜单 / 搜索
    // ------------------------------------------------------------------

    /// 用户歌单（含「我喜欢的音乐」specialType = 5）。
    pub async fn user_playlists(&self, uid: Option<u64>) -> Result<Vec<PlaylistSummary>, NcmError> {
        let uid = self.require_uid(uid).await?;
        let body = self
            .request(
                "/api/user/playlist",
                json!({ "uid": uid, "limit": 1000, "offset": 0, "includeVideo": true }),
                CryptoType::Weapi,
            )
            .await?;
        Ok(body
            .get("playlist")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(playlist_from_json).collect())
            .unwrap_or_default())
    }

    /// 歌单详情 + 曲目列表；`limit` 为最多返回的曲目数（默认 500，最多 1000）。
    pub async fn playlist_detail(
        &self,
        id: u64,
        limit: Option<usize>,
    ) -> Result<PlaylistDetail, NcmError> {
        let body = self
            .request(
                "/api/v6/playlist/detail",
                json!({ "id": id, "n": 100000, "s": 8 }),
                CryptoType::Eapi,
            )
            .await?;
        let playlist_json = body
            .get("playlist")
            .ok_or_else(|| NcmError::Parse("歌单响应缺少 playlist".into()))?;
        let summary = playlist_from_json(playlist_json)
            .ok_or_else(|| NcmError::Parse("歌单数据格式异常".into()))?;

        let track_ids: Vec<u64> = playlist_json
            .get("trackIds")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("id").and_then(Value::as_u64))
                    .collect()
            })
            .unwrap_or_default();
        let total = track_ids.len();
        let capped: Vec<u64> = track_ids
            .into_iter()
            .take(limit.unwrap_or(DEFAULT_PLAYLIST_TRACK_LIMIT).min(1000))
            .collect();
        let tracks = self.songs_by_ids(&capped).await?;

        Ok(PlaylistDetail {
            playlist: summary,
            tracks,
            total,
        })
    }

    /// 每日推荐歌曲（需要登录）。
    pub async fn recommend_songs(&self) -> Result<Vec<Song>, NcmError> {
        let body = self
            .request(
                "/api/v3/discovery/recommend/songs",
                json!({}),
                CryptoType::Weapi,
            )
            .await?;
        Ok(body
            .get("data")
            .and_then(|d| d.get("dailySongs"))
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(song_from_json).collect())
            .unwrap_or_default())
    }

    /// 排行榜列表（飙升榜、热歌榜、新歌榜等；榜单详情复用 `playlist_detail`）。
    pub async fn toplist(&self) -> Result<Vec<Chart>, NcmError> {
        let body = self.request("/api/toplist", json!({}), CryptoType::Weapi).await?;
        Ok(body
            .get("list")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(chart_from_json).collect())
            .unwrap_or_default())
    }

    /// 综合搜索（云搜索，type = 1 歌曲）。
    pub async fn search(
        &self,
        keywords: &str,
        limit: Option<u32>,
        offset: Option<u32>,
    ) -> Result<SearchResult, NcmError> {
        let limit = limit.unwrap_or(30).clamp(1, 100);
        let offset = offset.unwrap_or(0);
        let body = self
            .request(
                "/api/cloudsearch/pc",
                json!({
                    "s": keywords,
                    "type": 1,
                    "limit": limit,
                    "offset": offset,
                    "total": true
                }),
                CryptoType::Eapi,
            )
            .await?;
        let result = body.get("result").cloned().unwrap_or(Value::Null);
        let songs: Vec<Song> = result
            .get("songs")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(song_from_json).collect())
            .unwrap_or_default();
        let song_count = result
            .get("songCount")
            .and_then(value_as_u64)
            .unwrap_or(songs.len() as u64);
        let has_more = result
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or((offset as u64) + (limit as u64) < song_count);
        Ok(SearchResult {
            songs,
            song_count,
            has_more,
        })
    }

    /// 批量获取歌曲详情（保持传入顺序）。
    pub async fn song_detail(&self, ids: &[u64]) -> Result<Vec<Song>, NcmError> {
        self.songs_by_ids(ids).await
    }

    async fn songs_by_ids(&self, ids: &[u64]) -> Result<Vec<Song>, NcmError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut found: HashMap<u64, Song> = HashMap::new();
        for chunk in ids.chunks(300) {
            let c: Vec<String> = chunk.iter().map(|id| format!("{{\"id\":{id}}}")).collect();
            let body = self
                .request(
                    "/api/v3/song/detail",
                    json!({ "c": format!("[{}]", c.join(",")) }),
                    CryptoType::Weapi,
                )
                .await?;
            if let Some(arr) = body.get("songs").and_then(Value::as_array) {
                for item in arr {
                    if let Some(song) = song_from_json(item) {
                        found.insert(song.id, song);
                    }
                }
            }
        }
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    }

    // ------------------------------------------------------------------
    // 私人 FM / 红心 / 歌单管理
    // ------------------------------------------------------------------

    /// 私人 FM：返回一批推荐曲目（需登录）。
    pub async fn personal_fm(&self) -> Result<Vec<Song>, NcmError> {
        let body = self
            .request("/api/v1/radio/get", json!({}), CryptoType::Weapi)
            .await?;
        Ok(body
            .get("data")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(song_from_json).collect())
            .unwrap_or_default())
    }

    /// 私人 FM「不感兴趣」：将曲目从 FM 推荐中移除。
    pub async fn fm_trash(&self, song_id: u64) -> Result<(), NcmError> {
        self.request(
            "/api/radio/trash/add",
            json!({ "songId": song_id, "alg": "RT", "time": 25 }),
            CryptoType::Weapi,
        )
        .await?;
        Ok(())
    }

    /// 当前用户红心（喜欢）的歌曲 ID 列表。
    pub async fn liked_ids(&self, uid: Option<u64>) -> Result<Vec<u64>, NcmError> {
        let uid = self.require_uid(uid).await?;
        let body = self
            .request("/api/song/like/get", json!({ "uid": uid }), CryptoType::Weapi)
            .await?;
        Ok(body
            .get("ids")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(value_as_u64).collect())
            .unwrap_or_default())
    }

    /// 红心 / 取消红心。
    pub async fn like_song(&self, track_id: u64, like: bool) -> Result<(), NcmError> {
        self.require_uid(None).await?;
        self.request(
            "/api/song/like",
            json!({ "alg": "itc", "trackId": track_id, "like": like, "time": 25 }),
            CryptoType::Weapi,
        )
        .await?;
        Ok(())
    }

    /// 创建歌单（`privacy`: 0 公开 / 10 私密）。
    pub async fn create_playlist(
        &self,
        name: &str,
        privacy: Option<u32>,
    ) -> Result<PlaylistSummary, NcmError> {
        let name = validate_playlist_name(name)?;
        let body = self
            .request(
                "/api/playlist/create",
                json!({
                    "name": name,
                    "privacy": privacy.unwrap_or(0).to_string(),
                    "type": "NORMAL",
                }),
                CryptoType::Weapi,
            )
            .await?;
        if let Some(mut playlist) = body.get("playlist").and_then(playlist_from_json) {
            // 创建接口返回的 playlist 可能缺少 creator.userId，用当前登录用户补齐
            if playlist.creator_id == 0 {
                if let Some(user) = self.cached_user() {
                    playlist.creator_id = user.user_id;
                    if playlist.creator_nickname.is_empty() {
                        playlist.creator_nickname = user.nickname;
                    }
                }
            }
            return Ok(playlist);
        }
        let id = body
            .get("id")
            .and_then(value_as_u64)
            .ok_or_else(|| NcmError::Parse("创建歌单响应缺少 id".into()))?;
        Ok(PlaylistSummary {
            id,
            name,
            cover_url: String::new(),
            track_count: 0,
            play_count: 0,
            creator_nickname: String::new(),
            creator_id: self.cached_user().map(|u| u.user_id).unwrap_or(0),
            description: String::new(),
            special_type: 0,
        })
    }

    /// 编辑歌单名称 / 简介（仅更新传入的字段）。
    pub async fn update_playlist(
        &self,
        id: u64,
        name: Option<&str>,
        desc: Option<&str>,
    ) -> Result<(), NcmError> {
        if let Some(name) = name {
            let name = validate_playlist_name(name)?;
            self.request(
                "/api/playlist/update/name",
                json!({ "id": id, "name": name }),
                CryptoType::Weapi,
            )
            .await?;
        }
        if let Some(desc) = desc {
            self.request(
                "/api/playlist/desc/update",
                json!({ "id": id, "desc": desc }),
                CryptoType::Weapi,
            )
            .await?;
        }
        Ok(())
    }

    /// 删除歌单。
    pub async fn delete_playlist(&self, id: u64) -> Result<(), NcmError> {
        self.require_uid(None).await?;
        self.request(
            "/api/playlist/remove",
            json!({ "ids": format!("[{id}]") }),
            CryptoType::Weapi,
        )
        .await?;
        Ok(())
    }

    /// 向歌单添加歌曲。
    pub async fn playlist_add_tracks(
        &self,
        playlist_id: u64,
        track_ids: &[u64],
    ) -> Result<(), NcmError> {
        self.manipulate_playlist_tracks("add", playlist_id, track_ids)
            .await
    }

    /// 从歌单移除歌曲。
    pub async fn playlist_remove_tracks(
        &self,
        playlist_id: u64,
        track_ids: &[u64],
    ) -> Result<(), NcmError> {
        self.manipulate_playlist_tracks("del", playlist_id, track_ids)
            .await
    }

    async fn manipulate_playlist_tracks(
        &self,
        op: &str,
        playlist_id: u64,
        track_ids: &[u64],
    ) -> Result<(), NcmError> {
        if track_ids.is_empty() {
            return Ok(());
        }
        self.require_uid(None).await?;
        let ids: Vec<String> = track_ids.iter().map(u64::to_string).collect();
        let track_ids_json = |list: Vec<String>| {
            serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
        };
        let mut current = ids.clone();
        loop {
            let data = json!({
                "op": op,
                "pid": playlist_id,
                "trackIds": track_ids_json(current.clone()),
                "imme": "true",
            });
            match self
                .request("/api/playlist/manipulate/tracks", data, CryptoType::Weapi)
                .await
            {
                Ok(_) => return Ok(()),
                // 部分场景接口返回 512，按参考实现将曲目列表翻倍重试一次
                Err(NcmError::Api { code: 512, .. }) if current.len() <= track_ids.len() => {
                    current.extend(current.clone());
                }
                Err(err) => return Err(err),
            }
        }
    }

    // ------------------------------------------------------------------
    // 歌词与播放地址
    // ------------------------------------------------------------------

    /// 获取歌词：标准 LRC、翻译与逐字 yrc。
    ///
    /// 实测说明：经典接口 `/api/song/lyric`（weapi）稳定返回完整标准 LRC；
    /// 新版 `/api/song/lyric/v1`（eapi）的 `lrc.lyric` 改为逐行 JSON 格式且部分歌曲
    /// 仅含制作信息，但它是 `yrc`（逐字歌词）的唯一来源。因此两者结合：
    /// LRC / 翻译优先取经典接口，缺失时回退到经 [`normalize_lyric`] 转换的新版内容。
    pub async fn lyric(&self, id: u64) -> Result<Lyric, NcmError> {
        let legacy = self
            .request(
                "/api/song/lyric",
                json!({ "id": id, "lv": -1, "kv": -1, "tv": -1 }),
                CryptoType::Weapi,
            )
            .await?;
        let modern = self
            .request(
                "/api/song/lyric/v1",
                json!({
                    "id": id,
                    "cp": false,
                    "tv": 0,
                    "lv": 0,
                    "rv": 0,
                    "kv": 0,
                    "yv": 0,
                    "ytv": 0,
                    "yrv": 0
                }),
                CryptoType::Eapi,
            )
            .await
            .ok();

        let classic_lrc = nested_str(&legacy, "lrc", "lyric");
        let modern_lrc = modern
            .as_ref()
            .map(|b| nested_str(b, "lrc", "lyric"))
            .unwrap_or_default();
        let lrc = if classic_lrc.trim().is_empty() {
            normalize_lyric(&modern_lrc)
        } else {
            classic_lrc
        };

        let mut tlyric = nested_str(&legacy, "tlyric", "lyric");
        if tlyric.trim().is_empty() {
            if let Some(body) = &modern {
                tlyric = normalize_lyric(&nested_str(body, "tlyric", "lyric"));
            }
        }

        let yrc = modern
            .as_ref()
            .map(|b| nested_str(b, "yrc", "lyric"))
            .unwrap_or_default();

        Ok(Lyric { lrc, tlyric, yrc })
    }

    /// 获取歌曲播放地址（音质：standard / higher / exhigh / lossless / sky）。
    ///
    /// 优先走 eapi；若触发风控 `-460` 则回退到 weapi 重试。注意：当前网易云
    /// 对未登录会话通常返回空 URL，实际播放需要已登录且歌曲有播放版权。
    pub async fn song_url(&self, id: u64, level: &str) -> Result<SongUrl, NcmError> {
        let mut data = json!({
            "ids": format!("[{id}]"),
            "level": level,
            "encodeType": "flac"
        });
        if level == "sky" {
            data["immerseType"] = json!("c51");
        }
        let body = match self
            .request(
                "/api/song/enhance/player/url/v1",
                data.clone(),
                CryptoType::Eapi,
            )
            .await
        {
            Ok(body) => body,
            Err(NcmError::Api { code: -460, .. }) => {
                self.request(
                    "/api/song/enhance/player/url/v1",
                    data,
                    CryptoType::Weapi,
                )
                .await?
            }
            Err(err) => return Err(err),
        };
        let first = body
            .get("data")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .cloned()
            .unwrap_or(Value::Null);
        let url = first
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if url.is_none() {
            let code = first.get("code").and_then(value_as_i64).unwrap_or(0);
            let raw_message = str_field(&first, "message");
            let message = if !raw_message.is_empty() {
                raw_message
            } else {
                match code {
                    404 => "暂无播放权限（可能需要 VIP 或已下架）".to_string(),
                    -110 => "该歌曲暂无版权".to_string(),
                    _ => "无法获取播放地址（可能需要登录或暂无版权）".to_string(),
                }
            };
            return Err(NcmError::Api {
                code: if code == 0 { -1 } else { code },
                message,
            });
        }
        Ok(SongUrl {
            url,
            level: str_field(&first, "level"),
            br: u64_field(&first, "br"),
            size: u64_field(&first, "size"),
            kind: str_field(&first, "type"),
            message: str_field(&first, "message"),
        })
    }
}

// ----------------------------------------------------------------------
// 工具函数与 JSON 映射
// ----------------------------------------------------------------------

fn strip_api_prefix(path: &str) -> &str {
    path.strip_prefix("/api/").unwrap_or(path)
}

fn header_value(s: &str) -> HeaderValue {
    HeaderValue::from_str(s).unwrap_or_else(|_| {
        let safe: String = s
            .chars()
            .filter(|c| c.is_ascii() && !c.is_ascii_control())
            .collect();
        HeaderValue::from_str(&safe).unwrap_or_else(|_| HeaderValue::from_static(""))
    })
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

const PLAYLIST_NAME_MAX_CHARS: usize = 40;

fn validate_playlist_name(name: &str) -> Result<String, NcmError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(NcmError::Config("歌单名称不能为空".into()));
    }
    if trimmed.chars().count() > PLAYLIST_NAME_MAX_CHARS {
        return Err(NcmError::Config(format!(
            "歌单名称不能超过 {PLAYLIST_NAME_MAX_CHARS} 个字符"
        )));
    }
    Ok(trimmed.to_string())
}

fn value_as_i64(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn value_as_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn u64_field(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(value_as_u64).unwrap_or(0)
}

fn nested_str(body: &Value, section: &str, key: &str) -> String {
    body.get(section)
        .and_then(|s| s.get(key))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// 把新版逐行 JSON 歌词（`{"t":毫秒,"c":[{"tx":"文本"},…]}`）转换为标准 LRC 文本；
/// 已经是标准 LRC 或无法解析的内容原样返回。
fn normalize_lyric(raw: &str) -> String {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with('{') {
        return raw.to_string();
    }
    let mut out = String::new();
    let mut converted = 0usize;
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(t) = value.get("t").and_then(Value::as_i64) else {
            continue;
        };
        let text: String = value
            .get("c")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("tx").and_then(Value::as_str))
                    .collect::<String>()
            })
            .unwrap_or_default();
        let t = t.max(0);
        let minutes = t / 60_000;
        let seconds = (t % 60_000) / 1000;
        let centis = (t % 1000) / 10;
        out.push_str(&format!("[{minutes:02}:{seconds:02}.{centis:02}]{text}\n"));
        converted += 1;
    }
    if converted > 0 {
        out
    } else {
        raw.to_string()
    }
}

/// 规范化网易云图片地址并追加尺寸参数（不覆盖已有的 query）。
///
/// 接口返回的封面 / 头像常见为 `http://p*.music.126.net/...`，在 Tauri 打包后的
/// CSP（`img-src ... https:`）与 WebView 中会被拦截；CDN 支持 HTTPS，这里统一升级为
/// `https://`，同时兼容协议相对地址 `//...`。
fn cover_url(url: &str, size: u32) -> String {
    let url = url.trim();
    if url.is_empty() {
        return String::new();
    }
    let url = if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        url.to_string()
    };
    if url.contains('?') {
        url
    } else {
        format!("{url}?param={size}y{size}")
    }
}

fn profile_from_json(v: &Value) -> Option<UserProfile> {
    let user_id = v.get("userId").and_then(value_as_u64)?;
    Some(UserProfile {
        user_id,
        nickname: str_field(v, "nickname"),
        avatar_url: cover_url(&str_field(v, "avatarUrl"), 120),
        vip_type: u64_field(v, "vipType") as u32,
    })
}

fn playlist_from_json(v: &Value) -> Option<PlaylistSummary> {
    let id = v.get("id").and_then(value_as_u64)?;
    Some(PlaylistSummary {
        id,
        name: str_field(v, "name"),
        cover_url: cover_url(&str_field(v, "coverImgUrl"), 400),
        track_count: u64_field(v, "trackCount") as u32,
        play_count: u64_field(v, "playCount"),
        creator_nickname: v
            .get("creator")
            .map(|c| str_field(c, "nickname"))
            .unwrap_or_default(),
        creator_id: v
            .get("creator")
            .map(|c| u64_field(c, "userId"))
            .unwrap_or(0),
        description: str_field(v, "description"),
        special_type: u64_field(v, "specialType") as u32,
    })
}

fn chart_from_json(v: &Value) -> Option<Chart> {
    let id = v.get("id").and_then(value_as_u64)?;
    Some(Chart {
        id,
        name: str_field(v, "name"),
        cover_url: cover_url(&str_field(v, "coverImgUrl"), 400),
        update_frequency: str_field(v, "updateFrequency"),
        description: str_field(v, "description"),
        track_count: u64_field(v, "trackCount") as u32,
        play_count: u64_field(v, "playCount"),
    })
}

fn song_from_json(v: &Value) -> Option<Song> {
    let id = v.get("id").and_then(value_as_u64)?;
    // 新格式使用 `ar`/`al`/`dt`，私人 FM 等旧接口返回 `artists`/`album`/`duration`。
    let artists = v
        .get("ar")
        .or_else(|| v.get("artists"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "未知歌手".into());
    let album_json = v.get("al").or_else(|| v.get("album")).filter(|a| a.is_object());
    let alias = v
        .get("alia")
        .or_else(|| v.get("alias"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let cover = album_json
        .map(|al| {
            let pic = str_field(al, "picUrl");
            if pic.is_empty() {
                str_field(al, "blurPicUrl")
            } else {
                pic
            }
        })
        .unwrap_or_default();
    Some(Song {
        id,
        name: str_field(v, "name"),
        artists,
        album: album_json.map(|al| str_field(al, "name")).unwrap_or_default(),
        album_id: album_json.map(|al| u64_field(al, "id")).unwrap_or(0),
        cover_url: cover_url(&cover, 300),
        duration_ms: v
            .get("dt")
            .or_else(|| v.get("duration"))
            .and_then(value_as_u64)
            .unwrap_or(0),
        fee: u64_field(v, "fee") as u32,
        alias,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_song_json() {
        let song = song_from_json(&json!({
            "id": 186016,
            "name": "晴天",
            "ar": [{"id": 6452, "name": "周杰伦"}],
            "al": {"id": 18905, "name": "叶惠美", "picUrl": "https://p1.music.126.net/abc.jpg"},
            "dt": 269000,
            "fee": 1,
            "alia": ["Sunny"]
        }))
        .unwrap();
        assert_eq!(song.id, 186016);
        assert_eq!(song.artists, "周杰伦");
        assert_eq!(song.album, "叶惠美");
        assert_eq!(song.cover_url, "https://p1.music.126.net/abc.jpg?param=300y300");
        assert_eq!(song.duration_ms, 269_000);
        assert_eq!(song.fee, 1);
        assert_eq!(song.alias, "Sunny");
    }

    #[test]
    fn normalizes_new_format_lyric() {
        let raw = "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"周杰伦\"}]}\n\
                   {\"t\":61950,\"c\":[{\"tx\":\"故事的小黄花\",\"li\":\"http://x\"}]}\n";
        assert_eq!(
            normalize_lyric(raw),
            "[00:00.00]作词: 周杰伦\n[01:01.95]故事的小黄花\n"
        );
        // 标准 LRC 原样返回
        let classic = "[00:00.000] 作词 : 周杰伦\n";
        assert_eq!(normalize_lyric(classic), classic);
    }

    #[test]
    fn maps_playlist_json() {
        let p = playlist_from_json(&json!({
            "id": 3778678,
            "name": "热歌榜",
            "coverImgUrl": "https://p2.music.126.net/cover.jpg?param=140y140",
            "trackCount": 200,
            "playCount": 123456,
            "specialType": 10,
            "creator": {"nickname": "云音乐官方"}
        }))
        .unwrap();
        assert_eq!(p.name, "热歌榜");
        // 已有 query 时不再追加 param
        assert_eq!(p.cover_url, "https://p2.music.126.net/cover.jpg?param=140y140");
        assert_eq!(p.creator_nickname, "云音乐官方");
        assert_eq!(p.creator_id, 0);
    }

    #[test]
    fn maps_playlist_creator_id() {
        let p = playlist_from_json(&json!({
            "id": 1,
            "name": "我的歌单",
            "creator": {"nickname": "我", "userId": 69741940}
        }))
        .unwrap();
        assert_eq!(p.creator_id, 69741940);
    }

    #[test]
    fn maps_legacy_fm_song_json() {
        let song = song_from_json(&json!({
            "id": 1382778878,
            "name": "Cornelia Street",
            "artists": [{"name": "Taylor Swift"}],
            "album": {
                "id": 80752440,
                "name": "Lover",
                "picUrl": "http://p3.music.126.net/cover.jpg",
                "blurPicUrl": "http://p4.music.126.net/cover.jpg"
            },
            "duration": 287266,
            "fee": 1,
            "alias": []
        }))
        .unwrap();
        assert_eq!(song.id, 1382778878);
        assert_eq!(song.artists, "Taylor Swift");
        assert_eq!(song.album, "Lover");
        assert_eq!(song.album_id, 80752440);
        assert_eq!(song.cover_url, "https://p3.music.126.net/cover.jpg?param=300y300");
        assert_eq!(song.duration_ms, 287_266);
        assert_eq!(song.fee, 1);
    }

    #[test]
    fn upgrades_cover_urls_to_https() {
        assert_eq!(
            cover_url("http://p4.music.126.net/a.jpg", 64),
            "https://p4.music.126.net/a.jpg?param=64y64"
        );
        assert_eq!(
            cover_url("http://p4.music.126.net/a.jpg?param=100y100", 64),
            "https://p4.music.126.net/a.jpg?param=100y100"
        );
        assert_eq!(cover_url("//p1.music.126.net/b.jpg", 300), "https://p1.music.126.net/b.jpg?param=300y300");
        assert_eq!(cover_url("https://p2.music.126.net/c.jpg", 300), "https://p2.music.126.net/c.jpg?param=300y300");
        assert_eq!(cover_url("   ", 300), "");
    }

    #[test]
    fn validates_playlist_name() {
        assert_eq!(validate_playlist_name("  我的歌单 ").unwrap(), "我的歌单");
        assert!(validate_playlist_name("   ").is_err());
        assert!(validate_playlist_name(&"歌".repeat(41)).is_err());
        assert!(validate_playlist_name(&"歌".repeat(40)).is_ok());
    }
}
