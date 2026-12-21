//! 本地存储：XDG 目录（via `directories`）+ SQLite（`rusqlite`，bundled）。
//!
//! - 配置：`~/.config/netease-linux/`
//! - 数据：`~/.local/share/netease-linux/music.db`
//! - 缓存：`~/.cache/netease-linux/{audio,cover}`

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use directories::ProjectDirs;
use rusqlite::{params, Connection};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cannot determine XDG project directories")]
    NoProjectDirs,
}

pub struct Storage {
    dirs: ProjectDirs,
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn init() -> Result<Self, StorageError> {
        let dirs = ProjectDirs::from("com", "netease-linux", "netease-linux")
            .ok_or(StorageError::NoProjectDirs)?;

        for dir in [dirs.config_dir(), dirs.data_dir(), dirs.cache_dir()] {
            fs::create_dir_all(dir)?;
        }
        fs::create_dir_all(dirs.cache_dir().join("audio"))?;
        fs::create_dir_all(dirs.cache_dir().join("cover"))?;

        let db_path = dirs.data_dir().join("music.db");
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS play_history (
                 id        INTEGER PRIMARY KEY AUTOINCREMENT,
                 track_id  INTEGER NOT NULL,
                 played_at INTEGER NOT NULL DEFAULT (strftime('%s', 'now'))
             );
             CREATE INDEX IF NOT EXISTS idx_play_history_played_at
                 ON play_history (played_at);",
        )?;

        Ok(Self {
            dirs,
            conn: Mutex::new(conn),
        })
    }

    pub fn config_dir(&self) -> &Path {
        self.dirs.config_dir()
    }

    pub fn data_dir(&self) -> &Path {
        self.dirs.data_dir()
    }

    pub fn cache_dir(&self) -> &Path {
        self.dirs.cache_dir()
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        Ok(rows.next()?.map(|row| row.get(0)).transpose()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<(), StorageError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn get_all_settings(&self) -> Result<HashMap<String, String>, StorageError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (key, value) = row?;
            map.insert(key, value);
        }
        Ok(map)
    }
}
