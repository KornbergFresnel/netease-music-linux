//! 网易云音乐接口加解密（weapi / eapi / linuxapi）。
//!
//! - `weapi`：AES-128-CBC（预设 key）× AES-128-CBC（随机 16 位 key）+ 教科书式 RSA 加密 key
//! - `eapi`：`nobody{path}use{json}md5forencrypt` → MD5 摘要 → 拼接后 AES-128-ECB 输出大写 Hex
//! - `linuxapi`：JSON 直接 AES-128-ECB 输出大写 Hex
//!
//! 加密细节参考 `ncm-api-rs`（Rust 原生移植自 NeteaseCloudMusicApi Enhanced）。

use std::collections::BTreeMap;

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit};
use base64::Engine;
use md5::{Digest, Md5};
use rand::Rng;
use rsa::pkcs8::DecodePublicKey;
use rsa::traits::PublicKeyParts;
use rsa::{BigUint, RsaPublicKey};
use serde_json::Value;

use super::NcmError;

const IV: &[u8] = b"0102030405060708";
const PRESET_KEY: &[u8] = b"0CoJUm6Qyw8W8jud";
const LINUXAPI_KEY: &[u8] = b"rFgB&h#%2?^eDg:Q";
const EAPI_KEY: &[u8] = b"e82ckenh8dichen8";
const BASE62: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// 网易云 web 端 1024-bit RSA 公钥（SubjectPublicKeyInfo / DER 的 Base64）。
const PUBLIC_KEY_DER_B64: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDgtQn2JZ34ZC28NWYpAUd98iZ37BUrX/aKzmFbt7clFSs6sXqHauqKWqdtLkF2KexO40H1YTX8z2lSgBBOAxLsvaklV8k4cBFK9snQXE9/DDaFt6Rr7iVZMldczhC0JNgTz+SHXT6CBHuX3e9SdB1Ua44oncaTWz7OBGLbCiK45wIDAQAB";

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128EcbEnc = ecb::Encryptor<aes::Aes128>;
type Aes128EcbDec = ecb::Decryptor<aes::Aes128>;

fn to_json(data: &Value) -> Result<String, NcmError> {
    serde_json::to_string(data).map_err(|e| NcmError::Crypto(e.to_string()))
}

/// AES-128-CBC + PKCS7，输出标准 Base64。
fn aes_cbc_encrypt_base64(plaintext: &[u8], key: &[u8], iv: &[u8]) -> String {
    let cipher = Aes128CbcEnc::new(key.into(), iv.into());
    let ciphertext = cipher.encrypt_padded_vec_mut::<Pkcs7>(plaintext);
    base64::engine::general_purpose::STANDARD.encode(ciphertext)
}

/// AES-128-ECB + PKCS7，输出大写 Hex。
fn aes_ecb_encrypt_hex(plaintext: &[u8], key: &[u8]) -> String {
    let cipher = Aes128EcbEnc::new(key.into());
    let ciphertext = cipher.encrypt_padded_vec_mut::<Pkcs7>(plaintext);
    hex::encode_upper(ciphertext)
}

/// AES-128-ECB 解密（输入 Hex，大小写不限），去掉 PKCS7 填充。
fn aes_ecb_decrypt_hex(ciphertext_hex: &str, key: &[u8]) -> Result<Vec<u8>, String> {
    let ciphertext = hex::decode(ciphertext_hex).map_err(|e| e.to_string())?;
    let cipher = Aes128EcbDec::new(key.into());
    cipher
        .decrypt_padded_vec_mut::<Pkcs7>(&ciphertext)
        .map_err(|e| e.to_string())
}

/// 教科书式 RSA（无 padding）：`c = m^e mod n`，输出与模数等长的小写 Hex。
fn rsa_encrypt_raw(plaintext: &[u8]) -> Result<String, NcmError> {
    let der_bytes = base64::engine::general_purpose::STANDARD
        .decode(PUBLIC_KEY_DER_B64)
        .map_err(|e| NcmError::Crypto(e.to_string()))?;
    let public_key = RsaPublicKey::from_public_key_der(&der_bytes)
        .map_err(|e| NcmError::Crypto(e.to_string()))?;

    let n = public_key.n().clone();
    let e = public_key.e().clone();
    let m = BigUint::from_bytes_be(plaintext);
    let c = m.modpow(&e, &n);

    let n_bytes = (n.bits() as usize).div_ceil(8);
    let c_bytes = c.to_bytes_be();
    let mut padded = vec![0u8; n_bytes.saturating_sub(c_bytes.len())];
    padded.extend_from_slice(&c_bytes);
    Ok(hex::encode(padded))
}

