//! 通用大模型客户端（OpenAI 兼容 `/chat/completions` 协议）。
//!
//! - 配置项：`ai_base_url`、`ai_model` 存在 SQLite settings；API 密钥存在系统钥匙串
//!   （不可用时回退到 0600 文件 `~/.config/netease-linux/llm.key`）。
//! - 请求走独立 reqwest 客户端，与网易云客户端一样跟随应用的网络代理设置。
//! - 只做非流式对话，返回 `choices[0].message.content` 文本；业务侧再解析所需 JSON。

use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::ncm_api::auth::CredentialStore;
use crate::ncm_api::proxy;
use crate::storage::Storage;

pub const BASE_URL_SETTING_KEY: &str = "ai_base_url";
pub const MODEL_SETTING_KEY: &str = "ai_model";

const CONNECT_TIMEOUT_SECS: u64 = 10;
const REQUEST_TIMEOUT_SECS: u64 = 120;

/// 暴露给前端的 AI 服务配置（不回传密钥明文）。
#[derive(Debug, Clone, Serialize)]
pub struct LlmConfigView {
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
}

/// 内部使用的完整配置（包含密钥，不序列化到前端）。
#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

fn build_http_client(proxy_url: Option<&str>) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS));
    let builder = proxy::apply_proxy(builder, proxy_url)?;
    builder
        .build()
        .map_err(|err| format!("创建 AI 请求客户端失败：{err}"))
}

#[derive(Clone)]
pub struct LlmClient {
    http: Arc<RwLock<reqwest::Client>>,
    creds: Arc<CredentialStore>,
}

impl LlmClient {
    pub fn new(config_dir: &Path) -> Result<Self, String> {
        let http = build_http_client(None)?;
        Ok(Self {
            http: Arc::new(RwLock::new(http)),
            creds: Arc::new(CredentialStore::for_llm(config_dir)),
        })
    }

    /// 应用网络代理（`None` 表示直连）。
    pub fn set_proxy(&self, proxy_url: Option<&str>) -> Result<(), String> {
        let client = build_http_client(proxy_url)?;
        *self.http.write().unwrap_or_else(|e| e.into_inner()) = client;
        Ok(())
    }

    pub fn config_view(&self, storage: &Storage) -> LlmConfigView {
        LlmConfigView {
            base_url: read_setting(storage, BASE_URL_SETTING_KEY),
            model: read_setting(storage, MODEL_SETTING_KEY),
            has_api_key: self
                .creds
                .load()
                .map(|(key, _)| !key.trim().is_empty())
                .unwrap_or(false),
        }
    }

    /// 校验并保存服务地址与模型名称。
    pub fn set_config(
        &self,
        storage: &Storage,
        base_url: &str,
        model: &str,
    ) -> Result<LlmConfigView, String> {
        let base = normalize_base_url(base_url)?;
        let model = model.trim();
        if model.is_empty() {
            return Err("请填写模型名称".into());
        }
        storage
            .set_setting(BASE_URL_SETTING_KEY, &base)
            .map_err(|err| err.to_string())?;
        storage
            .set_setting(MODEL_SETTING_KEY, model)
            .map_err(|err| err.to_string())?;
        Ok(self.config_view(storage))
    }

    pub fn set_api_key(&self, api_key: &str) -> Result<(), String> {
        let key = api_key.trim();
        if key.is_empty() {
            return Err("请填写 AI 服务密钥".into());
        }
        if key.chars().any(|c| c.is_control()) {
            return Err("AI 服务密钥包含无效字符".into());
        }
        self.creds.save(key);
        Ok(())
    }

    pub fn clear_api_key(&self) {
        self.creds.clear();
    }

    /// 读取完整配置；缺少任何一项都返回用户可读的错误。
    pub fn resolve_config(&self, storage: &Storage) -> Result<LlmConfig, String> {
        let base_url = read_setting(storage, BASE_URL_SETTING_KEY);
        let model = read_setting(storage, MODEL_SETTING_KEY);
        if base_url.trim().is_empty() || model.trim().is_empty() {
            return Err("尚未配置 AI 服务，请先在「设置 → AI 服务」中填写服务地址与模型".into());
        }
        let api_key = self
            .creds
            .load()
            .map(|(key, _)| key)
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| "尚未填写 AI 服务密钥，请先在「设置 → AI 服务」中保存".to_string())?;
        Ok(LlmConfig {
            base_url,
            model,
            api_key,
        })
    }

    pub fn is_configured(&self, storage: &Storage) -> bool {
        self.resolve_config(storage).is_ok()
    }

    /// 发起一次对话补全，返回助手回复的文本内容。
    pub async fn chat(
        &self,
        config: &LlmConfig,
        system: &str,
        user: &str,
    ) -> Result<String, String> {
        let endpoint = endpoint_url(&config.base_url);
        let http = self
            .http
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let body = json!({
            "model": config.model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user },
            ],
            "stream": false,
        });

        let response = http
            .post(&endpoint)
            .bearer_auth(&config.api_key)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .json(&body)
            .send()
            .await
            .map_err(friendly_transport_error)?;

        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|err| format!("读取 AI 服务响应失败：{err}"))?;

        if !status.is_success() {
            let detail = extract_error_message(&text);
            let message = match status.as_u16() {
                401 | 403 => format!(
                    "AI 服务拒绝访问（HTTP {}）：请检查 API 密钥是否正确",
                    status.as_u16()
                ),
                404 => "无法访问 AI 服务（HTTP 404）：请检查服务地址与模型名称".to_string(),
                429 => "AI 服务请求过于频繁（HTTP 429），请稍后再试".to_string(),
                code => format!(
                    "AI 服务返回错误（HTTP {code}）{}",
                    detail
                        .map(|d| format!("：{d}"))
                        .unwrap_or_default()
                ),
            };
            return Err(message);
        }

        let value: Value = serde_json::from_str(&text)
            .map_err(|_| "AI 服务返回了无法解析的响应内容".to_string())?;
        extract_content(&value).ok_or_else(|| "AI 服务未返回有效回复".to_string())
    }
}

