//! 登录凭据持久化：优先 GNOME Keyring（Secret Service，`keyring` crate），
//! 不可用时回退到 `~/.config/netease-linux/session.cookie`（权限 0600）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

const KEYRING_SERVICE: &str = "com.neteaselinux.desktop";
const KEYRING_ACCOUNT: &str = "netease-session-cookie";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageKind {
    Keyring,
    File,
}

pub struct CredentialStore {
    fallback_path: PathBuf,
}

impl CredentialStore {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            fallback_path: config_dir.join("session.cookie"),
        }
    }

    /// 读取已保存的 Cookie 字符串。Keyring 优先，其次回退文件。
    pub fn load(&self) -> Option<(String, StorageKind)> {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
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

    /// 保存 Cookie；返回实际使用的存储方式。
    pub fn save(&self, cookie: &str) -> StorageKind {
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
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
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
            let _ = entry.delete_credential();
        }
        let _ = fs::remove_file(&self.fallback_path);
    }
}
