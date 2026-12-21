//! 网络代理设置命令：同时作用于网易云 API、音频下载与 AI 服务请求。

use tauri::State;

use crate::ncm_api::proxy::{self, PROXY_SETTING_KEY};
use crate::AppState;

/// 设置网络代理：`proxy_url` 为空 / `null` 时恢复直连。
///
/// 校验通过后同时应用到 API 客户端、音频下载客户端与 AI 客户端，并持久化到 settings（下次启动自动生效）。
/// 返回规范化后的代理地址（直连为 `None`）。
#[tauri::command]
pub fn proxy_set(
    state: State<'_, AppState>,
    proxy_url: Option<String>,
) -> Result<Option<String>, String> {
    let normalized = proxy::normalize_proxy(proxy_url.as_deref().unwrap_or(""))?;
    state
        .ncm
        .set_proxy(normalized.as_deref())
        .map_err(|err| err.to_string())?;
    state.cache.set_proxy(normalized.as_deref())?;
    if let Err(err) = state.llm.set_proxy(normalized.as_deref()) {
        eprintln!("ai client proxy not applied: {err}");
    }
    state
        .storage
        .set_setting(PROXY_SETTING_KEY, normalized.as_deref().unwrap_or(""))
        .map_err(|err| err.to_string())?;
    Ok(normalized)
}
