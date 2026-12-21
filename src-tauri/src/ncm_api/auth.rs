//! 凭据持久化：优先 GNOME Keyring（Secret Service，`keyring` crate），
//! 不可用时回退到 `~/.config/netease-linux/` 下的 0600 文件
//! （登录 Cookie `session.cookie`、AI 服务密钥 `llm.key`）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const KEYRING_SERVICE: &str = "com.neteaselinux.desktop";
const KEYRING_ACCOUNT: &str = "netease-session-cookie";
const KEYRING_ACCOUNT_LLM: &str = "ai-service-api-key";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageKind {
    Keyring,
    File,
}

pub struct CredentialStore {
    account: &'static str,
    fallback_path: PathBuf,
}

impl CredentialStore {
    /// 网易云登录 Cookie 凭据存储。
    pub fn new(config_dir: &Path) -> Self {
        Self::with_account(config_dir, KEYRING_ACCOUNT, "session.cookie")
    }

    /// AI 服务密钥凭据存储（独立钥匙串条目，与登录 Cookie 互不影响）。
    pub fn for_llm(config_dir: &Path) -> Self {
        Self::with_account(config_dir, KEYRING_ACCOUNT_LLM, "llm.key")
    }

    fn with_account(config_dir: &Path, account: &'static str, fallback_file: &str) -> Self {
        Self {
            account,
            fallback_path: config_dir.join(fallback_file),
        }
    }

    /// 读取已保存的凭据字符串。Keyring 优先，其次回退文件。
    pub fn load(&self) -> Option<(String, StorageKind)> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, self.account) {
            if let Ok(cookie) = entry.get_password() {
                let cookie = cookie.trim().to_string();
                if !cookie.is_empty() {
                    return Some((cookie, StorageKind::Keyring));
                }
            }
        }
        let cookie = fs::read_to_string(&self.fallback_path).ok()?;
        let cookie = cookie.trim().to_string();
        if cookie.is_empty() {
            None
        } else {
            Some((cookie, StorageKind::File))
        }
    }

    /// 保存凭据；返回实际使用的存储方式。
    pub fn save(&self, cookie: &str) -> StorageKind {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, self.account) {
            if entry.set_password(cookie).is_ok() {
                // 清理可能残留的旧回退文件
                let _ = fs::remove_file(&self.fallback_path);
                return StorageKind::Keyring;
            }
        }
        self.save_fallback(cookie);
        StorageKind::File
    }

    fn save_fallback(&self, cookie: &str) {
        if let Some(parent) = self.fallback_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;

            if let Ok(mut file) = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&self.fallback_path)
            {
                let _ = file.write_all(cookie.as_bytes());
            }
        }
        #[cfg(not(unix))]
        {
            let _ = fs::write(&self.fallback_path, cookie);
        }
    }

    /// 清除已保存的凭据（Keyring + 回退文件）。
    pub fn clear(&self) {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, self.account) {
            let _ = entry.delete_credential();
        }
        let _ = fs::remove_file(&self.fallback_path);
    }
}