fn read_setting(storage: &Storage, key: &str) -> String {
    storage
        .get_setting(key)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// 校验并规范化服务地址（去除首尾空白与末尾斜杠）。
pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("请填写 AI 服务地址".into());
    }
    let url = reqwest::Url::parse(trimmed).map_err(|err| format!("服务地址格式无效：{err}"))?;
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(format!("服务地址需以 http:// 或 https:// 开头（当前为 {other}://）")),
    }
    if url.host_str().is_none() {
        return Err("服务地址缺少主机名".into());
    }
    Ok(trimmed.to_string())
}

/// 拼接对话接口地址：用户填写到 `/v1` 即可，也兼容直接填写完整的 `/chat/completions`。
pub fn endpoint_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    }
}

fn friendly_transport_error(err: reqwest::Error) -> String {
    if err.is_timeout() {
        "AI 服务响应超时，请检查网络或稍后重试".to_string()
    } else if err.is_connect() {
        "无法连接 AI 服务，请检查服务地址与网络".to_string()
    } else if err.is_request() {
        format!("请求 AI 服务失败：{err}")
    } else {
        format!("AI 服务请求失败：{err}")
    }
}

/// 从 `/chat/completions` 响应中取出 `choices[0].message.content`。
fn extract_content(body: &Value) -> Option<String> {
    let message = body
        .get("choices")
        .and_then(Value::as_array)?
        .first()?
        .get("message")?;
    let content = message.get("content")?;
    match content {
        Value::String(text) => {
            let text = text.trim().to_string();
            (!text.is_empty()).then_some(text)
        }
        Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                } else if let Some(text) = part.as_str() {
                    out.push_str(text);
                }
            }
            let out = out.trim().to_string();
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

fn extract_error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error");
    let message = error
        .and_then(|e| e.get("message").and_then(Value::as_str))
        .or_else(|| error.and_then(Value::as_str))
        .or_else(|| value.get("message").and_then(Value::as_str))
        .or_else(|| value.get("detail").and_then(Value::as_str))?;
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(truncate_chars(trimmed, 160))
}

/// 从模型回复中提取 JSON 对象文本（兼容 ```json 代码块与前后附带说明的情况）。
pub fn extract_json_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // 先尝试直接解析
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        return Some(trimmed.to_string());
    }
    // 去掉 ``` 代码块围栏
    if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let content_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let rest = &after[content_start..];
        let content = match rest.find("```") {
            Some(end) => &rest[..end],
            None => rest,
        };
        let candidate = content.trim();
        if serde_json::from_str::<Value>(candidate).is_ok() {
            return Some(candidate.to_string());
        }
    }
    // 退而求其次：截取最外层花括号
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start {
        let candidate = trimmed[start..=end].trim();
        if serde_json::from_str::<Value>(candidate).is_ok() {
            return Some(candidate.to_string());
        }
    }
    None
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_base_urls() {
        assert_eq!(
            normalize_base_url(" https://api.deepseek.com/v1/ ").unwrap(),
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1"
        );
        assert!(normalize_base_url("").is_err());
        assert!(normalize_base_url("ftp://example.com/v1").is_err());
        assert!(normalize_base_url("not a url").is_err());
    }

    #[test]
    fn builds_chat_completions_endpoint() {
        assert_eq!(
            endpoint_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("https://example.com/v1/chat/completions"),
            "https://example.com/v1/chat/completions"
        );
    }

    #[test]
    fn extracts_message_content_from_string_and_parts() {
        let string_body = json!({
            "choices": [{ "message": { "role": "assistant", "content": "  你好  " } }]
        });
        assert_eq!(extract_content(&string_body).as_deref(), Some("你好"));

        let parts_body = json!({
            "choices": [{
                "message": {
                    "content": [
                        { "type": "text", "text": "第一段" },
                        { "type": "text", "text": "第二段" }
                    ]
                }
            }]
        });
        assert_eq!(extract_content(&parts_body).as_deref(), Some("第一段第二段"));

        let empty = json!({ "choices": [{ "message": { "content": "  " } }] });
        assert!(extract_content(&empty).is_none());
        assert!(extract_content(&json!({})).is_none());
    }

    #[test]
    fn extracts_error_message() {
        assert_eq!(
            extract_error_message(r#"{"error":{"message":"Invalid API key","type":"auth"}}"#)
                .as_deref(),
            Some("Invalid API key")
        );
        assert_eq!(
            extract_error_message(r#"{"message":"bad request"}"#).as_deref(),
            Some("bad request")
        );
        assert!(extract_error_message("not json").is_none());
    }

    #[test]
    fn extracts_json_from_fenced_model_output() {
        let raw = "好的，结果如下：\n```json\n{\"picks\":[{\"id\":1,\"reason\":\"test\"}]}\n```\n希望你喜欢";
        let text = extract_json_text(raw).expect("应能提取 JSON");
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["picks"][0]["id"], 1);

        let plain = r#"{"summary":"喜欢华语流行"}"#;
        assert_eq!(extract_json_text(plain).as_deref(), Some(plain));
        assert!(extract_json_text("没有结构化内容").is_none());
    }
}