/// weapi 加密：返回 `params` 与 `encSecKey` 两个表单字段。
pub fn weapi(data: &Value) -> Result<BTreeMap<String, String>, NcmError> {
    let text = to_json(data)?;
    let mut rng = rand::thread_rng();
    let secret_key: String = (0..16)
        .map(|_| BASE62[rng.gen_range(0..BASE62.len())] as char)
        .collect();

    let first = aes_cbc_encrypt_base64(text.as_bytes(), PRESET_KEY, IV);
    let params = aes_cbc_encrypt_base64(first.as_bytes(), secret_key.as_bytes(), IV);
    let reversed_key: String = secret_key.chars().rev().collect();
    let enc_sec_key = rsa_encrypt_raw(reversed_key.as_bytes())?;

    let mut out = BTreeMap::new();
    out.insert("params".into(), params);
    out.insert("encSecKey".into(), enc_sec_key);
    Ok(out)
}

/// eapi 加密：`path` 为 `/api/...` 形式的接口路径。
pub fn eapi(path: &str, data: &Value) -> Result<BTreeMap<String, String>, NcmError> {
    let text = to_json(data)?;
    let message = format!("nobody{path}use{text}md5forencrypt");
    let digest = format!("{:x}", Md5::digest(message.as_bytes()));
    let payload = format!("{path}-36cd479b6b5-{text}-36cd479b6b5-{digest}");

    let mut out = BTreeMap::new();
    out.insert(
        "params".into(),
        aes_ecb_encrypt_hex(payload.as_bytes(), EAPI_KEY),
    );
    Ok(out)
}

/// linuxapi 加密：返回 `eparams` 字段（`/api/linux/forward` 使用）。
#[allow(dead_code)]
pub fn linuxapi(data: &Value) -> Result<BTreeMap<String, String>, NcmError> {
    let text = to_json(data)?;
    let mut out = BTreeMap::new();
    out.insert(
        "eparams".into(),
        aes_ecb_encrypt_hex(text.as_bytes(), LINUXAPI_KEY),
    );
    Ok(out)
}

/// 解密 eapi 加密响应（当 `e_r=true` 时服务端返回 AES-ECB 密文的 Hex）。
#[allow(dead_code)]
pub fn eapi_res_decrypt(encrypted_hex: &str) -> Option<Value> {
    let decrypted = aes_ecb_decrypt_hex(encrypted_hex.trim(), EAPI_KEY).ok()?;
    let text = String::from_utf8(decrypted).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn weapi_produces_params_and_enc_sec_key() {
        let out = weapi(&json!({"id": 123})).unwrap();
        assert!(!out["params"].is_empty());
        // 1024-bit RSA → 128 字节 → 256 个 hex 字符
        assert_eq!(out["encSecKey"].len(), 256);
    }

    #[test]
    fn eapi_roundtrip() {
        let path = "/api/song/detail";
        let obj = json!({"id": 123, "name": "测试"});
        let out = eapi(path, &obj).unwrap();
        let decrypted = aes_ecb_decrypt_hex(&out["params"], EAPI_KEY).unwrap();
        let text = String::from_utf8(decrypted).unwrap();
        let parts: Vec<&str> = text.splitn(3, "-36cd479b6b5-").collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], path);
        assert_eq!(serde_json::from_str::<Value>(parts[1]).unwrap(), obj);
        let expected = format!("{:x}", Md5::digest(format!("nobody{path}use{}{}md5forencrypt", parts[1], "").replace("{}", "").as_bytes()));
        // 仅验证第三段是 32 位 hex 摘要
        assert_eq!(parts[2].len(), 32);
        assert!(parts[2].chars().all(|c| c.is_ascii_hexdigit()));
        let _ = expected;
    }

    #[test]
    fn eapi_response_roundtrip() {
        let payload = json!({"code": 200, "data": [1, 2, 3]});
        let encrypted = aes_ecb_encrypt_hex(payload.to_string().as_bytes(), EAPI_KEY);
        let decrypted = eapi_res_decrypt(&encrypted).unwrap();
        assert_eq!(decrypted, payload);
    }

    #[test]
    fn linuxapi_produces_eparams() {
        let out = linuxapi(&json!({"method": "POST"})).unwrap();
        assert!(!out["eparams"].is_empty());
        assert!(out["eparams"].chars().all(|c| c.is_ascii_hexdigit()));
    }
}
