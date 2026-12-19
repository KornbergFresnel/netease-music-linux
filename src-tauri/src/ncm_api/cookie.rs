//! Cookie 字符串解析、合并 `Set-Cookie` 与编码。

use std::collections::BTreeMap;

pub type CookieMap = BTreeMap<String, String>;

/// 解析 `a=1; b=2` 形式的 Cookie 字符串。
pub fn parse(cookie: &str) -> CookieMap {
    let mut map = CookieMap::new();
    for item in cookie.split(';') {
        if let Some((key, value)) = item.split_once('=') {
            let key = key.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), value.trim().to_string());
            }
        }
    }
    map
}

/// 序列化为 `a=1; b=2`（用于 weapi 的 Cookie 请求头与落盘）。
pub fn to_header(map: &CookieMap) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// URL 编码后序列化（eapi 的 Cookie 头要求）。
pub fn encode_header(map: &CookieMap) -> String {
    map.iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("; ")
}

/// 合并一条 `Set-Cookie` 响应头，返回 Cookie 集合是否发生变化。
///
/// 处理 `Max-Age=0` / 空值 / `deleted` 表示的删除语义。
pub fn merge_set_cookie(map: &mut CookieMap, set_cookie: &str) -> bool {
    let mut parts = set_cookie.split(';');
    let Some(first) = parts.next() else {
        return false;
    };
    let Some((name, value)) = first.split_once('=') else {
        return false;
    };
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() {
        return false;
    }

    let mut remove = value.is_empty() || value == "deleted";
    for attr in parts {
        let attr = attr.trim();
        if let Some(max_age) = attr.strip_prefix("Max-Age=") {
            if max_age.trim().starts_with('-') || max_age.trim() == "0" {
                remove = true;
            }
        }
    }

    if remove {
        return map.remove(name).is_some();
    }

    if map.get(name).map(String::as_str) == Some(value) {
        return false;
    }
    map.insert(name.to_string(), value.to_string());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_serialize() {
        let mut map = parse("MUSIC_U=abc==; __csrf=xyz; empty=");
        assert_eq!(map.get("MUSIC_U").map(String::as_str), Some("abc=="));
        assert_eq!(map.get("__csrf").map(String::as_str), Some("xyz"));
        assert!(to_header(&map).contains("MUSIC_U=abc=="));
        assert!(encode_header(&map).contains("__csrf=xyz"));
        map.remove("empty");
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn merge_set_cookie_lifecycle() {
        let mut map = CookieMap::new();
        assert!(merge_set_cookie(
            &mut map,
            "MUSIC_U=token123; Path=/; Domain=.music.163.com; HttpOnly"
        ));
        assert_eq!(map["MUSIC_U"], "token123");
        // 相同值重复设置不算变化
        assert!(!merge_set_cookie(&mut map, "MUSIC_U=token123; Path=/"));
        // 过期删除
        assert!(merge_set_cookie(
            &mut map,
            "MUSIC_U=; Max-Age=0; Path=/; Domain=.music.163.com"
        ));
        assert!(map.is_empty());
    }
}
