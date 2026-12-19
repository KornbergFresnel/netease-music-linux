//! 网络代理设置：校验代理地址并应用到 reqwest 客户端构建器。
//!
//! 支持 `http://`、`https://`、`socks5://`、`socks5h://`（后两者需 reqwest `socks` feature）。
//! 代理同时作用于网易云 API 请求与音频 CDN 下载，修改后立即重建 HTTP 客户端。

use reqwest::ClientBuilder;

/// 设置项：代理地址（空字符串 = 直连）。
pub const PROXY_SETTING_KEY: &str = "proxy_url";

/// 规范化并校验代理地址；空字符串表示直连（返回 `Ok(None)`）。
pub fn normalize_proxy(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let url = reqwest::Url::parse(trimmed).map_err(|err| format!("代理地址格式无效：{err}"))?;
    match url.scheme() {
        "http" | "https" | "socks5" | "socks5h" => {}
        other => {
            return Err(format!(
                "不支持的代理协议：{other}（仅支持 http / https / socks5 / socks5h）"
            ));
        }
    }
    if url.host_str().is_none() {
        return Err("代理地址缺少主机名".into());
    }
    if url.port().is_none() {
        return Err("代理地址缺少端口，例如 http://127.0.0.1:7890".into());
    }
    Ok(Some(trimmed.to_string()))
}

/// 若给出代理地址则写入 reqwest 构建器（先经 [`normalize_proxy`] 校验）。
pub fn apply_proxy(builder: ClientBuilder, proxy: Option<&str>) -> Result<ClientBuilder, String> {
    let Some(proxy) = normalize_proxy(proxy.unwrap_or(""))? else {
        return Ok(builder);
    };
    let proxy = reqwest::Proxy::all(&proxy).map_err(|err| format!("代理地址无效：{err}"))?;
    Ok(builder.proxy(proxy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_supported_proxy_schemes() {
        assert_eq!(normalize_proxy("").unwrap(), None);
        assert_eq!(normalize_proxy("   ").unwrap(), None);
        assert_eq!(
            normalize_proxy(" http://127.0.0.1:7890 ").unwrap(),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            normalize_proxy("socks5://127.0.0.1:1080").unwrap(),
            Some("socks5://127.0.0.1:1080".to_string())
        );
        assert_eq!(
            normalize_proxy("socks5h://proxy.local:1080").unwrap(),
            Some("socks5h://proxy.local:1080".to_string())
        );
    }

    #[test]
    fn rejects_invalid_proxies() {
        assert!(normalize_proxy("ftp://127.0.0.1:21").is_err());
        assert!(normalize_proxy("127.0.0.1:7890").is_err());
        assert!(normalize_proxy("http://127.0.0.1").is_err());
        assert!(normalize_proxy("http://:7890").is_err());
    }

    #[test]
    fn applies_proxy_to_client_builder() {
        assert!(apply_proxy(reqwest::Client::builder(), Some("socks5://127.0.0.1:1080")).is_ok());
        assert!(apply_proxy(reqwest::Client::builder(), Some("ftp://127.0.0.1:21")).is_err());
        assert!(apply_proxy(reqwest::Client::builder(), None).is_ok());
    }
}
