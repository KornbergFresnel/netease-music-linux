//! 网易云音乐协议层（Phase 2）。
//!
//! - [`crypto`]：`weapi`（AES-CBC ×2 + RSA）/ `eapi`（MD5 签名 + AES-ECB）/ `linuxapi`（AES-ECB）
//! - [`cookie`]：Cookie 解析、`Set-Cookie` 合并
//! - [`auth`]：登录凭据持久化（GNOME Keyring 优先，回退 0600 文件）
//! - [`client`]：`NcmClient`，封装登录、歌单、每日推荐、排行榜、搜索、歌曲详情、歌词、播放地址
//! - [`models`]：与前端 TypeScript 类型一一对应的数据结构
//!
//! 加密细节与接口路径参考 `ncm-api-rs`（Rust 原生移植自 NeteaseCloudMusicApi Enhanced）。

pub mod auth;
pub mod client;
pub mod cookie;
pub mod crypto;
pub mod models;
pub mod proxy;

pub use auth::StorageKind;
pub use client::{NcmClient, DEFAULT_PLAYLIST_TRACK_LIMIT};
pub use models::*;

use thiserror::Error;

pub const API_BASE: &str = "https://music.163.com";
pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// 网易云接口的加密方案。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum CryptoType {
    /// `/weapi/...`：AES-CBC ×2 + RSA
    Weapi,
    /// `/eapi/...`：MD5 签名 + AES-ECB
    Eapi,
    /// `/api/linux/forward`：AES-ECB
    LinuxApi,
}

#[derive(Debug, Error)]
pub enum NcmError {
    #[error("网络请求失败：{0}")]
    Network(#[from] reqwest::Error),
    #[error("HTTP 状态异常：{0}")]
    Http(u16),
    #[error("响应解析失败：{0}")]
    Parse(String),
    #[error("接口返回错误（code={code}）：{message}")]
    Api { code: i64, message: String },
    #[error("尚未登录")]
    NotLoggedIn,
    #[error("加密失败：{0}")]
    Crypto(String),
    #[error("配置错误：{0}")]
    Config(String),
}
